//! v1.0 second gap round R8b: the elder guardian's curse
//! (`ClientboundGameEventPacket.GUARDIAN_ELDER_EFFECT`): an
//! `ElderGuardianParticle` before the cursed player's eyes for 30 ticks,
//! drawn as `ElderGuardianParticleGroup` draws it: the elder's model, fading
//! in and out (`0.05 + 0.5 sin(age / 30 * pi)`), tipping from 60 degrees up
//! to 90 down as it fades, at full brightness. The model is the game's own
//! elder guardian.

use super::skins::blended::{BLENDED_MATERIAL, Mode};
use super::*;
use glam::Mat4;

/// `ElderGuardianParticle.lifetime`.
pub const CURSE_TICKS: u32 = 30;
/// `ElderGuardianParticleGroup`'s scale.
const SCALE: f32 = 0.425_531_92;
/// `LivingEntityRenderer`'s lift of a model's origin above the feet.
const MODEL_LIFT: f32 = 1.501;

/// The curse's alpha `age` ticks in (`0.05 + 0.5 sin(age / 30 * pi)`).
pub fn curse_alpha(age: f32) -> f32 {
    0.05 + 0.5 * (age / CURSE_TICKS as f32 * std::f32::consts::PI).sin()
}

/// The curse's pose `age` ticks in, from the elder's model (feet at the
/// origin, facing +z, as [`build`] draws it) to camera-relative blocks for
/// a camera looking along `forward`: `camera.rotation()`, a tip of `60 -
/// 150 * age / 30` degrees about x, then Java's model space (y and z
/// flipped, the model's origin 1.501 above the feet) scaled by 0.4255 and
/// moved 3.5 model units ahead.
pub fn curse_transform(age: f32, forward: Vec3) -> Mat4 {
    let f = forward.normalize_or(Vec3::NEG_Z);
    let camera = Mat4::from_rotation_y((-f.x).atan2(-f.z)) * Mat4::from_rotation_x(f.y.clamp(-1.0, 1.0).asin());
    let tip = Mat4::from_rotation_x((60.0 - 150.0 * age / CURSE_TICKS as f32).to_radians());
    // `scale(k, -k, -k)`, `translate(0, -0.56, 3.5)`, then the bare model's
    // (x, 1.501 - y, -z) from the entity's.
    let model = Mat4::from_scale(Vec3::new(SCALE, -SCALE, -SCALE))
        * Mat4::from_translation(Vec3::new(0.0, -0.56, 3.5))
        * Mat4::from_translation(Vec3::new(0.0, MODEL_LIFT, 0.0))
        * Mat4::from_scale(Vec3::new(1.0, -1.0, -1.0));
    camera * tip * model
}

/// Draws the curse `age` ticks (with the partial tick) into its life before
/// a camera looking along `forward`, with the blended triangles.
pub fn build_elder_curse(age: f32, forward: Vec3, out: &mut EntityMesh) {
    let alpha = (curse_alpha(age).clamp(0.0, 1.0) * 255.0) as u8;
    let to_view = curse_transform(age, forward);
    let mut elder = Mob::new(MobKind::ElderGuardian, DVec3::ZERO, std::f32::consts::FRAC_PI_2);
    elder.sky_light = 1.0;
    elder.block_light = 1.0;
    let mut scratch = EntityMesh::default();
    build(std::slice::from_ref(&elder), DVec3::ZERO, Vec3::Y, 64.0, 1.0, &mut scratch);
    // Light 15728880: full brightness (emissive), every face blended.
    let fade = |v: EntityVertex| EntityVertex {
        pos: to_view.transform_point3(Vec3::from_array(v.pos)).to_array(),
        color: [255, 255, 255, alpha],
        light: [255, v.light[1], 0, 255],
        torch: [255, BLENDED_MATERIAL, Mode::Over as u8, 0],
        ..v
    };
    out.translucent_mut().extend(scratch.skinned().iter().flat_map(|b| b.expand()).map(fade));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ElderGuardianParticleGroup`: faint at the ends, at its most opaque
    /// (0.55) half way, and in front of the camera, close to eye level.
    #[test]
    fn the_curse_fades_in_and_out_before_the_eyes() {
        assert!((curse_alpha(0.0) - 0.05).abs() < 1e-6);
        assert!((curse_alpha(15.0) - 0.55).abs() < 1e-6);
        assert!((curse_alpha(30.0) - 0.05).abs() < 1e-5);
        for forward in [Vec3::X, Vec3::NEG_Z, Vec3::new(0.3, -0.5, 0.8)] {
            let f = forward.normalize();
            // Half way (no tip left: 60 - 75 = -15 degrees), the model's
            // middle (about a block up) is ahead of the camera.
            let middle = curse_transform(15.0, f).transform_point3(Vec3::new(0.0, 1.0, 0.0));
            assert!(middle.dot(f) > 1.0, "{forward}: {middle}");
            assert!((middle - f * middle.dot(f)).length() < 0.6, "{forward}: {middle}");
        }
        let mut out = EntityMesh::default();
        build_elder_curse(15.0, Vec3::X, &mut out);
        assert!(out.is_empty() && !out.translucent().is_empty());
        // The elder's textured boxes, all of them, at the curse's alpha.
        assert_eq!(
            out.translucent().len(),
            mob_skins::guardian::BONES.iter().map(|b| b.boxes.len() * 36).sum::<usize>()
        );
        assert!(out.translucent().iter().all(|v| v.torch[1] == BLENDED_MATERIAL && v.color == [255, 255, 255, 140]));
    }
}
