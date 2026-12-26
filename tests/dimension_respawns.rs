//! A separate process so a test can remove and restore a world's registry
//! without publishing it to an unrelated running game.

use std::sync::Arc;

use glam::{DVec3, IVec2, IVec3};
use serde_json::json;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::commands::{LevelRef, PlayerRef, Server};
use voxelcraft::entity::{Entities, PlayerId};
use voxelcraft::rules::GameRules;
use voxelcraft::session::PlayerSession;
use voxelcraft::session::interact::UseContext;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::custom_dimension::Registry;
use voxelcraft::world::terrain::{Dimension, Generator};
use voxelcraft::world::utilities::respawn_anchor;
use voxelcraft::world::world_type::WorldKind;

const GARDEN: &str = "test:home/garden";
const CAVE: &str = "test:home/cave";
const AT: IVec3 = IVec3::new(8, 64, 8);

fn registry() -> Registry {
    Registry::from_text(
        &json!({
            GARDEN: {"type":"overworld", "generator":WorldKind::Default.to_json()},
            CAVE: {"type":"the_nether","generator":{"type":"noise","settings":"nether",
                "biome_source":{"type":"multi_noise","preset":"nether"}}}
        })
        .to_string(),
    )
    .unwrap()
}

fn world(d: Dimension) -> World {
    let mut w = World::new_headless(Arc::new(Generator::new(7).sibling(d)), Default::default(), 2);
    w.load_test_column(IVec2::ZERO, AT.y - 1);
    w
}

fn player() -> PlayerSession {
    PlayerSession::new(PlayerId::HOST, AT.as_dvec3())
}

