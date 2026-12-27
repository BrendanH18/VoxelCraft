//! Java 26.4.1 combat and avoidance through the running goal selectors.
use glam::{DVec3, IVec3};

use super::{MobKind as K, goals::Foe, registered::Slot, selector};
use crate::entity::{Ctx, Entities, EntityEvent, PlayerId, Rng, Target, equipment};
use crate::inventory::Stack;
use crate::item::{Item, Tier, ToolKind};
use crate::physics::test_util::Grid;
use crate::world::block::Block;

fn at(x: f64) -> DVec3 {
    DVec3::new(x + 0.5, 0.0, 0.5)
}

fn spawn(e: &mut Entities, kind: K, x: f64) -> u32 {
    e.spawn(kind, at(x));
    e.ensure_mob_ids();
    let m = e.mobs.last_mut().unwrap();
    m.on_ground = true;
    m.persistent = true;
    m.baby = false;
    if kind == K::Rabbit {
        m.set_rabbit_variant(super::rabbit_evil());
    }
    m.uid
}

#[test]
fn traders_start_all_seven_avoid_goals_only_in_range() {
    let world = Grid::flat(0);
    let ctx = Ctx::overworld(vec![], 1.0);
    for (slot, kind, range) in [
        (0, K::Zombie, 8.0),
        (1, K::Evoker, 12.0),
        (2, K::Vindicator, 8.0),
        (3, K::Vex, 8.0),
        (4, K::Pillager, 15.0),
        (5, K::Illusioner, 12.0),
        (6, K::Zoglin, 10.0),
    ] {
        let mut e = Entities::new(1);
        spawn(&mut e, K::WanderingTrader, 0.0);
        let threat = spawn(&mut e, kind, range + 0.01);
        let mut rng = Rng::new(10);
        e.sense_goals(&world);
        assert!(e.mobs[0].goals.seen[slot as usize].is_none(), "{kind:?} outside range");
        e.mobs[0].run_registered(&world, &ctx, &mut rng);
        assert!(e.mobs[0].goals.avoiding.is_none(), "{kind:?} outside range");
        e.mobs[1].pos = at(range);
        for _ in 0..20 {
            e.sense_goals(&world);
            e.mobs[0].run_registered(&world, &ctx, &mut rng);
            if e.mobs[0].slot_running(Slot::Table(slot)) {
                break;
            }
        }
        let m = &e.mobs[0];
        assert_eq!(m.goals.avoiding, Some((Foe::Mob(threat), at(range))), "{kind:?}");
        assert!(m.slot_running(Slot::Table(slot)) && !m.nav.is_done(), "{kind:?}");
    }
}

#[test]
fn trader_sees_a_farther_pillager_past_a_teammate_and_a_hidden_one() {
    let mut world = Grid::flat(0);
    for y in 0..=2 {
        world.set(IVec3::new(1, y, 0), Block::STONE);
    }
    let mut e = Entities::new(1);
    spawn(&mut e, K::WanderingTrader, 0.0);
    spawn(&mut e, K::Pillager, -2.0);
    spawn(&mut e, K::Pillager, 3.0);
    let visible = spawn(&mut e, K::Pillager, -8.0);
    e.mobs[0].team = Some(1);
    e.mobs[1].team = Some(1);
    e.sense_goals(&world);
    assert_eq!(e.mobs[0].goals.seen[4], Some((visible, at(-8.0))));
}

