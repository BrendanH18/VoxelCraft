//! v1.14 Track 17: Create New World's World tab, the screens Customize opens
//! and Re-Create, up to a world made with what was chosen.

use std::sync::Arc;

use voxelcraft::rules::GameRules;

use super::*;
use crate::app::Game;
use crate::app::mods::tests::Folder;
use crate::app::startup::WorldData;
use crate::world::block::Block;
use crate::world::world_type::flat::presets;
use crate::world::world_type::{BiomeName, BonusChest, FlatSettings, Layer};

/// The tab bar, then the Game tab's or the World tab's widgets.
const GAME: usize = 0;
const WORLD: usize = 1;
const MODE: usize = 4;
const DIFFICULTY: usize = 5;
const COMMANDS: usize = 6;
const TYPE: usize = 3;
const CUSTOMIZE: usize = 4;
const SEED: usize = 5;
const STRUCTURES: usize = 6;
const CHEST: usize = 7;

const SHIFT: ModifiersState = ModifiersState::SHIFT;
const ALT: ModifiersState = ModifiersState::ALT;

/// The screen on its World tab.
fn world_tab(host: &mut Host) -> Stack<Host> {
    let mut stack = over_title(CreateWorld::new());
    click(&mut stack, host, WORLD);
    stack
}

/// The world Create New World makes now. The screen stays open here, so a
/// test goes on from it.
fn made(stack: &mut Stack<Host>, host: &mut Host) -> NewWorld {
    let create = stack.peek(host, SIZE).0.slots.len() - 2;
    let (_, new) = played(click(stack, host, create)).expect("a world");
    new.unwrap()
}

fn on(stack: &Stack<Host>, host: &Host, widgets: &[usize]) -> Vec<bool> {
    let (shape, _) = stack.peek(host, SIZE);
    widgets.iter().map(|&i| shape.slots[i].focusable).collect()
}

fn click_held(stack: &mut Stack<Host>, host: &mut Host, index: usize, held: ModifiersState) {
    host.modifiers = held;
    click(stack, host, index);
    host.modifiers = ModifiersState::empty();
}

/// Turns the wheel over a widget.
fn turn(stack: &mut Stack<Host>, host: &mut Host, index: usize, lines: f32) {
    let [x, y, w, h] = stack.peek(host, SIZE).0.slots[index].rect;
    stack.mouse_moved(host, (x + w / 2.0, y + h / 2.0), SIZE);
    stack.wheel(host, (0.0, lines), SIZE);
}

/// The two ways to work a screen without the mouse.
type Press = fn(&mut Stack<Host>, &mut Host, Nav) -> Option<Action>;

fn by_keyboard(stack: &mut Stack<Host>, host: &mut Host, nav: Nav) -> Option<Action> {
    let code = match nav {
        Nav::Up => KeyCode::ArrowUp,
        Nav::Down => KeyCode::ArrowDown,
        Nav::Left => KeyCode::ArrowLeft,
        Nav::Right => KeyCode::ArrowRight,
        Nav::Activate => KeyCode::Enter,
        Nav::Back => KeyCode::Escape,
    };
    key(stack, host, code)
}

fn by_controller(stack: &mut Stack<Host>, host: &mut Host, nav: Nav) -> Option<Action> {
    stack.nav(host, nav, SIZE)
}

fn flat(text: &str) -> FlatSettings {
    FlatSettings::default().with_text(text)
}

fn single(biome: &str) -> WorldKind {
    WorldKind::SingleBiome(BiomeName::parse(biome).unwrap())
}

/// `AbstractCycleButton.onPress` and `mouseScrolled` on World Type: a click
/// forwards, with Shift backwards, with Alt through Debug Mode as well.
#[test]
fn world_type_turns_with_the_mouse() {
    let mut host = Host::new("world-type");
    let mut stack = world_tab(&mut host);
    let kind = |stack: &mut Stack<Host>, host: &mut Host| made(stack, host).options.kind;
    assert_eq!(kind(&mut stack, &mut host), WorldKind::Default);
    click(&mut stack, &mut host, TYPE);
    assert_eq!(kind(&mut stack, &mut host), WorldKind::Flat(FlatSettings::default()));
    click_held(&mut stack, &mut host, TYPE, SHIFT);
    click_held(&mut stack, &mut host, TYPE, SHIFT);
    assert_eq!(kind(&mut stack, &mut host), single("plains"));
    click_held(&mut stack, &mut host, TYPE, ALT);
    assert_eq!(kind(&mut stack, &mut host), WorldKind::Debug);
    click_held(&mut stack, &mut host, TYPE, ALT);
    assert_eq!(kind(&mut stack, &mut host), WorldKind::Default);
    // The wheel: down is forwards. A trackpad's parts of a line add up.
    turn(&mut stack, &mut host, TYPE, -1.0);
    turn(&mut stack, &mut host, TYPE, -1.0);
    assert_eq!(kind(&mut stack, &mut host), WorldKind::LargeBiomes);
    turn(&mut stack, &mut host, TYPE, 1.0);
    turn(&mut stack, &mut host, TYPE, -0.5);
    assert_eq!(kind(&mut stack, &mut host), WorldKind::Flat(FlatSettings::default()));
    turn(&mut stack, &mut host, TYPE, -0.5);
    turn(&mut stack, &mut host, TYPE, -3.0);
    assert_eq!(kind(&mut stack, &mut host), WorldKind::Amplified, "one step an event, as Java's");
    // Not beside a button, nor over one that is off.
    turn(&mut stack, &mut host, SEED, -1.0);
    turn(&mut stack, &mut host, CUSTOMIZE, -1.0);
    assert_eq!(kind(&mut stack, &mut host), WorldKind::Amplified);
    // The switches and the Game tab's buttons turn the same way.
    turn(&mut stack, &mut host, STRUCTURES, -1.0);
    turn(&mut stack, &mut host, CHEST, 1.0);
    click(&mut stack, &mut host, GAME);
    click_held(&mut stack, &mut host, MODE, SHIFT);
    click_held(&mut stack, &mut host, DIFFICULTY, SHIFT);
    let new = made(&mut stack, &mut host);
    assert_eq!((new.options.structures, new.bonus_chest), (false, true));
    assert_eq!((new.mode, new.difficulty), (GameMode::Creative, Difficulty::Easy));
    turn(&mut stack, &mut host, MODE, 1.0);
    turn(&mut stack, &mut host, MODE, 1.0);
    let new = made(&mut stack, &mut host);
    assert_eq!((new.mode, new.hardcore), (GameMode::Survival, false));
}

