//! v1.0 second gap round R12d: the hostile leftovers of R12b and R12c
//! (the spider's light, mob melee effects, the skeleton's arrow at mobs).
use glam::{DVec3, IVec3};

use super::*;
use crate::entity::{BlockSource, Entities, EntityEvent, PlayerId, Target};
use crate::physics::test_util::Grid;
use crate::simulation::difficulty::Difficulty;
use crate::simulation::effects::Effect;
use crate::simulation::lighting::SpawnLight;
use crate::world::block::Block;
use crate::world::terrain::Dimension;

fn ctx(players: Vec<Target>, light: SpawnLight, daylight: f32) -> Ctx {
    Ctx { players, daylight, spawn_light: light, spawning: false, raining: false, dimension: Dimension::Overworld }
}

fn spawn(e: &mut Entities, kind: MobKind, pos: DVec3) -> usize {
    e.spawn(kind, pos);
    e.ensure_mob_ids();
    let i = e.mobs.len() - 1;
    e.mobs[i].persistent = true;
    e.mobs[i].on_ground = true;
    i
}

/// Flat ground with one sky and block light everywhere above it.
struct Lit {
    grid: Grid,
    sky: u8,
    block: u8,
}

impl BlockSource for Lit {
    fn block(&self, p: IVec3) -> Option<Block> {
        self.grid.block(p)
    }
}

impl MobWorld for Lit {
    fn loaded(&self, _: IVec3) -> bool {
        true
    }
    fn surface(&self, _: i32, _: i32) -> Option<i32> {
        Some(self.grid.floor_y - 1)
    }
    fn exposed(&self, p: IVec3) -> bool {
        p.y >= self.grid.floor_y && self.sky == 15
    }
    fn block_light(&self, _: IVec3) -> u8 {
        self.block
    }
    fn sky_light_level(&self, _: IVec3) -> Option<u8> {
        Some(self.sky)
    }
}

/// `getLightLevelDependentMagicValue` reads the light at the spider's
/// eyes: a spider in a dark cave at noon takes its target, one under
/// torchlight at night doesn't; the value is Java's curve.
#[test]
fn spiders_read_the_light_at_their_eyes() {
    let player = |at| vec![Target::new(PlayerId(1), at, true)];
    let at = DVec3::new(6.5, 0.0, 0.5);
    for (sky, block, light, daylight, hunts) in [
        // A cave at noon: no sky light reaches it.
        (0, 0, SpawnLight::DAY, 1.0, true),
        // Open sky at noon.
        (15, 0, SpawnLight::DAY, 1.0, false),
        // Torchlight at night.
        (15, 14, SpawnLight::NIGHT, 0.0, false),
        // Open sky at night.
        (15, 0, SpawnLight::NIGHT, 0.0, true),
    ] {
        let world = Lit { grid: Grid::flat(0), sky, block };
        let mut e = Entities::new(5);
        let s = spawn(&mut e, MobKind::Spider, DVec3::new(0.5, 0.0, 0.5));
        let c = ctx(player(at), light, daylight);
        for _ in 0..60 {
            e.update(0.05, &world, &c);
        }
        assert_eq!(e.mobs[s].hostile_target().is_some(), hunts, "sky {sky} block {block} daylight {daylight}");
    }
    // Java's numbers: raw 7 gives 7/15 / (4 - 3 * 7/15) = 0.1795...
    let world = Lit { grid: Grid::flat(0), sky: 7, block: 0 };
    let m = Mob::new(MobKind::Spider, DVec3::new(0.5, 0.0, 0.5), 0.0);
    let v = m.light_magic_value(&world, &ctx(Vec::new(), SpawnLight::DAY, 1.0));
    let raw = 7.0f32 / 15.0;
    assert!((v - raw / (4.0 - 3.0 * raw)).abs() < 1e-6, "{v}");
}

