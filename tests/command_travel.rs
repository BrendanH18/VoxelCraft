//! v1.5 Track 5: commands that send players to another dimension work for
//! every player, not only the host (`TeleportCommand.performTeleport`,
//! `ExecuteCommand`'s `in`, `DimensionType.getTeleportationScale`). The
//! game then moves everyone, since all players share the host's level; see
//! `docs/verification/2026-12-04-v1.5-track-5-split-screen-lan.md`.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{LevelRef, Output, PlayerRef, Reply, Server};
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

const FEET: DVec3 = DVec3::new(8.5, 150.0, 8.5);

fn sky(dimension: Dimension) -> World {
    let mut saved = rustc_hash::FxHashMap::default();
    saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    World::new_headless(Arc::new(Generator::for_dimension(1, dimension)), saved, 2)
}

/// A host "Ada" and a guest "Bo" in the Overworld, and the Nether running
/// in the background with a zombie in it.
struct Game {
    overworld: World,
    nether: World,
    here: Entities,
    there: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
}

impl Game {
    fn new() -> Self {
        let mut there = Entities::new(1);
        there.spawn(MobKind::Zombie, DVec3::new(40.5, 80.0, -16.5));
        Self {
            overworld: sky(Dimension::Overworld),
            nether: sky(Dimension::Nether),
            here: Entities::new(1),
            there,
            rules: GameRules::default(),
            players: vec![
                ("Ada", PlayerSession::new(PlayerId::HOST, FEET)),
                ("Bo", PlayerSession::new(PlayerId(1), FEET + DVec3::X * 4.0)),
            ],
        }
    }

    fn run_as(&mut self, player: usize, line: &str) -> (Reply, Vec<Output>) {
        let players =
            self.players.iter_mut().map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let levels = vec![
            LevelRef { dimension: Dimension::Overworld, world: &mut self.overworld, entities: &mut self.here },
            LevelRef { dimension: Dimension::Nether, world: &mut self.nether, entities: &mut self.there },
        ];
        let mut server = Server::new(players.collect(), Dimension::Overworld, levels, &self.rules, 7);
        let reply = server.run(player, PermissionLevel::Owners, line);
        (reply, std::mem::take(&mut server.outputs))
    }

    /// The trips one command asks for.
    #[track_caller]
    fn trips(&mut self, player: usize, line: &str) -> Vec<(PlayerId, Dimension, DVec3)> {
        let (reply, outputs) = self.run_as(player, line);
        assert_eq!(reply.errors, Vec::<String>::new(), "{line}");
        outputs
            .into_iter()
            .filter_map(|o| match o {
                Output::Travel(id, to, pos) => Some((id, to, pos)),
                _ => None,
            })
            .collect()
    }
}

#[test]
fn a_guest_is_sent_to_another_dimension_by_the_host() {
    let mut g = Game::new();
    // `execute in` scales the position by the dimensions' teleportation
    // scales (8 into the Nether).
    // Whole numbers are block centres, as in Java.
    let trips = g.trips(0, "execute in the_nether run tp Bo 80 70 -16");
    assert_eq!(trips, [(PlayerId(1), Dimension::Nether, DVec3::new(80.5, 70.0, -15.5))]);
    let trips = g.trips(0, "execute as Bo at @s in the_nether run tp @s ~ ~ ~");
    let scaled = (FEET + DVec3::X * 4.0) * DVec3::new(1.0 / 8.0, 1.0, 1.0 / 8.0);
    assert_eq!(trips, [(PlayerId(1), Dimension::Nether, scaled)]);
    // To an entity in a dimension nobody is in.
    let trips = g.trips(0, "tp Bo @e[type=zombie,limit=1]");
    assert_eq!(trips, [(PlayerId(1), Dimension::Nether, DVec3::new(40.5, 80.0, -16.5))]);
    // Everyone at once.
    let trips = g.trips(0, "execute in the_end run tp @a 0 64 0");
    let end = |id| (id, Dimension::End, DVec3::new(0.5, 64.0, 0.5));
    assert_eq!(trips, [end(PlayerId::HOST), end(PlayerId(1))]);
}

#[test]
fn a_guest_sends_itself_and_is_turned() {
    let mut g = Game::new();
    let (reply, outputs) = g.run_as(1, "execute in the_nether run tp @s 1.25 70 2.75 90 0");
    assert_eq!(reply.feedback, ["Teleported Bo to 1.250000, 70.000000, 2.750000"]);
    assert!(outputs.contains(&Output::Moved(PlayerId(1))), "the guest's camera turns: {outputs:?}");
    assert!(outputs.contains(&Output::Travel(PlayerId(1), Dimension::Nether, DVec3::new(1.25, 70.0, 2.75))));
    // Java yaw 90 faces west.
    assert!(g.players[1].1.player.forward().x < -0.99);
    // Its position waits for the arrival: the game moves it.
    assert_eq!(g.players[1].1.player.pos, FEET + DVec3::X * 4.0);
}
