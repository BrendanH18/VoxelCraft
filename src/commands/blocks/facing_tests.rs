//! v1.13 Track 14: what a block `/setblock` puts down with Java's properties
//! does: which way it pushes, carries power, moves items, hangs and stands.

use std::sync::Arc;

use super::*;
use crate::commands::LevelRef;
use crate::entity::Entities;
use crate::inventory::Stack;
use crate::item::Item;
use crate::rules::GameRules;
use crate::world::World;
use crate::world::block::Facing;
use crate::world::chunk::ChunkData;
use crate::world::terrain::Generator;

const O: IVec3 = IVec3::new(16, 144, 16);

const SIDES: [(&str, IVec3); 4] =
    [("north", IVec3::NEG_Z), ("south", IVec3::Z), ("east", IVec3::X), ("west", IVec3::NEG_X)];
const ALL: [(&str, IVec3); 6] = [
    ("north", IVec3::NEG_Z),
    ("south", IVec3::Z),
    ("east", IVec3::X),
    ("west", IVec3::NEG_X),
    ("up", IVec3::Y),
    ("down", IVec3::NEG_Y),
];

/// A loaded cube of air, and commands to build in it.
struct Yard {
    world: World,
    entities: Entities,
    rules: GameRules,
}

impl Yard {
    fn new() -> Self {
        let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
        for (x, z) in (-1..=1).flat_map(|x| (-1..=1).map(move |z| (x, z))) {
            world.receive_chunk(IVec3::new(x, 4, z), Arc::new(ChunkData::Uniform(Block::AIR)));
        }
        Self { world, entities: Entities::new(7), rules: GameRules::default() }
    }

    fn run(&mut self, line: &str) -> Result<Vec<String>, String> {
        let level = LevelRef { dimension: Dimension::Overworld, world: &mut self.world, entities: &mut self.entities };
        let mut server = Server::new(Vec::new(), Dimension::Overworld, vec![level], &self.rules, 7);
        let reply = server.run_as_server(crate::agent::PermissionLevel::Owners, O, line);
        match reply.errors.first() {
            Some(error) => Err(error.clone()),
            None => Ok(reply.feedback),
        }
    }

    #[track_caller]
    fn put(&mut self, p: IVec3, block: &str) {
        let line = format!("setblock {} {} {} {block}", p.x, p.y, p.z);
        self.run(&line).unwrap_or_else(|e| panic!("{line}: {e}"));
    }

    fn is(&mut self, p: IVec3, test: &str) -> bool {
        let line = format!("execute if block {} {} {} {test}", p.x, p.y, p.z);
        self.run(&line).is_ok()
    }

    fn ticks(&mut self, n: usize) {
        for _ in 0..n {
            self.world.tick_redstone();
            self.world.tick_automation_entities(&mut self.entities);
        }
    }

    fn id(&self, p: IVec3) -> &'static str {
        java_id(self.world.get_block(p).unwrap())
    }
}

#[test]
fn a_piston_pushes_the_way_it_faces() {
    for (facing, d) in ALL {
        for piston in ["piston", "sticky_piston"] {
            let mut y = Yard::new();
            y.put(O, &format!("{piston}[facing={facing}]"));
            y.put(O + d, "stone");
            y.put(O - d, "redstone_block");
            y.ticks(6);
            assert_eq!((y.id(O + d), y.id(O + d * 2)), ("piston_head", "stone"), "{piston} {facing}");
            let kind = if piston == "piston" { "normal" } else { "sticky" };
            assert!(y.is(O + d, &format!("piston_head[facing={facing},type={kind}]")), "{piston} {facing}");
            assert!(y.is(O, &format!("{piston}[facing={facing},extended=true]")));
        }
    }
}

