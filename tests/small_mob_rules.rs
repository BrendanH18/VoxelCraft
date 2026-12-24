//! v1.14 Track 5: the small mob rules, driven the way a player meets them.
//! The numbers are Java 26.4.1's; each test names the class they come from.
use std::collections::BTreeMap;
use std::sync::Arc;

use glam::{DVec3, IVec2, IVec3};
use voxelcraft::{
    agent::{Agent, Command},
    entity::{Cry, Ctx, Entities, EntityEvent, MobKind as K, MobSound, PlayerId, Target},
    inventory::{Inventory, Stack},
    item::Item,
    rules::{GameMode, GameRules},
    session::{PlayerSession, interact::UseContext},
    simulation::{difficulty::Difficulty, lighting::SpawnLight},
    world::{
        World,
        block::Block,
        overworld_blocks::{egg_count, turtle_eggs_stage},
        terrain::{Dimension, Generator},
    },
};

fn world() -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(42)), Default::default(), 2);
    w.load_test_column(IVec2::ZERO, 0);
    w
}

fn ctx(players: Vec<Target>) -> Ctx {
    Ctx {
        players,
        spawn_light: SpawnLight::DAY,
        daylight: 1.,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    }
}

/// A player in the air looking along +x at a mob put at [`AHEAD`].
fn holding(item: Item, count: u8) -> PlayerSession {
    let mut actor = PlayerSession::new(PlayerId(7), DVec3::new(0.5, 10., 1.));
    actor.set_mode(GameMode::Survival);
    actor.inventory.slots[0] = Some(Stack::new(item, count));
    actor
}
const AHEAD: DVec3 = DVec3::new(2.5, 10.5, 1.);
const USE: UseContext<'static> = UseContext { sneaking: false, others: &[], spare_block: false };

fn reload(e: &Entities) -> Entities {
    let mut props = BTreeMap::new();
    e.save_props(&mut props);
    let mut back = Entities::new(99);
    back.load_props(&props);
    back
}

/// `Creeper.mobInteract` and `Creeper.tick`: flint and steel wears by one, a
/// fire charge is used up, and 30 ticks later it goes off with nobody near,
/// also when the world was closed in between.
#[test]
fn a_creeper_lit_by_hand_goes_off_alone_after_a_reload() {
    let blast = |e: &mut Entities, w: &mut World, ticks: usize| {
        // On the ground, for a fall sets the fuse too.
        e.mobs[0].pos = DVec3::new(8.5, 1., 8.5);
        (1..=ticks).find(|_| {
            e.update_world(0.05, w, &ctx(vec![]), Difficulty::Normal)
                .iter()
                .any(|ev| matches!(ev, EntityEvent::Explosion { .. }))
        })
    };
    for item in [Item::FLINT_AND_STEEL, Item::FIRE_CHARGE] {
        let mut w = world();
        let mut e = Entities::new(3);
        e.spawn(K::Creeper, AHEAD);
        let mut actor = holding(item, 1);
        assert!(actor.use_held(0, &mut w, &mut e, &USE).unwrap().is_some(), "{item:?} is used");
        assert!(e.mobs[0].ignited);
        let left = actor.inventory.get(0);
        if item == Item::FIRE_CHARGE {
            assert!(left.is_none(), "`shrink(1)`");
        } else {
            assert_eq!(left.map(|s| s.damage), Some(1), "`hurtAndBreak(1)`");
        }
        let mut e = reload(&e);
        assert!(e.mobs[0].ignited, "`ignited` is saved");
        let ticks = blast(&mut e, &mut w, 40).expect("nobody near keeps it from going off");
        assert!((30..=31).contains(&ticks), "`maxSwell`: {ticks}");
    }
    // Any other item, and it is as calm as ever.
    let mut w = world();
    let mut e = Entities::new(3);
    e.spawn(K::Creeper, AHEAD);
    let mut actor = holding(Item::STICK, 1);
    assert!(actor.use_held(0, &mut w, &mut e, &USE).unwrap().is_none());
    assert!(!e.mobs[0].ignited);
    assert_eq!(blast(&mut e, &mut w, 60), None);
}

