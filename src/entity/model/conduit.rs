//! An active conduit's model: Java 26.3's `ConduitRenderer` (v1.0 second
//! gap round R8c; v0.16 Track F drew original boxes). Its parts are Java's
//! model layers (`createCageLayer`, `createWindLayer`, `createEyeLayer`) with
//! Java's box texture layouts, textured with original art in those layouts
//! (`world::conduit::CAGE_TEX` and the rest), in Java's poses:
//!
//! - the cage, an 8 × 8 × 8 box at `(0.5, 0.3 + bob × 0.2, 0.5)`, turned
//!   `getActiveRotation` radians about the axis (0.5, 1, 0.5);
//! - the wind, a 16 × 16 × 16 box at the cell's centre, turned a quarter
//!   about x (with the vertical wind) or z by the phase `tickCount / 66 % 3`,
//!   and again at 0.875 scale turned half about y;
//! - the eye, an 8 × 8 plane at the cage's centre, half size, turned to the
//!   camera's orientation then a half turn about x, at 4/3 scale: open while
//!   the conduit hunts, closed otherwise.
//!
//! Cutout, as Java's `entityCutout`. v1.2 Track 6 (GEN-05e): while the
//! conduit is inactive the renderer draws only the shell
//! (`createShellLayer`, a 6 × 6 × 6 box on 32 × 16) at the cell's centre,
//! turned `getActiveRotation(0)` degrees about y; the block's own model is
//! empty, so an active conduit shows no shell.

use super::*;

/// One of Java's `ModelPart.Cube`s: `addBox(min, size)` at `texOffs`, grown
/// by `inflate` on every side, on a texture of `tex` pixels whose 16 × 16
/// tiles are the block layers from `layer`, row by row.
struct TexturedBox {
    min: Vec3,
    size: Vec3,
    tex_offs: (f32, f32),
    inflate: f32,
    tex: (u32, u32),
    layer: u16,
    /// v1.1 Track 7: the wind's frame (`vertical`, frame): its tiles are
    /// `world::conduit::wind_layer`'s rather than the layers from `layer`.
    wind: Option<(bool, u16)>,
}

impl TexturedBox {
    /// Java's `ModelPart.Cube` faces, each its four corners and its texture
    /// rectangle `(u1, v1, u2, v2)`: corner 0 takes `(u2, v1)`, 1 `(u1, v1)`,
    /// 2 `(u1, v2)` and 3 `(u2, v2)` (`ModelPart.Polygon`).
    fn faces(&self) -> [([Vec3; 4], [f32; 4]); 6] {
        let (lo, hi) = (self.min - Vec3::splat(self.inflate), self.min + self.size + Vec3::splat(self.inflate));
        let v = |x: bool, y: bool, z: bool| {
            Vec3::new(if x { hi.x } else { lo.x }, if y { hi.y } else { lo.y }, if z { hi.z } else { lo.z })
        };
        let (v0, v1, v2, v3) =
            (v(false, false, false), v(true, false, false), v(true, true, false), v(false, true, false));
        let (v4, v5, v6, v7) = (v(false, false, true), v(true, false, true), v(true, true, true), v(false, true, true));
        let (w, h, d) = (self.size.x, self.size.y, self.size.z);
        let (u, t) = self.tex_offs;
        let (f4, f5) = (u, u + d);
        let (f6, f7) = (f5 + w, f5 + w + w);
        let (f8, f9) = (f5 + w + d, f5 + w + d + w);
        let (f10, f11, f12) = (t, t + d, t + d + h);
        [
            ([v5, v4, v0, v1], [f5, f10, f6, f11]),
            ([v2, v3, v7, v6], [f6, f11, f7, f10]),
            ([v0, v4, v7, v3], [f4, f11, f5, f12]),
            ([v1, v0, v3, v2], [f5, f11, f6, f12]),
            ([v5, v1, v2, v6], [f6, f11, f8, f12]),
            ([v4, v5, v6, v7], [f8, f11, f9, f12]),
        ]
    }

