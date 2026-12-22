use super::*;
use crate::crafting::Grid;
use crate::entity::Entities;
use crate::item::Item;
use crate::rules::GameMode;
use crate::session::storage::{Storage, StorageScreen, StorageSlot};
use crate::world::World;
use glam::DVec3;

const MOD: &str = "shop";

fn stack(item: Item, n: u8) -> Stack {
    Stack::new(item, n)
}

/// Slot 0 holds 10 arrows, 1 is empty, 2 an output of 6 sticks, 3 a locked
/// picture of 5 arrows, 4 a button drawn as 7 arrows.
fn spec(on_close: OnClose) -> MenuSpec {
    MenuSpec {
        owner: MOD.into(),
        name: "main".into(),
        title: Text::from("Shop"),
        rows: 1,
        slots: vec![
            Slot::new(Rule::Normal, stack(Item::ARROW, 10)),
            Slot::default(),
            Slot::new(Rule::Output, stack(Item::STICK, 6)),
            Slot::new(Rule::Locked, stack(Item::ARROW, 5)),
            Slot::new(Rule::Button, stack(Item::ARROW, 7)),
        ],
        on_close,
    }
}

fn player(id: u32) -> PlayerSession {
    let mut s = PlayerSession::new(PlayerId(id), DVec3::new(0.5, 150.0, 0.5));
    s.inventory = Default::default();
    s
}

struct Table {
    world: World,
    entities: Entities,
    menus: ModMenus,
}

impl Table {
    fn new() -> Self {
        let generator = std::sync::Arc::new(crate::world::terrain::Generator::new(7));
        Self {
            world: World::new_headless(generator, Default::default(), 2),
            entities: Entities::new(42),
            menus: ModMenus::default(),
        }
    }

    fn screen<'a>(&'a mut self, session: &'a mut PlayerSession, id: u32) -> StorageScreen<'a> {
        StorageScreen { session, world: &mut self.world, entities: &mut self.entities, storage: Storage::Mod(id) }
    }

    /// Everything of `item` that is somewhere real.
    fn count(&self, item: Item, players: &[&PlayerSession]) -> u32 {
        let n = |s: &Stack| if s.item == item { u32::from(s.count) } else { 0 };
        let held = players.iter().map(|p| {
            let i = &p.inventory;
            i.slots.iter().chain([&i.cursor, &i.offhand]).flatten().map(n).sum::<u32>()
        });
        let s = self.menus.lock();
        let open: u32 = s.menus.values().flat_map(|m| m.kept().slots).map(|(_, s)| n(&s)).sum();
        let kept: u32 = s.kept.values().flat_map(|k| &k.slots).map(|(_, s)| n(s)).sum();
        held.sum::<u32>() + open + kept + self.entities.items.iter().map(|i| n(&i.stack)).sum::<u32>()
    }
}

fn clicks(menus: &ModMenus) -> Vec<(usize, u8, Click)> {
    let events = menus.take_events().into_iter();
    events
        .filter_map(|e| match e.what {
            What::Clicked { slot, button, click } => Some((slot, button, click)),
            What::Closed => None,
        })
        .collect()
}

