//! v1.14 Track 9: the world through a creeper's, a spider's or an
//! enderman's eyes (Java's `creeper`, `spider` and `invert` post effects),
//! for a spectator watching through one. The world is drawn into
//! [`SpectatorView::prepare`]'s target instead of the frame, and full-screen
//! passes ([`SpectatorView::finish`]) bring it onto the frame before the
//! HUD, or into the menu blur's scene under a menu that blurs.
//!
//! Nothing here is made before the first such view, and the targets go
//! with the last one. As in the menu blur, colours are read and written
//! as sRGB values where the adapter lets an sRGB image be viewed so.

use super::Viewport;
use super::submission::{Phase, Recording, Uploads};

/// `GameRenderer.checkEntityPostEffect`: how some mobs see.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpectatorEffect {
    Creeper,
    Spider,
    Invert,
}

/// Both shaders' uniform: the blur's direction and radius, whether the
/// targets hold linear light, and the view's rectangle.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    dir: [f32; 2],
    radius: f32,
    linear: f32,
    rect: [f32; 4],
}

/// Uniform slots are this far apart (wgpu's default dynamic offset alignment).
const STRIDE: u64 = 256;
/// The spider's blurs, `spider.json`'s: a lot around its eyes, a little in
/// the small ones; each across and then down.
const BLURS: [([f32; 2], f32); 4] = [([1.0, 0.0], 15.0), ([0.0, 1.0], 15.0), ([1.0, 0.0], 7.0), ([0.0, 1.0], 7.0)];

/// One image of the window's size: as the world draws in it, and as the
/// passes read and write it.
struct Target {
    drawn: wgpu::TextureView,
    passed: wgpu::TextureView,
}

/// The blurred copies a spider's view is put together from.
struct Blurred {
    /// Halfway: blurred across but not down yet.
    across: Target,
    soft: Target,
    softer: Target,
    /// `across`, read for each second blur pass.
    read_across: [wgpu::BindGroup; 2],
    eyes: wgpu::BindGroup,
}

struct Targets {
    size: (u32, u32),
    scene: Target,
    /// The scene, read for each first blur pass (and by the last pass,
    /// which only needs the rectangle).
    read_scene: [wgpu::BindGroup; 2],
    blurred: Option<Blurred>,
}

pub(super) struct SpectatorView {
    creeper: wgpu::RenderPipeline,
    invert: wgpu::RenderPipeline,
    spider: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    eyes_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniforms: wgpu::Buffer,
    /// The frame's format, which the world draws in, and the passes' own.
    formats: (wgpu::TextureFormat, wgpu::TextureFormat),
    targets: Option<Targets>,
    /// Whether this frame has such a view.
    used: bool,
}

