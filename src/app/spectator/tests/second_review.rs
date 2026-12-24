//! What the second review of these gaps found: an entity too far to click,
//! the inside of a sulfur cube, a watched player who dies or goes to
//! another level, and the End's exit with a respawn anchor set.

use std::time::{Duration, Instant};

use glam::{DVec3, IVec3};

use super::opens::Opened;
use super::portals::{REFUSED, arrive, wait};
use super::{Camera, HOST, SEAT, World};
use crate::app::dimension::Arrival;
use crate::app::guest_travel::TripRoute;
use crate::app::{Container, Game, GameMode};
use crate::inventory::Stack;
use crate::world::block::Block;
use crate::world::end;
use crate::world::terrain::Dimension;
use voxelcraft::entity::decor::Decor;
use voxelcraft::entity::mounts::MOB_VEHICLE;
use voxelcraft::entity::targets::Key;
use voxelcraft::entity::{MobKind, PlayerId};
use voxelcraft::world::utilities::respawn_anchor;

/// Where a trip in these tests ends in the Nether.
const THERE: DVec3 = DVec3::new(40.5, 100.0, 24.5);

impl World {
    /// The seat's player as a LAN guest, who plays in a level of its own.
    fn guest(&mut self) -> PlayerId {
        let bot = self.game.agents.players.get_mut(&self.seat).unwrap();
        bot.lan_guest = true;
        bot.id
    }

    /// Where the guest is: its level and its feet.
    fn guest_at(&self) -> Option<(Dimension, DVec3)> {
        let (d, bot) = match self.game.agents.players.get(&self.seat) {
            Some(bot) => (self.game.dimension, bot),
            None => {
                let level = self.game.levels.iter().find(|l| l.players.contains_key(&self.seat))?;
                (level.dimension, &level.players[&self.seat])
            }
        };
        Some((d, bot.agent.session.player.pos))
    }

    fn guest_camera(&self) -> Option<Camera> {
        let all = self.game.all_profiles();
        all.into_iter().find(|(name, _)| **name == self.seat).and_then(|(_, b)| b.agent.session.camera)
    }

    /// Ticks the game until `ready`.
    #[track_caller]
    fn play_until(&mut self, what: &str, mut ready: impl FnMut(&mut Self) -> bool) {
        let until = Instant::now() + Duration::from_secs(120);
        while !ready(self) {
            assert!(Instant::now() < until, "{what}");
            stream(&mut self.game);
            self.game.tick();
            std::thread::sleep(Duration::from_millis(2));
        }
    }
}

/// What a frame does for the land in every level.
fn stream(game: &mut Game) {
    let at = game.session.player.pos;
    game.world.set_player_centers(&[at]);
    game.world.update_background();
}

/// `LocalPlayer.pick` takes the nearest entity before the block, up to the
/// block's 4.5, and `filterHitResult` makes one from 3 blocks on a miss: the
/// chest or portal behind it isn't clicked, has no outline and no crosshair.
#[test]
fn an_entity_too_far_to_click_hides_what_is_behind_it() {
    let mut w = World::new("too-far");
    for seat in [false, true] {
        let feet = if seat { SEAT } else { HOST };
        let behind = (feet + DVec3::new(4.0, 1.0, 0.0)).floor().as_ivec3();
        assert!(w.game.world.set_block(behind, Block::BARREL));
        for distance in [3.35, 3.25] {
            w.game.mobs.entities.mobs.clear();
            assert!(w.outlined(seat) && w.crosshair(seat), "{seat}: a barrel within reach");
            w.game.mobs.entities.spawn(MobKind::Zombie, feet + DVec3::X * distance);
            assert!(!w.outlined(seat) && !w.crosshair(seat), "{seat}: a zombie {distance} before it");
            assert_eq!(w.use_ahead(seat), Opened::Nothing, "{seat}: a zombie {distance} before it");
        }
        // Nor does the click see through what is that far.
        w.game.mobs.entities.mobs.clear();
        w.game.mobs.entities.spawn(MobKind::Zombie, feet + DVec3::X * 3.35);
        let name = w.seat.clone();
        assert_eq!(w.game.spectator_attack(seat.then_some(name.as_str())), Some(false));
        w.game.mobs.entities.mobs.clear();
        assert_eq!(w.use_ahead(seat), Opened::Slots(Container::Chest(behind)));
        w.close(seat);
    }
    let portal = (HOST + DVec3::new(4.0, 1.0, 0.0)).floor().as_ivec3();
    assert!(w.game.world.set_block(portal, Block::NETHER_PORTAL));
    w.game.mobs.entities.spawn(MobKind::Zombie, HOST + DVec3::X * 3.35);
    w.click();
    assert_eq!(w.message(), None);
    w.game.mobs.entities.mobs.clear();
    w.click();
    assert_eq!(w.message().as_deref(), Some(REFUSED));
}

