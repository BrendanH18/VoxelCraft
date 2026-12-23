//! Java 26.3's Create New World screen (`CreateWorldScreen`): a tab bar,
//! the current tab's settings, and Create New World and Cancel in the
//! footer. VoxelCraft has the Game tab's name, game mode (Survival,
//! Hardcore, Creative, cycled as in Java), difficulty and (v1.0 R17d)
//! Allow Cheats, and the World tab's seed. World Type, Customize, Generate
//! Structures and Bonus Chest aren't offered yet; Re-Create keeps the old
//! world's. v1.0 final
//! F6 adds the More tab: Game Rules opens Java's Edit Game Rules, whose
//! rules the new world starts with; Experiments is left out (VoxelCraft has
//! none). v1.6 Track 1: Data Packs opens Select Data Packs on a temporary
//! folder the new world's `datapacks` is copied from. Re-Create opens it
//! filled from an existing world.

use std::cell::RefCell;
use std::rc::Rc;

use super::worlds::{Summary, folder_for, parse_seed, seed_text};
use super::{Action, NewWorld, TitleHost};
use crate::app::GameMode;
use crate::app::gui::{self, BUTTON_H, GREY, Look, Rect, Screen, Size, Step, TextField, Widget};
use crate::render::ui::Ui;
use crate::simulation::difficulty::Difficulty;
use crate::world::world_type::{WorldKind, WorldOptions};

const NAME_MAX: usize = 32;
const SEED_MAX: usize = 32;
/// Java's tab bar height and the footer's.
const TAB_H: f32 = 24.0;
const FOOTER: f32 = 33.0;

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
    fn next(self) -> Self {
        match self {
            Mode::Survival => Mode::Hardcore,
            Mode::Hardcore => Mode::Creative,
            Mode::Creative => Mode::Survival,
        }
    }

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
    Seed,
    GameRules,
    DataPacks,
    Create,
    Cancel,
}

