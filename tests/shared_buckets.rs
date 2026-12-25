//! Fluid actions use the same device-free entry point as the desktop/controller client.
//! Reference: Java 26.3 BucketItem/ItemUtils; provenance in fixtures/java/26.3/README.md.
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use glam::{DVec3, IVec3};
use voxelcraft::{
    agent::{Agent, Command, Event},
    entity::{Entities, MobKind, flags::Flag},
    inventory::{Inventory, Stack},
    item::Item,
    rules::GameMode,
    survival_items::bucket::{self, Effect, Use},
    world::{
        World,
        block::{Block, Facing},
        chunk::ChunkData,
        composter, overworld_blocks, redstone_blocks,
        terrain::{Dimension, Generator},
    },
};

#[path = "shared_buckets/components.rs"]
mod components;

const HIT: IVec3 = IVec3::new(5, 102, 5);
const POUR: IVec3 = IVec3::new(5, 102, 4);

fn load(dimension: Dimension, saved: rustc_hash::FxHashMap<IVec3, Arc<ChunkData>>) -> World {
    let mut world = World::new_headless(Arc::new(Generator::for_dimension(1, dimension)), saved, 1);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !world.is_loaded(HIT) {
        world.update(DVec3::new(5.5, 101., 2.5));
        assert!(Instant::now() < deadline, "fixture chunk didn't load");
        std::thread::yield_now();
    }
    world
}

fn scene(dimension: Dimension) -> (World, Agent, Entities) {
    let saved = [(IVec3::new(0, 3, 0), Arc::new(ChunkData::Uniform(Block::AIR)))].into_iter().collect();
    let mut world = load(dimension, saved);
    world.set_block(HIT, Block::STONE);
    let mut agent = Agent::new(DVec3::new(5.5, 101., 2.5));
    agent.player.yaw = std::f32::consts::FRAC_PI_2;
    (world, agent, Entities::new(1))
}

fn direct(world: &mut World, agent: &mut Agent, entities: &mut Entities) -> Option<Effect> {
    bucket::use_bucket(
        &agent.session.player,
        &mut agent.session.inventory,
        agent.selected,
        agent.session.mode,
        world,
        entities,
        6.,
    )
}

/// The ordering step the desktop/controller client runs after its entity interactions.
fn desktop_order(world: &mut World, agent: &mut Agent, entities: &mut Entities, sneaking: bool) -> Use {
    bucket::use_held(
        &agent.session.player,
        &mut agent.session.inventory,
        agent.selected,
        agent.session.mode,
        sneaking,
        world,
        entities,
        6.,
    )
}

#[test]
fn cli_pours_water_and_lava_with_the_same_result_as_the_shared_client_action() {
    for mode in [GameMode::Survival, GameMode::Creative] {
        for (held, fluid) in [(Item::WATER_BUCKET, Block::WATER), (Item::LAVA_BUCKET, Block::LAVA)] {
            let (mut w, mut a, mut e) = scene(Dimension::Overworld);
            a.set_mode(mode);
            a.inventory.slots[0] = Some(Stack::new(held, 1));
            assert_eq!(direct(&mut w, &mut a, &mut e), Some(Effect::Poured { at: POUR, fluid }));
            let inventory = a.inventory.serialize();
            let (mut cli_world, mut cli, mut cli_entities) = scene(Dimension::Overworld);
            cli.set_mode(mode);
            cli.inventory.slots[0] = Some(Stack::new(held, 1));
            cli.execute(Command::Place, &mut cli_world, &mut cli_entities, &[]).unwrap();
            assert_eq!(cli_world.get_block(POUR), Some(fluid));
            assert_eq!(cli.inventory.serialize(), inventory);
            assert_eq!(cli.events, [Event::Bucket(Effect::Poured { at: POUR, fluid })]);
            assert_eq!(cli.inventory.get(0).unwrap().item, if mode.is_creative() { held } else { Item::BUCKET });
        }
    }
}