/// The World tab from the tab bar down to Create New World, without a mouse.
#[test]
fn the_world_tab_works_by_keyboard_and_controller() {
    for (name, press) in [("keys", by_keyboard as Press), ("pad", by_controller)] {
        let mut host = Host::new(&format!("world-tab-{name}"));
        let mut stack = over_title(CreateWorld::new());
        let focus = |stack: &Stack<Host>, host: &Host| stack.peek(host, SIZE).1.unwrap();
        press(&mut stack, &mut host, Nav::Up);
        press(&mut stack, &mut host, Nav::Down);
        assert_eq!(focus(&stack, &host), TYPE, "{name}");
        press(&mut stack, &mut host, Nav::Activate);
        press(&mut stack, &mut host, Nav::Activate);
        host.modifiers = SHIFT;
        press(&mut stack, &mut host, Nav::Activate);
        host.modifiers = ModifiersState::empty();
        // Superflat, whose Customize is on.
        press(&mut stack, &mut host, Nav::Right);
        assert_eq!(focus(&stack, &host), CUSTOMIZE, "{name}");
        press(&mut stack, &mut host, Nav::Activate);
        assert_eq!(stack.depth(), 3, "{name}");
        press(&mut stack, &mut host, Nav::Back);
        assert_eq!(focus(&stack, &host), CUSTOMIZE, "{name}: back where it was");
        press(&mut stack, &mut host, Nav::Down);
        typed(&mut stack, &mut host, "glacier");
        press(&mut stack, &mut host, Nav::Down);
        assert_eq!(focus(&stack, &host), STRUCTURES, "{name}");
        press(&mut stack, &mut host, Nav::Activate);
        press(&mut stack, &mut host, Nav::Down);
        assert_eq!(focus(&stack, &host), CHEST, "{name}");
        press(&mut stack, &mut host, Nav::Activate);
        press(&mut stack, &mut host, Nav::Down);
        press(&mut stack, &mut host, Nav::Left);
        let (_, new) = played(press(&mut stack, &mut host, Nav::Activate)).expect("Create New World");
        let new = new.unwrap();
        let options = WorldOptions { kind: WorldKind::Flat(FlatSettings::default()), structures: false };
        assert_eq!((new.options, new.bonus_chest), (options, true), "{name}");
        assert_eq!(new.seed, worlds::parse_seed("glacier"), "{name}");
    }
}

/// `WorldCreationUiState`: what Hardcore and Debug Mode switch off, and that
/// the choices under it are back afterwards; and
/// `CreateWorldScreen.createLevelSettings` for a Debug world.
#[test]
fn debug_mode_and_hardcore_switch_choices_off_and_give_them_back() {
    let mut host = Host::new("debug");
    let mut stack = world_tab(&mut host);
    click(&mut stack, &mut host, CHEST);
    let new = made(&mut stack, &mut host);
    assert!(new.options.structures && new.bonus_chest);
    click(&mut stack, &mut host, GAME);
    click(&mut stack, &mut host, MODE);
    click(&mut stack, &mut host, WORLD);
    assert_eq!(on(&stack, &host, &[TYPE, STRUCTURES, CHEST]), [true, true, false], "Hardcore has no bonus chest");
    let new = made(&mut stack, &mut host);
    assert_eq!((new.hardcore, new.options.structures, new.bonus_chest), (true, true, false));

    // Shift and Alt: Debug Mode is the one before Default.
    click_held(&mut stack, &mut host, TYPE, SHIFT | ALT);
    assert_eq!(on(&stack, &host, &[TYPE, CUSTOMIZE, SEED]), [true, false, true]);
    assert_eq!(on(&stack, &host, &[STRUCTURES, CHEST]), [false, false]);
    click(&mut stack, &mut host, GAME);
    // The difficulty can be turned, but the world is Peaceful all the same.
    assert_eq!(on(&stack, &host, &[MODE, DIFFICULTY, COMMANDS]), [false, true, false]);
    turn(&mut stack, &mut host, MODE, -1.0);
    let new = made(&mut stack, &mut host);
    assert_eq!(new.options, WorldOptions { kind: WorldKind::Debug, structures: false });
    assert_eq!((new.mode, new.hardcore, new.difficulty), (GameMode::Spectator, false, Difficulty::Peaceful));
    assert!(new.allow_commands && !new.bonus_chest && new.data_packs.is_none());
    let mut still = GameRules::default();
    still.set("advance_time", "false").unwrap();
    assert_eq!(*new.rules, still);

    // Alt from Debug Mode: Default, still Hardcore, then Survival.
    click(&mut stack, &mut host, WORLD);
    click_held(&mut stack, &mut host, TYPE, ALT);
    let new = made(&mut stack, &mut host);
    assert_eq!((new.hardcore, new.difficulty, new.allow_commands), (true, Difficulty::Hard, false));
    assert_eq!((new.options, new.bonus_chest), (WorldOptions::default(), false));
    assert_eq!(*new.rules, GameRules::default());
    click(&mut stack, &mut host, GAME);
    click_held(&mut stack, &mut host, MODE, SHIFT);
    let new = made(&mut stack, &mut host);
    assert_eq!((new.hardcore, new.difficulty, new.bonus_chest), (false, Difficulty::Normal, true));
}