impl World {
    fn crosshair(&self, seat: bool) -> bool {
        let who = seat.then_some(self.seat.as_str());
        let session = who.map_or(&self.game.session, |name| &self.game.agents.players[name].agent.session);
        self.game.spectator_crosshair(session, who)
    }
}

/// `SulfurCube.canBePickedFromInside`: not with a block in it.
#[test]
fn a_spectator_looks_out_of_a_cube_with_a_block() {
    let mut w = World::new("inside");
    let barrel = (HOST + DVec3::new(2.0, 1.0, 0.0)).floor().as_ivec3();
    assert!(w.game.world.set_block(barrel, Block::BARREL));
    let e = &mut w.game.mobs.entities;
    e.spawn(MobKind::SulfurCube, HOST + DVec3::Y * 1.3);
    let (min, max) = e.mobs[0].aabb();
    let eye = w.game.session.player.eye();
    assert!(min.cmplt(eye).all() && max.cmpgt(eye).all(), "{min}..{max} by {eye}");
    assert!(!w.crosshair(false), "the cube is what it looks at");
    let stone = Stack::new(Block::STONE, 1);
    let e = &mut w.game.mobs.entities;
    e.mobs[0].baby = false;
    assert!(e.sulfur_swallow(0, stone));
    assert!(w.crosshair(false));
    // From outside it is in the way as before.
    w.game.session.player.pos.x -= 1.5;
    assert!(!w.crosshair(false));
}

/// `DebugEntryLookingAtEntity` and `KeyboardHandler.copyRecreateCommand`
/// name whatever the crosshair stops at.
#[test]
fn f3_names_what_flies_and_falls() {
    let mut w = World::new("debug");
    let at = HOST + DVec3::new(1.5, 1.2, -0.5);
    // Gravel is distinct from a falling block's default sand state.
    w.game.world.set_falling_replica([(Block::GRAVEL, at, at)]);
    let feet = at + DVec3::new(0.5, 0.0, 0.5);
    assert_eq!(w.game.crosshair_entity(), Some(("minecraft:falling_block".into(), feet)));
    let (command, what) = w.game.recreate_for_test().expect("a command");
    let data = command.strip_prefix("/summon minecraft:falling_block 10.50 201.20 8.50 ").unwrap();
    let (tag, used) = voxelcraft::nbt::parse_compound_prefix(data).unwrap();
    assert_eq!(used, data.len());
    assert!(!tag.contains("UUID"));
    assert_eq!(what, "server-side entity");
    let reply = w.game.run_server_command(None, voxelcraft::agent::PermissionLevel::Owners, &command[1..]);
    assert!(reply.errors.is_empty(), "{:?}", reply.errors);
    let falling = w.game.world.falling_blocks();
    assert_eq!(falling.len(), 2);
    assert_eq!(falling[1].block, Block::GRAVEL);
}

/// `LevelRenderer.extractVisibleEntities`: nor the flames on it.
#[test]
fn a_burning_stand_has_no_flames_in_its_own_eyes() {
    let mut w = World::new("flames");
    w.game.mobs.entities.mobs.clear();
    let bare = w.drawn_through(None);
    let mut stand = Decor::dispensed_stand((HOST + DVec3::X * 2.0).floor().as_ivec3(), 0.0);
    stand.fire = 40;
    w.game.mobs.entities.decor.push(stand);
    assert_ne!(w.drawn_through(None), bare);
    assert_eq!(w.drawn_through(Some(Key::Decor(0))), bare);
}