#[test]
fn fluid_and_inventory_survive_reload_after_pouring_then_pickup() {
    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    agent.inventory.slots[0] = Some(Stack::new(Item::WATER_BUCKET, 1));
    agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
    let saved = world.modified_chunks().into_iter().collect();
    let mut restored_world = load(Dimension::Overworld, saved);
    agent.inventory = Inventory::deserialize(&agent.inventory.serialize()).unwrap();
    agent.execute(Command::Place, &mut restored_world, &mut entities, &[]).unwrap();
    assert_eq!(restored_world.get_block(POUR), Some(Block::AIR));
    assert_eq!(agent.inventory.get(0), Some(Stack::new(Item::WATER_BUCKET, 1)));
}

#[test]
fn stacked_empty_buckets_drop_overflow_without_losing_the_remaining_bucket() {
    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    world.set_block(HIT, Block::WATER);
    agent.inventory.slots.fill(Some(Stack::new(Item::DIAMOND, 64)));
    agent.inventory.slots[0] = Some(Stack::new(Item::BUCKET, 2));
    agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
    assert_eq!(world.get_block(HIT), Some(Block::AIR));
    assert_eq!(agent.inventory.get(0), Some(Stack::new(Item::BUCKET, 1)));
    assert_eq!(entities.items.len(), 1);
    assert_eq!(entities.items[0].stack, Stack::new(Item::WATER_BUCKET, 1));
}

#[test]
fn bottles_leave_the_source_and_creative_filling_does_not_duplicate_results() {
    for mode in [GameMode::Survival, GameMode::Creative] {
        let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
        world.set_block(HIT, Block::WATER);
        agent.set_mode(mode);
        agent.inventory.slots[0] = Some(Stack::new(Item::GLASS_BOTTLE, 2));
        agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
        assert_eq!(world.get_block(HIT), Some(Block::WATER));
        assert_eq!(agent.inventory.get(0).unwrap().count, if mode.is_creative() { 2 } else { 1 });
        if mode.is_creative() {
            let before = agent.inventory.serialize();
            agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
            assert_eq!(agent.inventory.serialize(), before);
        }
    }
}

#[test]
fn water_evaporates_in_the_nether_but_lava_pours() {
    let (mut world, mut agent, mut entities) = scene(Dimension::Nether);
    agent.inventory.slots[0] = Some(Stack::new(Item::WATER_BUCKET, 1));
    assert_eq!(direct(&mut world, &mut agent, &mut entities), Some(Effect::Evaporated { at: POUR }));
    assert_eq!(world.get_block(POUR), Some(Block::AIR));
    assert_eq!(agent.inventory.get(0), Some(Stack::new(Item::BUCKET, 1)));
    agent.inventory.slots[0] = Some(Stack::new(Item::LAVA_BUCKET, 1));
    agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
    assert_eq!(world.get_block(POUR), Some(Block::LAVA));
}

#[test]
fn misses_out_of_reach_and_spectator_actions_leave_inventory_and_world_unchanged() {
    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    agent.inventory.slots[0] = Some(Stack::new(Item::WATER_BUCKET, 1));
    for mode in [GameMode::Survival, GameMode::Spectator] {
        agent.set_mode(mode);
        if mode == GameMode::Survival {
            agent.player.yaw = -std::f32::consts::FRAC_PI_2;
        } else {
            agent.player.yaw = std::f32::consts::FRAC_PI_2;
        }
        let before = agent.inventory.serialize();
        assert!(agent.execute(Command::Place, &mut world, &mut entities, &[]).is_err());
        assert_eq!(agent.inventory.serialize(), before);
        assert_eq!(world.get_block(POUR), Some(Block::AIR));
    }
    agent.set_mode(GameMode::Survival);
    assert!(
        bucket::use_bucket(
            &agent.session.player,
            &mut agent.session.inventory,
            0,
            GameMode::Survival,
            &mut world,
            &mut entities,
            1.
        )
        .is_none()
    );
    assert_eq!(world.get_block(POUR), Some(Block::AIR));
}

