//! What lies on a block, as a guest sees it: the food on its host's
//! campfires, with the guest's windowless game joined over a socket.

use super::appearance_tests::{pair, send, settle};
use super::*;
use crate::item::Item;
use crate::particles::{Kind, Setting, System};
use crate::world::block::Facing;
use voxelcraft::world::utilities::{Campfire, campfire};

const GUEST: &str = "Alex";
/// Where the guest stands, on a stone floor in the air.
const AT: DVec3 = DVec3::new(8.5, 200.0, 8.5);
const CELL: IVec3 = IVec3::new(8, 200, 6);

fn session(host: &mut Game) -> &mut voxelcraft::session::PlayerSession {
    &mut host.agents.players.get_mut(GUEST).unwrap().agent.session
}

/// A guest in Survival looking down at [`CELL`], where its host has `block`.
fn facing(test: &str, block: Block) -> (PathBuf, Game, Game) {
    let (dir, mut host, mut guest) = pair(test);
    guest.mouse_grabbed = true;
    let s = session(&mut host);
    s.set_mode(GameMode::Survival);
    (s.player.pos, s.player.vel, s.player.on_ground) = (AT, DVec3::ZERO, true);
    let until = Instant::now() + Duration::from_secs(60);
    while host.world.get_block(CELL).is_none() || guest.world.get_block(CELL) != Some(block) {
        assert!(Instant::now() < until, "the land loads");
        host.world.set_player_centers(&[AT]);
        host.world.update_background();
        host.world.update_block_light();
        if host.world.get_block(CELL).is_some_and(|b| b != block) {
            for (x, z) in (4..13).flat_map(|x| (4..13).map(move |z| (x, z))) {
                host.world.set_block(IVec3::new(x, 199, z), Block::STONE);
            }
            host.world.set_block(CELL, block);
        }
        step(&mut host, &mut guest);
    }
    let d = (CELL.as_dvec3() + DVec3::new(0.5, 0.2, 0.5) - session(&mut host).player.eye()).normalize();
    (guest.session.player.yaw, guest.session.player.pitch) = (d.z.atan2(d.x) as f32, d.y.asin() as f32);
    step(&mut host, &mut guest);
    (dir, host, guest)
}

/// A tick of the host's, and its snapshot to the guest.
#[track_caller]
fn step(host: &mut Game, guest: &mut Game) {
    settle(host, guest);
    for peer in &mut host.lan.peers {
        peer.last_input = Instant::now() + Duration::from_secs(60);
    }
    host.tick();
    send(host, guest);
}

/// The guest uses what it holds.
#[track_caller]
fn click(host: &mut Game, guest: &mut Game) {
    guest.use_button(true);
    step(host, guest);
    guest.use_button(false);
    step(host, guest);
}

/// Raw beef a guest puts on its host's fire lies there on the guest's own
/// screen, smokes there, and is gone when it is done.
#[test]
fn a_guest_sees_the_food_it_puts_on_a_fire() {
    let fire = campfire(Campfire { soul: false, lit: true, signal: false, wet: false, facing: Facing::North });
    let (dir, mut host, mut guest) = facing("display-fire", fire);
    let drawn = |g: &Game| {
        let mut models = Vec::new();
        crate::render::campfires::cooking_items(&g.world, AT, &mut models);
        models.iter().map(|m| (m.icon, m.transform)).collect::<Vec<_>>()
    };
    let smoke = |g: &mut Game| {
        g.particles = System::new(3);
        for _ in 0..100 {
            g.particles.block_entities(&g.world, &[AT], Setting::All);
        }
        g.particles.pool.iter().filter(|p| p.style == Kind::Smoke).count()
    };
    assert!(drawn(&guest).is_empty());
    assert_eq!(smoke(&mut guest), 0);
    session(&mut host).inventory.slots[0] = Some(Stack::new(Item::RAW_BEEF, 2));
    step(&mut host, &mut guest);
    click(&mut host, &mut guest);
    let cooking = |g: &Game| g.world.campfire_slots(CELL).map_or([None; 4], |s| s.items);
    assert_eq!(cooking(&host)[0], Some(Stack::new(Item::RAW_BEEF, 1)), "it went on");
    assert_eq!(cooking(&guest), cooking(&host));
    assert_eq!(drawn(&guest).len(), 1);
    assert_eq!(drawn(&guest), drawn(&host));
    assert!(smoke(&mut guest) > 20, "it smokes");
    // The host's own tick cooks it.
    for _ in 0..=voxelcraft::world::utilities::campfire::COOK_TICKS {
        host.world.tick_utilities();
    }
    step(&mut host, &mut guest);
    assert_eq!(cooking(&host), [None; 4], "done");
    assert!(cooking(&guest) == [None; 4] && drawn(&guest).is_empty());
    assert_eq!(smoke(&mut guest), 0);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}
