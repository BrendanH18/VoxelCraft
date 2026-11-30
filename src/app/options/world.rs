//! v1.0 final F6: World Options, the pause menu screen Java 26.3 moved
//! Difficulty and its lock to (`WorldOptionsScreen`). Changes wait for Apply
//! Changes, which asks first when the lock changed (`difficulty.lock.title`);
//! Cancel drops them.
//!
//! VoxelCraft's World Options has Java's General section's Difficulty and
//! lock; v1.0 R17c adds Personal Game Mode (the host's own game mode, as
//! `/gamemode` sets it, on Apply Changes) and Edit Game Rules..., which
//! opens the rule editor on the world's rules (`InWorldGameRulesScreen`:
//! Done changes them at once), both greyed in Hardcore as Java's are.
//! Left out: Default Game Mode and Allow Commands (the world keeps neither:
//! commands always run), Restrictions (no chat restrictions) and the
//! Multiplayer section, whose LAN controls stay on the pause menu's Open
//! to LAN screen. A LAN guest, who can't change the host's world, sees none
//! of these.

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
    /// v1.0 R17c.
    PersonalGameMode,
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
}

/// `GameType.values()`, the order Personal Game Mode cycles in.
const MODES: [GameMode; 4] = [GameMode::Survival, GameMode::Creative, GameMode::Adventure, GameMode::Spectator];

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
        Self { initial: d, wanted: d, loaded: true, initial_mode: mode, wanted_mode: mode, rules: None }
    }

    /// The host's game mode when the screen opened, and the wanted one.
    fn modes<H: OptionsHost>(&self, host: &H) -> (Option<GameMode>, Option<GameMode>) {
        if self.loaded {
            (self.initial_mode, self.wanted_mode)
        } else {
            (host.personal_game_mode(), host.personal_game_mode())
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
        self.wanted != self.initial || self.wanted_mode != self.initial_mode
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
        let (initial, wanted) = self.state(host);
        let z = [0.0; 4];
        let mut list = OptionList::new(size);
        list.wide(Widget::label(Id::General, z, "General"));
        let hardcore = initial.is_some_and(|d| d.hardcore);
        let (initial_mode, wanted_mode) = self.modes(host);
        if let Some(mode) = wanted_mode {
            // `createGameModeButton`, 308 wide, greyed in Hardcore.
            let w = Widget::button(Id::PersonalGameMode, z, format!("Personal Game Mode: {}", mode_name(mode)));
            list.wide(if hardcore {
                w.enabled(false).tooltip("Cannot change the game mode in a hardcore world.")
            } else {
                w.tooltip("Changes your game mode in this world.")
            });
        }
        let rules = host.game_rules().map(|_| {
            let w = Widget::button(Id::GameRules, z, "Edit Game Rules...");
            if hardcore { w.enabled(false).tooltip("Cannot change game rules in a hardcore world.") } else { w }
        });
        if let (Some(initial), Some(wanted)) = (initial, wanted) {
            // `updateDifficultyButtonsState`: both follow the world's own lock.
            let w = Widget::button(Id::Difficulty, z, format!("Difficulty: {}", wanted.level));
            let w = if initial.hardcore {
                w.enabled(false).tooltip("Cannot change the difficulty in a hardcore world.")
            } else if initial.locked {
                w.enabled(false).tooltip("Difficulty is locked.")
            } else {
                w
            };
            list.pair(w, rules);
        } else if let Some(rules) = rules {
            list.pair(rules, None);
        }
        let changed = wanted != initial || wanted_mode != initial_mode;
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
        match id {
            Id::General => {}
            Id::PersonalGameMode => {
                if let Some(m) = &mut self.wanted_mode
                    && !self.initial.is_some_and(|d| d.hardcore)
                {
                    *m = MODES[(MODES.iter().position(|x| x == m).unwrap_or(0) + 1) % MODES.len()];
                }
            }
            Id::GameRules => {
                if let Some(rules) = host.game_rules()
                    && !self.initial.is_some_and(|d| d.hardcore)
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
                let mode = self.wanted_mode.filter(|m| Some(*m) != self.initial_mode);
                let (Some(initial), Some(wanted)) = (self.initial, self.wanted) else {
                    if let Some(mode) = mode {
                        host.set_personal_game_mode(mode);
                    }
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
                            if let Some(mode) = mode {
                                host.set_personal_game_mode(mode);
                            }
                            Step::Pop
                        })
                        .no("No"),
                    );
                }
                apply(host, initial, wanted);
                if let Some(mode) = mode {
                    host.set_personal_game_mode(mode);
                }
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
