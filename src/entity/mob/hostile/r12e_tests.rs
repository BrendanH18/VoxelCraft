//! v1.0 second gap round R12e: the drowned's and the witch's tables,
//! cubes in water and lava, and a potion's thrower.
use glam::{DVec3, IVec3};

use super::*;
use crate::entity::equipment::Slot;
use crate::entity::{BlockSource, Entities, PlayerId, Target};
use crate::inventory::Stack;
use crate::item::Item;
use crate::physics::test_util::Grid;
use crate::simulation::lighting::SpawnLight;
use crate::weapons::Cue;
use crate::world::block::Block;
use crate::world::terrain::Dimension;

fn ctx(players: Vec<Target>, day: bool) -> Ctx {
    let (spawn_light, daylight) = if day { (SpawnLight::DAY, 1.0) } else { (SpawnLight::NIGHT, 0.0) };
    Ctx { players, daylight, spawn_light, spawning: false, raining: false, dimension: Dimension::Overworld }
}

fn spawn(e: &mut Entities, kind: MobKind, pos: DVec3) -> usize {
    e.spawn(kind, pos);
    e.ensure_mob_ids();
    let i = e.mobs.len() - 1;
    e.mobs[i].persistent = true;
    e.mobs[i].on_ground = true;
    i
}

/// A world under a roof: nothing sees the sky, so the drowned don't burn
/// by day (the day itself is the context's `isBrightOutside`).
struct Roofed(Grid);

impl BlockSource for Roofed {
    fn block(&self, p: IVec3) -> Option<Block> {
        self.0.block(p)
    }
}

impl MobWorld for Roofed {
    fn loaded(&self, _: IVec3) -> bool {
        true
    }
    fn surface(&self, _: i32, _: i32) -> Option<i32> {
        Some(self.0.floor_y - 1)
    }
    fn exposed(&self, _: IVec3) -> bool {
        false
    }
}

/// Water over a floor at `floor`, `r` blocks each way from the origin, up
/// to (not including) `top`.
fn pool(floor: i32, top: i32, r: i32) -> Roofed {
    let mut w = Grid::flat(floor);
    for x in -r..=r {
        for z in -r..=r {
            for y in floor..top {
                w.set(IVec3::new(x, y, z), Block::WATER);
            }
        }
    }
    Roofed(w)
}

fn player(at: DVec3, in_water: bool) -> Target {
    let mut t = Target::new(PlayerId(1), at, true);
    t.in_water = in_water;
    t
}

#[test]
fn the_drowned_and_witch_tables_are_javas() {
    let (g, gs, t, ts) = tables(MobKind::Drowned).unwrap();
    let goals: Vec<(G, u8, u8, bool)> =
        g.iter().zip(gs).map(|(&g, s)| (g, s.priority, s.flags, s.every_tick)).collect();
    assert_eq!(
        goals,
        [
            (G::Egg, 4, MOVE | JUMP, true),
            (G::Look, 8, LOOK, false),
            (G::RandomLook, 8, MOVE | LOOK, true),
            (G::GoToWater, 1, MOVE, false),
            (G::Trident, 2, MOVE | LOOK, true),
            (G::Melee, 2, MOVE | LOOK, true),
            (G::GoToBeach, 5, MOVE | JUMP, true),
            (G::SwimUp, 6, 0, false),
            (G::RandomStroll, 7, MOVE, false),
        ]
    );
    let targets: Vec<(T, u8)> = t.iter().zip(ts).map(|(&t, s)| (t, s.priority)).collect();
    assert_eq!(
        targets,
        [(T::HurtBy, 1), (T::Players, 2), (T::Villagers, 3), (T::Golems, 3), (T::Axolotls, 3), (T::BabyTurtles, 5)]
    );
    let (g, gs, t, ts) = tables(MobKind::Witch).unwrap();
    let goals: Vec<(G, u8, u8)> = g.iter().zip(gs).map(|(&g, s)| (g, s.priority, s.flags)).collect();
    assert_eq!(
        goals,
        [
            (G::Patrol, 4, MOVE),
            (G::RaidBanner, 1, MOVE),
            (G::RaidPathfind, 3, MOVE),
            (G::RaidVillage, 4, MOVE),
            (G::Celebrate, 5, MOVE),
            (G::Float, 1, JUMP),
            (G::WitchRanged, 2, MOVE | LOOK),
            (G::Stroll, 2, MOVE),
            (G::Look, 3, LOOK),
            (G::RandomLook, 3, MOVE | LOOK),
        ]
    );
    let targets: Vec<(T, u8)> = t.iter().zip(ts).map(|(&t, s)| (t, s.priority)).collect();
    assert_eq!(targets, [(T::HurtBy, 1), (T::HealRaider, 2), (T::WitchPlayers, 3)]);
}

