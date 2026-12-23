//! The guardian's eye and beam. (Its model is `mob_skins::guardian`; v1.14
//! Track 13: the other water mobs are in `water_mobs`.)
use super::*;

/// v1.0 gap Track 7c: `GuardianModel`'s eye on what the guardian watches
/// (`GuardianRenderer.getEntityToLookAt`: its attack target, else the
/// viewer): up to two pixels toward the side it is on (the square root
/// of the sine of its bearing from the guardian's heading, twice) and a
/// pixel down when it is below the eye.
pub(super) fn track_eye(m: &Mob, camera: DVec3, parts: &mut Parts) {
    if !matches!(m.kind, MobKind::Guardian | MobKind::ElderGuardian) {
        return;
    }
    let Some(eye) = parts.iter().position(|p| std::ptr::eq(p.boxes, mob_skins::guardian::EYE)) else { return };
    let from = m.pos + DVec3::Y * m.shape().height * 0.5;
    let target = m.aquatic.as_ref().and_then(|a| a.beam).unwrap_or(camera);
    let down = if target.y - from.y > 0.0 { 0.0 } else { 1.0 };
    // `viewVector` flattened, and the bearing turned a quarter round.
    let view = DVec3::new(f64::from(m.yaw.cos()), 0.0, f64::from(m.yaw.sin())) * f64::from(m.head_pitch.cos());
    let d = (from - target).with_y(0.0).normalize_or_zero();
    let dot = (view.x * d.z - view.z * d.x) as f32;
    let side = dot.abs().sqrt() * 2.0 * dot.signum();
    // `eye.x` and `eye.y` in the head's frame (Java's y runs down).
    let p = &mut parts.data[eye];
    p.pivot += p.rot * Vec3::new(side, -down, 0.0);
}

pub(super) fn beam_segment(m: &Mob) -> Option<(DVec3, DVec3)> {
    let a = m.aquatic.as_ref()?;
    let end = a.beam.filter(|_| a.charge > 0.0)?;
    Some((m.pos + DVec3::Y * m.shape().height * 0.5, end))
}

pub(super) fn beam(m: &Mob, camera: DVec3, out: &mut EntityMesh) {
    let Some((start, end)) = beam_segment(m) else { return };
    let delta = (end - start).as_vec3();
    let length = delta.length();
    if length < 0.01 {
        return;
    }
    let rot = Quat::from_rotation_arc(Vec3::Z, delta / length);
    let origin = (start - camera).as_vec3();
    let c = cube([-0.025, -0.025, 0.0], [0.025, 0.025, length], [220, 110, 65], 0);
    let start = out.glow_start();
    push_cuboid(out, &c, &|p| origin + rot * p, rot, ([255, 0, 0, 255], 255), ([255.0; 3], 0.0), 0.0);
    out.unoutlined_since(start);
}