#[test]
fn creature_capture_still_precedes_pouring_and_preserves_saved_payload() {
    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    entities.spawn(MobKind::Cod, DVec3::new(5.5, 102.5, 4.));
    let cod = &mut entities.mobs[0];
    cod.health = 1.5125;
    cod.flags.set(Flag::NoAi, true);
    cod.flags.set(Flag::Silent, true);
    cod.flags.set(Flag::Glowing, true);
    cod.flags.set(Flag::CustomNameVisible, true);
    cod.tags.add("old_cod");
    agent.inventory.slots[0] = Some(Stack::new(Item::WATER_BUCKET, 1));
    agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
    assert!(entities.mobs.is_empty());
    assert_eq!(agent.inventory.get(0).unwrap().item, Item::COD_BUCKET);
    assert_eq!(world.get_block(POUR), Some(Block::AIR));
    agent.inventory = Inventory::deserialize(&agent.inventory.serialize()).unwrap();
    agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
    assert_eq!(entities.mobs.len(), 1);
    let cod = &entities.mobs[0];
    assert_eq!(cod.health, 1.5125);
    assert!(cod.came_from_bucket() && !cod.persistent);
    assert!(cod.no_ai() && cod.silent() && cod.glowing());
    assert!(!cod.flags.has(Flag::CustomNameVisible) && cod.tags.is_empty());
    assert_eq!(world.get_block(POUR), Some(Block::WATER));
    assert_eq!(agent.inventory.get(0).unwrap().item, Item::BUCKET);
}

#[test]
fn command_bucket_payloads_survive_inventory_saves_and_only_apply_bucket_keys() {
    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    let stack = voxelcraft::agent::item_argument::parse(
        "tadpole_bucket[custom_name={text:'Leaf',color:'green'},custom_data={Silent:false},\
         bucket_entity_data={Age:-137,AgeLocked:true,Health:2.375,NoAI:true,Silent:true,\
         PersistenceRequired:true,Tags:['skip'],CustomNameVisible:true,PortalCooldown:67}]",
    )
    .unwrap();
    agent.inventory.slots[0] = Some(stack);
    agent.inventory = Inventory::deserialize(&agent.inventory.serialize()).unwrap();
    assert_eq!(direct(&mut world, &mut agent, &mut entities), Some(Effect::Released { at: POUR, bucket: stack.item }));
    let m = &entities.mobs[0];
    assert_eq!(m.kind, MobKind::Tadpole);
    assert_eq!(m.name, stack.name);
    assert_eq!(m.health, 2.375);
    assert!(m.no_ai() && m.silent() && m.came_from_bucket() && m.persistent);
    assert_eq!(m.portal_cooldown, 0);
    assert!(!m.flags.has(Flag::CustomNameVisible) && m.tags.is_empty());
    let t = m.frog.as_ref().unwrap();
    assert_eq!((t.age, t.age_locked), (-137, true));
}

#[test]
fn a_full_age_tadpole_bucket_releases_a_frog_before_the_next_tick() {
    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    let stack = voxelcraft::agent::item_argument::parse(
        "tadpole_bucket[custom_name='Lily',bucket_entity_data={Age:24000,AgeLocked:true,Health:2.0,\
         NoAI:true,Silent:true,NoGravity:true,Invulnerable:true,Glowing:true}]",
    )
    .unwrap();
    agent.inventory.slots[0] = Some(stack);
    assert_eq!(direct(&mut world, &mut agent, &mut entities), Some(Effect::Released { at: POUR, bucket: stack.item }));
    let frog = &entities.mobs[0];
    assert_eq!(frog.kind, MobKind::Frog);
    assert_eq!(frog.health, frog.max_health());
    assert_eq!(frog.name, stack.name);
    assert!(frog.no_ai() && frog.no_gravity() && frog.silent() && frog.persistent);
    assert!(frog.flags.has(Flag::Invulnerable) && !frog.glowing() && !frog.came_from_bucket());
}

#[test]
fn cli_empty_buckets_still_milk_cows() {
    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    world.set_block(HIT, Block::AIR);
    agent.player.pitch = -0.2;
    entities.spawn(MobKind::Cow, DVec3::new(5.5, 101., 4.));
    agent.inventory.slots[0] = Some(Stack::new(Item::BUCKET, 1));
    agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
    assert_eq!(agent.inventory.get(0).unwrap().item, Item::MILK_BUCKET);
}

/// A lever on the near face of the stone, at the pour cell.
fn lever_on_target(world: &mut World) -> Block {
    let mount = 1 + Facing::ALL.iter().position(|f| -f.offset() == IVec3::Z).unwrap() as u8;
    let lever = redstone_blocks::lever(mount, false);
    assert!(world.set_block(POUR, lever));
    lever
}