#[test]
fn removed_levels_retain_their_keys_without_using_the_same_coordinates_elsewhere() {
    let levels = registry();
    levels.install();
    let garden = Dimension::from_name(GARDEN).unwrap();
    let cave = Dimension::from_name(CAVE).unwrap();
    let mut s = player();
    let mut nether = world(Dimension::Nether);
    nether.set_block(AT, respawn_anchor(3));
    assert!(s.set_spawn_anchor(Dimension::Nether, AT));
    assert_eq!(s.saved_spawn_dimension(), None);
    assert!(s.set_spawn_anchor(cave, AT));
    assert!(!s.set_spawn_anchor(cave, AT));
    assert_eq!(s.saved_spawn_dimension(), Some(CAVE));
    assert_eq!(s.respawn_ground(Dimension::Nether), None);
    assert_eq!(s.resolve_spawn(&mut nether, true).position, None);
    assert_eq!(nether.get_block(AT), Some(respawn_anchor(3)));

    // Using the other anchor in the same cell must replace the custom key.
    s.player.pos = AT.as_dvec3() + DVec3::new(0.5, 0.0, 2.5);
    let look = (AT.as_dvec3() + DVec3::splat(0.5) - s.player.eye()).normalize();
    (s.player.yaw, s.player.pitch) = (look.z.atan2(look.x) as f32, look.y.asin() as f32);
    let ctx = UseContext { sneaking: false, others: &[], spare_block: false };
    s.use_held(0, &mut nether, &mut Entities::new(7), &ctx).unwrap().unwrap();
    assert_eq!(s.personal_spawn_dimension(), Some(Dimension::Nether));
    assert_eq!(s.saved_spawn_dimension(), None);
    assert!(s.set_spawn_anchor(cave, AT));

    Registry::default().install();
    s.restore_spawn_dimension(Some(CAVE));
    assert_eq!(s.saved_spawn_dimension(), Some(CAVE));
    assert_eq!(s.respawn_dimension(Dimension::End), Dimension::End);
    let absent = s.resolve_spawn(&mut nether, true);
    assert!(!absent.missing_bed && absent.position.is_none());
    assert_eq!(s.spawn_anchor, Some(AT));
    assert_eq!(nether.get_block(AT), Some(respawn_anchor(3)));
    levels.install();
    s.restore_spawn_dimension(Some(CAVE));
    assert_eq!(s.respawn_dimension(Dimension::End), cave);
    let mut here = world(cave);
    here.set_block(AT, respawn_anchor(1));
    assert!(s.resolve_spawn(&mut here, false).position.is_some(), "alive from the End");
    assert_eq!(here.get_block(AT), Some(respawn_anchor(1)));
    assert!(s.resolve_spawn(&mut here, true).position.is_some());
    assert_eq!(here.get_block(AT), Some(respawn_anchor(0)));
    assert!(s.resolve_spawn(&mut here, false).missing_bed);
    assert_eq!(s.spawn_anchor, Some(AT));
    assert!(s.resolve_spawn(&mut here, true).missing_bed);
    assert_eq!(s.personal_spawn_dimension(), None);
    assert_eq!(s.saved_spawn_dimension(), None);

    // Java's forced point at an anchor works even at zero and spends nothing.
    s.set_spawn_point(cave, AT, [0.0; 2]);
    assert!(s.resolve_spawn(&mut here, true).position.is_some());
    here.set_block(AT, respawn_anchor(2));
    assert!(!s.set_spawn_anchor(cave, AT), "same GlobalPos keeps a forced point");
    assert!(s.resolve_spawn(&mut here, true).position.is_some());
    assert_eq!(here.get_block(AT), Some(respawn_anchor(2)));

    let mut here = world(garden);
    assert!(here.place_colored_bed(AT, IVec3::X, voxelcraft::color::DyeColor::Red));
    assert!(s.set_spawn_bed(Dimension::Overworld, AT));
    assert_eq!(s.saved_spawn_dimension(), None);
    assert!(s.set_spawn_bed(garden, AT));
    assert!(!s.set_spawn_bed(garden, AT));
    assert_eq!(s.saved_spawn_dimension(), Some(GARDEN));
    let by_bed = s.resolve_spawn(&mut here, true).position.unwrap();
    s.set_spawn_point(garden, AT + IVec3::X, [0.0; 2]);
    assert!(s.resolve_spawn(&mut here, true).position.is_some());
    assert_ne!(by_bed.floor().as_ivec3(), AT);
    s.set_spawn_bed(garden, AT);
    here.set_block(AT + IVec3::X, Block::AIR);
    assert!(s.resolve_spawn(&mut here, true).missing_bed);
    assert_eq!(s.personal_spawn_dimension(), None);

    // An execute source determines both targets even when no one is in its
    // level. Neither command needs to read terrain there.
    let mut overworld = world(Dimension::Overworld);
    let mut entities = Entities::new(7);
    let mut guest = PlayerSession::new(PlayerId(1), DVec3::ZERO);
    let players = vec![
        PlayerRef { name: "Ada".into(), selected: 0, session: &mut s },
        PlayerRef { name: "Bo".into(), selected: 0, session: &mut guest },
    ];
    let worlds = vec![LevelRef { dimension: Dimension::Overworld, world: &mut overworld, entities: &mut entities }];
    let rules = GameRules::default();
    let mut server = Server::new(players, Dimension::Overworld, worlds, &rules, 7);
    let op = PermissionLevel::Owners;
    for cmd in ["spawnpoint @a", "setworldspawn"] {
        assert!(!server.run(0, PermissionLevel::Moderators, cmd).errors.is_empty(), "{cmd}");
    }
    assert!(!server.run(1, op, "execute in the_end run setworldspawn").errors.is_empty());
    assert_eq!(server.changed_spawn, None);
    let reply = server.run(0, op, "spawnpoint @s -30000000 19999999 29999999");
    assert!(reply.errors.is_empty(), "{reply:?}");
    assert_eq!(server.players[0].session.spawn_point, Some(IVec3::new(-30_000_000, 19_999_999, 29_999_999)));
    let reply = server.run(0, op, &format!("execute in {GARDEN} run spawnpoint @a 8 64 8 450 -120"));
    assert!(reply.errors.is_empty(), "{reply:?}");
    let reply = server.run(0, op, &format!("execute in {CAVE} run setworldspawn 7 70 8 -45 30"));
    assert!(reply.errors.is_empty(), "{reply:?}");
    assert_eq!(server.world_spawn_dimension, cave);
    assert_eq!(server.changed_spawn, Some((IVec3::new(7, 70, 8), [-45.0, 30.0])));
    let reply = server.run_as_server(op, IVec3::ZERO, "setworldspawn ~1 ~ ~");
    assert!(reply.errors.is_empty(), "{reply:?}");
    assert_eq!(server.world_spawn_dimension, cave);
    assert_eq!(server.changed_spawn, Some((IVec3::new(8, 70, 8), [0.0; 2])));
    for cmd in ["spawnpoint @a 30000000 64 0", "setworldspawn 0 20000000 0", "setworldspawn 0 0 -30000001"] {
        assert!(!server.run(0, op, cmd).errors.is_empty(), "{cmd}");
    }
    assert_eq!(server.world_spawn_dimension, cave);
    drop(server);
    for target in [s, guest] {
        assert_eq!(target.personal_spawn_dimension(), Some(garden));
        assert_eq!(target.spawn_point, Some(AT));
        assert_eq!(target.spawn_angle, [90.0, -90.0]);
    }
    Registry::default().install();
}

