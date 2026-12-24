use super::*;
use crate::entity::{Target, decor};
use crate::physics::test_util::Grid;
use crate::simulation::lighting::SpawnLight;
use crate::world::terrain::Dimension;

fn pos(x: i32, z: i32) -> DVec3 {
    DVec3::new(x as f64 + 0.5, 1.0, z as f64 + 0.5)
}

fn scene(at: DVec3) -> (Entities, Grid, Ctx) {
    let mut e = Entities::new(19);
    e.spawn(MobKind::Goat, at);
    e.mobs[0].on_ground = true;
    let a = e.mobs[0].animal.as_mut().unwrap();
    a.ram_cooldown = 0.0;
    a.jump_cooldown = 50.0;
    a.screaming = false;
    let ctx = Ctx {
        spawn_light: SpawnLight::DAY,
        daylight: 1.0,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
        players: vec![Target::new(PlayerId::HOST, pos(7, 0), true)],
    };
    (e, Grid::flat(1), ctx)
}

fn state(e: &Entities) -> &State {
    e.mobs[0].animal.as_ref().unwrap()
}

fn charge(e: &mut Entities, w: &Grid, ctx: &Ctx) {
    for _ in 0..20 {
        e.update(0.05, w, ctx);
        assert!(matches!(state(e).ram, Some(Ram::Prepare { .. })), "{:?}", state(e));
    }
    e.update(0.05, w, ctx);
    assert!(matches!(state(e).ram, Some(Ram::Charge { .. })), "{:?}", state(e));
}

fn finish(e: &mut Entities, w: &Grid, ctx: &Ctx) -> Vec<EntityEvent> {
    let mut events = vec![];
    for _ in 0..205 {
        events.extend(e.update(0.05, w, ctx));
        if state(e).ram.is_none() {
            return events;
        }
    }
    panic!("ram did not finish at {} with {:?}", e.mobs[0].pos, state(e).ram);
}

#[test]
fn a_fixed_charge_hits_once_with_a_separate_shove() {
    let (mut e, w, ctx) = scene(pos(0, 0));
    charge(&mut e, &w, &ctx);
    let events = finish(&mut e, &w, &ctx);
    assert_eq!(events.iter().filter(|v| matches!(v, EntityEvent::PlayerHit { damage: 2.0, java: Some(_), cause, .. } if cause.kind == Cause::GOAT_RAM.kind)).count(), 1, "{events:?} at {}", e.mobs[0].pos);
    let push = events
        .iter()
        .find_map(|v| match v {
            EntityEvent::PlayerShove { pushes, .. } => pushes[0],
            _ => None,
        })
        .unwrap();
    assert!((push.strength - 2.475).abs() < 1e-5, "{push:?}");
    assert!(push.x < -0.99 && (push.z / push.x - 0.5 / 8.0).abs() < 1e-6);
    assert!((30.0..=300.0).contains(&state(&e).ram_cooldown));
    assert!(!e.mobs[0].walk_pending());
    for _ in 0..40 {
        let events = e.update(0.05, &w, &ctx);
        assert!(!events.iter().any(|v| matches!(v, EntityEvent::PlayerHit { .. })));
    }
}

#[test]
fn goat_ram_breaks_a_horn_on_natural_stone() {
    let (mut e, mut w, mut ctx) = scene(pos(0, 0));
    charge(&mut e, &w, &ctx);
    ctx.players[0].pos = pos(7, 4);
    for y in 1..=2 {
        w.set(IVec3::new(3, y, 0), Block::STONE);
    }
    let events = finish(&mut e, &w, &ctx);
    assert_eq!(state(&e).horns, 1, "{events:?} at {}", e.mobs[0].pos);
    assert!(events.iter().any(|v| matches!(v, EntityEvent::Sound { sound: MobSound::Event(Cue::GoatHornBreak), .. })));
    let item = Item(Item::GOAT_HORN.0 + u16::from(state(&e).horn_kind));
    assert_eq!(e.items.iter().filter(|i| i.stack.item == item).count(), 1);
    let mut restored = Entities::new(8);
    restored.load_nether_mobs(&e.nether_mobs_to_string());
    assert_eq!(state(&restored).horns, 1);
    assert_eq!(state(&restored).ram_cooldown, state(&e).ram_cooldown);
}

