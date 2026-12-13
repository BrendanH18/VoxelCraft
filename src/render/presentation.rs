//! Keep the scene in an sRGB 8-bit image even if the window only exposes
//! a linear attachment. On normal sRGB windows no additional pass runs,
//! except when a screenshot or an icon needs a copyable texture.
use std::time::{Duration, Instant};
use wgpu::{CompositeAlphaMode, TextureFormat as Format, TextureUsages as Usage};

use super::Renderer;

const SHADER: &str = include_str!("shaders/present.wgsl");

/// Surface format and working format, in that order. Limit the latter to
/// formats with a known transfer function and four-byte readback layout.
pub(super) fn formats(available: &[Format]) -> Result<(Format, Format), String> {
    use Format::*;
    for &format in available {
        if matches!(format, Bgra8UnormSrgb | Rgba8UnormSrgb) {
            return Ok((format, format));
        }
    }
    for &format in available {
        if matches!(format, Bgra8Unorm | Rgba8Unorm) {
            return Ok((format, Rgba8UnormSrgb));
        }
    }
    Err(format!("The window requires an 8-bit RGBA or BGRA format, available formats: {available:?}"))
}

pub(super) fn alpha_mode(available: &[CompositeAlphaMode]) -> Result<CompositeAlphaMode, String> {
    if available.contains(&CompositeAlphaMode::Opaque) {
        return Ok(CompositeAlphaMode::Opaque);
    }
    available.first().copied().ok_or_else(|| "No presentation alpha mode for the window".into())
}

/// A lost surface needs replacement. A temporary lack of capabilities
/// just needs a retry. Some compositors mark every acquired image
/// suboptimal even when there is no change we can make.
#[derive(Default)]
pub(super) struct Recovery {
    pub minimized: bool,
    pub lost: bool,
    pub requested: bool,
    retry: Option<Instant>,
    check_size: Option<Instant>,
}

/// A hidden window can still supply an offscreen capture. A resize
/// invalidates the layout of every view, including offscreen captures.
pub(super) enum Acquisition {
    Window(wgpu::SurfaceTexture),
    Unavailable,
    Resized,
}

impl Recovery {
    pub fn resize(&mut self, width: u32, height: u32) {
        self.minimized = width == 0 || height == 0;
        self.requested = true;
        self.retry = None;
    }
    fn suboptimal(&mut self, now: Instant) -> bool {
        if self.check_size.is_some_and(|due| now < due) {
            return false;
        }
        self.check_size = Some(now + Duration::from_secs(1));
        true
    }
    fn failed(&mut self, now: Instant) {
        self.requested = true;
        self.retry = Some(now + Duration::from_millis(250));
    }
    fn ready(&self, now: Instant) -> bool {
        !self.minimized && self.retry.is_none_or(|due| now >= due)
    }
}

pub(super) fn intermediate(config: &wgpu::SurfaceConfiguration, working: Format, copy: bool) -> bool {
    config.format != working || (copy && !config.usage.contains(Usage::COPY_SRC))
}

pub(super) fn bgra(format: Format) -> bool {
    matches!(format, Format::Bgra8Unorm | Format::Bgra8UnormSrgb)
}

/// Keep row sizes in u32 for wgpu, and the full byte count in u64.
pub(super) fn read_layout(width: u32, height: u32, limit: u64) -> Result<(u32, u64), String> {
    let row = width
        .checked_mul(4)
        .and_then(|n| n.checked_next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT))
        .ok_or("Image row is too large to read")?;
    let size = u64::from(row) * u64::from(height);
    if size == 0 || size > limit || usize::try_from(size).is_err() {
        return Err(format!("Cannot read {width}×{height} image ({size} bytes, device limit {limit})"));
    }
    Ok((row, size))
}