#[test]
fn unarmed_skeletons_hit_for_two_before_weapon_modifiers() {
    let world = Grid::flat(0);
    let ctx = Ctx::overworld(vec![Target::new(PlayerId(1), at(1.0), true)], 0.0);
    for kind in [K::Skeleton, K::Stray, K::Bogged, K::Parched] {
        let mut e = Entities::new(5);
        spawn(&mut e, kind, 0.0);
        e.mobs[0].equipment = Default::default();
        e.mobs[0].set_last_hurt_by(Foe::Player(PlayerId(1)));
        let hit = (0..40).find_map(|_| {
            e.update(0.05, &world, &ctx).into_iter().find_map(|ev| match ev {
                EntityEvent::PlayerHit { damage, cause, .. } => Some((damage, cause.text)),
                _ => None,
            })
        });
        let (damage, message) = hit.expect("the skeleton switched to melee");
        assert_eq!(damage, 2.0, "{kind:?}");
        assert!(message.contains(kind.name()), "{message}");
        let sword = Item::tool(ToolKind::Sword, Tier::Iron);
        e.mobs[0].equipment.set(equipment::Slot::MainHand, Some(Stack::new(sword, 1)));
        assert_eq!(e.mobs[0].melee_attack().0, 7.0, "{kind:?}");
    }
}

#[test]
fn ghasts_can_hurt_mobs_without_becoming_retaliation_targets() {
    let world = Grid::flat(0);
    let ctx = Ctx::overworld(vec![], 0.0);
    for attacker in [K::Zombie, K::Ghast] {
        for victim in [
            K::Skeleton,
            K::Blaze,
            K::Drowned,
            K::Pillager,
            K::Vex,
            K::IronGolem,
            K::Wolf,
            K::Rabbit,
            K::Bee,
            K::Llama,
            K::PolarBear,
            K::Panda,
            K::Piglin,
            K::PiglinBrute,
            K::Hoglin,
            K::Zoglin,
        ] {
            let mut e = Entities::new(2);
            spawn(&mut e, victim, 0.0);
            let uid = spawn(&mut e, attacker, 5.0);
            e.hurt_by_mob(0, uid, false);
            assert_eq!(e.mobs[0].hurt_by.unwrap().0, Foe::Mob(uid), "hurt still recorded");
            let target = match victim {
                K::Wolf | K::Rabbit => {
                    e.wolf_upkeep(&world, &ctx);
                    e.killer_bunny_upkeep(&world, &ctx);
                    e.mobs[0].wolf_target()
                }
                K::Llama => {
                    e.tick_llamas(&world, &ctx);
                    e.mobs[0].llama_target()
                }
                K::Bee => {
                    e.bee_upkeep(&world, &ctx);
                    e.mobs[0].bee_target()
                }
                K::PolarBear => {
                    e.spawn_ticks = u64::from(e.mobs[0].uid);
                    e.polar_sense(0.05, &world, &ctx);
                    e.mobs[0].polar_bear.as_ref().unwrap().current.map(|a| a.foe.into())
                }
                K::Panda => e.mobs[0].panda.as_ref().unwrap().target.map(|_| Foe::Mob(uid)),
                K::Piglin | K::PiglinBrute | K::Hoglin | K::Zoglin => {
                    e.mobs[0].nether.as_ref().unwrap().foe.map(Into::into)
                }
                _ => {
                    e.hostile_upkeep(&world, &ctx);
                    e.mobs[0].hostile_target()
                }
            };
            assert_eq!(target, (attacker != K::Ghast).then_some(Foe::Mob(uid)), "{victim:?} vs {attacker:?}");
        }
    }
}

#[test]
fn a_vex_checks_its_owners_target_before_copying_it() {
    for kind in [K::Zombie, K::Ghast] {
        let mut e = Entities::new(1);
        spawn(&mut e, K::Vex, 0.0);
        let owner = spawn(&mut e, K::Evoker, 2.0);
        let target = spawn(&mut e, kind, 4.0);
        e.mobs[0].illager.as_mut().unwrap().owner = Some(owner);
        e.mobs[1].set_hostile_target(Some(Foe::Mob(target)));
        e.hostile_upkeep(&Grid::flat(0), &Ctx::overworld(vec![], 0.0));
        assert_eq!(e.mobs[0].hostile_target(), (kind == K::Zombie).then_some(Foe::Mob(target)));
    }
}