/// `Creeper.tick` runs for a passenger as well.
#[test]
fn a_lit_creeper_goes_off_in_a_minecart() {
    let mut w = world();
    let mut e = Entities::new(3);
    e.spawn(K::Creeper, AHEAD);
    let mut actor = holding(Item::FLINT_AND_STEEL, 1);
    assert!(actor.use_held(0, &mut w, &mut e, &USE).unwrap().is_some());
    let at = DVec3::new(8.5, 1., 8.5);
    let cart = e.spawn_cart(voxelcraft::entity::minecart::CartKind::Rideable, at);
    e.mobs[0].pos = at;
    e.mobs[0].riding = Some(cart);
    let boom = (1..=40).find(|_| {
        let events = e.update_world(0.05, &mut w, &ctx(vec![]), Difficulty::Normal);
        e.tick_minecarts(&mut w, &[]);
        events.iter().any(|ev| matches!(ev, EntityEvent::Explosion { .. }))
    });
    assert!(boom.is_some_and(|t| (30..=31).contains(&t)), "{boom:?}");
}

/// `AbstractHorse.handleEating`: a carrot heals 3, ages a foal by 60
/// seconds and raises the temper by 3, for all three kinds.
#[test]
fn horses_donkeys_and_mules_eat_carrots_from_the_hand() {
    for kind in [K::Horse, K::Donkey, K::Mule] {
        let mut w = world();
        let feed = |w: &mut World, e: &mut Entities, item| {
            let mut actor = holding(item, 2);
            actor.use_held(0, w, e, &USE).unwrap();
            assert_ne!(actor.player.vehicle, Some(0));
            actor.inventory.get(0).map_or(0, |s| s.count)
        };
        let mut e = Entities::new(5);
        e.spawn(kind, AHEAD);
        e.mobs[0].baby = false;
        e.mobs[0].health = 5.;
        assert_eq!(feed(&mut w, &mut e, Item::CARROT), 1, "{kind:?}");
        assert_eq!(e.mobs[0].health, 8.);
        assert_eq!(e.mobs[0].mount.as_ref().unwrap().temper, 3);
        // Tame and in full health, it isn't hungry.
        e.mobs[0].mount.as_mut().unwrap().tame = true;
        e.mobs[0].health = e.mobs[0].max_health();
        assert_eq!(feed(&mut w, &mut e, Item::CARROT), 2);

        let mut e = Entities::new(5);
        e.spawn(kind, AHEAD + DVec3::Y * 0.6);
        (e.mobs[0].baby, e.mobs[0].age) = (true, -24000);
        assert_eq!(feed(&mut w, &mut e, Item::CARROT), 1);
        assert_eq!(e.mobs[0].age, -24000 + 1200, "{kind:?}");
    }
}

/// `Horse.mobInteract` with golden food: two tame horses in love have a
/// foal; plain food never does it.
#[test]
fn golden_food_breeds_horses() {
    for (item, foals) in [(Item::GOLDEN_CARROT, 1), (Item::GOLDEN_APPLE, 1), (Item::CARROT, 0)] {
        let mut w = world();
        let mut e = Entities::new(9);
        for _ in 0..2 {
            e.spawn(K::Horse, AHEAD);
            let m = e.mobs.last_mut().unwrap();
            m.baby = false;
            m.mount.as_mut().unwrap().tame = true;
            m.health = m.max_health();
            // One at a time in front of the player.
            let mut actor = holding(item, 1);
            actor.use_held(0, &mut w, &mut e, &USE).unwrap();
            let i = e.mobs.len() - 1;
            e.mobs[i].pos = DVec3::new(6.5 + i as f64 * 2., 1., 8.5);
        }
        for _ in 0..200 {
            e.update_world(0.05, &mut w, &ctx(vec![]), Difficulty::Normal);
        }
        assert_eq!(e.mobs.iter().filter(|m| m.baby).count(), foals, "{item:?}");
    }
}

