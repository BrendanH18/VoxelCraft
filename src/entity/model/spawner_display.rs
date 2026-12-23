//! v1.0 second gap round R8b: a trial spawner's spinning display mob
//! (`TrialSpawnerRenderer`, through `SpawnerRenderer.submitEntityInSpawner`):
//! the mob its next spawn will make, drawn with its own model inside the
//! cage, scaled to fit, turning as the spawner's `spin` says. v1.14, after
//! its tracks: and an ordinary spawner's (`SpawnerRenderer`), which has no
//! more to go by than the mob's kind.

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

/// What one spawner shows: the mob its next spawn will make.
struct Shown {
    cell: glam::IVec3,
    kind: MobKind,
    baby: bool,
    size: Option<u8>,
    o_spin: f64,
    spin: f64,
}

/// Every loaded spawner that shows a mob, trial spawners first.
fn shown(world: &crate::world::World) -> impl Iterator<Item = Shown> + '_ {
    let trial = world.trial_spawner_displays().map(|(cell, potential, o_spin, spin)| Shown {
        cell,
        kind: potential.kind,
        baby: potential.baby,
        size: potential.size,
        o_spin,
        spin,
    });
    trial.chain(world.cage_displays().map(|(cell, kind, o_spin, spin)| Shown {
        cell,
        kind,
        baby: false,
        size: None,
        o_spin,
        spin,
    }))
}

