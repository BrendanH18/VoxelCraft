use super::*;
use crate::{
    enchant::{Enchantment, Enchants},
    entity::{Target, bee},
    inventory::{StackName, stack_from_str, stack_to_string},
    item::{Item, Tier, ToolKind},
    world::{
        chunk::ChunkData,
        terrain::{Biome, Dimension, Generator},
    },
};
use std::sync::Arc;
const P: IVec3 = IVec3::new(12, 145, 12);
/// A standing player's box with its feet at `at`.
fn standing(at: glam::DVec3) -> (glam::DVec3, glam::DVec3) {
    crate::physics::Shape::new(0.3, 1.8).aabb(at)
}
/// The acting player's box beside the hive.
fn beside() -> (glam::DVec3, glam::DVec3) {
    standing(P.as_dvec3() + glam::DVec3::new(0.5, 0.0, 3.0))
}
fn world() -> World {
    // Every trial gets a fresh world and RNG, but the same terrain and structures.
    static GENERATOR: std::sync::LazyLock<Arc<Generator>> = std::sync::LazyLock::new(|| Arc::new(Generator::new(7)));
    let mut w = World::new_headless(GENERATOR.clone(), Default::default(), 2);
    for y in 4..6 {
        w.insert_chunk(IVec3::new(0, y, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
    }
    w
}
fn ctx() -> Ctx {
    Ctx {
        players: vec![Target::new(PlayerId::HOST, P.as_dvec3() + glam::DVec3::new(5., 0., 0.), true)],
        spawn_light: crate::simulation::lighting::SpawnLight::DAY,
        daylight: 1.,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}
fn occupant(nectar: bool, ticks: u32) -> Occupant {
    let mut m = crate::entity::Mob::new(MobKind::Bee, P.as_dvec3(), 0.);
    m.age = -2000;
    m.baby = true;
    m.health = 8.;
    m.name = StackName::new("Buzzy").unwrap();
    m.bee.as_mut().unwrap().nectar = nectar;
    m.bee.as_mut().unwrap().flower = Some([4, 145, 4]);
    Occupant { ticks, ..Occupant::from_mob(&m) }
}

#[test]
fn registry_states_food_and_recipes_are_reference_values() {
    for id in FIRST..LAST {
        let b = Block(id);
        let (nest, f, honey) = hive(b).unwrap();
        assert_eq!(block(nest, f, honey), b);
        assert_eq!(b.base(), if nest { NEST } else { HIVE });
        assert_eq!(b.with_facing(Facing::East), block(nest, Facing::East, honey));
        assert_eq!(b.hardness(), if nest { 0.3 } else { 0.6 });
        assert!(b.is_solid());
    }
    let bee_index = MobKind::ALL.iter().position(|k| *k == MobKind::Bee).unwrap();
    let camel_index = MobKind::ALL.iter().position(|k| *k == MobKind::Camel).unwrap();
    assert!(bee_index > camel_index, "append after the saved legacy kinds");
    assert_eq!(MobKind::from_name("minecraft:bee"), Some(MobKind::Bee));
    assert_eq!(MobKind::Bee.max_health(), 10.);
    assert_eq!(MobKind::Bee.shape().half_width, 0.35);
    assert!(MobKind::Bee.is_breedable());
    assert!(!MobKind::Bee.spawns_in(Dimension::Overworld));
    let mut g = crate::crafting::Grid::new(3);
    for i in [0, 1, 2, 6, 7, 8] {
        g.cells[i] = Some(Stack::new(Block::PLANKS, 1));
    }
    for i in [3, 4, 5] {
        g.cells[i] = Some(Stack::new(Item::HONEYCOMB, 1));
    }
    assert_eq!(g.result(), Some(Stack::new(HIVE, 1)));
}
#[test]
fn occupants_wait_for_day_dry_weather_open_exit_and_minimum_stay() {
    let mut w = world();
    let mut e = Entities::new(4);
    w.set_block(P, HIVE);
    assert!(w.bee_enter(P, occupant(false, 599)));
    let mut c = ctx();
    w.tick_beehives(&mut e, 0.05, &c);
    assert!(e.mobs.is_empty(), "strictly more than 600 ticks");
    // R18: the rain level, not the raining flag, keeps them in.
    w.rain_level = 0.05;
    w.tick_beehives(&mut e, 2., &c);
    assert!(e.mobs.is_empty(), "rain fading in");
    w.rain_level = 0.0;
    c.daylight = 0.;
    w.tick_beehives(&mut e, 2., &c);
    assert!(e.mobs.is_empty());
    c.daylight = 1.;
    w.set_block(P + IVec3::Z, Block::STONE);
    w.tick_beehives(&mut e, 2., &c);
    assert!(e.mobs.is_empty());
    w.set_block(P + IVec3::Z, Block::AIR);
    w.tick_beehives(&mut e, 0.05, &c);
    assert_eq!(e.mobs.len(), 1);
    assert_eq!(e.mobs[0].name.as_str(), Some("Buzzy"));
    assert!(e.mobs[0].age > -2000);
    assert!(!e.mobs[0].bee.unwrap().nectar);
}
#[test]
fn nectar_delivery_fills_honey_after_2400_ticks_without_duplication() {
    let mut w = world();
    let mut e = Entities::new(8);
    w.set_block(P, HIVE);
    w.bee_enter(P, occupant(true, 2399));
    // R11d: `BeeData.tick` is `ticksInHive++ > 2400`: out on the third tick.
    for _ in 0..2 {
        w.tick_beehives(&mut e, 0.05, &ctx());
        assert!(e.mobs.is_empty());
    }
    w.tick_beehives(&mut e, 0.05, &ctx());
    assert_eq!(e.mobs.len(), 1);
    assert!((1..=2).contains(&hive(w.get_block(P).unwrap()).unwrap().2));
    assert!(!e.mobs[0].bee.unwrap().nectar);
    for _ in 0..20 {
        w.tick_beehives(&mut e, 0.05, &ctx());
    }
    assert_eq!(e.mobs.len(), 1);
}
#[test]
fn saved_occupants_and_silk_item_round_trip_and_replace() {
    let mut w = world();
    let mut e = Entities::new(3);
    w.set_block(P, block(true, Facing::West, 5));
    w.bee_enter(P, occupant(true, 123));
    let text = w.beehives_to_string();
    let mut loaded = world();
    loaded.set_block(P, block(true, Facing::West, 5));
    loaded.load_beehives(&text);
    assert_eq!(w.beehive(P), loaded.beehive(P));
    let tool = Stack {
        enchants: Enchants::NONE.with(Enchantment::SilkTouch, 1),
        ..Stack::new(Item::tool(ToolKind::Axe, Tier::Iron), 1)
    };
    assert!(loaded.mine_beehive(&mut e, P, loaded.get_block(P).unwrap(), Some(tool), PlayerId::HOST, beside(), true));
    assert!(e.mobs.is_empty());
    let s = loaded.drops[0].1;
    assert_eq!(s.item, Item::from_block(NEST));
    assert_eq!(s.hive.unwrap().honey, 5);
    let decoded = stack_from_str(&stack_to_string(Some(s))).unwrap().unwrap();
    assert_eq!(decoded, s);
    loaded.set_block(P, Block::AIR);
    loaded.set_block(P, NEST);
    loaded.restore_hive_item(P, decoded.hive);
    assert_eq!(hive(loaded.get_block(P).unwrap()).unwrap().2, 5);
    assert_eq!(loaded.beehive(P).unwrap().bees[0].as_ref(), Some(&occupant(true, 123)));
    assert_eq!(stack_from_str("283:3"), Some(Some(Stack::new(Item::MELON_SLICE, 3))));
}
#[test]
fn smoke_prevents_harvest_anger_but_unsmoked_harvest_releases_bees() {
    let mut w = world();
    let mut e = Entities::new(3);
    w.set_block(P, block(false, Facing::South, 5));
    w.bee_enter(P, occupant(false, 0));
    let c =
        super::super::utilities::Campfire { soul: false, facing: Facing::South, lit: true, wet: false, signal: false };
    w.set_block(P - IVec3::Y * 3, super::super::utilities::campfire(c));
    assert!(w.hive_smoked(P));
    assert!(w.harvest_beehive(&mut e, P, PlayerId::HOST, beside()));
    assert!(e.mobs.is_empty());
    assert!(w.beehive(P).unwrap().bees[0].is_some());
    w.set_block(P - IVec3::Y * 3, Block::AIR);
    w.set_block(P, block(false, Facing::South, 5));
    // R11d: `emptyAllLivingFromHive(player)`: a released bee within 4
    // blocks of the player takes it as its target; the anger follows on
    // its next update (`updatePersistentAnger`).
    let near = P.as_dvec3() + glam::DVec3::new(0.5, 0.0, 3.0);
    e.set_player_spot(PlayerId::HOST, near);
    assert!(w.harvest_beehive(&mut e, P, PlayerId::HOST, beside()));
    assert_eq!(e.mobs.len(), 1);
    assert_eq!(e.mobs[0].bee_target_player(), Some(PlayerId::HOST));
    assert_eq!(e.mobs[0].bee.unwrap().cannot_enter, 0, "only a smoked hive's bees stay out");
    let mut c = ctx();
    c.players[0].pos = near;
    e.update_world(0.05, &mut w, &c, crate::simulation::difficulty::Difficulty::Normal);
    let anger = e.mobs[0].bee.unwrap().anger;
    assert!((399..=780).contains(&anger), "{anger}");
    assert_eq!(hive(w.get_block(P).unwrap()).unwrap().2, 0);
}
#[test]
fn bees_pollinate_and_apply_bounded_crop_boosts() {
    let mut w = world();
    let p = P + IVec3::X * 3;
    w.set_block(p, Block::DANDELION);
    let mut e = Entities::new(2);
    e.spawn(MobKind::Bee, p.as_dvec3() + glam::DVec3::new(0.5, 0.6, 0.5));
    let m = &mut e.mobs[0];
    m.bee.as_mut().unwrap().flower = Some(p.to_array());
    // R11d: `BeePollinateGoal` on the shared selector: more than 400
    // successful ticks, then one chance in five a full update to stop. The
    // flower search cooldown (20 to 60 at birth) is spent, so the goal
    // starts before `BeeWanderGoal` can take the bee off.
    e.mobs[0].bee_goals_mut();
    e.mobs[0].bee.as_mut().unwrap().flower_cooldown = 0;
    let mut ticks = 0;
    for _ in 0..1200 {
        e.update_world(0.05, &mut w, &ctx(), crate::simulation::difficulty::Difficulty::Normal);
        ticks += 1;
        if e.mobs[0].bee.unwrap().nectar {
            break;
        }
    }
    assert!(e.mobs[0].bee.unwrap().nectar, "no nectar after {ticks} ticks");
    assert!(ticks > 400, "pollinating takes more than 400 ticks: {ticks}");
    let b = Block::crop(super::super::block::Crop::Beetroot, 2);
    w.set_block(P - IVec3::Y, Block::WET_FARMLAND);
    w.set_block(P, b);
    assert!(w.bee_grow_crop(P));
    assert_eq!(w.get_block(P).unwrap().crop_stage(), Some(3));
    assert!(!w.bee_grow_crop(P));
}
#[test]
fn sting_requires_success_and_stung_bees_eventually_die() {
    let mut e = Entities::new(3);
    e.spawn(MobKind::Bee, P.as_dvec3());
    let id = e.mobs[0].uid;
    e.confirm_bee_sting(id, false);
    assert!(!e.mobs[0].bee.unwrap().stung);
    e.confirm_bee_sting(id, true);
    assert!(e.mobs[0].bee.unwrap().stung);
    let mut rng = crate::entity::Rng::new(2);
    let mut ev = vec![];
    for _ in 0..1200 {
        bee::upkeep(&mut e.mobs[0], 0.05, &mut rng, &mut ev);
        if e.mobs[0].health <= 0. {
            break;
        }
    }
    assert!(e.mobs[0].health <= 0.);
    assert!(!e.mobs[0].alive());
}
#[test]
fn tree_decorator_meadow_is_guaranteed_and_generated_nests_have_two_or_three_bees() {
    let mut tree = vec![];
    for y in 140..146 {
        tree.push((IVec3::new(12, y, 12), Block::BIRCH_LOG));
    }
    tree.push((IVec3::new(12, 145, 13), Block::BIRCH_LEAVES));
    for seed in 0..20 {
        let (p, b) = decorate_tree(Biome::Meadow, &tree, seed).unwrap();
        assert_eq!(hive(b), Some((true, Facing::South, 0)));
        assert_eq!(p.y, 144);
        let mut w = world();
        let mut data = ChunkData::Uniform(Block::AIR);
        let local = p - IVec3::new(0, 4, 0) * CHUNK_SIZE_I;
        data.set(local.x as usize, local.y as usize, local.z as usize, b);
        w.register_beehives(IVec3::new(0, 4, 0), &data, false);
        assert!((2..=3).contains(&w.beehive(p).unwrap().bees.iter().flatten().count()));
    }
}

#[test]
fn free_bees_save_state_and_breed_with_flowers_through_shared_goals() {
    let mut w = world();
    let mut e = Entities::new(6);
    e.spawn(MobKind::Bee, P.as_dvec3() + glam::DVec3::new(0.5, 1., 0.5));
    e.spawn(MobKind::Bee, P.as_dvec3() + glam::DVec3::new(1.1, 1., 0.5));
    for i in 0..2 {
        assert_eq!(e.use_animal(i, Some(Stack::new(Block::DANDELION, 1)), PlayerId::HOST), Some(true));
    }
    for _ in 0..100 {
        e.update_world(0.05, &mut w, &ctx(), crate::simulation::difficulty::Difficulty::Normal);
        if e.mobs.iter().any(|m| m.baby) {
            break;
        }
    }
    assert!(e.mobs.iter().any(|m| m.kind == MobKind::Bee && m.baby), "shared bee breeding produced no baby");
    let s = e.mobs[0].bee.as_mut().unwrap();
    s.nectar = true;
    s.cannot_enter = 123;
    s.anger = 567;
    s.target = Some(0);
    s.flower = Some([1, 2, 3]);
    s.hive = Some(P.to_array());
    let before = e.mobs[0].bee;
    let text = e.nether_mobs_to_string();
    let mut saved = Entities::new(1);
    saved.load_nether_mobs(&text);
    assert_eq!(saved.mobs[0].kind, MobKind::Bee);
    assert_eq!(saved.mobs[0].bee, before);
    let look = e.mobs[0].look();
    let mut replica = crate::entity::Mob::new(MobKind::Bee, P.as_dvec3(), 0.);
    replica.apply_look(&look);
    assert_eq!(replica.bee, before);
}

#[test]
fn smoke_collision_and_flower_adjacent_sapling_nests() {
    let mut w = world();
    w.set_block(P, HIVE);
    w.set_block(
        P - IVec3::Y * 3,
        crate::world::utilities::campfire(crate::world::utilities::Campfire {
            soul: false,
            lit: true,
            signal: false,
            wet: false,
            facing: Facing::South,
        }),
    );
    assert!(w.hive_smoked(P));
    w.set_block(P - IVec3::Y, Block::GLASS);
    assert!(!w.hive_smoked(P));
    w.set_block(P - IVec3::Y, Block::AIR);
    let mut nests = 0;
    for i in 0..100 {
        let mut w = world();
        for _ in 0..i {
            w.roll();
        }
        w.set_block(P - IVec3::Y, Block::DIRT);
        w.set_block(P, Block::BIRCH_SAPLING);
        w.set_block(P + IVec3::X, Block::POPPY);
        assert!(w.grow_tree(P));
        nests += w.beehives.hives.values().filter(|h| h.bees.iter().flatten().count() >= 2).count();
    }
    assert!(nests > 0, "flower-adjacent saplings can supply nests in survival");
}

#[test]
fn bees_rest_at_the_pinned_day_timeline_boundaries() {
    assert!(!rest_time(Dimension::Overworld, 12541));
    assert!(rest_time(Dimension::Overworld, 12542));
    assert!(rest_time(Dimension::Overworld, 23459));
    assert!(!rest_time(Dimension::Overworld, 23460));
    assert!(!rest_time(Dimension::Nether, 18000));
    let mut w = world();
    w.set_bee_clock(Dimension::Overworld, 18000);
    assert!(w.bee_night(1.), "the timeline, not visual daylight");
    w.set_bee_clock(Dimension::Overworld, 6000);
    assert!(!w.bee_night(0.));
}

#[test]
fn hive_block_and_occupants_survive_real_storage_and_chunk_unload() {
    use crate::world::storage::{LevelInfo, Storage};
    let mut w = world();
    let b = block(true, Facing::East, 4);
    w.set_block(P, b);
    w.bee_enter(P, occupant(true, 320));
    let mut props = std::collections::BTreeMap::new();
    props.insert("beehives".into(), w.beehives_to_string());
    let dir = std::env::temp_dir().join(format!("voxelcraft-bees-{}", std::process::id()));
    let store = Storage::new(&dir);
    store.save(&LevelInfo { seed: 7, player: None, props }, &w.modified_chunks()).unwrap();
    let mut loaded = world();
    for (p, data) in store.load_chunks().unwrap() {
        loaded.insert_chunk(p, data, true);
    }
    loaded.load_beehives(&store.load_level().unwrap().props["beehives"]);
    assert_eq!(loaded.get_block(P), Some(b));
    assert_eq!(loaded.beehive(P), w.beehive(P));
    loaded.unload_beehives(super::super::chunk::chunk_of(P));
    let mut e = Entities::new(7);
    loaded.tick_beehives(&mut e, 500., &ctx());
    assert!(e.mobs.is_empty());
    assert_eq!(loaded.beehive(P), w.beehive(P), "unloaded nests do not advance");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_flying_bee_completes_pollination_entry_and_honey_delivery() {
    let mut w = world();
    let mut e = Entities::new(42);
    let home = P + IVec3::X * 6;
    w.set_block(home, HIVE);
    w.set_block(P, Block::POPPY);
    e.spawn(MobKind::Bee, P.as_dvec3() + glam::DVec3::new(0.5, 0.6, 0.5));
    e.mobs[0].bee.as_mut().unwrap().hive = Some(home.to_array());
    e.mobs[0].bee.as_mut().unwrap().flower = Some(P.to_array());
    let start = std::time::Instant::now();
    let mut entered = false;
    for _ in 0..6500 {
        e.update_world(0.05, &mut w, &ctx(), crate::simulation::difficulty::Difficulty::Normal);
        entered |= w.beehive(home).unwrap().bees.iter().any(Option::is_some);
        if hive(w.get_block(home).unwrap()).unwrap().2 > 0 {
            break;
        }
    }
    eprintln!("bee pollination/delivery simulation: {:?}", start.elapsed());
    assert!(entered, "nectar-carrying bee must reach and enter its hive");
    assert!(hive(w.get_block(home).unwrap()).unwrap().2 > 0, "nectar becomes honey after its stay");
}

#[test]
fn bees_pending_emergency_release_survive_an_intervening_save() {
    let mut w = world();
    w.set_block(P, NEST);
    w.bee_enter(P, occupant(false, 0));
    w.set_block(P, Block::AIR);
    let mut loaded = world();
    loaded.load_beehives(&w.beehives_to_string());
    let mut e = Entities::new(2);
    loaded.tick_beehives(&mut e, 0.05, &ctx());
    assert_eq!(e.mobs.len(), 1);
    assert_eq!(e.mobs[0].name.as_str(), Some("Buzzy"));
    loaded.tick_beehives(&mut e, 0.05, &ctx());
    assert_eq!(e.mobs.len(), 1);
}

#[test]
fn empty_harvest_is_safe_but_smoke_does_not_protect_mining() {
    let mut w = world();
    let mut e = Entities::new(8);
    w.set_block(P, block(false, Facing::South, 5));
    e.spawn(MobKind::Bee, P.as_dvec3() + glam::DVec3::X * 2.);
    assert!(w.harvest_beehive(&mut e, P, PlayerId::HOST, beside()));
    assert_eq!(e.mobs[0].bee.unwrap().anger, 0, "empty hives do not alert bees on harvest");
    let fire =
        super::super::utilities::Campfire { soul: false, facing: Facing::South, lit: true, wet: false, signal: false };
    w.set_block(P - IVec3::Y * 3, super::super::utilities::campfire(fire));
    assert!(w.hive_smoked(P));
    assert!(w.mine_beehive(&mut e, P, HIVE, None, PlayerId::HOST, beside(), true));
    // R11d: `angerNearbyBees` sets the target; the anger follows.
    let target = e.mobs[0].bee_target_player();
    assert_eq!(target, Some(PlayerId::HOST), "pinned playerDestroy always alerts nearby bees");
}

#[test]
fn anger_nearby_bees_picks_a_random_non_spectator_player_in_the_box() {
    // v1.1 Track 3: `BeehiveBlock.angerNearbyBees` gives each bee without a
    // target `Util.getRandom` of the players in the hive's box grown 8, 6,
    // 8, spectators left out, not the player who acted.
    let guest = PlayerId(1);
    let far = PlayerId(2);
    let mut targets = std::collections::BTreeSet::new();
    for seed in 0..40 {
        let mut e = Entities::new(seed);
        for i in 0..4 {
            e.spawn(MobKind::Bee, P.as_dvec3() + glam::DVec3::new(2.0, 0.0, i as f64));
        }
        let boxed = |id: PlayerId, dx: f64| {
            let (lo, hi) = standing(P.as_dvec3() + glam::DVec3::new(dx, 0.0, 0.0));
            (id, lo, hi)
        };
        // The update leaves spectators out of these boxes.
        e.set_bee_box_players(vec![boxed(guest, -5.0), boxed(far, 20.0)]);
        e.anger_bees(P, PlayerId::HOST, beside());
        for m in &e.mobs {
            let t = m.bee_target_player().expect("every bee in the box takes a target");
            assert_ne!(t, far, "a player outside the box is never picked");
            targets.insert(t.0);
        }
    }
    assert_eq!(targets.into_iter().collect::<Vec<_>>(), vec![PlayerId::HOST.0, guest.0]);
    // Nobody in the box (the actor far away too): no bee is angered.
    let mut e = Entities::new(7);
    e.spawn(MobKind::Bee, P.as_dvec3() + glam::DVec3::new(2.0, 0.0, 0.0));
    e.anger_bees(P, PlayerId::HOST, standing(P.as_dvec3() + glam::DVec3::new(0.0, 30.0, 0.0)));
    assert_eq!(e.mobs[0].bee_target_player(), None);
}

#[test]
fn spectators_are_left_out_of_the_bee_box() {
    let mut w = world();
    let mut e = Entities::new(8);
    let mut c = ctx();
    let mut spectator = c.players[0];
    spectator.id = PlayerId(5);
    spectator.spectator = true;
    spectator.pos = P.as_dvec3() + glam::DVec3::new(1.0, 0.0, 1.0);
    c.players[0].pos = P.as_dvec3() + glam::DVec3::new(40.0, 0.0, 0.0);
    c.players.push(spectator);
    e.update_world(0.05, &mut w, &c, crate::simulation::difficulty::Difficulty::Normal);
    e.spawn(MobKind::Bee, P.as_dvec3() + glam::DVec3::new(2.0, 0.0, 0.0));
    e.anger_bees(P, PlayerId::HOST, standing(c.players[0].pos));
    assert_eq!(e.mobs[0].bee_target_player(), None, "a spectator in the box is never a target");
}

#[test]
fn current_generated_tree_nests_supply_occupants_without_commands() {
    let generator = Arc::new(Generator::new(12345));
    let mut w = World::new_headless(generator.clone(), Default::default(), 2);
    for x in -6..=6 {
        for z in -6..=6 {
            for y in 2..=8 {
                let p = IVec3::new(x, y, z);
                let data = generator.generate(p);
                let mut nest = false;
                data.for_each_block(|b| nest |= hive(b).is_some());
                if nest {
                    w.insert_chunk(p, Arc::new(data), false);
                    assert!(w.beehives.hives.values().any(|h| (2..=3).contains(&h.bees.iter().flatten().count())));
                    return;
                }
            }
        }
    }
    panic!("current generation must supply populated nests in the bounded reference scene");
}

#[test]
fn natural_nest_bees_stay_compact_until_they_leave() {
    let o = Occupant::natural(42);
    let saved = o.save();
    assert!(saved["data"].is_null() && saved.to_string().len() < 64, "{saved}");
    let back = Occupant::load(&saved).unwrap();
    assert_eq!((back.ticks, back.nectar), (42, false));
    let bee = back.mob().unwrap();
    assert_eq!((bee.kind, bee.health), (MobKind::Bee, MobKind::Bee.max_health()));
    // Full records from bees that have flown still load.
    assert!(Occupant::load(&occupant(true, 7).save()).unwrap().mob().is_some());
}

/// R11d: `BeehiveBlockEntity.savedFlowerPos`: an entering bee's flower is
/// the hive's (saved with the hives), and a released bee without one takes
/// it nine times in ten.
#[test]
fn hive_flower_memory_survives_a_save() {
    let mut w = world();
    w.set_block(P, HIVE);
    assert!(w.bee_enter(P, occupant(false, 0)));
    assert_eq!(w.beehives.flowers.get(&P.to_array()), Some(&[4, 145, 4]));
    let text = w.beehives_to_string();
    let mut loaded = world();
    loaded.set_block(P, HIVE);
    loaded.load_beehives(&text);
    assert_eq!(loaded.beehives.flowers.get(&P.to_array()), Some(&[4, 145, 4]));
    // Mining the hive forgets it.
    loaded.set_block(P, Block::AIR);
    assert!(loaded.beehives.flowers.is_empty());
    let mut given = 0;
    for i in 0..40 {
        let mut w = world();
        for _ in 0..i {
            w.roll();
        }
        w.set_block(P, HIVE);
        w.beehives.flowers.insert(P.to_array(), [7, 145, 7]);
        let mut m = crate::entity::Mob::new(MobKind::Bee, P.as_dvec3(), 0.);
        m.bee.as_mut().unwrap().flower = None;
        let o = Occupant { ticks: 700, ..Occupant::from_mob(&m) };
        w.beehives.hives.entry(P.to_array()).or_default().bees[0] = Some(o);
        let mut e = Entities::new(i as u64);
        w.tick_beehives(&mut e, 0.05, &ctx());
        assert_eq!(e.mobs.len(), 1, "released");
        given += usize::from(e.mobs[0].bee.unwrap().flower == Some([7, 145, 7]));
    }
    assert!((28..=40).contains(&given), "{given} of 40");
}

/// R11d: a dispenser's `BEE_RELEASED` leaves the bees in at night, in rain
/// or with the front blocked, and released bees keep their nectar.
#[test]
fn a_dispenser_leaves_bees_in_at_night_and_in_rain() {
    let mut w = world();
    w.set_block(P, HIVE);
    w.bee_enter(P, occupant(true, 0));
    let mut e = Entities::new(2);
    w.rain_level = 0.1;
    w.release_hive_bees(&mut e, P);
    assert!(e.mobs.is_empty(), "rain, below `isRaining`'s 0.2");
    w.rain_level = 0.0;
    w.set_bee_clock(Dimension::Overworld, 18000);
    w.release_hive_bees(&mut e, P);
    assert!(e.mobs.is_empty(), "night");
    w.set_bee_clock(Dimension::Overworld, 6000);
    let front = P + hive(HIVE).unwrap().1.offset();
    w.set_block(front, Block::STONE);
    w.release_hive_bees(&mut e, P);
    assert!(e.mobs.is_empty(), "blocked");
    w.set_block(front, Block::AIR);
    w.release_hive_bees(&mut e, P);
    assert_eq!(e.mobs.len(), 1);
    assert!(e.mobs[0].bee.unwrap().nectar, "BEE_RELEASED keeps the nectar");
}

/// v1.2 Track 6 (FOO-01b): `BeehiveBlock.onExplosionHit` breaks the hive,
/// letting its bees out (`EMERGENCY`), then calls `angerNearbyBees`: every
/// bee in the box without a target, those just let out included, takes a
/// player in the box. The pending anger survives a save.
#[test]
fn an_explosion_angers_the_hives_bees() {
    let mut w = world();
    w.set_block(P, block(false, Facing::South, 0));
    let mut h = HiveItem::default();
    h.bees[0] = Some(occupant(false, 0));
    h.bees[1] = Some(occupant(true, 0));
    w.beehives.hives.insert(P.to_array(), h);
    let mut e = Entities::new(31);
    e.spawn(MobKind::Bee, P.as_dvec3() + glam::DVec3::new(3.0, 0.0, 0.0));
    let (lo, hi) = beside();
    e.set_bee_box_players(vec![(PlayerId::HOST, lo, hi)]);
    w.detonate(&[P], 4.0, true, true, false);
    assert_eq!(w.get_block(P), Some(Block::AIR));
    // Through a save before the next tick.
    let saved = w.beehives_to_string();
    let data: Value = serde_json::from_str(&saved).unwrap();
    assert_eq!(data["released"].as_array().unwrap().len(), 2);
    assert_eq!(data["angered"], json!([[2, P.to_array()]]), "after the two bees it let out");
    let mut loaded = world();
    loaded.load_beehives(&saved);
    assert_eq!(loaded.beehives.pending, w.beehives.pending);
    loaded.tick_beehives(&mut e, 0.05, &ctx());
    assert_eq!(e.mobs.len(), 3);
    for m in &e.mobs {
        assert_eq!(m.bee_target_player(), Some(PlayerId::HOST), "every bee in the box");
    }
    assert!(loaded.beehives.pending.is_empty());
}

/// v1.2 Track 6 (FOO-01b): a wind burst's `TRIGGER_BLOCK` breaks nothing,
/// but `onExplosionHit` still angers the bees round a hive it reaches.
#[test]
fn a_wind_burst_angers_bees_without_breaking_the_hive() {
    let mut w = world();
    let hive_block = block(true, Facing::South, 0);
    w.set_block(P, hive_block);
    let mut e = Entities::new(32);
    e.spawn(MobKind::Bee, P.as_dvec3() + glam::DVec3::new(2.0, 0.0, 0.0));
    let (lo, hi) = beside();
    e.set_bee_box_players(vec![(PlayerId::HOST, lo, hi)]);
    let burst = crate::entity::wind::WindBurst {
        silent: false,
        center: P.as_dvec3() + glam::DVec3::new(0.5, 1.2, 0.5),
        radius: 1.2,
        knockback: 1.22,
        resets_fall: true,
        owner: Some(PlayerId::HOST),
    };
    w.wind_trigger(&burst);
    assert_eq!(w.get_block(P), Some(hive_block));
    assert_eq!(w.beehives.pending, [(P, HiveEvent::Anger)]);
    w.tick_beehives(&mut e, 0.05, &ctx());
    assert_eq!(e.mobs[0].bee_target_player(), Some(PlayerId::HOST));
    // Nobody in the box: nothing to anger.
    let mut e = Entities::new(33);
    e.spawn(MobKind::Bee, P.as_dvec3() + glam::DVec3::new(2.0, 0.0, 0.0));
    w.hive_hit_by_explosion(P);
    w.tick_beehives(&mut e, 0.05, &ctx());
    assert_eq!(e.mobs[0].bee_target_player(), None);
}

/// v1.3 Track 3 (FOO-01b): `BeehiveBlock.getDrops` releases bees from a
/// broken hive only for TNT, creeper, Wither skull, Wither and TNT minecart
/// blasts; other blasts (beds, anchors, fireballs, End crystals) lose the
/// bees inside while `onExplosionHit` still angers nearby outside bees.
#[test]
fn non_tnt_blasts_lose_hived_bees_but_still_anger_outside_bees() {
    for (sourceless, releases_bees) in [(true, false), (false, false), (false, true)] {
        let mut w = world();
        w.set_block(P, block(false, Facing::North, 0));
        let mut h = HiveItem::default();
        h.bees[0] = Some(occupant(false, 0));
        h.bees[1] = Some(occupant(false, 0));
        w.beehives.hives.insert(P.to_array(), h);
        let mut e = Entities::new(40);
        e.spawn(MobKind::Bee, P.as_dvec3() + glam::DVec3::new(3.0, 0.0, 0.0));
        let (lo, hi) = beside();
        e.set_bee_box_players(vec![(PlayerId::HOST, lo, hi)]);
        if sourceless {
            w.detonate_sourceless(&[P], 5.0, true, true, true);
        } else {
            w.detonate_with_bee_release(&[P], 4.0, true, true, false, releases_bees);
        }
        assert_eq!(w.get_block(P), Some(Block::AIR));
        let want_released = if releases_bees { 2 } else { 0 };
        assert_eq!(w.beehives.pending.len(), want_released + 1, "sourceless={sourceless} releases={releases_bees}");
        assert_eq!(w.beehives.pending[want_released], (P, HiveEvent::Anger));
        w.tick_beehives(&mut e, 0.05, &ctx());
        assert_eq!(e.mobs.len(), 1 + want_released);
        for m in &e.mobs {
            assert_eq!(m.bee_target_player(), Some(PlayerId::HOST));
        }
    }
}