/// wgpu-core 31 reports a lost surface during swapchain creation as
/// InvalidSurface through the validation channel. Scope just this call
/// so unrelated errors still reach the normal device handler.
pub(super) async fn configure(
    surface: &wgpu::Surface<'_>,
    device: &wgpu::Device,
    config: &wgpu::SurfaceConfiguration,
) -> Result<(), String> {
    let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
    surface.configure(device, config);
    match validation.pop().await {
        Some(error) => Err(format!("Could not configure the window surface: {error}")),
        None => Ok(()),
    }
}

impl Renderer {
    /// Re-query the window on restoration. The scene pipelines keep their
    /// original format even if the monitor's preferred channel order changes.
    pub(super) fn configure_window(&mut self) -> Result<(), String> {
        if self.recovery.lost {
            self.surface = self.instance.create_surface(self.window.clone()).map_err(|e| e.to_string())?;
            self.recovery.lost = false;
        }
        let caps = self.surface.get_capabilities(&self.adapter);
        if !caps.formats.contains(&self.frame_format) {
            self.config.format = formats(&caps.formats)?.0;
        } else {
            self.config.format = self.frame_format;
        }
        self.config.alpha_mode = alpha_mode(&caps.alpha_modes)?;
        self.config.usage = Usage::RENDER_ATTACHMENT | (caps.usages & Usage::COPY_SRC);
        self.config.view_formats =
            self.ui_format.filter(|_| self.config.format == self.frame_format).into_iter().collect();
        // Native wgpu resolves a popped validation scope synchronously.
        pollster::block_on(configure(&self.surface, &self.device, &self.config))
            .inspect_err(|_| self.recovery.lost = true)?;
        self.present_modes = caps.present_modes;
        self.recovery.requested = false;
        self.recovery.retry = None;
        self.reconfigurations += 1;
        self.presenter = None;
        Ok(())
    }

    pub(super) fn acquire(&mut self) -> Acquisition {
        use Acquisition::*;
        if self.force_offscreen {
            return Unavailable;
        }
        let now = Instant::now();
        if !self.recovery.ready(now) {
            return Unavailable;
        }
        if self.recovery.requested {
            let size = self.window.inner_size();
            if size.width == 0 || size.height == 0 {
                self.recovery.failed(now);
                return Unavailable;
            }
            let layout = self.size();
            self.resize(size.width, size.height);
            if self.size() != layout {
                // Leave reconfiguration pending until the app has rebuilt
                // its viewports, projection and UI for the new target.
                return Resized;
            }
            if let Err(e) = self.configure_window() {
                log::warn!("Window reconfiguration failed: {e}");
                self.recovery.failed(now);
                return Unavailable;
            }
        }
        use wgpu::CurrentSurfaceTexture::*;
        match self.surface.get_current_texture() {
            Success(f) => Window(f),
            Suboptimal(f) => {
                if self.recovery.suboptimal(now) {
                    let size = self.window.inner_size();
                    let max = self.device.limits().max_texture_dimension_2d;
                    self.recovery.requested = (size.width.min(max), size.height.min(max)) != self.size();
                }
                Window(f)
            }
            Lost => {
                self.recovery.lost = true;
                self.recovery.failed(now);
                Unavailable
            }
            Outdated => {
                self.recovery.requested = true;
                Unavailable
            }
            _ => Unavailable, // Occluded or timed out. Keep draining uploads.
        }
    }

    pub(super) fn indirect_target(&mut self) -> &wgpu::Texture {
        self.offscreen.get_or_insert_with(|| {
            self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("copyable scene"),
                size: wgpu::Extent3d { width: self.config.width, height: self.config.height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.frame_format,
                usage: Usage::RENDER_ATTACHMENT | Usage::COPY_SRC | Usage::TEXTURE_BINDING,
                view_formats: self.ui_format.as_slice(),
                texture_binding_view_dimension: None,
            })
        })
    }
}

/// Only the final presentation pipeline depends on the surface format.
pub(super) struct Presenter {
    pipeline: wgpu::RenderPipeline,
}