/// The words on the buttons (`en_us.json` of Java 26.4.1).
#[test]
fn the_world_tab_says_what_java_says() {
    let mut host = Host::new("world-tab-words");
    let mut screen = CreateWorld::new();
    let words = |screen: &CreateWorld, host: &Host| -> Vec<(String, Option<String>)> {
        screen
            .widgets(host, SIZE)
            .into_iter()
            .filter_map(|w| match w.kind {
                crate::app::gui::Kind::Button(label) => Some((label, w.tooltip)),
                _ => None,
            })
            .collect()
    };
    let amplified = "Notice: Just for fun! Requires a beefy computer.";
    let mut types = Vec::new();
    Screen::<Host>::focus(&mut screen, &mut host, create_world::Id::Tab(create_world::Tab::World));
    host.modifiers = ALT;
    for _ in 0..6 {
        let label = words(&screen, &host).swap_remove(0);
        assert_eq!(label.1.as_deref() == Some(amplified), label.0 == "World Type: AMPLIFIED");
        types.push(label.0);
        screen.activate(&mut host, create_world::Id::WorldType);
    }
    let named = ["Default", "Superflat", "Large Biomes", "AMPLIFIED", "Single Biome", "Debug Mode"];
    assert_eq!(types, named.map(|n| format!("World Type: {n}")));
    let rest: Vec<_> = words(&screen, &host).into_iter().skip(1).collect();
    let expected = [
        ("Customize", None),
        ("ON", Some("Villages, Shipwrecks, etc.")),
        ("OFF", None),
        ("Create New World", None),
        ("Cancel", None),
    ];
    assert_eq!(rest, expected.map(|(label, tip)| (label.to_string(), tip.map(str::to_string))));
    // A Debug world's Game tab.
    host.modifiers = ALT | SHIFT;
    screen.activate(&mut host, create_world::Id::WorldType);
    Screen::<Host>::focus(&mut screen, &mut host, create_world::Id::Tab(create_world::Tab::Game));
    let game = words(&screen, &host);
    assert_eq!(game[0], ("Game Mode: Spectator".into(), Some("You can look but don't touch.".into())));
    assert_eq!((game[1].0.as_str(), game[2].0.as_str()), ("Difficulty: Normal", "Allow Cheats: ON"));
}

/// The World tab with a Superflat world's Customize open, whose slots are the
/// layers, Remove Layer, Presets, Done and Cancel.
fn superflat(host: &mut Host) -> Stack<Host> {
    let mut stack = world_tab(host);
    click(&mut stack, host, TYPE);
    click(&mut stack, host, CUSTOMIZE);
    assert_eq!(stack.depth(), 3);
    stack
}

/// The `i`th button after the list.
fn button(stack: &mut Stack<Host>, host: &mut Host, i: usize) {
    let (n, _) = buttons(stack, host)[i];
    click(stack, host, n);
}

fn layers(new: &NewWorld) -> Vec<Layer> {
    let WorldKind::Flat(settings) = &new.options.kind else { panic!("{:?}", new.options) };
    settings.layers.clone()
}

/// `CreateFlatWorldScreen`: Remove Layer needs a layer, takes the one that is
/// selected and goes on with the one under it.
#[test]
fn superflat_layers_are_removed_and_kept_by_done() {
    let mut host = Host::new("flat-layers");
    let mut stack = superflat(&mut host);
    const REMOVE: usize = 0;
    const DONE: usize = 2;
    const CANCEL: usize = 3;
    let removable = |stack: &Stack<Host>, host: &Host| buttons(stack, host)[REMOVE].1;
    assert_eq!((rows(&stack, &host), removable(&stack, &host)), (3, false));
    // The top layer, grass, then the dirt under it.
    click(&mut stack, &mut host, 0);
    button(&mut stack, &mut host, REMOVE);
    button(&mut stack, &mut host, REMOVE);
    assert_eq!((rows(&stack, &host), removable(&stack, &host)), (1, true));
    button(&mut stack, &mut host, CANCEL);
    assert_eq!(layers(&made(&mut stack, &mut host)), FlatSettings::default().layers, "Cancel keeps them");
    click(&mut stack, &mut host, CUSTOMIZE);
    click(&mut stack, &mut host, 0);
    button(&mut stack, &mut host, REMOVE);
    button(&mut stack, &mut host, DONE);
    assert_eq!(layers(&made(&mut stack, &mut host)), [Layer::new(1, Block::BEDROCK), Layer::new(2, Block::DIRT)]);
    // Every one of them: a world of nothing, which Java makes too.
    click(&mut stack, &mut host, CUSTOMIZE);
    click(&mut stack, &mut host, 1);
    button(&mut stack, &mut host, REMOVE);
    button(&mut stack, &mut host, REMOVE);
    assert_eq!((rows(&stack, &host), removable(&stack, &host)), (0, false));
    button(&mut stack, &mut host, DONE);
    let new = made(&mut stack, &mut host);
    assert_eq!((layers(&new), new.options.check()), (vec![], Ok(())));
    // Another type and back: Java's own settings again.
    click(&mut stack, &mut host, TYPE);
    click_held(&mut stack, &mut host, TYPE, SHIFT);
    assert_eq!(layers(&made(&mut stack, &mut host)), FlatSettings::default().layers);
}