/// `LivingEntity.baseTick`: a rider whose eyes are under water leaves a
/// horse, whatever it does, and stays on a mount that isn't in
/// `#dismounts_underwater`.
#[test]
fn a_rider_leaves_a_horse_that_goes_under_water() {
    for (kind, depth, stays) in
        [(K::Horse, 5, false), (K::Horse, 2, true), (K::SkeletonHorse, 5, true), (K::ZombieHorse, 5, false)]
    {
        let mut w = world();
        for x in 0..16 {
            for z in 0..16 {
                for y in 1..=depth {
                    w.set_block(IVec3::new(x, y, z), Block::WATER);
                }
            }
        }
        let mut e = Entities::new(2);
        e.spawn(kind, DVec3::new(8.5, 1., 8.5));
        e.mobs[0].baby = false;
        e.mobs[0].mount.as_mut().unwrap().tame = true;
        e.ensure_mob_ids();
        let mut agent = Agent::new(DVec3::new(8.5, 1., 7.));
        let eye = DVec3::new(8.5, 2., 5.5);
        assert!(e.use_mount(eye, DVec3::Z, 5., agent.session.id, &mut Inventory::default(), 0, false), "{kind:?}");
        agent.session.player.vehicle = e.mount_for_player(agent.session.id);
        assert!(agent.session.player.vehicle.is_some());
        for _ in 0..3 {
            e.update_world(0.05, &mut w, &ctx(vec![]), Difficulty::Normal);
            agent.tick_rules(&mut w, &mut e, Difficulty::Normal, &GameRules::default());
        }
        assert_eq!(agent.session.player.vehicle.is_some(), stays, "{kind:?} in {depth}");
        assert_eq!(e.mount_for_player(agent.session.id).is_some(), stays);
    }
}

/// The same for a jockey: the skeleton leaves its spider.
#[test]
fn a_skeleton_leaves_a_spider_that_goes_under_water() {
    for (depth, stays) in [(0, true), (5, false)] {
        let mut w = world();
        for x in 4..13 {
            for z in 4..13 {
                for y in 1..=depth {
                    w.set_block(IVec3::new(x, y, z), Block::WATER);
                }
            }
        }
        let mut e = Entities::new(2);
        e.spawn(K::Spider, DVec3::new(8.5, 1., 8.5));
        e.spawn(K::Skeleton, DVec3::new(8.5, 1., 8.5));
        e.ensure_mob_ids();
        e.mobs[1].riding = Some(voxelcraft::entity::mounts::MOB_VEHICLE | e.mobs[0].uid);
        for _ in 0..3 {
            e.update_world(0.05, &mut w, &ctx(vec![]), Difficulty::Normal);
        }
        assert_eq!(e.mobs[1].riding.is_some(), stays, "{depth}");
    }
}

const NEST: IVec3 = IVec3::new(8, 1, 8);

fn nest(w: &mut World) {
    w.set_block(NEST - IVec3::Y, Block::SAND);
    w.set_block(NEST, turtle_eggs_stage(4, 0));
}
fn eggs(w: &World) -> u8 {
    w.get_block(NEST).and_then(egg_count).unwrap_or(0)
}