#[test]
fn block_use_precedes_buckets_and_bottles_in_the_shared_order_and_on_the_cli() {
    for held in [Item::BUCKET, Item::WATER_BUCKET, Item::LAVA_BUCKET, Item::GLASS_BOTTLE, Item::COD_BUCKET] {
        let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
        let lever = lever_on_target(&mut world);
        agent.inventory.slots[0] = Some(Stack::new(held, 1));
        assert_eq!(desktop_order(&mut world, &mut agent, &mut entities, false), Use::Block(POUR), "{held:?}");
        assert_eq!(world.get_block(POUR), Some(lever));
        agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
        assert_ne!(world.get_block(POUR), Some(lever), "{held:?} should flip the lever");
        assert_eq!(agent.inventory.get(0), Some(Stack::new(held, 1)));
        assert!(entities.mobs.is_empty());
        assert!(agent.events.iter().all(|e| !matches!(e, Event::Bucket(_))));
    }
}

#[test]
fn sneaking_skips_block_use_and_only_a_full_composter_claims_a_bucket() {
    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    lever_on_target(&mut world);
    agent.inventory.slots[0] = Some(Stack::new(Item::WATER_BUCKET, 1));
    let face = POUR - IVec3::Z;
    assert_eq!(
        desktop_order(&mut world, &mut agent, &mut entities, true),
        Use::Item(Some(Effect::Poured { at: face, fluid: Block::WATER }))
    );

    for level in [3, 8] {
        let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
        world.set_block(HIT, composter::state(level));
        agent.inventory.slots[0] = Some(Stack::new(Item::WATER_BUCKET, 1));
        let order = desktop_order(&mut world, &mut agent, &mut entities, false);
        if level == 8 {
            assert_eq!(order, Use::Block(HIT));
            agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
            assert_eq!(world.get_block(HIT).and_then(composter::level), Some(0), "a full composter empties first");
            assert_eq!(world.drops.len() + entities.items.len(), 1);
            assert_eq!(agent.inventory.get(0), Some(Stack::new(Item::WATER_BUCKET, 1)));
        } else {
            assert_eq!(order, Use::Item(Some(Effect::Poured { at: POUR, fluid: Block::WATER })));
        }
    }
}

#[test]
fn cli_buckets_and_bottles_mount_carts_before_their_own_use() {
    for held in [Item::BUCKET, Item::WATER_BUCKET, Item::LAVA_BUCKET, Item::GLASS_BOTTLE] {
        let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
        let kind = voxelcraft::entity::minecart::CartKind::from_item(Item::MINECART).unwrap();
        let cart = entities.spawn_cart(kind, DVec3::new(5.5, 102.2, 4.5));
        agent.inventory.slots[0] = Some(Stack::new(held, 1));
        agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
        assert_eq!(agent.player.vehicle, Some(cart), "{held:?}");
        assert_eq!(world.get_block(POUR), Some(Block::AIR));
        assert_eq!(agent.inventory.get(0), Some(Stack::new(held, 1)));
    }
}

#[test]
fn cli_tropical_fish_bucket_feeds_an_axolotl_instead_of_releasing_the_fish() {
    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    // Level with the eye in front of the stone; entities are not ticked here.
    entities.spawn(MobKind::Axolotl, DVec3::new(5.5, 102.3, 4.));
    agent.inventory.slots[0] = Some(Stack::new(Item::TROPICAL_FISH_BUCKET, 1));
    agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
    assert_eq!(entities.mobs.len(), 1, "no tropical fish was released");
    assert_eq!(agent.inventory.get(0).unwrap().item, Item::WATER_BUCKET);
    assert!(agent.events.iter().all(|e| !matches!(e, Event::Bucket(_))));
}