/// `okTarget`: by night a drowned takes a player anywhere; by day only one
/// in water.
#[test]
fn by_day_the_drowned_take_only_players_in_water() {
    let world = Roofed(Grid::flat(0));
    for (day, wet, takes) in [(false, false, true), (true, false, false), (true, true, true)] {
        let mut e = Entities::new(7);
        let d = spawn(&mut e, MobKind::Drowned, DVec3::new(0.5, 0.0, 0.5));
        let c = ctx(vec![player(DVec3::new(6.5, 0.0, 0.5), wet)], day);
        for _ in 0..80 {
            e.update(0.05, &world, &c);
        }
        assert_eq!(e.mobs[d].hostile_target().is_some(), takes, "day {day} in water {wet}");
    }
}

/// `DrownedGoToWaterGoal`: by day a drowned out of water walks to a water
/// block within reach.
#[test]
fn by_day_a_drowned_on_land_goes_to_water() {
    let mut w = Grid::flat(0);
    for x in 4..=8 {
        for z in -2..=2 {
            w.set(IVec3::new(x, -1, z), Block::WATER);
        }
    }
    let world = Roofed(w);
    let mut e = Entities::new(11);
    let d = spawn(&mut e, MobKind::Drowned, DVec3::new(0.5, 0.0, 0.5));
    let c = ctx(Vec::new(), true);
    let mut wet = false;
    for _ in 0..600 {
        e.update(0.05, &world, &c);
        if e.mobs[d].touching_water(&world) {
            wet = true;
            break;
        }
    }
    assert!(wet, "it reached the water: {:?}", e.mobs[d].pos);
}

/// `DrownedSwimUpGoal`: at night a drowned deep under the sea looks for
/// land: it wants to swim, swims under water, and the move control lifts it.
#[test]
fn at_night_a_deep_drowned_swims_up() {
    let world = pool(40, 63, 12);
    let mut e = Entities::new(13);
    let d = spawn(&mut e, MobKind::Drowned, DVec3::new(0.5, 41.0, 0.5));
    let c = ctx(Vec::new(), false);
    for _ in 0..20 {
        e.update(0.05, &world, &c);
    }
    let g = e.mobs[d].drowned();
    assert!(g.searching_for_land && g.swimming, "{g:?}");
    let y0 = e.mobs[d].pos.y;
    for _ in 0..120 {
        e.update(0.05, &world, &c);
    }
    assert!(e.mobs[d].pos.y > y0 + 0.5, "it rose from {y0} to {}", e.mobs[d].pos.y);
    // By day it doesn't (`isBrightOutside`) and sinks back to the bottom.
    let c = ctx(Vec::new(), true);
    for _ in 0..20 {
        e.update(0.05, &world, &c);
    }
    assert!(!e.mobs[d].drowned().searching_for_land);
}

/// `DrownedMoveControl`: a drowned swims at a player in the water, in
/// three dimensions.
#[test]
fn a_drowned_swims_at_a_target_in_the_water() {
    let world = pool(40, 63, 16);
    let mut e = Entities::new(17);
    let d = spawn(&mut e, MobKind::Drowned, DVec3::new(0.5, 41.0, 0.5));
    let at = DVec3::new(9.5, 50.0, 0.5);
    let c = ctx(vec![player(at, true)], false);
    let d0 = e.mobs[d].pos.distance(at);
    for _ in 0..200 {
        e.update(0.05, &world, &c);
    }
    let m = &e.mobs[d];
    assert!(m.hostile_target().is_some());
    assert!(m.pos.distance(at) < d0 - 3.0, "from {d0} to {}: {:?}", m.pos.distance(at), m.pos);
    assert!(m.pos.y > 43.0, "it swam up toward the player: {:?}", m.pos);
}