/// `TurtleEggBlock.stepOn`: a player standing on eggs breaks one in 100
/// ticks, unless it sneaks, spectates or a server's spawn protection keeps
/// its hands off.
#[test]
fn walking_on_turtle_eggs_breaks_them_one_by_one() {
    let mut w = world();
    let mut broken = 0;
    let mut actor = PlayerSession::new(PlayerId(7), NEST.as_dvec3() + DVec3::new(0.5, 7. / 16., 0.5));
    actor.set_mode(GameMode::Survival);
    actor.player.on_ground = true;
    nest(&mut w);
    for _ in 0..20_000 {
        let before = eggs(&w);
        actor.tread(&mut w);
        assert!(before - eggs(&w) <= 1, "one egg at a time");
        broken += u32::from(before - eggs(&w));
        if eggs(&w) == 0 {
            assert_eq!(w.get_block(NEST), Some(Block::AIR));
            nest(&mut w);
        }
    }
    assert!((150..=250).contains(&broken), "{broken} of 20000 ticks");

    nest(&mut w);
    let mut calm = |actor: &PlayerSession, why: &str| {
        for _ in 0..3000 {
            actor.tread(&mut w);
        }
        assert_eq!(eggs(&w), 4, "{why}");
    };
    actor.player.sneaking = true;
    calm(&actor, "sneaking");
    actor.player.sneaking = false;
    actor.player.on_ground = false;
    calm(&actor, "in the air");
    actor.player.on_ground = true;
    actor.protected_spawn = Some((NEST, 16));
    calm(&actor, "spawn protection");
    actor.protected_spawn = None;
    actor.mode = GameMode::Spectator;
    calm(&actor, "a spectator");
}

/// The whole player tick: an agent (a guest, a seat or a CLI player) that
/// only stands there breaks them too, and one that lands on them breaks one
/// in three (`fallOn`).
#[test]
fn an_agent_tramples_eggs_by_standing_and_by_landing() {
    let mut w = world();
    let mut e = Entities::new(1);
    nest(&mut w);
    let mut agent = Agent::new(NEST.as_dvec3() + DVec3::new(0.5, 7. / 16., 0.5));
    let mut ticks = 0;
    while eggs(&w) == 4 && ticks < 3000 {
        agent.tick_rules(&mut w, &mut e, Difficulty::Normal, &GameRules::default());
        ticks += 1;
    }
    assert!(eggs(&w) == 3, "{ticks} ticks");

    // Dropped onto them, and gone again two ticks after the landing.
    let mut broken = 0;
    for _ in 0..300 {
        nest(&mut w);
        let mut agent = Agent::new(NEST.as_dvec3() + DVec3::new(0.5, 1.5, 0.5));
        let mut down = 0;
        for _ in 0..40 {
            agent.tick_rules(&mut w, &mut e, Difficulty::Normal, &GameRules::default());
            down += u32::from(agent.session.player.on_ground);
            if down == 2 {
                break;
            }
        }
        assert_eq!(down, 2);
        broken += u32::from(4 - eggs(&w));
    }
    assert!((70..=145).contains(&broken), "{broken} of 300 falls");

    let actor = PlayerSession::new(PlayerId(7), NEST.as_dvec3() + DVec3::new(0.5, 7. / 16., 0.5));
    let mut broken = 0;
    for _ in 0..600 {
        nest(&mut w);
        actor.land(&mut w, 0.5);
        broken += u32::from(4 - eggs(&w));
        nest(&mut w);
        actor.land(&mut w, 0.);
        assert_eq!(eggs(&w), 4, "no fall");
    }
    assert!((150..=250).contains(&broken), "{broken} of 600 landings");
}

