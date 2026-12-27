//! What a spectator sees through another's eyes, and of itself.

use std::time::Instant;

use glam::{DVec3, IVec3};

use super::{A, Camera, HOST, SEAT, World};
use crate::app::GameMode;
use crate::inventory::Stack;
use crate::item::Item;
use crate::world::block::Block;
use voxelcraft::entity::MobKind;
use voxelcraft::entity::minecart::CartKind;
use voxelcraft::entity::mounts::MOB_VEHICLE;
use voxelcraft::simulation::effects::Effect;

impl World {
    fn ticks(&mut self, n: usize) {
        for _ in 0..n {
            self.game.tick();
            self.game.tick_views();
        }
    }

    /// How much the host's HUD (or the seat's) draws.
    pub(super) fn drawn(&mut self, seat: bool) -> usize {
        if !seat {
            return self.game.build_ui(Instant::now()).0.len();
        }
        let bot = &self.game.agents.players[&self.seat];
        self.game.follower_ui(&self.seat, bot, (1280, 720), Instant::now()).len()
    }

    pub(super) fn outlined(&self, seat: bool) -> bool {
        self.game.block_outline(seat.then_some(self.seat.as_str())).is_some()
    }

    /// The use button of the host (or the seat).
    fn hold_use(&mut self, seat: bool, pressed: bool) {
        if seat {
            self.game.press_pad(false, pressed);
        } else {
            self.game.use_button(pressed);
        }
    }
}

