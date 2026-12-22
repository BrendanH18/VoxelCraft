//! Not an example but a check: runs every function of `player`, `menu`,
//! `dialog`, `hud`, `key`, `screen` and `client` in the real game, so that
//! the crate's idea of the game's requests and replies is the game's own.
//! `src/app/mods/tests/examples_ui.rs` starts each part with a message and
//! reads the log.

use std::collections::BTreeMap;

use serde::Deserialize;
use voxelcraft_mod::dialog::{self, Button, Checkbox, Choice, Dialog, Message, Picture, Slider, TextBox};
use voxelcraft_mod::event::{self, DialogAnswered, KeyPressed, KeyReleased, MenuClicked, MenuClosed, Tick};
use voxelcraft_mod::hud::{self, Align, Anchor, Bar, Icon, Image, Label, List, Rect, Toward};
use voxelcraft_mod::key::{self, Key, Pad};
use voxelcraft_mod::menu::{self, Change, Kind, Menu, OnClose};
use voxelcraft_mod::player::{self, Everyone, GameMode, Slot, SpawnKind, Take, Title};
use voxelcraft_mod::text::{Action, Color, Hover, Text};
use voxelcraft_mod::{BlockPos, Handlers, Item, Level, Result, Rotation, Uuid, client, info, json, screen};

voxelcraft_mod::entry!(server = server, client = client_half);

fn server(on: &mut Handlers) -> Result {
    on.event(|_, e: event::Message| -> Result {
        let part: String = e.read()?;
        match &*part {
            "words" => words(e.player)?,
            "items" => items(e.player)?,
            "numbers" => numbers(e.player)?,
            "menus" => menus(e.player)?,
            "dialogs" => dialogs(e.player)?,
            "button" => {
                menu::show(e.player, Menu::new(1).name("one").button(4, gem()))?;
            }
            "form" => {
                dialog::show(e.player, form())?;
            }
            "kick" => player::kick(e.player, Text::new("Bye").color(Color::RED))?,
            _ => return Err("no such part".into()),
        }
        info!("{part}: fine");
        Ok(())
    });
    on.event(|_, e: MenuClicked| info!("{} {} {:?} {}", e.name, e.slot, e.click, e.button));
    on.event(|_, e: MenuClosed| info!("{} closed", e.name));
    on.event(|_, e: DialogAnswered| -> Result {
        #[derive(Deserialize, Debug)]
        #[allow(dead_code, reason = "the log shows them")]
        struct Form {
            from: String,
            line: String,
            lines: String,
            tick: bool,
            pick: String,
            whole: u32,
            broken: f32,
        }
        info!("{}: {:?}", e.id, e.read::<Form>()?);
        Ok(())
    });
    Ok(())
}

fn gem() -> Item {
    Item::new("minecraft:emerald")
}

/// A text with everything a text can have.
fn everything(reader: Uuid) -> Text {
    let actions = [
        Action::open_url("https://example.com"),
        Action::run_command("/list"),
        Action::suggest_command("/me "),
        Action::copy("copied"),
        Action::change_page(1),
        Action::show_dialog("minecraft:custom_options"),
        Action::show_dialog(form()),
        Action::answer("screens:text", json!({"n": 1})),
    ];
    let hovers: [Hover; 4] = [
        "plain".into(),
        Text::new("styled").bold().into(),
        gem().named("Gem").into(),
        Hover::ShowEntity { id: "minecraft:player".into(), uuid: reader, name: Some("Someone".into()) },
    ];
    let mut text = Text::new("All: ").color(Color::rgb(0x12_34_56)).italic().underlined().strikethrough();
    for action in actions {
        text = text.push(Text::new("click").obfuscated().click(action));
    }
    for hover in hovers {
        text = text.push(Text::new("hover").plain().hover(hover));
    }
    text.push(Text::translate("options.generic_value", ["a".into(), Text::new("b").bold()]))
        .push(Text::keybind("key.jump"))
        .push(Text::selector("@a"))
        .push(Text::score("*", "none"))
        .push(Text::from(json!(["a", {"text": "list"}])))
}

