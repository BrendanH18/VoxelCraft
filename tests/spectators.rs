//! v1.14 Track 9: what a spectator does without commands: the click that
//! sees through an entity (Java 26.4.1's `Minecraft.pick`,
//! `ServerGamePacketListenerImpl.handleAttack` and `ServerPlayer.attack`)
//! and the menu's teleport (`handleTeleportToEntityPacket`). See
//! `docs/verification/2026-12-22-v1.14-track-9-keys-debug-spectators.md`.
use std::sync::Arc;

use glam::{DVec3, IVec3};
use voxelcraft::commands::riding::Camera;
use voxelcraft::commands::{LevelRef, Output, PlayerRef, Server};
use voxelcraft::entity::minecart::CartKind;
use voxelcraft::entity::mounts::MOB_VEHICLE;
use voxelcraft::entity::{Entities, MobKind, PlayerId};
use voxelcraft::rules::{GameMode, GameRules};
use voxelcraft::session::PlayerSession;
use voxelcraft::simulation::survival::Vitals;
use voxelcraft::world::World;
use voxelcraft::world::block::Block;
use voxelcraft::world::chunk::ChunkData;
use voxelcraft::world::terrain::{Dimension, Generator};

use Dimension::{Nether, Overworld};

/// Ada looks along +X from here; Bo stands in the Nether and Di beside her.
const ADA: DVec3 = DVec3::new(4.5, 150.0, 8.5);
const BO: DVec3 = DVec3::new(-20.5, 90.0, 4.5);
const DI: DVec3 = DVec3::new(4.5, 150.0, 2.5);

