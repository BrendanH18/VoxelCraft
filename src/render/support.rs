//! Validate required features before allocating GPU resources. Optional
//! features are selected per device and never written back to options.
use super::{atlas, textures};
use wgpu::{DownlevelFlags as Flags, Features, Limits};

/// The capabilities belong to this window's adapter. Reconfiguration
/// can change surface properties while the working format stays fixed.
pub(super) struct Display {
    pub window: super::Arc<super::Window>,
    pub instance: wgpu::Instance,
    pub surface: wgpu::Surface<'static>,
    pub adapter: wgpu::Adapter,
    pub flags: Flags,
    pub available: Limits,
    pub features: Features,
}

impl Display {
    pub async fn open(window: super::Arc<super::Window>) -> Result<Self, String> {
        let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
        // wgpu would check every indirect draw with a compute shader. Ours
        // come from the same face runs as the direct ones (`draws.rs`).
        descriptor.flags.remove(wgpu::InstanceFlags::VALIDATION_INDIRECT_CALL);
        let instance = wgpu::Instance::new(descriptor);
        let surface =
            instance.create_surface(window.clone()).map_err(|e| format!("Cannot create a window surface: {e}"))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .map_err(|e| {
                format!("No compatible graphics adapter. Check that a current graphics driver is installed. {e}")
            })?;

        let flags = adapter.get_downlevel_capabilities().flags;
        let available = adapter.limits();
        let features = adapter.features();
        Ok(Self { window, instance, surface, adapter, flags, available, features })
    }
}

/// Whether the terrain draws can go to the device as a buffer, one call per
/// arena page. Direct3D 12 gives the shader no base vertex that way without
/// wgpu's checks, and Metal turns the call back into one per draw.
pub(super) fn multi_draw(backend: wgpu::Backend, flags: Flags, features: Features) -> bool {
    backend == wgpu::Backend::Vulkan
        && flags.contains(Flags::INDIRECT_EXECUTION)
        && features.contains(Features::INDIRECT_FIRST_INSTANCE)
}

/// `DebugEntrySystemSpecs`' last two lines: the adapter and its kind, then
/// the graphics API and its driver.
pub(super) fn device_lines(info: &wgpu::AdapterInfo) -> [String; 2] {
    let kind = match info.device_type {
        wgpu::DeviceType::DiscreteGpu => " (dGPU)",
        wgpu::DeviceType::IntegratedGpu => " (iGPU)",
        wgpu::DeviceType::VirtualGpu => " (vGPU)",
        wgpu::DeviceType::Cpu => " (software)",
        wgpu::DeviceType::Other => "",
    };
    let driver = format!("{} {}", info.driver, info.driver_info.lines().next().unwrap_or(""));
    [format!("{}{kind}", info.name), format!("{:?} {}", info.backend, driver.trim()).trim_end().to_owned()]
}

pub(super) struct DevicePlan {
    pub atlas: atlas::Plan,
    pub limits: Limits,
    pub shadows: bool,
    /// Room for the images the Enhanced effects sample. Without it the
    /// shaders leave them out and the options show Unavailable.
    pub effects: bool,
    pub timestamps: bool,
}

/// Samplers a shader stage may use, across its groups.
pub(super) const SAMPLERS: u32 = 4;

/// Count the actual bind group entries. The two largest material
/// groups share their first two layouts (view and texture arrays).
pub(super) fn fragment_textures(effects: bool) -> u32 {
    let count = |entries: &[wgpu::BindGroupLayoutEntry]| {
        entries
            .iter()
            .filter(|entry| {
                entry.visibility.contains(wgpu::ShaderStages::FRAGMENT)
                    && matches!(entry.ty, wgpu::BindingType::Texture { .. })
            })
            .map(|entry| entry.count.map_or(1, |n| n.get()))
            .sum::<u32>()
    };
    count(&super::view::Bindings::entries(true, effects))
        + count(&atlas::blocks_layout_entries())
        + count(&super::entity::EntityPass::layout_entries()).max(count(&super::font_layout_entries()))
}

