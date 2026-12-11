//! v1.4 Track 1: the shared session paths count Java's statistics, each
//! once, for every adapter (they all go through these calls).
use glam::{DVec3, IVec3};
use std::sync::Arc;
use voxelcraft::{
    agent::{Agent, Command},
    entity::{Ctx, Entities, MobKind, PlayerId, Target as MobTarget},
    inventory::Stack,
    item::{Item, Tier, ToolKind},
    rules::GameRules,
    session::{
        PlayerSession,
        interact::UseContext,
        mining::Outcome,
        stats::{Custom, Stats, Type, registry},
    },
    simulation::lighting::SpawnLight,
    world::{
        World,
        block::Block,
        chunk::ChunkData,
        terrain::{Dimension, Generator},
    },
};

const WALL: IVec3 = IVec3::new(7, 146, 4);

fn scene() -> (World, PlayerSession, Entities) {
    let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
    world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    world.set_block(IVec3::new(4, 144, 4), Block::STONE);
    world.set_block(WALL, Block::STONE);
    let mut session = PlayerSession::new(PlayerId(6), DVec3::new(4.5, 145., 4.5));
    session.player.on_ground = true;
    (world, session, Entities::new(7))
}

fn item(stats: &Stats, of: Type, id: &str) -> u32 {
    let i = registry().items.iter().position(|e| e.0 == id).unwrap();
    stats.counted(of, i as u16)
}

fn block(stats: &Stats, id: &str) -> u32 {
    let i = registry().blocks.iter().position(|e| e.0 == id).unwrap();
    stats.counted(Type::Mined, i as u16)
}

fn use_held(s: &mut PlayerSession, w: &mut World, e: &mut Entities) {
    s.use_held(0, w, e, &UseContext { sneaking: false, others: &[], spare_block: false }).unwrap();
}

#[test]
fn mining_counts_the_block_and_the_tool_once() {
    let (mut w, mut s, mut e) = scene();
    s.inventory.slots[0] = Some(Stack::new(Item::tool(ToolKind::Pickaxe, Tier::Iron), 1));
    let rules = GameRules::default();
    while matches!(s.tick_mining(0, &mut w, &mut e, &rules).unwrap(), Outcome::Hit { .. }) {}
    assert_eq!(w.get_block(WALL), Some(Block::AIR));
    assert_eq!((block(&s.stats, "stone"), item(&s.stats, Type::Used, "iron_pickaxe")), (1, 1));
}

#[test]
fn uses_count_what_java_counts() {
    let (mut w, mut s, mut e) = scene();
    s.inventory.slots[0] = Some(Stack::new(Item::from_block(Block::DIRT), 2));
    use_held(&mut s, &mut w, &mut e);
    assert_eq!(item(&s.stats, Type::Used, "dirt"), 1);

    // A container opened counts as itself, not as a use of the held item.
    let (mut w, mut s, mut e) = scene();
    s.inventory.slots[0] = Some(Stack::new(Item::from_block(Block::DIRT), 2));
    for (b, stat) in [
        (Block::CHEST, Custom::OpenChest),
        (Block::CRAFTING_TABLE, Custom::InteractWithCraftingTable),
        (Block::BARREL, Custom::OpenBarrel),
    ] {
        w.set_block(WALL, b);
        use_held(&mut s, &mut w, &mut e);
        assert_eq!(s.stats.get(stat), 1, "{stat:?}");
    }
    assert_eq!(item(&s.stats, Type::Used, "dirt"), 0);
}

#[test]
fn a_kill_is_the_players_once() {
    let (w, mut s, mut e) = scene();
    s.inventory.slots[0] = Some(Stack::new(Item::tool(ToolKind::Sword, Tier::Diamond), 1));
    e.spawn(MobKind::Zombie, DVec3::new(6.0, 145.0, 4.5));
    e.mobs[0].health = 1.0;
    s.player.pitch = -0.2;
    s.attack(0, &w, &mut e, false).unwrap();
    let ctx = Ctx {
        spawn_light: SpawnLight::NIGHT,
        players: vec![MobTarget::new(s.id, s.player.pos, true)],
        daylight: 0.0,
        spawning: false,
        raining: false,
        dimension: Dimension::Overworld,
    };
    for _ in 0..3 {
        e.update(0.05, &w, &ctx);
        s.settle_deeds(&mut e);
        s.tick_progress(&w, &e);
    }
    let zombie = registry().mob(MobKind::Zombie).unwrap();
    assert_eq!((s.stats.counted(Type::Killed, zombie), s.stats.get(Custom::MobKills)), (1, 1));
    assert_eq!(item(&s.stats, Type::Used, "diamond_sword"), 1);
    assert!(s.stats.get(Custom::DamageDealt) > 0);
}

#[test]
fn a_cli_player_counts_crafts_drops_and_pickups() {
    let (mut w, _, mut e) = scene();
    let mut agent = Agent::new(DVec3::new(4.5, 145., 4.5));
    agent.session.inventory.slots[0] = Some(Stack::new(Item::from_name("oak_planks").unwrap(), 2));
    agent.execute(Command::Craft(Item::STICK), &mut w, &mut e, &[]).unwrap();
    assert_eq!(item(&agent.session.stats, Type::Crafted, "stick"), 4);
    agent.selected = (0..9).find(|&i| agent.session.inventory.get(i).is_some()).unwrap();
    agent.execute(Command::Drop, &mut w, &mut e, &[]).unwrap();
    let stats = &agent.session.stats;
    let dropped = item(stats, Type::Dropped, "stick");
    assert!(dropped > 0 && stats.get(Custom::Drop) == 1);
    agent.tick(&mut w, &mut e);
    assert_eq!(agent.session.stats.get(Custom::PlayTime), 1);
    // Saved with the player and read back.
    let saved = agent.session.stats.serialize();
    assert_eq!(Stats::parse(&saved), agent.session.stats);
}
