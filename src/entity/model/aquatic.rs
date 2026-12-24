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

/// A charging guardian's beam, from its eye to its target's middle.
pub(super) fn beam_segment(m: &Mob, alpha: f64) -> Option<(DVec3, DVec3)> {
    let a = m.aquatic.as_ref()?;
    let end = a.beam.filter(|_| a.charge > 0.0)?;
    // `GuardianRenderer.getPosition`: the target's place in this frame.
    let end = a.beam_was.unwrap_or(end).lerp(end, alpha);
    Some((m.previous_pos.lerp(m.pos, alpha) + DVec3::Y * m.shape().height * 0.5, end))
}

/// v1.14 Track 19: `GuardianRenderer.renderBeam`: two crossed strips that
/// scroll along the beam and turn about it, and a flare across it a block
/// past its end; violet at first, then yellow, always at full brightness.
pub(super) fn beam(m: &Mob, camera: DVec3, alpha: f32, out: &mut EntityMesh) {
    use skins::standing::Face;
    let Some((start, end)) = beam_segment(m, f64::from(alpha)) else { return };
    let (delta, from) = ((end - start).as_vec3(), (start - camera).as_vec3());
    let Some(dir) = delta.try_normalize() else { return };
    let length = delta.length() + 1.0;
    // `clientSideAttackTime` stops at the whole charge.
    let whole = if m.kind == MobKind::ElderGuardian { 60.0 } else { 80.0 };
    let ticks = (m.aquatic.as_ref().map_or(0.0, |a| a.charge) * 20.0).min(whole) + alpha;
    let hot = (ticks / whole).powi(2);
    let color = [64 + (hot * 191.0) as i32, 32 + (hot * 191.0) as i32, 128 - (hot * 64.0) as i32];
    let color = color.map(|c| c.clamp(0, 255) as u8);
    // The beam runs along y.
    let turn = Quat::from_rotation_y(FRAC_PI_2 - dir.z.atan2(dir.x)) * Quat::from_rotation_x(dir.y.acos());
    let place = |x: f32, y: f32, z: f32| from + turn * Vec3::new(x, y, z);
    let spin = ticks * 0.05 * -1.5;
    let round = |r: f32, eighths: f32| {
        let (sin, cos) = (spin + eighths * PI / 4.0).sin_cos();
        [cos * r, sin * r]
    };
    let mark = out.glow_start();
    let mut push = |corners: [(Vec3, [f32; 2]); 4]| {
        let face = Face { tex: skins::GUARDIAN_BEAM, corners, colors: [color; 4], normal: turn * Vec3::Y };
        face.push(out, ([255, 0, 0, 255], 255), true);
    };
    // The sheet, 0.4 blocks long, over and over.
    let v0 = -1.0 + (ticks * 0.5).fract();
    let v1 = v0 + length * 2.5;
    let mut v = v0;
    while v < v1 - 1e-4 {
        let sheet = (v + 1e-4).floor();
        let far = v1.min(sheet + 1.0);
        let at = |v: f32| (v - v0) / 2.5;
        for (a, b) in [(round(0.2, 4.0), round(0.2, 0.0)), (round(0.2, 2.0), round(0.2, 6.0))] {
            let corner = |[x, z]: [f32; 2], u: f32, v: f32| (place(x, at(v), z), [u, (v - sheet) * 32.0]);
            push([corner(a, 15.99, far), corner(a, 15.99, v), corner(b, 0.0, v), corner(b, 0.0, far)]);
        }
        v = far;
    }
    let row = if (ticks as u32).is_multiple_of(2) { 16.0 } else { 0.0 };
    let flare = [(3.0, [16.0, 15.99]), (1.0, [32.0, 15.99]), (7.0, [32.0, 0.0]), (5.0, [16.0, 0.0])];
    push(flare.map(|(eighths, [u, v])| {
        let [x, z] = round(0.282, eighths);
        (place(x, length, z), [u, v + row])
    }));
    out.unoutlined_since(mark);
}