impl DevicePlan {
    pub fn new(available: Limits, flags: Flags, features: Features, request_timestamps: bool) -> Result<Self, String> {
        let icons = textures::item_layers();
        let atlas = atlas::Plan::for_limit(available.max_texture_array_layers, icons)?;
        if !flags.contains(Flags::VERTEX_STORAGE) {
            return Err("terrain requires storage buffers in the vertex shader (VERTEX_STORAGE)".into());
        }
        if !flags.contains(Flags::BASE_VERTEX) {
            return Err("terrain requires indexed draws with a base vertex (BASE_VERTEX)".into());
        }
        if available.max_texture_dimension_2d < 2048 {
            return Err(format!(
                "2D textures support {} pixels per side, need 2048",
                available.max_texture_dimension_2d
            ));
        }
        // Start without compute, storage textures, or fragment storage.
        // Only terrain needs storage, for the face definitions and quads
        // in the vertex shader. The third group holds pass-specific data.
        let storage =
            available.max_storage_buffer_binding_size.min(available.max_buffer_size).clamp(16 << 20, 128 << 20);
        let effects = available.max_sampled_textures_per_shader_stage >= fragment_textures(true);
        let limits = Limits {
            max_texture_array_layers: atlas.layers.max(voxelcraft::content::big_art::LAYERS).max(256),
            max_sampled_textures_per_shader_stage: fragment_textures(effects),
            max_bind_groups: 3,
            max_bind_groups_plus_vertex_buffers: 4,
            max_bindings_per_bind_group: atlas::ITEM_OVERFLOW_BINDING + 1,
            max_samplers_per_shader_stage: SAMPLERS,
            max_storage_buffers_per_shader_stage: 2,
            max_storage_buffers_in_vertex_stage: 2,
            max_storage_buffer_binding_size: storage,
            max_buffer_size: available.max_buffer_size.clamp(16 << 20, 256 << 20),
            max_dynamic_uniform_buffers_per_pipeline_layout: 0,
            max_uniform_buffers_per_shader_stage: 2,
            max_buffers_and_acceleration_structures_per_shader_stage: 4,
            max_vertex_buffers: 1,
            max_vertex_attributes: 11,
            // The terrain shader passes locations 0..=11. front_facing
            // also consumes a variable at the fragment stage in wgpu.
            max_inter_stage_shader_variables: 13,
            max_color_attachments: 1,
            max_color_attachment_bytes_per_sample: 8,
            ..Limits::downlevel_webgl2_defaults().using_resolution(available.clone()).using_alignment(available.clone())
        };
        let mut missing = Vec::new();
        limits.check_limits_with_fail_fn(&available, false, |name, want, got| {
            missing.push(format!("{name} needs {want}, adapter provides {got}"));
        });
        if !missing.is_empty() {
            return Err(missing.join(", "));
        }
        let shadows = flags.contains(Flags::COMPARISON_SAMPLERS);
        let timestamps = request_timestamps && features.contains(Features::TIMESTAMP_QUERY);
        Ok(Self { atlas, limits, shadows, effects, timestamps })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terrain_can_run_without_compute_or_storage_textures() {
        let mut gpu = Limits {
            max_texture_array_layers: 1024,
            max_storage_buffers_per_shader_stage: 2,
            max_storage_buffers_in_vertex_stage: 2,
            max_storage_buffer_binding_size: 48 << 20,
            max_buffer_size: 64 << 20,
            max_bind_groups: 3,
            max_inter_stage_shader_variables: 13,
            ..Limits::downlevel_webgl2_defaults()
        };
        let flags = Flags::VERTEX_STORAGE | Flags::BASE_VERTEX;
        let plan = DevicePlan::new(gpu.clone(), flags, Features::empty(), false).unwrap();
        assert_eq!(plan.limits.max_compute_invocations_per_workgroup, 0);
        assert_eq!(plan.limits.max_storage_textures_per_shader_stage, 0);
        assert_eq!(plan.limits.max_storage_buffer_binding_size, 48 << 20);
        assert_eq!(plan.limits.max_buffer_size, 64 << 20);
        gpu.max_inter_stage_shader_variables = 12;
        assert!(
            DevicePlan::new(gpu.clone(), Flags::all(), Features::empty(), false)
                .err()
                .unwrap()
                .contains("max_inter_stage_shader_variables")
        );
        gpu.max_inter_stage_shader_variables = 13;
        gpu.max_storage_buffers_in_vertex_stage = 1;
        let reason = DevicePlan::new(gpu, flags, Features::empty(), false).err().unwrap();
        assert!(reason.contains("max_storage_buffers_in_vertex_stage"), "{reason}");
    }

    #[test]
    fn draws_go_in_a_buffer_only_where_the_shader_still_gets_its_base_vertex() {
        use wgpu::Backend::{Dx12, Gl, Metal, Vulkan};
        let (flags, features) = (Flags::INDIRECT_EXECUTION, Features::INDIRECT_FIRST_INSTANCE);
        assert!(multi_draw(Vulkan, flags, features));
        assert!(!multi_draw(Vulkan, Flags::empty(), features) && !multi_draw(Vulkan, flags, Features::empty()));
        assert!([Dx12, Gl, Metal].iter().all(|&backend| !multi_draw(backend, flags, features)));
    }

    #[test]
    fn required_limits_fail_by_name_optional_features_fall_back() {
        let mut gpu = Limits { max_texture_array_layers: 1024, ..Default::default() };
        let required = Flags::VERTEX_STORAGE | Flags::BASE_VERTEX;
        let plan = DevicePlan::new(gpu.clone(), required, Features::empty(), true).unwrap();
        assert!(!plan.shadows && !plan.timestamps);
        assert!(plan.limits.check_limits(&gpu));
        let plan = DevicePlan::new(gpu.clone(), required | Flags::COMPARISON_SAMPLERS, Features::TIMESTAMP_QUERY, true)
            .unwrap();
        assert!(plan.shadows && plan.timestamps);
        assert!(!DevicePlan::new(gpu.clone(), required, Features::TIMESTAMP_QUERY, false).unwrap().timestamps);
        assert!(
            DevicePlan::new(gpu.clone(), Flags::empty(), Features::empty(), false)
                .err()
                .unwrap()
                .contains("VERTEX_STORAGE")
        );
        // Every device has 16. The effects are the first thing to go.
        assert_eq!((fragment_textures(false), fragment_textures(true)), (16, 19));
        for (textures, effects) in [(16, false), (18, false), (19, true), (128, true)] {
            gpu.max_sampled_textures_per_shader_stage = textures;
            let plan = DevicePlan::new(gpu.clone(), required, Features::empty(), false).unwrap();
            assert_eq!(plan.effects, effects);
            assert!(plan.limits.check_limits(&gpu));
        }
        gpu.max_sampled_textures_per_shader_stage = fragment_textures(false) - 1;
        assert!(
            DevicePlan::new(gpu.clone(), required, Features::empty(), false)
                .err()
                .unwrap()
                .contains("max_sampled_textures_per_shader_stage")
        );
        gpu.max_texture_array_layers = 512;
        let reason = DevicePlan::new(gpu, required, Features::empty(), false).err().unwrap();
        assert!(reason.contains("512") && reason.contains("block textures"), "{reason}");
    }
}