#[test]
fn adventure_fails_fluid_buckets_but_fills_bottles_and_captures_creatures() {
    for held in [Item::WATER_BUCKET, Item::LAVA_BUCKET, Item::COD_BUCKET] {
        let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
        agent.set_mode(GameMode::Adventure);
        agent.inventory.slots[0] = Some(Stack::new(held, 1));
        assert_eq!(direct(&mut world, &mut agent, &mut entities), None);
        assert!(agent.execute(Command::Place, &mut world, &mut entities, &[]).is_err());
        assert_eq!(world.get_block(POUR), Some(Block::AIR));
        assert!(entities.mobs.is_empty());
        assert_eq!(agent.inventory.get(0), Some(Stack::new(held, 1)));
    }
    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    world.set_block(HIT, Block::WATER);
    agent.set_mode(GameMode::Adventure);
    agent.inventory.slots[0] = Some(Stack::new(Item::BUCKET, 1));
    assert!(agent.execute(Command::Place, &mut world, &mut entities, &[]).is_err());
    assert_eq!(world.get_block(HIT), Some(Block::WATER));
    assert_eq!(agent.inventory.get(0), Some(Stack::new(Item::BUCKET, 1)));
    agent.inventory.slots[0] = Some(Stack::new(Item::GLASS_BOTTLE, 1));
    agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
    assert_eq!(agent.inventory.get(0).unwrap().item, Item::potion(voxelcraft::potion::Potion::WATER));

    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    agent.set_mode(GameMode::Adventure);
    entities.spawn(MobKind::Cod, DVec3::new(5.5, 102.5, 4.));
    agent.inventory.slots[0] = Some(Stack::new(Item::WATER_BUCKET, 1));
    agent.execute(Command::Place, &mut world, &mut entities, &[]).unwrap();
    assert_eq!(agent.inventory.get(0).unwrap().item, Item::COD_BUCKET);
}

#[test]
fn buckets_pour_on_the_hit_face_of_targeted_grass_and_ferns() {
    for plant in [Block::TALL_GRASS, Block::FERN] {
        for (held, fluid) in [(Item::WATER_BUCKET, Block::WATER), (Item::LAVA_BUCKET, Block::LAVA)] {
            let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
            world.set_block(HIT - IVec3::Y, Block::DIRT);
            world.set_block(HIT, plant);
            agent.inventory.slots[0] = Some(Stack::new(held, 1));
            assert_eq!(direct(&mut world, &mut agent, &mut entities), Some(Effect::Poured { at: POUR, fluid }));
            assert_eq!(world.get_block(HIT), Some(plant), "the targeted plant stays");
            assert_eq!(world.get_block(POUR), Some(fluid));
        }
    }
}

#[test]
fn emptying_into_a_plant_cell_destroys_it_with_its_drops() {
    for (plant, fluid) in
        [(Block::DANDELION, Block::WATER), (Block::FERN, Block::LAVA), (Block::TALL_GRASS, Block::WATER)]
    {
        let (mut world, _, _) = scene(Dimension::Overworld);
        world.set_block(POUR - IVec3::Y, Block::DIRT);
        world.set_block(POUR, plant);
        world.drops.clear();
        assert_eq!(
            bucket::empty_contents(&mut world, HIT, -IVec3::Z, fluid, false),
            Some(Effect::Poured { at: POUR, fluid })
        );
        assert_eq!(world.get_block(POUR), Some(fluid));
        assert!(world.drops.iter().all(|(at, _)| *at == POUR));
        if plant == Block::DANDELION {
            assert_eq!(world.drops, [(POUR, Stack::new(Item::from_block(Block::DANDELION), 1))]);
        }
    }
}

