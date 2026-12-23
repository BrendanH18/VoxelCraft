//! v1.14 leftovers: a sneaking player uses blocks like anyone while both
//! hands are empty. Java 26.4.1's `ServerPlayerGameMode.useItemOn` passes the
//! block over (`suppressUsingBlock`) only when the player sneaks with
//! something in either hand.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::{
    agent::{Agent, Command},
    commands::{blocks::BlockArg, reader::Reader},
    entity::{Entities, PlayerId},
    inventory::{Inventory, Stack},
    item::Item,
    java_registry,
    player::EYE_HEIGHT,
    rules::GameMode,
    session::{
        PlayerSession,
        interact::{UseContext, Used},
    },
    world::{World, block::Block, chunk::ChunkData, terrain::Generator},
};

/// The block the player looks at, on a stone floor.
const AT: IVec3 = IVec3::new(7, 145, 7);

/// A state by Java's name, as a command writes it.
fn state(text: &str) -> Block {
    BlockArg::parse(&mut Reader::new(text, &[])).unwrap_or_else(|e| panic!("{text}: {}", e.message)).0
}

fn item(id: &str) -> Item {
    java_registry::item(id, &id.replace('_', " ")).unwrap_or_else(|| panic!("no item {id}"))
}

fn stack(id: &str) -> Option<Stack> {
    Some(Stack::new(item(id), 1))
}

/// `block` on a stone floor, the rest of a two-block thing beside or over it,
/// and a hungry operator in Creative (cake and command blocks) or a player in
/// survival looking down at it.
fn scene(block: &str) -> (World, PlayerSession, Entities) {
    let mut w = World::new_remote(Arc::new(Generator::new(7)), 2);
    w.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    for x in 1..14 {
        for z in 1..14 {
            w.set_block(IVec3::new(x, AT.y - 1, z), Block::STONE);
        }
    }
    let mut s = PlayerSession::new(PlayerId(6), DVec3::new(6.0, 145., 7.5));
    s.vitals.hunger.food = 8.0;
    if block == "command_block" {
        s.set_mode(GameMode::Creative);
        s.operator = true;
    }
    match block {
        "sweet_berry_bush[age=3]" => _ = w.set_block(AT - IVec3::Y, state("grass_block")),
        // What hangs, hangs from stone.
        "cave_vines[berries=true]" => _ = w.set_block(AT + IVec3::Y, Block::STONE),
        _ => {}
    }
    w.set_block(AT, state(block));
    for (whole, other, at) in
        [("half=lower", "half=upper", IVec3::Y), ("part=foot,facing=east", "part=head,facing=east", IVec3::X)]
    {
        if block.contains(whole) {
            w.set_block(AT + at, state(&block.replace(whole, other)));
        }
    }
    assert_eq!(w.get_block(AT), Some(state(block)), "{block} stays by itself");
    w.drops.clear();
    let (eye, target) = (DVec3::new(4.9, 147.2, 7.45), AT.as_dvec3() + DVec3::new(0.45, 0.05, 0.45));
    let d = (target - eye).normalize();
    s.player.pos = eye - DVec3::Y * EYE_HEIGHT;
    (s.player.yaw, s.player.pitch) = (d.z.atan2(d.x) as f32, d.y.asin() as f32);
    (w, s, Entities::new(7))
}

fn click(w: &mut World, s: &mut PlayerSession, e: &mut Entities, sneaking: bool) -> Option<Used> {
    s.use_held(0, w, e, &UseContext { sneaking, others: &[], spare_block: false }).ok().flatten().map(|u| u.used)
}

/// What a click can change: the cells around, what dropped, and the hands.
type Seen = (Vec<Option<Block>>, Vec<(IVec3, Stack)>, Inventory);

fn seen(w: &World, s: &PlayerSession) -> Seen {
    let cells = (-2..=2).flat_map(|x| (-2..=2).flat_map(move |y| (-2..=2).map(move |z| IVec3::new(x, y, z))));
    (cells.map(|d| w.get_block(AT + d)).collect(), w.drops.clone(), s.inventory.clone())
}

/// Blocks an empty hand uses, each with what the player puts in it first.
const USED: [(&str, Option<&str>); 52] = [
    ("chest", None),
    ("trapped_chest", None),
    ("ender_chest", None),
    ("copper_chest", None),
    ("barrel", None),
    ("white_shulker_box", None),
    ("crafting_table", None),
    ("furnace", None),
    ("smoker", None),
    ("blast_furnace", None),
    ("brewing_stand", None),
    ("enchanting_table", None),
    ("anvil", None),
    ("grindstone[face=floor]", None),
    ("stonecutter", None),
    ("loom", None),
    ("cartography_table", None),
    ("smithing_table", None),
    ("hopper", None),
    ("dispenser", None),
    ("dropper", None),
    ("crafter", None),
    ("beacon", None),
    ("lever[face=floor]", None),
    ("stone_button[face=floor]", None),
    ("oak_door[half=lower,facing=east]", None),
    ("oak_trapdoor", None),
    ("oak_fence_gate", None),
    ("repeater", None),
    ("comparator", None),
    ("daylight_detector", None),
    ("note_block", None),
    ("redstone_wire", None),
    ("redstone_ore", None),
    ("bell[attachment=floor,facing=east]", None),
    ("white_bed[part=foot,facing=east]", None),
    ("straw_bed[part=foot,facing=east]", None),
    ("cake", None),
    ("white_candle_cake[lit=true]", None),
    ("white_candle[lit=true]", None),
    ("composter[level=8]", None),
    ("potted_poppy", None),
    ("oak_sign", None),
    ("decorated_pot", None),
    ("sweet_berry_bush[age=3]", None),
    ("cave_vines[berries=true]", None),
    ("copper_golem_statue", None),
    ("dragon_egg", None),
    ("command_block", None),
    ("lectern", Some("written_book")),
    ("jukebox", Some("music_disc_cat")),
    ("oak_shelf[facing=west]", Some("stick")),
];