#[test]
fn every_click_obeys_the_slot_it_is_on() {
    let mut t = Table::new();
    let mut p = player(3);
    let id = t.menus.create(spec(OnClose::Return)).unwrap();
    p.open_mod_menu(&t.menus, id).unwrap();
    let at = StorageSlot::Container;
    let before = t.menus.view(id).unwrap().slots;

    // Neither a locked slot nor a button gives or takes anything, whatever
    // the click; only the button says so.
    for held in [None, Some(stack(Item::ARROW, 3))] {
        for slot in [3, 4] {
            p.inventory.cursor = held;
            p.inventory.slots[2] = Some(stack(Item::DIAMOND, 1));
            let mut s = t.screen(&mut p, id);
            s.click(at(slot), false);
            s.click(at(slot), true);
            if held.is_none() {
                s.quick_move(at(slot));
                s.swap(at(slot), 2);
                s.throw(at(slot), false);
                s.throw(at(slot), true);
            }
            assert_eq!(p.inventory.cursor, held);
            assert_eq!(p.inventory.slots[2], Some(stack(Item::DIAMOND, 1)));
        }
    }
    assert_eq!(t.menus.view(id).unwrap().slots, before);
    assert!(t.entities.items.is_empty());
    use Click::*;
    assert_eq!(
        clicks(&t.menus),
        [
            (4, 0, Pickup),
            (4, 1, Pickup),
            (4, 0, QuickMove),
            (4, 2, Swap),
            (4, 0, Throw),
            (4, 1, Throw),
            (4, 0, Pickup),
            (4, 1, Pickup)
        ]
    );

    // An output gives, whole or by half, and takes nothing.
    p.inventory.cursor = Some(stack(Item::STICK, 2));
    p.inventory.slots[2] = Some(stack(Item::STICK, 1));
    let mut s = t.screen(&mut p, id);
    assert!(!s.may_place(at(2), &stack(Item::STICK, 1)));
    s.click(at(2), true);
    assert_eq!(s.session.inventory.cursor, Some(stack(Item::STICK, 8)), "a matching stack comes whole");
    s.session.inventory.cursor = None;
    s.swap(at(2), 2);
    assert_eq!(s.get(at(2)), None, "the key's stack doesn't go in");
    s.session.menu.as_ref().unwrap().set_stack(2, Some(stack(Item::STICK, 5)));
    s.click(at(2), true);
    assert_eq!((s.session.inventory.cursor, s.get(at(2))), (Some(stack(Item::STICK, 3)), Some(stack(Item::STICK, 2))));

    // An ordinary slot is a chest's.
    s.session.inventory.cursor = None;
    s.quick_move(at(0));
    assert_eq!(s.get(at(0)), None);
    s.session.inventory.slots[0] = Some(stack(Item::ARROW, 64));
    s.quick_move(StorageSlot::Inventory(0));
    assert_eq!(s.get(at(0)), Some(stack(Item::ARROW, 64)), "shift fills the first free ordinary slot");
    s.swap(at(0), 5);
    assert_eq!(s.session.inventory.slots[5], Some(stack(Item::ARROW, 64)));
    assert!(clicks(&t.menus).is_empty());
}

/// Four ways to end it, by three rules, with a held stack and a full
/// inventory: each item is somewhere exactly once.
#[test]
fn closing_neither_loses_nor_doubles_a_stack() {
    for on_close in OnClose::ALL {
        for full in [false, true] {
            for how in ["close", "die", "die and keep", "owner"] {
                let mut t = Table::new();
                let mut p = player(3);
                if full {
                    p.inventory.slots.fill(Some(stack(Item::DIAMOND, 64)));
                }
                let id = t.menus.create(spec(on_close)).unwrap();
                p.open_mod_menu(&t.menus, id).unwrap();
                t.screen(&mut p, id).click(StorageSlot::Container(0), true);
                assert_eq!(p.inventory.cursor, Some(stack(Item::ARROW, 5)));
                let saved = p.inventory_for_save(&Grid::new(2));
                let spilled = saved.clone().take_spill();
                let saved: u32 = saved.slots.iter().flatten().chain(&spilled).map(|s| u32::from(s.count)).sum();
                let own = if full { 36 * 64 } else { 0 };
                let menu = if on_close == OnClose::Keep { 0 } else { 5 + 6 };
                assert_eq!(saved, own + 5 + menu, "a save made with it open");
                match how {
                    "close" => p.close_menu(&mut t.entities, &mut Grid::new(2)),
                    "die" => p.die(&mut t.entities, false, Vec::new()),
                    "die and keep" => p.die(&mut t.entities, true, Vec::new()),
                    _ => {
                        t.menus.close_owner(MOD);
                        assert!(!p.mod_menu().unwrap().is_open(), "the screen closes on its next check");
                        // Meanwhile it takes no clicks.
                        t.screen(&mut p, id).click(StorageSlot::Container(0), false);
                        assert_eq!(p.inventory.cursor, Some(stack(Item::ARROW, 5)));
                        p.close_menu(&mut t.entities, &mut Grid::new(2));
                    }
                }
                let case = format!("{on_close:?} full={full} {how}");
                assert_eq!(t.count(Item::ARROW, &[&p]), 10, "{case}");
                assert_eq!(t.count(Item::STICK, &[&p]), 6, "{case}");
                assert_eq!(p.inventory.cursor, None, "{case}");
                assert_eq!(t.menus.view(id), None, "{case}");
                let closed: Vec<_> = t.menus.take_events().into_iter().map(|e| e.what).collect();
                assert_eq!(closed, [What::Closed], "{case}");
                if on_close == OnClose::Drop && how == "close" {
                    assert!(t.entities.items.iter().any(|i| i.stack == stack(Item::STICK, 6)), "{case}");
                }
                // A second end finds nothing more.
                p.close_menu(&mut t.entities, &mut Grid::new(2));
                assert_eq!(t.count(Item::ARROW, &[&p]), 10, "{case}");
            }
        }
    }
}

