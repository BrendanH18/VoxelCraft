//! v1.14 Track 3: what hurts without anybody hitting. Suffocation, cacti,
//! berry bushes, magma and campfires for players, mobs and loose entities,
//! the void, cramming, falls after a teleport, and lava's own levels
//! through a save. Values from Java 26.4.1's `LivingEntity.baseTick`,
//! `Entity.applyEffectsFromBlocks`, the blocks' `entityInside` and
//! `stepOn`, and `Entity.checkBelowWorld`; see
//! `docs/verification/2026-12-22-v1.14-track-3-hazards-lava-void.md`.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::{
    agent::{Agent, Command},
    color::DyeColor,
    enchant::{Enchantment, Enchants},
    entity::{Ctx, Entities, EntityEvent, MobKind, PlayerId, Target, decor, minecart::CartKind},
    inventory::Stack,
    item::{ArmorMaterial, ArmorPiece, Item},
    rules::GameMode,
    simulation::{self, TICK_SECONDS, effects::Effect, lighting::SpawnLight},
    world::{
        World,
        block::Block,
        chunk::ChunkData,
        frosted_ice, overworld_blocks,
        storage::{LevelInfo, Storage},
        terrain::{Dimension, Generator},
        utilities,
    },
};

/// The floor's row; feet stand at `FLOOR + 1`.
const FLOOR: i32 = 100;
const FEET: DVec3 = DVec3::new(8.5, 101.0, 8.5);

/// Nothing but air, from under the world to its top, with a stone floor.
fn world_of(dimension: Dimension) -> World {
    let generator = Arc::new(Generator::for_dimension(1, dimension));
    let mut saved = rustc_hash::FxHashMap::default();
    for x in -1..=1 {
        for z in -1..=1 {
            for y in dimension.chunk_rows() {
                let mut data = ChunkData::Uniform(Block::AIR);
                if y == FLOOR >> 5 {
                    for bx in 0..32 {
                        for bz in 0..32 {
                            data.set(bx, (FLOOR & 31) as usize, bz, Block::STONE);
                        }
                    }
                }
                saved.insert(IVec3::new(x, y, z), Arc::new(data));
            }
        }
    }
    let mut world = World::new_headless(generator, saved, 2);
    for _ in 0..100_000 {
        world.update(FEET);
        let loaded =
            |p: DVec3| dimension.chunk_rows().all(|y| world.is_loaded(IVec3::new(p.x as i32, y * 32 + 1, p.z as i32)));
        if loaded(FEET) && loaded(FEET + DVec3::X * 30.0) && loaded(FEET - DVec3::new(9.0, 0.0, 9.0)) {
            return world;
        }
        std::thread::yield_now();
    }
    panic!("the world didn't load");
}

fn world() -> World {
    world_of(Dimension::Overworld)
}

fn cell(x: i32, y: i32, z: i32) -> IVec3 {
    IVec3::new(8 + x, FLOOR + 1 + y, 8 + z)
}

/// A hungry player, who doesn't heal.
fn player(at: DVec3) -> Agent {
    let mut a = Agent::new(at);
    a.set_mode(GameMode::Survival);
    a.vitals.hunger.food = 10.0;
    a.vitals.hunger.saturation = 0.0;
    a
}

fn play(a: &mut Agent, w: &mut World, e: &mut Entities, ticks: u32) {
    for _ in 0..ticks {
        simulation::tick_world(w, FEET);
        a.tick(w, e);
    }
}

fn run(a: &mut Agent, w: &mut World, e: &mut Entities, command: &str) {
    a.execute(Command::parse(command).unwrap(), w, e, &[]).unwrap();
}

fn ctx(players: Vec<Target>) -> Ctx {
    Ctx {
        spawn_light: SpawnLight::DAY,
        players,
        daylight: 1.0,
        raining: false,
        spawning: false,
        dimension: Dimension::Overworld,
    }
}

/// Mobs tick only near a player: one who is no target, out of the way.
fn watcher() -> Ctx {
    ctx(vec![Target::new(PlayerId::HOST, FEET + DVec3::new(12.0, 0.0, 12.0), false)])
}

fn live(w: &mut World, e: &mut Entities, ticks: u32) {
    let ctx = watcher();
    for _ in 0..ticks {
        simulation::tick_world(w, FEET);
        e.tick_minecarts(w, &[]);
        e.update(TICK_SECONDS, w, &ctx);
    }
}

fn holds(e: &Entities, item: Item) -> bool {
    e.items.iter().any(|i| i.stack.item == item)
}

/// Stone all round the cell at the floor, three high.
fn shaft(w: &mut World) {
    for y in 0..3 {
        for (x, z) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            w.set_block(cell(x, y, z), Block::STONE);
        }
    }
}

fn boots(enchantment: Enchantment) -> Stack {
    Stack {
        enchants: Enchants::NONE.with(enchantment, 1),
        ..Stack::new(Item::armor(ArmorPiece::Boots, ArmorMaterial::Diamond), 1)
    }
}

fn campfire(soul: bool, lit: bool) -> Block {
    (0..u16::MAX)
        .map(Block)
        .find(|b| utilities::campfire_of(*b).is_some_and(|c| c.soul == soul && c.lit == lit))
        .unwrap()
}