/// Nor the item in a frame.
#[test]
fn a_frame_takes_its_item_out_of_its_own_view() {
    let mut w = World::new("frame");
    w.game.mobs.entities.mobs.clear();
    let bare = w.drawn_through(None);
    let mut frame = Decor::dispensed_stand((HOST + DVec3::X * 2.0).floor().as_ivec3(), 0.0);
    (frame.kind, frame.facing) = (voxelcraft::entity::decor::Kind::Frame { glow: false }, IVec3::X);
    frame.item = Some(Stack::new(voxelcraft::item::Item::DIAMOND, 1));
    w.game.mobs.entities.decor.push(frame);
    let shown = w.drawn_through(None);
    assert!(shown[0] > bare[0] && shown[1] > bare[1]);
    assert_eq!(w.drawn_through(Some(Key::Decor(0))), bare);
}

/// `Hud.getVehicleMaxHearts`: every living vehicle has its hearts, half its
/// greatest health rounded, thirty at the most.
#[test]
fn every_living_mount_shows_its_hearts() {
    let mut w = World::new("hearts");
    w.game.gamerules.set("locator_bar", "false").unwrap();
    for (kind, hearts) in [(MobKind::Pig, 5), (MobKind::Strider, 10), (MobKind::HappyGhast, 10)] {
        for seat in [false, true] {
            w.game.mobs.entities.mobs.clear();
            w.session(seat).player.vehicle = None;
            let bare = w.drawn(seat);
            // Far below, where no crosshair is on it.
            w.game.mobs.entities.spawn(kind, HOST - DVec3::Y * 40.0);
            w.game.mobs.entities.ensure_mob_ids();
            let uid = w.game.mobs.entities.mobs[0].uid;
            w.session(seat).player.vehicle = Some(MOB_VEHICLE | uid);
            assert_eq!(w.drawn(seat), bare + hearts * 6, "{seat} {kind:?}");
        }
    }
    // A horse's own health: 21.5 is 11 hearts.
    w.game.mobs.entities.mobs.clear();
    w.session(false).player.vehicle = None;
    let bare = w.drawn(false);
    w.game.mobs.entities.spawn(MobKind::Horse, HOST - DVec3::Y * 40.0);
    w.game.mobs.entities.ensure_mob_ids();
    let horse = &mut w.game.mobs.entities.mobs[0];
    let uid = horse.uid;
    for (health, hearts) in [(21.4, 10), (21.5, 11), (99.0, 30)] {
        w.game.mobs.entities.mobs[0].mount.as_mut().unwrap().max_health = health;
        w.session(false).player.vehicle = Some(MOB_VEHICLE | uid);
        assert_eq!(w.drawn(false), bare + hearts * 6, "{health}");
    }
}

/// `ServerPlayer.tick`: `camera.isAlive()`, so a view ends with the player
/// it is through.
#[test]
fn the_view_ends_when_the_player_dies() {
    for seat in [false, true] {
        let mut w = World::new(if seat { "dies-host" } else { "dies-seat" });
        let other = w.session(!seat);
        other.set_mode(GameMode::Creative);
        other.player.flying = true;
        let id = other.id;
        w.session(seat).camera = Some(Camera::Player(id));
        w.game.tick();
        assert_eq!(w.session(seat).camera, Some(Camera::Player(id)), "{seat}");
        let vitals = &mut w.session(!seat).vitals;
        (vitals.health, vitals.death) = (0.0, Some("died".into()));
        w.game.tick();
        assert_eq!(w.session(seat).camera, None, "{seat}");
    }
}

/// A guest in a level of its own isn't put where the host is in another.
/// `ServerPlayer.teleport` ends with `teleportSpectators`: who sees through
/// a player that goes to another level goes there too, with its own eyes.
#[test]
fn a_seat_watching_the_host_goes_along_with_them() {
    let mut w = World::new("along-host");
    let host = w.session(false);
    host.set_mode(GameMode::Creative);
    host.player.flying = true;
    w.session(true).camera = Some(Camera::Player(PlayerId::HOST));
    w.game.tick();
    assert!(w.session(true).player.pos.distance(HOST) < 1.0);
    assert!(w.game.switch_dimension(Dimension::Nether, Arrival::Command { pos: THERE }));
    w.play_until("the guest comes along", |w| {
        let Some((d, at)) = w.guest_at() else { return false };
        if d == Dimension::Overworld {
            assert!(at.distance(THERE) > 20.0, "taken to {at} in the Overworld");
        }
        d == Dimension::Nether
    });
    let (_, at) = w.guest_at().unwrap();
    assert!(at.distance(w.game.session.player.pos) < 4.0, "{at}");
    assert_eq!(w.guest_camera(), None);
}