#[test]
fn two_players_share_one_menu_and_the_last_settles_it() {
    let mut t = Table::new();
    let (mut a, mut b) = (player(1), player(2));
    let id = t.menus.create(spec(OnClose::Return)).unwrap();
    a.open_mod_menu(&t.menus, id).unwrap();
    b.open_mod_menu(&t.menus, id).unwrap();
    assert_eq!(t.menus.view(id).unwrap().viewers, [PlayerId(1), PlayerId(2)]);
    t.screen(&mut a, id).quick_move(StorageSlot::Container(0));
    assert_eq!(b.mod_menu().unwrap().stack(0), None, "the other sees it gone");
    t.screen(&mut b, id).quick_move(StorageSlot::Container(0));
    assert_eq!(b.inventory.slots.iter().flatten().count(), 0);
    // In a save with both looking, one of them has the sticks.
    let sticks = |p: &PlayerSession| p.inventory_for_save(&Grid::new(2)).slots.iter().flatten().count();
    assert_eq!((sticks(&a), sticks(&b)), (2, 0));
    // The owner closes it for the first; the second goes on.
    t.menus.close(id, Some(PlayerId(1))).unwrap();
    assert!(!a.mod_menu().unwrap().is_open());
    assert!(b.mod_menu().unwrap().is_open());
    a.close_menu(&mut t.entities, &mut Grid::new(2));
    assert_eq!(t.count(Item::STICK, &[&a]), 6, "still in the menu");
    assert_eq!(a.inventory.slots.iter().flatten().count(), 1);
    b.close_menu(&mut t.entities, &mut Grid::new(2));
    assert_eq!(b.inventory.slots.iter().flatten().copied().collect::<Vec<_>>(), [stack(Item::STICK, 6)]);
    assert_eq!(t.count(Item::ARROW, &[&a, &b]), 10);
}

#[test]
fn a_kept_menu_comes_back_and_survives_a_reload() {
    let mut t = Table::new();
    let mut p = player(3);
    let kept = MenuSpec { name: "bank".into(), ..spec(OnClose::Keep) };
    let id = t.menus.create(kept.clone()).unwrap();
    assert_eq!(t.menus.create(kept.clone()), Err(MenuError::InUse(id)));
    p.open_mod_menu(&t.menus, id).unwrap();
    p.inventory.cursor = Some(stack(Item::DIAMOND, 12));
    t.screen(&mut p, id).click(StorageSlot::Container(8), false);
    // A save made while it is open has it, once.
    let open = ModMenus::deserialize(&t.menus.serialize().unwrap());
    assert_eq!(open.kept(MOD, "bank"), t.menus.kept(MOD, "bank"));
    p.close_menu(&mut t.entities, &mut Grid::new(2));
    let text = t.menus.serialize().unwrap();
    let loaded = ModMenus::deserialize(&text);
    assert_eq!(loaded.serialize().unwrap(), text);

    let id = loaded.create(kept.clone()).unwrap();
    let slots = loaded.view(id).unwrap().slots;
    assert_eq!(slots[8].stack, Some(stack(Item::DIAMOND, 12)));
    assert_eq!(slots[0].stack, Some(stack(Item::ARROW, 10)), "not added to a second time");
    loaded.close(id, None).unwrap();

    // The mod now makes it with slot 8 a button and every other locked but
    // one: what has no place waits, and is still there afterwards.
    let mut small = kept.clone();
    small.slots = vec![Slot::new(Rule::Locked, None); 8];
    small.slots.push(Slot::new(Rule::Button, stack(Item::PAPER, 1)));
    small.slots[1].rule = Rule::Normal;
    let id = loaded.create(small).unwrap();
    assert_eq!(loaded.view(id).unwrap().slots.iter().filter(|s| s.rule.may_pickup() && s.stack.is_some()).count(), 1);
    loaded.close(id, None).unwrap();
    let id = loaded.create(kept).unwrap();
    let total: u32 = loaded.kept(MOD, "bank").iter().map(|s| u32::from(s.count)).sum();
    assert_eq!(total, 10 + 6 + 12);
    assert_eq!(loaded.view(id).unwrap().viewers, []);
    // Nothing kept saves nothing.
    assert_eq!(ModMenus::default().serialize(), None);
}

