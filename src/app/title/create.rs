//! Java 26.3's Create New World screen (`CreateWorldScreen`): a tab bar,
//! the current tab's settings, and Create New World and Cancel in the
//! footer. VoxelCraft has the Game tab's name, game mode (Survival,
//! Hardcore, Creative, cycled as in Java), difficulty and (v1.0 R17d)
//! Allow Cheats. v1.0 final
//! F6 adds the More tab: Game Rules opens Java's Edit Game Rules, whose
//! rules the new world starts with; Experiments is left out (VoxelCraft has
//! none). v1.6 Track 1: Data Packs opens Select Data Packs on a temporary
//! folder the new world's `datapacks` is copied from. v1.14 Track 17: the
//! World tab ([`world_tab`]) and what its Customize opens ([`flat`] with
//! [`presets`], and [`biome`]). Re-Create opens the screen filled from an
//! existing world.
//!
//! Buttons that go through a list of values turn as Java's `CycleButton`
//! does: a press takes the next and Shift the one before, and so do the
//! wheel's notches down and up.

mod biome;
mod flat;
mod presets;
mod world_tab;

use std::cell::RefCell;
use std::rc::Rc;

use super::data_packs::{PackChoice, temp_dir};
use super::worlds::{Summary, folder_for, parse_seed, seed_text};
use super::{Action, NewWorld, TitleHost};
use crate::app::GameMode;
use crate::app::gui::{self, BUTTON_H, GREY, Look, Rect, Screen, Size, Step, TextField, Widget};
use crate::render::ui::Ui;
use crate::simulation::difficulty::Difficulty;
use crate::world::storage::Storage;
use crate::world::world_type::{WorldKind, WorldOptions};
use voxelcraft::datapack::{DATAPACK_DIR, DataPackConfig};
use voxelcraft::resource_pack::{lang, strings};
use voxelcraft::rules::GameRules;
use world_tab::WorldTab;

const NAME_MAX: usize = 32;
/// Java's tab bar height and the footer's.
const TAB_H: f32 = 24.0;
const FOOTER: f32 = 33.0;

/// A pack's text for Java's `key`, or the English one.
fn tr(key: &str, english: &str) -> String {
    lang::text(key, english).into_owned()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Tab {
    Game,
    World,
    More,
}

impl Tab {
    const ALL: [Tab; 3] = [Tab::Game, Tab::World, Tab::More];

    fn title(self) -> &'static str {
        match self {
            Tab::Game => "Game",
            Tab::World => "World",
            Tab::More => "More",
        }
    }
}

/// Java's create-screen game modes, in its cycling order.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Mode {
    Survival,
    Hardcore,
    Creative,
}

impl Mode {
    const ALL: [Self; 3] = [Mode::Survival, Mode::Hardcore, Mode::Creative];

    fn name(self) -> &'static str {
        match self {
            Mode::Survival => "Survival",
            Mode::Hardcore => "Hardcore",
            Mode::Creative => "Creative",
        }
    }

    /// Java's `selectWorld.gameMode.*.info` tooltips.
    fn info(self) -> &'static str {
        match self {
            Mode::Survival => "Explore a mysterious world where you build, collect, craft, and fight monsters.",
            Mode::Hardcore => "Survival Mode locked to 'Hard' difficulty. You can't respawn if you die.",
            Mode::Creative => {
                "Create, build, and explore without limits. You can fly, have endless materials, and can't be hurt \
                 by monsters."
            }
        }
    }
}

/// Java's `options.difficulty.*.info` tooltips.
fn difficulty_info(d: Difficulty) -> &'static str {
    match d {
        Difficulty::Peaceful => {
            "No hostile mobs and only some neutral mobs spawn. Hunger bar doesn't deplete and health replenishes \
             over time."
        }
        Difficulty::Easy => {
            "Hostile mobs spawn but deal less damage. Hunger bar depletes and drains health down to 5 hearts."
        }
        Difficulty::Normal => {
            "Hostile mobs spawn and deal standard damage. Hunger bar depletes and drains health down to half a heart."
        }
        Difficulty::Hard => "Hostile mobs spawn and deal more damage. Hunger bar depletes and drains all health.",
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    Tab(Tab),
    Name,
    Mode,
    Difficulty,
    /// v1.0 R17d.
    AllowCommands,
    /// v1.14 Track 17: the World tab's.
    WorldType,
    Customize,
    Seed,
    Structures,
    BonusChest,
    GameRules,
    DataPacks,
    Create,
    Cancel,
}