    /// Pushes every face with area, cut where it crosses a tile's edge, its
    /// model-pixel corners placed by `place`.
    fn push(&self, out: &mut EntityMesh, place: &dyn Fn(Vec3) -> Vec3) {
        let tiles_across = self.tex.0 / 16;
        for (c, [u1, v1, u2, v2]) in self.faces() {
            if u1 == u2 || v1 == v2 {
                continue;
            }
            // Bilinear in the texture rectangle: `s` 0 at u1, `t` 0 at v1.
            let at = |u: f32, v: f32| {
                let (s, t) = ((u - u1) / (u2 - u1), (v - v1) / (v2 - v1));
                c[1].lerp(c[0], s).lerp(c[2].lerp(c[3], s), t)
            };
            let (ulo, uhi) = (u1.min(u2), u1.max(u2));
            let (vlo, vhi) = (v1.min(v2), v1.max(v2));
            let mut tv = (vlo / 16.0).floor() * 16.0;
            while tv < vhi {
                let mut tu = (ulo / 16.0).floor() * 16.0;
                while tu < uhi {
                    let (a, b) = (ulo.max(tu), uhi.min(tu + 16.0));
                    let (e, f) = (vlo.max(tv), vhi.min(tv + 16.0));
                    let tile = (tv / 16.0) as u32 * tiles_across + (tu / 16.0) as u32;
                    let layer = match self.wind {
                        Some((vertical, frame)) => {
                            u32::from(crate::world::conduit::wind_layer(vertical, frame, tile as u16))
                        }
                        None => self.layer as u32 + tile,
                    };
                    // The sub-rectangle's corners in the face's own order.
                    let (su1, su2) = if u1 < u2 { (a, b) } else { (b, a) };
                    let (sv1, sv2) = if v1 < v2 { (e, f) } else { (f, e) };
                    let corners = [(su2, sv1), (su1, sv1), (su1, sv2), (su2, sv2)];
                    for i in [0, 1, 2, 0, 2, 3] {
                        let (u, v) = corners[i];
                        out.push(EntityVertex {
                            pos: place(at(u, v)).to_array(),
                            uv: [(u - tu) / 16.0, (v - tv) / 16.0],
                            color: [255, 255, 255, 0],
                            // The conduit glows (light 15): full brightness.
                            light: [255, 255, 0, 255],
                            torch: [255, 2, layer as u8, (layer >> 8) as u8],
                        });
                    }
                    tu += 16.0;
                }
                tv += 16.0;
            }
        }
    }
}

/// `createCageLayer`: `addBox(-4, -4, -4, 8, 8, 8)` on 32 × 16.
const CAGE: TexturedBox = TexturedBox {
    min: Vec3::splat(-4.0),
    size: Vec3::splat(8.0),
    tex_offs: (0.0, 0.0),
    inflate: 0.0,
    tex: (32, 16),
    layer: crate::world::conduit::CAGE_TEX,
    wind: None,
};

/// `createShellLayer`: `addBox(-3, -3, -3, 6, 6, 6)` on 32 × 16.
const SHELL: TexturedBox = TexturedBox {
    min: Vec3::splat(-3.0),
    size: Vec3::splat(6.0),
    tex_offs: (0.0, 0.0),
    inflate: 0.0,
    tex: (32, 16),
    layer: crate::world::conduit::SHELL_BASE_TEX,
    wind: None,
};

/// The inactive conduit at `rel` (the camera-relative corner of its
/// cell): `translate(0.5, 0.5, 0.5)`, `rotateDegrees(YP, rotation)`.
fn build_inactive(out: &mut EntityMesh, rel: Vec3, rotation: f32) {
    let px = 1.0 / 16.0;
    let centre = rel + Vec3::splat(0.5);
    let turn = Quat::from_rotation_y(rotation.to_radians());
    SHELL.push(out, &|v| centre + turn * (v * px));
}

/// `createWindLayer`: `addBox(-8, -8, -8, 16, 16, 16)` on 64 × 32, in the
/// animation's frame `frame` (v1.1 Track 7).
fn wind(vertical: bool, frame: u16) -> TexturedBox {
    use crate::world::conduit::{WIND_TEX, WIND_VERTICAL_TEX};
    TexturedBox {
        min: Vec3::splat(-8.0),
        size: Vec3::splat(16.0),
        tex_offs: (0.0, 0.0),
        inflate: 0.0,
        tex: (64, 32),
        layer: if vertical { WIND_VERTICAL_TEX } else { WIND_TEX },
        wind: Some((vertical, frame)),
    }
}