#[test]
fn approach_routes_around_an_obstacle_then_waits_at_the_selected_start() {
    let (mut e, mut w, ctx) = scene(pos(-3, 3));
    // Blocks the diagonal to the west start. The initial sight line to
    // the player passes south of the wall.
    for y in 1..=3 {
        for z in 0..=2 {
            w.set(IVec3::new(-2, y, z), Block::STONE);
        }
    }
    let mut around = false;
    let mut arrived = None;
    for tick in 0..=160 {
        e.update(0.05, &w, &ctx);
        let goat = &e.mobs[0];
        if (-2.0..-1.0).contains(&goat.pos.x) {
            assert!(goat.pos.z >= 3.0 || goat.pos.z < 0.0);
            around = true;
        }
        match state(&e).ram {
            Some(Ram::Prepare { start, reached, .. }) => {
                assert_eq!(start, IVec3::new(0, 1, 0));
                if reached.is_some() {
                    arrived.get_or_insert(tick);
                } else {
                    assert_eq!(state(&e).ramming, 0.0);
                    assert_eq!(goat.walking.walk.unwrap().speed, 1.25);
                }
            }
            Some(Ram::Charge { .. }) => {
                assert!(around);
                assert_eq!(tick - arrived.unwrap(), 20);
                assert_eq!(goat.walking.walk.unwrap().speed, 3.0);
                assert!(finish(&mut e, &w, &ctx).iter().any(|v| matches!(v, EntityEvent::PlayerHit { .. })));
                return;
            }
            None => panic!("approach failed at {tick} from {}", goat.pos),
        }
    }
    panic!("approach did not reach the wind-up");
}

#[test]
fn lanes_need_four_clear_steps_and_a_complete_path() {
    let (mut e, mut w, _) = scene(pos(0, 0));
    let target = IVec3::new(7, 1, 0);
    let goat = &mut e.mobs[0];
    // The nearest end shifts back to the last zero-malus, supported block.
    // The fifth step is already a water border (malus 8).
    w.set(target - IVec3::X * 6, Block::WATER);
    assert_eq!(goat.ram_start(&w, target), Some(target - IVec3::X * 4));
    goat.stop_navigation();
    for dir in [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X] {
        w.set(target + dir * 4 - IVec3::Y, Block::AIR);
    }
    assert_eq!(goat.ram_start(&w, target), None);
    let (mut e, mut w, mut ctx) = scene(pos(0, 0));
    ctx.players[0].pos = pos(11, 0);
    // No wall in sight. A deep trench leaves even the closest possible
    // start with only a partial path.
    for x in 1..=3 {
        for z in -18..=18 {
            for y in -6..=0 {
                w.set(IVec3::new(x, y, z), Block::AIR);
            }
        }
    }
    let goat = &mut e.mobs[0];
    let route = goat.nav.create_path(&w, &goat.caps(false), &goat.mover(1.0), IVec3::new(4, 1, 0), 0).unwrap();
    assert!(!route.reached);
    e.update(0.05, &w, &ctx);
    assert!(state(&e).ram.is_none());
    assert_eq!(state(&e).ram_cooldown, 30.0);
    assert!(!e.mobs[0].walk_pending());
}

#[test]
fn an_unreachable_nearest_start_falls_back_in_cardinal_order() {
    let (mut e, mut w, _) = scene(pos(0, -3));
    let target = IVec3::new(0, 1, 0);
    let north = target - IVec3::Z * 7;
    let m = &mut e.mobs[0];
    assert_eq!(m.ram_start(&w, target), Some(north));
    m.stop_navigation();

    // Its feet still have a stable zero-cost cell, but the adult cannot
    // fit under this overhang. East and west are equally far away.
    w.set(north + IVec3::Y, Block::STONE);
    assert_eq!(path::static_type(&w, north), path::PathType::Walkable);
    assert_eq!(m.ram_start(&w, target), Some(target + IVec3::X * 7));
    assert!(m.nav.path.as_ref().unwrap().reached);
}

