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
    /// Invisible-block markers. Each instance is a pair of
    /// opposite corners, expanded into twelve edges by the vertex shader.
    boxes: Vec<Line>,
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
        self.solid.is_empty() && self.on_top.is_empty() && self.boxes.is_empty()
    }

    pub fn clear(&mut self, camera: DVec3) {
        self.camera = camera;
        self.solid.clear();
        self.on_top.clear();
        self.boxes.clear();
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

    pub fn structures(&mut self, world: &crate::world::World, viewer: &voxelcraft::session::PlayerSession) {
        if !viewer.can_use_game_master_blocks() && viewer.mode != voxelcraft::rules::GameMode::Spectator {
            return;
        }
        let previews = world.structure_previews(self.camera);
        if previews.is_empty() {
            return;
        }
        for b in &previews {
            // CuboidGizmo tints the three edges meeting at the low corner.
            let edges = Self::edges(b.lo.as_dvec3(), b.hi.as_dvec3() + 1.0);
            for (i, (a, b)) in edges.into_iter().enumerate() {
                let color = match i {
                    0 => 0xFFE5_6A6A,
                    4 => 0xFF6A_E56A,
                    8 => 0xFF6A_6AE5,
                    _ => 0xFFE5_E5E5,
                };
                self.line(a, b, color, WIDTH);
            }
        }
        let colors = [0xFF7F_7FFF, 0xFFFF_BFBF, 0xFFFF_0000, 0xFFFF_FF00].map(linear);
        use crate::world::chunk::{ChunkData, chunk_of, local_of};
        let sky = ChunkData::Uniform(crate::world::block::Block::AIR);
        let mut left = MOST_MARKERS;
        for b in previews.into_iter().filter(|b| b.show_air) {
            for y in b.lo.y..=b.hi.y {
                for z in b.lo.z..=b.hi.z {
                    // Keep the same X-first marker budget for overlapping
                    // boxes, with a single chunk lookup per span of a row.
                    let mut blocks = None;
                    for x in b.lo.x..=b.hi.x {
                        if left == 0 {
                            return;
                        }
                        left -= 1;
                        let p = glam::IVec3::new(x, y, z);
                        let local = local_of(p);
                        if x == b.lo.x || local.x == 0 {
                            blocks = if y >= world.max_y() {
                                Some(&sky)
                            } else if y < world.min_y() {
                                None
                            } else {
                                world.section_blocks(chunk_of(p)).map(|s| s.as_ref())
                            };
                        }
                        let Some(data) = blocks else { continue };
                        let block = data.get(local.x as usize, local.y as usize, local.z as usize);
                        let Some((radius, color)) = marker(block) else { continue };
                        let center = (p.as_dvec3() + 0.5 - self.camera).as_vec3();
                        self.boxes.push(Line {
                            start: (center - radius).to_array(),
                            end: (center + radius).to_array(),
                            width: WIDTH,
                            color: colors[color],
                        });
                    }
                }
            }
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
    count: [u32; 3],
}

const MOST_MARKERS: usize = 48 * 48 * 48;

fn marker(block: crate::world::block::Block) -> Option<(f32, usize)> {
    use crate::world::block::Block;
    if block == Block::AIR {
        return Some((0.10, 0));
    }
    Some(match block.base() {
        Block::STRUCTURE_VOID => (0.05, 1),
        Block::BARRIER => (0.05, 2),
        Block::LIGHT => (0.05, 3),
        _ => return None,
    })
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
        Self { solid, on_top, make: Box::new(make), buffer: None, count: [0; 3] }
    }

    pub(super) fn draw(&self, pass: &mut super::submission::Pass<'_>) {
        let Some(buffer) = &self.buffer else { return };
        let [solid, on_top, boxes] = self.count;
        if solid + on_top + boxes == 0 {
            return;
        }
        pass.set_vertex_buffer(0, buffer.slice(..));
        if boxes > 0 {
            pass.set_pipeline(&self.solid);
            pass.draw(6..78, solid + on_top..solid + on_top + boxes);
        }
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
        self.debug_lines.count = [0; 3];
        let Some(lines) = lines.filter(|l| !l.is_empty()) else { return };
        let solid = lines.solid.len().min(MOST_LINES);
        let on_top = lines.on_top.len().min(MOST_LINES - solid);
        let size = std::mem::size_of::<Line>() as u64;
        let need = (solid + on_top + lines.boxes.len()) as u64 * size;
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
        self.queue.write_buffer(buffer, (solid + on_top) as u64 * size, bytemuck::cast_slice(&lines.boxes));
        pass.count = [solid as u32, on_top as u32, lines.boxes.len() as u32];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::World;
    use crate::world::block::Block;
    use crate::world::structure_block::{Entity, Mode};
    use crate::world::terrain::Generator;
    use glam::{IVec2, IVec3};
    use std::sync::Arc;
    use voxelcraft::entity::PlayerId;
    use voxelcraft::rules::GameMode;
    use voxelcraft::session::PlayerSession;

    #[test]
    fn invisible_markers_cross_chunk_edges_without_reusing_unloaded_blocks() {
        let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        world.load_test_column(IVec2::ZERO, 64);
        let p = IVec3::new(0, 80, 8);
        let eye = p.as_dvec3() + 0.5;
        let mut session = PlayerSession::new(PlayerId::HOST, eye);
        session.mode = GameMode::Spectator;
        let mut lines = Lines::default();
        world.set_block(p, Block::STRUCTURE_BLOCK);
        let save = Entity {
            mode: Mode::Save,
            size: IVec3::new(34, 1, 1),
            offset: IVec3::new(-1, 0, 1),
            show_air: true,
            ..Entity::default()
        };
        assert!(world.set_structure_block(p, save));
        let draw = |world: &World, lines: &mut Lines| {
            lines.clear(eye);
            lines.structures(world, &session);
            lines.boxes.iter().map(|b| b.color).collect::<Vec<_>>()
        };
        assert_eq!(draw(&world, &mut lines), vec![linear(0xFF7F_7FFF); 32]);
        world.load_test_column(IVec2::NEG_X, 64);
        world.load_test_column(IVec2::X, 64);
        world.set_block(p + IVec3::new(-1, 0, 1), Block::BARRIER);
        world.set_block(p + IVec3::new(32, 0, 1), Block::LIGHT);
        let colors = draw(&world, &mut lines);
        assert_eq!(colors.len(), 34);
        assert_eq!(colors[0], linear(0xFFFF_0000));
        assert_eq!(colors[33], linear(0xFFFF_FF00));
    }

    #[test]
    fn structure_block_preview_permissions_range_outline_and_marker_colors() {
        let mut world = World::new_headless(Arc::new(Generator::new(7)), Default::default(), 2);
        world.load_test_column(IVec2::ZERO, 64);
        let p = IVec3::new(8, 80, 8);
        let eye = p.as_dvec3() + 0.5;
        let mut session = PlayerSession::new(PlayerId::HOST, eye);
        let mut lines = Lines::default();
        lines.clear(eye);
        world.set_block(p, Block::STRUCTURE_BLOCK);
        let save = Entity {
            mode: Mode::Save,
            size: IVec3::new(5, 1, 1),
            offset: IVec3::X,
            show_air: true,
            show_box: false,
            ..Entity::default()
        };
        assert!(world.set_structure_block(p, save.clone()));
        for (i, b) in [Block::STRUCTURE_VOID, Block::BARRIER, Block::LIGHT, Block::STONE].into_iter().enumerate() {
            assert!(world.set_block(p + IVec3::X * (2 + i as i32), b));
        }
        session.mode = GameMode::Creative;
        session.operator = false;
        lines.structures(&world, &session);
        assert!(lines.is_empty());
        session.operator = true;
        lines.structures(&world, &session);
        assert_eq!(lines.solid.len(), 12);
        assert_eq!(lines.solid[0].start, [0.5, -0.5, -0.5]);
        assert_eq!(lines.solid[0].end, [5.5, -0.5, -0.5]);
        assert_ne!(lines.solid[0].color, lines.solid[4].color);
        assert_eq!(lines.solid[1].color, linear(0xFFE5_E5E5));
        let colors = lines.boxes.iter().map(|l| l.color).collect::<Vec<_>>();
        assert_eq!(colors, [0xFF7F_7FFF, 0xFFFF_BFBF, 0xFFFF_0000, 0xFFFF_FF00].map(linear));
        assert!((lines.boxes[0].start[0] - 0.9).abs() < 1e-5);
        assert!((lines.boxes[1].start[0] - 1.95).abs() < 1e-5);

        session.mode = GameMode::Spectator;
        session.operator = false;
        lines.clear(eye + DVec3::X * 96.0);
        lines.structures(&world, &session);
        assert_eq!(lines.boxes.len(), 4);
        lines.clear(eye + DVec3::X * 96.01);
        lines.structures(&world, &session);
        assert!(lines.is_empty());
        lines.clear(eye);
        for mode in [Mode::Corner, Mode::Data, Mode::Load] {
            world.set_structure_block(p, Entity { mode, ..save.clone() });
            lines.structures(&world, &session);
            assert!(lines.is_empty());
        }
        world.set_structure_block(p, Entity { mode: Mode::Load, show_box: true, ..save });
        lines.structures(&world, &session);
        assert_eq!(lines.solid.len(), 12);
        assert!(lines.boxes.is_empty());
    }
}