/// The drowned's mob targets: villagers without sight
/// (`<AbstractVillager>(false)`) and axolotls; a hit by another drowned is
/// ignored (`HurtByTargetGoal(Drowned)`), a player's alerts the drowned
/// nearby.
#[test]
fn the_drowned_take_villagers_unseen_and_axolotls_and_alert_each_other() {
    // A wall between the drowned and the villager.
    let mut w = Grid::flat(0);
    for y in 0..4 {
        for z in -3..=3 {
            w.set(IVec3::new(3, y, z), Block::STONE);
        }
    }
    let world = Roofed(w);
    let mut e = Entities::new(19);
    let d = spawn(&mut e, MobKind::Drowned, DVec3::new(0.5, 0.0, 0.5));
    let v = spawn(&mut e, MobKind::Villager, DVec3::new(6.5, 0.0, 0.5));
    let c = ctx(Vec::new(), false);
    for _ in 0..80 {
        e.update(0.05, &world, &c);
    }
    assert_eq!(e.mobs[d].hostile_target(), Some(Foe::Mob(e.mobs[v].uid)), "the unseen villager");

    let world = Roofed(Grid::flat(0));
    let mut e = Entities::new(23);
    let d = spawn(&mut e, MobKind::Drowned, DVec3::new(0.5, 0.0, 0.5));
    let a = spawn(&mut e, MobKind::Axolotl, DVec3::new(5.5, 0.0, 0.5));
    for _ in 0..80 {
        e.update(0.05, &world, &c);
    }
    assert_eq!(e.mobs[d].hostile_target(), Some(Foe::Mob(e.mobs[a].uid)), "the axolotl");

    let mut e = Entities::new(29);
    let d = spawn(&mut e, MobKind::Drowned, DVec3::new(0.5, 0.0, 0.5));
    let other = spawn(&mut e, MobKind::Drowned, DVec3::new(3.5, 0.0, 0.5));
    let by = e.mobs[other].uid;
    e.mobs[d].set_last_hurt_by(Foe::Mob(by));
    for _ in 0..10 {
        e.update(0.05, &world, &c);
    }
    assert_ne!(e.mobs[d].hostile_target(), Some(Foe::Mob(by)), "drowned ignore each other's hits");
    // A player's hit: the hit drowned takes the player and alerts the other.
    // Within its follow range, which keeps the target (`TargetGoal`).
    let near = DVec3::new(0.5, 0.0, 12.5);
    let c = ctx(vec![player(near, false)], false);
    e.mobs[d].set_last_hurt_by(Foe::Player(PlayerId(1)));
    for _ in 0..4 {
        e.update(0.05, &world, &c);
    }
    assert_eq!(e.mobs[d].hostile_target(), Some(Foe::Player(PlayerId(1))));
    assert_eq!(e.mobs[other].hostile_target(), Some(Foe::Player(PlayerId(1))), "alerted");
}

/// `DrownedTridentAttackGoal`: `RangedAttackGoal(1.0, 40, 10)`: the first
/// throw 40 ticks after it starts, then every 40 in sight.
#[test]
fn drowned_throw_tridents_every_forty_ticks() {
    let world = Roofed(Grid::flat(0));
    let mut e = Entities::new(31);
    let d = spawn(&mut e, MobKind::Drowned, DVec3::new(0.5, 0.0, 0.5));
    e.mobs[d].equipment.set(Slot::MainHand, Some(Stack::new(crate::weapons::TRIDENT, 1)));
    let c = ctx(vec![player(DVec3::new(7.5, 0.0, 0.5), false)], false);
    let mut throws = Vec::new();
    for t in 0..200 {
        let events = e.update(0.05, &world, &c);
        if events.iter().any(|ev| matches!(ev, EntityEvent::Sound { sound: MobSound::Weapon(Cue::DrownedShoot), .. })) {
            throws.push(t);
        }
    }
    assert!(throws.len() >= 3, "{throws:?}");
    for pair in throws.windows(2) {
        assert_eq!(pair[1] - pair[0], 40, "{throws:?}");
    }
}

/// `NearestAttackableWitchTargetGoal.canAttack` is off while the heal
/// goal cools down; a raider's hit is ignored (`HurtByTargetGoal(Raider)`).
#[test]
fn witches_wait_out_the_heal_cooldown_and_ignore_raiders() {
    let world = Roofed(Grid::flat(0));
    let mut e = Entities::new(37);
    let w = spawn(&mut e, MobKind::Witch, DVec3::new(0.5, 0.0, 0.5));
    let c = ctx(vec![player(DVec3::new(6.5, 0.0, 0.5), false)], false);
    e.mobs[w].hostile_goals_mut().witch.heal_cooldown = 60;
    for _ in 0..50 {
        e.update(0.05, &world, &c);
    }
    assert!(e.mobs[w].hostile_target().is_none(), "no player while it cools down");
    for _ in 0..60 {
        e.update(0.05, &world, &c);
    }
    assert_eq!(e.mobs[w].hostile_target(), Some(Foe::Player(PlayerId(1))));

    let mut e = Entities::new(41);
    let w = spawn(&mut e, MobKind::Witch, DVec3::new(0.5, 0.0, 0.5));
    let p = spawn(&mut e, MobKind::Pillager, DVec3::new(3.5, 0.0, 0.5));
    let by = e.mobs[p].uid;
    e.mobs[w].set_last_hurt_by(Foe::Mob(by));
    let c = ctx(Vec::new(), false);
    for _ in 0..10 {
        e.update(0.05, &world, &c);
    }
    assert_ne!(e.mobs[w].hostile_target(), Some(Foe::Mob(by)));
}