#[test]
fn preparation_tracks_the_same_target_replans_on_cell_change_and_times_out() {
    let (mut e, w, mut ctx) = scene(pos(0, 0));
    for _ in 0..12 {
        e.update(0.05, &w, &ctx);
    }
    ctx.players[0].pos.x += 0.4;
    e.update(0.05, &w, &ctx);
    assert!(matches!(state(&e).ram, Some(Ram::Prepare { reached: Some(0), .. })));
    ctx.players[0].pos = pos(8, 0);
    ctx.players.push(Target::new(PlayerId(4), pos(2, 2), true));
    e.update(0.05, &w, &ctx);
    let Some(Ram::Prepare { target, start, reached: None, age: 13, .. }) = state(&e).ram else {
        panic!("expected a replacement approach, got {:?}", state(&e).ram);
    };
    assert_eq!(target, Tracked::Player(PlayerId::HOST));
    assert_eq!(start, IVec3::new(1, 1, 0));
    for tick in 14..=160 {
        ctx.players[0].pos = pos(7 + tick % 2, 0);
        e.update(0.05, &w, &ctx);
        assert!(matches!(state(&e).ram, Some(Ram::Prepare { .. })), "tick {tick}");
    }
    e.update(0.05, &w, &ctx);
    assert!(state(&e).ram.is_none());
    assert_eq!(state(&e).ram_cooldown, 30.);
    assert!(!e.mobs[0].walk_pending());
}

#[test]
fn removed_players_cancel_only_the_approach_and_dodging_can_miss() {
    for committed in [false, true] {
        let (mut e, w, mut ctx) = scene(pos(0, 0));
        e.mobs[0].animal.as_mut().unwrap().screaming = true;
        if committed {
            charge(&mut e, &w, &ctx);
        } else {
            e.update(0.05, &w, &ctx);
        }
        ctx.players.clear();
        let events = finish(&mut e, &w, &ctx);
        assert!(!events.iter().any(|v| matches!(
            v,
            EntityEvent::PlayerHit { .. }
                | EntityEvent::Sound { sound: MobSound::Event(Cue::GoatScreamingRamImpact), .. }
        )));
        assert!(!e.mobs[0].walk_pending());
        assert_eq!(state(&e).horns, 2);
        if committed {
            assert!(e.mobs[0].pos.x >= 8.0, "{}", e.mobs[0].pos);
            assert!((5.0..=15.0).contains(&state(&e).ram_cooldown));
        } else {
            assert_eq!(state(&e).ram_cooldown, 5.0);
            assert!(e.mobs[0].pos.x < 1.0);
        }
    }
}

#[test]
fn sidestepping_the_committed_walk_allows_interception() {
    let (mut e, w, mut ctx) = scene(pos(0, 0));
    charge(&mut e, &w, &ctx);
    ctx.players[0].pos = pos(6, 2);
    ctx.players.push(Target::new(PlayerId(9), pos(3, 0), true));
    let events = finish(&mut e, &w, &ctx);
    let hits: Vec<_> = events
        .iter()
        .filter_map(|ev| match ev {
            EntityEvent::PlayerHit { player, .. } => Some(*player),
            _ => None,
        })
        .collect();
    assert_eq!(hits, [PlayerId(9)]);
    assert!(e.mobs[0].pos.x < 4.0);
}

#[test]
fn shields_halve_the_ram_force_only_when_facing_the_goat_and_babies_can_ram() {
    for (baby, facing, expected) in [(false, true, 1.2375), (false, false, 2.475), (true, false, 0.99)] {
        let (mut e, w, mut ctx) = scene(pos(0, 0));
        if baby {
            e.mobs[0].age = BABY_AGE;
            e.mobs[0].baby = true;
        }
        ctx.players[0].blocking = true;
        ctx.players[0].look = if facing { DVec3::NEG_X } else { DVec3::X };
        ctx.players[0].last_hurt = Some(4.0);
        charge(&mut e, &w, &ctx);
        let events = finish(&mut e, &w, &ctx);
        let expected_damage = if baby { 1.0 } else { 2.0 };
        assert!(
            events.iter().any(|ev| matches!(ev, EntityEvent::PlayerHit { damage, .. } if *damage == expected_damage)),
            "{events:?}"
        );
        assert!(events.iter().any(|ev| matches!(ev, EntityEvent::PlayerShove { pushes: [Some(p), None], .. } if (p.strength - expected).abs() < 1e-5)), "{events:?}");
    }
}

