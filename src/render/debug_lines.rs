//! v1.14 Track 9: the lines of the debug shapes: hitboxes, chunk borders
//! and the debug crosshair (Java 26.4.1's `Gizmos` lines and
//! `DebugScreenOverlay.render3dCrosshair`). They draw after the translucent
//! terrain without writing depth, some behind what covers them and some
//! over everything. The app builds the list again each frame while one of
//! them shows, and no line costs nothing.

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec3};

use super::{DEPTH_FORMAT, Renderer};

/// `GizmoStyle.DEFAULT_WIDTH`, in pixels.
pub const WIDTH: f32 = 2.5;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug, PartialEq)]
pub struct Line {
    /// Camera-relative ends. A line whose ends meet is a point.
    pub start: [f32; 3],
    /// Pixels.
    pub width: f32,
    pub end: [f32; 3],
    /// Linear colour and alpha.
    pub color: [u8; 4],
}

/// A frame's lines, relative to `camera`.
#[derive(Default)]
pub struct Lines {
    pub camera: DVec3,
    /// Hidden by what is in front of them.
    pub solid: Vec<Line>,
    /// Always on top.
    pub on_top: Vec<Line>,
}

fn linear(argb: u32) -> [u8; 4] {
    let one = |c: u32| {
        let s = (c & 255) as f32 / 255.0;
        let l = if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) };
        (l * 255.0).round() as u8
    };
    [one(argb >> 16), one(argb >> 8), one(argb), (argb >> 24) as u8]
}

impl Lines {
    pub fn is_empty(&self) -> bool {
        self.solid.is_empty() && self.on_top.is_empty()
    }

    pub fn clear(&mut self, camera: DVec3) {
        self.camera = camera;
        self.solid.clear();
        self.on_top.clear();
    }

    fn between(&self, a: DVec3, b: DVec3, argb: u32, width: f32) -> Line {
        let at = |p: DVec3| (p - self.camera).as_vec3().to_array();
        Line { start: at(a), width, end: at(b), color: linear(argb) }
    }

    pub fn line(&mut self, a: DVec3, b: DVec3, argb: u32, width: f32) {
        self.solid.push(self.between(a, b, argb, width));
    }

    pub fn line_on_top(&mut self, a: DVec3, b: DVec3, argb: u32, width: f32) {
        self.on_top.push(self.between(a, b, argb, width));
    }

    /// `PointGizmo`: a square `size` pixels wide.
    pub fn point(&mut self, at: DVec3, argb: u32, size: f32) {
        self.line(at, at, argb, size);
    }

    fn edges(min: DVec3, max: DVec3) -> [(DVec3, DVec3); 12] {
        let corner = |i: usize| {
            DVec3::new(
                if i & 1 == 0 { min.x } else { max.x },
                if i & 2 == 0 { min.y } else { max.y },
                if i & 4 == 0 { min.z } else { max.z },
            )
        };
        [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)]
            .map(|(a, b)| (corner(a), corner(b)))
    }

    /// `CuboidGizmo`'s stroke.
    pub fn cuboid(&mut self, min: DVec3, max: DVec3, argb: u32) {
        for (a, b) in Self::edges(min, max) {
            self.line(a, b, argb, WIDTH);
        }
    }

    pub fn cuboid_on_top(&mut self, min: DVec3, max: DVec3, argb: u32, width: f32) {
        for (a, b) in Self::edges(min, max) {
            self.line_on_top(a, b, argb, width);
        }
    }

    /// `ArrowGizmo`: the line, and four strokes a tenth as long at its end.
    pub fn arrow(&mut self, start: DVec3, end: DVec3, argb: u32) {
        self.line(start, end, argb, WIDTH);
        let along = (end - start).as_vec3().normalize_or_zero();
        let turn = glam::Quat::from_rotation_arc(Vec3::X, if along == Vec3::ZERO { Vec3::X } else { along });
        let len = ((end - start).length() * 0.1).clamp(0.1, 1.0) as f32;
        for tip in [
            Vec3::new(-len, len, 0.0),
            Vec3::new(-len, 0.0, len),
            Vec3::new(-len, -len, 0.0),
            Vec3::new(-len, 0.0, -len),
        ] {
            self.line(end + (turn * tip).as_dvec3(), end, argb, WIDTH);
        }
    }
}

