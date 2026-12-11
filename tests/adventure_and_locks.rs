//! v1.1 Track 5: Adventure mode's `can_place_on` and `can_break`, and the
//! block entities' names and locks, through the shared player paths every
//! adapter (desktop, controller, LAN guest, CLI agent) runs on, with the
//! components given by `/give` (`ItemArgument`).
use glam::{DVec3, IVec3};
use std::sync::Arc;
use voxelcraft::{
    agent::{Agent, Command, item_argument},
    entity::{Entities, PlayerId},
    inventory::{Stack, StackName},
    item::Item,
    rules::GameMode,
    session::{
        PlayerSession,
        interact::{UseContext, Used},
    },
    world::{World, block::Block, chunk::ChunkData, terrain::Generator},
};

/// The block the player looks at, level with the eye, along +x.
const WALL: IVec3 = IVec3::new(7, 146, 4);

fn scene(mode: GameMode, held: Option<Stack>) -> (World, PlayerSession, Entities) {
    let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
    world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    world.set_block(IVec3::new(4, 144, 4), Block::STONE);
    world.set_block(WALL, Block::STONE);
    world.set_tile_drops(true);
    let mut session = PlayerSession::new(PlayerId(6), DVec3::new(4.5, 145., 4.5));
    session.player.on_ground = true;
    session.set_mode(mode);
    session.inventory.slots[0] = held;
    (world, session, Entities::new(7))
}

fn give(arg: &str) -> Stack {
    item_argument::parse(arg).unwrap()
}

fn use_held(s: &mut PlayerSession, w: &mut World, e: &mut Entities) -> Option<Used> {
    s.use_held(0, w, e, &UseContext { sneaking: false, others: &[], spare_block: false }).ok().flatten().map(|u| u.used)
}