/// The same the other way round, and between two guests' levels.
#[test]
fn the_host_goes_along_with_a_guest() {
    let mut w = World::new("along-guest");
    let id = w.guest();
    let guest = w.session(true);
    guest.set_mode(GameMode::Creative);
    guest.player.flying = true;
    w.game.session.camera = Some(Camera::Player(id));
    w.game.tick();
    let seat = w.seat.clone();
    w.game.depart_player(&seat, Dimension::Nether, TripRoute::At { pos: THERE });
    w.play_until("the host comes along", |w| w.game.dimension == Dimension::Nether && w.game.arrival.is_none());
    assert_eq!(w.game.session.camera, None);
    let at = w.game.session.player.pos;
    assert!(at.distance(THERE) < 4.0, "{at}");
    assert_eq!(w.guest_at().map(|g| g.0), Some(Dimension::Nether), "together again");

    // Not with one who left the game on the way.
    w.game.session.camera = Some(Camera::Player(id));
    w.game.tick();
    w.game.depart_player(&seat, Dimension::Overworld, TripRoute::At { pos: SEAT });
    w.game.tick();
    w.game.player_trips.clear();
    for _ in 0..3 {
        w.game.tick();
    }
    assert_eq!((w.game.session.camera, w.game.dimension), (None, Dimension::Nether));
}

/// A respawn anchor with `charges` in the Nether, on a floor of its own.
fn build_anchor(game: &mut Game, charges: u8) -> IVec3 {
    let i = game.open_level(Dimension::Nether);
    let world = &mut game.levels[i].world;
    let at = IVec3::new(24, 100, 24);
    wait("the Nether loads", || {
        world.set_player_centers(&[at.as_dvec3()]);
        world.update_background();
        world.ground_loaded(at, 4)
    });
    for x in -2..=2 {
        for z in -2..=2 {
            world.set_block(at + IVec3::new(x, -1, z), Block::STONE);
            for y in 0..3 {
                world.set_block(at + IVec3::new(x, y, z), Block::AIR);
            }
        }
    }
    assert!(world.set_block(at, respawn_anchor(charges)));
    at
}

/// `EndPortalBlock.getPortalDestination`: out of the End to the player's
/// respawn point, which is a charged anchor's too, without using a charge
/// (`findRespawnPositionAndUseSpawnBlock(false, ..)`).
#[test]
fn the_ends_exit_leads_to_a_respawn_anchor() {
    let mut w = World::new("anchor");
    let anchor = build_anchor(&mut w.game, 2);
    assert!(w.game.switch_dimension(Dimension::End, Arrival::Command { pos: end::SPAWN.as_dvec3() }));
    arrive(&mut w.game);
    let nether = |g: &Game| {
        let level = g.levels.iter().find(|l| l.dimension == Dimension::Nether);
        level.map_or(&g.world, |l| &l.world).get_block(anchor)
    };

    // A guest's.
    w.seat_to_end();
    w.guest();
    let guest = w.session(true);
    guest.spawn_anchor = Some(anchor);
    let seat = w.seat.clone();
    let cell = end::SPAWN + IVec3::new(6, 4, 0);
    assert!(w.game.world.set_block(cell, Block::END_PORTAL));
    w.game.agents.players.get_mut(&seat).unwrap().clicked_portal = Some(cell);
    assert!(w.game.take_portal_click(&seat));
    w.play_until("the guest arrives", |w| w.guest_at().is_some_and(|g| g.0 != Dimension::End));
    let (d, at) = w.guest_at().unwrap();
    assert_eq!(d, Dimension::Nether);
    assert!(at.distance(anchor.as_dvec3() + DVec3::splat(0.5)) < 2.5, "{at} by {anchor}");
    assert_eq!(nether(&w.game), Some(respawn_anchor(2)), "no charge is used");

    // The host's.
    w.game.session.spawn_anchor = Some(anchor);
    w.game.through_end_portal();
    assert_eq!(w.game.dimension, Dimension::Nether);
    arrive(&mut w.game);
    let at = w.game.session.player.pos;
    assert!(at.distance(anchor.as_dvec3() + DVec3::splat(0.5)) < 2.5, "{at} by {anchor}");
    assert_eq!(nether(&w.game), Some(respawn_anchor(2)), "no charge is used");
}

