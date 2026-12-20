//! The Enhanced world: an HDR image per view, the stages that read the
//! finished opaque world, and the resolve into the frame. docs/graphics.md
//! has the pass order and who may read what.
//!
//! Every stage is a fragment pass over one triangle. No compute shaders or
//! storage textures, so the renderer keeps its present device requirements.

// The stages start empty. Drop this with the last of them.
#![allow(dead_code)]

mod bloom;
mod occlusion;
mod shafts;

use super::{
    DEPTH_FORMAT, FrameParams, Globals, Phase, Quality, RenderStats, Renderer, Viewport, edges,
    quality::Effects,
    submission::{Pass, Recording},
};

pub(super) const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The most passes a view's stages record, for the GPU timer.
pub(super) const PASSES: u32 = 24;

/// The HDR image must be drawn to, blended into, filtered and copied.
pub(super) fn supported(adapter: &wgpu::Adapter) -> bool {
    use wgpu::{TextureFormatFeatureFlags as F, TextureUsages as U};
    let color = adapter.get_texture_format_features(FORMAT);
    let depth = adapter.get_texture_format_features(DEPTH_FORMAT);
    let copied = U::RENDER_ATTACHMENT | U::TEXTURE_BINDING | U::COPY_SRC | U::COPY_DST;
    color.allowed_usages.contains(copied)
        && color.flags.contains(F::FILTERABLE | F::BLENDABLE)
        && depth.allowed_usages.contains(copied)
}

/// One view's place in the frame and what it has to draw.
pub(super) struct WorldView<'a> {
    pub slot: usize,
    pub vp: Viewport,
    /// The frame, or the scene under a blurred menu.
    pub output: &'a wgpu::TextureView,
    pub load: wgpu::LoadOp<wgpu::Color>,
    pub clear: wgpu::LoadOp<wgpu::Color>,
    pub lines: u32,
    pub glowing: bool,
}

/// The uniforms every stage and material reads, for an Enhanced view.
pub(super) fn inputs(p: &FrameParams, globals: &mut Globals) {
    let e = p.effects;
    globals.detail = [f32::from(e.foliage), e.surfaces.level(), e.water.level(), f32::from(e.colored_light)];
    globals.stages = [e.ambient_occlusion.level(), e.bloom.level(), e.light_shafts.level(), super::air::detail(p)];
    if globals.stages[3] > 0.0 {
        globals.end_flash = super::air::inputs(p);
    }
    // A light breeze that rain strengthens, from the west-north-west.
    let wet = if p.dimension.has_sky() { p.rain } else { 0.0 };
    globals.wind = [0.928, 0.371, 0.35 + 0.65 * wet, wet];
    globals.hue = super::hue::eye(p.camera);
}

/// A view's images, the size of its rectangle.
#[derive(Clone)]
struct Images {
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    /// Copies of both once the opaque world is done.
    opaque: (wgpu::TextureView, wgpu::TextureView),
    size: [u32; 2],
}

/// What the stages build their passes from.
pub(super) struct Kit {
    pub device: wgpu::Device,
    /// Group 0 is the view's, group 1 two images (fullscreen.wgsl).
    layout: wgpu::PipelineLayout,
    images: wgpu::BindGroupLayout,
}

impl Kit {
    fn new(device: &wgpu::Device, view: &wgpu::BindGroupLayout) -> Self {
        let entry = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let images = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("stage images"),
            entries: &[entry(0), entry(1)],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stage"),
            bind_group_layouts: &[Some(view), Some(&images)],
            immediate_size: 0,
        });
        Self { device: device.clone(), layout, images }
    }

    /// A pipeline over the whole target from `fs` of a stage's shader.
    pub fn pipeline(
        &self,
        label: &str,
        wgsl: &'static str,
        fs: &str,
        format: wgpu::TextureFormat,
        blend: Option<wgpu::BlendState>,
    ) -> wgpu::RenderPipeline {
        let module = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some(label),
            source: wgpu::ShaderSource::Wgsl(wgsl.into()),
        });
        self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_full"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(fs),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    /// An image a stage draws into and a later pass samples.
    pub fn image(&self, label: &str, [width, height]: [u32; 2], format: wgpu::TextureFormat) -> wgpu::TextureView {
        use wgpu::TextureUsages as U;
        self.device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: U::RENDER_ATTACHMENT | U::TEXTURE_BINDING | U::COPY_SRC | U::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&Default::default())
    }

    /// Group 1: `image` and `second` in fullscreen.wgsl.
    pub fn bind(&self, image: &wgpu::TextureView, second: &wgpu::TextureView) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stage images"),
            layout: &self.images,
            entries: &[image, second]
                .map(wgpu::BindingResource::TextureView)
                .into_iter()
                .enumerate()
                .map(|(i, resource)| wgpu::BindGroupEntry { binding: i as u32, resource })
                .collect::<Vec<_>>(),
        })
    }
}

