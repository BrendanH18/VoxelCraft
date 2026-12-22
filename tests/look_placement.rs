//! v1.13 Track 14: what a player's look and click make of pillars, trapdoors
//! and rails, through the desktop's shared placement and the CLI agents'
//! `Place` alike (26.4.1's `RotatedPillarBlock`, `TrapDoorBlock` and
//! `BaseRailBlock.getStateForPlacement`). `tests/dedicated_server.rs` does it
//! as a LAN guest, `src/app/hands/tests.rs` with the use button.

use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::{Agent, Command};
use voxelcraft::datapack::game_loot::block_view;
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::inventory::Stack;
use voxelcraft::item::Item;
use voxelcraft::player::EYE_HEIGHT;
use voxelcraft::rules::GameMode;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::redstone_blocks::REDSTONE_BLOCK;
use voxelcraft::world::terrain::Generator;

const N: IVec3 = IVec3::NEG_Z;
const S: IVec3 = IVec3::Z;
const E: IVec3 = IVec3::X;
const W: IVec3 = IVec3::NEG_X;
const UP: IVec3 = IVec3::Y;
const DOWN: IVec3 = IVec3::NEG_Y;
const SIDES: [(IVec3, &str); 4] = [(N, "north"), (S, "south"), (E, "east"), (W, "west")];

const STONE: IVec3 = IVec3::new(16, 144, 16);

/// The same world twice: a session places in one, an agent in the other.
struct Pair([World; 2]);

impl Pair {
    fn new() -> Self {
        Self([0, 1].map(|_| {
            let mut world = World::new_remote(Arc::new(Generator::new(7)), 2);
            world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
            world
        }))
    }

    fn set(&mut self, p: IVec3, b: Block) {
        for w in &mut self.0 {
            w.set_block(p, b);
        }
    }

    fn tick(&mut self) {
        for w in &mut self.0 {
            for _ in 0..4 {
                w.tick_redstone();
            }
        }
    }

    #[track_caller]
    fn at(&self, p: IVec3) -> Block {
        let [a, b] = [0, 1].map(|i| self.0[i].get_block(p).unwrap());
        assert_eq!(a, b, "the session and the agent place alike");
        a
    }

    /// Both use `item` with the eye at `eye`, looking at `point`.
    #[track_caller]
    fn place(&mut self, item: &str, eye: DVec3, point: DVec3) {
        let held = Item::from_name(item).unwrap_or_else(|| panic!("no {item}"));
        let d = (point - eye).normalize();
        let player = || {
            let mut s = PlayerSession::new(PlayerId::HOST, eye - DVec3::Y * EYE_HEIGHT);
            s.mode = GameMode::Creative;
            s.inventory.slots[0] = Some(Stack::new(held, 1));
            s.player.yaw = d.z.atan2(d.x) as f32;
            s.player.pitch = d.y.asin() as f32;
            s
        };
        let [mine, theirs] = &mut self.0;
        player().place_held(0, mine, &[]).unwrap_or_else(|e| panic!("{item}: {e}"));
        let mut agent = Agent::new(eye);
        agent.session = player();
        agent.execute(Command::Place, theirs, &mut Entities::new(7), &[]).unwrap_or_else(|e| panic!("{item}: {e}"));
    }

    /// Clicks `side` of the block at `p`, `height` up from its floor.
    #[track_caller]
    fn click_side(&mut self, item: &str, p: IVec3, side: IVec3, height: f64) {
        let point = p.as_dvec3() + DVec3::new(0.5, height, 0.5) + side.as_dvec3() * 0.5;
        self.place(item, point + side.as_dvec3() * 2.5, point);
    }

    /// Clicks the top of the block at `p`, looking down and along `look`.
    #[track_caller]
    fn click_top(&mut self, item: &str, p: IVec3, look: IVec3) {
        let point = p.as_dvec3() + DVec3::new(0.5, 1.0, 0.5);
        self.place(item, point - look.as_dvec3() * 0.4 + DVec3::Y * 3.2, point);
    }
}

#[track_caller]
fn is(b: Block, wanted: &[(&str, &str)]) {
    let has = block_view(b);
    for (key, value) in wanted {
        assert_eq!(has.property(key), Some(*value), "{key} of {has:?}");
    }
}

