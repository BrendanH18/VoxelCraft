//! v1.0 final F6: World Options, the pause menu screen Java 26.3 moved
//! Difficulty and its lock to (`WorldOptionsScreen`). Changes wait for Apply
//! Changes, which asks first when the lock changed (`difficulty.lock.title`);
//! Cancel drops them.
//!
//! VoxelCraft's World Options has Java's General section: v1.0 R17d adds
//! Default Game Mode (the world's game type, which new players start in)
//! and Allow Cheats (the world's `allowCommands`) to R17c's Personal Game
//! Mode and Edit Game Rules..., with Java's rules: the game mode buttons
//! follow the wanted Allow Cheats, the rule editor the world's current one,
//! all three greyed in Hardcore, where Allow Cheats can only be turned off.
//! Left out: Restrictions (no chat restrictions) and the Multiplayer
//! section, whose LAN controls stay on the pause menu's Open to LAN screen.
//! A LAN guest, who can't change the host's world, sees none of these.

use std::cell::RefCell;
use std::rc::Rc;

use crate::app::GameMode;
use voxelcraft::rules::GameRules;

use super::{OptionsHost, WorldDifficulty, draw_lock};
use crate::app::gui::{Confirm, Look, OptionList, Rect, Screen, Size, Step, Widget};
use crate::render::ui::Ui;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    General,
    /// v1.0 R17d.
    DefaultGameMode,
    /// v1.0 R17c.
    PersonalGameMode,
    /// v1.0 R17d: Java's Allow Cheats (`selectWorld.allowCommands`).
    AllowCommands,
    Difficulty,
    Lock,
    /// v1.0 R17c.
    GameRules,
    Apply,
    Cancel,
}

/// Java's `LockIconButton` is square, beside a narrowed difficulty button.
const LOCK_W: f32 = 20.0;

#[derive(Default)]
pub(in crate::app) struct WorldOptions {
    /// The world's difficulty when the screen opened, and what Apply Changes
    /// would make it; `None` when there is none to change.
    initial: Option<WorldDifficulty>,
    wanted: Option<WorldDifficulty>,
    /// False until the world's difficulty has been read (a screen opened by
    /// `--open-menu` before the world is at hand reads it on first use).
    loaded: bool,
    /// v1.0 R17c: the host's game mode when the screen opened and what
    /// Apply Changes would make it.
    initial_mode: Option<GameMode>,
    wanted_mode: Option<GameMode>,
    /// v1.0 R17c: the rules the open rule editor works on, and what they
    /// were, until it closes.
    rules: Option<(Rc<RefCell<GameRules>>, GameRules)>,
    /// v1.0 R17d: the world's default game mode and Allow Cheats when the
    /// screen opened, and what Apply Changes would make them.
    initial_default: Option<GameMode>,
    wanted_default: Option<GameMode>,
    initial_allow: Option<bool>,
    wanted_allow: Option<bool>,
}

/// `GameType.values()`, the order Personal Game Mode cycles in.
const MODES: [GameMode; 4] = [GameMode::Survival, GameMode::Creative, GameMode::Adventure, GameMode::Spectator];

/// The game mode a click on a game mode's button changes `mode` to.
pub(in crate::app) fn next_mode(mode: GameMode) -> GameMode {
    MODES[(MODES.iter().position(|m| *m == mode).unwrap_or(0) + 1) % MODES.len()]
}

/// `GameType.getShortDisplayName`.
fn mode_name(mode: GameMode) -> &'static str {
    match mode {
        GameMode::Survival => "Survival",
        GameMode::Creative => "Creative",
        GameMode::Adventure => "Adventure",
        GameMode::Spectator => "Spectator",
    }
}

impl WorldOptions {
    pub fn new<H: OptionsHost>(host: &H) -> Self {
        let d = host.difficulty();
        let mode = host.personal_game_mode();
        let default = host.default_game_mode();
        let allow = host.allow_commands();
        Self {
            initial: d,
            wanted: d,
            loaded: true,
            initial_mode: mode,
            wanted_mode: mode,
            rules: None,
            initial_default: default,
            wanted_default: default,
            initial_allow: allow,
            wanted_allow: allow,
        }
    }

    /// `updatePermissionDependentButtons`: turning Allow Cheats off puts
    /// both game modes back to the world's, as the server will.
    fn allow_changed(&mut self) {
        if self.wanted_allow == Some(false)
            && let Some(default) = self.initial_default
        {
            self.wanted_default = Some(default);
            if self.wanted_mode.is_some() {
                self.wanted_mode = Some(default);
            }
        }
    }

    /// The initial and wanted difficulty.
    fn state<H: OptionsHost>(&self, host: &H) -> (Option<WorldDifficulty>, Option<WorldDifficulty>) {
        if self.loaded { (self.initial, self.wanted) } else { (host.difficulty(), host.difficulty()) }
    }

    fn load<H: OptionsHost>(&mut self, host: &H) {
        if !self.loaded {
            *self = Self::new(host);
        }
    }