#[test]
fn sand_that_falls_on_a_player_smothers_it() {
    let (mut w, mut e) = (world(), Entities::new(1));
    shaft(&mut w);
    let mut a = player(FEET);
    w.set_block(cell(0, 6, 0), Block::SAND);
    w.set_block(cell(0, 8, 0), Block::SAND);
    play(&mut a, &mut w, &mut e, 40);
    assert_eq!((w.get_block(cell(0, 0, 0)), w.get_block(cell(0, 1, 0))), (Some(Block::SAND), Some(Block::SAND)));
    // `isInWall`: 1 damage, which the hurt cooldown lets through every ten
    // ticks.
    let hurt = a.vitals.health;
    assert!(hurt < 20.0 && hurt.fract() == 0.0, "{hurt}");
    play(&mut a, &mut w, &mut e, 20);
    assert_eq!(a.vitals.health, hurt - 2.0);
    // Digging the head free ends it, with the feet still in the sand.
    w.set_block(cell(0, 1, 0), Block::AIR);
    play(&mut a, &mut w, &mut e, 40);
    assert_eq!(a.vitals.health, hurt - 2.0);
    // Creative and Spectator don't smother; left alone, a player dies.
    w.set_block(cell(0, 1, 0), Block::SAND);
    for mode in [GameMode::Creative, GameMode::Spectator] {
        a.set_mode(mode);
        play(&mut a, &mut w, &mut e, 30);
        assert_eq!(a.vitals.health, hurt - 2.0, "{mode:?}");
    }
    a.set_mode(GameMode::Survival);
    a.player.pos = FEET;
    play(&mut a, &mut w, &mut e, 200);
    assert!(a.vitals.is_dead());
    assert_eq!(a.vitals.death.as_deref(), Some("suffocated in a wall"));
}

#[test]
fn nothing_ordinary_smothers_a_player() {
    let (mut w, mut e) = (world(), Entities::new(1));
    // A tunnel one block high, crawled through; then two high, in a cart
    // and in a boat.
    for x in -6..=6 {
        for z in -2..=2 {
            w.set_block(cell(x, 1, z), Block::STONE);
        }
    }
    let mut a = player(FEET);
    a.player.pose = voxelcraft::entity::model::PlayerPose::Swimming;
    play(&mut a, &mut w, &mut e, 5);
    run(&mut a, &mut w, &mut e, "move 1 0 30");
    play(&mut a, &mut w, &mut e, 40);
    assert_eq!(a.vitals.health, 20.0, "crawling at {}", a.player.pos);
    for x in -6..=6 {
        for z in -2..=2 {
            w.set_block(cell(x, 1, z), Block::AIR);
            w.set_block(cell(x, 2, z), Block::STONE);
        }
    }
    for kind in [CartKind::Rideable, CartKind::Boat { wood: 0, chest: false }] {
        let mut e = Entities::new(1);
        let mut a = player(FEET);
        a.id = PlayerId(3);
        let cart = e.spawn_cart(kind, FEET);
        e.cart_mut(cart).unwrap().rider = Some(a.id);
        a.player.vehicle = Some(cart);
        for _ in 0..40 {
            live(&mut w, &mut e, 1);
            a.tick(&mut w, &mut e);
        }
        assert_eq!(a.player.vehicle, Some(cart));
        assert_eq!(a.vitals.health, 20.0, "riding at {}", a.player.pos);
        a.stop_riding(&mut e);
        play(&mut a, &mut w, &mut e, 20);
        assert_eq!(a.vitals.health, 20.0, "off it at {}", a.player.pos);
    }
}

#[test]
fn a_trap_of_falling_sand_kills_the_mobs_in_it() {
    let (mut w, mut e) = (world(), Entities::new(1));
    shaft(&mut w);
    for kind in [MobKind::Cow, MobKind::Pig, MobKind::Husk] {
        for y in (0..2).rev() {
            w.set_block(cell(0, y, 0), Block::AIR);
        }
        e.spawn(kind, FEET);
        let full = e.mobs[0].health;
        live(&mut w, &mut e, 20);
        assert_eq!(e.mobs[0].health, full, "{kind:?} has room");
        w.set_block(cell(0, 6, 0), Block::GRAVEL);
        w.set_block(cell(0, 7, 0), Block::GRAVEL);
        live(&mut w, &mut e, 40 + 10 * full as u32);
        assert!(e.mobs.iter().all(|m| !m.alive()), "{kind:?}");
        e.mobs.clear();
        // `loot_table/entities`: a cow's beef and a pig's porkchop are at
        // least one, however it died.
        match kind {
            MobKind::Cow => assert!(holds(&e, Item::RAW_BEEF)),
            MobKind::Pig => assert!(holds(&e, Item::RAW_PORKCHOP)),
            _ => {}
        }
        e.items.clear();
    }
}

#[test]
fn no_mob_smothers_or_is_pricked_on_open_ground() {
    let mut w = world();
    for kind in MobKind::ALL {
        let mut e = Entities::new(5);
        e.spawn(kind, FEET + DVec3::Y * 0.01);
        for _ in 0..40 {
            for m in &e.mobs {
                let wide = m.shape().half_width * 2.0;
                assert!(
                    !voxelcraft::world::hazards::in_wall(&w, m.pos + DVec3::Y * m.shape().height * 0.85, wide),
                    "{kind:?}"
                );
            }
            live(&mut w, &mut e, 1);
        }
        // Fish dry out and the undead burn; a block hurts none of them. This
        // land's biome is a hot one, which melts a snow golem in 31 ticks.
        assert!(e.mobs.iter().all(|m| m.alive() || kind == MobKind::SnowGolem), "{kind:?}");
    }
}

