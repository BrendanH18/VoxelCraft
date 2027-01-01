//! v1.14 Track 7: a guest's own view against its host's snapshots, with the
//! guest's windowless game joined over a socket.

use super::appearance_tests::{pair, send, settle};
use super::*;
use crate::item::{Item, Tier, ToolKind};
use voxelcraft::content::item_use::UseAnimation;

const GUEST: &str = "Alex";

fn session(host: &mut Game) -> &mut voxelcraft::session::PlayerSession {
    &mut host.agents.players.get_mut(GUEST).unwrap().agent.session
}

/// Waits for the ground under `at`.
fn load_land(host: &mut Game, at: IVec3) {
    let until = Instant::now() + Duration::from_secs(60);
    while !host.world.column_loaded(at.x, at.z) {
        assert!(Instant::now() < until, "the land loads");
        host.world.set_player_centers(&[at.as_dvec3()]);
        host.world.update_background();
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The host's half of a tick for its guests. It lets go of a guest's buttons
/// after half a second without news. Here that only means that the machine
/// is slow: [`settle`] has just read what the guest holds.
fn drive(host: &mut Game) {
    for peer in &mut host.lan.peers {
        peer.last_input = Instant::now() + Duration::from_secs(60);
    }
    host.drive_lan(0.05);
}

fn popping(guest: &Game) -> Vec<usize> {
    (0..10).filter(|&i| guest.view.pops.ticks[i] > 0).collect()
}

#[test]
fn faded_rain_reaches_a_guests_riptide_check_before_the_next_input() {
    use voxelcraft::world::world_type::{WorldKind, WorldOptions};
    use voxelcraft::{enchant::Enchantment, weapons::TRIDENT};
    let (dir, mut host, mut guest) = pair("riptide-weather");
    let s = session(&mut host);
    s.player.pos = DVec3::new(4.5, 145., 4.5);
    s.player.in_water = false;
    let mut trident = Stack::new(TRIDENT, 1);
    trident.enchants = trident.enchants.with(Enchantment::Riptide, 1);
    s.inventory.slots[0] = Some(trident);
    s.inventory.offhand = Some(Stack::new(Item::BREAD, 1));
    s.vitals.hunger.food = 5.;
    host.day_count = 3;
    host.weather.raining = true;
    host.weather.strength = 0.125;
    host.weather.thunder = 0.5;
    send(&mut host, &mut guest);
    assert!(!guest.world.raining);
    assert_eq!(guest.world.thunder_level, 0.0625);
    assert_eq!(guest.world.loot_day_time, Some(host.day_ticks()));

    // Use a known rain biome and clear sky regardless of the test seed.
    let plains = Arc::new(WorldOptions::new(WorldKind::Flat(Default::default())));
    let generator = Generator::with_options(7, Dimension::Overworld, Generation::LATEST, plains);
    guest.world = World::new_remote(Arc::new(generator), 2);
    for y in Dimension::Overworld.chunk_rows() {
        guest.world.receive_chunk(IVec3::new(0, y, 0), World::flat_test_chunk(y, 144));
    }
    let until = Instant::now() + Duration::from_secs(10);
    while guest.world.snow_line_at(4, 4).is_none() {
        assert!(Instant::now() < until, "waiting for the guest's plains weather data");
        guest.world.update_background();
        std::thread::yield_now();
    }
    let input = Input { buttons: 16, ..Input::default() };
    assert!(guest.lan.sample_use(&guest.session, &guest.world, &input, true).eating);
    host.weather.strength = 0.75;
    send(&mut host, &mut guest);
    assert!(guest.world.raining);
    assert!(guest.session.can_draw(0, &guest.world));
    assert!(!guest.lan.sample_use(&guest.session, &guest.world, &input, true).eating);
    // The host starts the charge while wet. Once it clears, a new
    // charge would fail, but the acknowledged draw still owns this hold.
    guest.mouse_grabbed = true;
    guest.use_button(true);
    guest.tick_lan_client();
    settle(&mut host, &mut guest);
    session(&mut host).player.in_water = true;
    host.drive_lan(0.05);
    assert!(session(&mut host).charging_weapon());
    guest.tick_lan_client();
    session(&mut host).player.in_water = false;
    host.weather.strength = 0.;
    send(&mut host, &mut guest);
    assert!(!guest.session.can_draw(0, &guest.world));
    assert_eq!(guest.lan.predicted_draw, Some(0));
    assert_eq!(guest.lan.predictions.len(), 1);
    assert!(!guest.lan.predictions[0].1.eating);
    guest.tick_lan_client();
    let held = guest.lan.predictions.back().unwrap().1;
    assert!(held.drawing && !held.eating);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// Acknowledging the press still leaves two locally sampled ticks to
/// replay. Receiving the same acknowledgement again costs no use time.
fn replay_held_item(item: Item) {
    use voxelcraft::content::{bundle::BUNDLE, goat_horn};
    let (dir, mut host, mut guest) = pair(&format!("view-hold-{}", item.name()));
    session(&mut host).inventory.slots[0] = Some(Stack::new(item, 1));
    settle(&mut host, &mut guest);
    guest.mouse_grabbed = true;
    guest.body.right_held = true;
    guest.tick_lan_client();
    settle(&mut host, &mut guest);
    host.drive_lan(0.05);
    guest.tick_lan_client();
    guest.tick_lan_client();
    let check = |guest: &Game, ticks| {
        if item == Item::GOAT_HORN {
            assert_eq!(guest.lan.horn_cooldown, goat_horn::USE_TICKS - ticks);
            assert_eq!(guest.lan.predicted_horn, Some((0, ticks)));
        } else {
            assert_eq!(guest.lan.predicted_bundle, Some((0, ticks)));
        }
        for (_, sampled) in &guest.lan.predictions {
            assert_eq!(
                (sampled.horn, sampled.bundle, sampled.eating),
                (item == Item::GOAT_HORN, item == BUNDLE, false)
            );
        }
    };
    check(&guest, 2);
    for _ in 0..3 {
        send(&mut host, &mut guest);
        assert_eq!(guest.lan.predictions.len(), 2);
        check(&guest, 2);
    }
    guest.tick_lan_client();
    check(&guest, 3);
    // A release and a new press between movement ticks cost no time.
    // The bundle starts over, while the horn must wait out its cooldown.
    guest.use_button(false);
    assert!(guest.lan.predicted_horn.is_none() && guest.lan.predicted_bundle.is_none());
    guest.use_button(true);
    if item == Item::GOAT_HORN {
        assert!(guest.lan.predicted_horn.is_none());
        assert_eq!(guest.lan.horn_cooldown, goat_horn::USE_TICKS - 3);
    } else {
        assert_eq!(guest.lan.predicted_bundle, Some((0, 0)));
    }
    guest.tick_lan_client();
    let (input, sampled) = guest.lan.predictions.back().unwrap();
    let slowed = guest.lan_movement(input, *sampled).using_item;
    assert_eq!(slowed, item == BUNDLE);
    settle(&mut host, &mut guest);
    assert!(session(&mut host).using_item(), "the first press reached the host");
    host.drive_lan(0.05);
    let player = session(&mut host);
    assert_eq!(player.using_item(), slowed);
    assert_eq!(player.using(0).map(|u| u.ticks), (item == BUNDLE).then_some(1));
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn replaying_a_hold_does_not_tick_the_horn_or_its_cooldown_again() {
    replay_held_item(Item::GOAT_HORN);
}

#[test]
fn replaying_a_hold_does_not_tick_the_bundle_again() {
    replay_held_item(voxelcraft::content::bundle::BUNDLE);
}

/// The press can reach the host before the first movement tick, or the
/// guest can already be moving when the host acknowledges it.
fn hold_offhand_across_meal_cooldown(off: Item, early_reply: bool) {
    use crate::app::keys::Action;
    use voxelcraft::content::chorus::CHORUS_FRUIT;

    let (dir, mut host, mut guest) = pair(&format!("view-{}-early-{early_reply}", off.name()));
    host.world.load_test_column(glam::IVec2::ZERO, 199);
    let s = session(&mut host);
    s.set_mode(GameMode::Survival);
    s.player.pos = DVec3::new(8.5, 200., 8.5);
    s.inventory.slots[0] = Some(Stack::new(CHORUS_FRUIT, 1));
    s.inventory.slots[1] = Some(Stack::new(Item::GOLDEN_APPLE, 1));
    s.inventory.offhand = Some(Stack::new(off, 1));
    s.vitals.chorus_cooldown = 0.05;
    settle(&mut host, &mut guest);
    guest.mouse_grabbed = true;
    guest.settings.toggle_sprint = false;
    for key in [Action::Forward, Action::Sprint] {
        guest.keys.insert(guest.settings.keys.get(key));
    }
    let slows = off == Item::SHIELD;
    let check = |guest: &Game| {
        assert_eq!(guest.lan.predicted_eating, None, "{off:?} should still be in use");
        assert_eq!(guest.session.player.sprinting, !slows, "{off:?}");
        for (input, sampled) in &guest.lan.predictions {
            assert!(!sampled.eating, "{off:?} was replaced by a meal");
            assert_eq!(sampled.hold.map(|h| (h.hand, h.animation)), Some((Hand::Off, UseAnimation::of(off))));
            assert_eq!(guest.lan_movement(input, *sampled).using_item, slows, "{off:?}");
        }
    };
    guest.use_button(true);
    if !early_reply {
        guest.tick_lan_client();
        check(&guest);
    }
    settle(&mut host, &mut guest);
    host.drive_lan(0.05);
    host.tick_agents();
    let s = session(&mut host);
    assert!(!s.item_cooling_down(0));
    assert_eq!(s.using(0).map(|u| (u.off, u.animation)), Some((true, UseAnimation::of(off))));
    assert_eq!(s.using_item(), slows);
    if early_reply {
        send(&mut host, &mut guest);
        assert!(!guest.session.item_cooling_down(0));
    }
    guest.tick_lan_client();
    check(&guest);
    // Selecting a different meal doesn't change the stack in the off-hand.
    guest.select(1);
    guest.tick_lan_client();
    check(&guest);
    for _ in 0..2 {
        send(&mut host, &mut guest);
        assert_eq!(guest.lan.predictions.len(), 2);
        assert!(!guest.session.item_cooling_down(0));
        assert_eq!(guest.session.using(0), session(&mut host).using(0));
        check(&guest);
    }
    settle(&mut host, &mut guest);
    host.drive_lan(0.05);
    send(&mut host, &mut guest);
    assert!(guest.lan.predictions.is_empty());
    assert!(session(&mut host).using(1).unwrap().off);
    guest.select(0);
    guest.tick_lan_client();
    check(&guest);
    guest.use_button(false);
    guest.tick_lan_client();
    let (input, released) = guest.lan.predictions.back().unwrap();
    assert!(!guest.lan_movement(input, *released).using_item);
    assert!(guest.lan.predicted_hold.is_none());
    // The stale snapshot still shows the old off-hand use. A fresh press
    // must nevertheless start the now-ready main-hand meal.
    guest.use_button(true);
    guest.tick_lan_client();
    send(&mut host, &mut guest);
    assert_eq!(guest.lan.predicted_eating, Some((0, Hand::Main)));
    settle(&mut host, &mut guest);
    host.drive_lan(0.05);
    let s = session(&mut host);
    assert!(s.consuming() && !s.consuming_offhand());
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn replay_keeps_a_raised_shield_and_its_slowdown_when_a_meal_becomes_ready() {
    for early in [false, true] {
        hold_offhand_across_meal_cooldown(Item::SHIELD, early);
    }
}

#[test]
fn replay_keeps_a_spyglass_at_full_speed_when_a_meal_becomes_ready() {
    for early in [false, true] {
        hold_offhand_across_meal_cooldown(Item::SPYGLASS, early);
    }
}

#[test]
fn a_host_correction_replaces_a_pending_bite_and_ends_when_the_spyglass_is_lost() {
    let (dir, mut host, mut guest) = pair("view-correct-use");
    let main = Stack::new(Item::GOLDEN_APPLE, 1);
    let s = session(&mut host);
    s.set_mode(GameMode::Survival);
    s.inventory.slots[0] = Some(main);
    s.inventory.offhand = Some(Stack::new(Item::SPYGLASS, 1));
    settle(&mut host, &mut guest);
    guest.mouse_grabbed = true;
    guest.use_button(true);
    guest.tick_lan_client();
    settle(&mut host, &mut guest);
    // A cooldown the guest never sees changes which hand actually starts.
    session(&mut host).vitals.cooldowns.start(&main, 1);
    host.drive_lan(0.05);
    host.tick_agents();
    assert!(session(&mut host).scoping());
    guest.tick_lan_client();
    assert!(guest.lan.predictions.back().unwrap().1.eating);
    for _ in 0..2 {
        // Deliver the queued movement, but don't apply it until the
        // next drive. Both replies still acknowledge the same input.
        settle(&mut host, &mut guest);
        assert!(!guest.session.item_cooling_down(0));
        assert_eq!(guest.lan.predictions.len(), 1);
        let (input, sampled) = &guest.lan.predictions[0];
        assert_eq!(sampled.hold.map(|h| (h.hand, h.animation)), Some((Hand::Off, UseAnimation::Spyglass)));
        assert!(!sampled.eating && !guest.lan_movement(input, *sampled).using_item);
    }
    // The host loses the scope during the same hold and starts eating.
    session(&mut host).inventory.offhand = None;
    host.drive_lan(0.05);
    assert!(session(&mut host).consuming());
    guest.tick_lan_client();
    send(&mut host, &mut guest);
    assert_eq!(guest.lan.predictions.len(), 1);
    let (input, sampled) = &guest.lan.predictions[0];
    assert!(sampled.hold.is_none() && sampled.eating && guest.lan_movement(input, *sampled).using_item);
    assert_eq!(guest.lan.predicted_eating, Some((0, Hand::Main)));
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// Holding use repeats a placement, while a second snowball requires a
/// second click. Either way the last item owns its press after it is gone.
fn replay_after_last_main_use(item: Item) {
    let (dir, mut host, mut guest) = pair(&format!("view-{}-replay", item.name()));
    let target = IVec3::new(12, 201, 8);
    host.world.load_test_column(glam::IVec2::ZERO, 199);
    assert!(host.world.set_block(target, Block::DIRT));
    let s = session(&mut host);
    s.set_mode(GameMode::Survival);
    s.player.pos = DVec3::new(8.5, 200., 8.5);
    s.inventory.slots[0] = Some(Stack::new(item, 2));
    s.inventory.offhand = Some(Stack::new(Item::GOLDEN_APPLE, 1));
    settle(&mut host, &mut guest);
    guest.mouse_grabbed = true;
    (guest.session.player.yaw, guest.session.player.pitch) = (0., 0.);
    guest.use_button(true);
    for tick in 0..6 {
        guest.tick_lan_client();
        assert!(!guest.lan.predictions.back().unwrap().1.eating);
        settle(&mut host, &mut guest);
        host.drive_lan(0.05);
        if tick == 0 {
            assert_eq!(session(&mut host).inventory.get(0), Some(Stack::new(item, 1)));
        }
    }
    if item == Item::SNOWBALL {
        assert_eq!(session(&mut host).inventory.get(0), Some(Stack::new(item, 1)));
        guest.use_button(false);
        guest.use_button(true);
        settle(&mut host, &mut guest);
        host.drive_lan(0.05);
    } else {
        assert_eq!(host.world.get_block(target - IVec3::X), Some(Block::STONE));
        assert_eq!(host.world.get_block(target - 2 * IVec3::X), Some(Block::STONE));
    }
    assert_eq!(session(&mut host).inventory.get(0), None);
    assert!(!session(&mut host).consuming());
    guest.tick_lan_client();
    for _ in 0..2 {
        send(&mut host, &mut guest);
        assert_eq!(guest.session.inventory.get(0), None);
        assert_eq!(guest.lan.predictions.len(), 1);
        let (input, sampled) = &guest.lan.predictions[0];
        assert!(!sampled.eating && !guest.lan_movement(input, *sampled).using_item);
    }
    guest.tick_lan_client();
    assert!(!guest.lan.predictions.back().unwrap().1.eating);
    guest.use_button(false);
    guest.use_button(true);
    guest.tick_lan_client();
    assert!(guest.lan.predictions.back().unwrap().1.eating);
    settle(&mut host, &mut guest);
    host.drive_lan(0.05);
    assert!(session(&mut host).consuming_offhand());
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn replay_does_not_start_an_offhand_meal_after_the_last_snowball() {
    replay_after_last_main_use(Item::SNOWBALL);
}

#[test]
fn replay_does_not_start_an_offhand_meal_after_repeated_placement() {
    replay_after_last_main_use(Item::from_block(Block::STONE));
}

#[test]
fn replay_keeps_an_offhand_bite_when_the_main_hand_cooldown_ends() {
    let (dir, mut host, mut guest) = pair("view-eating-hand");
    let main = Stack::new(Item::SNOWBALL, 1);
    let s = session(&mut host);
    s.set_mode(GameMode::Survival);
    s.inventory.slots[0] = Some(main);
    s.inventory.offhand = Some(Stack::new(Item::GOLDEN_APPLE, 1));
    s.vitals.cooldowns.start(&main, 20);
    settle(&mut host, &mut guest);
    guest.mouse_grabbed = true;
    guest.use_button(true);
    guest.tick_lan_client();
    assert_eq!(guest.lan.predicted_eating, Some((0, Hand::Off)));
    settle(&mut host, &mut guest);
    host.drive_lan(0.05);
    assert!(session(&mut host).consuming_offhand());
    guest.tick_lan_client();
    session(&mut host).vitals.cooldowns.tick(1.);
    for _ in 0..2 {
        send(&mut host, &mut guest);
        assert!(!guest.session.item_cooling_down(0));
        assert_eq!(guest.lan.predictions.len(), 1);
        assert!(guest.lan.predictions[0].1.eating);
        assert_eq!(guest.lan.predicted_eating, Some((0, Hand::Off)));
    }
    guest.use_button(false);
    guest.use_button(true);
    guest.tick_lan_client();
    assert!(!guest.lan.predictions.back().unwrap().1.eating);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn replay_keeps_an_offhand_bite_and_its_slowdown_across_hotbar_changes() {
    use crate::app::keys::Action;

    let (dir, mut host, mut guest) = pair("view-offhand-hotbar");
    host.world.load_test_column(glam::IVec2::ZERO, 199);
    assert!(host.world.set_block(IVec3::new(11, 201, 8), Block::STONE));
    let s = session(&mut host);
    s.set_mode(GameMode::Survival);
    s.player.pos = DVec3::new(8.5, 200., 8.5);
    s.vitals.hunger.food = 10.;
    let items = [Item::BREAD, Item::STICK, Item::SHIELD, Item::SPYGLASS, Item::SNOWBALL];
    for (slot, item) in items.into_iter().enumerate() {
        s.inventory.slots[slot] = Some(Stack::new(item, 1));
    }
    s.inventory.slots[5] = Some(Stack::new(Block::STONE, 1));
    s.inventory.offhand = Some(Stack::new(Item::BREAD, 1));
    settle(&mut host, &mut guest);
    guest.mouse_grabbed = true;
    (guest.session.player.yaw, guest.session.player.pitch) = (0., 0.);
    guest.settings.toggle_sprint = false;
    for key in [Action::Forward, Action::Sprint] {
        guest.keys.insert(guest.settings.keys.get(key));
    }
    guest.use_button(true);
    // The stick frees the off-hand on the very tick that ends the
    // main-hand bite. Every later selection keeps that off-hand clock.
    let expected = [(Hand::Main, 1), (Hand::Off, 1), (Hand::Off, 2), (Hand::Off, 3), (Hand::Off, 4)];
    for (slot, (hand, ticks)) in expected.into_iter().enumerate() {
        guest.select(slot);
        guest.tick_lan_client();
        let check = |guest: &Game| {
            let (input, sampled) = guest.lan.predictions.back().unwrap();
            assert_eq!(guest.lan.predicted_eating, Some((slot, hand)));
            assert!(sampled.eating && sampled.hold.is_none());
            assert!(guest.lan_movement(input, *sampled).using_item);
            assert!(!guest.session.player.sprinting);
        };
        check(&guest);
        // The reply acknowledges the previous slot. Replay must keep
        // slowing the still-unacknowledged movement in the new one.
        settle(&mut host, &mut guest);
        check(&guest);
        host.drive_lan(0.05);
        host.tick_agents();
        let s = session(&mut host);
        assert_eq!(s.using(slot).map(|u| (u.off, u.ticks)), Some((hand == Hand::Off, ticks)));
        assert!(s.using_item() && !s.player.sprinting);
    }
    // A pick packet can select another hotbar slot before the next tick.
    guest.lan_command("pick");
    settle(&mut host, &mut guest);
    assert_eq!(host.agents.players[GUEST].agent.selected, 5);
    assert_eq!(session(&mut host).consumption_elapsed(), 0.2);
    host.drive_lan(0.05);
    assert_eq!(session(&mut host).consumption_elapsed(), 0.25);
    assert_eq!(session(&mut host).inventory.get(4), Some(Stack::new(Item::SNOWBALL, 1)));

    // A new press can use the spyglass despite the stale eating pose.
    guest.use_button(false);
    guest.select(3);
    guest.use_button(true);
    guest.tick_lan_client();
    send(&mut host, &mut guest);
    let (input, sampled) = guest.lan.predictions.back().unwrap();
    assert_eq!(sampled.hold.map(|h| h.animation), Some(UseAnimation::Spyglass));
    assert!(!sampled.eating && !guest.lan_movement(input, *sampled).using_item);
    settle(&mut host, &mut guest);
    host.drive_lan(0.05);
    let s = session(&mut host);
    assert!(s.scoping() && !s.consuming());
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn local_hotbar_selection_keeps_offhand_meal_progress_until_the_hands_swap() {
    let (mut game, dir) = crate::app::server::tests::open_test_server("local-offhand-hotbar");
    game.server = None;
    game.mouse_grabbed = true;
    game.session.set_mode(GameMode::Survival);
    game.session.player.pos = DVec3::new(8.5, 200., 8.5);
    game.session.vitals.hunger.food = 10.;
    game.session.inventory.slots[0] = Some(Stack::new(Item::STICK, 1));
    game.session.inventory.slots[1] = Some(Stack::new(Item::SHIELD, 1));
    game.session.inventory.offhand = Some(Stack::new(Item::BREAD, 1));
    game.use_button(true);
    game.act(true, 0.05);
    game.select(1);
    assert_eq!(game.body.actions.eat_timer, 0.05);
    assert!(game.movement_input(false).using_item);
    game.act(true, 0.05);
    assert_eq!(game.session.consumption_elapsed(), 0.1);
    assert!(game.session.consuming_offhand());
    game.swap_hands();
    assert!(!game.session.consuming() && !game.movement_input(false).using_item);
    assert_eq!(game.body.actions.eat_timer, 0.);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_guest_uses_both_hands_builtin_cooldowns_from_the_host() {
    use voxelcraft::{content::chorus::CHORUS_FRUIT, world::trial::WIND_CHARGE};
    let (dir, mut host, mut guest) = pair("view-hand-cooldowns");
    let s = session(&mut host);
    let items = [Item::ENDER_PEARL, WIND_CHARGE, CHORUS_FRUIT, Item::GOAT_HORN, Item::SHIELD];
    for (slot, item) in items.into_iter().enumerate() {
        s.inventory.slots[slot] = Some(Stack::new(item, 1));
    }
    s.inventory.offhand = Some(Stack::new(Item::GOLDEN_APPLE, 1));
    s.vitals.pearl_cooldown = 0.75;
    s.vitals.wind_charge_cooldown = 0.5;
    s.vitals.chorus_cooldown = 1.;
    s.vitals.horn_cooldown = 2.;
    s.show_shield_cooldown(40);
    settle(&mut host, &mut guest);
    for (slot, item) in items.into_iter().enumerate() {
        let input = Input { selected: slot as u8, buttons: 16, ..Input::default() };
        assert!(guest.session.item_cooling_down(slot), "{item:?}");
        let sampled = guest.lan.sample_use(&guest.session, &guest.world, &input, true);
        assert!(sampled.eating && !sampled.horn, "{item:?}");
        assert_eq!(guest.lan.predicted_eating, Some((slot, Hand::Off)), "{item:?}");
    }
    let s = session(&mut host);
    s.inventory.offhand = Some(Stack::new(CHORUS_FRUIT, 1));
    settle(&mut host, &mut guest);
    let input = Input { selected: 0, buttons: 16, ..Input::default() };
    assert!(!guest.lan.sample_use(&guest.session, &guest.world, &input, true).eating);
    let s = session(&mut host);
    s.vitals.pearl_cooldown = 0.;
    s.vitals.wind_charge_cooldown = 0.;
    s.vitals.chorus_cooldown = 0.;
    s.vitals.horn_cooldown = 0.;
    s.show_shield_cooldown(0);
    send(&mut host, &mut guest);
    for slot in 0..items.len() {
        assert!(!guest.session.item_cooling_down(slot));
    }
    assert_eq!(guest.session.use_swing_hand(0, &guest.world, false), Some(Hand::Main));
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn replay_rechecks_the_statue_in_each_queued_view_until_a_bite_starts() {
    use voxelcraft::{
        player::EYE_HEIGHT,
        world::{copper::Stage, copper_golem_statue as statue},
    };
    let (dir, mut host, mut guest) = pair("view-replay-statue");
    let p = IVec3::new(10, 140, 10);
    let eye = DVec3::new(10.5, 141., 13.);
    let direction = (p.as_dvec3() + DVec3::splat(0.5) - eye).normalize();
    let s = session(&mut host);
    s.player.pos = eye - DVec3::Y * EYE_HEIGHT;
    s.inventory.slots[0] = Some(Stack::new(Item::GOLDEN_APPLE, 1));
    settle(&mut host, &mut guest);
    guest.world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    guest.world.set_block(p, statue::item_block(Stage::Unaffected, false));
    let aim = direction.z.atan2(direction.x) as f32;
    for (sequence, yaw) in [(1, aim), (2, 0.), (3, aim)] {
        let input = Input { sequence, yaw, pitch: direction.y.asin() as f32, buttons: 16, ..Input::default() };
        guest.lan.predictions.push_back((input, LanUse::default()));
    }
    for _ in 0..2 {
        send(&mut host, &mut guest);
        let bites: Vec<_> = guest.lan.predictions.iter().map(|(_, u)| u.eating).collect();
        assert_eq!(bites, [false, true, true]);
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn replay_still_rechecks_eating_against_the_hosts_hunger() {
    let (dir, mut host, mut guest) = pair("view-eating-replay");
    let s = session(&mut host);
    s.set_mode(GameMode::Survival);
    s.inventory.slots[0] = Some(Stack::new(Item::BREAD, 1));
    s.vitals.hunger.food = 8.;
    settle(&mut host, &mut guest);
    guest.mouse_grabbed = true;
    guest.body.right_held = true;
    guest.tick_lan_client();
    settle(&mut host, &mut guest);
    host.drive_lan(0.05);
    guest.tick_lan_client();
    assert_eq!(guest.lan.predicted_eating, Some((0, Hand::Main)));
    for (food, eating) in [(20., false), (8., true)] {
        session(&mut host).vitals.hunger.food = food;
        send(&mut host, &mut guest);
        assert_eq!(guest.lan.predictions.len(), 1);
        assert_eq!(guest.lan.predicted_eating, eating.then_some((0, Hand::Main)));
        assert_eq!(guest.lan.predictions[0].1.eating, eating);
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// Java's client is sent the whole inventory and no entity event when it
/// joins or arrives in a level (`initializeContents`): nothing pops, and a
/// totem used before doesn't spin up. What comes after does both.
#[test]
fn what_a_guest_had_before_it_joined_doesnt_arrive_again() {
    let (dir, mut host, mut guest) = pair("view-join");
    let s = session(&mut host);
    s.inventory = Default::default();
    s.inventory.slots[0] = Some(Stack::new(Item::STICK, 5));
    s.vitals.totems_used = 2;
    // The guest ticks while it waits for its first snapshot.
    assert!(!guest.lan.ready);
    guest.tick_views();
    guest.tick_views();
    settle(&mut host, &mut guest);
    assert!(guest.lan.ready && guest.session.inventory.slots[0].is_some());
    guest.tick_views();
    assert_eq!(popping(&guest), Vec::<usize>::new());
    assert!(guest.view.activation.is_none(), "no totem was used here");

    let s = session(&mut host);
    s.inventory.slots[0] = Some(Stack::new(Item::STICK, 6));
    s.vitals.totems_used += 1;
    settle(&mut host, &mut guest);
    guest.tick_views();
    assert_eq!(popping(&guest), [0]);
    assert!(guest.view.activation.is_some());

    // What saves them spins up, though it has left the hand by then.
    let stick = voxelcraft::agent::item_argument::parse("stick[death_protection={}]").unwrap();
    session(&mut host).inventory.offhand = Some(stick);
    settle(&mut host, &mut guest);
    guest.tick_views();
    let s = session(&mut host);
    s.vitals.damage(100.0, "was slain by a zombie", false);
    assert!(s.totem_saves(0) && s.inventory.offhand.is_none());
    settle(&mut host, &mut guest);
    assert_eq!(guest.session.inventory.offhand, None);
    guest.tick_views();
    assert_eq!(guest.view.activation.unwrap().stack, stick);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// A live guest must see both setting and clearing the flags, including
/// the UUID that joins a non-mob outline to its scoreboard team.
#[test]
fn a_guest_sees_entity_flags_change_on_the_host() {
    use voxelcraft::entity::{
        MobKind,
        flags::Flag,
        minecart::{CartKind, Minecart},
    };
    let (dir, mut host, mut guest) = pair("map-flags");
    let at = session(&mut host).player.pos + DVec3::X * 4.;
    let e = &mut host.mobs.entities;
    e.mobs.clear();
    e.items.clear();
    e.minecarts.clear();
    e.spawn(MobKind::Pig, at);
    e.ensure_mob_ids();
    e.scatter(Stack::new(Item::DIAMOND, 1), at + DVec3::X);
    e.minecarts.push(Minecart::new(1, CartKind::Rideable, at + DVec3::Z));
    for line in [
        "data merge entity @e[type=pig,limit=1] {NoAI:true,Invisible:true,Silent:true,Glowing:true}",
        r#"data merge entity @e[type=item,limit=1] {NoGravity:true,CustomName:"Loot",CustomNameVisible:true}"#,
        "data merge entity @e[type=minecart,limit=1] {Glowing:true}",
        "team add guides",
        "team modify guides color aqua",
        "team join guides @e[type=minecart]",
    ] {
        host.run_console_command(line);
    }
    for _ in 0..25 {
        send(&mut host, &mut guest);
    }
    let e = &guest.mobs.entities;
    let pig = &e.mobs[0];
    assert!(!pig.no_ai() && pig.invisible() && pig.silent() && pig.glowing());
    let item = e.items[0].map_data;
    assert!(!item.has(Flag::NoGravity) && item.has(Flag::CustomNameVisible));
    assert_eq!(item.name.as_str(), Some("Loot"));
    let cart = &e.minecarts[0];
    assert!(cart.map_data.has(Flag::Glowing) && cart.uuid.is_some());
    assert_eq!(cart.uuid, host.mobs.entities.minecarts[0].uuid);
    assert_eq!(guest.scoreboard.outline_rgb(&cart.uuid.to_string()), [85, 255, 255]);
    for line in [
        "data merge entity @e[type=pig,limit=1] {NoAI:false,Invisible:false,Silent:false,Glowing:false}",
        "data remove entity @e[type=minecart,limit=1] Glowing",
        "data remove entity @e[type=item,limit=1] CustomName",
    ] {
        host.run_console_command(line);
    }
    for _ in 0..25 {
        send(&mut host, &mut guest);
    }
    let e = &guest.mobs.entities;
    assert!(e.mobs[0].flags.is_empty());
    assert!(!e.minecarts[0].map_data.has(Flag::Glowing));
    assert_eq!(e.items[0].map_data.name.as_str(), None);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// Inspect the wire record before any guest decoder can hide a private field.
#[test]
fn the_host_keeps_the_thrower_and_pickup_owner_out_of_item_packets() {
    let (dir, mut host, mut guest) = pair("drop-owners");
    let at = session(&mut host).player.pos + DVec3::X * 3.;
    host.mobs.entities.items.clear();
    host.run_console_command(&format!(
        "summon item {} {} {} {{Item:{{id:'minecraft:diamond'}},Thrower:[I;1,2,3,4],Owner:[I;5,6,7,8],PickupDelay:20s,PortalCooldown:17,Invulnerable:1b,Silent:1b}}",
        at.x, at.y, at.z
    ));
    let save = host.mobs.entities.items[0].serialize();
    assert!(save.contains(",origin_uuid="));
    assert!(save.contains(",pickup_uuid="));
    host.send_lan_state();
    let until = Instant::now() + Duration::from_secs(20);
    let row = 'wait: loop {
        host.poll_lan();
        for packet in guest.lan.client.as_mut().unwrap().poll().unwrap() {
            if let Packet::State(snapshot) = packet {
                break 'wait snapshot;
            }
        }
        assert!(Instant::now() < until, "waiting for the item snapshot");
        std::thread::sleep(Duration::from_millis(2));
    };
    let items = row["items"].as_str().unwrap();
    assert_eq!(items.split(',').count(), 5, "fields in the guest item packet");
    guest.receive_lan_state(&row);
    let item = guest.mobs.entities.items[0];
    assert_eq!(item.stack, Stack::new(Item::DIAMOND, 1));
    assert!(item.map_data.flags.is_empty() && item.owner.is_none() && item.thrower.is_none());
    assert!(host.mobs.entities.items[0].serialize() == save, "sending changed the host's item record");
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_guest_sees_world_and_entity_object_flags_set_and_cleared() {
    use voxelcraft::entity::{draw_distance::DrawDistance, flags::Flag};
    let (dir, mut host, mut guest) = pair("object-flags");
    let viewer = session(&mut host).player.pos;
    let at = viewer + DVec3::new(3., 2., 0.);
    load_land(&mut host, at.floor().as_ivec3());
    for (id, name) in [("falling_block", "Float"), ("snowball", "Snow"), ("area_effect_cloud", "Mist")] {
        host.run_console_command(&format!(
            "summon {id} {} {} {} {{CustomName:'{name}',CustomNameVisible:1b,Glowing:1b,NoGravity:1b,HasVisualFire:1b,Tags:[guide]}}",
            at.x, at.y, at.z
        ));
    }
    for line in ["team add guides", "team modify guides color aqua", "team join guides @e[tag=guide]"] {
        host.run_console_command(line);
    }
    for _ in 0..25 {
        send(&mut host, &mut guest);
    }
    let e = &guest.mobs.entities;
    let fall = guest.world.falling_blocks()[0].look();
    let ball = e.thrown[0].identity;
    assert_eq!(fall.0.name.as_str(), Some("Float"));
    assert_eq!(ball.map_data.name.as_str(), Some("Snow"));
    assert_eq!(e.clouds[0].identity.map_data.name.as_str(), Some("Mist"));
    for (map, uuid) in [fall, (ball.map_data, ball.uuid)] {
        assert!(!map.has(Flag::NoGravity) && map.has(Flag::CustomNameVisible) && map.has(Flag::HasVisualFire));
        assert!(map.has(Flag::Glowing) && uuid.is_some());
        assert_eq!(guest.scoreboard.outline_rgb(&uuid.to_string()), [85, 255, 255]);
    }
    let models =
        guest.block_models(1., viewer, guest.dial_of(&guest.session.player), &DrawDistance::fog_only(64.), None);
    assert!(models.iter().any(|b| b.block == Block::SAND && b.outline == Some([85, 255, 255])));
    for line in [
        "execute as @e[tag=guide] run data remove entity @s CustomName",
        "execute as @e[tag=guide] run data remove entity @s Glowing",
    ] {
        host.run_console_command(line);
    }
    for _ in 0..25 {
        send(&mut host, &mut guest);
    }
    let ball = guest.mobs.entities.thrown[0].identity;
    for (data, uuid) in [guest.world.falling_blocks()[0].look(), (ball.map_data, ball.uuid)] {
        assert_eq!(data.name.as_str(), None);
        assert!(!data.has(Flag::Glowing) && !uuid.is_some());
        assert!(!data.has(Flag::NoGravity));
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `Minecraft.startUseItem`: the hand that raises a shield doesn't swing,
/// whichever it is; a block the main hand places does.
#[test]
fn a_guests_arm_stays_still_as_it_raises_a_shield() {
    let (dir, mut host, mut guest) = pair("view-shield");
    settle(&mut host, &mut guest);
    guest.world = World::new_remote(Arc::new(Generator::new(7)), 2);
    guest.world.receive_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
    guest.session.player.pos = DVec3::new(4.5, 145., 4.5);
    (guest.session.player.yaw, guest.session.player.pitch) = (0., 0.);
    guest.world.set_block(IVec3::new(7, 146, 4), Block::DIRT);
    let sword = Some(Stack::new(Item::tool(ToolKind::Sword, Tier::Iron), 1));
    let shield = Some(Stack::new(Item::SHIELD, 1));
    let own = |text: &str| Some(voxelcraft::agent::item_argument::parse(text).unwrap());
    for (main, off, swings) in [
        (shield, None, false),
        (sword, shield, false),
        (None, shield, false),
        (sword, None, true),
        (Some(Stack::new(Block::STONE, 1)), shield, true),
        (own("iron_hoe"), shield, true),
        (own("iron_axe"), shield, false),
        (own("stick[blocks_attacks={}]"), None, false),
        (own("stick[consumable={animation:\"none\"}]"), None, false),
        (own("shield[!blocks_attacks]"), None, true),
    ] {
        guest.session.inventory = Default::default();
        guest.session.inventory.slots[0] = main;
        guest.session.inventory.offhand = off;
        guest.body.actions.selected = 0;
        guest.hand = Default::default();
        guest.use_button(true);
        assert_eq!(guest.hand.swing_time().is_some(), swings, "{main:?} {off:?}");
        guest.use_button(false);
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `LivingEntityRenderer.shouldShowName`: F1 hides names with the HUD, but
/// a team's follow the team's rule alone.
#[test]
fn names_go_with_the_hud_unless_a_team_shows_them() {
    let (mut game, dir) = crate::app::server::tests::open_test_server("view-names");
    let shown = |game: &Game| [GUEST, "Bo"].map(|name| game.name_tag("Sam", name).is_some());
    for line in ["team add red", "team join red Bo"] {
        game.run_console_command(line);
    }
    assert_eq!(shown(&game), [true, true]);
    game.show_hud = false;
    assert_eq!(shown(&game), [false, true]);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

/// Level event 1010 reaches everyone within 64 blocks of the jukebox
/// (`LevelEventHandler.playJukeboxSong`, `Hud.setNowPlaying`).
#[test]
fn a_guest_near_a_jukebox_sees_what_it_plays() {
    use crate::world::jukebox::{JUKEBOX, disc};
    let (dir, mut host, mut guest) = pair("view-record");
    let cell = glam::IVec3::new(8, 64, 8);
    host.world.load_test_column(glam::IVec2::ZERO, 63);
    let mut play = |away: f64| {
        host.world.set_block(cell, Block::AIR);
        assert!(host.world.set_block(cell, JUKEBOX));
        session(&mut host).player.pos = cell.as_dvec3() + DVec3::X * away;
        guest.view.bar.take();
        assert!(host.world.insert_disc(cell, Stack::new(disc(1), 1)));
        host.play_notes();
        settle(&mut host, &mut guest);
        guest.view.bar.shown(0.0).map(|(text, colour)| (text.to_string(), colour[..3] == [1.0; 3]))
    };
    let (line, white) = play(3.0).expect("a line");
    assert!(line.starts_with("Now Playing: "), "{line}");
    assert!(!white, "it runs through the colours");
    assert_eq!(play(70.0), None);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

fn give(text: &str) -> Option<Stack> {
    Some(voxelcraft::agent::item_argument::parse(text).unwrap_or_else(|e| panic!("{text}: {e}")))
}

#[test]
fn debug_stick_guest_selection_and_feedback_come_from_the_host() {
    let (dir, mut host, mut guest) = pair("debug-stick");
    settle(&mut host, &mut guest);
    host.run_console_command("op Alex");
    let feet = IVec3::new(40, 200, 8);
    let cell = feet + IVec3::new(2, 1, 0);
    let s = session(&mut host);
    s.set_mode(voxelcraft::rules::GameMode::Creative);
    s.player.pos = feet.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    s.inventory = Default::default();
    s.inventory.slots[0] = give("debug_stick");
    load_land(&mut host, feet);
    host.world.set_block(feet - IVec3::Y, Block::STONE);
    host.world.set_block(cell, Block::LOG);
    settle(&mut host, &mut guest);
    guest.mouse_grabbed = true;
    guest.body.actions.selected = 0;
    (guest.session.player.yaw, guest.session.player.pitch) = (0.0, 0.0);
    let click = |host: &mut Game, guest: &mut Game, attack| {
        for pressed in [true, false] {
            if attack {
                guest.attack_button(pressed);
            } else {
                guest.use_button(pressed);
            }
            settle(host, guest);
            host.drive_lan(0.05);
            settle(host, guest);
        }
        // LAN uses the existing per-peer title channel for a literal
        // action bar. Clear it to distinguish silence on the next click.
        std::mem::take(&mut guest.titles.action_bar).to_string()
    };
    assert_eq!(click(&mut host, &mut guest, true), r#"selected "axis" (y)"#);
    assert_eq!(guest.session.inventory.get(0), give("debug_stick[debug_stick_state={oak_log:axis}]"));
    assert_eq!(click(&mut host, &mut guest, false), r#""axis" to z"#);
    let edited = voxelcraft::commands::blocks::with_property(Block::LOG, "axis", "z").unwrap();
    assert_eq!(host.world.get_block(cell), Some(edited));
    assert_eq!(guest.world.get_block(cell), Some(edited));
    assert!(host.titles.action_bar.as_str().is_empty());
    host.run_console_command("deop Alex");
    assert_eq!(click(&mut host, &mut guest, false), "");
    assert_eq!(host.world.get_block(cell), Some(edited));
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `ItemStack.getUseAnimation` of what the guest holds, by the stack's own
/// `consumable` and `blocks_attacks`: no swing as it is raised, and the
/// host's word for how it is held, however long it takes (`consume_seconds`
/// has no limit).
#[test]
fn a_guests_own_components_hold_their_stack_up() {
    let (dir, mut host, mut guest) = pair("view-own-use");
    settle(&mut host, &mut guest);
    for (text, animation, duration) in [
        ("stick[consumable={animation:\"spear\"}]", UseAnimation::Spear, 32),
        ("stick[consumable={animation:\"drink\",consume_seconds:4000}]", UseAnimation::Drink, 80_000),
        ("stick[consumable={animation:\"spyglass\",consume_seconds:1000000}]", UseAnimation::Spyglass, 20_000_000),
        ("stick[blocks_attacks={}]", UseAnimation::Block, 72_000),
    ] {
        let s = session(&mut host);
        s.mode = voxelcraft::rules::GameMode::Survival;
        s.vitals.hunger.food = 8.0;
        s.inventory = Default::default();
        s.inventory.slots[0] = give(text);
        settle(&mut host, &mut guest);
        guest.body.actions.selected = 0;
        guest.hand = Default::default();
        guest.use_button(true);
        assert!(guest.hand.swing_time().is_none(), "{text}");
        guest.use_button(false);
        let mut entities = crate::entity::Entities::new(1);
        let s = &mut host.agents.players.get_mut(GUEST).unwrap().agent.session;
        if animation == UseAnimation::Block {
            assert!(s.start_blocking(0, &host.world));
        } else {
            s.tick_consumption(0, true, &mut entities).unwrap();
        }
        let held = state(&host.agents.players[GUEST].agent, GUEST);
        let mut copy = Agent::new(DVec3::ZERO);
        copy.session.inventory.slots[0] = give(text);
        apply(&mut copy, &held);
        let using = copy.session.using(0).unwrap_or_else(|| panic!("{text}: nothing in use"));
        assert_eq!((using.animation, using.duration), (animation, duration), "{text}");
        assert!(!copy.session.view_scoping(copy.selected), "{text}: only a spyglass is looked through");
        let s = session(&mut host);
        s.cancel_consumption();
        s.stop_blocking();
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// v1.14 leftovers: `ServerPlayerGameMode.useItemOn` and the client's
/// `MultiPlayerGameMode.performUseItemOn` ask the same: a sneaking guest with
/// both hands empty opens the chest, with a swing; with something in either
/// it doesn't.
#[test]
fn a_sneaking_guest_opens_a_chest_with_empty_hands() {
    let (dir, mut host, mut guest) = pair("view-sneak");
    settle(&mut host, &mut guest);
    guest.mouse_grabbed = true;
    let sneak = guest.settings.keys.get(crate::app::keys::Action::Sneak);
    guest.keys.insert(sneak);
    // A floor and a chest at eye height, two cells ahead, in open air.
    let feet = IVec3::new(8, 200, 8);
    session(&mut host).player.pos = feet.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    load_land(&mut host, feet);
    for x in -1..=3 {
        for z in -1..=1 {
            assert!(host.world.set_block(feet + IVec3::new(x, -1, z), Block::STONE));
        }
    }
    host.world.set_block(feet + IVec3::new(2, 1, 0), Block::CHEST);
    let shield = Some(Stack::new(Item::SHIELD, 1));
    let stick = Some(Stack::new(Item::STICK, 1));
    for (main, off, opens) in [(stick, None, false), (None, shield, false), (None, stick, false), (None, None, true)] {
        let s = session(&mut host);
        s.inventory = Default::default();
        (s.inventory.slots[0], s.inventory.offhand) = (main, off);
        s.player.pos = feet.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        s.player.vel = DVec3::ZERO;
        settle(&mut host, &mut guest);
        guest.body.actions.selected = 0;
        (guest.session.player.yaw, guest.session.player.pitch) = (0.0, 0.0);
        // The host hears that it sneaks first.
        guest.tick_lan_client();
        settle(&mut host, &mut guest);
        drive(&mut host);
        host.tick_agents();
        settle(&mut host, &mut guest);
        assert!(session(&mut host).player.sneaking);
        guest.hand = Default::default();
        guest.use_button(true);
        assert_eq!(guest.hand.swing_time().is_some(), off != shield, "{main:?} {off:?}");
        settle(&mut host, &mut guest);
        drive(&mut host);
        settle(&mut host, &mut guest);
        assert_eq!(guest.inventory_open, opens, "{main:?} {off:?}");
        assert_eq!(session(&mut host).shield_raised(), off == shield, "{main:?} {off:?}");
        guest.use_button(false);
        settle(&mut host, &mut guest);
        drive(&mut host);
    }
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `ClientPacketListener.findTotem`: what spins up is the stack that saved
/// the player, on the guest's screen as on the host's.
#[test]
fn a_guest_sees_the_stack_that_saved_it() {
    let (dir, mut host, mut guest) = pair("view-own-totem");
    let s = session(&mut host);
    s.mode = voxelcraft::rules::GameMode::Survival;
    s.inventory = Default::default();
    s.inventory.offhand = give("stick[death_protection={}]");
    settle(&mut host, &mut guest);
    guest.tick_views();
    let s = session(&mut host);
    s.vitals.damage(100.0, "was slain by a zombie", false);
    assert!(s.totem_saves(0) && s.inventory.offhand.is_none());
    settle(&mut host, &mut guest);
    guest.tick_views();
    assert!(guest.session.inventory.offhand.is_none());
    assert_eq!(guest.view.activation.map(|a| a.stack.item), Some(Item::STICK));
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// v1.14 leftovers: a guest sees the host's water take the lever, and sand
/// fall and break on a rail.
#[test]
fn a_guest_sees_what_is_washed_away_and_what_breaks() {
    let (dir, mut host, mut guest) = pair("view-washed");
    let feet = IVec3::new(8, 200, 8);
    session(&mut host).player.pos = feet.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
    load_land(&mut host, feet);
    let lever = voxelcraft::world::redstone_blocks::lever(0, false);
    let (washed, rail) = (feet + IVec3::X * 3, feet - IVec3::X * 2);
    for x in -4..=4 {
        for z in -4..=4 {
            host.world.set_block(feet + IVec3::new(x, -1, z), Block::STONE);
        }
    }
    host.world.set_block(washed, lever);
    host.world.set_block(rail, Block::RAIL);
    settle(&mut host, &mut guest);
    assert_eq!((guest.world.get_block(washed), guest.world.get_block(rail)), (Some(lever), Some(Block::RAIL)));

    // Water runs to the nearest edge of the floor, over the lever.
    host.world.set_block(washed - IVec3::X, Block::WATER);
    host.world.set_block(rail + IVec3::Y * 3, Block::SAND);
    settle(&mut host, &mut guest);
    assert_eq!(guest.world.falling_blocks().len(), 1);
    // The new land's own water has its turns too.
    for _ in 0..400 {
        host.world.tick_fluids(0.25);
        if host.world.get_block(washed) != Some(lever) {
            break;
        }
    }
    for _ in 0..20 {
        host.world.tick_falling(0.05);
    }
    assert!(host.world.get_block(washed).is_some_and(Block::is_water));
    let dropped_at = |p: IVec3| host.world.drops.iter().filter(|(at, _)| *at == p).count();
    assert_eq!((dropped_at(washed), dropped_at(rail)), (1, 1));
    settle(&mut host, &mut guest);
    assert!(guest.world.get_block(washed).unwrap().is_water());
    assert_eq!(guest.world.get_block(rail), Some(Block::RAIL));
    assert!(guest.world.falling_blocks().is_empty());
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// `LivingEntityRenderer.extractNameTags`: `/attribute` sets how far off a
/// player's name, the score under it and a mob's name show, for the host
/// and for a guest who looks at them, and a reset takes it back.
#[test]
fn an_attribute_moves_where_a_name_shows() {
    use crate::entity::MobKind;
    use voxelcraft::entity::attributes::NAME_DISTANCES;

    let (dir, mut host, mut guest) = pair("view-name-distance");
    host.virtual_pad("none");
    let seat = host.agents.players.keys().find(|n| *n != GUEST).expect("the seat's player").clone();
    let at = host.agents.players[GUEST].agent.session.player.pos;
    host.mobs.entities.mobs.clear();
    host.mobs.entities.spawn(MobKind::Pig, at + DVec3::X * 4.0);
    host.mobs.entities.ensure_mob_ids();
    let seen = |host: &mut Game, guest: &mut Game| {
        // A mob's look goes out now and then, not with every snapshot.
        for _ in 0..25 {
            send(host, guest);
        }
        let far = |g: &Game, viewer: &str| g.name_tag(viewer, &seat).expect("a name").distances;
        let pig = guest.mobs.entities.mobs.iter().find(|m| m.kind == MobKind::Pig).expect("the pig");
        (far(host, "Sam"), far(guest, GUEST), pig.attributes.as_ref().and_then(|a| a.name_distances()[0]))
    };
    assert_eq!(seen(&mut host, &mut guest), (NAME_DISTANCES, NAME_DISTANCES, None));
    for line in [
        &format!("attribute {seat} name_tag_distance base set 20"),
        &format!("attribute {seat} below_name_distance base set 40"),
        "attribute @e[type=pig,limit=1] name_tag_distance base set 3",
    ] {
        host.run_console_command(line);
    }
    assert_eq!(seen(&mut host, &mut guest), ([20.0, 40.0], [20.0, 40.0], Some(3.0)));
    for (who, id) in
        [(&*seat, "name_tag_distance"), (&*seat, "below_name_distance"), ("@e[type=pig,limit=1]", "name_tag_distance")]
    {
        host.run_console_command(&format!("attribute {who} {id} base reset"));
    }
    assert_eq!(seen(&mut host, &mut guest), (NAME_DISTANCES, NAME_DISTANCES, None));
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}