pub(in crate::app) struct CreateWorld {
    tab: Tab,
    name: TextField,
    mode: Mode,
    difficulty: Difficulty,
    /// v1.0 R17d: Allow Cheats as the player set it; `None` until then
    /// (`WorldCreationUiState.allowCommands`).
    allow_commands: Option<bool>,
    /// The More tab's game rules, shared with Edit Game Rules.
    rules: Rc<RefCell<GameRules>>,
    /// The name and save folder last shown in the tooltip, so drawing
    /// doesn't look at the disk every frame.
    shown_folder: RefCell<(String, String)>,
    /// v1.14 Track 17: the seed, the world's type and its two switches.
    world: WorldTab,
    /// Where the mouse is, for the wheel, and how far it has turned towards
    /// the next step.
    pointer: ((f32, f32), Size),
    turning: f32,
    /// v1.6 Track 1: the temporary pack folder and the packs chosen.
    packs: Rc<RefCell<Option<PackChoice>>>,
    /// The world was created, which takes the pack folder over.
    created: Rc<std::cell::Cell<bool>>,
}

impl Drop for CreateWorld {
    /// `CreateWorldScreen.removeTempDataPackDir` when the screen closes
    /// without creating the world.
    fn drop(&mut self) {
        if !self.created.get()
            && let Some(choice) = self.packs.borrow().as_ref()
        {
            let _ = std::fs::remove_dir_all(&choice.dir);
        }
    }
}

impl CreateWorld {
    pub fn new() -> Self {
        Self {
            tab: Tab::Game,
            name: TextField::with_text("New World", NAME_MAX),
            mode: Mode::Survival,
            difficulty: Difficulty::Normal,
            allow_commands: None,
            rules: Rc::default(),
            shown_folder: RefCell::default(),
            world: WorldTab::new(WorldOptions::default(), false, ""),
            pointer: ((-1.0, -1.0), (0.0, 0.0)),
            turning: 0.0,
            packs: Rc::default(),
            created: Rc::default(),
        }
    }

    /// Java's Re-Create (`WorldListEntry.recreateWorld` and
    /// `CreateWorldScreen.createFromExisting`): the same name, seed, game mode
    /// (the world's default; Adventure and Spectator leave it at Survival),
    /// difficulty, Allow Cheats, game rules, data packs, structures and bonus
    /// chest.
    ///
    /// The world type is the same too. In Java an Amplified, Large Biomes or
    /// Single Biome world comes back as a Default one
    /// (`WorldPresets.fromSettings` knows only Superflat and Debug Mode
    /// apart), which makes another world of its seed.
    pub fn recreate<H: TitleHost>(host: &mut H, world: &Summary) -> Self {
        let mode = match (world.hardcore, world.mode) {
            (true, _) => Mode::Hardcore,
            (false, GameMode::Creative) => Mode::Creative,
            (false, _) => Mode::Survival,
        };
        // Built in place: the screen's `Drop` keeps `..Self::new()` out.
        let mut out = Self::new();
        out.name = TextField::with_text(&world.name, NAME_MAX);
        out.mode = mode;
        out.difficulty = world.difficulty;
        out.allow_commands = Some(world.commands);
        // The world list shows an error instead when they can't be read.
        let options = world.options.clone().unwrap_or_default();
        out.world = WorldTab::new(options, world.bonus_chest, &seed_text(world.seed));
        let dir = host.saves_dir().join(&world.dir);
        if let Ok(level) = Storage::for_world(&dir).load_level() {
            if let Some(rules) = level.props.get("gamerules") {
                *out.rules.borrow_mut() = GameRules::deserialize(rules);
            }
            let config = level.props.get("datapacks").map(|c| DataPackConfig::deserialize(c)).unwrap_or_default();
            *out.packs.borrow_mut() = copied_packs(host, &dir.join(DATAPACK_DIR), config);
        }
        out
    }