#[test]
fn pillars_lie_along_the_side_they_are_put_on() {
    let mut pair = Pair::new();
    pair.set(STONE, Block::STONE);
    let pillars = [
        "basalt",
        "polished basalt",
        "bone block",
        "hay bale",
        "ochre froglight",
        "verdant froglight",
        "pearlescent froglight",
        "crimson stem",
        "crimson hyphae",
        "stripped crimson stem",
        "stripped crimson hyphae",
        "warped stem",
        "warped hyphae",
        "stripped warped stem",
        "stripped warped hyphae",
        "chain",
        "infested deepslate",
        "creaking heart",
        "oak log",
        "quartz pillar",
        "purpur pillar",
        "copper chain",
    ];
    for name in pillars {
        for (side, axis) in [(N, "z"), (S, "z"), (E, "x"), (W, "x"), (UP, "y"), (DOWN, "y")] {
            if side == UP {
                pair.click_top(name, STONE, E);
            } else {
                pair.click_side(name, STONE, side, if side == DOWN { 0.5 } else { 0.4 });
            }
            is(pair.at(STONE + side), &[("axis", axis)]);
            pair.set(STONE + side, Block::AIR);
        }
    }
}

#[test]
fn trapdoors_hang_in_the_half_of_the_side_that_was_clicked() {
    let mut pair = Pair::new();
    pair.set(STONE, Block::STONE);
    for name in ["oak trapdoor", "iron trapdoor", "crimson trapdoor", "copper trapdoor"] {
        for (side, facing) in SIDES {
            for (height, half) in [(0.05, "bottom"), (0.45, "bottom"), (0.55, "top"), (0.95, "top")] {
                pair.click_side(name, STONE, side, height);
                let b = pair.at(STONE + side);
                is(b, &[("facing", facing), ("half", half), ("open", "false"), ("waterlogged", "false")]);
                pair.set(STONE + side, Block::AIR);
            }
        }
    }
    // In water it is wet.
    pair.set(STONE + S, Block::WATER);
    pair.click_side("oak trapdoor", STONE, S, 0.8);
    is(pair.at(STONE + S), &[("facing", "south"), ("half", "top"), ("waterlogged", "true")]);
}

#[test]
fn trapdoors_on_floors_ceilings_and_plants_face_the_player() {
    let mut pair = Pair::new();
    pair.set(STONE, Block::STONE);
    for ((look, _), (_, facing)) in SIDES.into_iter().zip([SIDES[1], SIDES[0], SIDES[3], SIDES[2]]) {
        pair.click_top("oak trapdoor", STONE, look);
        is(pair.at(STONE + UP), &[("facing", facing), ("half", "bottom")]);
        pair.set(STONE + UP, Block::AIR);

        let point = STONE.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        pair.place("oak trapdoor", point - look.as_dvec3() - DVec3::Y * 2.0, point);
        is(pair.at(STONE + DOWN), &[("facing", facing), ("half", "top")]);
        pair.set(STONE + DOWN, Block::AIR);

        // It takes the cell of the grass clicked, low on its side: nothing
        // to hinge on there, and only a top gives the lower half.
        pair.set(STONE, Block::GRASS);
        pair.set(STONE + UP, Block::TALL_GRASS);
        pair.click_side("oak trapdoor", STONE + UP, -look, 0.2);
        is(pair.at(STONE + UP), &[("facing", facing), ("half", "top")]);
        pair.set(STONE + UP, Block::AIR);
        pair.set(STONE, Block::STONE);
    }
}

#[test]
fn a_trapdoor_put_beside_power_is_open_until_the_power_goes() {
    for (name, height, half) in
        [("oak trapdoor", 0.2, "bottom"), ("copper trapdoor", 0.6, "top"), ("iron trapdoor", 0.8, "top")]
    {
        let mut pair = Pair::new();
        pair.set(STONE, Block::STONE);
        pair.set(STONE + S + DOWN, REDSTONE_BLOCK);
        pair.click_side(name, STONE, S, height);
        is(pair.at(STONE + S), &[("facing", "south"), ("half", half), ("open", "true")]);
        pair.set(STONE + S + DOWN, Block::STONE);
        pair.tick();
        is(pair.at(STONE + S), &[("facing", "south"), ("half", half), ("open", "false")]);
    }
    // So does a fence gate.
    let mut pair = Pair::new();
    pair.set(STONE, REDSTONE_BLOCK);
    pair.click_top("oak fence gate", STONE, E);
    is(pair.at(STONE + UP), &[("facing", "east"), ("open", "true")]);
    pair.set(STONE, Block::STONE);
    pair.tick();
    is(pair.at(STONE + UP), &[("facing", "east"), ("open", "false")]);
}