#[test]
fn water_fills_water_holding_plants_in_place_but_lava_and_sneaking_use_the_face() {
    let seagrass = overworld_blocks::SEAGRASS;
    let setup = || {
        let (mut world, agent, entities) = scene(Dimension::Overworld);
        world.set_block(HIT - IVec3::Y, Block::STONE);
        world.set_block(HIT, seagrass);
        (world, agent, entities)
    };
    // Java targets the LiquidBlockContainer itself; seagrass already holds water, so the bucket just empties.
    let (mut world, mut agent, mut entities) = setup();
    agent.inventory.slots[0] = Some(Stack::new(Item::WATER_BUCKET, 1));
    assert_eq!(direct(&mut world, &mut agent, &mut entities), Some(Effect::Poured { at: HIT, fluid: Block::WATER }));
    assert_eq!(world.get_block(HIT), Some(seagrass));
    assert_eq!(world.get_block(POUR), Some(Block::AIR));
    assert_eq!(agent.inventory.get(0), Some(Stack::new(Item::BUCKET, 1)));

    let (mut world, mut agent, mut entities) = setup();
    agent.inventory.slots[0] = Some(Stack::new(Item::COD_BUCKET, 1));
    assert_eq!(
        direct(&mut world, &mut agent, &mut entities),
        Some(Effect::Released { at: HIT, bucket: Item::COD_BUCKET })
    );
    assert_eq!(world.get_block(HIT), Some(seagrass));
    assert_eq!(entities.mobs.len(), 1);
    assert_eq!(entities.mobs[0].pos.floor().as_ivec3(), HIT);

    let (mut world, mut agent, mut entities) = setup();
    agent.inventory.slots[0] = Some(Stack::new(Item::LAVA_BUCKET, 1));
    assert_eq!(direct(&mut world, &mut agent, &mut entities), Some(Effect::Poured { at: POUR, fluid: Block::LAVA }));
    assert_eq!(world.get_block(HIT), Some(seagrass));

    let (mut world, mut agent, mut entities) = setup();
    agent.player.sneaking = true;
    agent.inventory.slots[0] = Some(Stack::new(Item::WATER_BUCKET, 1));
    assert_eq!(direct(&mut world, &mut agent, &mut entities), Some(Effect::Poured { at: POUR, fluid: Block::WATER }));
    assert_eq!(world.get_block(POUR), Some(Block::WATER));
}

#[test]
fn poured_fluids_waterlog_rails_and_destroy_fragile_redstone_with_their_loot() {
    for block in
        [Block::RAIL, redstone_blocks::WIRE, redstone_blocks::lever(0, false), redstone_blocks::button(0, false, false)]
    {
        for fluid in [Block::WATER, Block::LAVA] {
            let (mut w, _, _) = scene(Dimension::Overworld);
            w.set_block(POUR - IVec3::Y, Block::STONE);
            w.set_block(POUR, block);
            w.drops.clear();
            let expected = block.drop().unwrap();
            assert_eq!(
                bucket::empty_contents(&mut w, HIT, IVec3::NEG_Z, fluid, false),
                Some(Effect::Poured { at: POUR, fluid })
            );
            // Rails are waterloggable (`BaseRailBlock`): water fills them in
            // place (`LiquidBlockContainer.placeLiquid`); lava breaks them.
            if block == Block::RAIL && fluid == Block::WATER {
                assert_eq!(w.get_block(POUR), Some(Block::RAIL.with_water(true)));
                assert!(w.drops.is_empty());
                continue;
            }
            assert_eq!(w.get_block(POUR), Some(fluid));
            assert_eq!(w.drops.iter().map(|(_, s)| (s.item, s.count)).collect::<Vec<_>>(), vec![(expected, 1)]);
        }
    }
    assert!(!Block::COBWEB.fluid_replaceable());
    assert!(!redstone_blocks::IRON_TRAPDOOR.fluid_replaceable());
    // v1.14 leftovers: a pressure plate has no collision but `isSolid`
    // (`forceSolidOn`), so it keeps its cell.
    for fluid in [Block::WATER, Block::LAVA] {
        let (mut w, _, _) = scene(Dimension::Overworld);
        w.set_block(POUR - IVec3::Y, Block::STONE);
        w.set_block(POUR, redstone_blocks::WOOD_PLATE);
        assert_eq!(bucket::empty_contents(&mut w, HIT, IVec3::NEG_Z, fluid, false), None);
        assert_eq!(w.get_block(POUR), Some(redstone_blocks::WOOD_PLATE));
    }
}

/// Java's `MobBucketItem.playEmptySound` plays `BUCKET_EMPTY_FISH` when the
/// water stays; where it evaporates `BucketItem.emptyContents` plays only the
/// extinguish sound, so the effect stays `Evaporated`.
#[test]
fn releasing_a_fish_reports_the_fish_sound_but_evaporation_does_not() {
    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    agent.inventory.slots[0] = Some(Stack::new(Item::COD_BUCKET, 1));
    assert_eq!(
        direct(&mut world, &mut agent, &mut entities),
        Some(Effect::Released { at: POUR, bucket: Item::COD_BUCKET })
    );
    assert_eq!(agent.inventory.get(0).unwrap().item, Item::BUCKET);
    let (mut world, mut agent, mut entities) = scene(Dimension::Nether);
    agent.inventory.slots[0] = Some(Stack::new(Item::COD_BUCKET, 1));
    assert_eq!(direct(&mut world, &mut agent, &mut entities), Some(Effect::Evaporated { at: POUR }));
}

