//! v1.14 Track 11: a textured mob's blended layers, which Java draws after
//! its body with its translucent entity pipelines: the slime's and sulfur
//! cube's shells (`entityTranslucent`), the breeze's wind (`breezeWind`),
//! the warden's glowing layers (`entityTranslucentEmissive`), the wither's
//! armour (`energySwirl`) and the shulker bullet's halo. The instanced boxes
//! are cutouts, so these are triangles in the mesh's blended list, sorted
//! with the translucent terrain and drawn with it: a crowd costs no draw
//! more.
//!
//! Java doesn't cull these layers. The pipeline does, so each face is wound
//! toward the camera it is drawn for, the far side's before the near side's.

use glam::Vec3;

use super::*;

/// The entity shader's material number for these triangles (`BLENDED`).
pub const BLENDED_MATERIAL: u8 = 12;

/// How a layer meets what is behind it (the vertex's layer byte).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Mode {
    /// Mixed by its alpha, and part of the mob's Glowing outline.
    Mix = 0,
    /// Added (`BlendFunction.ADDITIVE`).
    Add = 1,
    /// Added by its alpha, in plain colour (`BlendFunction.LIGHTNING`).
    Ray = 2,
    /// Mixed by its alpha, over a body that has the outline already.
    Over = 3,
}

/// One blended layer over a model's boxes.
#[derive(Clone, Copy)]
pub struct Blend {
    pub tex: Tex,
    pub mode: Mode,
    /// Tint and alpha.
    pub color: [u8; 4],
    /// Drawn at full brightness.
    pub emissive: bool,
    /// How white it flashes ([`white_flash`]).
    pub flash: f32,
    /// Its faces take the direction's shade (`BREEZE_WIND` and
    /// `ENERGY_SWIRL` don't).
    pub shaded: bool,
    /// How far each box is grown (`CubeDeformation`), pixels.
    pub grow: f32,
    /// How far the texture has slid across, as fractions of its size
    /// (`TextureTransform.OffsetTextureTransform`), wrapping round.
    pub scroll: [f32; 2],
}

impl Blend {
    /// A layer mixed by its texture's alpha.
    pub const fn new(tex: Tex, mode: Mode) -> Self {
        Self { tex, mode, color: [255; 4], emissive: false, flash: 0.0, shaded: true, grow: 0.0, scroll: [0.0; 2] }
    }

    /// A glowing layer over a body, `alpha` of it.
    pub fn glow(tex: Tex, alpha: f32) -> Self {
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        // Just clear of the body's own faces, which it shares a plane with.
        Self { color: [255, 255, 255, a], emissive: true, grow: 0.03, ..Self::new(tex, Mode::Over) }
    }
}

/// `from..to` texels along one of a face's edges, slid by `scroll` texels
/// round a sheet of `size`: the one or two runs it falls into, each as
/// fractions of the edge and texels of the sheet.
fn runs(from: f32, to: f32, scroll: f32, size: f32) -> [Option<[f32; 4]>; 2] {
    let (a, b) = (from + scroll, to + scroll);
    let (lo, hi) = (a.min(b), a.max(b));
    // The first edge of the sheet inside the run.
    let turn = ((lo / size).floor() + 1.0) * size;
    let run = |x0: f32, x1: f32| {
        let middle = (x0 + x1) * 0.5;
        let base = (middle / size).floor() * size;
        let t = |x: f32| (x - a) / (b - a);
        // Kept off the texels past the run's ends, and on the sheet. The
        // sheet's edge may leave a run narrower than that margin.
        let (near, far) = ((x0 + 1e-3).min(middle), (x1 - 1e-3).max(middle));
        let inset = |x: f32| (x.clamp(near, far) - base).clamp(0.0, size - 1e-3);
        if b >= a { [t(x0), t(x1), inset(x0), inset(x1)] } else { [t(x1), t(x0), inset(x1), inset(x0)] }
    };
    if scroll == 0.0 || turn >= hi - 1e-3 || turn <= lo + 1e-3 {
        [Some(run(lo, hi)), None]
    } else {
        [Some(run(lo, turn)), Some(run(turn, hi))]
    }
}