impl SpectatorView {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, pass_format: wgpu::TextureFormat) -> Self {
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("spectator view layout"),
            entries: &[
                texture(0),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<Params>() as u64),
                    },
                    count: None,
                },
            ],
        });
        let eyes_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("spider eyes layout"),
            entries: &[texture(0), texture(1)],
        });
        let shader = |label, source: &'static str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            })
        };
        let view = shader("spectator view shader", include_str!("shaders/spectator_view.wgsl"));
        let blur = shader("spectator blur shader", include_str!("shaders/blur.wgsl"));
        let pipeline =
            |module: &wgpu::ShaderModule, vertex: &str, fragment: &str, groups: &[Option<&wgpu::BindGroupLayout>]| {
                let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                    label: Some("spectator view pipeline layout"),
                    bind_group_layouts: groups,
                    immediate_size: 0,
                });
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some(fragment),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module,
                        entry_point: Some(vertex),
                        compilation_options: Default::default(),
                        buffers: &[],
                    },
                    primitive: Default::default(),
                    depth_stencil: None,
                    multisample: Default::default(),
                    fragment: Some(wgpu::FragmentState {
                        module,
                        entry_point: Some(fragment),
                        compilation_options: Default::default(),
                        targets: &[Some(wgpu::ColorTargetState {
                            format: pass_format,
                            blend: None,
                            write_mask: wgpu::ColorWrites::ALL,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            };
        Self {
            creeper: pipeline(&view, "vs_view", "fs_creeper", &[Some(&layout)]),
            invert: pipeline(&view, "vs_view", "fs_invert", &[Some(&layout)]),
            spider: pipeline(&view, "vs_view", "fs_spider", &[Some(&layout), Some(&eyes_layout)]),
            blur: pipeline(&blur, "vs_full", "fs_blur", &[Some(&layout)]),
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                label: Some("spectator view sampler"),
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                ..Default::default()
            }),
            uniforms: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("spectator view uniforms"),
                size: STRIDE * BLURS.len() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
            layout,
            eyes_layout,
            formats: (format, pass_format),
            targets: None,
            used: false,
        }
    }

    /// The image to draw the world in, at the window's `size`, for a view
    /// at `vp` with `effect`.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &Uploads,
        size: (u32, u32),
        vp: Viewport,
        effect: SpectatorEffect,
    ) -> wgpu::TextureView {
        self.used = true;
        let mut targets = self.targets.take().filter(|t| t.size == size).unwrap_or_else(|| {
            let scene = self.target(device, size);
            let read_scene = [0, 2].map(|slot| self.read(device, &scene.passed, slot));
            Targets { size, scene, read_scene, blurred: None }
        });
        if effect == SpectatorEffect::Spider && targets.blurred.is_none() {
            targets.blurred = Some(self.blurred(device, size));
        }
        let linear = f32::from(self.formats.1.has_srgb_suffix());
        let rect = [vp.x, vp.y, vp.x + vp.width, vp.y + vp.height].map(|v| v as f32);
        for (slot, (dir, radius)) in BLURS.into_iter().enumerate() {
            let params = Params { dir, radius, linear, rect };
            queue.write_buffer(&self.uniforms, slot as u64 * STRIDE, bytemuck::bytes_of(&params));
        }
        let drawn = targets.scene.drawn.clone();
        self.targets = Some(targets);
        drawn
    }

    fn target(&self, device: &wgpu::Device, (w, h): (u32, u32)) -> Target {
        let (format, pass) = self.formats;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("spectator view"),
            size: wgpu::Extent3d { width: w.max(1), height: h.max(1), depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: if pass == format { &[] } else { std::slice::from_ref(&self.formats.1) },
            texture_binding_view_dimension: None,
        });
        Target {
            drawn: texture.create_view(&Default::default()),
            passed: texture.create_view(&wgpu::TextureViewDescriptor { format: Some(pass), ..Default::default() }),
        }
    }

    fn read(&self, device: &wgpu::Device, view: &wgpu::TextureView, slot: u64) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("spectator view read"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.uniforms,
                        offset: slot * STRIDE,
                        size: wgpu::BufferSize::new(std::mem::size_of::<Params>() as u64),
                    }),
                },
            ],
        })
    }

    fn blurred(&self, device: &wgpu::Device, size: (u32, u32)) -> Blurred {
        let [across, soft, softer] = std::array::from_fn(|_| self.target(device, size));
        let read_across = [1, 3].map(|slot| self.read(device, &across.passed, slot));
        let eyes = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("spider eyes"),
            layout: &self.eyes_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&soft.passed) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&softer.passed) },
            ],
        });
        Blurred { across, soft, softer, read_across, eyes }
    }

    /// Brings the world drawn since [`Self::prepare`] onto `out`, a view in
    /// the passes' format, within `vp`.
    pub fn finish(
        &self,
        encoder: &mut Recording,
        effect: SpectatorEffect,
        out: &wgpu::TextureView,
        vp: Viewport,
        load: wgpu::LoadOp<wgpu::Color>,
    ) {
        let Some(t) = &self.targets else { return };
        let mut pass = |pipeline, groups: &[&wgpu::BindGroup], view, load| {
            let mut pass = encoder.begin(
                Phase::SpectatorView,
                wgpu::RenderPassDescriptor {
                    label: Some("spectator view"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                },
            );
            pass.set_viewport(vp.x as f32, vp.y as f32, vp.width as f32, vp.height as f32, 0.0, 1.0);
            pass.set_scissor_rect(vp.x, vp.y, vp.width, vp.height);
            pass.set_pipeline(pipeline);
            for (i, group) in groups.iter().enumerate() {
                pass.set_bind_group(i as u32, *group, &[]);
            }
            pass.draw(0..3, 0..1);
        };
        let scene = &t.read_scene[0];
        match (effect, &t.blurred) {
            (SpectatorEffect::Spider, Some(b)) => {
                for (i, to) in [&b.softer, &b.soft].into_iter().enumerate() {
                    pass(&self.blur, &[&t.read_scene[i]], &b.across.passed, wgpu::LoadOp::Load);
                    pass(&self.blur, &[&b.read_across[i]], &to.passed, wgpu::LoadOp::Load);
                }
                pass(&self.spider, &[scene, &b.eyes], out, load);
            }
            (SpectatorEffect::Invert, _) => pass(&self.invert, &[scene], out, load),
            _ => pass(&self.creeper, &[scene], out, load),
        }
    }

    /// At the frame's end: a frame without such a view gives the images up.
    pub fn end_frame(&mut self) {
        if !std::mem::take(&mut self.used) {
            self.targets = None;
        }
    }
}

#[cfg(test)]
mod tests {
    const SHADER: &str = include_str!("shaders/spectator_view.wgsl");

    /// The numbers of Java 26.4.1's `post_effect/{creeper,spider,invert}.json`
    /// and the shaders they name (`bits.fsh`, `color_convolve.fsh`).
    #[test]
    fn the_effects_have_javas_numbers() {
        for line in [
            "const LUMA: vec3<f32> = vec3<f32>(0.3, 0.59, 0.11);",
            "const MOSAIC: f32 = 4.0;",
            "const LEVELS: f32 = 16.0;",
            "saturated(vec3<f32>(0.0, bright, 0.0), 1.8)",
            "saturated(floor(green * LEVELS) / LEVELS, 1.5)",
            "mix(c, 1.0 - c, 0.8)",
            "Eye(vec2<f32>(1.25, 2.0), vec2<f32>(-0.125, -0.1), 0.0, whole, vec4<f32>(0.1, 0.1, 0.9, 0.9))",
            "Eye(vec2<f32>(2.35, 4.2), vec2<f32>(-1.1, -1.5), -EIGHTH, slit, small)",
            "Eye(vec2<f32>(2.35, 4.2), vec2<f32>(0.45, -4.45), EIGHTH, slit, small)",
            "Eye(vec2<f32>(2.35, 2.35), vec2<f32>(-0.385, -1.29), 0.0, whole, small)",
            "Eye(vec2<f32>(2.35, 2.35), vec2<f32>(-0.965, -1.29), 0.0, whole, small)",
            "written(color * vec3<f32>(1.0, 0.8, 0.8))",
        ] {
            assert!(SHADER.contains(line), "spectator_view.wgsl no longer has: {line}");
        }
        assert_eq!(super::BLURS.map(|b| b.1), [15.0, 15.0, 7.0, 7.0]);
        assert_eq!(std::mem::size_of::<super::Params>(), 32);
    }
}