impl Presenter {
    pub fn new(device: &wgpu::Device, format: Format) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("presentation"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("present scene"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("fullscreen"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(if format.has_srgb_suffix() { "linear" } else { "encoded" }),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        Self { pipeline }
    }

    pub fn draw(
        &self,
        device: &wgpu::Device,
        source: &wgpu::TextureView,
        window: &wgpu::Texture,
        encoder: &mut super::submission::Recording,
    ) {
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("scene for presentation"),
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(source) }],
        });
        {
            let view = window.create_view(&Default::default());
            let mut pass = encoder.begin(
                super::submission::Phase::Present,
                wgpu::RenderPassDescriptor {
                    label: Some("present scene"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    timestamp_writes: None,
                    depth_stencil_attachment: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                },
            );
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &group, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Format::*;
    #[test]
    fn prefer_native_srgb_and_read_only_four_byte_formats() {
        assert_eq!(formats(&[Bgra8Unorm, Rgba8UnormSrgb]), Ok((Rgba8UnormSrgb, Rgba8UnormSrgb)));
        assert_eq!(formats(&[Bgra8Unorm]), Ok((Bgra8Unorm, Rgba8UnormSrgb)));
        assert!(formats(&[Rgba16Float]).is_err());
        assert!(formats(&[]).is_err());
        assert!(bgra(Bgra8UnormSrgb) && !bgra(Rgba8UnormSrgb));
        let module = naga::front::wgsl::parse_str(SHADER).unwrap();
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .unwrap();
    }

    #[test]
    fn inactive_surfaces_back_off_and_recover_on_resize() {
        let mut state = Recovery::default();
        let start = Instant::now();
        assert!(state.suboptimal(start));
        assert!(!state.suboptimal(start + Duration::from_millis(16)));
        assert!(state.suboptimal(start + Duration::from_secs(1)));
        state.failed(start);
        assert!(!state.lost);
        assert!(!state.ready(start + Duration::from_millis(10)));
        assert!(state.ready(start + Duration::from_millis(250)));
        state.resize(0, 240);
        assert!(!state.ready(start + Duration::from_secs(20)));
        state.lost = true;
        state.resize(320, 240);
        assert!(state.lost && state.requested && state.ready(start));
        use CompositeAlphaMode::*;
        assert_eq!(alpha_mode(&[Inherit, Opaque]), Ok(Opaque));
        assert_eq!(alpha_mode(&[Inherit]), Ok(Inherit));
        assert!(alpha_mode(&[]).is_err());
    }

    #[test]
    fn use_a_copyable_image_only_for_frames_that_need_one() {
        let mut config = wgpu::SurfaceConfiguration {
            width: 1920,
            height: 1080,
            usage: Usage::RENDER_ATTACHMENT,
            format: Rgba8UnormSrgb,
            alpha_mode: wgpu::CompositeAlphaMode::Auto,
            present_mode: wgpu::PresentMode::AutoVsync,
            desired_maximum_frame_latency: 2,
            view_formats: vec![],
            color_space: Default::default(),
        };
        assert!(!intermediate(&config, Rgba8UnormSrgb, false));
        assert!(intermediate(&config, Rgba8UnormSrgb, true));
        config.usage |= Usage::COPY_SRC;
        assert!(!intermediate(&config, Rgba8UnormSrgb, true));
        assert!(intermediate(&config, Bgra8UnormSrgb, false));
        config.format = Rgba8Unorm;
        assert!(intermediate(&config, Rgba8UnormSrgb, false));
    }

    #[test]
    fn readback_checks_padding_device_limit_and_overflow() {
        assert_eq!(read_layout(65, 3, 1536), Ok((512, 1536)));
        assert!(read_layout(65, 3, 1535).is_err());
        assert!(read_layout(0, 1, 1000).is_err());
        assert!(read_layout(u32::MAX, 100, u64::MAX).is_err());
        assert!(read_layout(65536, 65536, 1 << 30).is_err());
    }
}