/// Appends `layer` over box `c` of a part whose map and shades are `frame`.
/// `mob` is the custom mob whose own texture may take the layer's place.
pub(in crate::entity::model) fn push(
    out: &mut EntityMesh,
    c: &Cuboid,
    layer: &Blend,
    mob: Option<&crate::mods::mobs::Definition>,
    frame: &BoxFrame,
    (light, torch): ([u8; 4], u8),
) {
    let Some(tex) = c.tex else { return };
    let origin = Skin::one(layer.tex).origins_of(mob)[0];
    let origin = [(origin & 0xffff) as f32, (origin >> 16) as f32];
    let sheet = size(layer.tex).map(|v| v as f32);
    let scroll: [f32; 2] = std::array::from_fn(|i| (layer.scroll[i].rem_euclid(1.0) * sheet[i]).min(sheet[i] - 1e-3));
    let (min, max) = (Vec3::from_array(c.min) - layer.grow, Vec3::from_array(c.max) + layer.grow);
    let place = |t: Vec3| {
        let p = min + (max - min) * t;
        Vec3::from_array(frame.rows.map(|r| Vec3::new(r[0], r[1], r[2]).dot(p) + r[3]))
    };
    // Each side's first corner and its two edges, for all its vertices.
    let sides: [[Vec3; 3]; 6] = std::array::from_fn(|face| {
        let [o, a, b] = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)].map(|q| place(corner_fractions(face, q)));
        [o, a - o, b - o]
    });
    let flash = overlay(light[2], ([255.0; 3], layer.flash));
    let emissive = if layer.emissive { 255 } else { light[3] };
    let vertex = |face: usize, (a, b): (f32, f32), uv: [f32; 2]| EntityVertex {
        pos: (sides[face][0] + sides[face][1] * a + sides[face][2] * b).to_array(),
        uv: [uv[0] + origin[0], uv[1] + origin[1]],
        color: layer.color,
        light: [light[0], if layer.shaded { frame.shade[face] } else { 255 }, flash, emissive],
        torch: [torch, BLENDED_MATERIAL, layer.mode as u8, u8::from(layer.shaded)],
    };
    // The camera is at the origin. A flat list keeps one winding.
    let away = |face: usize| {
        let [o, a, b] = sides[face];
        let n = a.cross(b) * if face % 2 == 1 { 1.0 } else { -1.0 };
        n.dot(o) > 0.0
    };
    let backs: [bool; 6] = std::array::from_fn(away);
    let flat = out.flat;
    let verts = out.translucent_mut();
    for back in [true, false] {
        for face in (0..6).filter(|&f| backs[f] == back) {
            let [_, _, w, h] = rect(face_at(face, tex.mirror), &tex);
            if w <= 0.0 || h <= 0.0 {
                continue;
            }
            // Each of the net's two axes runs along one of the face's.
            let at = |a, b| skin_uv(face, corner_fractions(face, (a, b)), &tex);
            let (o, da, db) = (at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0));
            let u_along_a = (da[0] - o[0]).abs() > (db[0] - o[0]).abs();
            let (ua, vb) = if u_along_a { (da[0], db[1]) } else { (db[0], da[1]) };
            for [u0, u1, tu0, tu1] in runs(o[0], ua, scroll[0], sheet[0]).into_iter().flatten() {
                for [v0, v1, tv0, tv1] in runs(o[1], vb, scroll[1], sheet[1]).into_iter().flatten() {
                    let corner = |(a, b): (f32, f32)| {
                        let (pu, pv) = if u_along_a { (a, b) } else { (b, a) };
                        let (u, v) = (u0 + (u1 - u0) * pu, v0 + (v1 - v0) * pv);
                        let uv = [tu0 + (tu1 - tu0) * pu, tv0 + (tv1 - tv0) * pv];
                        vertex(face, if u_along_a { (u, v) } else { (v, u) }, uv)
                    };
                    let quad = super::super::corner_order(face % 2 == 1).map(corner);
                    if back && !flat {
                        for t in quad.as_chunks::<3>().0 {
                            verts.extend([t[0], t[2], t[1]]);
                        }
                    } else {
                        verts.extend(quad);
                    }
                }
            }
        }
    }
}

