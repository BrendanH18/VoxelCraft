//! The Enhanced world: an HDR image per view, the stages that read the
//! finished opaque world, and the resolve into the frame. docs/graphics.md
//! has the pass order and who may read what.
//!
//! Every stage is a fragment pass over one triangle. No compute shaders or
//! storage textures, so the renderer keeps its present device requirements.

mod bloom;
pub(super) mod clouds;
pub(super) mod contact;
pub(super) mod exposure;
mod focus;
pub(super) mod haze;
mod lens;
mod mist;
mod motion;
mod occlusion;
pub(super) mod reflections;
mod shafts;
pub(super) mod temporal;
mod tint;

use super::{
    DEPTH_FORMAT, FrameParams, Globals, Phase, Quality, RenderStats, Renderer, Viewport, edges,
    quality::Effects,
    submission::{Pass, Recording},
};

/// Half of a view, with a column or row for an odd pixel.
fn half(size: [u32; 2]) -> [u32; 2] {
    size.map(|n| n.div_ceil(2).max(1))
}

pub(super) const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// The most passes a view records, for the GPU timer: the opaque world,
/// the translucent world, the hands and the resolve, then each stage's own.
pub(super) const PASSES: u32 = 4
    + occlusion::PASSES
    + contact::PASSES
    + tint::PASSES
    + reflections::PASSES
    + clouds::PASSES
    + shafts::PASSES
    + mist::PASSES
    + haze::PASSES
    + temporal::PASSES
    + focus::PASSES
    + motion::PASSES
    + bloom::PASSES
    + exposure::PASSES
    + lens::PASSES;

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
    let wet = if p.dimension.can_have_weather() { p.rain } else { 0.0 };
    globals.wind = [0.928, 0.371, 0.35 + 0.65 * wet, wet];
    globals.hue = super::hue::eye(p.camera);
    // Round 2's settings: a level is 0 off, 1 Medium, 2 High; a switch 0
    // or 1. Nothing reads them until a track's stage or material does.
    globals.levels =
        [e.screen_reflections.level(), e.volumetric_clouds.level(), e.volumetric_fog.level(), e.temporal.level()];
    globals.switches = [
        f32::from(e.dynamic_lights),
        f32::from(e.particles),
        f32::from(e.contact_shadows),
        f32::from(e.colored_shadows),
    ];
    globals.camera =
        [f32::from(e.eye_adaptation), e.motion_blur.level(), e.depth_of_field.level(), f32::from(e.lens_flare)];
    globals.look = [e.color_grading.level(), f32::from(e.heat_haze), p.render_scale, 0.0];
    // Each track fills its own two `extra` slots from `p.look`; the temporal
    // effects' start at zero and `Renderer::temporal_inputs` fills them.

    reflections::track_inputs(p, globals);

    haze::track_inputs(p, globals);

    clouds::track_inputs(p, globals);

    exposure::track_inputs(p, globals);

    super::lights::track_inputs(p, globals);

    super::surface::track_inputs(p, globals);

    contact::track_inputs(p, globals);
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

/// What a stage's group 1 holds after fullscreen.wgsl's `image` and
/// `second`, from binding 2, for [`Kit::layout`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(dead_code, reason = "for the round-2 stages; the first to use each variant keeps it")]
pub(super) enum Input {
    /// `texture_2d<f32>`, filterable.
    Image,
    /// `texture_depth_2d`.
    Depth,
    /// A filtering `sampler`.
    Sampler,
    /// `texture_3d<f32>`, filterable.
    Volume,
}

/// Group 1's room in a stage's pipeline, as [textures, samplers]. With the
/// effects a device gives a shader stage 19 textures and 4 samplers
/// (`support::DevicePlan`). The view's group 0 takes 6 and 2, which leaves
/// 13 and 2 for group 1, fullscreen.wgsl's two images included.
const ROOM: [u32; 2] = [13, 2];

/// The textures and samplers of a group 1 with `more` after the two images.
fn room(more: &[Input]) -> [u32; 2] {
    let samplers = more.iter().filter(|&&input| input == Input::Sampler).count() as u32;
    [2 + more.len() as u32 - samplers, samplers]
}

/// A stage's group 1 and its pipeline layout, group 0 being the view's.
pub(super) struct Layout {
    group: wgpu::BindGroupLayout,
    pipeline: wgpu::PipelineLayout,
}