#[test]
fn a_cactus_hurts_whatever_touches_it() {
    let (mut w, mut e) = (world(), Entities::new(1));
    w.set_block(cell(2, -1, 0), Block::SAND);
    w.set_block(cell(2, 0, 0), Block::CACTUS);
    // A player walks up to it: its side stops them a sixteenth inside its
    // cell (`SHAPE_COLLISION`), where it pricks.
    let mut a = player(DVec3::new(9.5, 101.0, 8.5));
    play(&mut a, &mut w, &mut e, 5);
    assert_eq!(a.vitals.health, 20.0, "beside it");
    a.player.pos.x = 9.75;
    play(&mut a, &mut w, &mut e, 1);
    assert_eq!(a.vitals.health, 19.0);
    play(&mut a, &mut w, &mut e, 20);
    assert_eq!(a.vitals.health, 17.0, "once every ten ticks");
    a.vitals.health = 1.0;
    play(&mut a, &mut w, &mut e, 10);
    assert_eq!(a.vitals.death.as_deref(), Some("was pricked to death"));
    // Mobs, of whatever kind: no list spares one.
    for kind in [MobKind::Cow, MobKind::Zombie, MobKind::IronGolem] {
        let half = 0.0625 + 0.001;
        e.spawn(kind, FEET);
        let wide = e.mobs[0].shape().half_width;
        e.mobs[0].pos = DVec3::new(10.0 + half - wide, 101.0, 8.5);
        let full = e.mobs[0].health;
        live(&mut w, &mut e, 1);
        assert_eq!(e.mobs[0].health, full - 1.0, "{kind:?}");
        e.mobs.clear();
    }
    // Items have 5 health and orbs too, with no cooldown between hits
    // (`ItemEntity.hurtServer`, `ExperienceOrb.hurtServer`).
    e.items.clear();
    e.orbs.clear();
    e.scatter(Stack::new(Item::DIAMOND, 3), DVec3::new(10.5, 102.3, 8.5));
    e.spawn_xp(DVec3::new(10.5, 102.3, 8.5), 1);
    e.items[0].vel = DVec3::ZERO;
    e.orbs[0].vel = DVec3::ZERO;
    live(&mut w, &mut e, 30);
    assert!(e.items.is_empty() && e.orbs.is_empty());
    // A boat or cart pushed against one breaks into its item. Both ask the
    // blocks they touch twice a tick (`AbstractBoat.tick`,
    // `AbstractMinecart.move` and `OldMinecartBehavior.tick`), so the 40 they
    // take, less 1 mended a tick, runs out on the third: 20, 39, 58.
    for kind in [CartKind::Boat { wood: 0, chest: false }, CartKind::Rideable] {
        // `EntityTypes`: a boat is 1.375 wide, a minecart 0.98.
        let wide = if kind.boat().is_some() { 1.375 } else { 0.98 };
        let cart = e.spawn_cart(kind, DVec3::new(10.06 - wide / 2.0, 101.0, 8.5));
        let mut broke = 0;
        for tick in 1..=20 {
            live(&mut w, &mut e, 1);
            if e.cart(cart).is_none() {
                broke = tick;
                break;
            }
        }
        assert_eq!(broke, 3, "{kind:?}");
    }
}

/// `LivingEntity.dismountVehicle` off a vehicle that is gone: riders sit
/// with their feet under it, and are stood up on the ground all the same.
#[test]
fn a_broken_boat_or_cart_leaves_its_rider_on_the_ground() {
    for kind in [CartKind::Boat { wood: 0, chest: false }, CartKind::Rideable] {
        for (rider, young) in
            [(None, false), (Some(MobKind::Husk), false), (Some(MobKind::Husk), true), (Some(MobKind::Pig), true)]
        {
            let (mut w, mut e) = (world(), Entities::new(1));
            w.set_block(cell(1, -1, 0), Block::SAND);
            w.set_block(cell(1, 0, 0), Block::CACTUS);
            let wide = if kind.boat().is_some() { 1.375 } else { 0.98 };
            let id = e.spawn_cart(kind, DVec3::new(9.05 - wide * 0.5, 101.0, 8.5));
            let mut a = player(FEET + DVec3::X * 9.0);
            match rider {
                None => {
                    e.cart_mut(id).unwrap().rider = Some(a.id);
                    a.player.vehicle = Some(id);
                }
                Some(kind) => {
                    e.spawn(kind, FEET);
                    (e.mobs[0].riding, e.mobs[0].baby) = (Some(id), young);
                }
            }
            let full = e.mobs.first().map_or(20.0, |m| m.health);
            for _ in 0..40 {
                live(&mut w, &mut e, 1);
                a.tick(&mut w, &mut e);
            }
            assert!(e.cart(id).is_none(), "the cactus breaks {kind:?}");
            let (feet, health) = match rider {
                None => (a.player.pos, a.vitals.health),
                Some(_) => (e.mobs[0].pos, e.mobs[0].health),
            };
            assert!(feet.y > FEET.y - 0.01, "{rider:?}, young {young}, off {kind:?}: {feet}");
            assert_eq!(health, full, "{rider:?}, young {young}, off {kind:?}: {feet}");
        }
    }
}

/// `AbstractMinecart.getDismountLocationForPassenger`: a player an
/// activator rail throws out of its cart lands in the tunnel, not a block
/// east in the rock beside it.
#[test]
fn a_cart_throws_its_rider_out_into_the_tunnel() {
    let (mut w, mut e) = (world(), Entities::new(1));
    for x in -2..=2 {
        for y in 0..=3 {
            for z in -4..=4 {
                if x != 0 || y > 1 {
                    w.set_block(cell(x, y, z), Block::STONE);
                }
            }
        }
    }
    let id = e.spawn_cart(CartKind::Rideable, FEET);
    let mut a = player(FEET);
    e.cart_mut(id).unwrap().rider = Some(a.id);
    a.player.vehicle = Some(id);
    play(&mut a, &mut w, &mut e, 5);
    assert_eq!(a.player.vehicle, Some(id));
    // What a powered activator rail does (`ejectPassengers`).
    e.cart_mut(id).unwrap().rider = None;
    play(&mut a, &mut w, &mut e, 40);
    assert_eq!(a.player.vehicle, None);
    assert!((a.player.pos.x - FEET.x).abs() < 0.3, "in the tunnel: {}", a.player.pos);
    assert_eq!(a.vitals.health, 20.0);
}

