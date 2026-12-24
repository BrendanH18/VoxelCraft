//! v1.14 Track 19: end crystals as Java 26.4.1's `EndCrystalRenderer` draws
//! them ([`mob_skins::crystal`], posed by `EndCrystalModel.setupAnim`), and
//! the beam of light one sends to a block or, healing it, to a dragon
//! (`EnderDragonRenderer.submitCrystalBeams`).

use glam::Mat4;

use super::mob_skins::crystal;
use super::skins::standing::Face;
use super::*;
use crate::entity::crystal::{Crystal, Crystals};
use crate::entity::targets::Key;

/// `EndCrystalRenderer.getY`: how far the glass bobs, `age` ticks in.
fn bob(age: f32) -> f32 {
    let h = (age * 0.2).sin() / 2.0 + 0.5;
    (h * h + h) * 0.4 - 1.4
}

/// Every crystal and the beam it sends to a block (the respawn ritual's), but
/// for the one the view is `through`.
pub fn build_crystals(crystals: &Crystals, through: Option<Key>, camera: DVec3, alpha: f64, out: &mut EntityMesh) {
    let drawn = crystals.list.iter().enumerate().filter(|&(i, _)| through != Some(Key::Crystal(i)));
    for (_, c) in drawn {
        let rel = (c.pos - camera).as_vec3();
        // `Entity.tickCount` runs into the hundreds of thousands here; the
        // spin turns once in 120 ticks and the bob in 10 pi.
        let age = (f64::from(c.age) + alpha) as f32;
        let light = light_of(c);
        let mark = out.glow_start().in_color(out.outline_of(c.uuid));
        crystal(rel, age, c.show_bottom, light, out);
        out.glow_end(mark, c.map_data.has(crate::entity::flags::Flag::Glowing));
        if let Some(target) = c.beam {
            let to = (target.as_dvec3() + DVec3::splat(0.5) - c.pos).as_vec3();
            beam(rel + to, Vec3::Y * bob(age) - to, age, light, out);
        }
    }
}

fn light_of(c: &Crystal) -> ([u8; 4], u8) {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0) as u8;
    ([byte(c.light.0), 0, 0, 0], byte(c.light.1))
}

/// The dragon's end of the healing beam: `to` where the dragon stands,
/// `time` its own age in ticks.
pub(in crate::entity) fn healing_beam(
    c: &Crystal,
    dragon: DVec3,
    camera: DVec3,
    (time, alpha): (f32, f64),
    light: ([u8; 4], u8),
    out: &mut EntityMesh,
) {
    let from = c.pos + DVec3::Y * f64::from(bob((f64::from(c.age) + alpha) as f32));
    beam((dragon - camera).as_vec3(), (from - dragon).as_vec3(), time, light, out);
}

/// `EndCrystalModel` at twice its size, half a block down: the slab if it
/// has one, and the core in two cages, each turned within the last.
fn crystal(rel: Vec3, age: f32, slab: bool, light: ([u8; 4], u8), out: &mut EntityMesh) {
    let spin = (age * 3.0 % 360.0).to_radians();
    let tilt = Quat::from_axis_angle(Vec3::new(1.0, 0.0, 1.0).normalize(), PI / 3.0);
    let turn = Mat4::from_rotation_y(spin);
    let tip = Mat4::from_quat(tilt);
    // Java's stack in pixels: not flipped, as a mob's is.
    let base = Mat4::from_translation(rel)
        * Mat4::from_scale(Vec3::splat(2.0))
        * Mat4::from_translation(Vec3::Y * -0.5)
        * Mat4::from_scale(Vec3::splat(1.0 / 16.0));
    if slab {
        part(crystal::BASE, base, light, out);
    }
    let up = crystal::BONES[crystal::GLASS].at[1] + bob(age) * 16.0 / 2.0;
    let mut at = base * Mat4::from_translation(Vec3::Y * up) * turn * tip;
    part(crystal::GLASS, at, light, out);
    for bone in [crystal::INNER, crystal::CORE] {
        at = at * tip * turn * Mat4::from_scale(Vec3::splat(crystal::SCALE[bone]));
        part(bone, at, light, out);
    }
}

/// One of the model's parts where Java's stack stands, in pixels, y as the
/// model's.
fn part(bone: usize, at: Mat4, light: ([u8; 4], u8), out: &mut EntityMesh) {
    let m = at * Mat4::from_rotation_x(PI);
    let turn = m.to_scale_rotation_translation().1;
    let frame = BoxFrame::new(&|v: Vec3| m.transform_point3(v), turn);
    for c in crystal::BONES[bone].boxes {
        if let Some(tex) = &c.tex {
            skins::push(out, c, tex, (skins::Skin::one(skins::END_CRYSTAL), None), &frame, light, (FIRE, 0.0));
        }
    }
}

