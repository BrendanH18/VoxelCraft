//! What a spectator's click sees through besides mobs, carts and players:
//! everything Java 26.4.1's `Entity.isPickable` says yes for. A LAN guest's
//! is in `lan/spectator_tests.rs`.

use glam::{DVec3, IVec3, Vec3};

use super::{A, HOST, SEAT, World};
use crate::app::Game;
use crate::world::block::Block;
use voxelcraft::entity::Rng;
use voxelcraft::entity::fireball::Fireball;
use voxelcraft::entity::passing::Passing;
use voxelcraft::entity::targets::Key;
use voxelcraft::entity::thrown::{Kind, Thrown};
use voxelcraft::entity::tnt::PrimedTnt;
use voxelcraft::spectating;

/// A thing with its middle about `at`, alone in the level.
fn put(game: &mut Game, key: Key, at: DVec3) {
    clear(game);
    let e = &mut game.mobs.entities;
    let feet = at - DVec3::Y * 0.5;
    let charge = |kind| Thrown::dispensed(kind, at, DVec3::X, 0.05, 0.0, &mut Rng::new(1));
    match key {
        Key::Tnt(_) => e.tnt.push(PrimedTnt::new(feet, DVec3::ZERO, 4.0)),
        Key::Crystal(_) => {
            e.crystals.spawn(feet, None, true, false);
        }
        Key::Passing(Passing::Fireball(_)) => e.fireballs.push(Fireball::large(at, DVec3::X)),
        Key::Passing(Passing::Bullet(_)) => {
            let place = [at.x, at.y, at.z, at.x, at.y, at.z];
            e.apply_replica_extras(&serde_json::json!({"shulker_bullets": [place]}));
        }
        // The second of the two, behind a snowball nothing picks.
        Key::Passing(Passing::Thrown(_)) => e.thrown.extend([charge(Kind::Snowball), charge(Kind::WindCharge)]),
        Key::Passing(Passing::Falling(_)) => {
            let corner = feet - DVec3::new(0.5, 0.0, 0.5);
            game.world.set_falling_replica([(Block::SAND, corner, corner)]);
        }
        // Its body starts 2.5 before it.
        Key::Passing(Passing::Dragon(_)) => {
            e.wild_dragons.spawn(feet + DVec3::X * 2.5, 0.0);
        }
        _ => unreachable!(),
    }
}

fn clear(game: &mut Game) {
    let e = &mut game.mobs.entities;
    e.tnt.clear();
    e.crystals.list.clear();
    e.fireballs.clear();
    e.shulker_bullets.clear();
    e.thrown.clear();
    e.wild_dragons.dragons.clear();
    game.world.set_falling_replica([]);
}

const ALL: [Key; 7] = [
    Key::Tnt(0),
    Key::Crystal(0),
    Key::Passing(Passing::Fireball(0)),
    Key::Passing(Passing::Bullet(0)),
    Key::Passing(Passing::Thrown(1)),
    Key::Passing(Passing::Falling(0)),
    Key::Passing(Passing::Dragon(0)),
];

impl World {
    /// The attack button of the host (or the seat).
    fn attack(&mut self, seat: bool) {
        if !seat {
            self.game.press(A::Attack);
            return;
        }
        for pressed in [true, false] {
            self.game.press_pad(true, pressed);
            self.game.drive_pads(0.05);
        }
    }

    /// What the host (or the seat) sees through.
    fn through(&self, seat: bool) -> Option<Key> {
        let bot = &self.game.agents.players[&self.seat];
        let session = if seat { &bot.agent.session } else { &self.game.session };
        crate::app::spectator::watched(session, &self.game.world, &self.game.mobs.entities)
    }

    /// How much of a view through `through` is entities, the blocks among
    /// them and their shadows.
    pub(super) fn drawn_through(&mut self, through: Option<Key>) -> [usize; 3] {
        let e = &mut self.game.mobs.entities;
        e.seen_through = through;
        // From over 3.5 blocks: nearer, Java hides what was just thrown.
        let camera = HOST - DVec3::X * 2.0;
        let mesh = e.mesh(&self.game.world.maps, camera, Vec3::X, 100.0, 0.0, 1.0);
        let entities = mesh.boxes().len() + mesh.skinned().len() + mesh.expanded().len() + mesh.translucent().len();
        let distance = voxelcraft::entity::draw_distance::DrawDistance::fog_only(64.0);
        let blocks = self.game.block_models(1.0, camera, &distance, through).len();
        let casters = crate::app::shadow_casters(&self.game.world, std::iter::empty(), 1.0, through);
        [entities, blocks, casters.len()]
    }
}