/// A witch hit by a mob throws at it: `performRangedAttack` on a mob
/// target, with the mob's own state choosing the potion.
#[test]
fn witches_throw_at_mob_targets() {
    let world = Roofed(Grid::flat(0));
    let mut e = Entities::new(43);
    let w = spawn(&mut e, MobKind::Witch, DVec3::new(0.5, 0.0, 0.5));
    let z = spawn(&mut e, MobKind::Zombie, DVec3::new(6.5, 0.0, 0.5));
    let by = e.mobs[z].uid;
    e.mobs[w].set_last_hurt_by(Foe::Mob(by));
    let c = ctx(Vec::new(), false);
    let mut thrown = false;
    for _ in 0..120 {
        e.update(0.05, &world, &c);
        if e.potions.iter().any(|p| p.thrower == Some(e.mobs[w].uid)) {
            thrown = true;
            break;
        }
    }
    assert_eq!(e.mobs[w].hostile_target(), Some(Foe::Mob(by)));
    assert!(thrown, "it threw at the zombie");
}

/// R12e: `Projectile.leftOwner`: a potion skips its thrower until it has
/// left her box (grown by its motion and a block), then can hit her; the
/// flag is saved (Java's `LeftOwner`) and an older record loads without it.
#[test]
fn a_potion_hits_its_thrower_once_it_has_left_her_box() {
    // A stone ring keeps her in her cell.
    let mut g = Grid::flat(0);
    for y in 0..3 {
        for (x, z) in [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 1), (1, -1), (1, 0), (1, 1)] {
            g.set(IVec3::new(x, y, z), Block::STONE);
        }
    }
    let world = Roofed(g);
    let mut e = Entities::new(47);
    let w = spawn(&mut e, MobKind::Witch, DVec3::new(0.5, 0.0, 0.5));
    let uid = e.mobs[w].uid;
    let harming = crate::potion::Potion::from_id("harming").unwrap();
    // Thrown straight up from her eyes: it rises out of her box and falls
    // back on her.
    let eye = e.mobs[w].look_eye();
    let mut p = crate::entity::potion::ThrownPotion::new(harming, None, eye - DVec3::Y * 0.1, DVec3::Y * 12.0);
    p.thrower = Some(uid);
    e.potions.push(p);
    let c = ctx(Vec::new(), false);
    e.update(0.05, &world, &c);
    assert!(!e.potions[0].left_owner, "still inside her box on the first tick");
    let mut left = false;
    for _ in 0..100 {
        if e.potions.first().is_some_and(|p| p.left_owner) {
            left = true;
            let mut props = std::collections::BTreeMap::new();
            e.save_props(&mut props);
            let mut back = Entities::new(9);
            back.load_props(&props);
            assert!(back.potions[0].left_owner, "LeftOwner is saved");
        }
        e.update(0.05, &world, &c);
        if e.potions.is_empty() {
            break;
        }
    }
    assert!(left && e.potions.is_empty(), "it left her box and shattered");
    assert!(e.mobs[w].health < MobKind::Witch.max_health(), "it hit the witch that threw it");
    // A record from before R12e has no `left_owner`: it loads as not left.
    let old = serde_json::json!({"potion": "harming", "pos": [0.0, 1.0, 0.0], "motion": [0.0, 0.0, 0.0]});
    assert!(!crate::entity::potion::ThrownPotion::load(&old).unwrap().left_owner);
}

