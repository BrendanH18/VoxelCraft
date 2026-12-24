//! A spectator at the keyboard, on a controller seat and at the CLI, in a
//! world that is open. A LAN guest's are in `lan/spectator_tests.rs`.

use std::path::PathBuf;

use glam::DVec3;

use super::menu::Icon;
use super::*;
use crate::app::keys::{Action as A, Input};
use crate::app::server::tests::{cli_request, open_test_server};
use voxelcraft::entity::mounts::MOB_VEHICLE;

/// The host "Host" and a controller seat, both spectators, high in the
/// same air.
struct World {
    game: Game,
    seat: String,
    dir: PathBuf,
}

const HOST: DVec3 = DVec3::new(8.5, 200.0, 8.5);
const SEAT: DVec3 = DVec3::new(8.5, 200.0, 4.5);

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl World {
    fn new(name: &str) -> Self {
        let (mut game, dir) = open_test_server(&format!("spectator-{name}"));
        game.server = None;
        game.lan.profile = "Host".into();
        game.console.echo = false;
        game.mouse_grabbed = true;
        game.virtual_pad("none");
        let seat = game.agents.players.keys().next().expect("the seat's player").clone();
        let mut world = Self { game, seat, dir };
        for (who, at) in [(None, HOST), (Some(()), SEAT)] {
            let s = world.session(who.is_some());
            s.set_mode(GameMode::Spectator);
            s.player.pos = at;
            (s.player.yaw, s.player.pitch) = (0.0, 0.0);
        }
        let until = Instant::now() + std::time::Duration::from_secs(60);
        while !world.game.world.column_loaded(8, 8) {
            assert!(Instant::now() < until, "the land loads");
            world.game.world.set_player_centers(&[HOST]);
            world.game.world.update_background();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        world
    }

    fn session(&mut self, seat: bool) -> &mut PlayerSession {
        match seat {
            false => &mut self.game.session,
            true => &mut self.game.agents.players.get_mut(&self.seat).unwrap().agent.session,
        }
    }

    /// A tick, and what the views make of it, as in a frame.
    fn tick(&mut self) {
        self.game.tick();
        self.game.tick_views();
    }

    /// The field-of-view modifier of the host's view (or the seat's).
    fn fov(&self, seat: bool) -> f32 {
        let view = if seat { &self.game.agents.players[&self.seat].view } else { &self.game.view };
        view.fov.at(1.0)
    }

    /// A mob right before the host (or the seat's player), its head a
    /// little under their eyes.
    fn mob(&mut self, kind: MobKind, seat: bool) -> Camera {
        let at = if seat { SEAT } else { HOST };
        self.session(seat).player.pitch = -0.2;
        let entities = &mut self.game.mobs.entities;
        entities.spawn(kind, at + DVec3::X * 2.0);
        entities.ensure_mob_ids();
        Camera::Entity(MOB_VEHICLE | entities.mobs.last().unwrap().uid)
    }

    /// The feet of the host's view (or the seat's).
    fn view_feet(&self, seat: bool, alpha: f64) -> DVec3 {
        if seat {
            return self.game.view_feet(&self.game.agents.players[&self.seat].agent, alpha);
        }
        self.game.view_eye(alpha) - DVec3::Y * self.game.session.player.eye_height()
    }

    /// The names on the host's open menu.
    fn slots(&self) -> Vec<String> {
        let list = self.game.tab_entries();
        let shown = self.game.spectator.bar.shown(&list, Instant::now()).expect("an open menu");
        shown.items.iter().map(|i| i.as_ref().map_or(String::new(), |i| i.name.to_string())).collect()
    }
}

/// `Minecraft.startAttack`, `ServerPlayer.tick` and `Camera`: the click
/// sees through a creeper, first person has its effect (which F4 turns
/// off), and sneaking lets go.
#[test]
fn the_attack_button_sees_through_until_sneaking() {
    let mut w = World::new("click");
    let creeper = w.mob(MobKind::Creeper, false);
    let health = w.game.mobs.entities.mobs[0].health;
    w.game.press(A::Attack);
    assert_eq!(w.game.session.camera, Some(creeper));
    assert_eq!(w.game.mobs.entities.mobs[0].health, health, "it isn't hit");
    w.game.tick();
    w.game.spectator_frame();
    assert!(w.game.session.player.pos.distance(HOST + DVec3::X * 2.0) < 0.5);
    assert_eq!(w.game.spectator_effect(), Some(Effect::Creeper));
    w.game.hide_seen_through();
    assert_eq!(w.game.mobs.entities.seen_through, Some(Key::Mob(0)));
    // `GameRenderer.togglePostEffect`, and `checkEntityPostEffect` when the
    // perspective changes.
    w.game.press(A::SpectatorEffects);
    assert_eq!(w.game.spectator_effect(), None);
    w.game.press(A::TogglePerspective);
    w.game.spectator_frame();
    assert_eq!(w.game.spectator_effect(), None, "not from behind");
    w.game.hide_seen_through();
    assert_eq!(w.game.mobs.entities.seen_through, None);
    w.game.press(A::TogglePerspective);
    w.game.press(A::TogglePerspective);
    w.game.spectator_frame();
    assert_eq!(w.game.spectator_effect(), Some(Effect::Creeper));
    // The mouse doesn't turn the creeper.
    let yaw = w.game.session.player.yaw;
    w.game.turn_player(1.0, 0.0);
    assert_eq!(w.game.session.player.yaw, yaw);

    let sneak = w.game.settings.keys.get(A::Sneak);
    w.game.keys.insert(sneak);
    w.game.tick();
    assert!(w.game.session.camera.is_none());
    assert_eq!(w.game.spectator_effect(), None);
}

/// `Camera.alignWithEntity`: the view goes with what it is through between
/// the ticks too, as the picture of it does, for the host and a seat, and
/// from a mob, a cart and a player.
#[test]
fn the_view_moves_smoothly_with_what_is_seen_through() {
    use voxelcraft::entity::minecart::{CartKind, Minecart};
    let mut w = World::new("smooth");
    let step = DVec3::X * 0.4;
    for seat in [false, true] {
        w.mob(MobKind::Creeper, seat);
        let creeper = w.game.mobs.entities.mobs.len() - 1;
        let cart = 9001 + u32::from(seat);
        w.game.mobs.entities.minecarts.push(Minecart::new(cart, CartKind::Rideable, HOST + DVec3::Y * 9.0));
        let entity = MOB_VEHICLE | w.game.mobs.entities.mobs[creeper].uid;
        for (camera, height) in [(Camera::Entity(entity), 1.445), (Camera::Entity(cart), 0.595)] {
            w.session(seat).camera = Some(camera);
            w.game.tick();
            w.game.tick();
            let at = HOST + DVec3::Y * 5.0;
            let e = &mut w.game.mobs.entities;
            match e
                .vehicle_key(match camera {
                    Camera::Entity(id) => id,
                    _ => unreachable!(),
                })
                .unwrap()
            {
                Key::Mob(i) => (e.mobs[i].previous_pos, e.mobs[i].pos) = (at, at + step),
                Key::Cart(i) => (e.minecarts[i].previous_pos, e.minecarts[i].pos) = (at, at + step),
                _ => unreachable!(),
            }
            for alpha in [0.0, 0.25, 1.0] {
                let feet = w.view_feet(seat, alpha);
                assert!(feet.distance(at + step * alpha) < 1e-4, "{seat} {camera:?} {alpha}: {feet}");
            }
            let eye = w.session(seat).player.eye_height();
            assert!((eye - height).abs() < 1e-3, "{eye}");
        }
    }
    // The host through the seat's player.
    let id = w.session(true).id;
    w.session(true).camera = None;
    w.session(false).camera = Some(Camera::Player(id));
    w.game.tick();
    let seat = w.seat.clone();
    let agent = &mut w.game.agents.players.get_mut(&seat).unwrap().agent;
    (agent.previous_pos, agent.session.player.pos) = (SEAT, SEAT + step);
    assert!(w.view_feet(false, 0.25).distance(SEAT + step * 0.25) < 1e-4);
}

/// `LocalPlayer.applyInput` and `aiStep` (`isControlledCamera`): the keys
/// don't move who sees through another, and `Camera.tickFov` doesn't widen
/// that view as its own flying does.
#[test]
fn held_keys_and_flying_stay_out_of_the_view_through_another() {
    let mut w = World::new("held");
    for seat in [false, true] {
        for _ in 0..12 {
            w.tick();
        }
        assert!((w.fov(seat) - 1.1).abs() < 1e-3, "flying");
        let camera = w.mob(MobKind::Creeper, seat);
        w.session(seat).camera = Some(camera);
        for key in [A::Forward, A::Jump, A::Sprint] {
            let key = w.game.settings.keys.get(key);
            w.game.keys.insert(key);
        }
        let name = w.seat.clone();
        for _ in 0..12 {
            let agent = &mut w.game.agents.players.get_mut(&name).unwrap().agent;
            let input = voxelcraft::player::MoveInput { forward: 1.0, jump: true, sprint: true, ..Default::default() };
            agent.hold(input, false, false);
            let at = w.game.mobs.entities.mobs.last().unwrap().pos;
            w.tick();
            // The creeper falls after the host's turn and before the seat's.
            let now = w.game.mobs.entities.mobs.last().unwrap().pos;
            let feet = w.session(seat).player.pos;
            assert!(feet.distance(at).min(feet.distance(now)) < 1e-6, "{seat}: {feet} by {at}");
        }
        assert!((w.fov(seat) - 1.0).abs() < 1e-3);
        w.game.keys.clear();
        w.session(seat).camera = None;
    }
}

/// `LocatorBar.extractRenderState`: no dot for who the view is from.
#[test]
fn the_locator_bar_leaves_out_who_is_seen_through() {
    use voxelcraft::waypoints::player_uuid;
    let mut w = World::new("locator");
    assert_eq!(w.game.host_bar_view().own, player_uuid("Host"));
    w.game.session.camera = Some(Camera::Player(w.game.agents.players[&w.seat].id));
    assert_eq!(w.game.host_bar_view().own, player_uuid(&w.seat));
    let camera = w.mob(MobKind::Creeper, false);
    w.game.session.camera = Some(camera);
    let mob = w.game.mobs.entities.mobs.last_mut().unwrap();
    mob.uuid = Uuid::random(3, 4);
    assert_eq!(w.game.host_bar_view().own, Uuid::random(3, 4));
}

/// Through a player: from where their eyes are now (`getEyeHeight` of the
/// pose), with nothing of them in the way of the crosshair, the outline or
/// the hitboxes.
#[test]
fn a_player_seen_through_is_not_in_the_way() {
    use crate::app::debug::entries::{Entry, Status};
    let mut w = World::new("through");
    let seat = w.session(true);
    seat.set_mode(GameMode::Creative);
    seat.player.flying = true;
    seat.player.pos = HOST + DVec3::X * 2.0;
    let id = seat.id;
    w.game.press(A::Attack);
    assert_eq!(w.game.session.camera, Some(Camera::Player(id)));
    w.game.tick();
    assert!(w.game.session.player.pos.distance(HOST + DVec3::X * 2.0) < 0.5);
    assert_eq!(w.game.crosshair_entity(), None, "F3 names what is ahead, not the player");
    let chest = (w.game.session.player.pos + DVec3::new(2.0, 1.0, 0.0)).floor().as_ivec3();
    assert!(w.game.world.set_block(chest, crate::world::block::Block::CHEST));
    assert!(w.game.spectator_crosshair(&w.game.session, None));

    // `EntityHitboxDebugRenderer`: not the camera's own box in first person.
    w.game.debug.entries.set(Entry::HITBOXES, Status::AlwaysOn);
    assert_eq!(w.game.player_boxes_drawn(), 0);
    w.game.press(A::TogglePerspective);
    assert_eq!(w.game.player_boxes_drawn(), 1);

    // Crouching: `Pose.CROUCHING`'s eyes are at 1.27.
    w.session(true).player.pose = voxelcraft::entity::model::PlayerPose::Crouching;
    w.game.tick();
    assert!((w.game.session.player.eye_height() - 1.27).abs() < 1e-6, "{}", w.game.session.player.eye_height());
}

/// `GameRenderer.checkEntityPostEffect`.
#[test]
fn only_four_mobs_have_eyes_of_their_own() {
    for (kind, id) in [
        (MobKind::Creeper, Some("minecraft:creeper")),
        (MobKind::Spider, Some("minecraft:spider")),
        (MobKind::CaveSpider, Some("minecraft:spider")),
        (MobKind::Enderman, Some("minecraft:invert")),
        (MobKind::Zombie, None),
    ] {
        assert_eq!(Effect::of(kind).map(Effect::id), id, "{kind:?}");
    }
}

/// `MouseHandler.onScroll`: the flying speed without a menu, the slots
/// with one; `handleKeybinds`: hotbar keys and Select On Hotbar.
#[test]
fn the_wheel_and_the_hotbar_keys_belong_to_the_spectator() {
    let mut w = World::new("wheel");
    let slot = w.game.body.actions.selected;
    w.game.wheel(0.0, 2.0);
    assert!((w.game.session.player.fly_speed - 0.06).abs() < 1e-6);
    w.game.wheel(0.0, -100.0);
    assert_eq!(w.game.session.player.fly_speed, 0.0);
    w.game.wheel(0.0, 100.0);
    assert_eq!(w.game.session.player.fly_speed, 0.2);

    w.game.on_press(Input::Mouse(winit::event::MouseButton::Middle));
    assert_eq!(w.slots()[..2], ["Teleport to Player", "Teleport to Team Member"]);
    w.game.wheel(0.0, -1.0);
    assert_eq!(w.game.session.player.fly_speed, 0.2, "the open menu has the wheel");
    // Nobody to go to and no team: only Close Menu can be chosen.
    let list = w.game.tab_entries();
    assert_eq!(w.game.spectator.bar.shown(&list, Instant::now()).unwrap().selected, Some(8));
    w.game.press(A::SpectatorHotbar);
    assert!(!w.game.spectator.bar.is_open());
    assert_eq!(w.game.body.actions.selected, slot, "no hotbar slot was selected");

    // Another game mode has its hotbar back, and Java's flying speed.
    w.game.press(A::Hotbar1);
    w.game.set_mode(GameMode::Creative);
    w.game.spectator_frame();
    assert!(!w.game.spectator.bar.is_open());
    assert_eq!(w.game.session.player.fly_speed, 0.05);
    w.game.press(A::Hotbar4);
    assert_eq!(w.game.body.actions.selected, 3);
    w.game.press(A::SpectatorHotbar);
    assert!(!w.game.spectator.bar.is_open());
}

/// The menu, from the keys to the other player.
#[test]
fn the_menu_goes_to_a_player_and_through_a_team() {
    let mut w = World::new("menu");
    let seat = w.seat.clone();
    w.session(true).set_mode(GameMode::Survival);
    (w.session(true).player.yaw, w.session(true).player.pitch) = (1.0, 0.25);
    w.game.scoreboard.add_team("red").color = Some(voxelcraft::scoreboard::TeamColor::Red);
    assert!(w.game.scoreboard.join(&seat, "red"));
    for _ in 0..3 {
        w.game.press(A::Hotbar1);
    }
    assert_eq!(w.slots()[..2], [seat.as_str(), ""]);
    w.game.press(A::Hotbar1);
    w.game.press(A::Hotbar1);
    let s = &w.game.session;
    assert_eq!(s.player.pos, SEAT);
    assert!((s.player.yaw - 1.0).abs() < 1e-5 && (s.player.pitch - 0.25).abs() < 1e-5);

    // The team's page: its name, its colour under a player's face.
    w.game.spectator.bar.close();
    w.game.session.player.pos = HOST;
    for key in [A::Hotbar2, A::Hotbar2, A::Hotbar2] {
        w.game.press(key);
    }
    let list = w.game.tab_entries();
    let shown = w.game.spectator.bar.shown(&list, Instant::now()).unwrap();
    let icon = Icon::Team(Some(voxelcraft::scoreboard::TeamColor::Red), &seat);
    assert_eq!(shown.items[0].as_ref().map(|i| i.icon), Some(icon));
    for _ in 0..4 {
        w.game.press(A::Hotbar1);
    }
    assert_eq!(w.game.session.player.pos, SEAT);
}

/// `Hud.extractHotbarAndDecorations`: no hotbar or hearts, and no
/// crosshair but on a chest (`canRenderCrosshairForSpectator`).
#[test]
fn the_screen_of_a_spectator_is_bare() {
    let mut w = World::new("bare");
    let drawn = |w: &mut World| w.game.build_ui(Instant::now()).0.len();
    let bare = drawn(&mut w);
    assert!(!w.game.spectator_crosshair(&w.game.session, None));
    let chest = (HOST + DVec3::new(2.0, 1.0, 0.0)).floor().as_ivec3();
    assert!(w.game.world.set_block(chest, crate::world::block::Block::CHEST));
    assert!(w.game.world.chest(chest).is_some());
    assert!(w.game.spectator_crosshair(&w.game.session, None));
    assert_eq!(drawn(&mut w), bare + 2 * 6, "two bars");
    w.game.world.set_block(chest, crate::world::block::Block::STONE);
    assert!(!w.game.spectator_crosshair(&w.game.session, None));
    assert_eq!(drawn(&mut w), bare);
    // The menu shows, and then the hotbar of a player who isn't one.
    w.game.press(A::Hotbar1);
    assert!(drawn(&mut w) > bare);
    w.game.set_mode(GameMode::Survival);
    assert!(drawn(&mut w) > bare);
}

/// The seat's buttons: RT sees through, LB and RB open and move along the
/// menu, LT uses it.
#[test]
fn a_controller_seat_spectates_too() {
    let mut w = World::new("seat");
    let creeper = w.mob(MobKind::Creeper, true);
    w.game.press_pad(true, true);
    w.game.drive_pads(0.05);
    assert_eq!(w.session(true).camera, Some(creeper));
    assert!(w.game.session.camera.is_none(), "only that player");
    let seat = w.seat.clone();
    w.game.session.set_mode(GameMode::Survival);
    let selected = w.game.agents.players[&seat].agent.selected;
    // Open, Teleport to Player, use it, the first player, use that.
    for next in [Some(true), Some(true), None, Some(true), None] {
        match next {
            Some(right) => w.game.press_pad_hotbar(right),
            None => w.game.press_pad(false, true),
        }
        w.game.drive_pads(0.05);
    }
    assert_eq!(w.session(true).player.pos, HOST);
    assert!(w.session(true).camera.is_none());
    assert_eq!(w.game.agents.players[&seat].agent.selected, selected);
    assert!(w.game.pads.spectator_bar(&seat).is_some_and(Bar::is_open));
    w.session(true).set_mode(GameMode::Survival);
    w.game.spectator_frame();
    assert!(!w.game.pads.spectator_bar(&seat).is_some_and(Bar::is_open));
}

/// A CLI agent's `attack` is the same click.
#[test]
fn an_agent_sees_through_with_attack() {
    let mut w = World::new("agent");
    w.game.agents.cheats = true;
    w.game.allow_commands = true;
    cli_request(&mut w.game, "gamemode spectator");
    let missed = cli_request(&mut w.game, "attack");
    assert_eq!(missed["error"], "nothing to see through within reach");
    let agent = &mut w.game.agents.players.get_mut("Agent").unwrap().agent.session;
    assert_eq!(agent.mode, GameMode::Spectator);
    (agent.player.pos, agent.player.yaw, agent.player.pitch) = (SEAT, 0.0, -0.2);
    let zombie = w.mob(MobKind::Zombie, true);
    assert_eq!(cli_request(&mut w.game, "attack")["ok"], true);
    assert_eq!(w.game.agents.players["Agent"].agent.session.camera, Some(zombie));
}

/// Hardcore's Spectate World (`PERFORM_RESPAWN`) leads to all of this.
#[test]
fn spectate_world_leads_to_a_spectator() {
    let mut w = World::new("hardcore");
    w.game.hardcore = true;
    w.game.session.set_mode(GameMode::Survival);
    w.game.session.vitals = crate::simulation::survival::Vitals::restore(0.0, 0.0, None);
    w.game.respawn_from_death();
    assert_eq!(w.game.session.mode, GameMode::Spectator);
    assert!(w.game.session.player.flying && w.game.session.player.noclip);
    w.game.press(A::Hotbar1);
    assert!(w.game.spectator.bar.is_open());
}

/// `ServerPlayer.updateInvisibilityStatus` and `Entity.isInvisibleTo`.
#[test]
fn only_spectators_see_spectators() {
    let mut w = World::new("ghosts");
    let ghost = w.session(true);
    for (viewer, seen) in [(GameMode::Survival, false), (GameMode::Creative, false), (GameMode::Spectator, true)] {
        assert_eq!(shows_to(ghost, viewer), seen, "{viewer:?}");
    }
    ghost.set_mode(GameMode::Adventure);
    assert!(shows_to(ghost, GameMode::Survival));
}

/// The camera a guest is told of is the one its host holds.
#[test]
fn a_camera_crosses_the_wire() {
    let mut w = World::new("wire");
    let s = w.session(false);
    assert_eq!(camera_json(s), None);
    s.player.spectated_eye = Some(1.44);
    for camera in [Camera::Player(PlayerId(3)), Camera::Entity(MOB_VEHICLE | 7)] {
        s.camera = Some(camera);
        assert_eq!(camera_from_json(&camera_json(s).unwrap()), Some((camera, Some(1.44))));
    }
    // What has no number of its own is only known to be something.
    s.camera = Some(Camera::Holder(Uuid(99)));
    let told = camera_from_json(&camera_json(s).unwrap()).unwrap();
    assert!(matches!(told, (Camera::Holder(_), Some(_))));
    for bad in [json!(null), json!(7), json!([1])] {
        assert_eq!(camera_from_json(&bad), None);
    }
    assert_eq!(camera_from_json(&json!({"entity": 5, "eye": 1e9})), Some((Camera::Entity(5), None)));
}

/// `Entity.push`: a spectator's `noPhysics` lets them through a cart, at the
/// keyboard and at a seat alike.
#[test]
fn nobody_spectating_pushes_a_cart() {
    let mut w = World::new("carts");
    for (seat, at) in [(false, HOST), (true, SEAT)] {
        for (mode, pushes) in [(GameMode::Spectator, false), (GameMode::Creative, true)] {
            let s = w.session(seat);
            s.set_mode(mode);
            s.player.flying = true;
            s.player.pos = at;
            let side = at + DVec3::X * 0.5;
            let id = w.game.mobs.entities.spawn_cart(voxelcraft::entity::minecart::CartKind::Rideable, side);
            w.game.tick();
            let cart = w.game.mobs.entities.cart_mut(id).unwrap();
            assert!(cart.pos.y < side.y, "it falls");
            assert_eq!(cart.pos.x > side.x, pushes, "seat {seat}, {mode:?}: {}", cart.pos);
            w.game.mobs.entities.minecarts.clear();
        }
    }
}

mod opens;
mod passing;
mod portals;
mod second_review;
mod sight;