/// Winds these layers' triangles for the camera again (at the origin), once
/// they have been moved from where they were built.
pub(in crate::entity::model) fn face_camera(verts: &mut [EntityVertex]) {
    for t in verts.as_chunks_mut::<3>().0 {
        let [a, b, c] = t.map(|v| Vec3::from_array(v.pos));
        if t[0].torch[1] == BLENDED_MATERIAL && (b - a).cross(c - a).dot(a) > 0.0 {
            t.swap(1, 2);
        }
    }
}

/// One plain triangle of added light, corner colours and alphas given
/// (`RenderTypes.dragonRays`), seen from either side.
pub(in crate::entity) fn ray(out: &mut EntityMesh, corners: [(Vec3, [u8; 4]); 3]) {
    let [a, b, c] = corners.map(|(p, color)| EntityVertex {
        pos: p.to_array(),
        uv: [0.0; 2],
        color,
        light: [255, 255, 0, 255],
        torch: [255, BLENDED_MATERIAL, Mode::Ray as u8, 0],
    });
    let n = (corners[1].0 - corners[0].0).cross(corners[2].0 - corners[0].0);
    let verts = out.translucent_mut();
    // Counter-clockwise faces the camera.
    if n.dot(corners[0].0) > 0.0 { verts.extend([a, c, b]) } else { verts.extend([a, b, c]) }
}

#[cfg(test)]
mod tests {
    use super::super::super::rig::jtex;
    use super::*;

    const FRAME: BoxFrame = BoxFrame {
        rows: [[0.0625, 0.0, 0.0, 0.5], [0.0, 0.0625, 0.0, 0.2], [0.0, 0.0, 0.0625, -4.0]],
        shade: [10, 20, 30, 40, 50, 60],
    };

    fn draw(c: &Cuboid, layer: &Blend) -> Vec<EntityVertex> {
        let mut out = EntityMesh::default();
        push(&mut out, c, layer, None, &FRAME, ([200, 0, 0, 0], 90));
        assert!(out.is_empty() && out.skinned().is_empty(), "blended layers are blended triangles alone");
        out.translucent().to_vec()
    }

    /// A shell's vertices are the instanced box's, corner by corner, on the
    /// same texels; the far faces come first and every triangle is wound
    /// toward the camera.
    #[test]
    fn a_blended_box_matches_the_instanced_one_and_faces_the_camera() {
        let c = jtex([-4.0, 16.0, -4.0], [8.0; 3], [0, 0]);
        let verts = draw(&c, &Blend::new(SLIME, Mode::Mix));
        assert_eq!(verts.len(), 36);
        let mut solid = EntityMesh::flat();
        super::super::push(
            &mut solid,
            &c,
            &c.tex.unwrap(),
            (Skin::one(SLIME), None),
            &FRAME,
            ([200, 0, 0, 0], 90),
            ([0.0; 3], 0.0),
        );
        for v in &verts {
            let same = solid.iter().any(|s| {
                (0..3).all(|k| (s.pos[k] - v.pos[k]).abs() < 1e-5)
                    && (0..2).all(|k| (s.uv[k] - v.uv[k]).abs() < 2e-3)
                    && s.light == v.light
            });
            assert!(same, "{v:?}");
            assert_eq!(v.torch, [90, BLENDED_MATERIAL, 0, 1]);
        }
        let mut depth = Vec::new();
        for t in verts.as_chunks::<3>().0 {
            let [a, b, c] = [t[0], t[1], t[2]].map(|v| Vec3::from_array(v.pos));
            assert!((b - a).cross(c - a).dot(a) <= 0.0, "wound toward the camera");
            depth.push(t[0].light[1]);
        }
        // Seen from the front (+z here), the back (-z) face is drawn first.
        let at = |shade| depth.iter().position(|&s| s == shade).unwrap();
        assert!(at(50) < at(60), "{depth:?}");
        let wind = draw(&c, &Blend { shaded: false, ..Blend::new(BREEZE_WIND, Mode::Over) });
        assert!(wind.iter().all(|v| v.light[1] == 255 && v.torch == [90, BLENDED_MATERIAL, Mode::Over as u8, 0]));
    }