/// The list is one stop of the Tab key (`ObjectSelectionList`), the arrows
/// select in it, and Remove Layer keeps the focus while the list gets
/// shorter.
#[test]
fn superflat_layers_are_removed_by_keyboard_and_controller() {
    let mut host = Host::new("flat-keys");
    let mut stack = superflat(&mut host);
    let focus = |stack: &Stack<Host>, host: &Host| stack.peek(host, SIZE).1.unwrap();
    key(&mut stack, &mut host, KeyCode::Tab);
    assert_eq!(focus(&stack, &host), 0, "the top layer");
    key(&mut stack, &mut host, KeyCode::ArrowDown);
    assert_eq!(focus(&stack, &host), 1);
    key(&mut stack, &mut host, KeyCode::Tab);
    assert_eq!(focus(&stack, &host), 3, "Remove Layer");
    key(&mut stack, &mut host, KeyCode::Enter);
    assert_eq!((rows(&stack, &host), focus(&stack, &host)), (2, 2), "Remove Layer still");
    key(&mut stack, &mut host, KeyCode::Enter);
    assert_eq!((rows(&stack, &host), focus(&stack, &host)), (1, 1));
    // Back into the list, which is entered at the layer that is selected.
    stack.key(&mut host, &Key { shift: true, ..Key::new(KeyCode::Tab) }, SIZE);
    assert_eq!(focus(&stack, &host), 0);
    // The controller: down to the buttons, and Done under Remove Layer.
    stack.nav(&mut host, Nav::Down, SIZE);
    stack.nav(&mut host, Nav::Down, SIZE);
    if focus(&stack, &host) == 4 {
        stack.nav(&mut host, Nav::Left, SIZE);
    }
    assert_eq!(focus(&stack, &host), 3, "Done");
    stack.nav(&mut host, Nav::Activate, SIZE);
    assert_eq!(stack.depth(), 2);
    assert_eq!(layers(&made(&mut stack, &mut host)), [Layer::new(1, Block::GRASS)]);
}

/// Superflat Customization's Presets, whose slots are the text, the presets,
/// Use Preset and Cancel.
fn select_a_preset(stack: &mut Stack<Host>, host: &mut Host) {
    button(stack, host, 1);
    assert_eq!((stack.depth(), rows(stack, host)), (4, presets().len()));
}

/// The text in the box, which has the focus afterwards.
fn shared(stack: &mut Stack<Host>, host: &mut Host) -> String {
    click(stack, host, 0);
    stack.typing(host, SIZE).unwrap().1.to_string()
}

fn command(stack: &mut Stack<Host>, host: &mut Host, code: KeyCode) {
    stack.key(host, &Key { command: true, ..Key::new(code) }, SIZE);
}

fn retype(stack: &mut Stack<Host>, host: &mut Host, text: &str) {
    click(stack, host, 0);
    command(stack, host, KeyCode::KeyA);
    typed(stack, host, text);
}

/// Every preset of Java's from its row to the world, with what its text
/// doesn't say.
#[test]
fn each_flat_preset_reaches_the_world() {
    let mut host = Host::new("flat-presets");
    let use_preset = 1 + presets().len();
    for (i, preset) in presets().iter().enumerate() {
        let mut stack = superflat(&mut host);
        select_a_preset(&mut stack, &mut host);
        stack.wheel(&mut host, (0.0, if i < 4 { 100.0 } else { -100.0 }), SIZE);
        click(&mut stack, &mut host, 1 + i);
        assert_eq!(shared(&mut stack, &mut host), preset.settings.to_text(), "{}", preset.id);
        click(&mut stack, &mut host, use_preset);
        assert_eq!((stack.depth(), rows(&stack, &host)), (3, preset.settings.layers.len()), "{}", preset.id);
        button(&mut stack, &mut host, 2);
        let options = made(&mut stack, &mut host).options;
        assert_eq!(options.kind, WorldKind::Flat(preset.settings.clone()), "{}", preset.id);
        assert_eq!(options.check(), Ok(()), "{}", preset.id);
    }
    // A text with a biome this version can't make an Overworld of says so,
    // and stays to be put right.
    let Some(other) = BiomeName::all().find(|b| !b.generates_in_overworld()) else { return };
    let mut stack = superflat(&mut host);
    select_a_preset(&mut stack, &mut host);
    let text = format!("minecraft:stone;{}", other.id());
    retype(&mut stack, &mut host, &text);
    click(&mut stack, &mut host, use_preset);
    assert_eq!(stack.depth(), 5, "a message");
    key(&mut stack, &mut host, KeyCode::Escape);
    assert_eq!(shared(&mut stack, &mut host), text);
}