/// GameRenderer.shouldRenderBlockOutline reads the main hand of the
/// player whose view this is. A matching off-hand item is not enough.
#[test]
fn adventure_outlines_follow_each_views_selected_stack() {
    use voxelcraft::agent::item_argument::parse;

    let mut w = World::new("adventure-outline");
    w.game.body.actions.selected = 1;
    w.game.agents.players.get_mut(&w.seat).unwrap().agent.selected = 3;
    let pick = parse(r#"wooden_pickaxe[can_break={blocks:"stone"}]"#).unwrap();
    let dirt = parse(r#"dirt[can_place_on={blocks:"stone"}]"#).unwrap();
    for (seat, at) in [(false, HOST), (true, SEAT)] {
        let ahead = (at + DVec3::new(3.0, 1.0, 0.0)).floor().as_ivec3();
        assert!(w.game.world.set_block(ahead, Block::STONE));
        let s = w.session(seat);
        s.set_mode(GameMode::Adventure);
        s.inventory.offhand = Some(pick);
        s.inventory.slots[1] = Some(pick);
        s.inventory.slots[3] = None;
    }
    assert!(w.outlined(false));
    assert!(!w.outlined(true), "the seat's selected slot is empty");
    w.session(true).inventory.slots[3] = Some(dirt);
    assert!(w.outlined(true), "can_place_on");
    w.session(false).inventory.slots[1] = Some(parse(r#"stick[can_break={blocks:"sand"}]"#).unwrap());
    assert!(!w.outlined(false), "can_break does not match");
    assert!(w.outlined(true), "the host's stack has no effect on the seat");
}

/// LocalPlayer.pick takes the entity before the block, even when it is
/// beyond entity reach and the pick becomes a miss.
#[test]
fn a_nearer_entity_hides_the_block_in_every_view() {
    let mut w = World::new("covered-outline");
    for (seat, at) in [(true, SEAT), (false, HOST)] {
        w.session(seat).set_mode(GameMode::Survival);
        let behind = (at + DVec3::new(4.0, 1.0, 0.0)).floor().as_ivec3();
        assert!(w.game.world.set_block(behind, Block::STONE));
        assert!(w.outlined(seat));
        for distance in [2.0, 3.5] {
            w.game.mobs.entities.spawn(MobKind::Zombie, at + DVec3::X * distance);
            assert!(!w.outlined(seat), "{seat}: zombie at {distance}");
            w.game.mobs.entities.mobs.clear();
        }
        let other = w.session(!seat);
        let home = other.player.pos;
        other.player.pos = at + DVec3::X * 2.0;
        other.set_mode(GameMode::Survival);
        assert!(!w.outlined(seat), "{seat}: another player");
        w.session(!seat).set_mode(GameMode::Spectator);
        assert!(w.outlined(seat), "{seat}: spectators don't cover a block");
        w.session(!seat).player.pos = home;
        let size = w.game.world.border.size();
        w.game.world.border.set_size(20.0);
        assert!(!w.outlined(seat), "{seat}: outside the world border");
        w.game.world.border.set_size(size);
        w.game.show_hud = false;
        assert!(!w.outlined(seat), "{seat}: hidden HUD");
        w.game.show_hud = true;
        assert!(w.outlined(seat));
    }
}

#[test]
fn holding_scaffolding_hides_a_mob_behind_the_frame_in_both_views() {
    use voxelcraft::world::scaffolding::SCAFFOLDING;

    let mut w = World::new("scaffolding-outline");
    w.game.body.actions.selected = 1;
    w.game.agents.players.get_mut(&w.seat).unwrap().agent.selected = 3;
    for (seat, at, slot) in [(false, HOST, 1), (true, SEAT, 3)] {
        let ahead = (at + DVec3::new(2.0, 1.0, 0.0)).floor().as_ivec3();
        w.game.world.set_block(ahead - IVec3::Y, Block::STONE);
        w.game.world.set_block(ahead, SCAFFOLDING);
        w.game.mobs.entities.spawn(MobKind::Zombie, at + DVec3::X * 3.0);
        let player = w.session(seat);
        player.set_mode(GameMode::Survival);
        player.inventory.slots[slot] = None;
        assert!(!w.outlined(seat), "the eye sees through the frame");
        w.session(seat).inventory.slots[slot] = Some(Stack::new(Item::SCAFFOLDING, 1));
        assert!(w.outlined(seat), "the held item gives the frame a full outline");
    }
}

/// `Camera.tickFov` asks the player the view is through
/// (`AbstractClientPlayer.getFieldOfViewModifier`): its speed, its drawn bow
/// and its spyglass, but not its flight, which nobody is told of.
#[test]
fn the_view_through_a_player_widens_and_narrows_with_them() {
    let mut w = World::new("player-fov");
    for seat in [false, true] {
        let other = w.session(!seat);
        other.set_mode(GameMode::Creative);
        other.player.flying = true;
        other.vitals.effects.add(Effect::Speed, 1, 9999);
        other.inventory.slots[0] = Some(Stack::new(Item::BOW, 1));
        other.inventory.slots[1] = Some(Stack::new(Item::ARROW, 9));
        let id = other.id;
        w.session(seat).camera = Some(Camera::Player(id));
        w.ticks(20);
        let fast = 1.2;
        assert!((w.fov(seat) - fast).abs() < 1e-3, "{seat}: Speed II, {}", w.fov(seat));
        w.hold_use(!seat, true);
        w.ticks(40);
        assert!((w.fov(seat) - fast * 0.85).abs() < 1e-3, "{seat}: a full draw, {}", w.fov(seat));
        w.hold_use(!seat, false);
        w.ticks(2);
        w.session(!seat).inventory.slots[0] = Some(Stack::new(Item::SPYGLASS, 1));
        w.hold_use(!seat, true);
        w.ticks(20);
        assert!((w.fov(seat) - 0.1).abs() < 1e-3, "{seat}: a spyglass, {}", w.fov(seat));
        // Behind them, it only shows how fast they are.
        if !seat {
            w.game.press(A::TogglePerspective);
            w.ticks(20);
            assert!((w.fov(false) - fast).abs() < 1e-3, "{}", w.fov(false));
            w.game.press(A::TogglePerspective);
            w.game.press(A::TogglePerspective);
        }
        w.hold_use(!seat, false);
        let own = w.session(seat);
        (own.camera, own.player.spectated_eye) = (None, None);
        w.ticks(20);
        assert!((w.fov(seat) - 1.1).abs() < 1e-3, "{seat}: its own flight, {}", w.fov(seat));
        let other = w.session(!seat);
        other.vitals.effects.clear();
        other.set_mode(GameMode::Spectator);
        other.player.pos = SEAT;
    }
}

/// `Hud.extractHotbarAndDecorations` for a spectator, with its own eyes and
/// through another's: no hotbar, item's name, health, food, armour, air or
/// experience. A crosshair only in first person, on what can be used.
#[test]
fn a_spectators_screen_stays_bare() {
    let mut w = World::new("hud");
    // Its dots come and go with the way the view looks.
    w.game.gamerules.set("locator_bar", "false").unwrap();
    for seat in [false, true] {
        w.ticks(1);
        let bare = w.drawn(seat);
        let s = w.session(seat);
        for slot in &mut s.inventory.slots[..9] {
            *slot = Some(Stack::new(Item::STICK, 5));
        }
        s.inventory.offhand = Some(Stack::new(Item::SHIELD, 1));
        s.vitals.health = 3.0;
        s.vitals.air = 2.0;
        s.vitals.xp.level = 7;
        w.ticks(2);
        assert_eq!(w.drawn(seat), bare, "{seat}: by itself");
        let id = w.session(!seat).id;
        for camera in [Camera::Player(id), w.mob(MobKind::Pig, seat)] {
            w.session(seat).camera = Some(camera);
            w.ticks(1);
            assert_eq!(w.drawn(seat), bare, "{seat}: through {camera:?}");
        }
        w.game.mobs.entities.mobs.clear();
        let at = if seat { SEAT } else { HOST };
        let s = w.session(seat);
        s.camera = None;
        (s.player.pos, s.player.yaw, s.player.pitch) = (at, 0.0, 0.0);
        s.player.spectated_eye = None;
        let ahead = (at + DVec3::new(2.0, 1.0, 0.0)).floor().as_ivec3();
        assert!(w.game.world.set_block(ahead, Block::FURNACE));
        assert_eq!(w.drawn(seat), bare + 2 * 6, "{seat}: the crosshair's two bars");
        let name = w.seat.clone();
        for first in [false, false, true] {
            if seat {
                let bot = w.game.agents.players.get_mut(&name).unwrap();
                bot.camera.cycle();
            } else {
                w.game.press(A::TogglePerspective);
            }
            assert_eq!(w.drawn(seat), if first { bare + 2 * 6 } else { bare }, "{seat}: not from outside");
        }
        assert!(w.game.world.set_block(ahead, Block::AIR));
    }
}

/// `Hud.extractVehicleHealth` goes by the camera's player, whatever the
/// game mode: the hearts of the horse whoever is seen through rides.
#[test]
fn a_watched_riders_horse_has_its_hearts() {
    let mut w = World::new("horse-hearts");
    for seat in [false, true] {
        let bare = w.drawn(seat);
        w.game.mobs.entities.spawn(MobKind::Horse, HOST + DVec3::X * 20.0);
        w.game.mobs.entities.ensure_mob_ids();
        let horse = w.game.mobs.entities.mobs.last_mut().unwrap();
        horse.mount.as_mut().unwrap().max_health = 24.0;
        let vehicle = MOB_VEHICLE | horse.uid;
        let other = w.session(!seat);
        other.set_mode(GameMode::Creative);
        other.player.vehicle = Some(vehicle);
        let id = other.id;
        assert_eq!(w.drawn(seat), bare);
        w.session(seat).camera = Some(Camera::Player(id));
        assert_eq!(w.drawn(seat), bare + 12 * 6, "{seat}: twelve hearts");
        w.session(seat).camera = Some(Camera::Entity(vehicle));
        assert_eq!(w.drawn(seat), bare, "{seat}: a horse shows no hearts of its own");
        w.session(seat).camera = None;
        let other = w.session(!seat);
        other.player.vehicle = None;
        other.set_mode(GameMode::Spectator);
        w.game.mobs.entities.mobs.clear();
    }
}

/// `GameRenderer.shouldRenderBlockOutline`: what can be looked into or gone
/// through, with nothing before it. Another player's eyes outline any block
/// and a mob's none.
#[test]
fn a_spectator_sees_an_outline_on_what_it_can_use() {
    let mut w = World::new("outline");
    for seat in [false, true] {
        let at = if seat { SEAT } else { HOST };
        let ahead: IVec3 = (at + DVec3::new(2.0, 1.0, 0.0)).floor().as_ivec3();
        for (block, shown) in [
            (Block::STONE, false),
            (Block::BARREL, true),
            (Block::NETHER_PORTAL, true),
            (Block::END_PORTAL, true),
            (Block::END_GATEWAY, true),
        ] {
            assert!(w.game.world.set_block(ahead, block));
            assert_eq!(w.outlined(seat), shown, "{seat} {block:?}");
        }
        w.game.mobs.entities.spawn_cart(CartKind::Chest, at + DVec3::new(1.2, 1.2, 0.0));
        assert!(!w.outlined(seat), "{seat}: a cart before it");
        w.game.mobs.entities.minecarts.clear();
        assert!(w.game.world.set_block(ahead, Block::STONE));
        let id = w.session(!seat).id;
        let pig = w.mob(MobKind::Pig, !seat);
        for (camera, shown) in [(Camera::Player(id), true), (pig, false)] {
            w.session(seat).camera = Some(camera);
            assert_eq!(w.outlined(seat), shown, "{seat} {camera:?}");
        }
        w.session(seat).camera = None;
        w.game.mobs.entities.mobs.clear();
        w.session(!seat).player.pitch = 0.0;
        assert!(w.game.world.set_block(ahead, Block::AIR));
    }
}