#[test]
fn a_save_from_another_version_keeps_what_it_cannot_read() {
    let text = r#"[{"owner":"shop","name":"bank","slots":[[0,"no_such_item:3"],[1,"STICK:2"],["x","STICK:1"],7],"spare":["what"]},{"owner":5},"x"]"#;
    let menus = ModMenus::deserialize(&text.replace("STICK", &Item::STICK.0.to_string()));
    let again = menus.serialize().unwrap();
    for part in ["no_such_item:3", "what", r#"{"owner":5}"#, r#""x""#] {
        assert!(again.contains(part), "{part} in {again}");
    }
    let sticks: u32 = menus.kept("shop", "bank").iter().map(|s| u32::from(s.count)).sum();
    assert_eq!(sticks, 3);
    // It goes on being there once a menu has used the rest.
    let id = menus.create(MenuSpec { name: "bank".into(), ..spec(OnClose::Keep) }).unwrap();
    menus.close(id, None).unwrap();
    assert!(menus.serialize().unwrap().contains("no_such_item:3"));
    for text in ["", "{}", "null", "[", "[[]]", r#"[{"owner":"a","name":"b","slots":3,"spare":{}}]"#] {
        let _ = ModMenus::deserialize(text).serialize();
    }
}

#[test]
fn hostile_menus_are_refused() {
    let menus = ModMenus::default();
    let with = |f: fn(&mut MenuSpec)| {
        let mut s = spec(OnClose::Return);
        f(&mut s);
        menus.create(s)
    };
    assert_eq!(with(|s| s.rows = 0), Err(MenuError::Rows(0)));
    assert_eq!(with(|s| s.rows = usize::MAX), Err(MenuError::Rows(usize::MAX)));
    assert_eq!(with(|s| s.slots = vec![Slot::default(); 10]), Err(MenuError::Slot(9)));
    assert_eq!(with(|s| s.slots[0].stack = Some(stack(Item::ARROW, 65))), Err(MenuError::Count(65)));
    assert_eq!(with(|s| s.slots[0].stack = Some(stack(Item::ARROW, 0))), Err(MenuError::Count(0)));
    assert_eq!(with(|s| s.slots[4].stack = Some(stack(Item::ARROW, 100))), Err(MenuError::Count(100)));
    assert!(with(|s| s.slots[4].stack = Some(stack(Item::ARROW, 99))).is_ok(), "a picture may show 99");
    assert_eq!(with(|s| s.owner.clear()), Err(MenuError::Name));
    assert_eq!(with(|s| s.name = "x".repeat(MAX_NAME + 1)), Err(MenuError::Name));
    assert_eq!(with(|s| s.name = "a\nb".into()), Err(MenuError::Name));
    assert_eq!(with(|s| s.title = Text::from("\u{1}".repeat(MAX_TITLE / 2))), Err(MenuError::Title));

    let id = with(|_| ()).unwrap();
    assert_eq!(menus.set_slot(id, 9, Slot::default()), Err(MenuError::Slot(9)));
    assert_eq!(menus.set_slot(id, usize::MAX, Slot::default()), Err(MenuError::Slot(usize::MAX)));
    assert_eq!(menus.set_slot(9999, 0, Slot::default()), Err(MenuError::NoMenu(9999)));
    assert_eq!(menus.set_title(id, Text::from("x".repeat(MAX_TITLE + 1))), Err(MenuError::Title));
    assert_eq!(menus.close(0, None), Err(MenuError::NoMenu(0)));

    // Replacing an ordinary slot hands back its item; a picture is no item.
    assert_eq!(menus.set_slot(id, 0, Slot::new(Rule::Button, None)), Ok(Some(stack(Item::ARROW, 10))));
    assert_eq!(menus.set_slot(id, 3, Slot::default()), Ok(None));

    // A player looking at none can't click, nor can one look at two.
    let mut p = player(3);
    assert_eq!(p.open_mod_menu(&menus, 9999), Err(MenuError::NoMenu(9999)));
    p.open_mod_menu(&menus, id).unwrap();
    assert_eq!(p.open_mod_menu(&menus, id), Err(MenuError::CantOpen));
    let m = p.mod_menu().unwrap();
    assert!(!m.press(usize::MAX, Click::Pickup, 0));
    assert_eq!((m.stack(usize::MAX), m.rule(54)), (None, None));
    m.set_stack(usize::MAX, Some(stack(Item::STICK, 1)));
    let mut ghost = player(4);
    ghost.mode = GameMode::Spectator;
    assert_eq!(ghost.open_mod_menu(&menus, id), Err(MenuError::CantOpen));

    // The store and the queue are bounded.
    let made = (0..MAX_MENUS + 5).filter(|_| with(|_| ()).is_ok()).count();
    assert!(made < MAX_MENUS);
    assert_eq!(with(|_| ()), Err(MenuError::Full));
    for _ in 0..MAX_CLICKS * 2 {
        m.press(0, Click::Pickup, 0);
    }
    assert_eq!(menus.take_events().len(), MAX_CLICKS);
}