/// `fallOn` for mobs: under `mob_griefing`, and never the zombie family.
#[test]
fn mobs_that_fall_on_turtle_eggs_break_them() {
    let mut w = world();
    let mut drop = |kind, griefing, slowly: bool| {
        let mut broken = 0;
        for seed in 0..60 {
            nest(&mut w);
            let mut e = Entities::new(seed);
            e.villager_griefing = griefing;
            let up = if slowly { 0.6 } else { 2. };
            e.spawn(kind, NEST.as_dvec3() + DVec3::new(0.5, up, 0.5));
            e.mobs[0].baby = false;
            if slowly {
                e.mobs[0].effects.add(voxelcraft::simulation::effects::Effect::SlowFalling, 0, 2000);
            }
            for _ in 0..12 {
                e.update_world(0.05, &mut w, &ctx(vec![]), Difficulty::Normal);
            }
            broken += u32::from(eggs(&w) < 4);
        }
        broken
    };
    let sheep = drop(K::Sheep, true, false);
    assert!((10..=35).contains(&sheep), "{sheep} of 60");
    assert_eq!(drop(K::Sheep, false, false), 0);
    // `LivingEntity.travel` resets a slow fall before the move, so the tick
    // that lands still counts as one.
    let slow = drop(K::Sheep, true, true);
    assert!((10..=35).contains(&slow), "{slow} of 60 slow falls");
    // Only the 1 in 100 a tick of standing there.
    assert!(drop(K::Zombie, true, false) <= 8);
    assert_eq!(drop(K::Turtle, true, false), 0);
}

/// `NetherPortalBlock.randomTick`: zombified piglins come out of an
/// Overworld portal while monsters spawn and a player is near, and don't
/// walk straight back.
#[test]
fn zombified_piglins_come_out_of_portals() {
    let mut w = world();
    for z in (0..16).step_by(2) {
        for x in 0..16 {
            for y in 0..=4 {
                if x % 15 == 0 || y % 4 == 0 {
                    w.set_block(IVec3::new(x, y, z), Block::OBSIDIAN);
                }
            }
        }
        assert!(w.light_portal(IVec3::new(5, 1, z)));
    }
    let near = || vec![Target::new(PlayerId::HOST, DVec3::new(30.5, 1., 8.5), true)];
    let far = || vec![Target::new(PlayerId::HOST, DVec3::new(200.5, 1., 8.5), true)];
    let mut run = |difficulty, spawn_mobs, spawn_monsters, players: Vec<Target>| {
        let mut e = Entities::new(4);
        e.monster_spawning = spawn_monsters;
        let mut c = ctx(players);
        c.spawning = spawn_mobs;
        for _ in 0..400 {
            w.tick_random_speed(0.05, DVec3::new(8., 1., 8.), 600);
            let before = e.mobs.len();
            let events = e.update_world(0.05, &mut w, &c, difficulty);
            for m in e.mobs.iter().skip(before).filter(|m| m.kind == K::ZombifiedPiglin) {
                assert_eq!(m.pos.y, 1., "on the block under the portal");
                assert!(m.portal_cooldown >= 299, "`setPortalCooldown`");
                assert!(!m.persistent);
                // `EntityType.spawn` ends with `playAmbientSound`.
                let called = events.iter().any(|ev| match ev {
                    EntityEvent::Sound { sound: MobSound::Ambient(k), .. } => *k == m.kind && !m.is_baby(),
                    EntityEvent::Sound { sound: MobSound::Baby(k, Cry::Ambient), .. } => *k == m.kind && m.is_baby(),
                    _ => false,
                });
                assert!(called, "it calls out as it comes through");
            }
        }
        e.mobs.iter().filter(|m| m.kind == K::ZombifiedPiglin).count()
    };
    let easy = run(Difficulty::Easy, true, true, near());
    let hard = run(Difficulty::Hard, true, true, near());
    assert!(easy > 0 && hard > easy, "{easy} on Easy, {hard} on Hard");
    for (difficulty, mobs, monsters, players) in [
        (Difficulty::Peaceful, true, true, near()),
        (Difficulty::Hard, false, true, near()),
        (Difficulty::Hard, true, false, near()),
        (Difficulty::Hard, true, true, far()),
        (Difficulty::Hard, true, true, vec![]),
    ] {
        assert_eq!(run(difficulty, mobs, monsters, players), 0);
    }
}