pub(super) struct DebugLines {
    solid: wgpu::RenderPipeline,
    on_top: wgpu::RenderPipeline,
    make: super::pipelines::Make<[wgpu::RenderPipeline; 2]>,
    /// Made when the first line shows.
    buffer: Option<wgpu::Buffer>,
    /// How many of each there are: the hidden ones first.
    count: [u32; 2],
}

/// More than a crowded world needs: about 2,000 entities' shapes.
const MOST_LINES: usize = 1 << 16;

impl super::pipelines::Retarget for DebugLines {
    fn retarget(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        [self.solid, self.on_top] = (self.make)(device, format);
    }
}

impl DebugLines {
    pub(super) fn new(device: &wgpu::Device, layout: &wgpu::PipelineLayout, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("debug lines shader"),
            source: wgpu::ShaderSource::Wgsl(super::DEBUG_LINES_WGSL.into()),
        });
        let layout = layout.clone();
        let make = move |device: &wgpu::Device, format| {
            [wgpu::CompareFunction::GreaterEqual, wgpu::CompareFunction::Always].map(|compare| {
                device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                    label: Some("debug lines"),
                    layout: Some(&layout),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some("vs_main"),
                        compilation_options: Default::default(),
                        buffers: &[Some(wgpu::VertexBufferLayout {
                            array_stride: std::mem::size_of::<Line>() as u64,
                            step_mode: wgpu::VertexStepMode::Instance,
                            attributes: &wgpu::vertex_attr_array![
                                0 => Float32x3, 1 => Float32, 2 => Float32x3, 3 => Unorm8x4
                            ],
                        })],
                    },
                    primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
                    depth_stencil: Some(wgpu::DepthStencilState {
                        format: DEPTH_FORMAT,
                        depth_write_enabled: Some(false),
                        depth_compare: Some(compare),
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
                            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                            write_mask: wgpu::ColorWrites::COLOR,
                        })],
                    }),
                    multiview_mask: None,
                    cache: None,
                })
            })
        };
        let [solid, on_top] = make(device, format);
        Self { solid, on_top, make: Box::new(make), buffer: None, count: [0; 2] }
    }

    pub(super) fn draw(&self, pass: &mut super::submission::Pass<'_>) {
        let Some(buffer) = &self.buffer else { return };
        let [solid, on_top] = self.count;
        if solid + on_top == 0 {
            return;
        }
        pass.set_vertex_buffer(0, buffer.slice(..));
        for (pipeline, range) in [(&self.solid, 0..solid), (&self.on_top, solid..solid + on_top)] {
            if !range.is_empty() {
                pass.set_pipeline(pipeline);
                pass.draw(0..6, range);
            }
        }
    }
}

impl Renderer {
    /// Sets the next view's debug lines, which must be relative to its
    /// `FrameParams::camera`. None draws none.
    pub fn set_debug_lines(&mut self, lines: Option<&Lines>) {
        self.debug_lines.count = [0; 2];
        let Some(lines) = lines.filter(|l| !l.is_empty()) else { return };
        let solid = lines.solid.len().min(MOST_LINES);
        let on_top = lines.on_top.len().min(MOST_LINES - solid);
        let size = std::mem::size_of::<Line>() as u64;
        let need = (solid + on_top) as u64 * size;
        let pass = &mut self.debug_lines;
        if pass.buffer.as_ref().is_none_or(|b| b.size() < need) {
            pass.buffer = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("debug lines"),
                size: need.next_power_of_two(),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
        }
        let buffer = pass.buffer.as_ref().expect("made above");
        self.queue.write_buffer(buffer, 0, bytemuck::cast_slice(&lines.solid[..solid]));
        self.queue.write_buffer(buffer, solid as u64 * size, bytemuck::cast_slice(&lines.on_top[..on_top]));
        pass.count = [solid as u32, on_top as u32];
    }
}