pub(in crate::app) struct CreateWorld {
    tab: Tab,
    name: TextField,
    seed: TextField,
    mode: Mode,
    difficulty: Difficulty,
    /// v1.0 R17d: Allow Cheats as the player set it; `None` until then
    /// (`WorldCreationUiState.allowCommands`).
    allow_commands: Option<bool>,
    /// The More tab's game rules, shared with Edit Game Rules.
    rules: Rc<RefCell<voxelcraft::rules::GameRules>>,
    /// The name and save folder last shown in the tooltip, so drawing
    /// doesn't look at the disk every frame.
    shown_folder: RefCell<(String, String)>,
    /// v1.14 Track 0: the World tab's type, structures and bonus chest,
    /// which only Re-Create sets so far.
    options: WorldOptions,
    bonus_chest: bool,
    /// v1.6 Track 1: the temporary pack folder and the packs chosen.
    packs: Rc<RefCell<Option<super::data_packs::PackChoice>>>,
    /// The world was created, which takes the pack folder over.
    created: std::cell::Cell<bool>,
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
            seed: TextField::new(SEED_MAX).hint("Leave blank for a random seed"),
            mode: Mode::Survival,
            difficulty: Difficulty::Normal,
            allow_commands: None,
            rules: Rc::default(),
            shown_folder: RefCell::default(),
            options: WorldOptions::default(),
            bonus_chest: false,
            packs: Rc::default(),
            created: std::cell::Cell::new(false),
        }
    }

    /// The screen as `--open-menu` names it: `create`, or with another tab
    /// than Game open.
    pub fn for_capture(menu: &str) -> Self {
        let mut out = Self::new();
        match menu {
            "create-world" => out.tab = Tab::World,
            "create-more" => out.tab = Tab::More,
            _ => {}
        }
        out
    }

    /// Java's Re-Create: the same name, seed, game mode (the world's
    /// default; Adventure and Spectator leave it at Survival), difficulty,
    /// Allow Cheats, world type, structures and bonus chest.
    pub fn recreate(world: &Summary) -> Self {
        let mode = match (world.hardcore, world.mode) {
            (true, _) => Mode::Hardcore,
            (false, GameMode::Creative) => Mode::Creative,
            (false, _) => Mode::Survival,
        };
        // Built in place: the screen's `Drop` keeps `..Self::new()` out.
        let mut out = Self::new();
        out.name = TextField::with_text(&world.name, NAME_MAX);
        out.seed = TextField::with_text(&seed_text(world.seed), SEED_MAX).hint("Leave blank for a random seed");
        out.mode = mode;
        out.difficulty = world.difficulty;
        out.allow_commands = Some(world.commands);
        // The world list shows an error instead when they can't be read.
        out.options = world.options.clone().unwrap_or_default();
        out.bonus_chest = world.bonus_chest;
        out
    }

    /// Hardcore locks the difficulty to Hard, as Java's does.
    fn difficulty(&self) -> Difficulty {
        if self.mode == Mode::Hardcore { Difficulty::Hard } else { self.difficulty }
    }

    /// `WorldCreationUiState.isAllowCommands`: off in Hardcore, else the
    /// player's choice, else on only for Creative.
    fn allow_commands(&self) -> bool {
        if self.mode == Mode::Hardcore {
            return false;
        }
        let mode = if self.mode == Mode::Creative { GameMode::Creative } else { GameMode::Survival };
        self.allow_commands.unwrap_or_else(|| crate::app::commands::creation_default(mode, false))
    }

    /// `WorldCreationUiState.isBonusChest` and `isGenerateStructures`: no
    /// chest in Hardcore, and neither in a Debug world.
    fn options(&self) -> (WorldOptions, bool) {
        let debug = self.options.kind == WorldKind::Debug;
        let mut options = self.options.clone();
        options.structures &= !debug;
        (options, self.bonus_chest && !debug && self.mode != Mode::Hardcore)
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

    fn world<H: TitleHost>(&self, host: &H) -> Action {
        let (options, bonus_chest) = self.options();
        let new = NewWorld {
            name: self.name(),
            seed: parse_seed(self.seed.text()),
            mode: if self.mode == Mode::Creative { GameMode::Creative } else { GameMode::Survival },
            difficulty: self.difficulty(),
            hardcore: self.mode == Mode::Hardcore,
            allow_commands: self.allow_commands(),
            rules: Box::new(self.rules.borrow().clone()),
            data_packs: self.packs.borrow().clone(),
            options,
            bonus_chest,
        };
        self.created.set(true);
        Action::Play(self.folder(host), Some(new))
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
            Tab::World => 33.0,
            // Java's More tab without Experiments, which VoxelCraft has none
            // of: two rows 8 apart.
            Tab::More => 2.0 * BUTTON_H + 8.0,
        };
        let area = sh - TAB_H - FOOTER;
        (TAB_H + ((area - height) / 6.0).max(2.0)).floor()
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
                let mode = format!("Game Mode: {}", self.mode.name());
                out.push(
                    Widget::button(Id::Mode, [cx - 105.0, top + 41.0, 210.0, BUTTON_H], mode)
                        .option()
                        .tooltip(self.mode.info()),
                );
                let difficulty = format!("Difficulty: {}", self.difficulty());
                out.push(
                    Widget::button(Id::Difficulty, [cx - 105.0, top + 69.0, 210.0, BUTTON_H], difficulty)
                        .option()
                        .enabled(self.mode != Mode::Hardcore)
                        .tooltip(difficulty_info(self.difficulty())),
                );
                // v1.0 R17d: Java's `selectWorld.allowCommands` toggle, greyed
                // (and off) in Hardcore.
                let allow = format!("Allow Cheats: {}", gui::on_off(self.allow_commands()));
                out.push(
                    Widget::button(Id::AllowCommands, [cx - 105.0, top + 97.0, 210.0, BUTTON_H], allow)
                        .option()
                        .enabled(self.mode != Mode::Hardcore)
                        .tooltip("Commands like /gamemode, /experience"),
                );
            }
            Tab::World => out.push(Widget::field(Id::Seed, [cx - 154.0, top + 13.0, 308.0, BUTTON_H])),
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
            Id::Name | Id::Seed | Id::Create => return Step::Out(self.world(host)),
            Id::Mode => self.mode = self.mode.next(),
            Id::Difficulty => self.difficulty = self.difficulty.next(),
            Id::AllowCommands if self.mode != Mode::Hardcore => self.allow_commands = Some(!self.allow_commands()),
            Id::AllowCommands => {}
            Id::GameRules => return Step::push(super::rules::EditGameRules::new(Rc::clone(&self.rules))),
            Id::DataPacks => {
                // `CreateWorldScreen.openDataPackSelectionScreen`.
                let choice = match self.packs.borrow().clone() {
                    Some(choice) => choice,
                    None => match super::data_packs::temp_dir() {
                        Ok(dir) => super::data_packs::PackChoice {
                            dir,
                            config: Default::default(),
                            mods: host.installed_mods().mods().to_vec(),
                        },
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
            Id::Seed => Some(&mut self.seed),
            _ => None,
        }
    }

    fn field_ref(&self, id: Id) -> Option<&TextField> {
        match id {
            Id::Name => Some(&self.name),
            Id::Seed => Some(&self.seed),
            _ => None,
        }
    }

    fn initial_focus(&self) -> Option<Id> {
        Some(Id::Name)
    }

    fn draw(&self, _: &H, ui: &mut Ui, size: Size, _: f32) {
        gui::tab_bar(ui, TAB_H);
        let cx = (size.0 / 2.0).floor();
        let top = self.content_top(size);
        let label = match self.tab {
            Tab::Game => ("World Name", cx - 103.0),
            Tab::World => ("Seed for the world generator", cx - 153.0),
            Tab::More => return,
        };
        ui.text(label.1, top, label.0, GREY);
    }

    fn draw_custom(&self, _: &H, ui: &mut Ui, id: Id, rect: Rect, look: Look) {
        let Id::Tab(tab) = id else { return };
        gui::draw_tab(ui, rect, tab.title(), tab == self.tab, look);
    }
}