#[test]
fn ram_reload_keeps_cooldown_and_horns_but_drops_the_running_activity() {
    let (mut e, w, ctx) = scene(pos(-4, 0));
    e.update(0.05, &w, &ctx);
    assert!(matches!(state(&e).ram, Some(Ram::Prepare { .. })));
    assert!(e.mobs[0].walk_pending());
    let mut restored = Entities::new(8);
    restored.load_nether_mobs(&e.nether_mobs_to_string());
    assert_eq!(state(&restored).ram_cooldown, 0.);
    assert!(state(&restored).ram.is_none() && !restored.mobs[0].walk_pending());
    assert_eq!(state(&restored).ramming, 0.0);
    assert_eq!(state(&restored).horn_kind, state(&e).horn_kind);
    restored.mobs[0].animal.as_mut().unwrap().ram_cooldown = 300.0;
    for _ in 0..6000 {
        restored.tick_goat_ram(0, 0.05, &w, &ctx, &mut Vec::new());
    }
    assert_eq!(state(&restored).ram_cooldown, 0.);
    assert!(state(&restored).ram.is_none());
}

#[test]
fn target_selection_checks_sight_teams_visibility_and_temptation() {
    let (mut e, mut w, mut ctx) = scene(pos(0, 0));
    e.spawn(MobKind::Goat, pos(1, 0));
    e.spawn(MobKind::Cow, pos(0, 4));
    e.ensure_mob_ids();
    e.mob_index.rebuild(&e.mobs);
    let cow = e.mobs[2].uid;
    let nearest = |e: &Entities, w: &Grid, ctx: &Ctx| e.ram_target(0, w, ctx, Search::Nearest).map(|c| c.0);
    assert!(matches!(nearest(&e, &w, &ctx), Some(Tracked::Mob(uid, _)) if uid == cow));
    e.mobs[2].effects.add(crate::simulation::effects::Effect::Invisibility, 0, 40);
    assert_eq!(nearest(&e, &w, &ctx), Some(Tracked::Player(PlayerId::HOST)));
    e.mobs[2].effects.clear();
    e.mobs[0].team = Some(1);
    e.mobs[2].team = Some(1);
    assert_eq!(nearest(&e, &w, &ctx), Some(Tracked::Player(PlayerId::HOST)));
    ctx.players[0].team = Some((1, true));
    assert_eq!(nearest(&e, &w, &ctx), None);
    ctx.players[0].team = None;
    ctx.players[0].sneaking = true;
    ctx.players[0].pos = pos(15, 0);
    assert_eq!(nearest(&e, &w, &ctx), None);
    ctx.players[0].pos = pos(7, 0);
    e.difficulty = Difficulty::Peaceful;
    assert_eq!(nearest(&e, &w, &ctx), None);
    e.difficulty = Difficulty::Normal;
    for y in 1..=3 {
        w.set(IVec3::new(3, y, 0), Block::STONE);
    }
    assert_eq!(nearest(&e, &w, &ctx), None);
    // The tempting player sensor sees either hand even through the wall.
    ctx.players[0].offhand_item = Some(Item::WHEAT);
    e.tick_goat_ram(0, 0.05, &w, &ctx, &mut vec![]);
    assert!(state(&e).ram.is_none());
    assert_eq!(state(&e).ram_cooldown, 0.0);
    ctx.players[0].offhand_item = None;
    e.tick_goat_ram(0, 0.05, &w, &ctx, &mut vec![]);
    assert_eq!(state(&e).ram_cooldown, 30.0);
}

struct Edge {
    grid: Grid,
    limit: f64,
    active_before: i32,
}

impl crate::physics::BlockSource for Edge {
    fn block(&self, p: IVec3) -> Option<Block> {
        self.grid.block(p)
    }
}

