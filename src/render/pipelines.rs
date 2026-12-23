//! The world's pipelines, made for the image they draw into. Classic draws
//! straight into the frame. The Enhanced effects draw into an HDR image
//! first, so switching between them rebuilds the pipelines.

use super::{ChunkInstance, DEPTH_FORMAT, Renderer, blend};

/// A pass's own pipelines for a target format. Each pass keeps one, with
/// its layouts and shaders inside, to follow a change of format.
pub(super) type Make<T> = Box<dyn Fn(&wgpu::Device, wgpu::TextureFormat) -> T + Send + Sync>;

/// Quads come from the arena's storage buffers (vertex pulling). The only
/// vertex input is the draw's chunk: its origin from the camera, its world
/// origin (which seeds the plants' offsets and the model variants) and
/// where its tints start.
pub(super) const CHUNK_INSTANCE: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: std::mem::size_of::<ChunkInstance>() as u64,
    step_mode: wgpu::VertexStepMode::Instance,
    attributes: &wgpu::vertex_attr_array![1 => Float32x3, 2 => Sint32x3, 3 => Uint32],
};

const ORDERED_INSTANCE: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: std::mem::size_of::<blend::FaceInstance>() as u64,
    step_mode: wgpu::VertexStepMode::Instance,
    attributes: &wgpu::vertex_attr_array![1 => Float32x3, 2 => Sint32x3, 3 => Uint32, 4 => Uint32],
};

pub(super) struct Maker {
    pub chunk_layout: wgpu::PipelineLayout,
    pub layout: wgpu::PipelineLayout,
    pub chunk: wgpu::ShaderModule,
    pub overlay: wgpu::ShaderModule,
    pub sky: wgpu::ShaderModule,
}

pub(super) struct World {
    pub opaque: wgpu::RenderPipeline,
    pub cutout: wgpu::RenderPipeline,
    pub cross: wgpu::RenderPipeline,
    pub translucent: wgpu::RenderPipeline,
    pub ordered: wgpu::RenderPipeline,
    pub line: wgpu::RenderPipeline,
    pub sky: wgpu::RenderPipeline,
}

/// How a terrain pipeline differs from the solid one.
#[derive(Clone, Copy)]
struct Terrain {
    label: &'static str,
    fragment: &'static str,
    blend: bool,
    /// Cross planes and the water surface are seen from both sides.
    cull: bool,
    ordered: bool,
}

impl Maker {
    /// Compiling is most of a launch and none needs another, so each
    /// compiles on its own thread.
    pub fn all(&self, device: &wgpu::Device, format: wgpu::TextureFormat) -> World {
        let solid = Terrain { label: "opaque", fragment: "fs_opaque", blend: false, cull: true, ordered: false };
        let cutout = Terrain { label: "cutout", fragment: "fs_cutout", ..solid };
        let cross = Terrain { label: "cross", cull: false, ..cutout };
        let translucent =
            Terrain { label: "translucent", fragment: "fs_translucent", blend: true, cull: false, ordered: false };
        let ordered = Terrain { label: "ordered", ordered: true, ..translucent };
        std::thread::scope(|scope| {
            let [solid, cutout, cross, translucent, ordered] = [solid, cutout, cross, translucent, ordered]
                .map(|kind| scope.spawn(move || self.terrain(device, format, kind)));
            let line = scope.spawn(|| self.line(device, format));
            let sky = scope.spawn(|| self.sky(device, format));
            let done = |thread: std::thread::ScopedJoinHandle<'_, wgpu::RenderPipeline>| {
                thread.join().unwrap_or_else(|e| std::panic::resume_unwind(e))
            };
            World {
                opaque: done(solid),
                cutout: done(cutout),
                cross: done(cross),
                translucent: done(translucent),
                ordered: done(ordered),
                line: done(line),
                sky: done(sky),
            }
        })
    }

    fn terrain(&self, device: &wgpu::Device, format: wgpu::TextureFormat, kind: Terrain) -> wgpu::RenderPipeline {
        let (entry_point, buffer) =
            if kind.ordered { ("vs_ordered", ORDERED_INSTANCE) } else { ("vs_main", CHUNK_INSTANCE) };
        let blend = kind.blend.then_some(wgpu::BlendState::ALPHA_BLENDING);
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(kind.label),
            layout: Some(&self.chunk_layout),
            vertex: wgpu::VertexState {
                module: &self.chunk,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                buffers: &[Some(buffer)],
            },
            primitive: wgpu::PrimitiveState { cull_mode: kind.cull.then_some(wgpu::Face::Back), ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(!kind.blend),
                depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &self.chunk,
                entry_point: Some(kind.fragment),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    fn line(&self, device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("outline"),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module: &self.overlay,
                entry_point: Some("vs_line"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 12,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3],
                })],
            },
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::LineList, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &self.overlay,
                entry_point: Some("fs_line"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    /// The sky only fills pixels still at the cleared far depth.
    fn sky(&self, device: &wgpu::Device, format: wgpu::TextureFormat) -> wgpu::RenderPipeline {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sky"),
            layout: Some(&self.layout),
            vertex: wgpu::VertexState {
                module: &self.sky,
                entry_point: Some("vs_sky"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &self.sky,
                entry_point: Some("fs_sky"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            multiview_mask: None,
            cache: None,
        })
    }
}

impl Renderer {
    /// Follow a switch between drawing into the frame and into the HDR
    /// image. It happens when the player changes Graphics, so it may take
    /// a moment. The inventory portrait is drawn again in the new format.
    pub(super) fn draw_world_in(&mut self, format: wgpu::TextureFormat) {
        if self.world_format == format {
            return;
        }
        let start = std::time::Instant::now();
        self.world_format = format;
        self.portrait = None;
        self.edges = None;
        let device = &self.device;
        let maker = &self.pipelines;
        let world = &mut self.world;
        let others: [&mut (dyn Retarget + Send); 8] = [
            &mut self.entities,
            &mut self.particles,
            &mut self.block_models,
            &mut self.weather,
            &mut self.border,
            &mut self.debug_lines,
            &mut self.clouds,
            &mut self.outline,
        ];
        std::thread::scope(|scope| {
            scope.spawn(|| *world = maker.all(device, format));
            for pass in others {
                scope.spawn(move || pass.retarget(device, format));
            }
        });
        log::info!("World pipelines rebuilt for {format:?} in {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
    }
}

/// A pass whose pipelines draw into the world's image.
pub(super) trait Retarget {
    fn retarget(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat);
}