#[test]
fn a_forced_point_uses_the_solidity_of_both_block_states() {
    let mut w = world(Dimension::Overworld);
    let mut s = player();
    w.set_block(AT, Block::LADDER);
    assert_eq!(w.get_block(AT), Some(Block::LADDER));
    s.set_spawn_point(Dimension::Overworld, AT, [0.0; 2]);
    assert_eq!(s.resolve_spawn(&mut w, true).position, Some(AT.as_dvec3() + DVec3::new(0.5, 0.1, 0.5)));
    let sign = voxelcraft::java_registry::block("oak_sign", "").unwrap();
    for obstruction in [sign, Block::WATER] {
        for pos in [AT, AT + IVec3::Y] {
            s.set_spawn_point(Dimension::Overworld, AT, [0.0; 2]);
            w.set_block(pos, obstruction);
            assert_eq!(w.get_block(pos), Some(obstruction));
            assert!(s.resolve_spawn(&mut w, true).missing_bed);
            assert_eq!(s.personal_spawn_dimension(), None);
            w.set_block(pos, Block::AIR);
        }
    }
}

#[test]
fn omitted_and_malformed_keys_do_not_mean_the_same_thing() {
    let mut s = player();
    s.spawn_anchor = Some(AT);
    s.restore_spawn_dimension(None);
    assert_eq!(s.personal_spawn_dimension(), Some(Dimension::Nether));
    s.restore_spawn_dimension(Some("minecraft:the_nether"));
    assert_eq!(s.personal_spawn_dimension(), Some(Dimension::Nether));
    assert_eq!(s.saved_spawn_dimension(), None);
    s.clear_spawn();
    s.spawn_bed = Some(AT);
    s.restore_spawn_dimension(None);
    assert_eq!(s.personal_spawn_dimension(), Some(Dimension::Overworld));
    s.clear_spawn();
    s.spawn_point = Some(AT);
    s.restore_spawn_dimension(None);
    assert_eq!(s.personal_spawn_dimension(), Some(Dimension::Overworld));
    for bad in ["", "not a level", "broken:../nether", "bad:/etc", "bad:foo/../bar"] {
        s.spawn_anchor = Some(AT);
        s.restore_spawn_dimension(Some(bad));
        assert_eq!(s.spawn_anchor, None, "{bad}");
        assert_eq!(s.personal_spawn_dimension(), None);
    }
    s.spawn_anchor = Some(IVec3::MAX);
    s.restore_spawn_dimension(Some("nether"));
    assert_eq!(s.personal_spawn_dimension(), None);
}