impl MobWorld for Edge {
    fn loaded(&self, _: IVec3) -> bool {
        true
    }
    fn entity_ticking(&self, p: IVec3) -> bool {
        p.x < self.active_before
    }
    fn within_world_border(&self, _: DVec3, max: DVec3) -> bool {
        max.x <= self.limit
    }
    fn surface(&self, _: i32, _: i32) -> Option<i32> {
        Some(0)
    }
    fn exposed(&self, _: IVec3) -> bool {
        true
    }
}

#[test]
fn the_whole_box_must_fit_the_border_and_lost_targets_cannot_be_hit() {
    let (mut e, grid, ctx) = scene(pos(0, 0));
    let mut w = Edge { grid, limit: 7.7, active_before: 30 };
    assert!(e.ram_target(0, &w, &ctx, Search::Nearest).is_none(), "feet in, box out");
    w.limit = 8.0;
    e.update(0.05, &w, &ctx);
    assert!(state(&e).ram.is_some());
    w.active_before = 7;
    e.update(0.05, &w, &ctx);
    assert!(state(&e).ram.is_none() && !e.mobs[0].walk_pending());
    assert_eq!(state(&e).ram_cooldown, 30.0);

    let (mut e, grid, ctx) = scene(pos(0, 0));
    charge(&mut e, &grid, &ctx);
    let w = Edge { grid, limit: 7.7, active_before: 30 };
    for _ in 0..80 {
        let events = e.update(0.05, &w, &ctx);
        assert!(!events.iter().any(|ev| matches!(ev, EntityEvent::PlayerHit { .. } | EntityEvent::PlayerShove { .. })));
    }
    assert!(state(&e).ram.is_none());
}

#[test]
fn a_live_mob_can_be_the_victim_and_removed_mobs_are_never_retargeted_by_index() {
    let (mut e, w, mut ctx) = scene(pos(0, 0));
    ctx.players[0].targetable = false;
    e.spawn(MobKind::Cow, pos(7, 0));
    e.tick_animals(0.05, &w, &ctx, &mut vec![]);
    let uid = e.mobs[1].uid;
    assert!(matches!(state(&e).ram, Some(Ram::Prepare { target: Tracked::Mob(id, _), .. }) if id == uid));
    e.mobs.pop();
    e.spawn(MobKind::Pig, pos(7, 0));
    e.tick_animals(0.05, &w, &ctx, &mut vec![]);
    assert_ne!(e.mobs[1].uid, uid);
    assert!(state(&e).ram.is_none());
    assert_eq!(state(&e).ram_cooldown, 30.0);

    // A living mob enters the lane after commitment. Check both pushes
    // before movement damps them, and that no retaliation target was set.
    let (mut e, w, ctx) = scene(pos(0, 0));
    charge(&mut e, &w, &ctx);
    e.spawn(MobKind::Pig, e.mobs[0].pos + DVec3::X * 0.4);
    e.mobs[1].on_ground = true;
    e.mobs[1].vel = DVec3::ZERO;
    let health = e.mobs[1].health;
    e.tick_animals(0.05, &w, &ctx, &mut vec![]);
    assert_eq!(e.mobs[1].health, health - 2.0);
    assert_eq!(e.mobs[1].provocation(), 0.0);
    assert!(e.mobs[1].vel.x > 50.0 && e.mobs[1].vel.y == 8.0, "{}", e.mobs[1].vel);
    assert!(state(&e).ram.is_none());
}

#[test]
fn armor_stands_only_intercept_with_mob_griefing_and_are_not_broken() {
    let (mut e, w, ctx) = scene(pos(0, 0));
    e.decor.push(decor::Decor::dispensed_stand(IVec3::new(2, 1, 0), 0.0));
    e.villager_griefing = false;
    charge(&mut e, &w, &ctx);
    e.villager_griefing = true;
    let events = finish(&mut e, &w, &ctx);
    assert!(e.mobs[0].pos.x < 3.0);
    assert!(!events.iter().any(|ev| matches!(ev, EntityEvent::PlayerHit { .. })));
    assert_eq!(e.decor[0].health, decor::STAND_HEALTH);
}