fn words(p: Uuid) -> Result {
    let all = player::list()?;
    let short = all.iter().find(|other| other.player == p).ok_or("the player isn't listed")?;
    let me = player::get(p)?;
    assert_eq!((&me.name, me.kind, me.permission), (&short.name, player::Kind::Guest, short.permission));
    assert_eq!((me.level, me.in_level, me.pos), (short.level, true, short.pos));
    assert_eq!((me.health, me.dead, me.game_mode), (short.health, false, short.game_mode));
    assert!((0..9).contains(&me.selected) && me.max_health == 20.0);

    assert_eq!(player::message(Everyone, everything(p))?, all.len());
    assert_eq!(player::message(p, "hi")?, 1);
    let everyone: Vec<Uuid> = all.iter().map(|p| p.player).collect();
    assert_eq!(player::actionbar(&everyone, Text::selector("@a").bold())?, all.len());
    assert_eq!(player::title(p, "Title")?, 1);
    assert_eq!(player::title(Everyone, Title::new("Title").subtitle("small").times(1, 2, 3))?, all.len());
    assert_eq!(player::title([p], Title::clear())?, 1);
    assert_eq!(player::title(p, Title::reset())?, 1);
    assert_eq!(player::title(p, Title::default().times(10, 70, 20))?, 1);
    assert!(player::message(Uuid(1), "nobody").is_err());
    Ok(())
}

fn items(p: Uuid) -> Result {
    player::take(p, Take::new("*").all())?;
    let wand = Item::new("minecraft:stick").named("Wand").lore(["Old", "Heavy"]);
    let given = player::give(p, wand.clone().count(3))?;
    assert_eq!((given.given, given.dropped, given.left), (3, 0, 0));
    assert_eq!(player::count(p, "minecraft:stick")?, 3);
    assert_eq!(player::count(p, Take::exactly(wand.clone()))?, 3);
    assert_eq!(player::count(p, Take::exactly(Item::new("minecraft:stick")))?, 0);
    let there = player::inventory(p)?;
    assert_eq!(there.len(), 9 + 27 + 4 + 2);
    let held = there[&Slot::Hotbar(0)].clone().expect("the sticks");
    assert_eq!((&*held.id, held.count), ("minecraft:stick", 3));
    assert_eq!(player::count(p, Take::exactly(held))?, 3, "what comes back is the same item");

    let two = player::take(p, Take::exactly(wand).count(2))?;
    assert_eq!((two.taken, two.left), (2, 1));
    let none = player::take(p, Take::new("minecraft:stick").count(5).whole())?;
    assert_eq!((none.taken, none.left), (0, 1));
    assert_eq!(player::take(p, "minecraft:stick")?.taken, 1);

    let helmet = Item::new("minecraft:iron_helmet");
    assert_eq!(player::set_slot(p, Slot::Head, helmet.clone())?, None);
    assert_eq!(player::slots(p, Slot::ARMOR)?[&Slot::Head], Some(helmet.clone()));
    assert_eq!(player::set_slot(p, Slot::Head, None)?, Some(helmet));
    let others = Slot::ender_chest().chain([Slot::MainHand, Slot::OffHand, Slot::Cursor]);
    assert_eq!(player::slots(p, others)?.len(), 30);

    let dirt = player::give(p, Item::new("minecraft:dirt").count(64 * 37))?;
    assert_eq!((dirt.given, dirt.dropped, dirt.left), (64 * 36, 0, 64));
    let more = player::give_or_drop(p, Item::new("minecraft:dirt").count(65))?;
    assert_eq!((more.given, more.dropped, more.left), (0, 65, 0));
    assert_eq!(player::take(p, Take::new("*").all())?.left, 0);
    Ok(())
}

fn numbers(p: Uuid) -> Result {
    for mode in [GameMode::Creative, GameMode::Adventure, GameMode::Spectator, GameMode::Survival] {
        player::set_game_mode(p, mode)?;
        assert_eq!(player::game_mode(p)?, mode);
    }

    player::set_levels(p, 5)?;
    player::set_points(p, 2)?;
    player::add_points(p, 1)?;
    let left = player::add_levels(p, -1)?;
    assert_eq!((left.level, player::experience(p)?), (4, left));

    assert_eq!(player::set_food(p, 10)?.food, 10.0);
    assert_eq!(player::set_saturation(p, 3.5)?.saturation, 3.5);
    let hungry = player::set_exhaustion(p, 1.0)?;
    assert_eq!((hungry.food, hungry.saturation, hungry.exhaustion), (10.0, 3.5, 1.0));
    assert_eq!(player::hunger(p)?, hungry);

    let id = "minecraft:story/root";
    player::revoke_advancement(p, id)?;
    let before = player::advancement(p, id)?;
    assert!(!before.done && !before.changed);
    let criterion = before.criteria.keys().next().ok_or("no criteria")?;
    assert!(player::grant_criterion(p, id, criterion)?.changed);
    assert!(player::revoke_criterion(p, id, criterion)?.changed);
    assert!(player::grant_advancement(p, id)?.done);

    let at = BlockPos::new(3, 70, -4);
    player::set_spawn_point(p, at, Rotation::new(90.0, 10.0))?;
    let there = player::spawn_point(p)?.ok_or("no spawn point")?;
    assert_eq!((there.kind, there.level, there.pos), (SpawnKind::Point, Level::Overworld, at));
    assert_eq!((there.yaw, there.pitch), (90.0, 10.0));
    player::set_spawn_point(p, at, None)?;
    assert_eq!(player::spawn_point(p)?.map(|there| there.yaw), Some(0.0));
    player::clear_spawn_point(p)?;
    assert_eq!(player::spawn_point(p)?, None);
    Ok(())
}