    fn is_debug(&self) -> bool {
        self.world.is_debug()
    }

    /// `WorldCreationUiState.isHardcore`: a Debug world never is, whatever
    /// was chosen before.
    fn hardcore(&self) -> bool {
        self.mode == Mode::Hardcore && !self.is_debug()
    }

    /// Hardcore locks the difficulty to Hard, as Java's does.
    fn difficulty(&self) -> Difficulty {
        if self.hardcore() { Difficulty::Hard } else { self.difficulty }
    }

    /// `WorldCreationUiState.isAllowCommands`: on in a Debug world, off in
    /// Hardcore, else the player's choice, else on only for Creative.
    fn allow_commands(&self) -> bool {
        if self.is_debug() {
            return true;
        }
        if self.mode == Mode::Hardcore {
            return false;
        }
        let mode = if self.mode == Mode::Creative { GameMode::Creative } else { GameMode::Survival };
        self.allow_commands.unwrap_or_else(|| crate::app::commands::creation_default(mode, false))
    }

    fn name(&self) -> String {
        match self.name.text().trim() {
            "" => "New World".to_string(),
            name => name.to_string(),
        }
    }

    fn folder<H: TitleHost>(&self, host: &H) -> String {
        folder_for(&self.name(), |d| host.saves_dir().join(d).exists())
    }

    /// [`Self::folder`] for the tooltip, worked out again only when the
    /// name changes.
    fn tooltip_folder<H: TitleHost>(&self, host: &H) -> String {
        let name = self.name();
        let mut shown = self.shown_folder.borrow_mut();
        if shown.1.is_empty() || shown.0 != name {
            *shown = (name, self.folder(host));
        }
        shown.1.clone()
    }

    /// `CreateWorldScreen.createLevelSettings`. A Debug world is Peaceful (until
    /// `Game::set_up_debug_world` makes it Normal, as Java does), for
    /// spectators, and its sun stands still: it takes neither the game rules
    /// nor the data packs. As it starts, `setupDebugLevel` makes it Normal
    /// and locks that (`Game::set_up_debug_world`).
    fn new_world(&self) -> NewWorld {
        let debug = self.is_debug();
        let (options, bonus_chest) = self.world.options(self.hardcore());
        let mut rules = self.rules.borrow().clone();
        if debug {
            rules = GameRules::default();
            rules.set("advance_time", "false").expect("a rule of the game's");
        }
        NewWorld {
            name: self.name(),
            seed: parse_seed(self.world.seed.text()),
            mode: match self.mode {
                _ if debug => GameMode::Spectator,
                Mode::Creative => GameMode::Creative,
                Mode::Survival | Mode::Hardcore => GameMode::Survival,
            },
            difficulty: if debug { Difficulty::Peaceful } else { self.difficulty() },
            hardcore: self.hardcore(),
            allow_commands: self.allow_commands(),
            rules: Box::new(rules),
            data_packs: self.packs.borrow().clone().filter(|_| !debug),
            options,
            bonus_chest,
        }
    }

    /// Keep the temporary directory with the screen until the player
    /// actually chooses to create the world, including after a cancellation.
    fn create<H: TitleHost>(&self, host: &mut H) -> Step<H> {
        let new = self.new_world();
        let mods = host.installed_mods();
        let experimental = match &new.data_packs {
            Some(c) => super::data_packs::has_dimensions(Some(c.dir.clone()), &c.config, mods.mods()),
            None => super::data_packs::has_dimensions(None, &DataPackConfig::default(), mods.mods()),
        };
        let created = Rc::clone(&self.created);
        let proceed = move |host: &mut H| {
            let folder = folder_for(&new.name, |d| host.saves_dir().join(d).exists());
            // Debug worlds leave the temporary folder with this screen.
            created.set(new.data_packs.is_some());
            Step::Out(Action::Play(folder, Some(new)))
        };
        if experimental {
            return Step::push(gui::Confirm::new(
                "Create a world with experimental settings?",
                vec!["The selected packs add custom dimensions. Changes to these packs may make parts of the world unavailable.".into()],
                "Yes",
                proceed,
            ).no("No"));
        }
        proceed(host)
    }