const RAILS: [&str; 4] = ["rail", "powered rail", "detector rail", "activator rail"];

fn along(look: IVec3) -> &'static str {
    if look.x != 0 { "east_west" } else { "north_south" }
}

/// The name of a slope up to `d`.
fn up_to(d: IVec3) -> String {
    format!("ascending_{}", SIDES.iter().find(|(to, _)| *to == d).unwrap().1)
}

#[test]
fn a_rail_starts_along_the_players_look() {
    let mut pair = Pair::new();
    pair.set(STONE, Block::STONE);
    for name in RAILS {
        for (look, _) in SIDES {
            for wet in ["false", "true"] {
                pair.set(STONE + UP, if wet == "true" { Block::WATER } else { Block::AIR });
                pair.click_top(name, STONE, look);
                is(pair.at(STONE + UP), &[("shape", along(look)), ("waterlogged", wet)]);
                // It stays so: a block put down beside it isn't a rail.
                pair.set(STONE + UP + E, Block::STONE);
                pair.set(STONE + UP + S, Block::STONE);
                pair.tick();
                is(pair.at(STONE + UP), &[("shape", along(look))]);
                for p in [E, S, IVec3::ZERO] {
                    pair.set(STONE + UP + p, Block::AIR);
                    pair.set(STONE + UP + p, Block::AIR);
                }
            }
        }
    }
}

#[test]
fn the_rails_beside_it_bend_a_rail_whichever_way_the_player_looks() {
    for name in RAILS {
        for (look, _) in SIDES {
            // A second rail joins the first, and turns it if need be.
            for (to, _) in SIDES {
                let mut pair = Pair::new();
                pair.set(STONE, Block::STONE);
                pair.set(STONE + to, Block::STONE);
                pair.click_top(name, STONE, look);
                pair.click_top(name, STONE + to, look);
                pair.tick();
                for p in [STONE, STONE + to] {
                    is(pair.at(p + UP), &[("shape", along(to))]);
                }
            }
        }
    }
    // A third makes a plain rail a curve, and leaves a special one straight.
    for (look, _) in SIDES {
        for (name, shape) in [("rail", "south_east"), ("powered rail", "east_west")] {
            let mut pair = Pair::new();
            for p in [STONE, STONE + S, STONE + E] {
                pair.set(p, Block::STONE);
                pair.click_top(name, p, look);
            }
            pair.tick();
            is(pair.at(STONE + UP), &[("shape", shape)]);
        }
    }
}

#[test]
fn a_rail_with_nothing_to_join_lies_flat_along_the_look() {
    // A finished track crosses the way ahead, one higher.
    for (look, _) in SIDES {
        let mut pair = Pair::new();
        let across = IVec3::new(look.z, 0, look.x);
        let high = STONE + look + UP;
        for p in [STONE, high - across, high, high + across] {
            pair.set(p, Block::STONE);
        }
        for p in [high - across, high, high + across] {
            pair.click_top("rail", p, across);
        }
        pair.click_top("rail", STONE, look);
        is(pair.at(STONE + UP), &[("shape", along(look))]);
        is(pair.at(high + UP), &[("shape", along(across))]);
    }
}

#[test]
fn a_rail_laid_at_a_step_makes_the_slope_whichever_way_the_player_looks() {
    for name in RAILS {
        for (look, _) in SIDES {
            for (to, _) in SIDES {
                // Down to a rail one lower, which climbs to the new one.
                let mut pair = Pair::new();
                let low = STONE + to + DOWN;
                pair.set(STONE, Block::STONE);
                pair.set(low, Block::STONE);
                pair.click_top(name, low, to);
                pair.click_top(name, STONE, look);
                pair.tick();
                is(pair.at(STONE + UP), &[("shape", along(to))]);
                is(pair.at(low + UP), &[("shape", &up_to(-to))]);

                // Up to a rail one higher.
                let mut pair = Pair::new();
                let high = STONE + to + UP;
                pair.set(STONE, Block::STONE);
                pair.set(high, Block::STONE);
                pair.click_top(name, high, to);
                pair.click_top(name, STONE, look);
                pair.tick();
                is(pair.at(STONE + UP), &[("shape", &up_to(to))]);
                is(pair.at(high + UP), &[("shape", along(to))]);
            }
        }
    }
}
