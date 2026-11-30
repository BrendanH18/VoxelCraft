//! v1.0 second gap round R8b: a trial spawner's spinning display mob
//! (`TrialSpawnerRenderer`, through `SpawnerRenderer.submitEntityInSpawner`):
//! the mob its next spawn will make, drawn with its own model inside the
//! cage, scaled to fit, turning as the spawner's `spin` says.

use super::*;
use glam::Mat4;

/// `TrialSpawnerRenderer.extractSpawnerData`'s scale: 0.53125, divided by
/// the mob's larger box side when that is over one block.
pub fn display_scale(width: f32, height: f32) -> f32 {
    let longest = width.max(height);
    if longest > 1.0 { 0.53125 / longest } else { 0.53125 }
}

/// `SpawnerRenderer.submitEntityInSpawner`'s pose, from the mob's model
/// space (blocks, feet at the origin) to the spawner cell's: up 0.4 to the
/// cell's middle, turned `spin` degrees about Y, down 0.2, tipped back 30
/// degrees, scaled.
pub fn display_transform(spin_degrees: f32, scale: f32) -> Mat4 {
    Mat4::from_translation(Vec3::new(0.5, 0.4, 0.5))
        * Mat4::from_rotation_y(spin_degrees.to_radians())
        * Mat4::from_translation(Vec3::new(0.0, -0.2, 0.0))
        * Mat4::from_rotation_x((-30.0f32).to_radians())
        * Mat4::from_scale(Vec3::splat(scale))
}

/// Draws the display mob of every trial spawner within Java's 64 blocks
/// (`BlockEntityRenderer.shouldRender`), `alpha` of a tick on, lit as the
/// spawner's cell is.
pub fn build_spawner_displays(
    world: &crate::world::World,
    camera: DVec3,
    alpha: f64,
    view: impl Into<crate::entity::draw_distance::DrawDistance>,
    out: &mut EntityMesh,
) {
    let view = view.into();
    for (p, potential, o_spin, spin) in world.trial_spawner_displays() {
        if !view.conduit(p.as_dvec3() + DVec3::splat(0.5), camera) {
            continue;
        }
        // The display entity, as `loadEntityRecursive` makes it from the
        // spawn data: Java's yaw 0 (facing south), not ticked.
        let mut m = Mob::new(potential.kind, DVec3::ZERO, std::f32::consts::FRAC_PI_2);
        m.baby = potential.baby;
        if let Some(size) = potential.size {
            m.set_size(size);
        }
        let cell = p.as_dvec3() + DVec3::splat(0.5);
        m.sky_light = crate::entity::sky_light(world, cell);
        let emission = crate::world::trial::emission(world.get_block(p).map_or(0, |b| b.0));
        m.block_light = f32::from(world.block_light(p).max(emission)) / 15.0;
        let shape = m.shape();
        let scale = display_scale((shape.half_width * 2.0) as f32, shape.height as f32);
        // `Mth.lerp(partialTicks, oSpin, spin) * 10`.
        let spin = ((o_spin + (spin - o_spin) * alpha) * 10.0) as f32;
        let to_cell = Mat4::from_translation((p.as_dvec3() - camera).as_vec3()) * display_transform(spin, scale);
        let mut scratch = EntityMesh::default();
        build(std::slice::from_ref(&m), DVec3::ZERO, Vec3::Y, 64.0, 1.0, &mut scratch);
        let place =
            |v: EntityVertex| EntityVertex { pos: to_cell.transform_point3(Vec3::from_array(v.pos)).to_array(), ..v };
        let boxes: Vec<EntityVertex> =
            scratch.boxes().iter().flat_map(|b| (0..BOX_VERTICES).map(move |i| b.vertex(i))).map(place).collect();
        out.extend(boxes);
        out.extend(scratch.iter().copied().map(place));
        let blended: Vec<EntityVertex> = scratch.translucent().iter().copied().map(place).collect();
        out.translucent_mut().extend(blended);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `extractSpawnerData`'s scale and `submitEntityInSpawner`'s pose: a
    /// zombie (0.6 x 1.95) at 0.53125 / 1.95; a chicken (0.4 x 0.7) at
    /// 0.53125; its feet at the cell's middle, 0.2 below the pivot, turned
    /// and tipped back.
    #[test]
    fn the_display_mob_takes_javas_scale_and_pose() {
        assert!((display_scale(0.6, 1.95) - 0.53125 / 1.95).abs() < 1e-6);
        assert_eq!(display_scale(0.4, 0.7), 0.53125);
        let t = display_transform(0.0, 0.5);
        let feet = t.transform_point3(Vec3::ZERO);
        assert!((feet - Vec3::new(0.5, 0.2, 0.5)).length() < 1e-6, "{feet}");
        // A point a block up the mob tips back (toward -z) by 30 degrees.
        let head = t.transform_point3(Vec3::Y) - feet;
        assert!(
            (head - Vec3::new(0.0, 0.5 * 30f32.to_radians().cos(), -0.5 * 30f32.to_radians().sin())).length() < 1e-5,
            "{head}"
        );
        let turned = display_transform(90.0, 0.5).transform_point3(Vec3::Y) - feet;
        assert!((turned - Vec3::new(-0.25, 0.5 * 30f32.to_radians().cos(), 0.0)).length() < 1e-5, "{turned}");
    }
}