/// `submitCrystalBeams`: an eight-sided tube from two blocks over `rel`,
/// where it is thin and black, along `delta`, where it is wide and white.
/// The picture runs along it, 32 blocks to a sheet, and slides back a
/// hundredth of one a tick.
fn beam(rel: Vec3, delta: Vec3, time: f32, light: ([u8; 4], u8), out: &mut EntityMesh) {
    let flat = delta.x.hypot(delta.z);
    let length = delta.length();
    if length < 1e-3 {
        return;
    }
    let turn = Quat::from_rotation_y(-delta.z.atan2(delta.x) - FRAC_PI_2)
        * Quat::from_rotation_x(-flat.atan2(delta.y) - FRAC_PI_2);
    let from = rel + Vec3::Y * 2.0;
    // Whole sheets off the time make no difference to the picture.
    let start = -(time.rem_euclid(100.0) * 0.01);
    let end = start + length / 32.0;
    let [w, h] = skins::size(skins::END_CRYSTAL_BEAM).map(|v| v as f32);
    let ring = |i: usize| {
        let (sin, cos) = (i as f32 * TAU / 8.0).sin_cos();
        Vec3::new(sin * 0.75, cos * 0.75, 0.0)
    };
    // Along the beam, `v` in sheets.
    let along = |edge: Vec3, v: f32| {
        let t = (v - start) / (end - start);
        let shown = (t * 255.0).round() as u8;
        (from + turn * (edge * (0.2 + 0.8 * t) + Vec3::Z * (length * t)), [shown; 3])
    };
    let mut near = start;
    while near < end - 1e-5 {
        let sheet = (near + 1e-4).floor();
        let far = end.min(sheet + 1.0);
        for i in 0..8 {
            let (a, b) = (ring(i), ring(i + 1));
            let corners = [(a, i, near), (a, i, far), (b, i + 1, far), (b, i + 1, near)];
            let placed = corners.map(|(edge, i, v)| {
                let (p, shown) = along(edge, v);
                ((p, [i as f32 / 8.0 * w, (v - sheet) * h]), shown)
            });
            let face = Face {
                tex: skins::END_CRYSTAL_BEAM,
                corners: placed.map(|c| c.0),
                colors: placed.map(|c| c.1),
                normal: turn * Vec3::NEG_Y,
            };
            face.push(out, light, true);
        }
        near = far;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The beam runs from two blocks over its target's middle to the
    /// crystal's core (`submitCrystalBeams(-dx, -dy + crystalY, -dz)`), a
    /// fifth as wide and black at the far end, and its picture is cut where
    /// a sheet ends.
    #[test]
    fn a_beam_reaches_from_over_its_target_to_the_crystal() {
        let mut crystals = Crystals::default();
        crystals.spawn(DVec3::new(0.5, 70.0, 0.5), Some(glam::IVec3::new(30, 100, 40)), true, false);
        crystals.list[0].age = 40;
        let mut out = EntityMesh::default();
        build_crystals(&crystals, None, DVec3::ZERO, 0.0, &mut out);
        assert_eq!(out.skinned().len(), 4, "two cages, a core and a slab");
        let length = Vec3::new(30.0, 30.5 - bob(40.0), 40.0).length();
        let sheets = (length / 32.0 + 0.4).ceil() as usize;
        assert_eq!(out.len(), 8 * 6 * sheets, "{length} blocks over {sheets} sheets");
        let near = DVec3::new(30.5, 102.5, 40.5).as_vec3();
        let far = Vec3::new(0.5, 72.0 + bob(40.0), 0.5);
        let axis = (far - near).normalize();
        for v in out.iter() {
            let p = Vec3::from_array(v.pos) - near;
            let t = p.dot(axis) / length;
            let radius = (p - axis * p.dot(axis)).length();
            assert!((radius - 0.75 * (0.2 + 0.8 * t)).abs() < 1e-3, "{t}: {radius}");
            assert!((f32::from(v.color[0]) - t * 255.0).abs() < 1.0);
        }
        // The core hangs where the beam ends.
        let core = &out.skinned()[3];
        let mid = Vec3::from_array(core.rows.map(|r| r[3]));
        assert!((mid - far).length() < 1e-3, "{mid} {far}");
    }

    /// `EndCrystalRenderer.getY`.
    #[test]
    fn the_glass_bobs_between_three_fifths_and_seven_fifths_down() {
        let all = (0..200).map(|i| bob(i as f32 * 0.25)).collect::<Vec<_>>();
        let (lo, hi) = all.iter().fold((f32::MAX, f32::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        assert!((lo + 1.4).abs() < 1e-3 && (hi + 0.6).abs() < 1e-3, "{lo} {hi}");
    }
}