    /// `CycleButton.cycleValue`: the value `by` steps on.
    fn turn(&mut self, id: Id, by: i32, alt: bool) {
        fn turned<T: Copy + PartialEq>(all: &[T], now: T, by: i32) -> T {
            let at = all.iter().position(|v| *v == now).unwrap_or(0) as i32;
            all[(at + by).rem_euclid(all.len() as i32) as usize]
        }
        match id {
            Id::Mode => self.mode = turned(&Mode::ALL, self.mode, by),
            Id::Difficulty => self.difficulty = turned(&Difficulty::ALL, self.difficulty, by),
            Id::AllowCommands if !self.hardcore() && !self.is_debug() => {
                self.allow_commands = Some(!self.allow_commands());
            }
            Id::WorldType => self.world.turn(by, alt),
            Id::Structures => {
                let structures = &mut self.world.options.borrow_mut().structures;
                *structures = !*structures;
            }
            Id::BonusChest => self.world.bonus_chest = !self.world.bonus_chest,
            _ => {}
        }
    }

    /// Java's tab buttons: `min(400, width) - 28` split evenly, centred.
    fn tab_rects(sw: f32) -> Vec<Rect> {
        let n = Tab::ALL.len() as f32;
        let w = (((sw.min(400.0) - 28.0) / n) / 2.0).floor() * 2.0;
        let left = ((sw - w * n) / 2.0).floor();
        (0..Tab::ALL.len()).map(|i| [left + i as f32 * w, 0.0, w, TAB_H]).collect()
    }

    /// The tab's content block, placed as Java's grid tabs are: centred
    /// across, one sixth of the way down the space between bar and footer.
    fn content_top(&self, (_, sh): Size) -> f32 {
        let height = match self.tab {
            Tab::Game => 33.0 + 3.0 * (8.0 + BUTTON_H),
            Tab::World => world_tab::HEIGHT,
            // Java's More tab without Experiments, which VoxelCraft has none
            // of: two rows 8 apart.
            Tab::More => 2.0 * BUTTON_H + 8.0,
        };
        let area = sh - TAB_H - FOOTER;
        (TAB_H + ((area - height) / 6.0).max(2.0)).floor()
    }
}

/// Opens what `--open-menu` calls `create`, `create-world` and `create-more`
/// (the screen on one of its tabs), `create-flat`, `create-flat-presets` or
/// `create-biome` (a screen of Customize's over it), for a world of the type
/// `kind` or of the one the screen is for.
pub(super) fn open_for_capture<H: TitleHost>(stack: &mut gui::Stack<H>, menu: &str, kind: Option<WorldKind>) {
    let mut create = CreateWorld::new();
    create.tab = match menu {
        "create" => Tab::Game,
        "create-more" => Tab::More,
        _ => Tab::World,
    };
    let kind = kind.or_else(|| {
        WorldKind::preset(match menu {
            "create-flat" | "create-flat-presets" => "flat",
            "create-biome" => "single_biome_surface",
            _ => "normal",
        })
    });
    let kind = kind.unwrap_or_default();
    let world = Rc::clone(&create.world.options);
    world.borrow_mut().kind = kind.clone();
    stack.open(create);
    match (menu, kind) {
        ("create-flat" | "create-flat-presets", WorldKind::Flat(settings)) => {
            let flat = flat::FlatLand::new(world, settings);
            let presets = flat.presets();
            stack.open(flat);
            if menu == "create-flat-presets" {
                stack.open(presets);
            }
        }
        ("create-biome", WorldKind::SingleBiome(b)) => stack.open(biome::SingleBiome::new(world, b)),
        _ => {}
    }
}

