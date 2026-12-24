//! Player departures through the server, including two packets in the
//! same poll. No intervening simulation tick or renderer is required.

use super::*;
use crate::app::dimension::Arrival;
use crate::app::server::tests::{join_player, open_test_server, start_test_server, test_merchant};
use crate::entity::{Entities, MobKind, PlayerId, minecart::CartKind};
use crate::item::Item;
use voxelcraft::session::PlayerSession;

fn carried(s: &PlayerSession, item: Item) -> u32 {
    s.inventory.slots.iter().flatten().filter(|s| s.item == item).map(|s| u32::from(s.count)).sum()
}

fn dropped(e: &Entities, item: Item) -> u32 {
    e.items.iter().filter(|i| i.stack.item == item).map(|i| u32::from(i.stack.count)).sum()
}

fn click(slot: u16) -> Packet {
    Packet::Click { slot, right: false, shift: false, revision: 0, grid_size: 2, selected: None }
}

fn send(
    game: &mut Game,
    client: &mut Connection,
    packets: impl IntoIterator<Item = Packet>,
    done: impl Fn(&Game) -> bool,
) {
    for packet in packets {
        client.send(packet).unwrap();
    }
    client.flush().unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(game) {
        game.poll_lan();
        assert!(Instant::now() < deadline, "packets applied");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Leave the cursor and a second stack in the player's own 2x2 grid.
fn open_grid(game: &mut Game, client: &mut Connection) {
    let a = &mut game.agents.players.get_mut("Alex").unwrap().agent;
    a.session.inventory.slots[0] = Some(Stack::new(Item::DIAMOND, 5));
    a.session.inventory.slots[1] = Some(Stack::new(Item::COAL, 2));
    send(game, client, [Packet::Command("inventory".into()), click(0), click(100), click(1)], |g| {
        let a = &g.agents.players["Alex"].agent;
        a.grid.cells[0] == Some(Stack::new(Item::DIAMOND, 5))
            && a.session.inventory.cursor == Some(Stack::new(Item::COAL, 2))
    });
}

#[test]
fn kill_then_respawn_in_one_poll_drops_the_cursor_and_grid_once_and_frees_the_ride() {
    let (mut game, dir) = open_test_server("departure-death");
    let mut alex = join_player(&mut game, "Alex");
    let _bo = join_player(&mut game, "Bo");
    game.run_console_command("op Alex");
    let at = game.agents.players["Alex"].agent.session.player.pos;
    game.mobs.entities.spawn(MobKind::Cow, at);
    game.run_console_command("ride Alex mount @e[type=cow,limit=1]");
    let id = game.agents.players["Alex"].id;
    let vehicle = game.mobs.entities.mount_for_player(id).expect("Alex rides the cow");
    open_grid(&mut game, &mut alex);
    let died_at = game.agents.players["Alex"].agent.session.player.pos.floor().as_ivec3();
    send(&mut game, &mut alex, [Packet::Command("/kill @s".into()), Packet::Command("respawn".into())], |g| {
        g.agents.players["Alex"].agent.session.respawns > 0
    });
    let a = &game.agents.players["Alex"].agent;
    assert_eq!(a.session.last_death, Some((died_at, Dimension::Overworld)));
    assert_eq!(a.session.player.vehicle, None);
    assert_eq!(game.mobs.entities.mount_for_player(id), None);
    assert!(a.session.inventory.cursor.is_none() && a.grid.cells.iter().all(Option::is_none));
    assert_eq!(carried(&a.session, Item::DIAMOND) + carried(&a.session, Item::COAL), 0);
    assert_eq!((dropped(&game.mobs.entities, Item::DIAMOND), dropped(&game.mobs.entities, Item::COAL)), (5, 2));
    game.run_console_command("ride Bo mount @e[type=cow,limit=1]");
    assert_eq!(game.agents.players["Bo"].agent.session.player.vehicle, Some(vehicle));
    assert_eq!(game.mobs.entities.mount(vehicle).unwrap().player_passenger, Some(game.agents.players["Bo"].id));
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_shared_boat_keeps_its_other_player_then_waits_for_its_sole_rider_across_restart() {
    let (mut game, dir) = open_test_server("departure-boat");
    let mut alex = join_player(&mut game, "Alex");
    let _bo = join_player(&mut game, "Bo");
    let alex_id = game.agents.players["Alex"].id;
    let bo_id = game.agents.players["Bo"].id;
    let pos = game.agents.players["Alex"].agent.session.player.pos;
    let boat = game.mobs.entities.spawn_cart(CartKind::Boat { wood: 0, chest: false }, pos);
    let cart = game.mobs.entities.cart_mut(boat).unwrap();
    (cart.rider, cart.second_rider) = (Some(alex_id), Some(bo_id));
    for bot in game.agents.players.values_mut() {
        bot.agent.session.player.vehicle = Some(boat);
    }
    open_grid(&mut game, &mut alex);
    game.run_console_command("kick Alex");
    let cart = game.mobs.entities.cart(boat).unwrap();
    assert_eq!((cart.rider, cart.second_rider), (Some(bo_id), None));
    assert_eq!(game.agents.players["Bo"].agent.session.player.vehicle, Some(boat));
    game.run_console_command("kick Bo");
    assert!(game.mobs.entities.cart(boat).is_none());
    assert!(game.stop_server());
    drop(game);

    let mut game = start_test_server(&dir);
    let _alex = join_player(&mut game, "Alex");
    let a = &game.agents.players["Alex"].agent;
    assert_eq!((a.session.id, a.session.player.vehicle), (alex_id, None));
    assert_eq!((carried(&a.session, Item::DIAMOND), carried(&a.session, Item::COAL)), (5, 2));
    assert!(a.session.inventory.cursor.is_none() && a.grid.cells.iter().all(Option::is_none));
    assert!(game.mobs.entities.cart(boat).is_none(), "another login cannot load Bo's boat");
    let _bo = join_player(&mut game, "Bo");
    assert_eq!(game.agents.players["Bo"].agent.session.player.vehicle, Some(boat));
    assert_eq!(game.mobs.entities.cart(boat).unwrap().rider, Some(bo_id));
    assert_eq!(game.mobs.entities.minecarts.iter().filter(|c| c.id == boat).count(), 1);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_chest_boat_click_followed_by_disconnect_saves_the_cursor_and_cargo_separately() {
    let (mut game, dir) = open_test_server("departure-cargo");
    let mut alex = join_player(&mut game, "Alex");
    let s = &mut game.agents.players.get_mut("Alex").unwrap().agent.session;
    let boat = game.mobs.entities.spawn_cart(CartKind::Boat { wood: 0, chest: true }, s.player.pos);
    let cart = game.mobs.entities.cart_mut(boat).unwrap();
    cart.rider = Some(s.id);
    s.player.vehicle = Some(boat);
    cart.slots[0] = Some(Stack::new(Item::DIAMOND, 3));
    cart.slots[1] = Some(Stack::new(Item::EMERALD, 5));
    send(
        &mut game,
        &mut alex,
        [Packet::Command("inventory".into()), click(200), Packet::Disconnect("Leaving".into())],
        |g| g.agents.offline.contains_key("Alex"),
    );
    assert!(game.mobs.entities.cart(boat).is_none());
    assert!(game.stop_server());
    drop(game);
    let mut game = start_test_server(&dir);
    let _alex = join_player(&mut game, "Alex");
    let s = &game.agents.players["Alex"].agent.session;
    assert_eq!(s.player.vehicle, Some(boat));
    assert_eq!((carried(s, Item::DIAMOND), carried(s, Item::EMERALD)), (3, 0));
    assert!(s.inventory.cursor.is_none() && game.mobs.entities.items.is_empty());
    let cart = game.mobs.entities.cart(boat).unwrap();
    assert_eq!(cart.rider, Some(s.id));
    assert_eq!(cart.slots[0], None);
    assert_eq!(cart.slots[1], Some(Stack::new(Item::EMERALD, 5)));
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_guest_leaving_the_nether_settles_their_work_in_the_source_even_if_rerouted() {
    let (mut game, dir) = open_test_server("departure-nether");
    let at = DVec3::new(2.5, 80.0, 4.5);
    game.agents.insert("Alex".into(), Agent::new(at));
    game.agents.players.get_mut("Alex").unwrap().dimension = Some(Dimension::Nether);
    let _alex = join_player(&mut game, "Alex");
    let _bo = join_player(&mut game, "Bo");
    let nether = game.level_index(Dimension::Nether).unwrap();
    game.levels[nether].entities.spawn(MobKind::Cow, at);
    game.run_console_command("execute in the_nether run ride Alex mount @e[type=cow,limit=1]");
    let id = game.levels[nether].players["Alex"].id;
    assert!(game.levels[nether].entities.mount_for_player(id).is_some());
    game.with_level(nether, |g| {
        let mut peer = g.lan.peers.remove(0);
        g.peer_open(&mut peer, Container::Anvil(at.floor().as_ivec3()));
        assert!(peer.open);
        g.lan.peers.insert(0, peer);
        let a = &mut g.agents.players.get_mut("Alex").unwrap().agent;
        a.session.inventory.slots.fill(Some(Stack::new(Item::STICK, 64)));
        a.session.inventory.cursor = Some(Stack::new(Item::DIAMOND, 4));
        a.session.work[0] = Some(Stack::new(Item::COAL, 3));
        assert!(a.session.set_anvil_name("Leaving"));
    });
    game.run_console_command("tp Alex Bo");
    game.run_console_command("execute in the_end run tp Alex 0 80 0");
    assert!(!game.lan.peers[0].open);
    let trip = &mut game.player_trips[0];
    assert_eq!((trip.bot.id, trip.to), (id, Dimension::End));
    let s = &mut trip.bot.agent.session;
    assert_eq!(s.player.vehicle, None);
    assert!(s.work.iter().all(Option::is_none) && s.inventory.cursor.is_none());
    assert!(s.inventory.take_spill().is_empty());
    s.work[0] = Some(Stack::new(Item::COAL, 3));
    assert_eq!(s.anvil_name(), None, "restoring an identical input cannot revive a name");
    s.work[0] = None;
    let old = &game.levels[nether].entities;
    assert_eq!(old.mount_for_player(id), None);
    assert_eq!((dropped(old, Item::COAL), dropped(old, Item::DIAMOND)), (3, 4));
    assert!(game.mobs.entities.items.is_empty());
    game.run_console_command("kick Alex");
    assert_eq!(game.agents.offline["Alex"]["dimension"], Dimension::End.name());
    assert_eq!(dropped(&game.levels[nether].entities, Item::COAL), 3);
    assert_eq!(carried(&game.agents.players["Bo"].agent.session, Item::DIAMOND), 0);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn only_the_player_who_leaves_closes_their_menu_and_dismounts() {
    let (mut game, dir) = open_test_server("departure-host");
    let _alex = join_player(&mut game, "Alex");
    // Exercise desktop ownership without a window.
    game.server = None;
    game.lan.profile = "Host".into();
    game.virtual_pad("inventory");
    let pad = game.agents.players["Player2"].id;
    let guest = game.agents.players["Alex"].id;
    let at = game.session.player.pos;
    game.mobs.entities.spawn(MobKind::Cow, at);
    game.run_console_command("ride Host mount @e[type=cow,limit=1]");
    assert!(game.session.player.vehicle.is_some());
    let boat = game.mobs.entities.spawn_cart(CartKind::Boat { wood: 0, chest: false }, at);
    let cart = game.mobs.entities.cart_mut(boat).unwrap();
    (cart.rider, cart.second_rider) = (Some(pad), Some(guest));
    for bot in game.agents.players.values_mut() {
        bot.agent.session.player.vehicle = Some(boat);
    }
    game.agents.players.get_mut("Player2").unwrap().agent.session.work[0] = Some(Stack::new(Item::COAL, 3));
    let cell = at.floor().as_ivec3();
    let mut chest = Chest::default();
    chest.slots[1] = Some(Stack::new(Item::DIAMOND, 4));
    game.world.lend_chest(cell, chest);
    game.body.container = Container::Chest(cell);
    game.inventory_open = true;
    game.session.inventory.cursor = Some(Stack::new(Item::LAPIS_LAZULI, 7));
    game.open_level(Dimension::Nether);
    assert!(game.switch_dimension(Dimension::Nether, Arrival::Command { pos: at }));
    let source = &game.levels[game.level_index(Dimension::Overworld).unwrap()];
    assert_eq!(source.entities.mount_for_player(PlayerId::HOST), None);
    assert_eq!(source.entities.claim_rider(pad), Some(boat));
    assert_eq!(source.entities.cart(boat).unwrap().second_rider, Some(guest));
    assert_eq!(source.players["Alex"].agent.session.player.vehicle, Some(boat));
    assert_eq!(source.world.lent_chest(), None);
    assert!(!game.inventory_open && game.pad_menu("Player2").is_some());
    assert_eq!(game.session.ender.slots[1], chest.slots[1]);
    assert_eq!(carried(&game.session, Item::LAPIS_LAZULI), 7);
    assert_eq!(source.players["Player2"].agent.session.work[0], Some(Stack::new(Item::COAL, 3)));
    assert_eq!(game.session.player.vehicle, None);
    assert_eq!(source.players["Player2"].agent.session.player.vehicle, Some(boat));
    game.run_console_command("tp Player2 Host");
    let source = &game.levels[game.level_index(Dimension::Overworld).unwrap()];
    assert_eq!(source.entities.claim_rider(pad), None);
    assert_eq!(source.entities.cart(boat).unwrap().rider, Some(guest));
    assert!(game.pad_menu("Player2").is_none());
    let passenger = &game.bot_anywhere(pad).unwrap().agent.session;
    assert_eq!(passenger.player.vehicle, None);
    assert_eq!(carried(passenger, Item::COAL), 3);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_merchant_changes_hands_on_host_death_and_guest_departure_without_a_mob_tick() {
    use crate::enchant::{Enchantment, Enchants};
    use crate::item::{Tier, ToolKind};
    let (mut game, dir) = open_test_server("departure-customer");
    let _alex = join_player(&mut game, "Alex");
    game.server = None;
    game.lan.profile = "Host".into();
    game.virtual_pad("none");
    let guest = game.agents.players["Alex"].id;
    let controller = game.agents.players["Player2"].id;
    let merchant = test_merchant(&mut game.mobs.entities, game.session.player.pos);
    let customer = |g: &Game| g.mobs.entities.merchant(merchant).unwrap().villager.as_ref().unwrap().customer;
    game.open_merchant(merchant);
    assert_eq!(customer(&game), Some(PlayerId::HOST));
    let mut peer = game.lan.peers.remove(0);
    game.peer_open(&mut peer, Container::Trading(merchant));
    assert!(!peer.open && !game.open_pad_trading(merchant));
    game.lan.peers.push(peer);
    let sword = Item::tool(ToolKind::Sword, Tier::Iron);
    game.session.inventory.slots.fill(Some(Stack::new(Item::STICK, 64)));
    game.session.inventory.cursor =
        Some(Stack { enchants: Enchants::NONE.with(Enchantment::VanishingCurse, 1), ..Stack::new(sword, 1) });
    game.session.work[0] = Some(Stack::new(Item::EMERALD, 7));
    game.run_console_command("kill Host");
    assert!(game.session.vitals.is_dead() && !game.inventory_open);
    assert_eq!(customer(&game), None);
    assert_eq!(dropped(&game.mobs.entities, sword), 0, "the cursor never escaped as overflow");
    assert_eq!(dropped(&game.mobs.entities, Item::EMERALD), 7);
    let mut peer = game.lan.peers.remove(0);
    game.peer_open(&mut peer, Container::Trading(merchant));
    assert!(peer.open && !game.open_pad_trading(merchant));
    assert_eq!(customer(&game), Some(guest));
    game.disconnect_peer(&mut peer, "Leaving");
    assert!(game.open_pad_trading(merchant));
    assert_eq!(customer(&game), Some(controller));
    game.run_console_command("tp Player2 200 180 200");
    game.drive_pads(voxelcraft::simulation::TICK_SECONDS);
    assert_eq!(customer(&game), None);
    assert!(game.pad_menu("Player2").is_none());
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn keep_inventory_returns_payments_and_releases_only_the_dead_guests_trade() {
    let (mut game, dir) = open_test_server("departure-trade");
    game.gamerules.set("keep_inventory", "true").unwrap();
    let _alex = join_player(&mut game, "Alex");
    let _bo = join_player(&mut game, "Bo");
    for (i, name) in ["Alex", "Bo"].into_iter().enumerate() {
        let bot = game.agents.players.get_mut(name).unwrap();
        let session = &mut bot.agent.session;
        let merchant = test_merchant(&mut game.mobs.entities, session.player.pos);
        session.work[0] = Some(Stack::new(Item::EMERALD, 3));
        session.inventory.cursor = Some(Stack::new(Item::DIAMOND, 1));
        let mut peer = game.lan.peers.remove(i);
        game.peer_open(&mut peer, Container::Trading(merchant));
        assert!(peer.open);
        game.lan.peers.insert(i, peer);
    }
    let bo = game.agents.players["Bo"].id;
    game.run_console_command("kill Alex");
    let a = &game.agents.players["Alex"].agent.session;
    assert!(a.vitals.is_dead());
    assert_eq!((carried(a, Item::EMERALD), carried(a, Item::DIAMOND)), (3, 1));
    assert!(a.inventory.cursor.is_none() && a.work.iter().all(Option::is_none));
    let b = &game.agents.players["Bo"].agent.session;
    assert_eq!(b.work[0], Some(Stack::new(Item::EMERALD, 3)));
    assert_eq!(b.inventory.cursor, Some(Stack::new(Item::DIAMOND, 1)));
    assert!(game.mobs.entities.items.is_empty());
    assert!(!game.lan.peers[0].open && game.lan.peers[1].open);
    let customers = game
        .mobs
        .entities
        .mobs
        .iter()
        .filter_map(|m| m.villager.as_ref())
        .map(|v| (v.customer, v.trading))
        .collect::<Vec<_>>();
    assert_eq!(customers, [(None, false), (Some(bo), true)]);
    // A dead player cannot acquire a fresh seat or screen.
    game.run_console_command("ride Alex mount @e[type=villager,limit=1]");
    assert_eq!(game.agents.players["Alex"].agent.session.player.vehicle, None);
    let mut peer = game.lan.peers.remove(0);
    game.peer_open(&mut peer, Container::Inventory);
    assert!(!peer.open);
    game.lan.peers.insert(0, peer);
    assert!(game.stop_server());
    drop(game);

    let mut game = start_test_server(&dir);
    let _alex = join_player(&mut game, "Alex");
    let a = &game.agents.players["Alex"].agent.session;
    assert!(a.vitals.is_dead());
    let id = a.id;
    // A second notification for the saved death cannot reinterpret the
    // player's kept items under a later rule.
    game.gamerules.set("keep_inventory", "false").unwrap();
    game.command_death(id);
    let a = &game.agents.players["Alex"].agent.session;
    assert_eq!((carried(a, Item::EMERALD), carried(a, Item::DIAMOND)), (3, 1));
    assert!(game.mobs.entities.items.is_empty());
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_controller_cannot_take_an_away_guests_profile() {
    let (mut game, dir) = open_test_server("departure-pad-profile");
    game.agents.insert("Player2".into(), Agent::new(game.session.player.pos));
    game.agents.players.get_mut("Player2").unwrap().dimension = Some(Dimension::Nether);
    let _guest = join_player(&mut game, "Player2");
    let i = game.level_index(Dimension::Nether).unwrap();
    let id = game.levels[i].players["Player2"].id;
    game.virtual_pad("inventory");
    assert!(game.pad_menu("Player3").is_some());
    assert!(!game.agents.players.contains_key("Player2"));
    game.run_console_command("kick Player2");
    assert_eq!(game.agents.offline["Player2"]["id"], id.0);
    assert!(game.pad_menu("Player3").is_some());
    assert!(game.levels[i].players.is_empty());
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_online_save_of_a_full_inventory_drops_its_overflow_once_after_restart() {
    let (mut game, dir) = open_test_server("departure-online-save");
    let mut alex = join_player(&mut game, "Alex");
    open_grid(&mut game, &mut alex);
    let a = &mut game.agents.players.get_mut("Alex").unwrap().agent;
    a.session.inventory.slots.fill(Some(Stack::new(Item::STICK, 64)));
    game.save_all();
    let a = &game.agents.players["Alex"].agent;
    assert_eq!(a.session.inventory.cursor, Some(Stack::new(Item::COAL, 2)));
    assert_eq!(a.grid.cells[0], Some(Stack::new(Item::DIAMOND, 5)));
    assert!(game.mobs.entities.items.is_empty());
    assert!(game.stop_server());
    drop(game);

    let mut game = start_test_server(&dir);
    let _alex = join_player(&mut game, "Alex");
    game.tick_agents();
    game.tick_agents();
    let a = &mut game.agents.players.get_mut("Alex").unwrap().agent;
    assert!(a.session.inventory.cursor.is_none() && a.grid.cells.iter().all(Option::is_none));
    assert!(a.session.inventory.take_spill().is_empty());
    assert_eq!(carried(&a.session, Item::STICK), 64 * crate::inventory::SLOTS as u32);
    assert_eq!((dropped(&game.mobs.entities, Item::COAL), dropped(&game.mobs.entities, Item::DIAMOND)), (2, 5));
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_short_teleport_keeps_a_table_but_moving_out_of_reach_closes_only_that_players_grid() {
    let (mut game, dir) = open_test_server("departure-table");
    let _alex = join_player(&mut game, "Alex");
    game.server = None;
    game.lan.profile = "Host".into();
    let feet = DVec3::new(1.5, 150.0, 1.5);
    let at = IVec3::new(2, 150, 1);
    let mut chunks = rustc_hash::FxHashMap::default();
    chunks.insert(chunk_of(at), Arc::new(ChunkData::Uniform(Block::AIR)));
    game.world = World::new_headless(Arc::new(Generator::new(1)), chunks, 2);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !game.world.is_loaded(at) {
        game.world.update(feet);
        assert!(Instant::now() < deadline, "crafting table chunk loaded");
        std::thread::yield_now();
    }
    assert!(game.world.set_block_by_command(at, Block::CRAFTING_TABLE));
    game.session.player.pos = feet;
    game.agents.players.get_mut("Alex").unwrap().agent.session.player.pos = feet;
    game.open_block_screen(at, Block::CRAFTING_TABLE);
    game.craft.cells[8] = Some(Stack::new(Item::DIAMOND, 2));
    let mut peer = game.lan.peers.remove(0);
    game.peer_open(&mut peer, Container::CraftingTable(Some(at)));
    game.lan.peers.push(peer);
    game.agents.players.get_mut("Alex").unwrap().agent.grid.cells[8] = Some(Stack::new(Item::COAL, 3));
    game.run_console_command("tp Host 4 150 4");
    game.update_items();
    assert!(game.inventory_open && game.craft.cells[8].is_some());
    game.run_console_command("tp Alex 110 150 1");
    game.drive_lan(voxelcraft::simulation::TICK_SECONDS);
    assert!(!game.lan.peers[0].open && game.inventory_open);
    let a = &game.agents.players["Alex"].agent;
    assert_eq!(a.grid, Grid::new(2));
    assert_eq!(carried(&a.session, Item::COAL), 3);
    game.run_console_command("tp Host 120 150 1");
    game.update_items();
    assert!(!game.inventory_open);
    assert_eq!(game.craft, Grid::new(2));
    assert_eq!(carried(&game.session, Item::DIAMOND), 2);
    drop(game);
    let _ = std::fs::remove_dir_all(dir);
}
