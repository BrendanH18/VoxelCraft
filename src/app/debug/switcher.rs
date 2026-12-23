//! v1.14 Track 9: the game mode switcher (F3+F4), Java 26.4.1's
//! `GameModeSwitcherScreen`. It shows while F3 is held; F4 again goes to
//! the next mode, the mouse picks one, and letting F3 go changes to it.

use super::Action;
use crate::app::Game;
use crate::app::gui::style;
use crate::app::hud::draw_model;
use crate::app::keys::Input;
use crate::inventory::Stack;
use crate::item::{Item, Tier, ToolKind};
use crate::render::ui::{Color, Ui, WHITE};
use crate::world::block::Block;
use voxelcraft::rules::GameMode;

/// `GameModeIcon.VALUES`, in the switcher's order, with `selectNext`'s names.
const MODES: [(GameMode, &str); 4] = [
    (GameMode::Creative, "Creative Mode"),
    (GameMode::Survival, "Survival Mode"),
    (GameMode::Adventure, "Adventure Mode"),
    (GameMode::Spectator, "Spectator Mode"),
];
/// `SPRITE_SHEET_WIDTH` and `HEIGHT`: the panel, its middle 27 above the
/// screen's.
const PANEL: [f32; 2] = [125.0, 75.0];
/// A slot, and from one to the next (`SLOT_AREA_PADDED`).
const SLOT: f32 = 26.0;
const STEP: f32 = 31.0;
const ALL_SLOTS: f32 = 119.0;
/// `ChatFormatting.AQUA`, the key's name in the hint.
const AQUA: Color = [0.333, 1.0, 1.0, 1.0];

pub(super) struct Switcher {
    chosen: usize,
    /// Where the mouse was when the switcher opened or F4 was last pressed:
    /// it picks a mode only once it has moved.
    mouse: Option<(f32, f32)>,
}

fn index(mode: GameMode) -> usize {
    MODES.iter().position(|(m, _)| *m == mode).unwrap_or(0)
}

/// `getDefaultSelected`: the mode before this one, else the other of
/// Creative and Survival.
fn first_choice(now: GameMode, before: Option<GameMode>) -> usize {
    index(before.unwrap_or(match now {
        GameMode::Creative => GameMode::Survival,
        _ => GameMode::Creative,
    }))
}

/// The slots' left edges and top on a screen this size.
fn slots((sw, sh): (f32, f32)) -> ([f32; 4], f32) {
    let left = (sw / 2.0).floor() - (ALL_SLOTS / 2.0).floor();
    ([0.0, 1.0, 2.0, 3.0].map(|i| left + i * STEP), (sh / 2.0).floor() - 31.0)
}

fn icon(mode: GameMode) -> Stack {
    let item = match mode {
        GameMode::Creative => Item::from_block(Block::GRASS),
        GameMode::Survival => Item::tool(ToolKind::Sword, Tier::Iron),
        GameMode::Adventure => Item::BURIED_TREASURE_MAP,
        GameMode::Spectator => Item::EYE_OF_ENDER,
    };
    Stack::new(item, 1)
}

impl Switcher {
    fn at(&self, mouse: (f32, f32), size: (f32, f32)) -> Option<usize> {
        let (left, top) = slots(size);
        let inside = |x: f32| (x..x + SLOT).contains(&mouse.0) && (top..top + SLOT).contains(&mouse.1);
        left.iter().position(|&x| inside(x))
    }

    fn next(&mut self) {
        self.chosen = (self.chosen + 1) % MODES.len();
        self.mouse = None;
    }

    /// `extractRenderState`, over the HUD. `key` is F4's name.
    pub fn draw(&self, ui: &mut Ui, key: &str, dial: crate::item::Dial) {
        let (sw, sh) = ui.size();
        let (cx, cy) = ((sw / 2.0).floor(), (sh / 2.0).floor());
        let [w, h] = PANEL;
        style::panel(ui, cx - 62.0, cy - 58.0, w, h);
        // The mode's name and the hint stand on darker strips.
        for (y, h) in [(cy - 55.0, 16.0), (cy + 1.0, 13.0)] {
            style::inset(ui, cx - 59.0, y, w - 6.0, h, 0x2B2F36);
        }
        super::centred(ui, cy - 51.0, MODES[self.chosen].1);
        let (left, top) = slots((sw, sh));
        for (i, (&x, (mode, _))) in left.iter().zip(MODES).enumerate() {
            style::inset(ui, x, top, SLOT, SLOT, style::token::SLOT);
            draw_model(ui, x + 5.0, top + 5.0, icon(mode), dial);
            if i == self.chosen {
                style::outline(ui, [x, top, SLOT, SLOT], WHITE);
                style::outline(ui, [x + 1.0, top + 1.0, SLOT - 2.0, SLOT - 2.0], WHITE);
            }
        }
        // `debug.gamemodes.press_f4` and `select_next`: "[ F4 ] Next".
        let (key, next) = (format!("[ {key} ]"), " Next");
        let x = (cx - (Ui::text_width(&key) + Ui::text_width(next)) / 2.0).floor();
        let y = cy + 5.0;
        let used = ui.text(x, y, &key, AQUA);
        ui.text(x + used, y, next, WHITE);
    }
}

