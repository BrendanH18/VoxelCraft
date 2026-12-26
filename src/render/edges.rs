//! Optional native-resolution world filter. The off path needs no extra
//! target or pass.
use super::{Phase, Viewport, submission};

struct Target {
    view: wgpu::TextureView,
    read: wgpu::BindGroup,
    /// The depth image `read` samples.
    depth: wgpu::TextureView,
    size: (u32, u32),
}

pub(super) struct Edges {
    pipeline: wgpu::RenderPipeline,
    bounds: wgpu::Buffer,
    /// One for each output: the window, or every view the Enhanced effects
    /// draw, whose sizes can differ.
    targets: Vec<Option<Target>>,
}

impl Edges {
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("world edges"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/edges.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("world edges"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("fullscreen"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("smooth_edges"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let bounds = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("world filter bounds"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { pipeline, bounds, targets: Vec::new() }
    }

    /// Keep the compiled filter when the option is toggled or a world
    /// closes. Only the full-sized image and its bindings are transient.
    pub fn release(&mut self) {
        self.retain_views(0);
    }

    pub fn retain_views(&mut self, count: usize) {
        self.targets.truncate(count);
    }

    pub fn reset(&mut self, slot: usize) {
        if let Some(target) = self.targets.get_mut(slot) {
            *target = None;
        }
    }

    #[cfg(all(test, target_os = "linux"))]
    pub fn allocated(&self) -> bool {
        self.targets.iter().any(Option::is_some)
    }

    #[cfg(all(test, target_os = "linux"))]
    pub fn target(&self, slot: usize) -> Option<&wgpu::TextureView> {
        Some(&self.targets.get(slot)?.as_ref()?.view)
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &submission::Uploads,
        slot: usize,
        output: &wgpu::TextureView,
        depth: &wgpu::TextureView,
        vp: Viewport,
    ) -> &wgpu::TextureView {
        let out = output.texture();
        let size = (out.width(), out.height());
        if self.targets.len() <= slot {
            self.targets.resize_with(slot + 1, || None);
        }
        if self.targets[slot].as_ref().is_none_or(|t| t.size != size || t.depth != *depth) {
            let view = device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("unfiltered world"),
                    size: out.size(),
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: out.format(),
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::COPY_SRC,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default());
            let read = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("world filter"),
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                    wgpu::BindGroupEntry { binding: 1, resource: self.bounds.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(depth) },
                ],
            });
            self.targets[slot] = Some(Target { view, read, depth: depth.clone(), size });
        }
        // Inclusive clamp bounds keep even the outermost taps inside this
        // view, including odd-sized two- and four-player windows.
        let bounds = [vp.x, vp.y, vp.x + vp.width - 1, vp.y + vp.height - 1];
        queue.write_buffer(&self.bounds, 0, bytemuck::bytes_of(&bounds));
        &self.targets[slot].as_ref().unwrap().view
    }

    /// Filter into the real output. Only a first-person view needs the
    /// second pass. Reuse the world depth image after sampling it, so
    /// smoothing never requires a second full-size depth allocation.
    pub fn finish<'a>(
        &self,
        encoder: &'a mut submission::Recording,
        slot: usize,
        output: &wgpu::TextureView,
        hands: Option<&wgpu::TextureView>,
        vp: Viewport,
        load: wgpu::LoadOp<wgpu::Color>,
    ) -> Option<submission::Pass<'a>> {
        {
            let mut pass = output_pass(encoder, output, None, vp, load);
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.targets[slot].as_ref().unwrap().read, &[]);
            pass.draw(0..3, 0..1);
        }
        hands.map(|depth| output_pass(encoder, output, Some(depth), vp, wgpu::LoadOp::Load))
    }
}

fn output_pass<'a>(
    encoder: &'a mut submission::Recording,
    output: &wgpu::TextureView,
    depth: Option<&wgpu::TextureView>,
    vp: Viewport,
    load: wgpu::LoadOp<wgpu::Color>,
) -> submission::Pass<'a> {
    let mut pass = encoder.begin(
        if depth.is_some() { Phase::Hands } else { Phase::Edges },
        wgpu::RenderPassDescriptor {
            label: Some(if depth.is_some() { "hands" } else { "world edges" }),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: output,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: depth.map(|view| wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        },
    );
    pass.set_viewport(vp.x as f32, vp.y as f32, vp.width as f32, vp.height as f32, 0.0, 1.0);
    pass.set_scissor_rect(vp.x, vp.y, vp.width, vp.height);
    pass
}