    /// The rules the open rule editor works on (tests stand in for it).
    #[cfg(test)]
    pub(in crate::app) fn editing(&self) -> Option<Rc<RefCell<GameRules>>> {
        self.rules.as_ref().map(|(shared, _)| Rc::clone(shared))
    }

    fn changed(&self) -> bool {
        self.wanted != self.initial
            || self.wanted_mode != self.initial_mode
            || self.wanted_default != self.initial_default
            || self.wanted_allow != self.initial_allow
    }
}

/// `updateButton`: a game mode button or the rule editor, greyed in
/// Hardcore and without operator permission.
fn gated<Id>(w: Widget<Id>, hardcore: bool, permitted: bool, tip: Option<&str>, denied: &str, hc: &str) -> Widget<Id> {
    if hardcore {
        w.enabled(false).tooltip(hc)
    } else if !permitted {
        w.enabled(false).tooltip(denied)
    } else if let Some(tip) = tip {
        w.tooltip(tip)
    } else {
        w
    }
}

const MODE_DENIED: &str = "Changing the game mode requires operator permissions.";
const MODE_HARDCORE: &str = "Cannot change the game mode in a hardcore world.";

/// The world's own changes Apply Changes makes after the difficulty, in
/// Java's order (`applyChanges`): Allow Cheats, the default game mode,
/// then the player's.
#[derive(Clone, Copy)]
struct WorldChanges {
    allow: Option<bool>,
    default: Option<GameMode>,
    mode: Option<GameMode>,
}

impl WorldChanges {
    fn apply<H: OptionsHost>(self, host: &mut H) {
        if let Some(allow) = self.allow {
            host.set_allow_commands(allow);
        }
        if let Some(mode) = self.default {
            host.set_default_game_mode(mode);
        }
        if let Some(mode) = self.mode {
            host.set_personal_game_mode(mode);
        }
    }
}

/// Applies `wanted` over `initial`: the difficulty, then the lock.
fn apply<H: OptionsHost>(host: &mut H, initial: WorldDifficulty, wanted: WorldDifficulty) {
    if wanted.level != initial.level {
        host.set_difficulty(wanted.level);
    }
    if wanted.locked && !initial.locked {
        host.lock_difficulty();
    }
}