#[test]
fn a_guests_copy_shows_the_menu_and_shrugs_off_nonsense() {
    let menus = ModMenus::default();
    let id = menus.create(spec(OnClose::Drop)).unwrap();
    let mut p = player(3);
    p.open_mod_menu(&menus, id).unwrap();
    let v = p.mod_menu().unwrap().to_lan();
    let copy = OpenMenu::from_lan(&v, PlayerId(9)).unwrap();
    let shown: Vec<_> = (0..copy.len()).map(|i| copy.slot(i).unwrap()).collect();
    assert_eq!(shown, menus.view(id).unwrap().slots);
    assert_eq!((copy.id(), copy.title()), (id, Text::from("Shop")));
    assert!(copy.is_open());
    for bad in [
        json!(null),
        json!({"id": -1}),
        json!({"id": 1, "slots": ["-"], "rules": "n"}),
        json!({"id": 1, "slots": vec!["-"; 63], "rules": "n".repeat(63)}),
        json!({"id": 1, "slots": vec!["-"; 9], "rules": "n"}),
    ] {
        assert!(OpenMenu::from_lan(&bad, PlayerId(9)).is_none(), "{bad}");
    }
    let odd = json!({"id": 1, "slots": vec!["junk:-4"; 9], "rules": "zzzzzzzzz", "title": [[[]]]});
    let odd = OpenMenu::from_lan(&odd, PlayerId(9)).unwrap();
    assert_eq!(odd.slot(0), Some(Slot { stack: None, rule: Rule::Locked }));
}

/// A kept menu's first items are given once: taking them all and coming
/// back, or reloading the world, finds it empty.
#[test]
fn an_emptied_kept_menu_stays_empty() {
    let mut entities = Entities::new(42);
    let mut menus = ModMenus::default();
    let gift = MenuSpec { name: "gift".into(), ..spec(OnClose::Keep) };
    for visit in 0..3 {
        let id = menus.create(gift.clone()).unwrap();
        let slots = menus.view(id).unwrap().slots;
        let real: Vec<usize> =
            (0..slots.len()).filter(|&i| slots[i].rule.may_pickup() && slots[i].stack.is_some()).collect();
        assert_eq!(real.is_empty(), visit > 0, "visit {visit}: {real:?}");
        let mut p = player(3);
        p.open_mod_menu(&menus, id).unwrap();
        for i in real {
            menus.set_slot(id, i, Slot::new(slots[i].rule, None)).unwrap();
        }
        // Saved while open or put away, it is still known to be empty.
        let open = ModMenus::deserialize(&menus.serialize().unwrap());
        assert_eq!(open.kept(MOD, "gift"), []);
        p.close_menu(&mut entities, &mut Grid::new(2));
        menus = ModMenus::deserialize(&menus.serialize().unwrap());
    }
    // One that never had items of its own leaves nothing behind.
    let empty = ModMenus::default();
    let id = empty.create(MenuSpec { slots: Vec::new(), ..gift }).unwrap();
    empty.close(id, None).unwrap();
    assert_eq!(empty.serialize(), None);
}