/// One view's stage inputs.
pub(super) struct Stage<'a> {
    pub kit: &'a Kit,
    /// Group 0: globals, sun maps, the opaque world's copies.
    pub scene: &'a wgpu::BindGroup,
    /// The HDR image as it stands, `size` pixels from 0, 0.
    pub color: &'a wgpu::TextureView,
    pub size: [u32; 2],
    /// The split-screen view. A stage keeps images per slot, since their
    /// sizes can differ by a pixel.
    pub slot: usize,
    pub effects: Effects,
}

impl Stage<'_> {
    /// A pass over the whole of `target`, with group 0 bound.
    pub fn pass<'e>(
        &self,
        encoder: &'e mut Recording,
        phase: Phase,
        target: &wgpu::TextureView,
        load: wgpu::LoadOp<wgpu::Color>,
    ) -> Pass<'e> {
        let mut pass = color_pass(encoder, phase, target, load);
        pass.set_bind_group(0, self.scene, &[]);
        pass
    }
}

fn color_pass<'e>(
    encoder: &'e mut Recording,
    phase: Phase,
    target: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> Pass<'e> {
    encoder.begin(
        phase,
        wgpu::RenderPassDescriptor {
            label: Some("stage"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        },
    )
}

pub(super) struct Post {
    kit: Kit,
    views: Vec<Images>,
    occlusion: occlusion::Occlusion,
    shafts: shafts::Shafts,
    bloom: bloom::Bloom,
    resolve: wgpu::RenderPipeline,
    black: wgpu::TextureView,
}

pub(super) const RESOLVE_WGSL: &str = view_shader!("passes", "scene", "fullscreen", "resolve");

impl Post {
    fn new(device: &wgpu::Device, view: &wgpu::BindGroupLayout, output: wgpu::TextureFormat) -> Self {
        let kit = Kit::new(device, view);
        Self {
            occlusion: occlusion::Occlusion::new(&kit),
            shafts: shafts::Shafts::new(&kit),
            bloom: bloom::Bloom::new(&kit),
            resolve: kit.pipeline("resolve", RESOLVE_WGSL, "fs_resolve", output, None),
            // wgpu clears an image before its first read.
            black: kit.image("no bloom", [1, 1], FORMAT),
            views: Vec::new(),
            kit,
        }
    }

    /// Drop the full-size images and keep the compiled stages.
    pub fn release(&mut self) {
        if !self.views.is_empty() {
            self.views.clear();
            self.occlusion.release();
            self.shafts.release();
            self.bloom.release();
        }
    }

    fn images(&mut self, slot: usize, size: [u32; 2]) -> Images {
        let make = |kit: &Kit| Images {
            color: kit.image("world colour", size, FORMAT),
            depth: kit.image("world depth", size, DEPTH_FORMAT),
            opaque: (kit.image("opaque colour", size, FORMAT), kit.image("opaque depth", size, DEPTH_FORMAT)),
            size,
        };
        if slot >= self.views.len() {
            self.views.push(make(&self.kit));
        } else if self.views[slot].size != size {
            self.views[slot] = make(&self.kit);
        }
        self.views[slot].clone()
    }
}

fn copy(encoder: &mut Recording, from: &wgpu::TextureView, to: &wgpu::TextureView) {
    encoder.commands.copy_texture_to_texture(
        from.texture().as_image_copy(),
        to.texture().as_image_copy(),
        to.texture().size(),
    );
}

