//! v1.14 Track 6: what a stack's own components do on a guest's own screen,
//! through a real dedicated server and a windowless guest.
use super::appearance_tests::{join, open, pair, send, settle};
use super::*;
use crate::app::keys::Action;
use voxelcraft::agent::item_argument;

fn alex(host: &mut Game) -> &mut Agent {
    &mut host.agents.players.get_mut("Alex").unwrap().agent
}

#[test]
fn guest_book_signatures_come_from_the_joined_profile_and_survive_a_restart() {
    use crate::inventory::Stack;
    use voxelcraft::content::books;
    use voxelcraft::session::books::OFFHAND_SLOT;

    let (dir, mut host, mut guest) = pair("book-signatures");
    let agent = &mut host.agents.players.get_mut("Alex").unwrap().agent;
    let quill = Some(Stack::new(books::WRITABLE_BOOK, 1));
    let selected = agent.selected;
    agent.session.inventory.slots[selected] = quill;
    agent.session.inventory.offhand = quill;
    send(&mut host, &mut guest);
    // A local change after login cannot choose the author on the server.
    guest.lan.profile = "SomeoneElse".into();
    guest.finish_book_edit(OFFHAND_SLOT, vec!["雪\n🦊".into()], Some("Hiver".into()));
    settle(&mut host, &mut guest);
    let check = |host: &super::Game, guest: &super::Game, slot, title: &str, page: &str| {
        let stack = host.agents.players["Alex"].agent.session.inventory.get(slot).unwrap();
        assert_eq!(guest.book_in_slot(slot), Some(stack));
        let book = books::written(&stack).unwrap();
        assert_eq!((book.author.as_str(), book.title.as_str()), ("Alex", title));
        assert_eq!(book.pages, [page]);
    };
    check(&host, &guest, OFFHAND_SLOT, "Hiver", "雪\n🦊");
    assert_eq!(guest.book_in_slot(selected), quill);
    assert!(host.stop_server());
    drop((guest, host));
    let mut host = open(&dir);
    let mut guest = join(&dir, &mut host, "Alex");
    send(&mut host, &mut guest);
    check(&host, &guest, OFFHAND_SLOT, "Hiver", "雪\n🦊");
    // The older text command must use the restored profile too.
    guest.lan_command(r#"book sign "Notes" ["from the hotbar"]"#);
    settle(&mut host, &mut guest);
    check(&host, &guest, selected, "Notes", "from the hotbar");
    drop((guest, host));
    let _ = std::fs::remove_dir_all(dir);
}

/// `ClientboundUpdateAttributesPacket`: Java's client has its equipment's
/// modifiers, so its hearts, its speed and its reach are the server's.
#[test]
fn a_guest_has_what_its_own_stacks_add() {
    let (dir, mut host, mut guest) = pair("own-attributes");
    let club = item_argument::parse(
        "stick[attribute_modifiers=[\
         {type:\"max_health\",amount:20,operation:\"add_value\",id:\"a:b\",slot:\"mainhand\"},\
         {type:\"movement_speed\",amount:0.5,operation:\"add_multiplied_total\",id:\"a:b\",slot:\"mainhand\"},\
         {type:\"block_interaction_range\",amount:2,operation:\"add_value\",id:\"a:b\",slot:\"mainhand\"}]]",
    )
    .unwrap();
    let agent = alex(&mut host);
    agent.session.inventory = Default::default();
    agent.selected = 0;
    agent.session.inventory.slots[0] = Some(club);
    agent.session.sync_gear(0);
    agent.session.vitals.health = 36.0;
    let speed = agent.session.player.speed_attribute;
    assert!(speed.is_some());
    // Twice: every state replaces the last one's.
    for _ in 0..2 {
        send(&mut host, &mut guest);
        assert_eq!(guest.session.inventory.get(0), Some(club));
        assert_eq!((guest.session.vitals.health, guest.session.vitals.max_health()), (36.0, 40.0));
        assert_eq!(guest.session.player.speed_attribute, speed);
        assert_eq!(guest.session.block_reach(), 6.5);
    }
    // Another slot is picked here before the host hears of it.
    guest.body.actions.selected = 1;
    guest.tick_lan_client();
    assert_eq!(guest.session.player.speed_attribute, None);
    assert_eq!(guest.session.block_reach(), 4.5);
    drop((guest, host));
    let _ = std::fs::remove_dir_all(dir);
}

const TARGET: IVec3 = IVec3::new(11, 201, 8);

fn pick_scene(test: &str) -> (PathBuf, Box<Game>, Box<Game>) {
    let (dir, mut host, mut guest) = pair(test);
    host.world.load_test_column(glam::IVec2::ZERO, 199);
    let agent = alex(&mut host);
    agent.selected = 3;
    agent.session.player.pos = DVec3::new(8.5, 200., 8.5);
    (agent.session.player.yaw, agent.session.player.pitch) = (0., 0.);
    agent.session.inventory = Default::default();
    guest.mouse_grabbed = true;
    (guest.session.player.yaw, guest.session.player.pitch) = (0., 0.);
    (dir, host, guest)
}

/// The guest selects immediately. Only the host can swap or create stacks,
/// and the guest's next input must agree with the host's choice.
#[track_caller]
fn pick(host: &mut Game, guest: &mut Game, expected: usize) {
    let before = guest.session.inventory.clone();
    guest.press(Action::PickBlock);
    assert_eq!(guest.body.actions.selected, expected, "guest's immediate pick");
    assert_eq!(guest.session.inventory, before);
    settle(host, guest);
    let agent = alex(host);
    assert_eq!(agent.selected, expected, "host's pick");
    assert_eq!(guest.session.inventory, agent.session.inventory);
    host.drive_lan(0.05);
    assert_eq!(alex(host).selected, expected, "tick with the pre-click input");
    guest.tick_lan_client();
    settle(host, guest);
    host.drive_lan(0.05);
    assert_eq!(alex(host).selected, expected, "next input");
}

#[test]
fn guest_pick_block_matches_pot_decorations_and_keeps_contents_private() {
    use crate::inventory::components::PotDecorations;
    use crate::world::utilities::{DECORATED_POT, pots::pot_item};

    let (dir, mut host, mut guest) = pick_scene("pick-pot");
    let mut pattern = PotDecorations::all_brick();
    pattern.sides[PotDecorations::FRONT] = Some(item_argument::parse("angler_pottery_sherd").unwrap());
    let pot = pot_item(pattern);
    let treasure = item_argument::parse("diamond").unwrap();
    assert!(host.world.set_block(TARGET, DECORATED_POT));
    host.world.set_pot_decorations(TARGET, pattern);
    assert!(host.world.decorated_pot_insert(TARGET, treasure));
    let s = &mut alex(&mut host).session;
    // The guest has turned since the server's last movement tick.
    s.player.yaw = std::f32::consts::FRAC_PI_2;
    pattern.sides.swap(PotDecorations::FRONT, PotDecorations::BACK);
    s.inventory.slots[0] = Some(pot_item(pattern));
    s.inventory.slots[6] = Some(pot);
    send(&mut host, &mut guest);
    assert_eq!(guest.world.decorated_pot_item(TARGET), None);
    pick(&mut host, &mut guest, 6);

    // Leave just the wrong pattern. Survival gets nothing, Creative gets
    // the pot from the host with its decorations alone.
    alex(&mut host).inventory.slots[6] = None;
    send(&mut host, &mut guest);
    pick(&mut host, &mut guest, 6);
    assert_eq!(guest.session.inventory.get(6), None);
    alex(&mut host).set_mode(GameMode::Creative);
    send(&mut host, &mut guest);
    pick(&mut host, &mut guest, 6);
    assert_eq!(guest.session.inventory.get(6), Some(pot));
    assert_eq!(host.world.decorated_pot_item(TARGET), Some(treasure));
    assert!(host.stop_server());
    drop((host, guest));

    // The player's pick and the world's stored item survive independently.
    let mut host = open(&dir);
    host.world.load_test_column(glam::IVec2::ZERO, 199);
    let mut guest = join(&dir, &mut host, "Alex");
    send(&mut host, &mut guest);
    assert_eq!(guest.body.actions.selected, 6);
    assert_eq!(guest.session.inventory.get(6), Some(pot));
    assert_eq!(guest.world.pot_item_at(TARGET), Some(pot));
    assert_eq!(guest.world.decorated_pot_item(TARGET), None);
    assert_eq!(host.world.decorated_pot_item(TARGET), Some(treasure));
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn guest_pick_block_targets_lights_with_the_main_hand_and_copies_only_the_level() {
    let (dir, mut host, mut guest) = pick_scene("pick-light");
    let six = item_argument::parse(r#"light[block_state={level:"6"}]"#).unwrap();
    let wet = item_argument::parse(r#"light[block_state={level:"6",waterlogged:"true"}]"#).unwrap();
    assert!(host.world.set_block(TARGET, wet.apply_block_state(Block::LIGHT)));
    assert!(host.world.set_block(TARGET + IVec3::X, Block::STONE));
    let s = &mut alex(&mut host).session;
    s.inventory.slots[0] = Some(Stack::new(Block::STONE, 1));
    s.inventory.slots[1] = Some(wet);
    s.inventory.slots[3] = Some(Stack::new(Block::LIGHT, 1));
    s.inventory.slots[7] = Some(Stack { count: 4, ..six });
    send(&mut host, &mut guest);
    pick(&mut host, &mut guest, 7);

    // Select a light and pick before the next movement tick. The host must
    // swap the matching stack out of the grid into that newly selected slot.
    alex(&mut host).inventory.slots.swap(7, 12);
    send(&mut host, &mut guest);
    guest.press(Action::Hotbar4);
    pick(&mut host, &mut guest, 3);
    assert_eq!(guest.session.inventory.get(3), Some(Stack { count: 4, ..six }));
    assert_eq!(guest.session.inventory.get(12), Some(Stack::new(Block::LIGHT, 1)));

    // A light held only in the off hand lets the ray reach the wall.
    alex(&mut host).inventory.swap_offhand(3);
    send(&mut host, &mut guest);
    pick(&mut host, &mut guest, 0);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}

/// A protocol 25 guest can still send "pick" alone. The host decides if
/// the current player can use it, even when the guest bypasses its keys.
#[test]
fn guest_pick_block_command_respects_open_menus_and_spectator_mode() {
    let (dir, mut host, mut guest) = pick_scene("pick-access");
    let stone = Some(Stack::new(Block::STONE, 3));
    assert!(host.world.set_block(TARGET, Block::STONE));
    alex(&mut host).inventory.slots[12] = stone;
    send(&mut host, &mut guest);
    guest.lan_command("inventory");
    guest.lan_command("pick");
    settle(&mut host, &mut guest);
    assert!(guest.inventory_open);
    assert_eq!(guest.session.inventory.get(12), stone);
    guest.lan_command("close");
    alex(&mut host).set_mode(GameMode::Spectator);
    guest.lan_command("pick");
    settle(&mut host, &mut guest);
    assert!(!guest.inventory_open);
    assert_eq!(guest.session.inventory.get(12), stone);
    alex(&mut host).set_mode(GameMode::Survival);
    guest.lan_command("pick");
    settle(&mut host, &mut guest);
    assert_eq!(guest.session.inventory.get(3), stone);
    assert_eq!(guest.session.inventory.get(12), None);
    drop((host, guest));
    let _ = std::fs::remove_dir_all(dir);
}