/// `ServerGamePacketListenerImpl.handleSpectatorAction` for each of them:
/// the view goes to its eyes and along with it, leaves it out, and is the
/// spectator's own again once it is gone.
#[test]
fn a_click_sees_through_whatever_the_crosshair_stops_at() {
    let mut w = World::new("passing");
    w.game.gamerules.set("spawn_mobs", "false").unwrap();
    for seat in [false, true] {
        let start = if seat { SEAT } else { HOST };
        w.session(!seat).player.pos = start + DVec3::new(-3.0, 20.0, 0.0);
        for key in ALL {
            clear(&mut w.game);
            w.game.mobs.entities.mobs.clear();
            let mut others = w.drawn_through(None);
            w.session(seat).player.pos = start;
            (w.session(seat).player.yaw, w.session(seat).player.pitch) = (0.0, 0.0);
            put(&mut w.game, key, start + DVec3::new(2.4, 1.62, 0.0));
            let all = w.drawn_through(None);
            if let Key::Passing(Passing::Thrown(i)) = key {
                // The snowball before it.
                let charges = w.game.mobs.entities.thrown.split_off(i);
                others = w.drawn_through(None);
                w.game.mobs.entities.thrown.extend(charges);
            }
            assert_ne!(all, others, "{key:?} is drawn");
            w.attack(seat);
            assert_eq!(w.through(seat), Some(key), "{seat}");
            assert_eq!(w.drawn_through(Some(key)), others, "{seat} {key:?}: not in its own view");
            for _ in 0..2 {
                let place = |w: &World| {
                    spectating::placement(&w.game.world, &w.game.mobs.entities, key)
                        .unwrap_or_else(|| panic!("{key:?}"))
                };
                let before = place(&w);
                w.game.tick();
                let after = place(&w);
                let own = &w.session(seat).player;
                // It moves after the host's turn and before the seat's.
                let off = own.pos.distance(before.pos).min(own.pos.distance(after.pos));
                assert!(off < 1e-6, "{seat} {key:?}: {} by {} or {}", own.pos, before.pos, after.pos);
                assert!((own.eye_height() - after.eye_height).abs() < 1e-6, "{seat} {key:?}");
            }
            clear(&mut w.game);
            w.game.tick();
            assert_eq!(w.session(seat).camera, None, "{seat} {key:?}: gone");
        }
    }
}

/// `LevelRenderer.extractVisibleEntities`: what a frame holds is drawn with
/// the frame, so neither shows in the view from it.
#[test]
fn a_frame_seen_through_takes_its_item_along() {
    use voxelcraft::item::Item;
    let mut w = World::new("frame");
    let e = &mut w.game.mobs.entities;
    e.mobs.clear();
    let wall = (HOST + DVec3::new(3.0, 1.0, 0.0)).floor().as_ivec3();
    assert!(w.game.world.set_block(wall, Block::STONE));
    let others = w.drawn_through(None);
    let sword = Item::from_name("diamond sword");
    w.game.place_scripted_decor(wall, IVec3::NEG_X, Item::ITEM_FRAME, sword);
    let all = w.drawn_through(None);
    assert_eq!((all[0] > others[0], all[1]), (true, others[1] + 1), "the frame and its item");
    assert_eq!(w.drawn_through(Some(Key::Decor(0))), others);
}

/// `Entity.isPickable` and `Projectile.getPickRadius`: a crosshair passes
/// through a snowball, a blaze's fireball and an arrow, and finds a wind
/// charge up to a block beside it.
#[test]
fn only_what_is_pickable_can_be_seen_through() {
    let mut w = World::new("pickable");
    let at = HOST + DVec3::new(2.0, 1.62, 0.0);
    let e = &mut w.game.mobs.entities;
    let thrown = |kind, at| Thrown::dispensed(kind, at, DVec3::X, 0.05, 0.0, &mut Rng::new(1));
    e.thrown.push(thrown(Kind::Snowball, at));
    e.fireballs.push(Fireball::new(at, DVec3::X));
    w.attack(false);
    assert_eq!(w.game.session.camera, None);
    w.game.mobs.entities.thrown.push(thrown(Kind::BreezeWindCharge, at + DVec3::Y * 1.2));
    w.attack(false);
    assert_eq!(w.game.session.camera, None, "too far to the side");
    w.game.mobs.entities.thrown.push(thrown(Kind::BreezeWindCharge, at + DVec3::Y * 1.1));
    w.attack(false);
    assert_eq!(w.through(false), Some(Key::Passing(Passing::Thrown(2))));
}

/// The view ends by itself when sand lands and when TNT blows up, and stays
/// with the right one while others of its list go.
#[test]
fn the_view_ends_with_what_it_is_through() {
    let mut w = World::new("ends");
    let under: IVec3 = (HOST + DVec3::new(2.0, 0.0, 0.0)).floor().as_ivec3();
    assert!(w.game.world.set_block(under, Block::STONE));
    let at = (under + IVec3::Y).as_dvec3() + DVec3::Y * 0.4;
    let far = at + DVec3::Y * 60.0;
    w.game.world.set_falling_replica([(Block::SAND, far, far), (Block::SAND, at, at)]);
    w.attack(false);
    assert_eq!(w.through(false), Some(Key::Passing(Passing::Falling(1))));
    w.game.world.set_falling_replica([(Block::SAND, at, at)]);
    assert_eq!(w.through(false), None, "another one");
    w.game.session.camera = None;
    w.attack(false);
    let camera = w.game.session.camera;
    assert!(camera.is_some());
    for _ in 0..20 {
        w.game.tick();
    }
    assert_eq!(w.game.world.get_block(under + IVec3::Y), Some(Block::SAND));
    assert_eq!(w.game.session.camera, None, "it landed");

    // The sand's eyes looked elsewhere.
    let p = &mut w.game.session.player;
    (p.pos, p.yaw, p.pitch) = (HOST, 0.0, 0.0);
    assert!(w.game.world.set_block(under + IVec3::Y, Block::AIR));
    let e = &mut w.game.mobs.entities;
    e.tnt.push(PrimedTnt::new(far, DVec3::ZERO, 9.0));
    e.tnt.push(PrimedTnt::new(HOST + DVec3::new(2.0, 1.2, 0.0), DVec3::ZERO, 0.2));
    w.attack(false);
    assert_eq!(w.through(false), Some(Key::Tnt(1)));
    w.game.mobs.entities.tnt.swap(0, 1);
    assert_eq!(w.through(false), Some(Key::Tnt(0)));
    for _ in 0..8 {
        w.game.tick();
    }
    assert_eq!(w.game.mobs.entities.tnt.len(), 1);
    assert_eq!(w.game.session.camera, None, "it blew up");
}