/// A wither skeleton's melee hit on a mob withers it for 200 ticks and a
/// cave spider's poisons it for 7 seconds on Normal and 15 on Hard (none
/// on Easy), as on players; a hit the target refuses adds nothing, and
/// `canBeAffected` keeps Poison off the undead.
#[test]
fn wither_skeletons_and_cave_spiders_hit_mobs_with_their_effects() {
    let hit = |e: &mut Entities, target: usize, attacker: usize| {
        let (target, attacker) = (e.mobs[target].uid, e.mobs[attacker].uid);
        let mut events =
            vec![EntityEvent::MobHit { target, attacker, damage: 1.0, knockback: DVec3::ZERO, melee: true }];
        e.resolve_mob_hits(&mut events);
    };
    let mut e = Entities::new(3);
    let ws = spawn(&mut e, MobKind::WitherSkeleton, DVec3::new(0.5, 0.0, 0.5));
    let pig = spawn(&mut e, MobKind::Pig, DVec3::new(1.5, 0.0, 0.5));
    hit(&mut e, pig, ws);
    assert_eq!(e.mobs[pig].effects.get(Effect::Wither).map(|a| (a.amplifier, a.ticks)), Some((0, 200)));
    for (difficulty, ticks) in [(Difficulty::Easy, None), (Difficulty::Normal, Some(140)), (Difficulty::Hard, Some(300))] {
        let mut e = Entities::new(3);
        let cs = spawn(&mut e, MobKind::CaveSpider, DVec3::new(0.5, 0.0, 0.5));
        let pig = spawn(&mut e, MobKind::Pig, DVec3::new(1.5, 0.0, 0.5));
        let zombie = spawn(&mut e, MobKind::Zombie, DVec3::new(-1.5, 0.0, 0.5));
        e.mobs[cs].difficulty = difficulty;
        hit(&mut e, pig, cs);
        assert_eq!(e.mobs[pig].effects.get(Effect::Poison).map(|a| a.ticks), ticks, "{difficulty:?}");
        hit(&mut e, zombie, cs);
        assert!(!e.mobs[zombie].effects.has(Effect::Poison), "the undead aren't poisoned");
    }
    // A projectile (not melee) adds nothing.
    let mut e = Entities::new(3);
    let ws = spawn(&mut e, MobKind::WitherSkeleton, DVec3::new(0.5, 0.0, 0.5));
    let pig = spawn(&mut e, MobKind::Pig, DVec3::new(1.5, 0.0, 0.5));
    let (target, attacker) = (e.mobs[pig].uid, e.mobs[ws].uid);
    let mut events = vec![EntityEvent::MobHit { target, attacker, damage: 1.0, knockback: DVec3::ZERO, melee: false }];
    e.resolve_mob_hits(&mut events);
    assert!(!e.mobs[pig].effects.has(Effect::Wither));
}

/// `AbstractSkeleton.performRangedAttack` at a mob: the arrow starts at
/// the skeleton's x and z, 0.1 below its eyes, and flies at 1.6 blocks a
/// tick toward the target's third of its height, lifted by a fifth of the
/// horizontal distance (within the spread); the stray's arrow carries
/// Slowness.
#[test]
fn skeleton_arrows_at_mobs_are_javas() {
    let view = View {
        pos: DVec3::new(10.0, 0.0, 0.0),
        eye: 2.43,
        shape: crate::physics::Shape { half_width: 0.7, height: 2.7 },
        alive: true,
    };
    let pos = DVec3::new(0.0, 0.0, 0.0);
    let eye_y = 1.74;
    let mut rng = Rng::new(9);
    let (from, vel) = java_mob_arrow(pos, eye_y, &view, Difficulty::Peaceful, &mut rng);
    assert_eq!(from, DVec3::new(0.0, eye_y - 0.1, 0.0));
    // Peaceful's uncertainty is 14: compare the direction loosely, the
    // speed exactly (the triangle noise is added before scaling).
    let aim = DVec3::new(10.0, 2.7 / 3.0 - (eye_y - 0.1) + 10.0 * f64::from(0.2_f32), 0.0).normalize();
    assert!((vel.normalize() - aim).length() < 0.25, "{vel}");
    let (_, exact) = {
        // With no spread at all (`uncertainty` 14 - 4 * 3 = 2 on Hard is
        // the smallest): within 0.07 of the aim.
        java_mob_arrow(pos, eye_y, &view, Difficulty::Hard, &mut rng)
    };
    assert!((exact.normalize() - aim).length() < 0.07, "{exact}");
    let speed = exact.length() / crate::knockback::TICK_RATE;
    assert!((1.5..1.7).contains(&speed), "{speed}");

    // Through the bow goal: a stray at a baby turtle on land looses a Java
    // mob arrow with Slowness.
    let world = Grid::flat(0);
    let mut e = Entities::new(11);
    let stray = spawn(&mut e, MobKind::Stray, DVec3::new(0.5, 0.0, 0.5));
    let bow = crate::inventory::Stack::new(crate::item::Item::BOW, 1);
    e.mobs[stray].equipment.set(crate::entity::equipment::Slot::MainHand, Some(bow));
    let turtle = spawn(&mut e, MobKind::Turtle, DVec3::new(10.5, 0.0, 0.5));
    e.mobs[turtle].baby = true;
    let uid = e.mobs[stray].uid;
    let c = ctx(Vec::new(), SpawnLight::NIGHT, 0.0);
    let mut arrow = None;
    for _ in 0..300 {
        e.update(0.05, &world, &c);
        if let Some(a) = e.arrows.iter().find(|a| a.shooter == Some(uid)) {
            arrow = Some(a.clone());
            break;
        }
    }
    let arrow = arrow.expect("the stray shoots the turtle");
    assert_eq!(arrow.custom_effect.map(|(e, _, _)| e), Some(Effect::Slowness));
}