fn layout(device: &wgpu::Device, view: &wgpu::BindGroupLayout, label: &str, more: &[Input]) -> Layout {
    let [textures, samplers] = room(more);
    assert!(
        textures <= ROOM[0] && samplers <= ROOM[1],
        "{label}: group 1 has room for {} textures and {} samplers",
        ROOM[0],
        ROOM[1]
    );
    let texture = |sample_type| wgpu::BindingType::Texture {
        sample_type,
        view_dimension: wgpu::TextureViewDimension::D2,
        multisampled: false,
    };
    let entries: Vec<_> = [Input::Image, Input::Image]
        .iter()
        .chain(more)
        .enumerate()
        .map(|(binding, input)| wgpu::BindGroupLayoutEntry {
            binding: binding as u32,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: match input {
                Input::Image => texture(wgpu::TextureSampleType::Float { filterable: true }),
                Input::Depth => texture(wgpu::TextureSampleType::Depth),
                Input::Sampler => wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                Input::Volume => wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D3,
                    multisampled: false,
                },
            },
            count: None,
        })
        .collect();
    let group =
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: Some(label), entries: &entries });
    let pipeline = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &[Some(view), Some(&group)],
        immediate_size: 0,
    });
    Layout { group, pipeline }
}

/// What the stages build their passes from.
pub(super) struct Kit {
    pub device: wgpu::Device,
    view: wgpu::BindGroupLayout,
    /// Group 0 is the view's, group 1 two images (fullscreen.wgsl).
    images: Layout,
}

impl Kit {
    fn new(device: &wgpu::Device, view: &wgpu::BindGroupLayout) -> Self {
        Self { images: layout(device, view, "stage images", &[]), device: device.clone(), view: view.clone() }
    }

    /// A group 1 for a stage that reads more than two images: `image` and
    /// `second` at bindings 0 and 1, then `more` from binding 2, which the
    /// stage's shader declares after fullscreen.wgsl. Build its pipelines
    /// with [`Self::pipeline_in`] and its groups with [`Self::bind_in`].
    /// Panics past [`ROOM`].
    #[allow(dead_code, reason = "for the round-2 stages")]
    pub fn layout(&self, label: &str, more: &[Input]) -> Layout {
        layout(&self.device, &self.view, label, more)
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
        self.pipeline_in(&self.images, label, wgsl, fs, format, blend)
    }

    /// [`Self::pipeline`] over a group 1 from [`Self::layout`].
    pub fn pipeline_in(
        &self,
        layout: &Layout,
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
            layout: Some(&layout.pipeline),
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
        self.bind_in(&self.images, image, second, &[])
    }