/// `DiodeBlock.FACING`: the side the signal comes in at.
#[test]
fn a_repeater_and_a_comparator_take_the_signal_from_where_they_face() {
    for (facing, d) in SIDES {
        for block in ["repeater[delay=1", "repeater[delay=4", "comparator[mode=compare", "comparator[mode=subtract"] {
            for (from, lit) in [(d, true), (-d, false)] {
                let mut y = Yard::new();
                y.put(O - IVec3::Y, "stone");
                y.put(O, &format!("{block},facing={facing}]"));
                y.put(O - from, "redstone_lamp");
                y.put(O + from, "redstone_block");
                // A repeater set to 4 takes 8 ticks, to 1 it takes 2.
                y.ticks(4);
                let early = y.is(O - from, "redstone_lamp[lit=true]");
                assert_eq!(early, lit && !block.contains("=4"), "{block} {facing} from {from}");
                y.ticks(6);
                assert_eq!(y.is(O - from, "redstone_lamp[lit=true]"), lit, "{block} {facing} from {from}");
            }
        }
    }
}

#[test]
fn an_observer_looks_the_way_it_faces() {
    for (facing, d) in ALL {
        let mut y = Yard::new();
        y.put(O, &format!("observer[facing={facing}]"));
        y.put(O - d, "redstone_lamp");
        y.ticks(6);
        y.put(O - d * 2, "stone");
        y.ticks(3);
        assert!(y.is(O - d, "redstone_lamp[lit=false]"), "{facing}: it watches its back");
        y.put(O + d, "stone");
        y.ticks(3);
        assert!(y.is(O - d, "redstone_lamp[lit=true]"), "{facing}");
    }
}

#[test]
fn a_hopper_and_a_dropper_feed_what_they_face() {
    for (facing, d) in ALL {
        for block in ["hopper", "dropper"] {
            if (block, facing) == ("hopper", "up") {
                continue;
            }
            let mut y = Yard::new();
            y.put(O, &format!("{block}[facing={facing}]"));
            for (_, side) in ALL {
                if side != IVec3::Y || block == "dropper" {
                    y.put(O + side, "barrel");
                }
            }
            y.world.chest_mut(O).unwrap().slots[0] = Some(Stack::new(Item::COAL, 1));
            if block == "dropper" {
                // Power through a corner would need a wire: it takes the
                // place of a barrel it doesn't face.
                let aside = ALL.iter().map(|(_, a)| *a).find(|a| a.dot(d) == 0).unwrap();
                y.put(O + aside, "redstone_block");
            }
            y.ticks(12);
            let has = |side: IVec3| y.world.chest(O + side).is_some_and(|c| c.slots[0].is_some());
            let fed: Vec<_> = ALL.into_iter().filter(|(_, side)| has(*side)).map(|(name, _)| name).collect();
            assert_eq!(fed, [facing], "{block}");
        }
    }
}

/// `FaceAttachedHorizontalDirectionalBlock.getConnectedDirection`: a lever
/// gives its power to the block it is on.
#[test]
fn a_lever_and_a_button_power_the_block_they_are_on() {
    for (facing, d) in SIDES {
        for (face, on) in [("wall", -d), ("floor", IVec3::NEG_Y), ("ceiling", IVec3::Y)] {
            for block in ["lever", "oak_button", "stone_button"] {
                let mut y = Yard::new();
                y.put(O + on, "stone");
                y.put(O + on * 2, "redstone_lamp");
                y.put(O, &format!("{block}[face={face},facing={facing},powered=true]"));
                // `/setblock` tells only the blocks beside: the lamp looks
                // for power when the one behind it changes.
                y.put(O + on * 3, "stone");
                y.ticks(1);
                assert!(y.is(O + on * 2, "redstone_lamp[lit=true]"), "{block} {face} {facing}");
                assert!(y.is(O, &format!("{block}[face={face},facing={facing},powered=true]")));
            }
        }
    }
}