/// v1.0 second gap round R15: `Level.mayInteract` (`BucketItem.use`,
/// `BottleItem.use`): a block past the world border refuses buckets and
/// bottles; the block just inside takes them.
#[test]
fn buckets_and_bottles_refuse_blocks_outside_the_world_border() {
    // The border's east edge is x = 29,999,984 (`WorldBorder.Settings.DEFAULT`).
    for (x, inside) in [(29_999_983, true), (29_999_984, false)] {
        let hit = IVec3::new(x, 102, 5);
        let pour = hit - IVec3::Z;
        let eye_at = DVec3::new(f64::from(x) + 0.5, 101., 2.5);
        let saved =
            [(IVec3::new(x.div_euclid(16), 3, 0), Arc::new(ChunkData::Uniform(Block::AIR)))].into_iter().collect();
        let mut world = World::new_headless(Arc::new(Generator::for_dimension(1, Dimension::Overworld)), saved, 1);
        let deadline = Instant::now() + Duration::from_secs(20);
        while !world.is_loaded(hit) {
            world.update(eye_at);
            assert!(Instant::now() < deadline, "border chunk didn't load");
            std::thread::yield_now();
        }
        world.set_block(hit, Block::STONE);
        let mut agent = Agent::new(eye_at);
        agent.player.yaw = std::f32::consts::FRAC_PI_2;
        let mut entities = Entities::new(1);
        agent.inventory.slots[0] = Some(Stack::new(Item::WATER_BUCKET, 1));
        let poured = direct(&mut world, &mut agent, &mut entities);
        assert_eq!(poured.is_some(), inside, "pour at x = {x}");
        assert_eq!(world.get_block(pour) == Some(Block::WATER), inside, "x = {x}");
        // A source to pick up and to fill a bottle from.
        world.set_block(pour, Block::WATER);
        for held in [Item::BUCKET, Item::GLASS_BOTTLE] {
            agent.inventory.slots[0] = Some(Stack::new(held, 1));
            assert_eq!(direct(&mut world, &mut agent, &mut entities).is_some(), inside, "{held:?} at x = {x}");
            world.set_block(pour, Block::WATER);
        }
    }
}

/// v1.0 second gap round R15: a rider's use click reaches the held bucket
/// even on a vehicle with a store (Java's ridden `mobInteract` passes); the
/// store opens from the inventory key (`Entities::ridden_store`).
/// v1.0 R15b (ENV-01b): riders use blocks as Java's do (`startUseItem`'s
/// `useItemOn` has no vehicle check): a chest opens from a minecart seat.
/// Steering a boat with a movement key down (`isHandsBusy`) refuses every
/// use, attack and new break; a still boat's rider opens the chest too.
#[test]
fn riders_use_blocks_unless_their_hands_steer_a_boat() {
    use voxelcraft::{
        entity::PlayerId,
        entity::minecart::CartKind,
        player::MoveInput,
        session::interact::{UseContext, Used},
    };
    let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    world.set_block(HIT, Block::CHEST);
    let cart = entities.spawn_cart(CartKind::Rideable, DVec3::new(5.5, 101.0, 2.5));
    agent.player.vehicle = Some(cart);
    let used = agent.use_held(0, &mut world, &mut entities, &ctx);
    assert!(
        matches!(used, Ok(Some(ref u)) if matches!(u.used, Used::Screen { cell: HIT, .. })),
        "{:?}",
        used.map(|u| u.map(|u| u.used))
    );

    let boat = entities.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::new(5.5, 101.0, 2.5));
    agent.player.vehicle = Some(boat);
    entities.minecarts.iter_mut().find(|c| c.id == boat).unwrap().rider = Some(agent.session.id);
    let still = MoveInput::default();
    let paddling = MoveInput { forward: 1.0, ..MoveInput::default() };
    assert!(!entities.hands_busy(agent.session.id, &still));
    assert!(entities.hands_busy(agent.session.id, &paddling));
    assert!(!entities.hands_busy(PlayerId(99), &paddling), "not this player's boat");
    agent.player.hands_busy = true;
    assert_eq!(
        agent.use_held(0, &mut world, &mut entities, &ctx).map(|u| u.map(|u| u.used)),
        Err("hands are busy steering")
    );
    assert!(agent.session.attack(0, &world, &mut entities, false).is_err());
    agent.player.hands_busy = false;
    let used = agent.use_held(0, &mut world, &mut entities, &ctx);
    assert!(matches!(used, Ok(Some(ref u)) if matches!(u.used, Used::Screen { cell: HIT, .. })));
}