fn menus(p: Uuid) -> Result {
    let bread = || Item::new("minecraft:bread");
    let new = Menu::new(2)
        .title(Text::new("Box").bold())
        .rest(Kind::Locked)
        .slot(0, Kind::Normal, bread().count(3))
        .slot(1, Kind::Output, bread())
        .slot(2, Kind::Normal, None)
        .button(3, gem().named("Buy"))
        .item(4, gem())
        .keep("box");
    let id = menu::show(p, new)?;
    let there = menu::get(id)?;
    assert_eq!((&*there.name, there.title.words(), there.rows), ("box", "Box".into(), 2));
    assert_eq!((there.on_close, &there.players[..]), (OnClose::Keep, &[p][..]));
    let kinds: Vec<Kind> = there.slots.iter().map(|slot| slot.kind).collect();
    assert_eq!(kinds[..5], [Kind::Normal, Kind::Output, Kind::Normal, Kind::Button, Kind::Locked]);
    assert_eq!((kinds.len(), kinds[17]), (18, Kind::Locked));
    assert_eq!((&there.slots[0].item, &there.slots[2].item), (&Some(bread().count(3)), &None));

    let change = Change::new()
        .title("New")
        .slot(0, Kind::Normal, None)
        .item(1, gem())
        .button(2, gem())
        .kind(3, Kind::Locked)
        .take();
    let old = menu::update(id, change)?;
    let old: BTreeMap<usize, Item> = old.into_iter().map(|old| (old.slot, old.item)).collect();
    assert_eq!(old, BTreeMap::from([(0, bread().count(3)), (1, bread())]));
    menu::update(id, Change::new().item(1, None).take())?;
    assert_eq!(menu::get(id)?.title.words(), "New");

    let host = player::list()?.into_iter().find(|other| other.kind == player::Kind::Host).ok_or("no host")?;
    menu::share(host.player, id)?;
    assert_eq!(menu::get(id)?.players, [p, host.player]);
    assert_eq!(menu::close_for(host.player, id)?, 1);
    assert_eq!(menu::close(id)?, 1);
    assert!(menu::get(id).is_err());
    let bin = menu::show([p, host.player], Menu::new(1).name("bin").drop_items())?;
    assert_eq!(menu::get(bin)?.on_close, OnClose::Drop);
    assert_eq!(menu::close(bin)?, 2);
    Ok(())
}

/// A dialog with everything a dialog can have.
fn form() -> Dialog {
    Dialog::confirm(
        "Form",
        Button::new("Send").tooltip("Now").width(80).answer_with("sent", json!({"from": "a"})),
        "No",
    )
    .external_title("The form")
    .body("Text")
    .body(Message::new("Wide").width(300))
    .body(gem().named("Gem"))
    .body(Picture::new(gem()).description("A gem").decorations(false).tooltip(false).size(20, 30))
    .input(TextBox::new("line", "Line").initial("first").max_length(40).width(100))
    .input(TextBox::new("lines", "Lines").multiline(3, 40).label_visible(false))
    .input(Checkbox::new("tick", "Tick").ticked().values("on", "off"))
    .input(Choice::new("pick", "Pick").option("s", "Small").option("l", "Large").initial("l").width(90))
    .input(Slider::new("whole", "Whole", 1..=9).step(1).initial(4))
    .input(Slider::new("broken", "Broken", 0.0..=1.0).step(0.25).initial(0.5).label_format("%s: %s x").width(120))
    .escape(true)
    .pause(false)
}