/// What hangs on a side stays while the block behind it does.
#[test]
fn what_is_on_a_wall_hangs_on_the_block_behind_it() {
    let behind = [
        "ladder",
        "tripwire_hook",
        "redstone_wall_torch",
        "copper_wall_torch",
        "oak_wall_sign",
        "red_wall_banner",
        "dead_tube_coral_wall_fan[waterlogged=false",
        "lever",
        "stone_button",
        "bell[attachment=single_wall",
        "amethyst_cluster",
        "cocoa",
    ];
    let mut wrong = Vec::new();
    for (facing, d) in SIDES {
        for block in behind {
            // A bell's `facing` is toward its wall, a cocoa pod's toward its log.
            let toward = block.starts_with("bell") || block == "cocoa";
            let wall = if toward { d } else { -d };
            let support = if block == "cocoa" { "jungle_log" } else { "stone" };
            let state = if block.contains('[') { format!("{block},") } else { format!("{block}[") };
            let state = format!("{state}facing={facing}]");
            let id = block.split('[').next().unwrap();
            let mut y = Yard::new();
            for (_, side) in SIDES {
                y.put(O + side, support);
            }
            y.put(O, &state);
            for (_, side) in SIDES.into_iter().filter(|(_, side)| *side != wall) {
                y.put(O + side, "air");
            }
            y.ticks(3);
            if y.id(O) != id {
                wrong.push(format!("{state} is {} with its wall there", y.id(O)));
            }
            y.put(O + wall, "air");
            y.ticks(3);
            if y.id(O) != "air" {
                wrong.push(format!("{state} is {} on nothing", y.id(O)));
            }
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn a_vines_and_a_lichens_faces_are_the_sides_they_grow_on() {
    for (side, d) in ALL {
        for block in ["glow_lichen", "sculk_vein", "resin_clump", "vine"] {
            if (block, side) == ("vine", "down") {
                continue;
            }
            let mut y = Yard::new();
            for (_, around) in ALL {
                y.put(O + around, "stone");
            }
            y.put(O, &format!("{block}[{side}=true]"));
            // Faces off the default state's side go too.
            for (_, around) in ALL.into_iter().filter(|(_, around)| *around != d) {
                y.put(O + around, "air");
            }
            assert!(y.is(O, &format!("{block}[{side}=true]")), "{block} {side}");
            y.put(O + d, "air");
            assert_eq!(y.id(O), "air", "{block} {side}");
        }
    }
}

/// The boxes of the block at the middle, from its low corner, in sixteenths.
fn boxes(y: &Yard) -> Vec<[[f64; 3]; 2]> {
    let at = |p: IVec3| y.world.get_block(p).unwrap_or(Block::AIR);
    let beside = |f: Facing| at(O + f.offset());
    let shape = crate::world::shape::collision(at(O), beside, at(O - IVec3::Y));
    shape.as_slice().iter().map(|b| [b.min.map(f64::from), b.max.map(f64::from)]).collect()
}

/// Whether everything between `from` and `to` sixteenths along `d`'s axis, on
/// `d`'s side, is all the boxes take.
fn against(boxes: &[[[f64; 3]; 2]], d: IVec3, deep: f64) -> bool {
    let axis = if d.x != 0 { 0 } else { 2 };
    let ends = if d.x + d.z > 0 { [16.0 - deep, 16.0] } else { [0.0, deep] };
    boxes.iter().all(|[min, max]| min[axis] >= ends[0] && max[axis] <= ends[1])
}

/// `DoorBlock` and `TrapDoorBlock`'s shapes, `StairBlock`'s and `BedBlock`'s
/// other half.
#[test]
fn doors_trapdoors_and_stairs_stand_where_javas_do() {
    for (facing, d) in SIDES {
        let right = IVec3::new(-d.z, 0, d.x);
        let mut y = Yard::new();
        y.put(O - IVec3::Y, "stone");
        for door in ["oak_door", "iron_door", "copper_door"] {
            for (hinge, side) in [("left", -right), ("right", right)] {
                y.put(O, &format!("{door}[facing={facing},hinge={hinge}] strict"));
                assert!(against(&boxes(&y), -d, 3.0), "{door} {facing} {hinge}: {:?}", boxes(&y));
                // Open, it stands on its hinge's side.
                y.put(O, &format!("{door}[facing={facing},hinge={hinge},open=true] strict"));
                assert!(against(&boxes(&y), side, 3.0), "{door} {facing} {hinge} open: {:?}", boxes(&y));
            }
        }
        for trapdoor in ["oak_trapdoor", "iron_trapdoor", "copper_trapdoor"] {
            y.put(O, &format!("{trapdoor}[facing={facing},open=true] strict"));
            assert!(against(&boxes(&y), -d, 3.0), "{trapdoor} {facing}: {:?}", boxes(&y));
            for (half, from) in [("bottom", 0.0), ("top", 13.0)] {
                y.put(O, &format!("{trapdoor}[facing={facing},half={half}] strict"));
                assert!(boxes(&y).iter().all(|[min, max]| min[1] == from && max[1] == from + 3.0), "{trapdoor} {half}");
            }
        }
        for stairs in ["oak_stairs", "cut_copper_stairs", "stone_brick_stairs"] {
            for (half, step) in [("bottom", 8.0), ("top", 0.0)] {
                y.put(O, &format!("{stairs}[facing={facing},half={half}] strict"));
                let tall: Vec<_> =
                    boxes(&y).into_iter().filter(|[min, max]| max[1] - min[1] < 16.0 && min[1] == step).collect();
                let whole = boxes(&y);
                assert!(
                    whole.iter().any(|b| against(&[*b], d, 8.0)) && !tall.is_empty(),
                    "{stairs} {facing} {half}: {whole:?}"
                );
            }
        }
        // A fence gate is as wide as its two posts.
        y.put(O, &format!("oak_fence_gate[facing={facing}] strict"));
        let axis = if d.x != 0 { 0 } else { 2 };
        assert!(boxes(&y).iter().all(|[min, max]| max[axis] - min[axis] == 4.0), "{facing}: {:?}", boxes(&y));
    }
}

/// `BedBlock.getConnectedDirection`: the head is the way the foot faces.
#[test]
fn a_beds_head_is_the_way_it_faces() {
    for (facing, d) in SIDES {
        for bed in ["red_bed", "white_bed"] {
            let mut y = Yard::new();
            // A foot at `O` between four heads, and a head at `O + d` between
            // four feet.
            for (_, side) in SIDES {
                y.put(O + side, &format!("{bed}[facing={facing},part=head] strict"));
                y.put(O + d + side, &format!("{bed}[facing={facing},part=foot] strict"));
            }
            let other = |p: IVec3| y.world.bed_partner(p, y.world.get_block(p).unwrap());
            assert_eq!((other(O), other(O + d)), (Some(O + d), Some(O)), "{bed} {facing}");
        }
        let mut y = Yard::new();
        y.put(O, &format!("straw_bed[facing={facing},part=foot] strict"));
        y.put(O + d, &format!("straw_bed[facing={facing},part=head] strict"));
        let head = crate::world::colour_blocks::straw_bed::head_of(&y.world, O);
        assert_eq!(head, Some(O + d), "straw_bed {facing}");
    }
}

/// `ChestBlock.getConnectedDirection`: a left chest's other half is clockwise.
#[test]
fn a_left_chests_other_half_is_clockwise_of_its_front() {
    for (facing, d) in SIDES {
        let clockwise = IVec3::new(-d.z, 0, d.x);
        for chest in ["chest", "trapped_chest", "copper_chest"] {
            let mut y = Yard::new();
            y.put(O, &format!("{chest}[facing={facing},type=left] strict"));
            y.put(O + clockwise, &format!("{chest}[facing={facing},type=right] strict"));
            assert_eq!(y.world.chest_partner(O), Some(O + clockwise), "{chest} {facing}");
            assert_eq!(y.world.chest_partner(O + clockwise), Some(O), "{chest} {facing}");
        }
    }
}