#[test]
fn an_untagged_barrier_stops_the_walk_without_a_hit_or_horn_drop() {
    let (mut e, mut w, ctx) = scene(pos(0, 0));
    charge(&mut e, &w, &ctx);
    for y in 1..=4 {
        for z in -15..=15 {
            w.set(IVec3::new(4, y, z), Block::DIRT);
        }
    }
    let events = finish(&mut e, &w, &ctx);
    assert!(e.mobs[0].pos.x < 4.0);
    assert!(!e.mobs[0].walk_pending());
    assert!(state(&e).ram_cooldown >= 30.0);
    assert_eq!(state(&e).horns, 2);
    assert!(!events.iter().any(|v| matches!(
        v,
        EntityEvent::PlayerHit { .. }
            | EntityEvent::Sound { sound: MobSound::Event(Cue::GoatRamImpact | Cue::GoatHornBreak), .. }
    )));
}

#[test]
fn a_tagged_upper_block_alone_snaps_a_horn_but_only_off_an_adult() {
    for baby in [false, true] {
        let (mut e, mut w, ctx) = scene(pos(0, 0));
        if baby {
            e.mobs[0].baby = true;
            e.mobs[0].age = BABY_AGE;
        }
        charge(&mut e, &w, &ctx);
        w.set(IVec3::new(3, 2, 0), Block::COAL_ORE);
        let horns = state(&e).horns;
        let events = finish(&mut e, &w, &ctx);
        assert!(
            events.iter().any(|v| matches!(v, EntityEvent::Sound { sound: MobSound::Event(Cue::GoatRamImpact), .. }))
        );
        assert_eq!(state(&e).horns, horns - u8::from(!baby));
        assert_eq!(e.items.len(), usize::from(!baby));
    }
}

#[test]
fn ram_shove_respects_knockback_resistance_and_survives_a_damage_cooldown() {
    for resistance in [0.0, 0.5, 1.0] {
        let (mut e, w, ctx) = scene(pos(0, 0));
        charge(&mut e, &w, &ctx);
        let victim = e.mobs[0].pos + DVec3::X * 0.4;
        e.spawn(MobKind::Pig, victim);
        let pig = &mut e.mobs[1];
        pig.on_ground = true;
        pig.attributes
            .get_or_insert_with(Default::default)
            .set_base(attributes::by_id("knockback_resistance").unwrap(), resistance);
        assert!(!pig.damage(3.0, None, &mut e.rng));
        pig.vel = DVec3::ZERO;
        let health = pig.health;
        e.tick_animals(0.05, &w, &ctx, &mut vec![]);
        assert_eq!(e.mobs[1].health, health);
        let horizontal = e.mobs[1].vel.with_y(0.0).length();
        assert!((horizontal - (1.0 - resistance) * 2.475 * 20.0).abs() < 1e-4, "{resistance}: {horizontal}");
    }
}

#[test]
fn newborn_screaming_goats_get_the_initial_regular_cooldown() {
    let mut e = Entities::new(41);
    for _ in 0..2 {
        e.spawn(MobKind::Goat, pos(0, 0));
        e.mobs.last_mut().unwrap().animal.as_mut().unwrap().screaming = true;
    }
    e.spawn_baby(MobKind::Goat, pos(0, 0));
    let first = e.mobs[2].animal.as_ref().unwrap().ram_cooldown;
    let child = e.animal_child(0, 1);
    let a = child.animal.unwrap();
    assert!(a.screaming);
    assert_ne!(first, a.ram_cooldown);
    for seconds in [first, a.ram_cooldown] {
        assert!((30.0..=300.0).contains(&seconds));
        assert!((seconds * 20.0 - (seconds * 20.0).round()).abs() < 0.001);
    }
}

