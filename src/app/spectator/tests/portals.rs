//! A spectator's click on a portal (`ServerPlayerGameMode.useItemOn` of
//! Java 26.4.1). A LAN guest's are in `lan/spectator_tests.rs`.

use std::time::{Duration, Instant};

use glam::{DVec3, IVec3};

use super::{A, Camera, HOST, SEAT, World};
use crate::app::Game;
use crate::app::dimension::Arrival;
use crate::app::guest_travel::TripRoute;
use crate::world::block::Block;
use crate::world::end;
use crate::world::terrain::Dimension;
use voxelcraft::entity::MobKind;

pub(super) const REFUSED: &str = "Unable to teleport. The other side is not generated yet.";

/// The cell the host looks at.
fn ahead() -> IVec3 {
    (HOST + DVec3::new(2.0, 1.0, 0.0)).floor().as_ivec3()
}

pub(super) fn wait(what: &str, mut ready: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(120);
    while !ready() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The host's trip ends once its ground is in.
pub(super) fn arrive(game: &mut Game) {
    wait("the host arrives", || {
        game.world.set_player_centers(&[game.session.player.pos]);
        game.world.update_background();
        !game.update_arrival()
    });
}

/// A Nether portal in the Nether, near where the ones around `HOST` lead:
/// one of its blocks. The Nether runs in the background after this.
fn build_nether_portal(game: &mut Game) -> IVec3 {
    let i = game.open_level(Dimension::Nether);
    let world = &mut game.levels[i].world;
    let near = IVec3::new(1, 70, 1);
    wait("the Nether loads", || {
        world.set_player_centers(&[near.as_dvec3()]);
        world.update_background();
        world.ground_loaded(near, 16)
    });
    world.create_portal(near, true).expect("room for a portal");
    world.find_portal(near, 16).expect("the portal")
}

impl World {
    /// The host has reached the End. Send the seat there separately.
    pub(super) fn seat_to_end(&mut self) {
        let seat = &self.seat;
        self.game
            .with_player_level(seat, |g| {
                assert_eq!(g.dimension, Dimension::Overworld);
                g.depart_player(seat, Dimension::End, TripRoute::At { pos: end::SPAWN.as_dvec3() });
            })
            .unwrap();
        self.game.resolve_player_trips();
        assert!(self.game.agents.players.contains_key(seat));
    }

    pub(super) fn message(&self) -> Option<String> {
        self.game.view.bar.shown(0.0).map(|(text, _)| text.to_string())
    }

    pub(super) fn click(&mut self) {
        self.game.press(A::Use);
        self.game.use_button(false);
    }
}

/// Through a Nether portal only to one that is there already: nothing is
/// built for a spectator (`getExitPortal`), which reads why instead.
#[test]
fn a_nether_portal_takes_a_spectator_to_another() {
    let mut w = World::new("nether-portal");
    assert!(w.game.world.set_block(ahead(), Block::NETHER_PORTAL));
    assert!(w.game.spectator_crosshair(&w.game.session, None), "a crosshair on it");
    let creeper = w.mob(MobKind::Creeper, true);
    w.game.session.camera = Some(creeper);
    w.click();
    assert_eq!(w.message().as_deref(), Some(REFUSED));
    assert_eq!((w.game.dimension, w.game.arrival), (Dimension::Overworld, None));
    assert_eq!(w.game.session.camera, Some(creeper), "it goes on watching");

    let portal = build_nether_portal(&mut w.game);
    // `isAllowedToEnterPortal`: refused without a word, though its view is
    // its own again.
    w.game.gamerules.set("allow_entering_nether_using_portals", "false").unwrap();
    w.click();
    assert_eq!((w.game.dimension, w.game.arrival), (Dimension::Overworld, None));
    assert_eq!(w.game.session.camera, None);
    w.game.gamerules.set("allow_entering_nether_using_portals", "true").unwrap();
    w.game.session.camera = Some(Camera::Player(w.game.agents.players[&w.seat].id));
    w.click();
    assert_eq!(w.game.dimension, Dimension::Nether);
    assert_eq!(w.game.session.camera, None);
    arrive(&mut w.game);
    let at = w.game.session.player.pos;
    assert!(at.distance(portal.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)) < 3.0, "{at} by {portal}");
    assert!(w.game.owed_portals.is_empty());
}

