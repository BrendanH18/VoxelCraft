//! What the second review of these gaps found: an entity too far to click,
//! the inside of a sulfur cube, what F3 names, a burning stand and the
//! hearts of a mount.

use glam::DVec3;

use super::opens::Opened;
use super::portals::REFUSED;
use super::{HOST, SEAT, World};
use crate::app::Container;
use crate::inventory::Stack;
use crate::world::block::Block;
use voxelcraft::entity::MobKind;
use voxelcraft::entity::decor::Decor;
use voxelcraft::entity::mounts::MOB_VEHICLE;
use voxelcraft::entity::targets::Key;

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
    w.game.world.set_falling_replica([(Block::SAND, at, at)]);
    let feet = at + DVec3::new(0.5, 0.0, 0.5);
    assert_eq!(w.game.crosshair_entity(), Some(("minecraft:falling_block".into(), feet)));
    let (command, what) = w.game.recreate_for_test().expect("a command");
    assert_eq!(command, "/summon minecraft:falling_block 10.50 201.20 8.50");
    assert_eq!(what, "server-side entity");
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