#[test]
fn an_iron_golem_cannot_target_a_ghast_by_bumping_it() {
    let world = Grid::flat(0);
    let ctx = Ctx::overworld(vec![], 0.0);
    for kind in [K::Zombie, K::Ghast] {
        let mut e = Entities::new(2);
        spawn(&mut e, K::IronGolem, 0.0);
        let uid = spawn(&mut e, kind, 0.5);
        e.golem_index.rebuild(&e.mobs);
        let mut rng = Rng::new(2);
        let target = (0..200).find_map(|_| {
            e.golem_sense(0, &world, &ctx, &mut rng, false);
            e.mobs[0].hostile_target()
        });
        assert_eq!(target, (kind == K::Zombie).then_some(Foe::Mob(uid)), "{kind:?}");
    }
}

#[test]
fn a_baby_piglin_still_flees_a_ghast_without_rallying_the_adults() {
    let mut e = Entities::new(2);
    spawn(&mut e, K::Piglin, 0.0);
    spawn(&mut e, K::Piglin, 1.0);
    e.mobs[0].baby = true;
    let ghast = spawn(&mut e, K::Ghast, 5.0);
    e.hurt_by_mob(0, ghast, false);
    let baby = e.mobs[0].nether.as_ref().unwrap();
    assert_eq!(baby.flee_from.map(Foe::from), Some(Foe::Mob(ghast)));
    assert_eq!(baby.foe, None);
    assert_eq!(e.mobs[1].nether.as_ref().unwrap().foe, None);
}

#[test]
fn a_fox_defends_a_trusted_player_only_from_attackable_mobs() {
    let id = PlayerId(1);
    let ctx = Ctx::overworld(vec![Target::new(id, at(2.0), true)], 0.0);
    for attacker in [K::Zombie, K::Ghast] {
        let mut e = Entities::new(3);
        spawn(&mut e, K::Fox, 0.0);
        e.mobs[0].animal.as_mut().unwrap().trusted[0] = Some(id);
        let uid = spawn(&mut e, attacker, 5.0);
        e.mob_hurt_player(id, uid);
        for _ in 0..80 {
            e.fox_upkeep(&ctx);
            e.mobs[0].goals.ticks += 1;
        }
        assert_eq!(e.mobs[0].fox.as_ref().unwrap().defending, attacker == K::Zombie);
    }
}

#[test]
fn bunnies_and_llamas_skip_nearer_teammates_and_drop_new_ones() {
    let world = Grid::flat(0);
    let ctx = Ctx::overworld(vec![], 0.0);
    for (kind, prey) in
        [(K::Rabbit, K::Wolf), (K::Llama, K::Wolf), (K::TraderLlama, K::Pillager), (K::TraderLlama, K::Zombie)]
    {
        let mut e = Entities::new(3);
        spawn(&mut e, kind, 0.0);
        spawn(&mut e, prey, 2.0);
        let enemy = spawn(&mut e, prey, 5.0);
        e.mobs[0].team = Some(1);
        e.mobs[1].team = Some(1);
        e.mobs[2].team = Some(2);
        let select = |e: &mut Entities| {
            e.killer_bunny_upkeep(&world, &ctx);
            e.tick_llamas(&world, &ctx);
            e.mobs[0].goals.ticks += 1;
            e.mobs[0].wolf_target().or_else(|| e.mobs[0].llama_target())
        };
        let picked = (0..100).find_map(|_| select(&mut e));
        assert_eq!(picked, Some(Foe::Mob(enemy)), "{kind:?} vs {prey:?}");
        e.mobs[2].team = Some(1);
        for _ in 0..20 {
            select(&mut e);
        }
        assert_eq!(select(&mut e), None, "{kind:?} vs {prey:?}");
    }
}