/// `LivingEntity.stopSleeping`: a villager gets up beside its bed, clear of
/// a ceiling two blocks over the floor, and its head isn't in it.
#[test]
fn a_villager_gets_up_beside_its_bed() {
    let (mut w, mut e) = (world(), Entities::new(1));
    for x in -3..=3 {
        for z in -3..=3 {
            w.set_block(cell(x, 2, z), Block::STONE);
        }
    }
    let bed = cell(0, 0, 0);
    w.set_block(bed, Block::colored_bed(DyeColor::Red, true));
    w.set_block(bed + IVec3::Z, Block::colored_bed(DyeColor::Red, false));
    e.spawn(MobKind::Villager, FEET + DVec3::X);
    e.mobs[0].villager.as_mut().unwrap().home = Some(bed);
    e.village_time = 0.6;
    live(&mut w, &mut e, 40);
    assert!(e.mobs[0].villager.as_ref().unwrap().sleeping);
    let lying = e.mobs[0].pos;
    assert!((lying - bed.as_dvec3()).abs().max_element() < 1.0, "{lying}");
    e.village_time = 0.25;
    while e.mobs[0].villager.as_ref().unwrap().sleeping {
        live(&mut w, &mut e, 1);
    }
    live(&mut w, &mut e, 2);
    let up = e.mobs[0].pos;
    live(&mut w, &mut e, 200);
    assert_eq!(e.mobs[0].health, 20.0, "at {}", e.mobs[0].pos);
    // The first of `bedSurroundStandUpOffsets`: beside the head half.
    assert!((up.x - lying.x).abs() > 0.9 && (up.z - lying.z).abs() < 0.1, "from {lying} to {up}");
    assert!((up.y - FEET.y).abs() < 0.01, "on the floor: {up}");
}

/// `EntityTypes.RABBIT` is 0.49 by 0.6 with its eyes at 0.59: they stay
/// under the ceiling its hops bump into.
#[test]
fn a_rabbit_hops_about_in_a_low_burrow() {
    let (mut w, mut e) = (world(), Entities::new(1));
    for x in -4..=4 {
        for z in -4..=4 {
            w.set_block(cell(x, 1, z), Block::STONE);
            if x.abs() == 4 || z.abs() == 4 {
                w.set_block(cell(x, 0, z), Block::STONE);
            }
        }
    }
    for x in -2..=2 {
        e.spawn(MobKind::Rabbit, FEET + DVec3::X * f64::from(x));
    }
    let mut hopped = false;
    for _ in 0..1200 {
        live(&mut w, &mut e, 1);
        hopped |= e.mobs.iter().any(|m| m.pos.y > FEET.y + 0.3);
    }
    assert!(hopped);
    assert_eq!(e.mobs.iter().map(|m| m.health).collect::<Vec<_>>(), [3.0; 5]);
}

/// `Entity.checkInsideBlocks` walks the whole move: a player too fast to end
/// a tick in a block still meets it.
#[test]
fn a_fast_player_meets_what_it_passes() {
    for (block, health) in [
        (Block::CACTUS, 19.0),
        (overworld_blocks::berry_bush(3), 19.0),
        (campfire(true, true), 18.0),
        (Block::DEAD_BUSH, 20.0),
    ] {
        let (mut w, mut e) = (world(), Entities::new(1));
        w.set_block(cell(2, -1, 0), Block::SAND);
        w.set_block(cell(2, 0, 0), block);
        // Along the block's side, 0.03 inside its cell, 1.8 blocks a tick,
        // over what a campfire has to bump into.
        let mut a = player(DVec3::new(9.65, 101.5, 7.73));
        a.player.vel.x = 36.0;
        play(&mut a, &mut w, &mut e, 1);
        assert!(a.player.pos.x > 11.3, "past the {}: {}", block.name(), a.player.pos);
        assert_eq!(a.vitals.health, health, "{}", block.name());
    }
}

/// `SweetBerryBushBlock.entityInside` holds the living as it holds players:
/// (0.8, 0.75, 0.8) of the next move, and the fall so far is forgotten.
#[test]
fn a_berry_bush_slows_mobs_and_breaks_their_fall() {
    let (mut w, mut e) = (world(), Entities::new(1));
    // How far a push carries each over the same grass, with a bush and without.
    let mut pushed = |bush: Block, kind: MobKind| {
        w.set_block(cell(0, 0, 0), bush);
        e.mobs.clear();
        e.spawn(kind, FEET);
        live(&mut w, &mut e, 2);
        e.mobs[0].pos = FEET;
        e.mobs[0].vel = DVec3::X * 4.0;
        live(&mut w, &mut e, 1);
        e.mobs[0].pos.x - FEET.x
    };
    for (kind, share) in [(MobKind::Cow, 0.8), (MobKind::Zombie, 0.8), (MobKind::Fox, 1.0)] {
        let (free, held) = (pushed(Block::AIR, kind), pushed(overworld_blocks::berry_bush(0), kind));
        assert!(free > 0.1, "{kind:?} moved {free}");
        assert!((held / free - share).abs() < 0.02, "{kind:?}: {held} of {free}");
    }
    // Ten blocks down onto a bush costs only its prick at most.
    for (bush, hurt) in [(Block::AIR, true), (overworld_blocks::berry_bush(0), false)] {
        w.set_block(cell(0, 0, 0), bush);
        e.mobs.clear();
        e.spawn(MobKind::Cow, FEET + DVec3::Y * 10.0);
        live(&mut w, &mut e, 60);
        assert!(e.mobs[0].on_ground);
        assert_eq!(e.mobs[0].health < 10.0, hurt, "{}", bush.name());
    }
}