impl<H: OptionsHost> Screen<H> for WorldOptions {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        "World Options".into()
    }

    fn list(&self, _: &H, size: Size) -> Option<Rect> {
        Some(OptionList::<Id>::rect(size))
    }

    fn widgets(&self, host: &H, size: Size) -> Vec<Widget<Id>> {
        // A screen opened by `--open-menu` before the world was at hand
        // reads it on first use.
        let fresh = (!self.loaded).then(|| Self::new(host));
        let me = fresh.as_ref().unwrap_or(self);
        let (initial, wanted) = (me.initial, me.wanted);
        let z = [0.0; 4];
        let mut list = OptionList::new(size);
        list.heading(Id::General, "General");
        let hardcore = initial.is_some_and(|d| d.hardcore);
        // `updateButton`: the game mode buttons follow the wanted Allow
        // Cheats, the rule editor the world's own when the screen opened.
        let permitted = me.wanted_allow.unwrap_or(true);
        if let Some(mode) = me.wanted_default {
            // `createGameModeButton`, 308 wide.
            let w = Widget::button(Id::DefaultGameMode, z, format!("Default Game Mode: {}", mode_name(mode)));
            let tip = "Changes the default game mode of the world.";
            list.wide(gated(w, hardcore, permitted, Some(tip), MODE_DENIED, MODE_HARDCORE));
        }
        if let Some(mode) = me.wanted_mode {
            let w = Widget::button(Id::PersonalGameMode, z, format!("Personal Game Mode: {}", mode_name(mode)));
            let tip = "Changes your game mode in this world.";
            list.wide(gated(w, hardcore, permitted, Some(tip), MODE_DENIED, MODE_HARDCORE));
        }
        // `createAllowCommandsButton`: in Hardcore only an operator (commands
        // already on) may change it, which can only turn them off.
        let allow = me.wanted_allow.map(|on| {
            let w = Widget::button(Id::AllowCommands, z, format!("Allow Cheats: {}", crate::app::gui::on_off(on)));
            if hardcore && me.initial_allow != Some(true) {
                w.enabled(false).tooltip("Cannot allow commands in a hardcore world.")
            } else {
                w.tooltip("Allows the use of commands in this world.")
            }
        });
        let rules = host.game_rules().map(|_| {
            let w = Widget::button(Id::GameRules, z, "Edit Game Rules...");
            let denied = "Updating game rules requires operator permissions.";
            let hc = "Cannot change game rules in a hardcore world.";
            gated(w, hardcore, me.initial_allow.unwrap_or(true), None, denied, hc)
        });
        let difficulty = if let (Some(initial), Some(wanted)) = (initial, wanted) {
            // `updateDifficultyButtonsState`: both follow the world's own lock;
            // the world's owner may change it with or without commands.
            let w = Widget::button(Id::Difficulty, z, format!("Difficulty: {}", wanted.level));
            Some(if initial.hardcore {
                w.enabled(false).tooltip("Cannot change the difficulty in a hardcore world.")
            } else if initial.locked {
                w.enabled(false).tooltip("Difficulty is locked.")
            } else {
                w
            })
        } else {
            None
        };
        // Java's two-column grid: Allow Cheats, Difficulty, then Edit Game
        // Rules... (Restrictions, beside it in Java, isn't here).
        list.pairs(allow.into_iter().chain(difficulty).chain(rules).collect());
        let changed = me.changed();
        let apply = Widget::button(Id::Apply, z, "Apply Changes").enabled(changed);
        let mut widgets = list.footer_pair(apply, Widget::button(Id::Cancel, z, "Cancel"), size);
        // The lock takes the right end of the difficulty button.
        if let (Some(initial), Some(i)) = (initial, widgets.iter().position(|w| w.id == Id::Difficulty)) {
            let [x, y, w, h] = widgets[i].rect;
            widgets[i].rect = [x, y, w - LOCK_W, h];
            let lock = Widget::custom(Id::Lock, [x + w - LOCK_W, y, LOCK_W, h]).scrolling();
            let lock = if initial.locked || initial.hardcore {
                lock.enabled(false)
            } else {
                lock.tooltip("Lock World Difficulty")
            };
            widgets.insert(i + 1, lock);
        }
        widgets
    }

    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        self.load(host);
        let hardcore = self.initial.is_some_and(|d| d.hardcore);
        let permitted = self.wanted_allow.unwrap_or(true);
        match id {
            Id::General => {}
            Id::DefaultGameMode => {
                if let Some(m) = &mut self.wanted_default
                    && !hardcore
                    && permitted
                {
                    *m = next_mode(*m);
                }
            }
            Id::PersonalGameMode => {
                if let Some(m) = &mut self.wanted_mode
                    && !hardcore
                    && permitted
                {
                    *m = next_mode(*m);
                }
            }
            Id::AllowCommands => {
                if let Some(on) = &mut self.wanted_allow
                    && (!hardcore || self.initial_allow == Some(true))
                {
                    *on = !*on;
                    self.allow_changed();
                }
            }
            Id::GameRules => {
                if let Some(rules) = host.game_rules()
                    && !hardcore
                    && self.initial_allow.unwrap_or(true)
                {
                    let shared = Rc::new(RefCell::new(rules.clone()));
                    self.rules = Some((Rc::clone(&shared), rules));
                    return Step::push(crate::app::title::rules::EditGameRules::new(shared));
                }
            }
            Id::Difficulty => {
                if let Some(w) = &mut self.wanted
                    && !w.hardcore
                    && !w.locked_in(self.initial)
                {
                    w.level = w.level.next();
                }
            }
            Id::Lock => {
                if let Some(w) = &mut self.wanted
                    && !w.hardcore
                    && !w.locked_in(self.initial)
                {
                    w.locked = !w.locked;
                }
            }
            Id::Apply => {
                if !self.changed() {
                    return Step::Stay;
                }
                let world = WorldChanges {
                    allow: self.wanted_allow.filter(|a| Some(*a) != self.initial_allow),
                    default: self.wanted_default.filter(|m| Some(*m) != self.initial_default),
                    mode: self.wanted_mode.filter(|m| Some(*m) != self.initial_mode),
                };
                let (Some(initial), Some(wanted)) = (self.initial, self.wanted) else {
                    world.apply(host);
                    return Step::Pop;
                };
                if wanted.locked != initial.locked {
                    let question = format!(
                        "Are you sure you want to lock the difficulty of this world? This will set this world to always be {}, and you will never be able to change that again.",
                        wanted.level
                    );
                    return Step::push(
                        Confirm::new("Lock World Difficulty", vec![question], "Yes", move |host: &mut H| {
                            apply(host, initial, wanted);
                            world.apply(host);
                            Step::Pop
                        })
                        .no("No"),
                    );
                }
                apply(host, initial, wanted);
                world.apply(host);
                return Step::Pop;
            }
            Id::Cancel => return Step::Pop,
        }
        Step::Stay
    }

    fn back(&mut self, _: &mut H) -> Step<H> {
        Step::Pop
    }

    /// v1.0 R17c: back from the rule editor, its Done's changes reach the
    /// world (`InWorldGameRulesScreen` sends them as it closes).
    fn tick(&mut self, host: &mut H) -> Step<H> {
        if let Some((shared, before)) = self.rules.take() {
            let after = shared.borrow().clone();
            if after != before {
                host.set_game_rules(after);
            }
        }
        Step::Stay
    }

    fn draw_custom(&self, host: &H, ui: &mut Ui, _: Id, rect: Rect, look: Look) {
        let locked = self.state(host).1.is_some_and(|d| d.locked || d.hardcore);
        draw_lock(ui, rect, locked, look);
    }
}

impl WorldDifficulty {
    /// Locked in the world itself (not just wanted): nothing can change.
    fn locked_in(&self, initial: Option<WorldDifficulty>) -> bool {
        initial.is_some_and(|d| d.locked)
    }
}
