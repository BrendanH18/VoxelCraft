//! What lies on a block and what turns in one, as a guest sees it: the food
//! on its host's campfires and the mobs in the spawners, with the guest's
//! windowless game joined over a socket.

use super::appearance_tests::{pair, send, settle};
use super::*;
use crate::entity::MobKind;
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
fn facing(test: &str, block: Block) -> (PathBuf, Box<Game>, Box<Game>) {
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

/// A cage put down new is empty for host and guest; the spawn egg the guest
/// uses on it puts its mob there for both, which turns while the guest is
/// within 16 blocks, faster as the spawn nears, and slows when one comes.
#[test]
fn a_guest_sees_the_mob_its_egg_puts_in_a_spawner() {
    let (dir, mut host, mut guest) = facing("display-cage", Block::SPAWNER);
    // Dungeons under them have theirs.
    let of = |g: &Game| g.world.cage_displays().find(|&(p, ..)| p == CELL);
    let shown = |g: &Game| of(g).map(|(_, kind, ..)| kind);
    let drawn = |g: &Game| {
        let mut out = crate::entity::model::EntityMesh::default();
        crate::entity::model::build_spawner_displays(&g.world, AT, 1.0, 64.0, &mut out);
        out.skinned().len() + out.boxes().len() + out.len()
    };
    let flames = |g: &mut Game| {
        g.tick_cages();
        g.particles = System::new(3);
        for _ in 0..10 {
            g.particles.block_entities(&g.world, &[AT], Setting::All);
        }
        g.particles.pool.iter().filter(|p| p.style == Kind::Flame).count()
    };
    for g in [&mut host, &mut guest] {
        assert!(shown(g).is_none() && drawn(g) == 0, "an empty cage");
        assert_eq!(flames(g), 0);
    }
    let egg = voxelcraft::content::spawn_egg::egg(MobKind::Creeper).unwrap();
    session(&mut host).inventory.slots[0] = Some(Stack::new(egg, 1));
    step(&mut host, &mut guest);
    click(&mut host, &mut guest);
    for g in [&mut host, &mut guest] {
        assert_eq!(shown(g), Some(MobKind::Creeper));
        assert!(drawn(g) > 0);
        assert_eq!(flames(g), 10);
    }
    // How far it turns in a tick of the guest's own.
    let turned = |host: &mut Game, guest: &mut Game| {
        guest.tick_cages();
        let (_, _, before, after) = of(guest).unwrap();
        send(host, guest);
        after - before
    };
    host.world.cage_waits(CELL);
    send(&mut host, &mut guest);
    let slow = turned(&mut host, &mut guest);
    assert!((slow - 1000.0 / 399.0).abs() < 1e-3, "200 ticks to go: {slow}");
    for _ in 0..150 {
        guest.tick_cages();
    }
    let fast = turned(&mut host, &mut guest);
    assert!((fast - 1000.0 / 248.0).abs() < 1e-3, "48 to go: {fast}");
    host.world.cage_waits(CELL);
    send(&mut host, &mut guest);
    assert!(turned(&mut host, &mut guest) < fast, "it starts waiting again");
    session(&mut host).player.pos = AT + DVec3::X * 20.0;
    send(&mut host, &mut guest);
    assert_eq!(turned(&mut host, &mut guest), 0.0, "nobody near");
    assert!(drawn(&guest) > 0, "it shows all the same");
    // In a frozen game no block entity ticks.
    guest.session.player.pos = AT;
    guest.tick_cages();
    let burning = |g: &mut Game| {
        g.particles = System::new(3);
        for _ in 0..10 {
            g.tick_particles();
        }
        g.particles.pool.iter().filter(|p| p.style == Kind::Flame).count()
    };
    assert!(burning(&mut guest) > 0);
    guest.tick_rate.set_frozen(true);
    guest.tick_rate.tick();
    assert_eq!(burning(&mut guest), 0, "frozen");
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `BaseSpawner.clientTick` asks `Level.hasNearbyAlivePlayer` before its
/// smoke and flame as before it turns its mob: anyone's being near will do,
/// but a spectator's, or a dead player's.
#[test]
fn a_cage_burns_for_whoever_lives_near_it() {
    let (dir, mut host, mut guest) = facing("display-watched", Block::SPAWNER);
    assert!(host.world.set_spawner(CELL, MobKind::Zombie));
    step(&mut host, &mut guest);
    let far = AT + DVec3::X * 24.0;
    let flames = |g: &mut Game| {
        let at = g.session.player.pos;
        g.tick_cages();
        g.particles = System::new(3);
        g.particles.block_entities(&g.world, &[at], Setting::All);
        g.particles.pool.iter().filter(|p| p.style == Kind::Flame).count()
    };
    host.session.player.pos = far;
    assert_eq!((flames(&mut host), flames(&mut guest)), (1, 1), "the guest is by it, seen from afar");
    session(&mut host).set_mode(GameMode::Spectator);
    step(&mut host, &mut guest);
    host.session.player.pos = far;
    assert_eq!((flames(&mut host), flames(&mut guest)), (0, 0), "a spectator is");
    session(&mut host).set_mode(GameMode::Survival);
    assert_eq!(flames(&mut host), 1);
    session(&mut host).vitals.damage(f32::MAX, voxelcraft::simulation::damage::Cause::GENERIC_KILL, false);
    assert_eq!((session(&mut host).vitals.is_dead(), flames(&mut host)), (true, 0), "somebody dead is");
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `Level.tickBlockEntities` leaves out an enchanting table's book too while
/// the game is frozen.
#[test]
fn a_frozen_games_books_lie_still() {
    let (dir, mut host, guest) = facing("display-book", Block::ENCHANTING_TABLE);
    let drawn = |g: &Game| {
        let mut out = crate::entity::model::EntityMesh::default();
        g.mobs.table_books.build(&g.world, AT, 64.0, 1.0, &mut out);
        out.iter().map(|v| v.pos).collect::<Vec<_>>()
    };
    host.tick_particles();
    let opening = drawn(&host);
    host.tick_particles();
    assert!(!opening.is_empty() && drawn(&host) != opening, "it opens");
    host.tick_rate.set_frozen(true);
    host.tick_rate.tick();
    let still = drawn(&host);
    for _ in 0..3 {
        host.tick_particles();
        assert!(drawn(&host) == still, "frozen");
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}
