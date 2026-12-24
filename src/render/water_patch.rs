//! v1.14 Track 13: the water kept out of boats. Java draws
//! `BoatModel.createWaterPatch`, the block of space over a boat's floor,
//! into a mask image, and translucent terrain drops every texel behind it
//! (`RenderTypes.waterMask`). Here the same boxes go into the depth image
//! alone, after the solid world and before anything blended, so the depth
//! test drops the water behind them.

use super::DEPTH_FORMAT;
use super::submission::{Pass, Phase, Uploads};
use crate::entity::model::{BOX_VERTICES, BoxInstance};

/// This frame's boxes: at most one a boat in view.
#[derive(Default)]
pub(super) struct Boxes {
    buffer: Option<wgpu::Buffer>,
    capacity: usize,
    count: u32,
}

impl Boxes {
    pub(super) fn upload(&mut self, device: &wgpu::Device, queue: &Uploads, boxes: &[BoxInstance]) {
        self.count = boxes.len() as u32;
        if boxes.is_empty() {
            return;
        }
        if boxes.len() > self.capacity {
            self.capacity = boxes.len().next_power_of_two().max(16);
            self.buffer = Some(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("boat water patches"),
                size: (self.capacity * std::mem::size_of::<BoxInstance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        if let Some(buffer) = &self.buffer {
            queue.write_buffer(buffer, 0, bytemuck::cast_slice(boxes));
        }
    }

    pub(super) fn draw(&self, pass: &mut Pass<'_>, pipeline: &wgpu::RenderPipeline, skin: &wgpu::BindGroup) {
        let Some(buffer) = self.buffer.as_ref().filter(|_| self.count > 0) else { return };
        pass.phase = Phase::Actors;
        pass.set_pipeline(pipeline);
        pass.set_bind_group(2, skin, &[]);
        pass.set_vertex_buffer(0, buffer.slice(..));
        pass.draw(0..BOX_VERTICES, 0..self.count);
    }
}

/// The entity boxes' pipeline with nothing but its depth written.
pub(super) fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    instances: &wgpu::VertexBufferLayout<'static>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("boat water patches"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_box"),
            compilation_options: Default::default(),
            buffers: &[Some(instances.clone())],
        },
        primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Greater),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState { format, blend: None, write_mask: wgpu::ColorWrites::empty() })],
        }),
        multiview_mask: None,
        cache: None,
    })
}