/// `Zombie` and `AbstractSkeleton.finalizeSpawn` on October 31: a quarter
/// wear a pumpkin, a tenth of those a lit one, and it never drops.
#[test]
fn halloween_gives_zombies_and_skeletons_pumpkins() {
    use voxelcraft::entity::equipment::Slot;
    use voxelcraft::world::pumpkin_blocks::{CARVED, JACK_O_LANTERN};
    for halloween in [true, false] {
        let mut e = Entities::new(31);
        e.halloween = halloween;
        for i in 0..2000 {
            let kind = [K::Zombie, K::Skeleton, K::Husk, K::Stray][i % 4];
            e.spawn(kind, DVec3::new(i as f64, 1., 0.5));
        }
        let worn = |b: Block| {
            e.mobs.iter().filter(|m| m.equipment.get(Slot::Head).is_some_and(|s| s.item == Item::from_block(b))).count()
        };
        let (carved, lit) = (worn(CARVED), worn(JACK_O_LANTERN));
        if halloween {
            assert!((380..=550).contains(&(carved + lit)), "{carved} + {lit}");
            assert!((20..=80).contains(&lit), "{lit}");
        } else {
            assert_eq!((carved, lit), (0, 0));
        }
        for m in &e.mobs {
            if m.equipment.get(Slot::Head).is_some_and(|s| s.item.block().is_some()) {
                assert_eq!(m.equipment.drop_chance(Slot::Head), 0.);
            }
        }
        // The pumpkin is kept (a plain skeleton isn't saved at all until
        // something makes it persistent).
        e.mobs.retain(|m| m.kind != K::Skeleton);
        let hats = |e: &Entities| -> Vec<_> {
            e.mobs.iter().map(|m| (m.equipment.get(Slot::Head).copied(), m.equipment.drop_chance(Slot::Head))).collect()
        };
        assert_eq!(hats(&reload(&e)), hats(&e));
    }
    let mut e = Entities::new(8);
    e.halloween = true;
    e.spawn(K::Cow, DVec3::ZERO);
    e.spawn(K::Creeper, DVec3::ZERO);
    assert!(e.mobs.iter().all(|m| m.equipment.get(Slot::Head).is_none()));
}

/// `SheepColorSpawnRules`: a spawn egg's sheep takes its colour from the
/// biome it stands in, most often black in the cold and brown in the heat.
#[test]
fn sheep_wear_the_colours_of_their_climate() {
    use voxelcraft::color::DyeColor;
    for (biome, common) in
        [("plains", DyeColor::White), ("snowy_plains", DyeColor::Black), ("savanna", DyeColor::Brown)]
    {
        let mut w = world();
        w.fill_biome(IVec3::new(0, 0, 0), IVec3::new(15, 8, 15), biome, |_| true);
        let mut e = Entities::new(12);
        for _ in 0..400 {
            e.spawn_from_egg(&w, K::Sheep, IVec3::new(8, 1, 8), false, false).unwrap();
        }
        let most = e.mobs.iter().filter(|m| m.wool_color == common).count();
        assert!((290..=360).contains(&most), "{most} of 400 are {common:?} in {biome}");
        // A save keeps them.
        let kept = |e: &Entities| e.mobs.iter().map(|m| m.wool_color).collect::<Vec<_>>();
        assert_eq!(kept(&reload(&e)), kept(&e));
    }
}

/// `Pig`, `Cow` and `Chicken.finalizeSpawn` pick their variant by the
/// biome (`VariantUtils.selectVariantToSpawn`), from an egg too.
#[test]
fn pigs_cows_and_chickens_from_eggs_suit_their_climate() {
    use voxelcraft::content::farm_variant::FarmVariant;
    for (biome, variant) in
        [("plains", FarmVariant::Temperate), ("snowy_plains", FarmVariant::Cold), ("savanna", FarmVariant::Warm)]
    {
        let mut w = world();
        w.fill_biome(IVec3::new(0, 0, 0), IVec3::new(15, 8, 15), biome, |_| true);
        let mut e = Entities::new(12);
        for kind in [K::Pig, K::Cow, K::Chicken] {
            let i = e.spawn_from_egg(&w, kind, IVec3::new(8, 1, 8), false, false).unwrap();
            assert_eq!(e.mobs[i].farm_variant(), variant, "{kind:?} in {biome}");
        }
    }
}