fn dialogs(p: Uuid) -> Result {
    let buttons = [
        Button::new("Answer").answer("a"),
        Button::new("Command").command("say $(name)"),
        Button::new("Page").action(Action::open_url("https://example.com")),
        Button::new("More").action(Action::show_dialog(form())),
        Button::new("Fixed").action(Action::answer("b", 5)),
    ];
    let name = || TextBox::new("name", "Name").multiline(None, None);
    let all = [
        Dialog::notice("Notice", "OK").wait(),
        form(),
        Dialog::choices("Choices", buttons).input(name()).exit("Back").columns(3).stay(),
        Dialog::list("List", [form(), Dialog::notice("Other", "OK")]).exit("Back").columns(1).button_width(90),
        Dialog::list("Named", ["minecraft:custom_options"]),
        Dialog::tag("Tagged", "minecraft:pause_screen_additions"),
        Dialog::server_links("Links").button_width(90),
    ];
    let mut last = None;
    for dialog in all {
        let id = dialog::show(p, dialog)?;
        assert_ne!(last.replace(id), Some(id));
    }
    let last = last.ok_or("none")?;
    assert_eq!(dialog::close_one([p], dialog::DialogId(last.0 - 1))?, 0);
    assert_eq!(dialog::close_one(p, last)?, 1);
    dialog::show(p, "minecraft:custom_options")?;
    assert_eq!(dialog::close(p)?, 1);
    assert!(dialog::show(p, "nobody:nothing").is_err());
    Ok(())
}

fn client_half(on: &mut Handlers) -> Result {
    key::register(Key::new("jay", Text::new("The J")).starts_on("key.keyboard.j").pad(Pad::Up))?;
    key::register(Key::new("left", "Left").pad(Pad::Left))?;
    key::register(Key::new("right", "Right").pad(Pad::Right))?;
    assert!(key::register(Key::new("right", "Again")).is_err());
    on.event(|_, e: KeyPressed| -> Result {
        info!("+{} {}", e.id, client::player(e.player)?.name);
        Ok(())
    });
    on.event(|_, e: KeyReleased| info!("-{} {}", e.id, e.seat));
    on.event(|_, _: Tick| -> Result {
        event::unsubscribe(&["tick"])?;
        window()?;
        info!("window: fine");
        Ok(())
    });
    Ok(())
}

fn window() -> Result {
    let view = screen::info(0)?;
    let me = client::player(0)?;
    assert_eq!(view, screen::info(me.player)?);
    assert_eq!((view.seat, view.screen, view.hud, view.debug), (0, None, true, false));
    assert!(view.width > 100.0 && view.height > 100.0 && view.scale >= 1.0 && view.language == "en_us");
    assert_eq!((view.seats.len(), view.seats[0].player, &view.seats[0].name), (1, me.player, &me.name));
    assert_eq!(me.name, client::player(me.player)?.name);
    assert!(me.guest && !me.reduced && me.pos.is_some() && me.rotation.is_some());
    assert!(me.light.is_some() && me.time.is_some() && me.max_health == 20.0 && me.max_air == 300);
    assert!(client::player(5).is_err() && client::player(Uuid(1)).is_err());

    let size = screen::text_size("Mana")?;
    assert_eq!((size.width, size.height, size.lines), (24.0, 9.0, 1));
    let label = Label::new("Mana Mana").scale(2).wrap(30);
    let size = screen::text_size(&label)?;
    assert_eq!((size.width, size.height, size.lines), (48.0, 36.0, 2));

    let see_through = Color::BLACK.opacity(0.25);
    let list = |anchor: Anchor| {
        List::new(anchor)
            .offset(4, 4.5)
            .size(100, 50)
            .draw(Rect::new(90, 22).at(1, 1).color(see_through).border(Color::WHITE).border_width(2))
            .draw(label.clone().at(5, 5).color(Color::AQUA).shadow(false).align(Align::Center))
            .draw(Icon::new(gem().named("Gem").count(3)).at(3, 3).scale(1.5).decorations(false))
            .draw(Image::new("minecraft:item/apple").at(9, 9).size(24, 24).part(0, 0, 8, 8).color(see_through))
            .draw(
                Bar::new(60, me.health / me.max_health)
                    .at(20, 20)
                    .height(7)
                    .color(Color::RED)
                    .background(see_through)
                    .border(Color::GRAY)
                    .border_width(1)
                    .toward(Toward::Up),
            )
    };
    use Anchor::*;
    for anchor in [TopLeft, Top, TopRight, Left, Center, Right, BottomLeft, Bottom, BottomRight] {
        hud::set("all", list(anchor))?;
    }
    for toward in [Toward::Right, Toward::Left, Toward::Up, Toward::Down] {
        hud::set("bar", List::default().draw(Bar::new(9, 0.5).toward(toward)))?;
    }
    for align in [Align::Left, Align::Center, Align::Right] {
        hud::set_for(me.player, "own", List::default().draw(Label::new("a").align(align)))?;
    }
    hud::set_for(0, "all", list(Center))?;
    assert!(hud::remove_for(0, "all")? && !hud::remove_for(0, "all")?);
    assert!(hud::remove("bar")? && !hud::remove("bar")?);
    assert!(hud::clear_for(me.player)? && !hud::clear_for(0)?);
    assert!(hud::clear()? && !hud::clear()?);
    hud::set("all", list(Center))
}
