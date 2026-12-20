//! v1.7 Track 5 (DEF-03): the world border's wall
//! (`WorldBorderRenderer`), drawn after the translucent terrain without
//! writing depth, its texture added onto what is behind it.

use bytemuck::{Pod, Zeroable};

use super::{DEPTH_FORMAT, Renderer};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct BorderVertex {
    /// Camera-relative position.
    pub pos: [f32; 3],
    /// Texture coordinates in tiles (one tile every two blocks), scrolled.
    pub uv: [f32; 2],
    /// The status colour (linear) and the distance fade.
    pub color: [u8; 4],
    /// The texture layer.
    pub layer: u32,
}

pub(super) struct BorderPass {
    pipeline: wgpu::RenderPipeline,
    make: super::pipelines::Make<wgpu::RenderPipeline>,
    buffer: wgpu::Buffer,
    count: u32,
}

/// Four sides of two triangles.
const MOST_VERTICES: usize = 4 * 6;

impl super::pipelines::Retarget for BorderPass {
    fn retarget(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        self.pipeline = (self.make)(device, format);
    }
}

impl BorderPass {
    pub(super) fn new(
        device: &wgpu::Device,
        layout: &wgpu::PipelineLayout,
        format: wgpu::TextureFormat,
        paged_blocks: Option<u32>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("world border shader"),
            source: super::block_shader(super::BORDER_WGSL, paged_blocks),
        });
        let layout = layout.clone();
        let make = move |device: &wgpu::Device, format| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("world border"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<BorderVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x3, 1 => Float32x2, 2 => Unorm8x4, 3 => Uint32
                        ],
                    })],
                },
                primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        // `BlendFunction.OVERLAY`-like: the field adds light.
                        blend: Some(wgpu::BlendState {
                            color: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::SrcAlpha,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                            alpha: wgpu::BlendComponent {
                                src_factor: wgpu::BlendFactor::One,
                                dst_factor: wgpu::BlendFactor::One,
                                operation: wgpu::BlendOperation::Add,
                            },
                        }),
                        write_mask: wgpu::ColorWrites::COLOR,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("world border vertices"),
            size: (MOST_VERTICES * std::mem::size_of::<BorderVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { pipeline: make(device, format), make: Box::new(make), buffer, count: 0 }
    }

    pub(super) fn draw(&self, pass: &mut super::submission::Pass<'_>) {
        if self.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..self.count, 0..1);
    }
}

/// The wall's triangles, camera-relative, from the border's faces.
pub fn vertices(wall: &crate::world::border::Wall, camera: glam::DVec3, scroll: f32) -> Vec<BorderVertex> {
    let linear = |c: u32| {
        let s = c as f32 / 255.0;
        let l = if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) };
        (l * 255.0).round() as u8
    };
    let color = [
        linear((wall.color >> 16) & 255),
        linear((wall.color >> 8) & 255),
        linear(wall.color & 255),
        (wall.alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
    ];
    let layer = u32::from(crate::world::border::FORCEFIELD);
    let mut out = Vec::with_capacity(MOST_VERTICES);
    for face in wall.faces.iter().take(4) {
        let v = |i: usize| {
            let (p, [u, w]) = face[i];
            BorderVertex { pos: (p - camera).as_vec3().to_array(), uv: [u + scroll, w + scroll], color, layer }
        };
        out.extend([v(0), v(1), v(2), v(2), v(3), v(0)]);
    }
    out
}

impl Renderer {
    /// Sets the world border's wall for the next frame (camera-relative to
    /// the next `FrameParams::camera`); empty draws none.
    pub fn set_world_border(&mut self, verts: &[BorderVertex]) {
        let verts = &verts[..verts.len().min(MOST_VERTICES)];
        if !verts.is_empty() {
            self.queue.write_buffer(&self.border.buffer, 0, bytemuck::cast_slice(verts));
        }
        self.border.count = verts.len() as u32;
    }
}