/// v1.13 Track 13: a change is made whole or not at all, and says which
/// real items it took out.
#[test]
fn an_update_changes_everything_or_nothing() {
    let menus = ModMenus::default();
    let id = menus.create(spec(OnClose::Return)).unwrap();
    let before = menus.view(id).unwrap();
    let put = |slot, item: Option<Stack>| SlotChange { slot, rule: None, stack: Some(item) };
    let rule = |slot, rule| SlotChange { slot, rule: Some(rule), stack: None };
    let long = Text::from("x".repeat(MAX_TITLE + 1).as_str());
    for (title, changes, wrong) in [
        (None, vec![put(0, None), put(9, None)], MenuError::Slot(9)),
        (None, vec![put(0, None), rule(0, Rule::Locked)], MenuError::Twice(0)),
        (None, vec![put(0, None), put(1, Some(stack(Item::ARROW, 65)))], MenuError::Count(65)),
        (None, vec![put(0, None), put(1, Some(stack(Item::ARROW, 0)))], MenuError::Count(0)),
        (Some(long), vec![put(0, None)], MenuError::Title),
    ] {
        assert_eq!(menus.update(id, title, &changes, true), Err(wrong));
        assert_eq!(menus.view(id).unwrap(), before);
    }
    assert_eq!(menus.update(77, None, &[], true), Err(MenuError::NoMenu(77)));

    // A real item comes out where it is replaced or hidden, a picture never.
    let (arrows, sticks) = (stack(Item::ARROW, 10), stack(Item::STICK, 6));
    let changes = [
        put(0, Some(stack(Item::DIAMOND, 1))),
        rule(1, Rule::Output),
        rule(2, Rule::Button),
        rule(3, Rule::Normal),
        put(4, None),
    ];
    let taken = menus.update(id, Some(Text::from("New")), &changes, true).unwrap();
    assert_eq!(taken, [(0, arrows), (2, sticks)]);
    let after = menus.view(id).unwrap();
    assert_eq!(after.title, Text::from("New"));
    let slots: Vec<_> = after.slots[..5].iter().map(|s| (s.stack.map(|s| s.count), s.rule)).collect();
    let wanted = [
        (Some(1), Rule::Normal),
        (None, Rule::Output),
        (None, Rule::Button),
        (None, Rule::Normal),
        (None, Rule::Button),
    ];
    assert_eq!(slots, wanted);
}

/// v1.13 Track 13: what a kept menu's owner replaces waits in the menu, is
/// saved with it, and is only so much.
#[test]
fn a_kept_menu_keeps_what_is_replaced() {
    let menus = ModMenus::default();
    let id = menus.create(spec(OnClose::Keep)).unwrap();
    let put = |item: Stack| [SlotChange { slot: 0, rule: None, stack: Some(Some(item)) }];
    let diamond = stack(Item::DIAMOND, 1);
    menus.update(id, None, &put(diamond), true).unwrap();
    let kept = |menus: &ModMenus| {
        let mut all: Vec<_> = menus.kept(MOD, "main").iter().map(|s| (s.item.name().to_owned(), s.count)).collect();
        all.sort();
        all
    };
    let before = kept(&menus);
    assert_eq!(before.len(), 3, "the arrows, the diamond and the sticks: {before:?}");
    assert_eq!(kept(&ModMenus::deserialize(&menus.serialize().unwrap())), before);
    // For the mod itself nothing waits.
    let taken = menus.update(id, None, &put(diamond), false).unwrap();
    assert_eq!(taken, [(0, diamond)]);
    assert_eq!(kept(&menus), before);
    for _ in 1..MAX_SPARE {
        menus.update(id, None, &put(diamond), true).unwrap();
    }
    assert_eq!(menus.update(id, None, &put(diamond), true), Err(MenuError::Spare));
    assert_eq!(menus.kept(MOD, "main").len(), MAX_SPARE + 2);
}

/// v1.13 Track 13: a flood of clicks pushes out the player's own older
/// clicks, not another's and not the news that a menu closed.
#[test]
fn a_flood_of_clicks_pushes_out_nobody_elses() {
    let menus = ModMenus::default();
    let (shut, open) = (menus.create(spec(OnClose::Drop)).unwrap(), menus.create(spec(OnClose::Drop)).unwrap());
    let (mut a, mut b) = (player(3), player(4));
    a.open_mod_menu(&menus, shut).unwrap();
    b.open_mod_menu(&menus, open).unwrap();
    assert!(a.close_mod_menu() && !a.close_mod_menu());
    assert_eq!(a.inventory.take_spill().len(), 2, "dropped, for its adapter to put on the ground");
    a.open_mod_menu(&menus, open).unwrap();
    a.mod_menu().unwrap().press(4, Click::Pickup, 0);
    for button in 0..3 {
        for _ in 0..MAX_CLICKS {
            b.mod_menu().unwrap().press(4, Click::Pickup, button);
        }
    }
    let events = menus.take_events();
    assert_eq!(events.len(), 2 + MAX_CLICKS);
    assert_eq!((events[0].player, events[0].what), (PlayerId(3), What::Closed));
    assert_eq!(events[1].player, PlayerId(3));
    let last = |e: &MenuEvent| e.player == PlayerId(4) && matches!(e.what, What::Clicked { button: 2, .. });
    assert!(events[2..].iter().all(last), "their newest");
    // Read once, they start again.
    b.mod_menu().unwrap().press(4, Click::Pickup, 0);
    assert_eq!(menus.take_events().len(), 1);
}