#[test]
fn riders_of_a_chest_vehicle_use_buckets() {
    use voxelcraft::{
        entity::minecart::CartKind,
        session::interact::{UseContext, Used},
    };
    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    let id = entities.spawn_cart(CartKind::Chest, DVec3::new(5.5, 100.0, 2.5));
    agent.player.vehicle = Some(id);
    assert_eq!(entities.ridden_store(agent.player.vehicle), Some(id));
    agent.inventory.slots[0] = Some(Stack::new(Item::WATER_BUCKET, 1));
    let used =
        agent.use_held(0, &mut world, &mut entities, &UseContext { sneaking: false, others: &[], spare_block: false });
    assert!(
        matches!(used, Ok(Some(ref u)) if matches!(u.used, Used::Bucket(Effect::Poured { .. }))),
        "{:?}",
        used.map(|u| u.map(|u| u.used))
    );
    assert_eq!(world.get_block(POUR), Some(Block::WATER));
}

/// R15c (ENV-01b): a rider uses entities from its seat, as Java's
/// `startUseItem` has no vehicle check: shears in hand, the sheep under
/// the crosshair is sheared.
#[test]
fn riders_use_entities_from_their_seat() {
    use voxelcraft::{
        entity::{MobKind, minecart::CartKind},
        session::interact::{UseContext, Used},
    };
    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    let cart = entities.spawn_cart(CartKind::Rideable, DVec3::new(5.5, 101.0, 2.5));
    agent.player.vehicle = Some(cart);
    entities.spawn(MobKind::Sheep, DVec3::new(5.5, 101.6, 3.9));
    agent.inventory.slots[0] = Some(Stack::new(Item::SHEARS, 1));
    let used =
        agent.use_held(0, &mut world, &mut entities, &UseContext { sneaking: false, others: &[], spare_block: false });
    assert!(
        matches!(used, Ok(Some(ref u)) if matches!(u.used, Used::Sheep { sheared: true })),
        "{:?}",
        used.map(|u| u.map(|u| u.used))
    );
}

/// R15d (ENV-01b): a rider boards another vehicle from its seat, as Java's
/// `startRiding` stops riding the old one first: the cart lets go (its
/// `entity_dismount`) and the player rides the horse under the crosshair.
#[test]
fn riders_switch_vehicles_from_their_seat() {
    use voxelcraft::{
        entity::{MobKind, minecart::CartKind},
        session::interact::{UseContext, Used},
    };
    let (mut world, mut agent, mut entities) = scene(Dimension::Overworld);
    let id = agent.session.id;
    let cart = entities.spawn_cart(CartKind::Rideable, DVec3::new(5.5, 101.0, 2.5));
    entities.cart_mut(cart).unwrap().rider = Some(id);
    agent.player.vehicle = Some(cart);
    entities.spawn(MobKind::Horse, DVec3::new(5.5, 101.6, 3.9));
    let used =
        agent.use_held(0, &mut world, &mut entities, &UseContext { sneaking: false, others: &[], spare_block: false });
    let Ok(Some(used)) = used else { panic!("{:?}", used.map(|u| u.map(|u| u.used))) };
    let Used::Mounted(horse) = used.used else { panic!("{:?}", used.used) };
    assert_eq!(agent.player.vehicle, Some(horse));
    assert_eq!(entities.mount_for_player(id), Some(horse));
    assert_eq!(entities.cart(cart).unwrap().rider, None, "the cart let go");
}