#[test]
fn a_berry_bush_pricks_those_who_move_through_it() {
    let (mut w, mut e) = (world(), Entities::new(1));
    w.set_block(cell(0, -1, 0), Block::GRASS);
    w.set_block(cell(0, 0, 0), overworld_blocks::berry_bush(2));
    let mut a = player(FEET);
    play(&mut a, &mut w, &mut e, 30);
    assert_eq!(a.vitals.health, 20.0, "standing still");
    run(&mut a, &mut w, &mut e, "move 1 0 12");
    play(&mut a, &mut w, &mut e, 3);
    assert_eq!(a.vitals.health, 19.0, "moved to {}", a.player.pos);
    // A cow is pricked; foxes and bees live among them.
    for (kind, hurt) in [(MobKind::Cow, 1.0), (MobKind::Fox, 0.0), (MobKind::Bee, 0.0)] {
        e.spawn(kind, FEET);
        let full = e.mobs[0].health;
        for _ in 0..5 {
            e.mobs[0].vel.x = 1.0;
            live(&mut w, &mut e, 1);
        }
        assert_eq!(e.mobs[0].health, full - hurt, "{kind:?}");
        e.mobs.clear();
    }
    // A seedling has no thorns.
    w.set_block(cell(0, 0, 0), overworld_blocks::berry_bush(0));
    let mut a = player(FEET);
    run(&mut a, &mut w, &mut e, "move 1 0 12");
    play(&mut a, &mut w, &mut e, 3);
    assert_eq!(a.vitals.health, 20.0);
}

#[test]
fn magma_burns_feet_that_step_on_it() {
    let (mut w, mut e) = (world(), Entities::new(1));
    for x in -3..=3 {
        for z in -3..=3 {
            w.set_block(cell(x, -1, z), Block::MAGMA);
        }
    }
    let hurt = |setup: &dyn Fn(&mut Agent), command: Option<&str>, w: &mut World| {
        let mut e = Entities::new(1);
        let mut a = player(FEET);
        setup(&mut a);
        if let Some(command) = command {
            run(&mut a, w, &mut e, command);
        }
        play(&mut a, w, &mut e, 15);
        20.0 - a.vitals.health
    };
    assert_eq!(hurt(&|_| {}, None, &mut w), 2.0);
    assert_eq!(hurt(&|_| {}, Some("move 0 0 20 sneak"), &mut w), 0.0, "stepping carefully");
    assert_eq!(hurt(&|a| a.inventory.armor[3] = Some(boots(Enchantment::FrostWalker)), None, &mut w), 0.0);
    assert_eq!(hurt(&|a| _ = a.vitals.apply_effect(Effect::FireResistance, 0, 600), None, &mut w), 0.0);
    // Armor lessens it (`hot_floor` isn't in `#bypasses_armor`).
    assert!(hurt(&|a| a.inventory.armor[3] = Some(boots(Enchantment::Unbreaking)), None, &mut w) < 2.0);
    // It reaches two tenths up (`getOnPosLegacy`): through a carpet, not
    // through four layers of snow.
    for (cover, high, burnt) in
        [(Block::carpet(DyeColor::White), 0.0625, 2.0), (overworld_blocks::snow_layer(4), 0.375, 0.0)]
    {
        w.set_block(cell(0, 0, 0), cover);
        assert_eq!(hurt(&|a| a.player.pos.y += high, None, &mut w), burnt, "{}", cover.name());
        w.set_block(cell(0, 0, 0), Block::AIR);
    }
    // Mobs: all but the fire-proof ones.
    for (kind, burns) in
        [(MobKind::Cow, true), (MobKind::Creeper, true), (MobKind::Strider, false), (MobKind::Blaze, false)]
    {
        e.spawn(kind, FEET);
        let full = e.mobs[0].health;
        live(&mut w, &mut e, 12);
        assert_eq!(e.mobs[0].health < full, burns, "{kind:?}");
        e.mobs.clear();
    }
    // `getOnPosLegacy` asks the block that holds the body up: one with its
    // middle over the edge of the last magma block still stands on it.
    for x in 1..=3 {
        for z in -3..=3 {
            w.set_block(cell(x, -1, z), Block::AIR);
        }
    }
    let edge = FEET + DVec3::X * 0.7;
    let mut a = player(edge);
    play(&mut a, &mut w, &mut e, 5);
    assert!(a.player.on_ground && a.player.pos.x == edge.x);
    assert_eq!(a.vitals.health, 19.0, "on the edge");
    e.spawn(MobKind::Creeper, edge);
    e.mobs[0].fuse = 0.0;
    live(&mut w, &mut e, 5);
    assert_eq!(e.mobs[0].health, 19.0, "on the edge: {}", e.mobs[0].pos);
    e.mobs.clear();
    e.spawn(MobKind::Cow, FEET);
    e.mobs[0].effects.add(Effect::FireResistance, 0, 600);
    live(&mut w, &mut e, 12);
    assert_eq!(e.mobs[0].health, 10.0, "Fire Resistance refuses `#is_fire`");
}

#[test]
fn a_campfire_burns_players_and_mobs_alike() {
    for (soul, lit, damage) in [(false, true, 1.0), (true, true, 2.0), (false, false, 0.0)] {
        let (mut w, mut e) = (world(), Entities::new(1));
        w.set_block(cell(0, 0, 0), campfire(soul, lit));
        let at = FEET + DVec3::Y * 0.4375;
        let mut a = player(at);
        play(&mut a, &mut w, &mut e, 2);
        assert_eq!(a.vitals.health, 20.0 - damage, "soul {soul}, lit {lit}");
        e.spawn(MobKind::Sheep, at);
        live(&mut w, &mut e, 2);
        assert_eq!(e.mobs[0].health, 8.0 - damage, "soul {soul}, lit {lit}");
        // `#ignites_armor_stands`: a lit one sets a stand on fire first.
        e.decor.push(decor::Decor::dispensed_stand(cell(0, 0, 0), 0.0));
        live(&mut w, &mut e, 3);
        assert_eq!(e.decor[0].fire > 0, lit);
    }
}