/// `TeleportTransition.missingRespawnBlock`: with the anchor empty, the
/// world spawn.
#[test]
fn the_ends_exit_leads_past_an_empty_anchor() {
    let mut w = World::new("empty-anchor");
    let anchor = build_anchor(&mut w.game, 0);
    assert!(w.game.switch_dimension(Dimension::End, Arrival::Command { pos: end::SPAWN.as_dvec3() }));
    arrive(&mut w.game);
    w.seat_to_end();
    w.guest();
    w.session(true).spawn_anchor = Some(anchor);
    let seat = w.seat.clone();
    let cell = end::SPAWN + IVec3::new(6, 4, 0);
    assert!(w.game.world.set_block(cell, Block::END_PORTAL));
    w.game.agents.players.get_mut(&seat).unwrap().clicked_portal = Some(cell);
    assert!(w.game.take_portal_click(&seat));
    w.play_until("the guest arrives", |w| w.guest_at().is_some_and(|g| g.0 != Dimension::End));
    assert_eq!(w.guest_at().unwrap().0, Dimension::Overworld);

    w.game.session.spawn_anchor = Some(anchor);
    w.game.through_end_portal();
    w.play_until("the host arrives", |w| w.game.arrival.is_none());
    assert_eq!(w.game.dimension, Dimension::Overworld);
}

/// A click while the ground of the last trip still loads takes nobody on
/// another, and one a guest made before it left isn't taken when it is back.
#[test]
fn a_portal_click_out_of_time_does_nothing() {
    let mut w = World::new("late");
    let portal = (HOST + DVec3::new(2.0, 1.0, 0.0)).floor().as_ivec3();
    assert!(w.game.world.set_block(portal, Block::END_PORTAL));
    let going = Some(Arrival::Command { pos: HOST });
    w.game.arrival = going;
    w.click();
    assert_eq!((w.game.dimension, w.game.arrival), (Dimension::Overworld, going));
    w.game.arrival = None;

    w.guest();
    let seat = w.seat.clone();
    let bot = w.game.agents.players.get_mut(&seat).unwrap();
    (bot.clicked_portal, bot.active) = (Some(portal), false);
    w.game.guest_portals();
    w.game.agents.players.get_mut(&seat).unwrap().active = true;
    w.game.guest_portals();
    assert!(w.game.player_trips.is_empty());
}

/// `setCamera(null)` by a portal and by the menu's teleport: the view turns
/// with the mouse again, not from where the other looked last.
#[test]
fn the_look_is_its_own_once_a_view_ends() {
    let mut w = World::new("own-look");
    let portal = (HOST + DVec3::new(2.0, 1.0, 0.0)).floor().as_ivec3();
    let seat = w.seat.clone();
    let steady = |w: &World| {
        let own = &w.game.session;
        let eased = [0.0, 0.5].map(|alpha| w.game.view_look(own, alpha));
        assert!(own.camera.is_none());
        assert_eq!(eased, [own.player.forward(); 2]);
        assert!((own.player.eye_height() - 1.62).abs() < 1e-6);
    };
    for by_portal in [false, true] {
        let camera = w.mob(MobKind::Creeper, false);
        w.game.session.camera = Some(camera);
        w.game.tick();
        assert!(w.game.session.player.spectated_eye.is_some());
        if by_portal {
            assert!(w.game.world.set_block(portal, Block::END_PORTAL));
            w.game.mobs.entities.mobs.clear();
            let p = &mut w.game.session.player;
            (p.pos, p.yaw, p.pitch) = (HOST, 0.0, 0.0);
            p.spectated_eye = Some(1.62);
            w.click();
            assert_eq!(w.game.dimension, Dimension::End);
        } else {
            w.game.spectator_teleport(None, &seat);
            assert_eq!(w.game.session.player.pos, SEAT);
        }
        w.game.turn_player(200.0, 0.0);
        steady(&w);
        if !by_portal {
            w.game.session.player.pos = HOST;
        }
    }
}