/// `PresetFlatWorldScreen.fromString`: a text someone shared, over the preset
/// chosen last, and the text of what is being edited.
#[test]
fn flat_text_goes_both_ways() {
    let mut host = Host::new("flat-text");
    let mut stack = superflat(&mut host);
    select_a_preset(&mut stack, &mut host);
    let (use_preset, cancel) = (1 + presets().len(), 2 + presets().len());
    assert_eq!(
        shared(&mut stack, &mut host),
        "minecraft:bedrock,2*minecraft:dirt,minecraft:grass_block;minecraft:plains"
    );
    // Enter in the box does nothing, as in Java.
    assert!(key(&mut stack, &mut host, KeyCode::Enter).is_none());
    assert_eq!(stack.depth(), 4);
    // The keyboard: down into the list, on to Overworld, and Enter takes it.
    key(&mut stack, &mut host, KeyCode::Tab);
    for _ in 0..3 {
        key(&mut stack, &mut host, KeyCode::ArrowDown);
    }
    key(&mut stack, &mut host, KeyCode::Enter);
    let overworld = &presets()[3];
    assert_eq!((overworld.id, shared(&mut stack, &mut host)), ("overworld", overworld.settings.to_text()));
    // Copied from here and pasted over another preset's.
    command(&mut stack, &mut host, KeyCode::KeyA);
    command(&mut stack, &mut host, KeyCode::KeyC);
    click(&mut stack, &mut host, 1);
    assert_eq!(shared(&mut stack, &mut host), presets()[0].settings.to_text());
    command(&mut stack, &mut host, KeyCode::KeyA);
    command(&mut stack, &mut host, KeyCode::KeyV);
    assert_eq!(shared(&mut stack, &mut host), overworld.settings.to_text());
    // Its lakes, features and structures are those of the preset chosen last.
    click(&mut stack, &mut host, 4);
    retype(&mut stack, &mut host, "2*stone,minecraft:sand;desert");
    click(&mut stack, &mut host, use_preset);
    button(&mut stack, &mut host, 2);
    let WorldKind::Flat(settings) = made(&mut stack, &mut host).options.kind else { panic!("flat") };
    assert_eq!(settings, overworld.settings.with_text("2*minecraft:stone,minecraft:sand;minecraft:desert"));
    assert!(settings.lakes && settings.features && settings.structures == overworld.settings.structures);
    // They are what is shared next. Cancel drops what is typed.
    click(&mut stack, &mut host, CUSTOMIZE);
    select_a_preset(&mut stack, &mut host);
    assert_eq!(shared(&mut stack, &mut host), "2*minecraft:stone,minecraft:sand;minecraft:desert");
    retype(&mut stack, &mut host, "tnt;plains");
    click(&mut stack, &mut host, cancel);
    assert_eq!((stack.depth(), rows(&stack, &host)), (3, 2));
    // A text that is wrong gives Java's own settings.
    select_a_preset(&mut stack, &mut host);
    retype(&mut stack, &mut host, "3*nothing;desert");
    click(&mut stack, &mut host, use_preset);
    button(&mut stack, &mut host, 2);
    assert_eq!(made(&mut stack, &mut host).options.kind, WorldKind::Flat(FlatSettings::default()));
}

/// `CreateBuffetWorldScreen`: a biome found by its name, by the mouse, the
/// keyboard and the controller.
#[test]
fn a_single_biome_is_searched_for_and_chosen() {
    let mut host = Host::new("single-biome");
    let mut stack = world_tab(&mut host);
    click_held(&mut stack, &mut host, TYPE, SHIFT);
    click(&mut stack, &mut host, CUSTOMIZE);
    let every = rows(&stack, &host);
    assert_eq!(every, BiomeName::all().filter(|b| b.generates_in_overworld()).count());
    // The search has the focus, and takes any case and any part of a name.
    typed(&mut stack, &mut host, "RRY gr");
    assert_eq!(rows(&stack, &host), 1);
    click(&mut stack, &mut host, 1);
    button(&mut stack, &mut host, 0);
    assert_eq!((stack.depth(), made(&mut stack, &mut host).options.kind), (2, single("cherry_grove")));
    // Cancel keeps it.
    click(&mut stack, &mut host, CUSTOMIZE);
    typed(&mut stack, &mut host, "desert");
    click(&mut stack, &mut host, 1);
    button(&mut stack, &mut host, 1);
    assert_eq!(made(&mut stack, &mut host).options.kind, single("cherry_grove"));
    for (last, press) in [("windswept_savanna", by_keyboard as Press), ("badlands", by_controller)] {
        click(&mut stack, &mut host, CUSTOMIZE);
        typed(&mut stack, &mut host, &last.replace('_', " "));
        press(&mut stack, &mut host, Nav::Down);
        // Past the search's other biomes, to the buttons.
        press(&mut stack, &mut host, Nav::Left);
        let focus = stack.peek(&host, SIZE).1.unwrap();
        assert_eq!(buttons(&stack, &host)[0].0, focus, "Done");
        press(&mut stack, &mut host, Nav::Activate);
        assert_eq!((stack.depth(), made(&mut stack, &mut host).options.kind), (2, single(last)));
    }
    // A biome far down the list is in view when the screen opens, and the
    // list is entered at it.
    click(&mut stack, &mut host, CUSTOMIZE);
    typed(&mut stack, &mut host, "wooded");
    press_done(&mut stack, &mut host);
    click(&mut stack, &mut host, CUSTOMIZE);
    let last = made_biome_row(&mut stack, &mut host);
    let (shape, _) = stack.peek(&host, SIZE);
    assert!(last > 20 && shape.slots[last].shown && !shape.slots[1].shown, "row {last} of {every}");
}