#[test]
fn frost_walker_boots_stand_on_the_ice_they_make() {
    let (mut w, mut e) = (world(), Entities::new(1));
    w.set_block(cell(0, -1, 0), frosted_ice::frosted_ice(0));
    let mut a = player(FEET + DVec3::Y);
    play(&mut a, &mut w, &mut e, 15);
    assert!((a.player.pos.y - 101.0).abs() < 1e-3 && a.player.on_ground, "{}", a.player.pos);
}

#[test]
fn whoever_falls_out_of_the_world_dies() {
    // A Survival player with a totem, and a Creative one: `out_of_world`
    // bypasses both.
    for mode in [GameMode::Survival, GameMode::Creative, GameMode::Spectator] {
        let (mut w, mut e) = (world(), Entities::new(1));
        let mut a = player(DVec3::new(8.5, -60.0, 8.5));
        a.set_mode(mode);
        a.inventory.offhand = Some(Stack::new(Item::TOTEM_OF_UNDYING, 1));
        a.inventory.slots[4] = Some(Stack::new(Item::DIAMOND, 7));
        // A spectator flies: it goes down there by itself.
        if mode == GameMode::Spectator {
            a.player.pos.y = -127.9;
            play(&mut a, &mut w, &mut e, 5);
            assert_eq!(a.vitals.health, 20.0);
            a.player.pos.y = -128.1;
            play(&mut a, &mut w, &mut e, 60);
            assert_eq!(a.vitals.death.as_deref(), Some("fell out of the world"));
            continue;
        }
        // Nothing holds it up at the bottom of the world any more.
        play(&mut a, &mut w, &mut e, 40);
        assert!((-128.0..-64.0).contains(&a.player.pos.y), "{}", a.player.pos);
        assert_eq!(a.vitals.health, 20.0, "64 blocks of void before it hurts");
        let mut hits = Vec::new();
        for _ in 0..200 {
            let before = a.vitals.health;
            play(&mut a, &mut w, &mut e, 1);
            if a.vitals.health < before {
                assert!(a.player.pos.y < -128.0);
                hits.push(before - a.vitals.health);
            }
        }
        assert_eq!(hits, [4.0; 5], "{mode:?}");
        assert_eq!(a.vitals.death.as_deref(), Some("fell out of the world"));
        // What it carried falls after it and is gone.
        if mode == GameMode::Survival {
            assert!(!e.items.is_empty());
        }
        live(&mut w, &mut e, 2);
        assert!(e.items.is_empty());
    }
}

#[test]
fn the_void_starts_under_each_dimensions_own_floor() {
    for (dimension, bottom) in [(Dimension::Overworld, -64.0), (Dimension::Nether, 0.0), (Dimension::End, 0.0)] {
        let mut w = world_of(dimension);
        let mut e = Entities::new(1);
        let hurt = |y: f64, w: &mut World, e: &mut Entities| {
            let mut a = player(DVec3::new(8.5, y, 8.5));
            play(&mut a, w, e, 1);
            20.0 - a.vitals.health
        };
        assert_eq!(hurt(bottom - 63.5, &mut w, &mut e), 0.0, "{dimension:?}");
        assert_eq!(hurt(bottom - 64.1, &mut w, &mut e), 4.0, "{dimension:?}");
    }
}

#[test]
fn everything_loose_under_the_world_is_gone() {
    let (mut w, mut e) = (world(), Entities::new(1));
    let deep = DVec3::new(8.5, -132.0, 8.5);
    e.scatter(Stack::new(Item::NETHERITE_INGOT, 1), deep);
    e.spawn_xp(deep, 5);
    e.spawn_cart(CartKind::Chest, deep);
    e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, deep);
    e.throw_pearl(PlayerId(9), deep, DVec3::NEG_Y, DVec3::ZERO);
    let mut stand = decor::Decor::dispensed_stand(IVec3::new(8, 101, 8), 0.0);
    stand.pos = deep;
    e.decor.push(stand);
    // A pet and a mount die there, whatever keeps them from despawning.
    e.spawn(MobKind::Wolf, deep);
    e.spawn(MobKind::Horse, deep);
    let full: Vec<f32> = e.mobs.iter().map(|m| m.health).collect();
    live(&mut w, &mut e, 1);
    let left: Vec<_> = e.items.iter().map(|i| (i.stack.item.name(), i.pos)).collect();
    assert!(left.is_empty() && e.orbs.is_empty(), "{left:?}, {} orbs", e.orbs.len());
    assert_eq!((e.minecarts.len(), e.decor.len(), e.pearls.len()), (0, 0, 0));
    for (m, full) in e.mobs.iter().zip(full) {
        assert_eq!(m.health, full - 4.0, "{:?}", m.kind);
    }
    live(&mut w, &mut e, 90);
    assert!(e.mobs.iter().all(|m| !m.alive()));
    assert!(e.items.is_empty(), "their loot goes too");
}