/// The scene after the player put `first` in the block.
fn filled(block: &str, first: Option<&str>) -> (World, PlayerSession, Entities) {
    let (mut w, mut s, mut e) = scene(block);
    if block.starts_with("oak_shelf") {
        // A shelf is used from its front.
        let eye = DVec3::new(5.0, 145.5, 7.5);
        s.player.pos = eye - DVec3::Y * EYE_HEIGHT;
        (s.player.yaw, s.player.pitch) = (0.0, 0.0);
    }
    if let Some(first) = first {
        s.inventory.slots[0] = stack(first);
        click(&mut w, &mut s, &mut e, false).unwrap_or_else(|| panic!("{block} takes a {first}"));
        s.inventory.slots[0] = None;
        w.drops.clear();
    }
    (w, s, e)
}

#[test]
fn empty_hands_use_every_block_while_sneaking() {
    let mut wrong = Vec::new();
    for (block, first) in USED {
        let answer = |sneaking: bool| {
            let (mut w, mut s, mut e) = filled(block, first);
            let before = seen(&w, &s);
            let used = click(&mut w, &mut s, &mut e, sneaking);
            let after = seen(&w, &s);
            let answered = used.is_some() || before != after;
            (answered.then_some(used), after)
        };
        let (standing, sneaking) = (answer(false), answer(true));
        if standing.0.is_none() || sneaking != standing {
            wrong.push(format!("{block}: {:?}, not {:?}", sneaking.0, standing.0));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// Something in either hand passes over the block, whatever the other holds.
#[test]
fn a_full_hand_passes_over_every_block_while_sneaking() {
    let mut wrong = Vec::new();
    for (block, first) in USED {
        for off in [false, true] {
            let (mut w, mut s, mut e) = filled(block, first);
            if off {
                s.inventory.offhand = stack("stick");
            } else {
                s.inventory.slots[0] = stack("stick");
            }
            let before = seen(&w, &s);
            let used = click(&mut w, &mut s, &mut e, true);
            if used.is_some() || seen(&w, &s) != before {
                wrong.push(format!("{block}, off-hand {off}: {used:?}"));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// What the item does on the block still happens: a block is placed against
/// it from either hand, flint and steel burns on a block of TNT and doesn't
/// prime it, shears leave a pumpkin whole.
#[test]
fn sneaking_with_an_item_uses_the_item() {
    for off in [false, true] {
        let (mut w, mut s, mut e) = scene("chest");
        let held = Some(Stack::new(Block::STONE, 1));
        if off {
            s.inventory.offhand = held;
        } else {
            s.inventory.slots[0] = held;
        }
        let used = click(&mut w, &mut s, &mut e, true);
        assert!(matches!(used, Some(Used::Placed(_))), "off-hand {off}: {used:?}");
        assert_eq!((s.inventory.slots[0], s.inventory.offhand), (None, None));
        assert_eq!(w.get_block(AT), Some(state("chest")));
    }

    let (mut w, mut s, mut e) = scene("tnt");
    s.inventory.slots[0] = stack("flint_and_steel");
    let used = click(&mut w, &mut s, &mut e, true);
    assert!(matches!(used, Some(Used::Ignited { .. })), "{used:?}");
    assert_eq!(w.get_block(AT), Some(Block::TNT));

    let (mut w, mut s, mut e) = scene("pumpkin");
    s.inventory.slots[0] = stack("shears");
    assert_eq!(click(&mut w, &mut s, &mut e, true), None);
    assert_eq!(w.get_block(AT), Some(Block::PUMPKIN));
    assert!(click(&mut w, &mut s, &mut e, false).is_some());
    assert_ne!(w.get_block(AT), Some(Block::PUMPKIN));
}

/// A CLI agent's `place` goes through the same rule.
#[test]
fn a_sneaking_agent_opens_a_gate_with_empty_hands() {
    for (held, opens) in [(None, true), (stack("stick"), false)] {
        let (mut w, s, mut e) = scene("oak_fence_gate");
        let mut agent = Agent::new(s.player.pos);
        (agent.session.player.yaw, agent.session.player.pitch) = (s.player.yaw, s.player.pitch);
        agent.session.player.sneaking = true;
        agent.session.inventory = Default::default();
        agent.session.inventory.slots[0] = held;
        let done = agent.execute(Command::Place, &mut w, &mut e, &[]);
        assert_eq!(done.is_ok(), opens, "{done:?}");
        assert_eq!(w.get_block(AT) != Some(state("oak_fence_gate")), opens);
    }
}