#[test]
fn starting_a_fight_checks_wolf_allies_but_keeping_it_checks_the_wolfs_team() {
    let world = Grid::flat(0);
    let id = PlayerId(1);
    let mut ctx = Ctx::overworld(vec![Target::new(id, at(3.0), false)], 0.0);
    for kind in [K::Rabbit, K::Llama] {
        let mut e = Entities::new(2);
        spawn(&mut e, kind, 0.0);
        let uid = spawn(&mut e, K::Wolf, 2.0);
        e.mobs[0].team = Some(1);
        e.mobs[1].animal.as_mut().unwrap().owner = Some(id);
        e.hurt_by_mob(0, uid, false);
        let wolf = Some(Foe::Mob(uid));
        // A tame wolf answers for its owner when checking alliances. Its
        // own team, when present, takes precedence for getTeam().
        for (owner_team, wolf_team, expected) in
            [(1, Some(2), None), (2, Some(2), wolf), (1, Some(2), wolf), (1, None, None)]
        {
            ctx.players[0].team = Some((owner_team, true));
            e.mobs[1].team = wolf_team;
            e.killer_bunny_upkeep(&world, &ctx);
            e.tick_llamas(&world, &ctx);
            let target = e.mobs[0].wolf_target().or_else(|| e.mobs[0].llama_target());
            assert_eq!(target, expected, "{kind:?} owner {owner_team}, wolf {wolf_team:?}");
        }
    }
}

#[test]
fn allied_players_do_not_provoke_bunnies_or_llamas_even_with_friendly_fire() {
    let world = Grid::flat(0);
    let mut player = Target::new(PlayerId(1), at(4.0), true);
    player.team = Some((1, true));
    let mut ctx = Ctx::overworld(vec![player], 0.0);
    let foe = Foe::Player(player.id);
    let mut e = Entities::new(3);
    spawn(&mut e, K::Rabbit, 0.0);
    spawn(&mut e, K::Llama, 1.0);
    spawn(&mut e, K::TraderLlama, 2.0);
    for m in &mut e.mobs {
        m.team = Some(1);
    }
    e.mobs[0].wolf_hurt_by(foe, 1);
    e.mobs[1].llama_hurt_by(foe, 1);
    e.mobs[2].llama_ai_mut().trader_hurt = Some((foe, 1));
    let mut rng = Rng::new(1);
    for (team, expected) in [(1, None), (2, Some(foe)), (1, None)] {
        ctx.players[0].team = Some((team, true));
        e.killer_bunny_upkeep(&world, &ctx);
        assert_eq!(e.mobs[0].wolf_target(), expected);
        for m in &mut e.mobs[1..] {
            m.llama_targets(&world, &ctx, &[], false, true, &mut rng);
            assert_eq!(m.llama_target(), expected, "{:?}", m.kind);
        }
    }
}

#[test]
fn trader_llama_checks_the_leaders_attacker_on_the_first_update() {
    let mut e = Entities::new(4);
    spawn(&mut e, K::TraderLlama, 0.0);
    spawn(&mut e, K::WanderingTrader, 1.0);
    let attacker = spawn(&mut e, K::Cow, 4.0);
    let trader = e.mobs[1].villager.as_ref().unwrap().id;
    e.mobs[0].trader.as_mut().unwrap().leader = trader;
    e.trader_upkeep();
    assert!(e.mobs[0].led_by_trader());
    e.mobs[0].team = Some(1);
    e.hurt_by_mob(1, attacker, false);
    let world = Grid::flat(0);
    let ctx = Ctx::overworld(vec![], 0.0);
    e.tick_llamas(&world, &ctx);
    assert_eq!(e.mobs[0].llama_target(), Some(Foe::Mob(attacker)));
    e.mobs[2].team = Some(1);
    e.tick_llamas(&world, &ctx);
    assert_eq!(e.mobs[0].llama_target(), None);
}

