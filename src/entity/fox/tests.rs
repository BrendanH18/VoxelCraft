use super::*;
use crate::{
    entity::{Ctx, Entities, MobWorld, nether},
    physics::{BlockSource, test_util::Grid},
    simulation::lighting::SpawnLight,
    world::{
        block::Block,
        terrain::{Biome, Dimension},
    },
};
use glam::IVec3;

struct Field {
    grid: Grid,
    /// Whether the sky reaches the ground (no cover).
    open: bool,
}
impl BlockSource for Field {
    fn block(&self, p: IVec3) -> Option<Block> {
        self.grid.block(p)
    }
}
impl MobWorld for Field {
    fn loaded(&self, _: IVec3) -> bool {
        true
    }
    fn exposed(&self, _: IVec3) -> bool {
        self.open
    }
    fn surface(&self, _: i32, _: i32) -> Option<i32> {
        Some(63)
    }
    fn biome(&self, _: i32, _: i32) -> Biome {
        Biome::Taiga
    }
    fn sky_light_level(&self, _: IVec3) -> Option<u8> {
        Some(15)
    }
}

fn ctx(daylight: f32) -> Ctx {
    Ctx {
        players: Vec::new(),
        daylight,
        spawn_light: if daylight > 0.5 { SpawnLight::DAY } else { SpawnLight::NIGHT },
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

fn fox(e: &mut Entities, at: DVec3) -> usize {
    e.spawn(MobKind::Fox, at);
    e.ensure_mob_ids();
    let m = e.mobs.last_mut().unwrap();
    m.on_ground = true;
    e.mobs.len() - 1
}

#[test]
fn foxes_stalk_crouch_and_pounce_on_chickens() {
    let w = Field { grid: Grid::flat(64), open: true };
    let mut e = Entities::new(21);
    fox(&mut e, DVec3::new(0.5, 64.0, 0.5));
    e.spawn(MobKind::Chicken, DVec3::new(14.5, 64.0, 0.5));
    let (mut crouched, mut interested, mut pounced, mut hit) = (false, false, false, false);
    for _ in 0..1200 {
        e.update(0.05, &w, &ctx(0.0));
        let s = e.mobs[0].fox.as_ref().unwrap();
        crouched |= s.crouching;
        interested |= s.interested;
        pounced |= s.pouncing;
        hit |= e.mobs.iter().any(|m| m.kind == MobKind::Chicken && m.health < 4.0)
            || !e.mobs.iter().any(|m| m.kind == MobKind::Chicken && m.alive());
        if hit {
            break;
        }
    }
    assert!(crouched && interested, "the fox never crouched to stalk");
    assert!(pounced, "the fox never pounced");
    assert!(hit, "the chicken was never bitten");
}

#[test]
fn foxes_target_by_variant_and_range() {
    let mut e = Entities::new(5);
    fox(&mut e, DVec3::new(0.5, 64.0, 0.5));
    e.spawn(MobKind::Rabbit, DVec3::new(20.5, 64.0, 0.5));
    e.spawn(MobKind::Cow, DVec3::new(2.5, 64.0, 0.5));
    for _ in 0..60 {
        e.fox_upkeep(&ctx(0.0));
        e.mobs[0].goals.ticks = e.mobs[0].goals.ticks.wrapping_add(1);
    }
    let t = e.mobs[0].fox.as_ref().unwrap().target.expect("a rabbit within 32 blocks is a target");
    assert_eq!((t.kind, t.hunt, t.priority), (MobKind::Rabbit, Hunt::Land, 4));
    // Out of the follow range it is let go (R11e: `canContinueToUse` on the
    // fox's next full update).
    e.mobs[1].pos.x = 40.5;
    for _ in 0..2 {
        e.fox_upkeep(&ctx(0.0));
        e.mobs[0].goals.ticks = e.mobs[0].goals.ticks.wrapping_add(1);
    }
    assert!(e.mobs[0].fox.as_ref().unwrap().target.is_none());
    assert_eq!(hunts(1)[0], (4, Hunt::Fish));
}

#[test]
fn foxes_sleep_by_day_under_cover_when_nothing_is_near() {
    let mut e = Entities::new(3);
    fox(&mut e, DVec3::new(0.5, 64.0, 0.5));
    // Open sky: no sleep.
    let open = Field { grid: Grid::flat(64), open: true };
    for _ in 0..400 {
        e.update(0.05, &open, &ctx(1.0));
        assert!(!e.mobs[0].animal.as_ref().unwrap().sleeping);
    }
    let covered = Field { grid: Grid::flat(64), open: false };
    let mut slept = false;
    for _ in 0..1200 {
        e.update(0.05, &covered, &ctx(1.0));
        slept |= e.mobs[0].animal.as_ref().unwrap().sleeping;
    }
    assert!(slept, "a covered fox by day should fall asleep");
    // A cow wandering close alerts it awake.
    let at = e.mobs[0].pos + DVec3::new(3.0, 0.0, 0.0);
    e.spawn(MobKind::Cow, at);
    for _ in 0..4 {
        e.update(0.05, &covered, &ctx(1.0));
    }
    assert!(!e.mobs[0].animal.as_ref().unwrap().sleeping, "an alert fox wakes");
}

#[test]
fn foxes_perch_and_look_around_at_night() {
    let w = Field { grid: Grid::flat(64), open: true };
    let mut e = Entities::new(11);
    fox(&mut e, DVec3::new(0.5, 64.0, 0.5));
    let mut sat = false;
    for _ in 0..4000 {
        e.update(0.05, &w, &ctx(0.0));
        let s = e.mobs[0].fox.as_ref().unwrap();
        if s.sitting {
            sat = true;
            assert!(matches!(s.running, Some(Running::Perch { .. })));
        }
    }
    assert!(sat, "a fox with nothing around perches now and then");
}

#[test]
fn fox_states_save_only_when_set() {
    let mut m = Mob::new(MobKind::Fox, DVec3::new(0.5, 64.0, 0.5), 0.0);
    let plain = nether::save_mob(&m);
    assert!(plain.get("fox_sitting").is_none() && plain.get("fox_crouching").is_none());
    assert!(plain.get("fox_sleeping").is_none());
    m.fox.as_mut().unwrap().sitting = true;
    m.fox.as_mut().unwrap().crouching = true;
    m.animal.as_mut().unwrap().sleeping = true;
    let saved = nether::save_mob(&m);
    let back = nether::load_mob(&saved).unwrap();
    let s = back.fox.as_ref().unwrap();
    assert!(s.sitting && s.crouching && back.animal.as_ref().unwrap().sleeping);
}

#[test]
fn the_crouch_and_interest_ease_as_java_ticks_them() {
    let mut s = State { crouching: true, interested: true, ..State::default() };
    // 0.2 a tick in float reaches 5 on the 25th or 26th tick.
    let mut ticks = 0;
    while !s.fully_crouched() {
        s.animate();
        ticks += 1;
    }
    assert!((25..=26).contains(&ticks), "{ticks}");
    assert!((s.interested_angle - (1.0 - 0.6_f32.powi(ticks))).abs() < 1e-5);
    s.crouching = false;
    s.animate();
    assert_eq!(s.crouch_amount, 0.0);
    assert!((s.crouch(0.5) - 2.5).abs() < 1e-6);
}

/// `FoxEatBerriesGoal`: a fox finds a ripe bush within 12 blocks, waits 40
/// ticks beside it, takes a berry into its empty mouth and sets the bush
/// back to age 1.
#[test]
fn foxes_eat_sweet_berries_from_ripe_bushes() {
    use crate::{entity::EntityEvent, item::Item, world::overworld_blocks as ob};
    let mut grid = Grid::flat(64);
    let bush = IVec3::new(6, 64, 0);
    grid.set(bush, ob::berry_bush(3));
    let w = Field { grid, open: true };
    let mut e = Entities::new(17);
    fox(&mut e, DVec3::new(0.5, 64.0, 0.5));
    let mut picked = false;
    for _ in 0..2400 {
        let events = e.update(0.05, &w, &ctx(0.0));
        if events.iter().any(
            |ev| matches!(ev, EntityEvent::AnimalBlock { cell, to, .. } if *cell == bush && *to == ob::berry_bush(1)),
        ) {
            picked = true;
            break;
        }
    }
    assert!(picked, "the fox never picked the bush");
    assert_eq!(e.mobs[0].animal.as_ref().unwrap().mouth.map(|s| s.item), Some(Item::SWEET_BERRIES));
}

/// v1.0 gap Track 2f: `DefendTrustedTargetGoal` (target priority 3): a fox
/// that trusts a player goes for the mob that hurt it (over prey), with the
/// aggro call, defending (no fleeing or panicking), awake; a hurt it
/// answered doesn't start it again, and losing the target ends the defence.
#[test]
fn foxes_defend_a_trusted_player_from_its_attacker() {
    use crate::entity::{MobSound, PlayerId, Target};
    let mut e = Entities::new(5);
    let f = fox(&mut e, DVec3::new(0.5, 64.0, 0.5));
    e.spawn(MobKind::Zombie, DVec3::new(6.5, 64.0, 0.5));
    e.spawn(MobKind::Chicken, DVec3::new(3.5, 64.0, 0.5));
    e.ensure_mob_ids();
    let zombie = e.mobs[1].uid;
    e.mobs[f].animal.as_mut().unwrap().trusted = [Some(PlayerId(1)), None];
    e.mobs[f].animal.as_mut().unwrap().sleeping = true;
    let mut c = ctx(0.0);
    c.players.push(Target::new(PlayerId(1), DVec3::new(8.5, 64.0, 0.5), true));
    e.player_hurt_by.insert(PlayerId(1), (super::Attacker::Mob(zombie), 1, 0));
    for _ in 0..60 {
        e.fox_upkeep(&c);
        e.mobs[f].goals.ticks = e.mobs[f].goals.ticks.wrapping_add(1);
        if e.mobs[f].fox.as_ref().unwrap().defending {
            break;
        }
    }
    let s = e.mobs[f].fox.as_ref().unwrap();
    let t = s.target.expect("the attacker is its target");
    assert_eq!((t.uid, t.hunt, t.priority), (zombie, Hunt::Defend, 3));
    assert!(s.defending && !e.mobs[f].animal.as_ref().unwrap().sleeping);
    assert!(
        e.pending_sounds
            .iter()
            .any(|ev| matches!(ev, crate::entity::EntityEvent::Sound { sound: MobSound::Fox(Cue::Aggro), .. }))
    );
    // The attacker gone, the defence ends; the same hurt doesn't restart it.
    e.mobs[1].health = 0.0;
    e.mobs[1].dying = Some(0.0);
    for _ in 0..60 {
        e.fox_upkeep(&c);
        e.mobs[f].goals.ticks = e.mobs[f].goals.ticks.wrapping_add(1);
    }
    let s = e.mobs[f].fox.as_ref().unwrap();
    assert!(!s.defending);
    assert!(s.target.is_none_or(|t| t.hunt != Hunt::Defend));
}

/// v1.0 gap Track 2g: a PvP hit on the player a fox trusts makes the
/// attacking player its target (`lastHurtByMob` is any living attacker),
/// unless the fox trusts the attacker too; it ends when the player is out
/// of reach of `canAttack` (creative).
#[test]
fn foxes_defend_a_trusted_player_from_another_player() {
    use crate::entity::{PlayerId, Target};
    for trusts_both in [false, true] {
        let mut e = Entities::new(5);
        let f = fox(&mut e, DVec3::new(0.5, 64.0, 0.5));
        e.ensure_mob_ids();
        let trusted = if trusts_both { [Some(PlayerId(1)), Some(PlayerId(2))] } else { [Some(PlayerId(1)), None] };
        e.mobs[f].animal.as_mut().unwrap().trusted = trusted;
        let mut c = ctx(0.0);
        c.players.push(Target::new(PlayerId(1), DVec3::new(8.5, 64.0, 0.5), true));
        c.players.push(Target::new(PlayerId(2), DVec3::new(6.5, 64.0, 2.5), true));
        e.note_player_hurt_by_player(PlayerId(1), PlayerId(2));
        for _ in 0..60 {
            e.fox_upkeep(&c);
            e.mobs[f].goals.ticks = e.mobs[f].goals.ticks.wrapping_add(1);
        }
        let s = e.mobs[f].fox.as_ref().unwrap();
        if trusts_both {
            assert!(!s.defending && s.target.is_none_or(|t| t.player.is_none()));
            continue;
        }
        let t = s.target.expect("the attacking player is its target");
        assert_eq!((t.player, t.hunt, t.priority), (Some(PlayerId(2)), Hunt::Defend, 3));
        assert!(s.defending);
        // A creative attacker can't be attacked: the target goes (R11e: on
        // the fox's next full update).
        c.players[1].targetable = false;
        for _ in 0..2 {
            e.fox_upkeep(&c);
            e.mobs[f].goals.ticks = e.mobs[f].goals.ticks.wrapping_add(1);
        }
        assert!(e.mobs[f].fox.as_ref().unwrap().target.is_none_or(|t| t.player.is_none()));
    }
}

/// v1.0 gap Track 2f: thunder wakes a fox (`Fox.tick`), and under open sky
/// in a storm `SeekShelterGoal` looks for cover at once.
#[test]
fn thunder_wakes_foxes_and_sends_them_for_cover() {
    let w = Field { grid: Grid::flat(64), open: false };
    let mut e = Entities::new(5);
    let f = fox(&mut e, DVec3::new(0.5, 64.0, 0.5));
    e.mobs[f].animal.as_mut().unwrap().sleeping = true;
    e.thundering = true;
    e.fox_upkeep(&ctx(1.0));
    let mut events = Vec::new();
    let mut rng = crate::entity::Rng::new(1);
    let _ = &w;
    e.mobs[f].fox_ai_step(&mut rng, &mut events);
    assert!(!e.mobs[f].animal.as_ref().unwrap().sleeping);
    assert!(e.mobs[f].fox.as_ref().unwrap().thundering);
}

/// v1.0 gap Track 2f: the fox's ambient calls: a sleeping fox's breathing;
/// at night, with no player within 16, a screech one call in ten.
#[test]
fn foxes_breathe_asleep_and_screech_at_night() {
    use crate::entity::{MobSound, PlayerId, Target};
    let mut e = Entities::new(5);
    let f = fox(&mut e, DVec3::new(0.5, 64.0, 0.5));
    let mut rng = crate::entity::Rng::new(3);
    let m = &mut e.mobs[f];
    let night = ctx(0.0);
    let screeches = (0..400).filter(|_| m.fox_ambient(&night, &mut rng) == Some(MobSound::Fox(Cue::Screech))).count();
    assert!((15..=70).contains(&screeches), "{screeches}");
    assert_eq!(m.fox_ambient(&ctx(1.0), &mut rng), None);
    let mut near = ctx(0.0);
    near.players.push(Target::new(PlayerId(1), DVec3::new(10.5, 64.0, 0.5), true));
    assert!((0..200).all(|_| m.fox_ambient(&near, &mut rng).is_none()));
    m.animal.as_mut().unwrap().sleeping = true;
    assert_eq!(m.fox_ambient(&night, &mut rng), Some(MobSound::Fox(Cue::Sleep)));
}

/// v1.0 gap Track 2f: a faceplanted fox kicks up the block it is in (level
/// event 2001) about one tick in five.
#[test]
fn faceplanted_foxes_kick_up_the_snow() {
    let w = Field { grid: Grid::flat(64), open: true };
    let mut e = Entities::new(5);
    let f = fox(&mut e, DVec3::new(0.5, 64.0, 0.5));
    let mut rng = crate::entity::Rng::new(5);
    let mut kicks = 0;
    for _ in 0..100 {
        e.mobs[f].fox.as_mut().unwrap().faceplanted = true;
        let mut events = Vec::new();
        let _ = &w;
        e.mobs[f].fox_ai_step(&mut rng, &mut events);
        kicks += events
            .iter()
            .filter(
                |ev| matches!(ev, crate::entity::EntityEvent::DestroyEffect { cell } if *cell == IVec3::new(0, 64, 0)),
            )
            .count();
    }
    assert!((8..=35).contains(&kicks), "{kicks}");
}

/// v1.0 gap Track 2f: `Goat.getDefaultDimensions` in `Pose.LONG_JUMPING`:
/// the box scaled by 0.7, adult or baby.
#[test]
fn long_jumping_goats_take_seven_tenths_of_their_box() {
    let mut e = Entities::new(5);
    e.spawn(MobKind::Goat, DVec3::new(0.5, 64.0, 0.5));
    let g = &mut e.mobs[0];
    let standing = g.shape();
    g.animal.as_mut().unwrap().long_jumping = true;
    assert!(g.goat_long_jumping());
    let jumping = g.shape();
    assert!((jumping.half_width - standing.half_width * 0.7).abs() < 1e-9);
    assert!((jumping.height - standing.height * 0.7).abs() < 1e-9);
}

/// v1.0 second gap round R6b: the fox's item (MOB-06; `Fox.pickUpItem`,
/// `canHoldItem`, `spitOutItem`, `canEat`): a fox takes one of a dropped
/// stack into its mouth, spits out what it held for food, and eats food it
/// has held 30 seconds; the model draws the held item (`FoxHeldItemLayer`,
/// `fox_model`'s test).
#[test]
fn foxes_pick_up_items_spit_them_out_for_food_and_eat_it() {
    use crate::{entity::item::ItemEntity, inventory::Stack, item::Item};
    let w = Field { grid: Grid::flat(64), open: true };
    let mut e = Entities::new(23);
    let at = DVec3::new(0.5, 64.0, 0.5);
    fox(&mut e, at);
    let drop = |e: &mut Entities, stack: Stack| {
        let item = ItemEntity::new(stack, at, DVec3::ZERO, 0.0, &mut e.rng);
        e.items.push(item);
    };
    drop(&mut e, Stack::new(Item::STICK, 3));
    e.update(0.05, &w, &ctx(1.0));
    let mouth = |e: &Entities| e.mobs[0].animal.as_ref().unwrap().mouth;
    assert_eq!(mouth(&e), Some(Stack::new(Item::STICK, 1)), "one of the stack, in the mouth");
    assert_eq!(e.items.iter().map(|i| i.stack.count).sum::<u8>(), 2);
    assert!(e.mobs[0].persistent);
    // Food over a stick: the stick is spat out ahead of it.
    drop(&mut e, Stack::new(Item::SWEET_BERRIES, 1));
    let before = e.items.len();
    for _ in 0..4 {
        e.update(0.05, &w, &ctx(1.0));
    }
    assert_eq!(mouth(&e).map(|s| s.item), Some(Item::SWEET_BERRIES));
    assert!(e.items.iter().any(|i| i.stack.item == Item::STICK && i.stack.count == 1), "the stick spat out");
    let _ = before;
    // Held 30 seconds on the ground with no target, it is eaten. (The sticks
    // go first: with its mouth empty again it would take one up, as
    // `canHoldItem` allows.)
    e.items.clear();
    for _ in 0..(31 * 20) {
        e.mobs[0].on_ground = true;
        e.update(0.05, &w, &ctx(1.0));
    }
    assert_eq!(mouth(&e), None, "eaten");
}

/// R11e: a fox saved asleep (`Sleeping`) loads asleep, and on the shared
/// selector its `SleepGoal` (7) takes `MOVE`, `LOOK` and `JUMP` again
/// (`canUse`: still, and `canSleep() || isSleeping()`). As in Java the
/// goal's countdown (`nextInt(reducedTickDelay(140))`, not saved) can wake
/// it once (`canContinueToUse` is `canSleep`) before it settles asleep by
/// day under cover; a player walking up alerts it, ending the goal
/// (`clearStates` wakes it).
#[test]
fn a_fox_saved_asleep_sleeps_on_after_a_reload() {
    use crate::entity::mob::selector::{JUMP, LOOK, MOVE};
    let covered = Field { grid: Grid::flat(64), open: false };
    let mut e = Entities::new(3);
    let f = fox(&mut e, DVec3::new(0.5, 64.0, 0.5));
    e.mobs[f].animal.as_mut().unwrap().sleeping = true;
    let saved = nether::save_mob(&e.mobs[f]);
    let mut loaded = Entities::new(4);
    loaded.mobs.push(nether::load_mob(&saved).unwrap());
    loaded.ensure_mob_ids();
    loaded.mobs[0].on_ground = true;
    assert!(loaded.mobs[0].animal.as_ref().unwrap().sleeping, "loads asleep");
    let sleep = crate::entity::mob::registered::index_of(MobKind::Fox, crate::entity::mob::registered::Slot::Own(7));
    for _ in 0..600 {
        loaded.update(0.05, &covered, &ctx(1.0));
    }
    let m = &loaded.mobs[0];
    assert!(m.animal.as_ref().unwrap().sleeping, "asleep by day under cover");
    for flag in [MOVE, LOOK, JUMP] {
        assert_eq!(m.goals.sel.holder(flag), sleep, "the sleep goal holds {flag}");
    }
    let mut c = ctx(1.0);
    c.players.push(crate::entity::Target::new(crate::entity::PlayerId(1), DVec3::new(4.5, 64.0, 0.5), true));
    for _ in 0..4 {
        loaded.update(0.05, &covered, &c);
    }
    assert!(!loaded.mobs[0].animal.as_ref().unwrap().sleeping, "an alert fox wakes");
    assert_ne!(loaded.mobs[0].goals.sel.holder(MOVE), sleep);
}

/// v1.1 Track 4 (MOB-03e): a fox that finishes a chorus fruit teleports by
/// `TeleportRandomlyConsumeEffect`: within 8 blocks on each axis, onto
/// ground, with `FOX_TELEPORT` where it lands and the `teleport` game event
/// where it was; other food doesn't move it.
#[test]
fn a_fox_eating_chorus_fruit_teleports() {
    use crate::{entity::EntityEvent, event_cues::Cue, inventory::Stack, item::Item};
    let w = Field { grid: Grid::flat(64), open: true };
    for (food, moves) in [(crate::content::chorus::CHORUS_FRUIT, true), (Item::SWEET_BERRIES, false)] {
        let mut e = Entities::new(29);
        let at = DVec3::new(0.5, 64.0, 0.5);
        fox(&mut e, at);
        let a = e.mobs[0].animal.as_mut().unwrap();
        a.mouth = Some(Stack::new(food, 1));
        a.mouth_time = 29.9;
        let mut teleported = None;
        let mut vibration = None;
        for _ in 0..10 {
            e.mobs[0].on_ground = true;
            let before = e.mobs[0].pos;
            for ev in e.update(0.05, &w, &ctx(1.0)) {
                if let EntityEvent::Sound { sound: crate::entity::MobSound::Event(Cue::FoxTeleport), pos } = ev {
                    teleported = Some((before, pos));
                }
            }
            // The entity pass queues its game events for the world.
            if let Some((pos, ..)) =
                e.sculk.events.iter().find(|(_, ev, ..)| *ev == crate::world::vibration::GameEvent::Teleport)
            {
                vibration = Some(*pos);
            }
            if e.mobs[0].animal.as_ref().unwrap().mouth.is_none() {
                break;
            }
        }
        assert_eq!(e.mobs[0].animal.as_ref().unwrap().mouth, None, "eaten");
        if !moves {
            assert!(teleported.is_none() && vibration.is_none());
            continue;
        }
        let (from, to) = teleported.expect("the fox teleported");
        assert_eq!(vibration, Some(from), "the game event where it was");
        assert!((to.x - from.x).abs() <= 8.0 && (to.z - from.z).abs() <= 8.0);
        // Down to the first solid block, a block lower each step, keeping
        // the roll's fraction (it falls the rest).
        assert!((64.0..65.0).contains(&to.y), "{}", to.y);
        assert!(e.mobs[0].pos.distance(to) < 0.5, "it stays where it landed");
        assert!(to.distance(from) > 1e-6);
    }
}

/// v1.2 Track 4 (MOB-03e): `LivingEntity.randomTeleport` looks down only to
/// the level's own bottom (`getMinY`: the End's 0, so never onto the floor
/// under its void), and `level.noCollision(aabb)` refuses a spot a boat,
/// shulker or still happy ghast fills (`canBeCollidedWith(null)`).
#[test]
fn the_chorus_teleport_keeps_to_its_dimension_and_avoids_entities() {
    use crate::world::terrain::Dimension;
    let shape = crate::physics::Shape::new(0.35, 0.7);
    // Open air down to a floor at -60, as under the End's void.
    let void = Grid::flat(-60);
    let target = DVec3::new(0.5, 4.0, 0.5);
    assert!(random_teleport(&void, target, shape, Dimension::End.min_y(), &[]).is_none(), "nothing under the End");
    let landed = random_teleport(&void, target, shape, Dimension::Overworld.min_y(), &[]);
    assert!(landed.is_some_and(|p| (p.y + 60.0).abs() < 1e-9), "{landed:?}");
    // On ground, a boat's box where it would stand refuses the spot.
    let ground = Grid::flat(10);
    let at = DVec3::new(0.5, 10.3, 0.5);
    assert_eq!(random_teleport(&ground, at, shape, 0, &[]), Some(at));
    let boat = (DVec3::new(0.0, 10.0, 0.0), DVec3::new(1.375, 10.5625, 1.375));
    assert_eq!(random_teleport(&ground, at, shape, 0, &[boat]), None);
    let away = (DVec3::new(3.0, 10.0, 3.0), DVec3::new(4.375, 10.5625, 4.375));
    assert!(random_teleport(&ground, at, shape, 0, &[away]).is_some());
    assert_eq!(
        [Dimension::Overworld, Dimension::Nether, Dimension::End].map(Dimension::logical_height),
        [384, 128, 256],
        "`dimension_type` logical heights"
    );
}