#[test]
fn speed_and_slowness_change_the_shove_separately_from_attack_damage() {
    use crate::simulation::effects::Effect;
    let (mut e, _, ctx) = scene(pos(0, 0));
    let m = &mut e.mobs[0];
    m.attributes.get_or_insert_with(Default::default).set_base(attributes::by_id("attack_damage").unwrap(), 4.0);
    m.effects.add(Effect::Strength, 0, 100);
    m.effects.add(Effect::Speed, 1, 100);
    m.effects.add(Effect::Slowness, 0, 100);
    for (speed, clamped) in [(0.0, 0.2), (0.4, 0.66), (4.0, 3.0)] {
        e.mobs[0].move_ctl.ground.speed = speed;
        let mut events = vec![];
        e.ram_hit(0, &ctx, &mut events, Tracked::Player(PlayerId::HOST), DVec3::NEG_X);
        assert!(events.iter().any(|v| matches!(v, EntityEvent::PlayerHit { damage: 7.0, .. })));
        let force = (clamped + 0.25) * 2.5;
        assert!(
            events.iter().any(|v| matches!(v, EntityEvent::PlayerShove { pushes: [Some(p), None], .. }
            if (p.strength - force).abs() < 1e-5)),
            "speed {speed}: {events:?}"
        );
    }
}

#[test]
fn a_stalled_charge_recovers_and_a_saved_charge_does_not_resume() {
    let (mut e, w, ctx) = scene(pos(0, 0));
    charge(&mut e, &w, &ctx);
    let mut restored = Entities::new(9);
    restored.load_nether_mobs(&e.nether_mobs_to_string());
    assert!(state(&restored).ram.is_none() && !restored.mobs[0].walk_pending());
    assert_eq!(state(&restored).ram_cooldown, 0.0);

    // Hold the walk open without running navigation to exercise the
    // behavior's own time limit independently of the sink's timeout.
    let mut events = vec![];
    for _ in 0..200 {
        e.tick_goat_ram(0, 0.05, &w, &ctx, &mut events);
        assert!(matches!(state(&e).ram, Some(Ram::Charge { .. })));
    }
    e.tick_goat_ram(0, 0.05, &w, &ctx, &mut events);
    assert!(events.is_empty());
    assert!(state(&e).ram.is_none() && !e.mobs[0].walk_pending());
    assert!(e.mobs[0].nav.is_done() && e.mobs[0].head.target.is_none());
    assert!((30.0..=300.0).contains(&state(&e).ram_cooldown));
}

/// v1.14 Track 12: `Goat.dropHorn` takes either horn while it has both, so
/// some goats keep their left one, and the other goes next. The horn it
/// has is saved.
#[test]
fn a_goat_loses_either_horn_first_and_then_the_other() {
    let mut kept = [0; 2];
    for seed in 0..12 {
        let (mut e, mut w, mut ctx) = scene(pos(0, 0));
        e.rng = Rng::new(seed);
        charge(&mut e, &w, &ctx);
        ctx.players[0].pos = pos(7, 4);
        for y in 1..=2 {
            w.set(IVec3::new(3, y, 0), Block::STONE);
        }
        finish(&mut e, &w, &ctx);
        let a = state(&e);
        assert_eq!(a.horns, 1);
        kept[usize::from(a.left_horn)] += 1;
        let mut restored = Entities::new(8);
        restored.load_nether_mobs(&e.nether_mobs_to_string());
        assert_eq!((state(&restored).horns, state(&restored).left_horn), (1, a.left_horn));
    }
    assert!(kept.iter().all(|&n| n > 0), "right, left: {kept:?}");
}

/// `Goat.finalizeSpawn`: one grown goat in ten starts with a single horn,
/// its left or its right. (A goat saved with both is written as before.)
#[test]
fn a_tenth_of_goats_spawn_with_one_horn() {
    let mut e = Entities::new(3);
    let mut seen = [0; 3];
    for i in 0..1000 {
        e.mobs.clear();
        e.spawn(MobKind::Goat, pos(i % 40, i / 40));
        let a = state(&e);
        seen[if a.horns == 2 { 2 } else { usize::from(a.left_horn) }] += 1;
        assert_eq!(save(a).get("left_horn").is_some(), a.left_horn);
    }
    assert_eq!(seen.iter().sum::<i32>(), 1000);
    assert!((60..150).contains(&(seen[0] + seen[1])) && seen[0] > 20 && seen[1] > 20, "right, left, both: {seen:?}");
}