/// `createEyeLayer`: `addBox(-4, -4, 0, 8, 8, 0)` grown by 0.01, on 16 × 16.
fn eye(open: bool) -> TexturedBox {
    use crate::world::conduit::{CLOSED_EYE_TEX, OPEN_EYE_TEX};
    TexturedBox {
        min: Vec3::new(-4.0, -4.0, 0.0),
        size: Vec3::new(8.0, 8.0, 0.0),
        tex_offs: (0.0, 0.0),
        inflate: 0.01,
        tex: (16, 16),
        layer: if open { OPEN_EYE_TEX } else { CLOSED_EYE_TEX },
        wind: None,
    }
}

/// `Camera.rotation` for a camera looking along `forward`:
/// `rotationYXZ(PI - yRot, -xRot, 0)` with Java's yaw and pitch.
fn camera_orientation(forward: Vec3) -> Quat {
    let f = forward.try_normalize().unwrap_or(Vec3::Z);
    let yaw = (-f.x).atan2(f.z);
    let pitch = (-f.y).clamp(-1.0, 1.0).asin();
    Quat::from_euler(glam::EulerRot::YXZ, PI - yaw, -pitch, 0.0)
}

/// The parts of one active conduit at `cell`, `animation` its tick count
/// with the partial tick, `rotation` its `getActiveRotation`, `rel` the
/// camera-relative position of the cell's corner, `frame` the wind's
/// animation frame.
#[allow(clippy::too_many_arguments)]
fn build_active(
    out: &mut EntityMesh,
    rel: Vec3,
    animation: f32,
    rotation: f32,
    phase: u32,
    hunting: bool,
    forward: Vec3,
    frame: u16,
) {
    let px = 1.0 / 16.0;
    let bob = (animation * 0.1).sin() / 2.0 + 0.5;
    let bob = bob * bob + bob;
    let cage_at = rel + Vec3::new(0.5, 0.3 + bob * 0.2, 0.5);
    // `rotationAxis(rotation * (180 / PI) * (PI / 180), axis)`: radians.
    let spin = Quat::from_axis_angle(Vec3::new(0.5, 1.0, 0.5).normalize(), rotation);
    CAGE.push(out, &|v| cage_at + spin * (v * px));
    let centre = rel + Vec3::splat(0.5);
    let turn = match phase {
        1 => Quat::from_rotation_x(FRAC_PI_2),
        2 => Quat::from_rotation_z(FRAC_PI_2),
        _ => Quat::IDENTITY,
    };
    let wind = wind(phase == 1, frame);
    wind.push(out, &|v| centre + turn * (v * px));
    // `rotationXYZ(PI, 0, PI)`: a half turn about y.
    let back = Quat::from_rotation_x(PI) * Quat::from_rotation_z(PI);
    wind.push(out, &|v| centre + back * (v * px * 0.875));
    let face = camera_orientation(forward) * Quat::from_rotation_z(PI) * Quat::from_rotation_y(PI);
    eye(hunting).push(out, &|v| cage_at + face * (v * px * 0.5 * (4.0 / 3.0)));
}