fn press_done(stack: &mut Stack<Host>, host: &mut Host) {
    click(stack, host, 1);
    button(stack, host, 0);
}

/// The row the keyboard enters the list at.
fn made_biome_row(stack: &mut Stack<Host>, host: &mut Host) -> usize {
    key(stack, host, KeyCode::Tab);
    stack.peek(host, SIZE).1.unwrap()
}

#[test]
fn the_create_screens_fit_every_window() {
    let mut host = Host::new("fits-create");
    for menu in ["create", "create-world", "create-more", "create-flat", "create-flat-presets", "create-biome"] {
        fits_open(&mut host, menu, &|_, stack| {
            stack.open(Home);
            create_world::open_for_capture(stack, menu, None);
        });
    }
    // The longest list of layers a preset has, and a name longer than a row.
    let mut long = flat("230*minecraft:stone,polished_blackstone_brick_wall,waxed_weathered_cut_copper_stairs;plains");
    long.layers.extend([Layer::new(1, Block::STONE); 40]);
    fits_open(&mut host, "create-flat-long", &|_, stack| {
        stack.open(Home);
        create_world::open_for_capture(stack, "create-flat", Some(WorldKind::Flat(long.clone())));
    });
}

/// The world of a folder as the game opens it, for `new` if it is made.
fn start(f: &Folder, dir: &str, new: Option<NewWorld>) -> Game {
    let args = ["--screenshot", "unused.png"].map(String::from);
    let args = crate::parse_args_from(args).unwrap();
    let installed = Arc::new(voxelcraft::mods::Installed::none());
    let storage = Storage::new(f.0.join(dir));
    let level = crate::app::read_level(&storage, new.is_some()).unwrap();
    let data = WorldData::open(&storage, level, new.as_ref(), &installed).unwrap();
    Game::start(f.shell(installed, true), &args, &f.0, dir, new, data)
}

/// What is chosen on the screens is what the world is made with, what its
/// save says and what it has when it is opened again, for every type.
#[test]
fn a_world_is_made_saved_and_reopened_with_what_was_chosen() {
    let mut host = Host::new("made");
    let f = Folder::new("create-screens");
    let mut stack = world_tab(&mut host);
    let mut seen = Vec::new();
    for i in 0..6 {
        // Structures off in every other world, and a chest in the rest.
        click(&mut stack, &mut host, STRUCTURES);
        click(&mut stack, &mut host, CHEST);
        click_held(&mut stack, &mut host, TYPE, ALT);
        if i == 0 {
            click(&mut stack, &mut host, CUSTOMIZE);
            select_a_preset(&mut stack, &mut host);
            retype(&mut stack, &mut host, "bedrock,7*sandstone,3*sand;desert");
            click(&mut stack, &mut host, 1 + presets().len());
            button(&mut stack, &mut host, 2);
        }
        if on(&stack, &host, &[CUSTOMIZE]) == [true] && i > 0 {
            click(&mut stack, &mut host, CUSTOMIZE);
            typed(&mut stack, &mut host, "mushroom");
            press_done(&mut stack, &mut host);
        }
        click(&mut stack, &mut host, SEED);
        erase(&mut stack, &mut host);
        typed(&mut stack, &mut host, &format!("{}", 100 + i));
        let new = made(&mut stack, &mut host);
        let debug = new.options.kind == WorldKind::Debug;
        let (options, chest, mode) = (new.options.clone(), new.bonus_chest, new.mode);
        // Debug Mode's switches are off, so the clicks before the last type
        // change nothing, and what was chosen before is back.
        let odd = i.min(4) % 2 == 1;
        assert_eq!((options.structures, chest), (odd && !debug, !odd && !debug), "{options:?}");
        let dir = format!("w{i}");
        let mut game = start(&f, &dir, Some(new));
        // The chest stands before anyone is in the world.
        let placed = if chest { BonusChest::Placed } else { BonusChest::Off };
        assert_eq!(**game.world.generator.options(), options);
        assert_eq!((game.bonus_chest, game.world.generator.seed), (placed, 100 + i));
        assert_eq!((game.session.mode, game.gamerules.bool("advance_time")), (mode, !debug), "{options:?}");
        game.save();
        drop(game);
        let listed = worlds::summary(&f.0, &dir).unwrap();
        assert_eq!((listed.options.as_ref(), listed.bonus_chest, listed.seed), (Ok(&options), chest, 100 + i));
        assert_eq!((listed.mode, listed.commands), (mode, debug));
        let game = start(&f, &dir, None);
        assert_eq!(**game.world.generator.options(), options, "opened again");
        assert_eq!((game.bonus_chest, game.session.mode), (placed, mode));
        // `setupDebugLevel` puts Normal in place of the screen's Peaceful.
        assert_eq!((game.difficulty, game.difficulty_locked), (Difficulty::Normal, debug), "{options:?}");
        seen.push(options.kind);
    }
    let expected = [
        WorldKind::Flat(flat("bedrock,7*sandstone,3*sand;desert")),
        WorldKind::LargeBiomes,
        WorldKind::Amplified,
        single("mushroom_fields"),
        WorldKind::Debug,
        WorldKind::Default,
    ];
    assert_eq!(seen, expected);
}