/// `TraderLlama extends Llama`: tamed by riding, then a chest and a carpet
/// like any llama, all of it kept in the save.
#[test]
fn a_trader_llama_is_ridden_chested_and_carpeted() {
    let mut e = Entities::new(17);
    e.spawn(K::TraderLlama, DVec3::new(0.5, 1., 2.5));
    e.mobs[0].baby = false;
    let eye = DVec3::new(0.5, 2., 0.);
    let mut inv = Inventory::default();
    let chest = Item::from_block(Block::CHEST);
    inv.slots[0] = Some(Stack::new(chest, 1));
    assert!(e.use_mount(eye, DVec3::Z, 5., PlayerId::HOST, &mut inv, 1, false), "an empty hand gets on");
    assert!(e.mount_for_player(PlayerId::HOST).is_some());
    let w = world();
    e.dismount(&w, PlayerId::HOST);
    let s = e.mobs[0].mount.as_mut().unwrap();
    s.tame = true;
    s.owner = Some(PlayerId::HOST);
    let (coat, strength) = (s.variant, s.strength);
    assert!(coat < 4 && (1..=5).contains(&strength));
    assert!(e.use_mount(eye, DVec3::Z, 5., PlayerId::HOST, &mut inv, 0, false));
    assert!(e.mobs[0].mount.as_ref().unwrap().chest && inv.get(0).is_none());
    let carpet = Item::from_name("red_carpet").unwrap();
    inv.slots[0] = Some(Stack::new(carpet, 1));
    assert!(e.use_mount(eye, DVec3::Z, 5., PlayerId::HOST, &mut inv, 0, false));
    let back = reload(&e);
    let s = back.mobs[0].mount.as_ref().unwrap();
    assert_eq!(back.mobs[0].kind, K::TraderLlama);
    assert!(s.tame && s.chest && s.owner == Some(PlayerId::HOST));
    assert_eq!((s.variant, s.strength), (coat, strength));
    assert_eq!(s.slots[1].map(|s| s.item), Some(carpet));
}

/// A CLI agent lights a creeper with the same command a person's click is.
#[test]
fn an_agents_use_lights_a_creeper() {
    let mut w = world();
    let mut e = Entities::new(3);
    e.spawn(K::Creeper, AHEAD);
    let mut agent = Agent::new(DVec3::new(0.5, 10., 1.));
    agent.session.inventory.slots[0] = Some(Stack::new(Item::FLINT_AND_STEEL, 1));
    let swings = agent.swings;
    agent.execute(Command::Place, &mut w, &mut e, &[]).unwrap();
    assert!(e.mobs[0].ignited);
    assert_eq!(agent.swings, swings + 1, "`InteractionResult.SUCCESS` swings the arm");
}

/// `TamableAnimal.die`: the owner hears of it, a guest as well as the host.
#[test]
fn a_guests_pet_that_dies_is_told_to_the_guest() {
    let mut w = world();
    let mut e = Entities::new(3);
    e.spawn(K::Wolf, AHEAD + DVec3::Y);
    e.mobs[0].animal.as_mut().unwrap().owner = Some(PlayerId(7));
    // An uncharged bare hand deals 0.2.
    e.mobs[0].health = 0.1;
    let mut agent = Agent::new(DVec3::new(0.5, 10., 1.));
    agent.execute(Command::Attack, &mut w, &mut e, &[]).unwrap();
    assert!(!e.mobs[0].alive());
    e.update_world(0.05, &mut w, &ctx(vec![]), Difficulty::Normal);
    let told: Vec<_> = e.pet_deaths.iter().map(|d| (d.owner, d.name.as_str())).collect();
    assert_eq!(told, [(PlayerId(7), "Wolf")]);
}