    /// A sliding texture wraps round its sheet: every texel read lies in
    /// the sheet, the face is still covered once, and a corner reads the
    /// texel `scroll` along from its own.
    #[test]
    fn a_sliding_layer_wraps_round_its_sheet() {
        // The breeze's widest wind box: its north and south faces span 72
        // of 128 texels with their sides.
        let c = jtex([-9.0, -8.0, -9.0], [18.0, 8.0, 18.0], [0, 0]);
        let [ox, oy] = ORIGINS[usize::from(BREEZE_WIND)].map(f32::from);
        for scroll in [0.0f32, 0.02, 0.37, 0.5, 0.64, 0.99] {
            let verts = draw(&c, &Blend { scroll: [scroll, scroll * 0.5], ..Blend::new(BREEZE_WIND, Mode::Over) });
            let mut area = [0.0f32; 6];
            for t in verts.as_chunks::<3>().0 {
                for v in t {
                    let (u, w) = (v.uv[0] - ox, v.uv[1] - oy);
                    assert!((0.0..=128.0).contains(&u) && (0.0..=128.0).contains(&w), "{scroll}: {u} {w}");
                }
                let [a, b, c] = [t[0], t[1], t[2]].map(|v| Vec3::from_array(v.pos));
                let face = usize::from(t[0].light[1] / 10 - 1);
                area[face] += (b - a).cross(c - a).length() * 0.5 * 256.0;
            }
            for (face, want) in [144.0, 144.0, 324.0, 324.0, 144.0, 144.0].into_iter().enumerate() {
                assert!((area[face] - want).abs() < 0.1, "{scroll}: face {face} covers {}", area[face]);
            }
        }
        // Texel (18, 18) of the north face's corner, slid by a quarter.
        assert_eq!(runs(18.0, 36.0, 32.0, 128.0)[1], None);
        let [Some(first), Some(second)] = runs(100.0, 120.0, 20.0, 128.0) else { panic!("cut in two") };
        assert!((first[1] - 0.4).abs() < 1e-4 && (first[3] - 128.0).abs() < 2e-3, "{first:?}");
        assert!((second[0] - 0.4).abs() < 1e-4 && second[2].abs() < 2e-3, "{second:?}");
        // Backwards (a face whose texels run against its axis).
        let [Some(first), Some(second)] = runs(120.0, 100.0, 20.0, 128.0) else { panic!("cut in two") };
        assert!(first[0] > first[1] || first[2] > first[3]);
        assert!((second[2] - 12.0).abs() < 2e-3 && second[3].abs() < 2e-3, "{second:?}");
    }

    /// The wither's armour slides by any amount, so an end of a face may
    /// come within a hair of the sheet's edge on either side.
    #[test]
    fn a_face_may_end_a_hair_from_the_sheet_s_edge() {
        for hair in (0..400).map(|i| i as f32 * 1e-5) {
            for scroll in [16.0 + hair, 16.0 - hair, 24.0 + hair, 24.0 - hair] {
                for (from, to) in [(40.0, 48.0), (48.0, 40.0)] {
                    let mut covered = 0.0;
                    for [t0, t1, u0, u1] in runs(from, to, scroll, 64.0).into_iter().flatten() {
                        assert!([u0, u1].iter().all(|u| (0.0..64.0).contains(u)), "{scroll}: {u0} {u1}");
                        covered += (t1 - t0).abs();
                    }
                    assert!((covered - 1.0).abs() < 1e-4, "{scroll}: {covered}");
                }
            }
        }
    }

    /// Rays face the camera whichever way round they are given.
    #[test]
    fn rays_are_seen_from_either_side() {
        let p = [Vec3::new(0.0, 0.0, -5.0), Vec3::new(1.0, 0.0, -5.0), Vec3::new(0.0, 1.0, -5.0)];
        for order in [[0, 1, 2], [0, 2, 1]] {
            let mut out = EntityMesh::default();
            ray(&mut out, order.map(|i| (p[i], [255; 4])));
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(out.translucent()[i].pos));
            assert!((b - a).cross(c - a).dot(a) < 0.0);
        }
    }

    /// A lit fuse's flash and the hurt overlay share a byte without meeting.
    #[test]
    fn the_white_flash_keeps_clear_of_the_hurt_overlay() {
        assert_eq!(overlay(255, ([255.0; 3], 0.8)), 255);
        assert_eq!(overlay(0, ([255.0; 3], 0.0)), 0);
        assert!(overlay(0, ([255.0; 3], 1.0)) < 127);
        assert_eq!(overlay(0, ([1.0, 0.4, 0.1], 0.5)), 0);
    }
}