/// Every conduit within Java's 64 blocks (v1.0 Track 2): an active one's
/// cage, wind and eye, an inactive one's shell (v1.2 Track 6). `time` is
/// the client's seconds, which run the wind's animation as Java's texture
/// ticker does (a frame every [`crate::world::conduit::WIND_FRAME_TICKS`]
/// client ticks, the same frame on every conduit; v1.1 Track 7). `alpha`
/// is the world's partial tick, held at 1 when ticks are frozen.
pub fn build_conduits(
    world: &crate::world::World,
    camera: DVec3,
    forward: Vec3,
    time: f32,
    alpha: f64,
    view: impl Into<crate::entity::draw_distance::DrawDistance>,
    out: &mut EntityMesh,
) {
    let view = view.into();
    let partial = alpha as f32;
    let frame = crate::world::conduit::wind_frame((time.max(0.0) * 20.0) as u64);
    for (pos, c) in world.loaded_conduits() {
        // `BlockEntityRenderer.shouldRender` measures from the cell's centre.
        if !view.conduit(pos.as_dvec3() + DVec3::splat(0.5), camera) {
            continue;
        }
        let rel = (pos.as_dvec3() - camera).as_vec3();
        if !c.active {
            build_inactive(out, rel, c.active_rotation(0.0));
            continue;
        }
        let animation = c.tick_count as f32 + partial;
        let phase = c.tick_count / 66 % 3;
        build_active(out, rel, animation, c.active_rotation(partial), phase, c.hunting, forward, frame);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Java's box layout: the cage's faces take the 8 × 8 squares at
    /// (8, 0), (16, 0) and along the second row; the wind's 16 × 16 faces
    /// tile its 64 × 32 texture; a face crossing a tile's edge is cut there.
    #[test]
    fn faces_take_javas_box_layout() {
        let rects: Vec<[f32; 4]> = CAGE.faces().iter().map(|f| f.1).collect();
        assert_eq!(
            rects,
            vec![
                [8.0, 0.0, 16.0, 8.0],
                [16.0, 8.0, 24.0, 0.0],
                [0.0, 8.0, 8.0, 16.0],
                [8.0, 8.0, 16.0, 16.0],
                [16.0, 8.0, 24.0, 16.0],
                [24.0, 8.0, 32.0, 16.0],
            ]
        );
        let mut out = EntityMesh::default();
        CAGE.push(&mut out, &|v| v);
        assert_eq!(out.len(), 6 * 6, "six faces, one quad each");
        let mut out = EntityMesh::default();
        wind(false, 0).push(&mut out, &|v| v);
        assert_eq!(out.len(), 6 * 6);
        let layers: std::collections::BTreeSet<u16> =
            out.iter().map(|v| u16::from(v.torch[2]) | u16::from(v.torch[3]) << 8).collect();
        let w = crate::world::conduit::WIND_TEX;
        assert_eq!(layers, [w + 1, w + 2, w + 4, w + 5, w + 6, w + 7].into_iter().collect());
        // v1.1 Track 7: a later frame's faces take that frame's six tiles.
        let mut out = EntityMesh::default();
        wind(true, 5).push(&mut out, &|v| v);
        let layers: std::collections::BTreeSet<u16> =
            out.iter().map(|v| u16::from(v.torch[2]) | u16::from(v.torch[3]) << 8).collect();
        let first = crate::world::conduit::WIND_FRAMES_TEX + (21 + 4) * 6;
        assert_eq!(layers, (first..first + 6).collect());
        // The shell's 6 × 6 × 6 layout on 32 × 16 crosses the tile edge at
        // u 16 with its top (12..18) and east side (12..18): two quads there.
        let mut out = EntityMesh::default();
        SHELL.push(&mut out, &|v| v);
        assert_eq!(out.len(), 8 * 6);
        let layers: std::collections::BTreeSet<u16> =
            out.iter().map(|v| u16::from(v.torch[2]) | u16::from(v.torch[3]) << 8).collect();
        let s = crate::world::conduit::SHELL_BASE_TEX;
        assert_eq!(layers, [s, s + 1].into_iter().collect());
        // The eye has its two faces only.
        let mut out = EntityMesh::default();
        eye(true).push(&mut out, &|v| v);
        assert_eq!(out.len(), 2 * 6);
    }

    /// v1.2 Track 6 (GEN-05e): an inactive conduit is its shell, the
    /// cell's middle 6 × 6 × 6, turned `getActiveRotation(0)` degrees about
    /// y; an active one draws no shell.
    #[test]
    fn an_inactive_conduit_draws_only_its_shell() {
        let mut out = EntityMesh::default();
        build_inactive(&mut out, Vec3::ZERO, 0.0);
        assert_eq!(out.len(), 8 * 6);
        let (lo, hi) = out.iter().fold((Vec3::splat(9.0), Vec3::splat(-9.0)), |(lo, hi), v| {
            (lo.min(Vec3::from(v.pos)), hi.max(Vec3::from(v.pos)))
        });
        assert!((lo - Vec3::splat(5.0 / 16.0)).abs().max_element() < 1e-5, "{lo}");
        assert!((hi - Vec3::splat(11.0 / 16.0)).abs().max_element() < 1e-5, "{hi}");
        // Degrees, not radians: 45 turns a corner out to the diagonal.
        let mut out = EntityMesh::default();
        build_inactive(&mut out, Vec3::ZERO, 45.0);
        let reach = out.iter().map(|v| v.pos[0] - 0.5).fold(0.0, f32::max);
        assert!((reach - 3.0 * 2f32.sqrt() / 16.0).abs() < 1e-4, "{reach}");
        // The active parts have no shell layer.
        let mut out = EntityMesh::default();
        build_active(&mut out, Vec3::ZERO, 0.0, 0.0, 0, false, Vec3::Z, 0);
        let s = crate::world::conduit::SHELL_BASE_TEX;
        assert!(out.iter().all(|v| !(s..s + 2).contains(&(u16::from(v.torch[2]) | u16::from(v.torch[3]) << 8))));
    }

    /// The parts: the cage turns `getActiveRotation` radians (Java's
    /// degrees-to-radians round trip), the wind spans the cell, the eye
    /// faces the camera.
    #[test]
    fn an_active_conduit_draws_javas_parts() {
        let mut out = EntityMesh::default();
        build_active(&mut out, Vec3::ZERO, 0.0, 0.0, 0, false, Vec3::Z, 0);
        // Cage 6 quads, two winds 6 each, eye 2.
        assert_eq!(out.len(), (6 + 6 + 6 + 2) * 6);
        let (lo, hi) = out.iter().fold((Vec3::splat(9.0), Vec3::splat(-9.0)), |(lo, hi), v| {
            (lo.min(Vec3::from(v.pos)), hi.max(Vec3::from(v.pos)))
        });
        assert!((lo - Vec3::ZERO).abs().max_element() < 1e-4 && (hi - Vec3::ONE).abs().max_element() < 1e-4);
        // A quarter turn of the cage in radians moves its corner a lot.
        let corner = |rotation: f32| {
            let mut out = EntityMesh::default();
            build_active(&mut out, Vec3::ZERO, 0.0, rotation, 0, false, Vec3::Z, 0);
            Vec3::from(out[0].pos)
        };
        assert!(corner(0.0).distance(corner(-FRAC_PI_2)) > 0.2);
        // The eye's plane faces along the camera's line of sight.
        let mut out = EntityMesh::default();
        build_active(&mut out, Vec3::ZERO, 0.0, 0.0, 0, true, Vec3::X, 0);
        let eye: Vec<Vec3> = out[out.len() - 12..].iter().map(|v| Vec3::from(v.pos)).collect();
        let normal = (eye[1] - eye[0]).cross(eye[2] - eye[0]).normalize();
        assert!(normal.x.abs() > 0.99, "{normal}");
    }

    /// ConduitRenderer.extractRenderState (Java 26.4.1) adds the world's
    /// partial tick to the bob and spin, but not to the wind's 66-tick phase.
    #[test]
    fn an_active_conduit_moves_between_ticks() {
        use crate::world::{World, block::Block, chunk::ChunkData, conduit, overworld_blocks, terrain::Generator};
        use glam::IVec3;
        use std::sync::Arc;

        let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::WATER)), false);
        let p = IVec3::new(8, 140, 8);
        w.set_block(p, conduit::WATERLOGGED);
        for offset in conduit::frame_offsets().take(16) {
            w.set_block(p + offset, overworld_blocks::PRISMARINE);
        }
        let draw = |world: &World, alpha| {
            let mut mesh = EntityMesh::default();
            build_conduits(world, p.as_dvec3(), Vec3::Z, 0.0, alpha, 64.0, &mut mesh);
            mesh
        };
        let shell = draw(&w, 0.0);
        assert_eq!(shell.len(), 48);
        assert_eq!(shell[..], draw(&w, 0.5)[..], "inactive shell");
        for tick in 1..=65 {
            w.tick_conduits(tick, || 0);
        }
        let (start, mid, end) = (draw(&w, 0.0), draw(&w, 0.5), draw(&w, 1.0));
        assert_eq!(mid.len(), 120, "cage, two winds and eye");
        let edge = |m: &EntityMesh| Vec3::from(m[1].pos) - Vec3::from(m[0].pos);
        let turn = Quat::from_axis_angle(Vec3::new(1.0, 2.0, 1.0).normalize(), -0.0375 / 2.0);
        assert!(edge(&mid).distance(turn * edge(&start)) < 1e-5, "half a tick of spin");
        let cage_y = |m: &EntityMesh| m[..36].iter().map(|v| v.pos[1]).sum::<f32>() / 36.0;
        assert!(cage_y(&start) < cage_y(&mid) && cage_y(&mid) < cage_y(&end), "cage rises");
        assert!(start[108].pos[1] < mid[108].pos[1] && mid[108].pos[1] < end[108].pos[1], "eye rises");
        assert_eq!(start[36..108], end[36..108], "wind stays in the same phase");
        w.tick_conduits(66, || 0);
        let next = draw(&w, 0.0);
        assert_eq!(end[..36], next[..36], "continuous cage");
        assert_eq!(end[108..], next[108..], "continuous eye");
        assert_ne!(end[36..108], next[36..108], "wind turns at tick 66");
    }
}