impl Renderer {
    /// The world through the Enhanced effects, into the view's rectangle.
    pub(super) fn draw_effects(
        &mut self,
        encoder: &mut Recording,
        stats: &mut RenderStats,
        p: &FrameParams,
        world: WorldView<'_>,
    ) {
        let WorldView { slot, vp, output, load, clear, .. } = world;
        let size = [vp.width, vp.height];
        let local = Viewport { x: 0, y: 0, ..vp };
        let mut post =
            self.post.take().unwrap_or_else(|| Post::new(&self.device, self.views.layout(), self.frame_format));
        let images = post.images(slot, size);
        self.views.set_scene(&self.device, Some(&images.opaque));
        // Smoothing filters the world into the HDR image before the hands,
        // which stay sharp, and before light spreads over the edges.
        let target = if p.edge_smoothing {
            self.edges
                .get_or_insert_with(|| edges::Edges::new(&self.device, FORMAT))
                .prepare(&self.device, &self.queue, &images.color, &images.depth, local)
                .clone()
        } else {
            if let Some(edges) = &mut self.edges {
                edges.release();
            }
            images.color.clone()
        };
        let depth = |load, store| wgpu::RenderPassDepthStencilAttachment {
            view: &images.depth,
            depth_ops: Some(wgpu::Operations { load, store }),
            stencil_ops: None,
        };
        {
            let depth = depth(wgpu::LoadOp::Clear(0.0), wgpu::StoreOp::Store);
            let mut pass = world_pass(encoder, Phase::Opaque, &target, clear, depth);
            self.draw_solid(&mut pass, stats);
        }
        copy(encoder, &images.depth, &images.opaque.1);
        let stage = Stage { kit: &post.kit, scene: &self.views.scene, color: &target, size, slot, effects: p.effects };
        if p.effects.ambient_occlusion != Quality::Off {
            post.occlusion.draw(encoder, &stage);
        }
        copy(encoder, &target, &images.opaque.0);
        {
            let depth = depth(wgpu::LoadOp::Load, wgpu::StoreOp::Store);
            let mut pass = world_pass(encoder, Phase::Translucent, &target, wgpu::LoadOp::Load, depth);
            self.draw_over(&mut pass, stats, &self.views.scene, &world);
        }
        if p.effects.light_shafts != Quality::Off && self.sun.shining {
            post.shafts.draw(encoder, &stage);
        }
        if p.edge_smoothing {
            let edges = self.edges.as_ref().unwrap();
            drop(edges.finish(encoder, &images.color, None, local, clear));
        }
        if p.hand.is_some() {
            // Hands never touch the world, so they get a fresh depth image
            // in the upper half of its range, as `draw_plain` gives them.
            let depth = depth(wgpu::LoadOp::Clear(0.0), wgpu::StoreOp::Discard);
            let mut pass = world_pass(encoder, Phase::Hands, &images.color, wgpu::LoadOp::Load, depth);
            pass.set_viewport(0.0, 0.0, vp.width as f32, vp.height as f32, 0.5, 1.0);
            self.draw_held(&mut pass);
        }
        let stage = Stage { color: &images.color, ..stage };
        let glow = match p.effects.bloom {
            Quality::Off => None,
            _ => post.bloom.draw(encoder, &stage),
        };
        let images = post.kit.bind(&images.color, glow.unwrap_or(&post.black));
        {
            let mut pass = color_pass(encoder, Phase::Resolve, output, load);
            pass.set_viewport(vp.x as f32, vp.y as f32, vp.width as f32, vp.height as f32, 0.0, 1.0);
            pass.set_scissor_rect(vp.x, vp.y, vp.width, vp.height);
            pass.set_bind_group(0, &self.views.world.group, &[]);
            pass.set_bind_group(1, &images, &[]);
            pass.set_pipeline(&post.resolve);
            pass.draw(0..3, 0..1);
        }
        self.post = Some(post);
    }
}

fn world_pass<'e>(
    encoder: &'e mut Recording,
    phase: Phase,
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
    depth: wgpu::RenderPassDepthStencilAttachment<'_>,
) -> Pass<'e> {
    encoder.begin(
        phase,
        wgpu::RenderPassDescriptor {
            label: Some("world"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: Some(depth),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        },
    )
}

#[cfg(test)]
mod tests {
    /// Every stage's shader against the globals and images it is given.
    #[test]
    fn stage_shaders_parse_and_validate() {
        for (name, source) in [
            ("occlusion", super::occlusion::WGSL),
            ("shafts", super::shafts::WGSL),
            ("bloom", super::bloom::WGSL),
            ("resolve", super::RESOLVE_WGSL),
        ] {
            let module =
                naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(source)));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                .validate(&module)
                .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(source)));
        }
    }
}