struct Game {
    overworld: World,
    nether: World,
    here: Entities,
    there: Entities,
    rules: GameRules,
    players: Vec<(&'static str, PlayerSession)>,
}

fn sky(dimension: Dimension) -> World {
    let mut saved = rustc_hash::FxHashMap::default();
    saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    World::new_headless(Arc::new(Generator::for_dimension(1, dimension)), saved, 2)
}

impl Game {
    fn new() -> Self {
        let mut overworld = sky(Overworld);
        for _ in 0..10_000 {
            overworld.update(ADA);
            if overworld.is_loaded(IVec3::new(8, 150, 8)) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(overworld.is_loaded(IVec3::new(8, 150, 8)));
        let mut players = vec![
            ("Ada", PlayerSession::new(PlayerId::HOST, ADA)),
            ("Bo", PlayerSession::new(PlayerId(1), BO)),
            ("Di", PlayerSession::new(PlayerId(3), DI)),
        ];
        for (_, s) in &mut players {
            (s.player.yaw, s.player.pitch) = (0.0, 0.0);
        }
        players[0].1.set_mode(GameMode::Spectator);
        Self {
            overworld,
            nether: sky(Nether),
            here: Entities::new(1),
            there: Entities::new(1),
            rules: GameRules::default(),
            players,
        }
    }

    fn with<R>(&mut self, f: impl FnOnce(&mut Server) -> R) -> (R, Vec<Output>) {
        let players =
            self.players.iter_mut().map(|(name, session)| PlayerRef { name: name.to_string(), selected: 0, session });
        let levels = vec![
            LevelRef { dimension: Overworld, world: &mut self.overworld, entities: &mut self.here },
            LevelRef { dimension: Nether, world: &mut self.nether, entities: &mut self.there },
        ];
        let mut server = Server::new(players.collect(), Overworld, levels, &self.rules, 7);
        server.player_levels = vec![(Overworld, true), (Nether, true), (Overworld, true)];
        let r = f(&mut server);
        (r, std::mem::take(&mut server.outputs))
    }

    fn click(&mut self) -> bool {
        self.with(|s| s.spectator_click(0)).0
    }

    fn ada(&mut self) -> &mut PlayerSession {
        &mut self.players[0].1
    }

    fn uid(&mut self, kind: MobKind) -> u32 {
        self.here.ensure_mob_ids();
        self.here.mobs.iter().find(|m| m.kind == kind).expect("the mob").uid
    }

    /// One tick of what Ada sees through.
    fn follow(&mut self) {
        self.players[0].1.follow_camera(&self.overworld, &self.here, |_| None, false);
    }

    /// Puts a mob with its body across Ada's eye level, `ahead` of her.
    fn mob(&mut self, kind: MobKind, ahead: f64) {
        self.here.spawn(kind, ADA + DVec3::X * ahead);
    }
}

#[test]
fn a_click_sees_through_the_nearest_entity_in_reach() {
    let mut g = Game::new();
    assert!(!g.click(), "nothing is there");
    g.mob(MobKind::Zombie, 2.8);
    g.mob(MobKind::Creeper, 2.0);
    // Its head is a little under the eye.
    g.ada().player.pitch = -0.2;
    assert!(g.click());
    let creeper = g.uid(MobKind::Creeper);
    assert_eq!(g.ada().camera, Some(Camera::Entity(MOB_VEHICLE | creeper)));
    // `ServerPlayer.tick`: with it from then on, until sneaking.
    let (world, here, ada) = (&g.overworld, &g.here, &mut g.players[0].1);
    ada.follow_camera(world, here, |_| None, false);
    assert_eq!(ada.player.pos, ADA + DVec3::X * 2.0);
    assert!(ada.player.spectated_eye.is_some());
    ada.follow_camera(world, here, |_| None, true);
    assert_eq!((ada.camera, ada.player.spectated_eye, ada.player.spectated_from), (None, None, None));
}

/// `ProjectileUtil.getEntityHitResult` leaves out the camera entity, in
/// whose head the look starts: the next click goes on to what is ahead.
#[test]
fn a_click_goes_on_from_one_entity_to_the_next() {
    let mut g = Game::new();
    g.mob(MobKind::Creeper, 2.0);
    g.mob(MobKind::Zombie, 4.0);
    for m in &mut g.here.mobs {
        (m.yaw, m.body_yaw, m.head_yaw, m.head_pitch) = (0.0, 0.0, 0.0, 0.0);
    }
    let [creeper, zombie] =
        [MobKind::Creeper, MobKind::Zombie].map(|kind| Some(Camera::Entity(MOB_VEHICLE | g.uid(kind))));
    g.ada().player.pitch = -0.2;
    assert!(g.click());
    assert_eq!(g.ada().camera, creeper);
    g.follow();
    assert!(g.click(), "the zombie before the creeper's eyes");
    assert_eq!(g.ada().camera, zombie);
    g.follow();
    assert!(!g.click(), "nothing but the zombie itself");
    assert_eq!(g.ada().camera, zombie);
}

/// The same through a player, who isn't in their own way either.
#[test]
fn a_click_goes_on_from_a_player() {
    let mut g = Game::new();
    g.players[2].1.player.pos = ADA + DVec3::X * 2.0;
    assert!(g.click());
    assert_eq!(g.ada().camera, Some(Camera::Player(PlayerId(3))));
    g.ada().player.pos = ADA + DVec3::X * 2.0;
    assert!(!g.click(), "nothing but Di");
    assert_eq!(g.ada().camera, Some(Camera::Player(PlayerId(3))));
    g.mob(MobKind::Zombie, 4.0);
    assert!(g.click());
    let zombie = g.uid(MobKind::Zombie);
    assert_eq!(g.ada().camera, Some(Camera::Entity(MOB_VEHICLE | zombie)));
}

/// `getEntityHitResult` passes over what shares the camera's root vehicle.
#[test]
fn a_rider_looks_past_its_mount() {
    let mut g = Game::new();
    g.mob(MobKind::Spider, 2.0);
    g.mob(MobKind::Skeleton, 2.0);
    let [spider, skeleton] = [MobKind::Spider, MobKind::Skeleton].map(|kind| MOB_VEHICLE | g.uid(kind));
    let rider = g.here.mobs.iter_mut().find(|m| m.kind == MobKind::Skeleton).unwrap();
    rider.pos.y += 0.6;
    (rider.yaw, rider.body_yaw, rider.head_yaw, rider.head_pitch) = (0.0, 0.0, 0.0, -1.4);
    for (riding, below) in [(Some(spider), None), (None, Some(spider))] {
        g.here.mobs.iter_mut().find(|m| m.kind == MobKind::Skeleton).unwrap().riding = riding;
        g.ada().camera = Some(Camera::Entity(skeleton));
        g.follow();
        assert_eq!(g.click(), below.is_some(), "{riding:?}");
        assert_eq!(g.ada().camera, Some(Camera::Entity(below.unwrap_or(skeleton))));
    }
}

/// `entityInteractionRange` is 3 blocks, for a spectator too, and a block
/// in the way stops the look (`Minecraft.pick`).
#[test]
fn a_click_stops_at_blocks_and_at_reach() {
    let mut g = Game::new();
    g.mob(MobKind::Zombie, 4.0);
    assert!(!g.click(), "out of reach");
    let mut g = Game::new();
    g.mob(MobKind::Zombie, 2.8);
    let wall = (ADA + DVec3::new(1.5, 1.0, 0.0)).floor().as_ivec3();
    assert!(g.overworld.set_block(wall, Block::STONE));
    assert!(!g.click(), "behind stone");
    g.overworld.set_block(wall, Block::AIR);
    assert!(g.click());
}

/// A spectator sees through players, but not other spectators
/// (`Player.isPickable`), and through carts; items aren't clicked.
#[test]
fn players_and_carts_can_be_seen_through() {
    let mut g = Game::new();
    g.players[2].1.player.pos = ADA + DVec3::X * 2.0;
    g.players[2].1.set_mode(GameMode::Spectator);
    assert!(!g.click(), "another spectator");
    g.players[2].1.set_mode(GameMode::Survival);
    assert!(g.click());
    assert_eq!(g.ada().camera, Some(Camera::Player(PlayerId(3))));

    let mut g = Game::new();
    g.here.spawn_cart(CartKind::Rideable, ADA + DVec3::new(1.5, 1.3, 0.0));
    assert!(g.click());
    let cart = g.here.minecarts[0].id;
    assert_eq!(g.ada().camera, Some(Camera::Entity(cart)));

    // Nobody else's click does this, nor a dead spectator's.
    for (mode, health) in [(GameMode::Creative, 20.0), (GameMode::Spectator, 0.0)] {
        let mut g = Game::new();
        g.mob(MobKind::Zombie, 2.0);
        g.ada().set_mode(mode);
        g.ada().vitals = Vitals::restore(health, 15.0, None);
        assert!(!g.click(), "{mode:?} at {health}");
        assert!(g.ada().camera.is_none());
    }
}

/// `isWithinBounds`: nothing beyond the world border answers.
#[test]
fn a_click_ends_at_the_world_border() {
    let mut g = Game::new();
    g.mob(MobKind::Zombie, 2.0);
    g.overworld.border.set_center(DVec3::ZERO.x, DVec3::ZERO.z);
    g.overworld.border.set_size(10.0);
    assert!(!g.click(), "the zombie stands at x 6.5, outside");
    g.overworld.border.set_size(20.0);
    assert!(g.click());
}

/// The menu's teleport: to where the player stands and looks, in any
/// level, letting go of what was seen through.
#[test]
fn the_teleport_goes_to_a_player_in_any_level() {
    let mut g = Game::new();
    g.mob(MobKind::Zombie, 2.0);
    assert!(g.click());
    (g.players[2].1.player.yaw, g.players[2].1.player.pitch) = (1.0, 0.5);
    let (went, outputs) = g.with(|s| s.spectator_teleport(0, "Di"));
    assert!(went);
    assert!(!outputs.iter().any(|o| matches!(o, Output::Travel(..))));
    let ada = g.ada();
    assert_eq!((ada.player.pos, ada.camera), (DI, None));
    assert!((ada.player.yaw - 1.0).abs() < 1e-5 && (ada.player.pitch - 0.5).abs() < 1e-5);

    let (went, outputs) = g.with(|s| s.spectator_teleport(0, "Bo"));
    assert!(went);
    let travel =
        outputs.iter().find_map(|o| if let Output::Travel(id, to, at) = *o { Some((id, to, at)) } else { None });
    assert_eq!(travel, Some((PlayerId::HOST, Nether, BO)));

    // Not to oneself, to nobody, or for a player who isn't spectating.
    for (who, name) in [(0, "Ada"), (0, "Nobody"), (2, "Ada")] {
        let (went, outputs) = g.with(|s| s.spectator_teleport(who, name));
        assert!(!went && outputs.is_empty(), "{who} to {name}");
    }
    assert_eq!(g.players[2].1.player.pos, DI);
}

/// `LivingEntity.getViewYRot`: the view is along the mob's head, which can
/// be turned from its body, and down or up with it.
#[test]
fn the_view_is_along_the_head() {
    let mut g = Game::new();
    g.mob(MobKind::Zombie, 2.0);
    assert!(g.click());
    let zombie = &mut g.here.mobs[0];
    (zombie.yaw, zombie.body_yaw) = (1.0, 1.0);
    (zombie.head_yaw, zombie.head_pitch) = (0.5, -0.25);
    let at = zombie.pos;
    let Game { overworld: world, here, players, .. } = &mut g;
    let ada = &mut players[0].1;
    ada.follow_camera(world, here, |_| None, false);
    assert_eq!(ada.player.pos, at);
    let (yaw, pitch) = (ada.player.yaw.rem_euclid(std::f32::consts::TAU), ada.player.pitch);
    assert!((yaw - 1.5).abs() < 1e-4 && (pitch + 0.25).abs() < 1e-4, "{yaw} {pitch}");
    ada.follow_camera(world, here, |_| None, true);
    assert_eq!(ada.camera, None, "sneaking lets go");
}

/// `Player.view_forward` turns the shorter way between two ticks.
#[test]
fn the_view_turns_with_what_is_seen_through() {
    let mut g = Game::new();
    let p = &mut g.ada().player;
    (p.yaw, p.pitch) = (0.1, 0.0);
    assert_eq!(p.view_forward(0.5), p.forward());
    p.spectated_from = Some([std::f32::consts::TAU - 0.1, 0.0]);
    assert!(p.view_forward(0.5).abs_diff_eq(glam::Vec3::X, 1e-5), "{:?}", p.view_forward(0.5));
    assert!(p.view_forward(1.0).abs_diff_eq(p.forward(), 1e-5));
}

/// Java's client lets a polar bear's box and eyes rise as it rears
/// (`PolarBear.getDefaultDimensions`): the click finds the raised half, and
/// the view through it is from where its eyes are.
#[test]
fn a_rearing_polar_bear_is_seen_and_seen_through_at_its_height() {
    let mut g = Game::new();
    g.mob(MobKind::PolarBear, 2.0);
    assert!(!g.click(), "Ada looks over a bear on four legs");
    let rear = |g: &mut Game, animation: f32| {
        let s = g.here.mobs[0].polar_bear.as_mut().unwrap();
        (s.standing, s.animation) = (animation > 0.0, animation);
    };
    rear(&mut g, 6.0);
    assert!(g.click());
    let bear = g.uid(MobKind::PolarBear);
    assert_eq!(g.ada().camera, Some(Camera::Entity(MOB_VEHICLE | bear)));
    g.follow();
    let reared = g.ada().player.spectated_eye.unwrap();
    rear(&mut g, 0.0);
    g.follow();
    let level = g.ada().player.spectated_eye.unwrap();
    assert!((reared - 2.0 * level).abs() < 1e-9, "{reared} and {level}");
}

/// v1.14 leftovers, second review: a respawn and a return to the game make
/// a new `ServerPlayer`, whose camera is itself.
#[test]
fn a_new_body_sees_with_its_own_eyes() {
    let mut g = Game::new();
    g.mob(MobKind::Zombie, 2.0);
    assert!(g.click());
    g.follow();
    g.ada().respawn(ADA, 0.0, false);
    assert_eq!((g.ada().camera, g.ada().player.pos), (None, ADA));

    let mut agent = voxelcraft::agent::Agent::new(ADA);
    agent.session.set_mode(GameMode::Spectator);
    agent.session.camera = Some(Camera::Entity(MOB_VEHICLE | g.uid(MobKind::Zombie)));
    agent.session.follow_camera(&g.overworld, &g.here, |_| None, false);
    assert!(agent.session.player.spectated_eye.is_some());
    agent.disconnect(&g.overworld, &mut g.here);
    assert_eq!((agent.session.camera, agent.session.player.spectated_eye), (None, None));
}