/// `createTempDataPackDirFromExistingWorld`: a world's packs in a folder of
/// the new world's own, with the ones it had on. A world with none and
/// nothing switched off needs no folder.
fn copied_packs<H: TitleHost>(host: &mut H, from: &std::path::Path, config: DataPackConfig) -> Option<PackChoice> {
    let any = std::fs::read_dir(from).is_ok_and(|mut entries| entries.next().is_some());
    if !any && config == DataPackConfig::default() {
        return None;
    }
    let copied = temp_dir().and_then(|dir| {
        let done = if any { crate::app::startup::copy_dir(from, &dir) } else { Ok(()) };
        done.map(|()| dir.clone()).inspect_err(|_| {
            let _ = std::fs::remove_dir_all(&dir);
        })
    });
    match copied {
        Ok(dir) => Some(PackChoice { dir, config, mods: host.installed_mods().mods().to_vec() }),
        Err(e) => {
            log::warn!("Failed to copy data packs from {}: {e}", from.display());
            TitleHost::toast(host, &strings::get("pack.copyFailure"), &from.display().to_string());
            None
        }
    }
}

impl<H: TitleHost> Screen<H> for CreateWorld {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        // The tab bar takes the header's place.
        String::new()
    }

    fn widgets(&self, host: &H, size: Size) -> Vec<Widget<Id>> {
        let (sw, sh) = size;
        let cx = (sw / 2.0).floor();
        let mut out: Vec<Widget<Id>> =
            Tab::ALL.iter().zip(Self::tab_rects(sw)).map(|(&t, r)| Widget::custom(Id::Tab(t), r)).collect();
        let top = self.content_top(size);
        match self.tab {
            Tab::Game => {
                let folder = format!("Save folder: {}", self.tooltip_folder(host));
                out.push(Widget::field(Id::Name, [cx - 104.0, top + 13.0, 208.0, BUTTON_H]).tooltip(folder));
                let debug = self.is_debug();
                let (mode, info) = if debug {
                    (
                        tr("selectWorld.gameMode.spectator", "Spectator"),
                        tr("selectWorld.gameMode.spectator.info", "You can look but don't touch."),
                    )
                } else {
                    (self.mode.name().into(), self.mode.info().into())
                };
                out.push(
                    Widget::button(Id::Mode, [cx - 105.0, top + 41.0, 210.0, BUTTON_H], format!("Game Mode: {mode}"))
                        .option()
                        .enabled(!debug)
                        .tooltip(info),
                );
                let difficulty = format!("Difficulty: {}", self.difficulty());
                out.push(
                    Widget::button(Id::Difficulty, [cx - 105.0, top + 69.0, 210.0, BUTTON_H], difficulty)
                        .option()
                        .enabled(!self.hardcore())
                        .tooltip(difficulty_info(self.difficulty())),
                );
                // v1.0 R17d: Java's `selectWorld.allowCommands` toggle, greyed
                // (and off) in Hardcore, and greyed and on in a Debug world.
                let allow = format!("Allow Cheats: {}", gui::on_off(self.allow_commands()));
                out.push(
                    Widget::button(Id::AllowCommands, [cx - 105.0, top + 97.0, 210.0, BUTTON_H], allow)
                        .option()
                        .enabled(!self.hardcore() && !debug)
                        .tooltip("Commands like /gamemode, /experience"),
                );
            }
            Tab::World => out.extend(self.world.widgets(cx, top, self.hardcore())),
            Tab::More => {
                let row = |i: f32| [cx - 105.0, top + i * (BUTTON_H + 8.0), 210.0, BUTTON_H];
                out.push(Widget::button(Id::GameRules, row(0.0), "Game Rules"));
                out.push(Widget::button(Id::DataPacks, row(1.0), "Data Packs"));
            }
        }
        let y = (sh - FOOTER + (FOOTER - BUTTON_H) / 2.0).floor();
        out.push(Widget::button(Id::Create, [cx - 154.0, y, 150.0, BUTTON_H], "Create New World").primary());
        out.push(Widget::button(Id::Cancel, [cx + 4.0, y, 150.0, BUTTON_H], "Cancel"));
        out
    }

    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        match id {
            Id::Tab(tab) => self.tab = tab,
            Id::Name | Id::Seed | Id::Create => return self.create(host),
            Id::Mode | Id::Difficulty | Id::AllowCommands | Id::WorldType | Id::Structures | Id::BonusChest => {
                let held = host.modifiers();
                self.turn(id, if held.shift_key() { -1 } else { 1 }, held.alt_key());
            }
            Id::Customize => {
                let kind = self.world.options.borrow().kind.clone();
                let world = Rc::clone(&self.world.options);
                return match kind {
                    WorldKind::Flat(settings) => Step::push(flat::FlatLand::new(world, settings)),
                    WorldKind::SingleBiome(b) => Step::push(biome::SingleBiome::new(world, b)),
                    _ => Step::Stay,
                };
            }
            Id::GameRules => return Step::push(super::rules::EditGameRules::new(Rc::clone(&self.rules))),
            Id::DataPacks => {
                // `CreateWorldScreen.openDataPackSelectionScreen`.
                let choice = match self.packs.borrow().clone() {
                    Some(choice) => choice,
                    None => match temp_dir() {
                        Ok(dir) => {
                            PackChoice { dir, config: Default::default(), mods: host.installed_mods().mods().to_vec() }
                        }
                        Err(e) => {
                            log::warn!("Failed to create temporary dir: {e}");
                            return Step::Stay;
                        }
                    },
                };
                if self.packs.borrow().is_none() {
                    *self.packs.borrow_mut() = Some(choice.clone());
                }
                return Step::push(super::data_packs::DataPacksScreen::new(Rc::clone(&self.packs), choice));
            }
            Id::Cancel => return Step::Pop,
        }
        Step::Stay
    }

    /// Focusing a tab shows it, as Java's tab bar does.
    fn focus(&mut self, _: &mut H, id: Id) {
        if let Id::Tab(tab) = id {
            self.tab = tab;
        }
    }

    fn field(&mut self, id: Id) -> Option<&mut TextField> {
        match id {
            Id::Name => Some(&mut self.name),
            Id::Seed => Some(&mut self.world.seed),
            _ => None,
        }
    }

    fn field_ref(&self, id: Id) -> Option<&TextField> {
        match id {
            Id::Name => Some(&self.name),
            Id::Seed => Some(&self.world.seed),
            _ => None,
        }
    }

    fn pointer(&mut self, _: &mut H, at: (f32, f32), _: bool, size: Size) {
        self.pointer = (at, size);
    }

    /// `AbstractCycleButton.mouseScrolled`: the wheel turns the button under
    /// the mouse, without a sound. Java takes a step for every event, however
    /// small, which spins the values on a trackpad: here a step takes a whole
    /// line.
    fn wheel(&mut self, host: &mut H, (_, lines): (f32, f32)) -> bool {
        let (at, size) = self.pointer;
        let under = self.widgets(host, size).into_iter().find(|w| w.enabled && gui::inside(w.rect, at));
        let turns = |id| {
            matches!(
                id,
                Id::Mode | Id::Difficulty | Id::AllowCommands | Id::WorldType | Id::Structures | Id::BonusChest
            )
        };
        let Some(id) = under.map(|w| w.id).filter(|&id| turns(id)) else {
            self.turning = 0.0;
            return false;
        };
        self.turning += lines;
        if self.turning.abs() >= 1.0 {
            self.turn(id, if self.turning > 0.0 { -1 } else { 1 }, host.modifiers().alt_key());
            self.turning = 0.0;
        }
        true
    }

    fn initial_focus(&self) -> Option<Id> {
        Some(Id::Name)
    }

    fn draw(&self, _: &H, ui: &mut Ui, size: Size, _: f32) {
        gui::tab_bar(ui, TAB_H);
        let cx = (size.0 / 2.0).floor();
        let top = self.content_top(size);
        match self.tab {
            Tab::Game => {
                ui.text(cx - 103.0, top, "World Name", GREY);
            }
            Tab::World => self.world.draw(ui, cx, top, self.hardcore()),
            Tab::More => {}
        }
    }

    fn draw_custom(&self, _: &H, ui: &mut Ui, id: Id, rect: Rect, look: Look) {
        let Id::Tab(tab) = id else { return };
        gui::draw_tab(ui, rect, tab.title(), tab == self.tab, look);
    }
}