#[test]
fn a_hole_in_the_worlds_floor_lets_things_through() {
    let (mut w, mut e) = (world(), Entities::new(1));
    w.set_block(IVec3::new(8, -64, 8), Block::BEDROCK);
    let mut a = player(DVec3::new(8.5, -62.0, 8.5));
    play(&mut a, &mut w, &mut e, 20);
    assert_eq!(a.player.pos.y, -63.0, "bedrock holds");
    e.spawn(MobKind::Cow, DVec3::new(8.5, -63.0, 8.5));
    // Creative breaks it, and both fall.
    a.set_mode(GameMode::Creative);
    w.set_block(IVec3::new(8, -64, 8), Block::AIR);
    play(&mut a, &mut w, &mut e, 200);
    assert!(a.vitals.is_dead());
    live(&mut w, &mut e, 200);
    assert!(e.mobs.iter().all(|m| !m.alive()));
    // The block under the world is still bedrock to everybody who asks for
    // it by name (commands, saves, structure searches).
    assert_eq!(w.get_block(IVec3::new(8, -70, 8)), Some(Block::BEDROCK));
}

#[test]
fn sand_and_water_leave_the_world_by_its_open_bottom() {
    let (mut w, mut e) = (world(), Entities::new(1));
    let water = IVec3::new(4, -64, 4);
    w.set_block(water, Block::WATER);
    w.set_block(IVec3::new(8, -60, 8), Block::SAND);
    live(&mut w, &mut e, 30);
    assert_eq!(w.get_block(IVec3::new(8, -64, 8)), Some(Block::AIR), "it doesn't land on nothing");
    assert_ne!(w.falling_to_string(), "v1", "still falling");
    // `FallingBlockEntity.tick`: outside the world for 100 ticks, it's gone.
    live(&mut w, &mut e, 120);
    assert_eq!(w.falling_to_string(), "v1");
    // Water that can fall doesn't spread (`FlowingFluid.spread`).
    assert_eq!(w.get_block(water), Some(Block::WATER));
    for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
        assert_eq!(w.get_block(water + d), Some(Block::AIR));
    }
}

#[test]
fn a_fall_after_a_teleport_counts_from_where_it_ended() {
    let (mut w, mut e) = (world(), Entities::new(1));
    let landed = |a: &mut Agent, w: &mut World, e: &mut Entities| {
        let before = a.vitals.health;
        play(a, w, e, 60);
        assert!(a.player.on_ground);
        before - a.vitals.health
    };
    // `/tp` four blocks up: one more than is safe. Its first tick counts.
    let mut a = player(FEET);
    play(&mut a, &mut w, &mut e, 5);
    run(&mut a, &mut w, &mut e, "tp 8.5 105 8.5");
    assert_eq!(landed(&mut a, &mut w, &mut e), 1.0);
    // Falling already, `/tp` keeps what was fallen (`fallDistance`).
    let falling = |w: &mut World, e: &mut Entities| {
        let mut a = player(FEET + DVec3::Y * 20.0);
        for _ in 0..100 {
            play(&mut a, w, e, 1);
            if a.player.pos.y < 111.0 {
                return a;
            }
        }
        panic!("it hangs in the air");
    };
    let mut a = falling(&mut w, &mut e);
    let so_far = a.vitals.fall_distance(a.player.pos.y);
    assert!(so_far > 10.0);
    run(&mut a, &mut w, &mut e, "tp 8.5 102 8.5");
    assert_eq!(landed(&mut a, &mut w, &mut e), (so_far + 1.0 - 3.0).floor() as f32);
    // A pearl forgets it (`resetFallDistance`): 5 for the pearl, 1 for the
    // four blocks under where it landed.
    let mut a = falling(&mut w, &mut e);
    assert!(a.pearl_teleport(FEET + DVec3::Y * 4.0, &mut e));
    assert_eq!(a.vitals.health, 15.0);
    assert_eq!(landed(&mut a, &mut w, &mut e), 1.0);
}

#[test]
fn a_crowd_squeezes_a_player_too() {
    // `LivingEntity.pushEntities`: 6 `cramming` one tick in four with more
    // than `max_entity_cramming - 1` bodies in the box.
    let w = world();
    let mut a = player(FEET);
    for (crowd, crammed) in [(23, false), (24, true)] {
        let mut e = Entities::new(3);
        e.max_entity_cramming = 24;
        for _ in 0..crowd {
            e.spawn(MobKind::Cow, FEET);
        }
        let mut target = Target::new(PlayerId(4), FEET, false);
        target.alive = true;
        let ctx = ctx(vec![target]);
        let mut hit = false;
        for _ in 0..40 {
            // They push each other apart; a pen holds them together.
            for m in &mut e.mobs {
                (m.pos, m.vel) = (FEET, DVec3::ZERO);
                m.health = 1000.0;
            }
            hit |= e
                .update(TICK_SECONDS, &w, &ctx)
                .iter()
                .any(|ev| matches!(ev, EntityEvent::PlayerCrammed { player } if *player == PlayerId(4)));
        }
        assert_eq!(hit, crammed, "{crowd} cows");
    }
    let mut e = Entities::new(3);
    a.vitals.health = 5.0;
    a.hurt(6.0, simulation::damage::Cause::CRAMMING, DVec3::ZERO, &mut e);
    assert_eq!(a.vitals.death.as_deref(), Some("was squished too much"));
}