/// `CreateWorldScreen.createFromExisting` and
/// `createTempDataPackDirFromExistingWorld`: the game rules and the data
/// packs come along, in a folder of the new world's own.
#[test]
fn recreate_brings_the_rules_and_the_data_packs() {
    let mut host = Host::new("recreate-packs");
    let mut rules = GameRules::default();
    rules.set("keep_inventory", "true").unwrap();
    rules.set("random_tick_speed", "9").unwrap();
    let packs = r#"{"Disabled":["file/off"],"Enabled":["vanilla","file/garden"]}"#;
    let kept = host.world("kept", &format!("name=Kept\ngamerules={}\ndatapacks={packs}\n", rules.serialize()), 1);
    for pack in ["garden", "off"] {
        let dir = kept.join("datapacks").join(pack);
        std::fs::create_dir_all(dir.join("data")).unwrap();
        std::fs::write(dir.join("pack.mcmeta"), pack).unwrap();
    }
    host.world("plain", "name=Plain\n", 2);
    let again = |host: &mut Host, dir: &str| {
        let world = worlds::summary(&host.saves, dir).unwrap();
        over_title(CreateWorld::recreate(host, &world))
    };
    let mut stack = again(&mut host, "kept");
    let (_, new) = played(key(&mut stack, &mut host, KeyCode::Enter)).unwrap();
    let new = new.unwrap();
    assert_eq!(*new.rules, rules);
    let choice = new.data_packs.unwrap();
    assert_eq!(
        (&choice.config.enabled[..], &choice.config.disabled[..]),
        (&["vanilla".into(), "file/garden".into()][..], &["file/off".into()][..])
    );
    assert_ne!(choice.dir, kept.join("datapacks"));
    drop(stack);
    assert_eq!(std::fs::read_to_string(choice.dir.join("off/pack.mcmeta")).unwrap(), "off", "the new world takes it");
    std::fs::remove_dir_all(&choice.dir).unwrap();
    assert!(kept.join("datapacks/garden/data").is_dir(), "the old world keeps its own");

    // Cancel, and a Debug world, leave no folder behind.
    let mine = format!("mcworld-{}-", std::process::id());
    let left = || {
        let all = std::fs::read_dir(std::env::temp_dir()).unwrap().flatten();
        all.filter(|e| {
            e.file_name().to_string_lossy().starts_with(&mine)
                && std::fs::read_to_string(e.path().join("off/pack.mcmeta")).is_ok_and(|t| t == "off")
        })
        .count()
    };
    let mut stack = again(&mut host, "kept");
    assert_eq!(left(), 1);
    stack.nav(&mut host, Nav::Back, SIZE);
    assert_eq!((stack.depth(), left()), (1, 0));
    let mut stack = again(&mut host, "kept");
    click(&mut stack, &mut host, WORLD);
    click_held(&mut stack, &mut host, TYPE, SHIFT | ALT);
    assert!(made(&mut stack, &mut host).data_packs.is_none());
    drop(stack);
    assert_eq!(left(), 0);

    // A world without either is as a new one.
    let mut stack = again(&mut host, "plain");
    let new = made(&mut stack, &mut host);
    assert_eq!((*new.rules, new.data_packs.is_none()), (GameRules::default(), true));
    // Packs that can't be copied are left out, and it says so.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(kept.join("level.txt"), kept.join("datapacks/link")).unwrap();
        let mut stack = again(&mut host, "kept");
        assert!(made(&mut stack, &mut host).data_packs.is_none());
        assert_eq!(host.toasts.len(), 1, "{:?}", host.toasts);
        drop(stack);
        assert_eq!(left(), 0);
    }
}

/// Re-Create keeps what Java loses: the type of an Amplified, a Large Biomes
/// and a Single Biome world.
#[test]
fn recreate_keeps_every_type() {
    let mut host = Host::new("recreate-every-type");
    for (i, kind) in [
        WorldKind::Amplified,
        WorldKind::LargeBiomes,
        single("desert"),
        WorldKind::Flat(presets()[2].settings.clone()),
        WorldKind::Debug,
    ]
    .into_iter()
    .enumerate()
    {
        let dir = format!("w{i}");
        host.world(&dir, &format!("name=W\nworld_type={}\n", kind.to_json()), 1);
        let mut stack = stack_at(&host);
        typed(&mut stack, &mut host, &dir);
        button(&mut stack, &mut host, 4);
        assert_eq!(stack.depth(), 3, "Re-Create opens the screen");
        assert_eq!(made(&mut stack, &mut host).options.kind, kind);
    }
}