/// Into the End without `createEndPlatform`, facing west; out of it to the
/// respawn point, without the credits.
#[test]
fn an_end_portal_takes_a_spectator_there_and_back() {
    let mut w = World::new("end-portal");
    assert!(w.game.world.set_block(ahead(), Block::END_PORTAL));
    w.game.wheel(0.0, 4.0);
    w.click();
    assert_eq!(w.game.dimension, Dimension::End);
    arrive(&mut w.game);
    let p = &w.game.session.player;
    assert_eq!(p.pos, end::SPAWN.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
    assert!((p.yaw - std::f32::consts::PI).abs() < 1e-6, "facing west");

    // A new `LocalPlayer` flies at the speed it begins with; a teleport
    // within the level doesn't make one.
    assert_eq!(p.fly_speed, 0.05);
    w.game.wheel(0.0, 4.0);
    w.seat_to_end();
    let seat = w.seat.clone();
    w.game.spectator_teleport(None, &seat);
    assert!((w.game.session.player.fly_speed - 0.07).abs() < 1e-6);
    // What was put on the platform since is still there the next time.
    let put = end::SPAWN + IVec3::new(2, 2, 2);
    assert!(w.game.world.set_block(put, Block::STONE));
    assert!(w.game.switch_dimension(Dimension::Overworld, Arrival::Command { pos: HOST }));
    arrive(&mut w.game);
    w.game.session.player.yaw = 0.0;
    w.click();
    assert_eq!(w.game.dimension, Dimension::End);
    arrive(&mut w.game);
    assert_eq!(w.game.world.get_block(put), Some(Block::STONE));

    let cell = end::SPAWN + IVec3::new(-2, 1, 0);
    assert!(w.game.world.set_block(cell, Block::END_PORTAL));
    w.click();
    assert!(w.game.credits.is_none());
    assert_eq!((w.game.dimension, w.game.arrival), (Dimension::Overworld, Some(Arrival::Respawn)));
}

/// A seat can enter the End on its own. The host and the seat each have
/// to take their own gateway, too.
#[test]
fn a_gateway_takes_the_host_and_a_seat() {
    let mut w = World::new("gateway");
    let seen = (SEAT + DVec3::new(2.0, 1.0, 0.0)).floor().as_ivec3();
    for portal in [Block::NETHER_PORTAL, Block::END_PORTAL] {
        assert!(w.game.world.set_block(seen, portal));
        w.game.press_pad(false, true);
        w.game.press_pad(false, false);
        w.game.drive_pads(0.05);
        w.game.guest_portals();
        assert_eq!(w.game.dimension, Dimension::Overworld);
        if portal == Block::NETHER_PORTAL {
            assert_eq!(w.session(true).player.pos, SEAT, "there is no exit portal yet");
        } else {
            assert_eq!(w.game.player_trips[0].to, Dimension::End);
        }
    }
    // In the Overworld a gateway without an exit leads nowhere.
    assert!(w.game.world.set_block(ahead(), Block::END_GATEWAY));
    w.click();
    assert_eq!((w.message().as_deref(), w.game.arrival), (Some(REFUSED), None));

    assert!(w.game.switch_dimension(Dimension::End, Arrival::Command { pos: end::SPAWN.as_dvec3() }));
    arrive(&mut w.game);
    // The command waits for one column. The portal waits for its whole
    // platform on both sides of the chunk boundary at z = 0.
    wait("the seat arrives through its portal", || {
        w.game.world.set_player_centers(&[end::SPAWN.as_dvec3()]);
        w.game.world.update_background();
        w.game.resolve_player_trips();
        w.game.agents.players.contains_key(&w.seat)
    });
    assert_eq!(w.session(true).player.pos, end::SPAWN.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
    w.game.session.player.pos = HOST;
    wait("the gateways load", || {
        w.game.world.set_player_centers(&[HOST]);
        w.game.world.update_background();
        w.game.world.ground_loaded(ahead(), 8)
    });
    let exit = IVec3::new(8, 220, 8);
    for (cell, seat) in [(ahead(), false), (seen, true)] {
        w.session(seat).player.pos = if seat { SEAT } else { HOST };
        w.session(seat).player.yaw = 0.0;
        assert!(w.game.world.set_block(cell, Block::END_GATEWAY));
        w.game.mobs.entities.fight.as_mut().unwrap().link_gateways(cell, exit);
    }
    w.click();
    assert!(matches!(w.game.arrival, Some(Arrival::Gateway { exit: to, .. }) if to == exit), "{:?}", w.game.arrival);
    arrive(&mut w.game);
    let there = w.game.world.gateway_arrival(exit);
    assert_eq!(w.game.session.player.pos, there);
    assert_eq!(w.session(true).player.pos, SEAT);
    w.game.press_pad(false, true);
    w.game.press_pad(false, false);
    w.game.drive_pads(0.05);
    w.game.guest_portals();
    assert_eq!(w.session(true).player.pos, there);
}