impl Game {
    /// F3+F4: `KeyboardHandler.handleDebugKeys` opens it only over the game
    /// itself, and only for a player who may change mode.
    pub(super) fn open_switcher(&mut self) -> bool {
        if self.menu.is_open() || self.console.open || self.inventory_open || self.death.is_open() {
            return false;
        }
        if !self.may_switch_mode() {
            self.debug_say("Unable to open game mode switcher; no permission");
            return true;
        }
        self.debug.note_mode(self.session.mode);
        let chosen = first_choice(self.session.mode, self.debug.previous_mode);
        self.debug.switcher = Some(Switcher { chosen, mouse: None });
        // `KeyMapping.releaseAll`, as for any screen.
        self.set_grab(false);
        self.keys.clear();
        self.body.left_held = false;
        self.body.right_held = false;
        self.jump_pressed = false;
        self.body.mine_pressed = false;
        self.body.actions.reset();
        self.session.cancel_mining();
        self.session.cancel_consumption();
        self.release_attack();
        true
    }

    /// A key while the switcher shows: F4 chooses the next mode, and Escape
    /// leaves without a change. False for any other.
    pub(super) fn switcher_key(&mut self, input: Input) -> bool {
        let next = self.settings.keys.is(Action::SwitchGameMode, input);
        if input == Input::Key(winit::keyboard::KeyCode::Escape) {
            self.close_switcher();
        } else if next && let Some(switcher) = &mut self.debug.switcher {
            switcher.next();
        } else {
            return false;
        }
        true
    }

    fn close_switcher(&mut self) {
        self.debug.switcher = None;
        if !self.menu.is_open() && !self.console.open && !self.inventory_open {
            self.set_grab(true);
        }
    }

    /// F3 was let go: the chosen mode, if it is another one
    /// (`switchToHoveredGameMode`). True if the switcher was open.
    pub(in crate::app) fn switcher_let_go(&mut self) -> bool {
        let Some(switcher) = &self.debug.switcher else { return false };
        let mode = MODES[switcher.chosen].0;
        self.close_switcher();
        if self.may_switch_mode() && mode != self.session.mode {
            self.ask_for_mode(mode);
        }
        true
    }

    /// Once a frame: the mouse picks a mode, after its first move.
    pub(super) fn switcher_frame(&mut self) {
        if self.debug.switcher.is_none() {
            return;
        }
        // A menu or the death screen took the game's place.
        if self.menu.is_open() || self.death.is_open() {
            self.debug.switcher = None;
            return;
        }
        let scale = self.ui_scale();
        let (w, h) = self.ui_size();
        let mouse = (self.cursor_px.0 / scale, self.cursor_px.1 / scale);
        let size = (w as f32 / scale, h as f32 / scale);
        let Some(switcher) = &mut self.debug.switcher else { return };
        let still = *switcher.mouse.get_or_insert(mouse) == mouse;
        if !still && let Some(over) = switcher.at(mouse, size) {
            switcher.chosen = over;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GameModeSwitcherScreen.getDefaultSelected`.
    #[test]
    fn the_first_choice_is_the_mode_before() {
        let name = |now, before| MODES[first_choice(now, before)].1;
        assert_eq!(name(GameMode::Survival, None), "Creative Mode");
        assert_eq!(name(GameMode::Creative, None), "Survival Mode");
        assert_eq!(name(GameMode::Spectator, None), "Creative Mode");
        assert_eq!(name(GameMode::Creative, Some(GameMode::Adventure)), "Adventure Mode");
    }

    /// Slots of 26, 31 apart, five pixels above the screen's middle.
    #[test]
    fn the_mouse_finds_the_slot_it_is_over() {
        let size = (427.0, 240.0);
        let (left, top) = slots(size);
        assert_eq!((left, top), ([154.0, 185.0, 216.0, 247.0], 89.0));
        let s = Switcher { chosen: 0, mouse: None };
        assert_eq!(s.at((154.0, 89.0), size), Some(0));
        assert_eq!(s.at((179.9, 114.9), size), Some(0));
        assert_eq!(s.at((181.0, 100.0), size), None, "between two slots");
        assert_eq!(s.at((250.0, 100.0), size), Some(3));
        assert_eq!(s.at((250.0, 115.0), size), None);
    }

    #[test]
    fn the_key_goes_round_the_four_modes() {
        let mut s = Switcher { chosen: 2, mouse: Some((0.0, 0.0)) };
        s.next();
        assert_eq!((s.chosen, s.mouse), (3, None));
        s.next();
        assert_eq!(MODES[s.chosen].0, GameMode::Creative);
    }
}