/// R12e: cubes in liquids: `CubeMobFloatGoal` jumps four ticks in five and
/// `jumpInLiquid` lifts a slime 0.04 a tick, so a slime in deep water
/// rises; a magma cube in lava leaps at `0.22 + 0.05 * size`.
#[test]
fn slimes_float_up_in_water_and_magma_cubes_leap_in_lava() {
    let world = pool(0, 12, 6);
    let mut e = Entities::new(53);
    let s = spawn(&mut e, MobKind::Slime, DVec3::new(0.5, 2.0, 0.5));
    e.mobs[s].size = 2;
    e.mobs[s].on_ground = false;
    let c = ctx(Vec::new(), false);
    let y0 = e.mobs[s].pos.y;
    for _ in 0..80 {
        e.update(0.05, &world, &c);
    }
    assert!(e.mobs[s].pos.y > y0 + 3.0, "a slime rises in water: {} to {}", y0, e.mobs[s].pos.y);

    let mut w = Grid::flat(0);
    for x in -4..=4 {
        for z in -4..=4 {
            for y in 0..6 {
                w.set(IVec3::new(x, y, z), Block::LAVA);
            }
        }
    }
    let world = Roofed(w);
    let mut e = Entities::new(59);
    let m = spawn(&mut e, MobKind::MagmaCube, DVec3::new(0.5, 1.0, 0.5));
    e.mobs[m].size = 4;
    e.mobs[m].on_ground = false;
    let mut top = 0.0f64;
    for _ in 0..60 {
        e.update(0.05, &world, &c);
        top = top.max(e.mobs[m].vel.y / 20.0);
    }
    // The leap, then the same tick's `travelInLava` in shallow lava: 0.8 of
    // it less `getFluidFallingAdjustedMovement`'s gravity / 16, then a
    // quarter of gravity.
    let leap = f64::from(0.22_f32 + 4.0 * 0.05_f32);
    let after = leap * f64::from(0.8_f32) - 0.08 / 16.0 - 0.08 / 4.0;
    assert!((top - after).abs() < 0.01, "a lava leap leaving {top}, Java's {after}");
}

/// A reloaded drowned and witch run their tables again (goal state isn't
/// saved, as in Java): the drowned takes its player at night, the witch
/// throws.
#[test]
fn a_reloaded_drowned_and_witch_run_their_tables_again() {
    let world = Roofed(Grid::flat(0));
    let mut e = Entities::new(61);
    spawn(&mut e, MobKind::Drowned, DVec3::new(0.5, 0.0, 0.5));
    spawn(&mut e, MobKind::Witch, DVec3::new(0.5, 0.0, 4.5));
    let mut props = std::collections::BTreeMap::new();
    e.save_props(&mut props);
    let mut back = Entities::new(67);
    back.load_props(&props);
    let c = ctx(vec![player(DVec3::new(7.5, 0.0, 2.5), false)], false);
    let mut thrown = false;
    for _ in 0..200 {
        back.update(0.05, &world, &c);
        thrown |= !back.potions.is_empty();
    }
    let kinds: Vec<_> = back.mobs.iter().map(|m| (m.kind, m.hostile_target())).collect();
    assert!(kinds.iter().all(|(_, t)| *t == Some(Foe::Player(PlayerId(1)))), "{kinds:?}");
    assert!(thrown, "the reloaded witch threw");
}

/// `PathNavigation` ticks by itself, so a ranged goal that has lost its
/// target ends when its path does: the mob doesn't stand there for good.
#[test]
fn a_ranged_mob_that_loses_its_target_on_the_way_moves_on() {
    for (kind, goal) in [(MobKind::Skeleton, G::Bow), (MobKind::Witch, G::WitchRanged)] {
        let slot = table(kind).unwrap().0.iter().position(|&g| g == goal).unwrap();
        for seed in 1..=3 {
            let world = Grid::flat(0);
            let player = |seen: bool| ctx(vec![Target::new(PlayerId(1), DVec3::new(12.5, 0.0, 0.5), seen)], false);
            let mut e = Entities::new(seed);
            let i = spawn(&mut e, kind, DVec3::new(0.5, 0.0, 0.5));
            if kind == MobKind::Skeleton {
                e.mobs[i].equipment.set(Slot::MainHand, Some(Stack::new(Item::BOW, 1)));
            }
            let walking = |e: &Entities| e.mobs[i].goals.sel.running(slot) && !e.mobs[i].nav.is_done();
            let set_off = (0..2000).any(|_| {
                e.update(0.05, &world, &player(true));
                walking(&e)
            });
            assert!(set_off, "{kind:?}, seed {seed}");
            let from = e.mobs[i].pos;
            let mut moved = 0.0f64;
            for _ in 0..1200 {
                e.update(0.05, &world, &player(false));
                moved = moved.max(e.mobs[i].pos.distance(from));
            }
            assert!(moved > 1.0 && !walking(&e), "{kind:?}, seed {seed}: moved {moved}");
        }
    }
}