#[test]
fn every_level_of_lava_survives_a_save() {
    let dir = std::env::temp_dir().join(format!("voxelcraft-hazards-lava-{}", std::process::id()));
    let mut w = world();
    let at = |level: i32| cell(level, 0, 5);
    // Each level in its own cell, walled off so it stays as it is.
    for level in 0..=8 {
        for d in [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z] {
            w.set_block(at(level) + d, Block::STONE);
        }
    }
    for level in 1..=7 {
        w.set_block(at(level), Block::flowing_lava(level as u8));
    }
    let storage = Storage::new(&dir);
    {
        let _lock = storage.lock().unwrap();
        storage.save(&LevelInfo { seed: 1, player: None, props: Default::default() }, &w.modified_chunks()).unwrap();
        let chunks = storage.load_chunks().unwrap();
        let chunk = &chunks[&IVec3::new(0, FLOOR >> 5, 0)];
        for level in 1..=7 {
            let p = at(level);
            let b = chunk.get(p.x as usize, (p.y & 31) as usize, p.z as usize);
            assert_eq!((b, b.fluid_level()), (Block::flowing_lava(level as u8), Some(level as u8)));
        }
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Sits `a` on the first mob, a tame mount.
fn mount(a: &mut Agent, e: &mut Entities) {
    let m = &mut e.mobs[0];
    let s = m.mount.as_mut().unwrap();
    (s.tame, s.rider) = (true, Some(a.id));
    a.player.vehicle = Some(voxelcraft::entity::mounts::MOB_VEHICLE | m.uid);
}

/// `LivingEntity.rideTick` ends with `resetFallDistance`.
#[test]
fn a_fall_ends_in_the_saddle_and_getting_off_is_none() {
    let (mut w, mut e) = (world(), Entities::new(1));
    e.spawn(MobKind::Horse, FEET);
    e.ensure_mob_ids();
    // Onto a horse out of a deep fall: nothing hurts.
    let mut a = player(FEET + DVec3::Y * 25.0);
    while a.player.pos.y > FEET.y + 4.0 {
        play(&mut a, &mut w, &mut e, 1);
    }
    assert!(a.vitals.fall_distance(a.player.pos.y) > 15.0);
    mount(&mut a, &mut e);
    play(&mut a, &mut w, &mut e, 5);
    assert!(a.player.vehicle.is_some(), "health {}", a.vitals.health);
    assert_eq!((a.vitals.health, a.vitals.fall_distance(a.player.pos.y)), (20.0, 0.0));

    // Off it again onto a field: no tick of it falls onto the crops.
    for x in -4..=4 {
        for z in -4..=4 {
            w.set_block(cell(x, -1, z), Block::FARMLAND);
        }
    }
    let field = |w: &World| {
        let cells = (-4..=4).flat_map(|x| (-4..=4).map(move |z| cell(x, -1, z)));
        cells.filter(|&c| w.get_block(c) != Some(Block::DIRT)).count()
    };
    for _ in 0..40 {
        // The world stands still: dry farmland turns to dirt by itself.
        mount(&mut a, &mut e);
        (0..2).for_each(|_| a.tick(&mut w, &mut e));
        let seat = a.player.pos.y;
        a.hold(voxelcraft::player::MoveInput { descend: true, ..Default::default() }, false, false);
        a.tick(&mut w, &mut e);
        assert!(a.player.vehicle.is_none() && a.player.pos.y < seat - 0.5, "{seat} to {}", a.player.pos);
        a.hold(Default::default(), false, false);
        (0..2).for_each(|_| a.tick(&mut w, &mut e));
        assert_eq!(field(&w), 81, "trampled by someone who got off");
    }
}

/// The same in a boat or a cart, got into with the use key on the way down.
#[test]
fn a_boat_or_cart_below_catches_a_fall() {
    for kind in [CartKind::Boat { wood: 0, chest: false }, CartKind::Rideable] {
        let (mut w, mut e) = (world(), Entities::new(1));
        let id = e.spawn_cart(kind, FEET);
        let mut a = player(FEET + DVec3::Y * 25.0);
        a.player.pitch = -std::f32::consts::FRAC_PI_2;
        while a.player.pos.y > FEET.y + 3.0 {
            play(&mut a, &mut w, &mut e, 1);
        }
        assert!(a.vitals.fall_distance(a.player.pos.y) > 20.0);
        run(&mut a, &mut w, &mut e, "place");
        assert_eq!(a.player.vehicle, Some(id), "{kind:?}");
        play(&mut a, &mut w, &mut e, 5);
        a.hold(voxelcraft::player::MoveInput { descend: true, ..Default::default() }, false, false);
        play(&mut a, &mut w, &mut e, 10);
        assert_eq!((a.player.vehicle, a.vitals.health), (None, 20.0), "{kind:?}");
    }
}

/// `ItemEntity.hurtServer`: `getItem().canBeHurtBy(source)`.
#[test]
fn a_stack_that_resists_it_lies_in_a_cactus_unhurt() {
    let (mut w, mut e) = (world(), Entities::new(1));
    w.set_block(cell(2, -1, 0), Block::SAND);
    w.set_block(cell(2, 0, 0), Block::CACTUS);
    for (text, left) in [
        ("diamond", false),
        ("diamond[damage_resistant={types:\"minecraft:cactus\"}]", true),
        ("diamond[damage_resistant={types:\"#minecraft:is_fire\"}]", false),
    ] {
        let stack = voxelcraft::agent::item_argument::parse(text).unwrap();
        e.items.clear();
        e.scatter(stack, DVec3::new(10.5, 102.3, 8.5));
        e.items[0].vel = DVec3::ZERO;
        live(&mut w, &mut e, 40);
        assert_eq!(!e.items.is_empty(), left, "{text}");
    }
}

/// `Blocks.BED`'s `fallDistanceReduction(0.5F)`: `Block.fallOn` hands on
/// half the fall. A bed throws the player up again, and that fall is short.
#[test]
fn a_bed_halves_a_fall() {
    for (below, hurt) in [(Block::STONE, 13.0), (Block::colored_bed(DyeColor::Red, true), 5.0)] {
        let (mut w, mut e) = (world(), Entities::new(1));
        w.set_block(cell(0, 0, 0), below);
        let mut a = player(FEET + DVec3::Y * (16.0 + if below == Block::STONE { 1.0 } else { 0.5625 }));
        play(&mut a, &mut w, &mut e, 200);
        assert!(a.player.on_ground, "{below:?}: {}", a.player.pos);
        assert_eq!(20.0 - a.vitals.health, hurt, "{below:?}");
    }
}