    /// A group 1 of `layout`: the two images, then `more` in the order of
    /// the layout's inputs.
    pub fn bind_in(
        &self,
        layout: &Layout,
        image: &wgpu::TextureView,
        second: &wgpu::TextureView,
        more: &[wgpu::BindingResource<'_>],
    ) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stage images"),
            layout: &layout.group,
            entries: &[image, second]
                .map(wgpu::BindingResource::TextureView)
                .into_iter()
                .chain(more.iter().cloned())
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

/// A level's cameras can be submitted out of slot order. A skipped slot
/// may be a loading panel with no world images to allocate.
fn view_images<T>(
    views: &mut Vec<Option<T>>,
    slot: usize,
    fits: impl FnOnce(&T) -> bool,
    make: impl FnOnce() -> T,
) -> &mut T {
    if views.len() <= slot {
        views.resize_with(slot + 1, || None);
    }
    let view = &mut views[slot];
    if view.as_ref().is_some_and(|v| !fits(v)) {
        *view = None;
    }
    view.get_or_insert_with(make)
}

/// A panel can replace a single camera between two live ones. Closing
/// split screens removes the trailing slots, and leaving a world removes
/// them all. Neither operation moves another camera's images or history.
#[derive(Clone, Copy)]
enum ClosedViews {
    Slot(usize),
    From(usize),
}

impl ClosedViews {
    fn release<T: Default>(self, views: &mut Vec<T>) {
        match self {
            Self::Slot(slot) => {
                if let Some(view) = views.get_mut(slot) {
                    *view = T::default();
                }
            }
            Self::From(count) => views.truncate(count),
        }
    }
}

pub(super) struct Post {
    kit: Kit,
    views: Vec<Option<Images>>,
    occlusion: occlusion::Occlusion,
    contact: contact::Contact,
    tint: tint::Tint,
    reflections: reflections::Reflections,
    clouds: clouds::Clouds,
    shafts: shafts::Shafts,
    mist: mist::Mist,
    haze: haze::Haze,
    temporal: temporal::Temporal,
    focus: focus::Focus,
    motion: motion::Motion,
    bloom: bloom::Bloom,
    exposure: exposure::Exposure,
    lens: lens::Lens,
    resolve: wgpu::RenderPipeline,
    /// The resolve's group 1: the view, bloom, then eye adaptation's and
    /// lens flare's states.
    resolve_inputs: Layout,
    black: wgpu::TextureView,
}

pub(super) const RESOLVE_WGSL: &str =
    view_shader!("passes", "scene", "fullscreen", "camera", "exposure", "lens", "resolve");

impl Post {
    fn new(device: &wgpu::Device, view: &wgpu::BindGroupLayout, output: wgpu::TextureFormat) -> Self {
        let kit = Kit::new(device, view);
        let resolve_inputs = kit.layout("resolve", &[Input::Image, Input::Image]);
        Self {
            occlusion: occlusion::Occlusion::new(&kit),
            contact: contact::Contact::new(&kit),
            tint: tint::Tint::new(&kit),
            reflections: reflections::Reflections::new(&kit),
            clouds: clouds::Clouds::new(&kit),
            shafts: shafts::Shafts::new(&kit),
            mist: mist::Mist::new(&kit),
            haze: haze::Haze::new(&kit),
            temporal: temporal::Temporal::new(&kit),
            focus: focus::Focus::new(&kit),
            motion: motion::Motion::new(&kit),
            bloom: bloom::Bloom::new(&kit),
            exposure: exposure::Exposure::new(&kit),
            lens: lens::Lens::new(&kit),
            resolve: kit.pipeline_in(&resolve_inputs, "resolve", RESOLVE_WGSL, "fs_resolve", output, None),
            resolve_inputs,
            // wgpu clears an image before its first read.
            black: kit.image("no bloom", [1, 1], FORMAT),
            views: Vec::new(),
            kit,
        }
    }

    /// Drop the full-size images and keep the compiled stages.
    pub fn release(&mut self) {
        self.retain_views(0);
    }

    pub fn retain_views(&mut self, count: usize) {
        if self.views.len() > count {
            self.release_views(ClosedViews::From(count));
        }
    }

    pub fn change_level(&mut self, slot: usize, next: Option<Effects>) {
        let closed = ClosedViews::Slot(slot);
        let Some(effects) = next else {
            self.release_views(closed);
            return;
        };
        // The old sun atlas is gone. Keep size-matched render targets
        // for the new level. Only active camera shaders see the cut, so
        // discard the histories of any that will miss it.
        self.tint.release(closed);
        if !effects.eye_adaptation {
            self.exposure.release(closed);
        }
        if !effects.lens_flare {
            self.lens.release(closed);
        }
        if effects.depth_of_field == Quality::Off {
            self.focus.release(closed);
        }
    }

    fn release_views(&mut self, closed: ClosedViews) {
        closed.release(&mut self.views);
        self.occlusion.release(closed);
        self.tint.release(closed);
        self.reflections.release(closed);
        self.clouds.release(closed);
        self.shafts.release(closed);
        self.mist.release(closed);
        self.haze.release(closed);
        self.temporal.release(closed);
        self.focus.release(closed);
        self.motion.release(closed);
        self.bloom.release(closed);
        self.exposure.release(closed);
        self.lens.release(closed);
    }

    #[cfg(all(test, target_os = "linux"))]
    pub fn target(&self, slot: usize) -> Option<&wgpu::TextureView> {
        Some(&self.views.get(slot)?.as_ref()?.color)
    }

    fn images(&mut self, slot: usize, size: [u32; 2]) -> Images {
        let make = |kit: &Kit| Images {
            color: kit.image("world colour", size, FORMAT),
            depth: kit.image("world depth", size, DEPTH_FORMAT),
            opaque: (kit.image("opaque colour", size, FORMAT), kit.image("opaque depth", size, DEPTH_FORMAT)),
            size,
        };
        view_images(&mut self.views, slot, |i| i.size == size, || make(&self.kit)).clone()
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
        // The world's images are Render Scale's share of the view, and
        // temporal smoothing brings them to `full` before the hands.
        let full = [vp.width, vp.height];
        let local = temporal::drawn_viewport(p, vp);
        let size = [local.width, local.height];
        let mut post =
            self.post.take().unwrap_or_else(|| Post::new(&self.device, self.views.layout(), self.frame_format));
        let images = post.images(slot, size);
        self.views.set_scene(&self.device, Some(&images.opaque));
        // Smoothing filters the world into the HDR image before the hands,
        // which stay sharp, and before light spreads over the edges.
        // Temporal smoothing smooths the edges itself, so the filter is off.
        let smoothing = p.edge_smoothing && p.effects.temporal == Quality::Off;
        let target = if smoothing {
            self.edges
                .get_or_insert_with(|| edges::Edges::new(&self.device, FORMAT))
                .prepare(&self.device, &self.queue, slot, &images.color, &images.depth, local)
                .clone()
        } else {
            if let Some(edges) = &mut self.edges {
                edges.reset(slot);
            }
            images.color.clone()
        };
        let depth_in = |view, load, store| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations { load, store }),
            stencil_ops: None,
        };
        let depth = |load, store| depth_in(&images.depth, load, store);
        {
            let depth = depth(wgpu::LoadOp::Clear(0.0), wgpu::StoreOp::Store);
            let mut pass = world_pass(encoder, Phase::Opaque, &target, clear, depth);
            self.draw_solid(&mut pass, stats);
        }
        // From here a stage may read the opaque depth (`scene_depth`), and
        // from the colour copy on its colour (`scene_image`).
        copy(encoder, &images.depth, &images.opaque.1);
        let e = p.effects;
        let stage = Stage { kit: &post.kit, scene: &self.views.scene, color: &target, size, slot, effects: e };
        if e.ambient_occlusion != Quality::Off {
            post.occlusion.draw(encoder, &stage);
        }
        // Contact and coloured shadows read the sun share in the opaque
        // colour's alpha, so it is copied early for them too.
        let tint = self.sun.tint_map(slot);
        if self.sun.shining && (e.contact_shadows || e.colored_shadows) {
            copy(encoder, &target, &images.opaque.0);
            if let Some(map) = tint.filter(|_| e.colored_shadows) {
                post.tint.draw(encoder, &stage, map);
            }
            if e.contact_shadows {
                let tint = tint.map(|map| post.tint.group(&post.kit, slot, map));
                post.contact.draw(encoder, &stage, tint);
            }
        }
        copy(encoder, &target, &images.opaque.0);
        if e.screen_reflections != Quality::Off {
            post.reflections.draw(encoder, &stage);
        }
        // Volumetric clouds march here and draw in the box clouds' place
        // among the translucent world.
        if clouds::active(p) {
            self.clouds.volume = Some(post.clouds.draw(encoder, &stage));
        }
        {
            let depth = depth(wgpu::LoadOp::Load, wgpu::StoreOp::Store);
            let mut pass = world_pass(encoder, Phase::Translucent, &target, wgpu::LoadOp::Load, depth);
            self.draw_over(&mut pass, stats, &self.views.scene, &world);
        }
        if e.light_shafts != Quality::Off && self.sun.shining {
            post.shafts.draw(encoder, &stage);
        }
        if e.volumetric_fog != Quality::Off {
            post.mist.draw(encoder, &stage, &images.depth, self.hue.levels(slot), self.sun_supported);
        }
        if let Some(mode) = haze::mode(p, self.sun.shining) {
            post.haze.draw(encoder, &stage, mode, self.sun.shining);
        }
        if smoothing {
            let edges = self.edges.as_ref().unwrap();
            drop(edges.finish(encoder, slot, &images.color, None, local, clear));
        }
        let stage = Stage { color: &images.color, ..stage };
        // From here the image is the view's full size, and so is `Stage::size`;
        // the scene images stay at the drawn size (`g.screen.zw`).
        let (color, hands) = post.temporal.draw(encoder, &stage, &images, full);
        let stage = Stage { color: &color, size: full, ..stage };
        if e.depth_of_field != Quality::Off {
            post.focus.draw(encoder, &stage);
        }
        if e.motion_blur != Quality::Off && post.temporal.moving(slot) {
            post.motion.draw(encoder, &stage);
        }
        if p.hand.is_some() {
            // Hands never touch the world, so they get a fresh depth image
            // in the upper half of its range, as `draw_plain` gives them.
            let depth = depth_in(&hands, wgpu::LoadOp::Clear(0.0), wgpu::StoreOp::Discard);
            let mut pass = world_pass(encoder, Phase::Hands, &color, wgpu::LoadOp::Load, depth);
            pass.set_viewport(0.0, 0.0, vp.width as f32, vp.height as f32, 0.5, 1.0);
            self.draw_held(&mut pass);
        }
        let glow = match e.bloom {
            Quality::Off => None,
            _ => post.bloom.draw(encoder, &stage),
        };
        let adapted = if e.eye_adaptation { Some(post.exposure.draw(encoder, &stage)) } else { None };
        let seen = if e.lens_flare { Some(post.lens.draw(encoder, &stage)) } else { None };
        let camera = [adapted, seen].map(|state| wgpu::BindingResource::TextureView(state.unwrap_or(&post.black)));
        let images = post.kit.bind_in(&post.resolve_inputs, &color, glow.unwrap_or(&post.black), &camera);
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
    #[test]
    fn half_size_covers_every_pixel() {
        assert_eq!(super::half([1280, 720]), [640, 360]);
        assert_eq!(super::half([1281, 1]), [641, 1]);
    }

    #[test]
    fn a_loading_panel_between_eyes_needs_no_images() {
        let mut views = Vec::new();
        super::view_images(&mut views, 0, |_| true, || 100);
        super::view_images(&mut views, 2, |_| true, || 200);
        assert_eq!(views, [Some(100), None, Some(200)]);
        super::view_images(&mut views, 1, |_| true, || 300);
        super::view_images(&mut views, 2, |&size| size == 200, || panic!("valid images should be reused"));
        super::view_images(&mut views, 0, |&size| size == 90, || 90);
        assert_eq!(views, [Some(90), Some(300), Some(200)]);
        super::ClosedViews::Slot(1).release(&mut views);
        assert_eq!(views, [Some(90), None, Some(200)]);
        super::ClosedViews::From(1).release(&mut views);
        assert_eq!(views, [Some(90)]);
        super::ClosedViews::From(0).release(&mut views);
        assert!(views.is_empty());
    }

    /// Every stage's shader against the globals and images it is given.
    #[test]
    fn stage_shaders_parse_and_validate() {
        for (name, source) in [
            ("occlusion", super::occlusion::WGSL),
            ("shafts", super::shafts::WGSL),
            ("reflections", super::reflections::WGSL),
            ("contact and tint", super::contact::WGSL),
            ("mist", super::mist::WGSL),
            ("mist without sun maps", super::mist::FLAT_WGSL),
            ("haze", super::haze::WGSL),
            ("haze, lit", super::haze::LIT_WGSL),
            ("bloom", super::bloom::WGSL),
            ("volumetric clouds", super::clouds::WGSL),
            ("temporal", super::temporal::WGSL),
            ("motion", super::motion::WGSL),
            ("focus", super::focus::WGSL),
            ("exposure", super::exposure::WGSL),
            ("lens", super::lens::WGSL),
            ("resolve", super::RESOLVE_WGSL),
        ] {
            let module =
                naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(source)));
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                .validate(&module)
                .unwrap_or_else(|e| panic!("{name}: {}", e.emit_to_string(source)));
        }
    }

    /// Group 1's room is what the device plan leaves beside the view's
    /// group 0, and fullscreen.wgsl's two images count.
    #[test]
    fn group_one_fits_beside_the_view() {
        use super::super::{support, view};
        use super::Input::{Depth, Image, Sampler};
        let entries = view::Bindings::entries(true, true);
        let count = |sampler: bool| {
            let fragment = entries.iter().filter(|e| e.visibility.contains(wgpu::ShaderStages::FRAGMENT));
            fragment
                .filter(|e| match e.ty {
                    wgpu::BindingType::Texture { .. } => !sampler,
                    wgpu::BindingType::Sampler(_) => sampler,
                    _ => false,
                })
                .count() as u32
        };
        assert_eq!(super::ROOM, [support::fragment_textures(true) - count(false), support::SAMPLERS - count(true)]);
        assert_eq!(super::room(&[]), [2, 0]);
        assert_eq!(super::room(&[Depth, Sampler, Image, Sampler]), [4, 2]);
    }
}