/// Draws the display mob of every spawner within Java's 64 blocks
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
    for Shown { cell: p, kind, baby, size, o_spin, spin } in shown(world) {
        if !view.conduit(p.as_dvec3() + DVec3::splat(0.5), camera) {
            continue;
        }
        // The display entity, as `loadEntityRecursive` makes it from the
        // spawn data: Java's yaw 0 (facing south), not ticked.
        let mut m = Mob::new(kind, DVec3::ZERO, std::f32::consts::FRAC_PI_2);
        m.baby = baby;
        if let Some(size) = size {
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
        // v1.14 Track 11: the textured mobs' boxes, and their see-through
        // layers turned to the camera that sees them here.
        for b in scratch.skinned() {
            skins::emit(out, b.placed(&to_cell));
        }
        let from = out.translucent_mut().len();
        out.translucent_mut().extend(scratch.translucent().iter().copied().map(place));
        skins::blended::face_camera(&mut out.translucent_mut()[from..]);
        // Blocks that are part of a mob (a snow golem's pumpkin, and v1.14
        // Track 19's placed ones, a mooshroom's mushrooms). What it holds
        // comes with spawning (`finalizeSpawn`), which a display entity
        // never went through.
        for h in scratch.held_items().iter().filter(|h| h.block.is_some()) {
            out.push_held(HeldItemModel { transform: to_cell * h.transform, ..*h });
        }
        for b in scratch.placed_blocks() {
            out.push_block(PlacedBlock { transform: to_cell * b.transform, ..*b });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::trial::{TrialPlayer, TrialRules};
    use crate::world::trial::{TRIAL_SPAWNER, spawner::Potential};

    /// v1.14 Track 11: what a waiting trial spawner set to `config` draws,
    /// relative to `camera`.
    fn display(config: &str, camera: DVec3) -> (Potential, EntityMesh) {
        let generator = std::sync::Arc::new(crate::world::terrain::Generator::new(91));
        let mut w = crate::world::World::new_headless(generator, Default::default(), 2);
        for x in -1..=1 {
            for z in -1..=1 {
                w.load_test_column(glam::IVec2::new(x, z), 63);
            }
        }
        let p = glam::IVec3::new(8, 64, 8);
        w.set_block(p, TRIAL_SPAWNER);
        assert!(w.set_trial_spawner_config(p, config), "{config}");
        let pos = DVec3::new(8.5, 64.0, 40.5);
        let player = TrialPlayer {
            id: crate::entity::PlayerId(0),
            pos,
            eye: pos + DVec3::Y * 1.62,
            counts: true,
            counts_for_vaults: true,
            bad_omen: None,
            trial_omen: false,
        };
        let mut e = crate::entity::Entities::new(5);
        for _ in 0..3 {
            w.maps.game_ticks += 1;
            e.tick_trial(&mut w, &[player], TrialRules { spawner_blocks: true, spawn_mobs: true, peaceful: false });
        }
        let potential = w.trial_spawner_displays().next().expect("a display mob").1;
        let mut out = EntityMesh::default();
        build_spawner_displays(&w, camera, 0.5, 64.0, &mut out);
        (potential, out)
    }

    /// v1.14 Track 11: every mob of a trial chamber shows in its spawner,
    /// the textured ones too: the boxes of its own model, inside the cage.
    #[test]
    fn textured_mobs_show_in_a_trial_spawner_s_cage() {
        let camera = DVec3::new(8.5, 65.6, 12.5);
        for config in [
            "breeze",
            "melee/zombie",
            "melee/husk",
            "melee/spider",
            "ranged/skeleton",
            "ranged/stray",
            "small_melee/slime",
            "small_melee/silverfish",
            "small_melee/cave_spider",
        ] {
            let (potential, mesh) = display(&format!("trial_chamber/{config}"), camera);
            assert!(config.ends_with(&potential.kind.name().to_lowercase().replace(' ', "_")), "{config}");
            let mut m = Mob::new(potential.kind, DVec3::ZERO, 0.0);
            m.baby = potential.baby;
            if let Some(size) = potential.size {
                m.set_size(size);
            }
            let mut own = EntityMesh::default();
            build(std::slice::from_ref(&m), DVec3::ZERO, Vec3::Y, 64.0, 1.0, &mut own);
            assert!(!own.skinned().is_empty(), "{config} is textured");
            assert_eq!(mesh.skinned().len(), own.skinned().len(), "{config}");
            let cage = Vec3::new(8.5, 64.5, 8.5) - camera.as_vec3();
            for v in mesh.expanded() {
                let away = Vec3::from_array(v.pos) - cage;
                assert!(away.abs().max_element() < 0.75, "{config}: {away} from the cage's middle");
            }
        }
    }

    /// A slime's shell in the cage shows the sides that face the camera,
    /// wherever it stands.
    #[test]
    fn a_shell_in_the_cage_is_wound_for_its_camera() {
        for camera in [DVec3::new(8.5, 65.6, 12.5), DVec3::new(3.5, 62.0, 7.5), DVec3::new(10.0, 67.0, 4.0)] {
            let (_, mesh) = display("trial_chamber/small_melee/slime", camera);
            assert_eq!(mesh.translucent().len(), 36);
            for t in mesh.translucent().as_chunks::<3>().0 {
                let [a, b, c] = t.map(|v| Vec3::from_array(v.pos));
                assert!((b - a).cross(c - a).dot(a) <= 0.0, "{camera}: turned from the camera");
            }
        }
    }

    /// An ordinary spawner shows the mob it will make next, any mob, in its
    /// own model; one that has none shows nothing.
    #[test]
    fn an_ordinary_spawner_shows_its_mob_too() {
        let generator = std::sync::Arc::new(crate::world::terrain::Generator::new(91));
        let mut w = crate::world::World::new_headless(generator, Default::default(), 2);
        w.load_test_column(glam::IVec2::ZERO, 63);
        let p = glam::IVec3::new(8, 64, 8);
        w.set_block(p, crate::world::block::Block::SPAWNER);
        let camera = DVec3::new(8.5, 65.6, 12.5);
        let draw = |w: &crate::world::World, camera: DVec3| {
            let mut out = EntityMesh::default();
            build_spawner_displays(w, camera, 0.5, 64.0, &mut out);
            out
        };
        assert!(draw(&w, camera).expanded().is_empty(), "a new cage is empty");
        for kind in MobKind::ALL {
            assert!(w.set_spawner(p, kind));
            let mesh = draw(&w, camera);
            let cage = Vec3::new(8.5, 64.5, 8.5) - camera.as_vec3();
            assert!(!mesh.expanded().is_empty(), "{kind:?}");
            for v in mesh.expanded() {
                let away = Vec3::from_array(v.pos) - cage;
                // A happy ghast's or squid's arms may hang out of the cage, as in Java.
                assert!(away.abs().max_element() < 1.6, "{kind:?}: {away} from the cage's middle");
            }
        }
        w.set_spawner(p, MobKind::SnowGolem);
        assert_eq!(draw(&w, camera).held_items().len(), 1, "with its pumpkin on");
        w.set_spawner(p, MobKind::Mooshroom);
        let mushrooms = draw(&w, camera).placed_blocks().to_vec();
        assert_eq!(mushrooms.len(), 3, "with its mushrooms on");
        for b in mushrooms {
            let away = b.transform.transform_point3(Vec3::splat(0.5)) - (Vec3::new(8.5, 64.5, 8.5) - camera.as_vec3());
            assert!(away.length() < 0.6, "{away} from the cage's middle");
        }
        // It turns: ten degrees a unit of `spin`.
        w.set_spawner(p, MobKind::Creeper);
        let still = draw(&w, camera).skinned()[0];
        for _ in 0..4 {
            w.tick_cages(|_| true);
        }
        assert_ne!(draw(&w, camera).skinned()[0].rows, still.rows);
        assert!(draw(&w, camera + DVec3::X * 70.0).expanded().is_empty(), "past 64 blocks");
    }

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