#[test]
fn a_bunny_alert_skips_allies_of_its_attacker() {
    let mut e = Entities::new(4);
    spawn(&mut e, K::Rabbit, 0.0);
    spawn(&mut e, K::Rabbit, 1.0);
    spawn(&mut e, K::Rabbit, 2.0);
    let uid = spawn(&mut e, K::Cow, 4.0);
    e.mobs[1].team = Some(1);
    e.mobs[3].team = Some(1);
    e.hurt_by_mob(0, uid, false);
    e.killer_bunny_upkeep(&Grid::flat(0), &Ctx::overworld(vec![], 0.0));
    assert_eq!(e.mobs[0].wolf_target(), Some(Foe::Mob(uid)));
    assert_eq!(e.mobs[1].wolf_target(), None);
    assert_eq!(e.mobs[2].wolf_target(), Some(Foe::Mob(uid)));
    e.mobs[2].team = Some(1);
    e.killer_bunny_upkeep(&Grid::flat(0), &Ctx::overworld(vec![], 0.0));
    assert_eq!(e.mobs[2].wolf_target(), None);
}

#[test]
fn snow_golems_release_a_dead_or_removed_target_even_mid_path() {
    let world = Grid::flat(0);
    let ctx = Ctx::overworld(vec![], 0.0);
    for removed in [false, true] {
        let mut e = Entities::new(17);
        let golem = spawn(&mut e, K::SnowGolem, 0.0);
        spawn(&mut e, K::Zombie, 14.0);
        let mut rng = Rng::new(12);
        let mut tick = |e: &mut Entities| {
            e.snow_golem_upkeep(&world, &ctx);
            e.mobs[0].run_registered(&world, &ctx, &mut rng).and_then(|(direction, _)| direction)
        };
        for _ in 0..100 {
            tick(&mut e);
            if e.mobs[0].slot_running(Slot::Own(0)) {
                break;
            }
        }
        assert!(e.mobs[0].slot_running(Slot::Own(0)) && !e.mobs[0].nav.is_done());
        if removed {
            e.mobs.pop();
        } else {
            e.mobs[1].dying = Some(0.0);
        }
        if !selector::full_update(e.mobs[0].goals.ticks, golem) {
            assert!(tick(&mut e).is_none(), "no movement toward a corpse between selector updates");
        }
        assert!(tick(&mut e).is_none(), "the old path no longer drives movement");
        let m = &e.mobs[0];
        assert_eq!(m.wolf_target(), None);
        assert!(!m.slot_running(Slot::Own(0)), "ranged goal still walking, removed = {removed}");
        let state = m.wolf_ai().unwrap();
        assert_eq!(state.goal_target, None);
        assert_eq!((state.see_time, state.next_attack), (0, -1));
    }
}

#[test]
fn snow_golem_tracks_a_live_target_beyond_follow_range_only_while_pursuing_it() {
    let world = Grid::flat(0);
    let ctx = Ctx::overworld(vec![], 0.0);
    let mut e = Entities::new(17);
    let golem = spawn(&mut e, K::SnowGolem, 0.0);
    let zombie = spawn(&mut e, K::Zombie, 14.0);
    spawn(&mut e, K::Ghast, 4.0);
    let mut rng = Rng::new(12);
    let mut tick = |e: &mut Entities| {
        e.snow_golem_upkeep(&world, &ctx);
        e.mobs[0].run_registered(&world, &ctx, &mut rng);
    };
    for _ in 0..100 {
        tick(&mut e);
        if e.mobs[0].slot_running(Slot::Own(0)) {
            break;
        }
    }
    assert_eq!(e.mobs[0].wolf_target_mob(), Some(zombie));
    e.mobs[1].pos = at(21.0);
    for _ in 0..4 {
        tick(&mut e);
    }
    let m = &e.mobs[0];
    assert_eq!(m.wolf_target(), None);
    assert!(m.slot_running(Slot::Own(0)));
    let w = m.wolf_ai().unwrap();
    assert_eq!(w.goal_target, Some(Foe::Mob(zombie)));
    assert_eq!(w.view.unwrap().pos, at(21.0));
    if !selector::full_update(m.goals.ticks, golem) {
        tick(&mut e);
    }
    e.mobs[0].nav.stop();
    tick(&mut e);
    assert!(!e.mobs[0].slot_running(Slot::Own(0)));
}