/// `AbstractSelectionList.refreshScrollAmount`: a search that shortens the
/// list leaves it no further down than its new end, so the row the keyboard
/// enters shows, and the wheel moves it at once.
#[test]
fn a_search_brings_the_list_back_into_reach() {
    let mut host = Host::new("biome-scroll");
    // Open at the last biome, scrolled down to it, then the biomes with an r,
    // which it isn't among.
    let searched = |host: &mut Host| {
        let mut stack = world_tab(host);
        click_held(&mut stack, host, TYPE, SHIFT);
        click(&mut stack, host, CUSTOMIZE);
        typed(&mut stack, host, "wooded");
        press_done(&mut stack, host);
        click(&mut stack, host, CUSTOMIZE);
        stack.tick(host, SIZE);
        typed(&mut stack, host, "r");
        let shape = stack.peek(host, SIZE).0;
        assert!(rows(&stack, host) > 25 && shape.max_scroll > 0.0 && !shape.slots[1].shown);
        stack
    };
    let mut stack = searched(&mut host);
    key(&mut stack, &mut host, KeyCode::Tab);
    let (shape, focus) = stack.peek(&host, SIZE);
    assert_eq!(focus, Some(1), "the first biome left");
    assert!(shape.slots[1].shown, "{:?}", shape.slots[1].rect);
    let mut stack = searched(&mut host);
    let before = stack.peek(&host, SIZE).0.slots[1].rect[1];
    stack.wheel(&mut host, (0.0, 1.0), SIZE);
    assert_eq!(stack.peek(&host, SIZE).0.slots[1].rect[1], before + 15.0, "one row up");
}

/// `ObjectSelectionList.nextFocusPath`: with nothing selected a list is
/// entered at its first row from above and at its last from below.
#[test]
fn a_list_is_entered_from_the_side_the_focus_comes_from() {
    let mut host = Host::new("list-sides");
    let focus = |stack: &Stack<Host>, host: &Host| stack.peek(host, SIZE).1.unwrap();
    let back = Key { shift: true, ..Key::new(KeyCode::Tab) };
    let mut stack = superflat(&mut host);
    // Cancel, Done, Presets (Remove Layer is off) and the list.
    for expected in [6, 5, 4, 2] {
        stack.key(&mut host, &back, SIZE);
        assert_eq!(focus(&stack, &host), expected);
    }
    // It is selected now, and the list is entered at it from above as well.
    key(&mut stack, &mut host, KeyCode::Tab);
    for _ in 0..4 {
        key(&mut stack, &mut host, KeyCode::Tab);
    }
    assert_eq!(focus(&stack, &host), 2, "the bottom layer");
    let last = presets().len();
    for press in [by_keyboard as Press, by_controller] {
        let mut stack = superflat(&mut host);
        select_a_preset(&mut stack, &mut host);
        stack.key(&mut host, &back, SIZE);
        press(&mut stack, &mut host, Nav::Up);
        assert_eq!(focus(&stack, &host), last, "The Void");
        assert!(stack.peek(&host, SIZE).0.slots[last].shown);
        click(&mut stack, &mut host, 0);
        press(&mut stack, &mut host, Nav::Down);
        assert_eq!(focus(&stack, &host), 1, "Classic Flat, for none is chosen yet");
    }
}

/// `DetailsList.resetRows`: a preset with fewer layers takes the selection
/// with it, and one with more doesn't bring it back.
#[test]
fn a_shorter_preset_takes_the_selection_along() {
    let mut host = Host::new("flat-selection");
    let mut stack = superflat(&mut host);
    let removable = |stack: &Stack<Host>, host: &Host| buttons(stack, host)[0].1;
    let mut preset = |stack: &mut Stack<Host>, i: usize| {
        select_a_preset(stack, &mut host);
        stack.wheel(&mut host, (0.0, if i < 4 { 100.0 } else { -100.0 }), SIZE);
        click(stack, &mut host, 1 + i);
        click(stack, &mut host, 1 + presets().len());
        stack.tick(&mut host, SIZE);
    };
    // Water World has six layers, Classic Flat three and The Void one.
    preset(&mut stack, 2);
    let mut other = Host::new("flat-selection-clicks");
    click(&mut stack, &mut other, 1);
    assert!(removable(&stack, &other));
    preset(&mut stack, 0);
    assert!(removable(&stack, &other), "the second layer still");
    preset(&mut stack, 8);
    assert_eq!((rows(&stack, &other), removable(&stack, &other)), (1, false));
    preset(&mut stack, 2);
    assert_eq!((rows(&stack, &other), removable(&stack, &other)), (6, false));
}

/// The longest text the box takes (`EditBox.setMaxLength(1230)`) makes a
/// world that is saved, listed and opened with all of its layers.
#[test]
fn the_longest_flat_text_makes_a_world_that_opens_again() {
    let mut host = Host::new("flat-longest");
    let f = Folder::new("create-longest");
    let mut stack = superflat(&mut host);
    select_a_preset(&mut stack, &mut host);
    retype(&mut stack, &mut host, &"air,".repeat(400));
    assert_eq!(shared(&mut stack, &mut host).len(), 1230);
    // Cut at 1230 characters, the text ends in "ai", which is no block.
    for _ in 0..2 {
        key(&mut stack, &mut host, KeyCode::End);
        key(&mut stack, &mut host, KeyCode::Backspace);
    }
    click(&mut stack, &mut host, 1 + presets().len());
    button(&mut stack, &mut host, 2);
    let new = made(&mut stack, &mut host);
    assert_eq!(layers(&new), [Layer::new(1, Block::AIR); 307]);
    let options = new.options.clone();
    let mut game = start(&f, "long", Some(new));
    game.save();
    drop(game);
    assert_eq!(worlds::summary(&f.0, "long").unwrap().options, Ok(options.clone()));
    assert_eq!(**start(&f, "long", None).world.generator.options(), options);
}