#[test]
fn adventure_places_only_on_what_can_place_on_names() {
    let dirt = Stack { count: 4, ..give(r#"dirt[can_place_on={blocks:"stone"}]"#) };
    let (mut w, mut s, mut e) = scene(GameMode::Adventure, Some(dirt));
    assert!(matches!(use_held(&mut s, &mut w, &mut e), Some(Used::Placed(_))));
    assert_eq!(w.get_block(WALL - IVec3::X), Some(Block::DIRT));
    // Now the clicked block is the dirt just placed, which isn't named.
    assert!(use_held(&mut s, &mut w, &mut e).is_none());
    assert_eq!(w.get_block(WALL - IVec3::X * 2), Some(Block::AIR));
    // Without the component, Adventure places nothing.
    let (mut w, mut s, mut e) = scene(GameMode::Adventure, Some(Stack::new(Block::DIRT, 4)));
    assert!(use_held(&mut s, &mut w, &mut e).is_none());
    assert_eq!(w.get_block(WALL - IVec3::X), Some(Block::AIR));
    // The CLI goes through the same rule.
    let mut cli = Agent::new(DVec3::new(4.5, 145., 4.5));
    (cli.session.player.yaw, cli.session.player.pitch) = (s.player.yaw, s.player.pitch);
    cli.execute(Command::Mode(GameMode::Adventure), &mut w, &mut e, &[]).unwrap();
    assert!(
        cli.execute(Command::parse(r#"give dirt[can_place_on={blocks:"stone"}] 2"#).unwrap(), &mut w, &mut e, &[])
            .is_ok()
    );
    assert!(cli.session.inventory.slots.iter().flatten().any(|s| s.extra.is_some_and(|x| x.can_place_on.is_some())));
}

#[test]
fn adventure_breaks_only_what_can_break_names() {
    let pick = give(r#"wooden_pickaxe[can_break={blocks:["stone","cobblestone"]}]"#);
    let (mut w, mut s, mut e) = scene(GameMode::Adventure, Some(pick));
    let rules = Default::default();
    let mut broken = false;
    for _ in 0..200 {
        if matches!(s.tick_mining(0, &mut w, &mut e, &rules), Ok(voxelcraft::session::mining::Outcome::Broken { .. })) {
            broken = true;
            break;
        }
    }
    assert!(broken && w.get_block(WALL) == Some(Block::AIR));
    // Dirt isn't named: the same pickaxe can't start on it.
    let (mut w, mut s, mut e) = scene(GameMode::Adventure, Some(pick));
    w.set_block(WALL, Block::DIRT);
    assert!(s.tick_mining(0, &mut w, &mut e, &rules).is_err());
    assert_eq!(w.get_block(WALL), Some(Block::DIRT));
    // An empty hand never breaks in Adventure.
    let (mut w, mut s, mut e) = scene(GameMode::Adventure, None);
    assert!(s.tick_mining(0, &mut w, &mut e, &rules).is_err());
    // Survival needs no component.
    let (mut w, mut s, mut e) = scene(GameMode::Survival, None);
    assert!(s.tick_mining(0, &mut w, &mut e, &rules).is_ok());
}

#[test]
fn adventure_buckets_and_items_follow_can_place_on() {
    let water = give(r#"water_bucket[can_place_on={blocks:"stone"}]"#);
    let (mut w, mut s, mut e) = scene(GameMode::Adventure, Some(water));
    assert!(use_held(&mut s, &mut w, &mut e).is_some());
    assert_eq!(w.get_block(WALL - IVec3::X), Some(Block::WATER));
    let (mut w, mut s, mut e) = scene(GameMode::Adventure, Some(Stack::new(Item::WATER_BUCKET, 1)));
    assert!(use_held(&mut s, &mut w, &mut e).is_none());
    assert_eq!(w.get_block(WALL - IVec3::X), Some(Block::AIR));
}

/// v1.10 Track 6 (ENV-01b): lily pads and frogspawn are Java's
/// `PlaceOnFluidBlockItem`, placed by `use` through `BlockItem.useOn`
/// without `ItemStack.useOn`'s `can_place_on` check, so an Adventure player
/// places them on water with no component; other blocks still need one.
#[test]
fn adventure_lily_pads_and_frogspawn_skip_can_place_on() {
    use voxelcraft::world::{frog_blocks::FROGSPAWN, overworld_blocks::LILY_PAD};
    let pond = IVec3::new(5, 144, 4);
    for block in [LILY_PAD, FROGSPAWN] {
        let (mut w, mut s, mut e) = scene(GameMode::Adventure, Some(Stack::new(block, 2)));
        w.set_block(pond, Block::WATER);
        // The pond's floor, for the crosshair (`use_held` acts on a block
        // under it; the lily pad then goes on the water the eye meets).
        w.set_block(pond - IVec3::Y, Block::STONE);
        let d = (pond.as_dvec3() + DVec3::new(0.5, 0.1, 0.5) - s.player.eye()).normalize();
        (s.player.yaw, s.player.pitch) = (d.z.atan2(d.x) as f32, d.y.asin() as f32);
        let target = s.block_target(&w);
        let used = s
            .use_held(0, &mut w, &mut e, &UseContext { sneaking: false, others: &[], spare_block: false })
            .map(|u| u.map(|u| u.used));
        assert!(matches!(used, Ok(Some(Used::Placed(_)))), "{block:?} aimed at {target:?}: {used:?}");
        assert_eq!(w.get_block(pond + IVec3::Y), Some(block));
    }
    // A block that isn't one still needs `can_place_on` on the water.
    let (mut w, mut s, mut e) = scene(GameMode::Adventure, Some(Stack::new(Block::DIRT, 2)));
    w.set_block(pond, Block::WATER);
    w.set_block(pond - IVec3::Y, Block::STONE);
    let d = (pond.as_dvec3() + DVec3::new(0.5, 0.1, 0.5) - s.player.eye()).normalize();
    (s.player.yaw, s.player.pitch) = (d.z.atan2(d.x) as f32, d.y.asin() as f32);
    assert!(use_held(&mut s, &mut w, &mut e).is_none());
}

/// v1.10 Track 6 (ENV-01b): `can_place_on` and `can_break` test a block's
/// state and its block entity's NBT, and take block tags, as Java's
/// `BlockPredicate.matches(BlockInWorld)` does.
#[test]
fn adventure_predicates_test_state_and_block_entity_nbt() {
    let pick = give(r#"wooden_pickaxe[can_break={blocks:"stone"}]"#);
    let (w, s, _) = scene(GameMode::Adventure, Some(pick));
    assert!(s.may_break_block_at(&w, WALL, s.inventory.slots[0]));
    let snowy = give(r#"wooden_pickaxe[can_break={blocks:"stone",state:{snowy:"true"}}]"#);
    assert!(!s.may_break_block_at(&w, WALL, Some(snowy)), "stone has no snowy property");
    let tagged = give(r##"dirt[can_place_on={blocks:"#minecraft:base_stone_overworld"}]"##);
    assert!(s.may_use_item_on_at(Some(tagged), &w, WALL));
    let named = give(r#"dirt[can_place_on={blocks:"stone",nbt:{CustomName:"x"}}]"#);
    assert!(!s.may_use_item_on_at(Some(named), &w, WALL), "stone has no block entity");
}

/// v1.1 review: a grounded rocket launch is `ItemStack.useOn`, so an
/// Adventure player launches only from a block its `can_place_on` names.
#[test]
fn adventure_rockets_launch_only_from_can_place_on_blocks() {
    let rocket = give("firework_rocket");
    let (mut w, mut s, mut e) = scene(GameMode::Adventure, Some(rocket));
    assert_eq!(use_held(&mut s, &mut w, &mut e), None);
    let rocket = give(r#"firework_rocket[can_place_on={blocks:"stone"}]"#);
    let (mut w, mut s, mut e) = scene(GameMode::Adventure, Some(rocket));
    assert!(matches!(use_held(&mut s, &mut w, &mut e), Some(Used::RocketLaunched { .. })));
}

#[test]
fn locked_containers_refuse_the_wrong_hand_on_every_path() {
    let chest = give(r#"chest[custom_name="Vault",lock={items:"stick",components:{"minecraft:custom_name":"Key"}}]"#);
    let (mut w, mut s, mut e) = scene(GameMode::Survival, Some(chest));
    // Placing applies the item's name and lock.
    assert!(matches!(use_held(&mut s, &mut w, &mut e), Some(Used::Placed(_))));
    let cell = WALL - IVec3::X;
    assert!(voxelcraft::world::chest::is_chest(w.get_block(cell).unwrap()));
    assert_eq!(w.custom_name(cell), Some("Vault"));
    // Bare hands: locked, with `block.chest.locked` at the chest.
    w.lock_sounds.clear();
    assert_eq!(use_held(&mut s, &mut w, &mut e), Some(Used::Locked { cell }));
    assert_eq!(w.lock_sounds, [cell.as_dvec3() + DVec3::splat(0.5)]);
    // The key opens it.
    s.inventory.slots[0] = Some(Stack { name: StackName::new("Key").unwrap(), ..Stack::new(Item::STICK, 1) });
    assert!(matches!(use_held(&mut s, &mut w, &mut e), Some(Used::Screen { .. })));
    // The CLI's chest command honours the lock too.
    w.chest_mut(cell).unwrap().slots[0] = Some(Stack::new(Item::DIAMOND, 1));
    let mut cli = Agent::new(DVec3::new(4.5, 145., 4.5));
    (cli.session.player.yaw, cli.session.player.pitch) = (s.player.yaw, s.player.pitch);
    assert!(cli.execute(Command::parse("chest take 0").unwrap(), &mut w, &mut e, &[]).is_err());
    cli.session.inventory.slots[0] = s.inventory.slots[0];
    assert!(cli.execute(Command::parse("chest take 0").unwrap(), &mut w, &mut e, &[]).is_ok());
}
