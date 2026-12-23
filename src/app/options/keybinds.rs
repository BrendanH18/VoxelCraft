//! Key Binds: Java 26.3's `KeyBindsScreen` and `KeyBindsList`. Every action
//! in the binding table, under its category, with the key it's on and a
//! Reset button. Clicking a binding and then pressing a key or mouse button
//! rebinds it; Escape unbinds it, as in Java. Bindings shared with another
//! action show in yellow brackets with a stripe beside them, and their
//! tooltip names the other actions. v1.13 Track 10: the keys of mods follow,
//! under each mod's name.

use std::cell::OnceCell;
use std::sync::Arc;

use winit::keyboard::KeyCode;

use super::{OptionsHost, change, close};
use crate::app::gui::{self, BUTTON_H, FOOTER, HEADER, Look, Raw, Rect, Screen, Size, Step, Widget};
use crate::app::keys::{Action, Bindings, Category, Input};
use crate::app::mods::keys::ModKey;
use crate::render::ui::{Color, Ui, WHITE};

/// Java's `KeyBindsList` row: 340 wide, 20 high.
const ROW_W: f32 = 340.0;
const ROW_H: f32 = 20.0;
const CHANGE_W: f32 = 75.0;
const RESET_W: f32 = 50.0;
const FOOTER_W: f32 = 150.0;
/// `ChatFormatting.YELLOW`.
const YELLOW: Color = [1.0, 1.0, 1.0 / 3.0, 1.0];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    Category(Category),
    Name(Action),
    Change(Action),
    Reset(Action),
    /// v1.13 Track 10: a mod's name, over the first of its keys, and the
    /// widgets of a mod's key, by their numbers in [`KeyBinds::mods`].
    Mod(usize),
    ModName(usize),
    ModChange(usize),
    ModReset(usize),
    ResetAll,
    Done,
}

/// What a row binds.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Action(Action),
    Mod(usize),
}

pub(in crate::app) struct KeyBinds {
    /// Java's order: by category, then name.
    order: Vec<Action>,
    /// v1.13 Track 10: the mods' keys, asked for once.
    mods: OnceCell<Arc<[ModKey]>>,
    /// The binding waiting for a key (`KeyBindsScreen.selectedKey`).
    selected: Option<Row>,
}

impl Default for KeyBinds {
    fn default() -> Self {
        Self { order: Action::sorted(), mods: OnceCell::new(), selected: None }
    }
}

/// The rows' left edge and width: Java's 340, narrower in a small window.
fn row_span(sw: f32) -> (f32, f32) {
    let w = ROW_W.min(sw - 20.0);
    (((sw - w) / 2.0).floor(), w)
}

impl KeyBinds {
    fn mods<H: OptionsHost>(&self, host: &H) -> &[ModKey] {
        self.mods.get_or_init(|| host.mod_keys())
    }

    fn mod_key(&self, i: usize) -> Option<&ModKey> {
        self.mods.get()?.get(i)
    }

    /// What else the row's key does. A debug key works only with the debug
    /// modifier held, and a mod's key doesn't get that press, so those two
    /// never clash.
    fn conflicts(&self, keys: &Bindings, row: Row) -> Vec<&str> {
        let mods = self.mods.get().map_or(&[][..], |m| m);
        match row {
            Row::Action(a) => {
                let own = keys.conflicts(a).map(|a| a.label());
                let mods = if a.with_modifier() { &[] } else { mods };
                own.chain(keys.mods_on(keys.get(a), mods).map(|k| k.label.as_str())).collect()
            }
            Row::Mod(i) => {
                let Some(key) = mods.get(i) else { return Vec::new() };
                let input = keys.get_mod(key);
                let others = keys.mods_on(input, mods).filter(|k| k.name != key.name);
                let own = keys.actions(input).filter(|a| !a.with_modifier()).map(|a| a.label());
                own.chain(others.map(|k| k.label.as_str())).collect()
            }
        }
    }

    /// One binding's name, key and Reset button at `y`.
    fn row(
        &self,
        keys: &Bindings,
        row: Row,
        [name, change, reset]: [Id; 3],
        (left, w, y): (f32, f32, f32),
    ) -> [Widget<Id>; 3] {
        let reset_x = left + w - RESET_W;
        let change_x = reset_x - 5.0 - CHANGE_W;
        let mut button = Widget::custom(change, [change_x, y, CHANGE_W, BUTTON_H]).scrolling();
        // "This key is also used for:" and the others, if any.
        let others = self.conflicts(keys, row);
        if !others.is_empty() {
            button = button.tooltip(format!("This key is also used for:\n{}", others.join(", ")));
        }
        let default = match row {
            Row::Action(a) => keys.is_default(a),
            Row::Mod(i) => self.mod_key(i).is_none_or(|k| keys.get_mod(k) == k.default),
        };
        [
            Widget::custom(name, [left, y, change_x - 8.0 - left, ROW_H]).enabled(false).scrolling(),
            button,
            Widget::button(reset, [reset_x, y, RESET_W, BUTTON_H], "Reset").enabled(!default).scrolling(),
        ]
    }
}

impl<H: OptionsHost> Screen<H> for KeyBinds {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        "Key Binds".into()
    }

    fn captures_key(&self) -> bool {
        self.selected.is_some()
    }

    fn list(&self, _: &H, (sw, sh): Size) -> Option<Rect> {
        let (left, w) = row_span(sw);
        Some([left - 4.0, HEADER, w + 18.0, (sh - HEADER - FOOTER).max(ROW_H)])
    }

    fn scroll_step(&self) -> f32 {
        ROW_H
    }

    fn widgets(&self, host: &H, (sw, sh): Size) -> Vec<Widget<Id>> {
        let keys = &host.settings().keys;
        let mods = self.mods(host);
        let (left, w) = row_span(sw);
        let mut y = HEADER + 4.0;
        let mut out = Vec::new();
        let mut category = None;
        for &action in &self.order {
            if category != Some(action.category()) {
                category = Some(action.category());
                out.push(
                    Widget::heading(Id::Category(action.category()), [left, y, w, ROW_H], action.category().label())
                        .scrolling(),
                );
                y += ROW_H;
            }
            let ids = [Id::Name(action), Id::Change(action), Id::Reset(action)];
            out.extend(self.row(keys, Row::Action(action), ids, (left, w, y)));
            y += ROW_H;
        }
        let mut of = None;
        for (i, key) in mods.iter().enumerate() {
            if of != Some(&key.mod_id) {
                of = Some(&key.mod_id);
                out.push(Widget::heading(Id::Mod(i), [left, y, w, ROW_H], key.mod_name.as_str()).scrolling());
                y += ROW_H;
            }
            out.extend(self.row(keys, Row::Mod(i), [Id::ModName(i), Id::ModChange(i), Id::ModReset(i)], (left, w, y)));
            y += ROW_H;
        }
        let fy = (sh - FOOTER + (FOOTER - BUTTON_H) / 2.0).floor();
        let fx = ((sw - 2.0 * FOOTER_W - 8.0) / 2.0).floor();
        out.push(
            Widget::button(Id::ResetAll, [fx, fy, FOOTER_W, BUTTON_H], "Reset Keys").enabled(!keys.all_reset(mods)),
        );
        out.push(Widget::button(Id::Done, [fx + FOOTER_W + 8.0, fy, FOOTER_W, BUTTON_H], "Done"));
        out
    }

    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        match id {
            Id::Change(action) => self.selected = Some(Row::Action(action)),
            Id::Reset(action) => change(host, |s| s.keys.reset(action)),
            Id::ModChange(i) => self.selected = Some(Row::Mod(i)),
            Id::ModReset(i) => {
                if let Some(key) = self.mod_key(i) {
                    change(host, |s| s.keys.reset_mod(key));
                }
            }
            Id::ResetAll => {
                let mods = self.mods(host);
                change(host, |s| s.keys.reset_all(mods));
            }
            Id::Done => {
                self.selected = None;
                return close(host);
            }
            Id::Category(_) | Id::Name(_) | Id::Mod(_) | Id::ModName(_) => {}
        }
        Step::Stay
    }

    /// While a binding waits, the next key or mouse button goes to it.
    fn raw(&mut self, host: &mut H, input: Raw) -> Option<Step<H>> {
        let row = self.selected?;
        let input = match input {
            Raw::Key(KeyCode::Escape) => Input::Unbound,
            Raw::Key(code) => Input::Key(code),
            Raw::Mouse(button) => Input::Mouse(button),
        };
        if input.bindable() {
            match row {
                Row::Action(action) => change(host, |s| s.keys.set(action, input)),
                Row::Mod(i) => {
                    if let Some(key) = self.mod_key(i) {
                        change(host, |s| s.keys.set_mod(key, input));
                    }
                }
            }
            self.selected = None;
        }
        Some(Step::Stay)
    }

    /// The controller's back button lets go of a waiting binding first.
    fn back(&mut self, host: &mut H) -> Step<H> {
        if self.selected.take().is_some() {
            return Step::Stay;
        }
        close(host)
    }

    fn draw_custom(&self, host: &H, ui: &mut Ui, id: Id, rect: Rect, look: Look) {
        let keys = &host.settings().keys;
        match id {
            Id::Name(action) => {
                let [x, y, _, h] = rect;
                ui.text(x, y + ((h - 8.0) / 2.0).floor(), action.label(), WHITE);
            }
            // A mod may have given a longer name than there is room for.
            Id::ModName(i) => {
                if let Some(key) = self.mod_key(i) {
                    let [x, y, w, h] = rect;
                    let ty = y + ((h - 8.0) / 2.0).floor();
                    ui.text_clipped(x, ty, &key.label, WHITE, (x, x + w));
                }
            }
            Id::Change(_) | Id::ModChange(_) => {
                gui::draw_button(ui, rect, "", look);
                let (row, input) = match id {
                    Id::Change(action) => (Row::Action(action), keys.get(action)),
                    Id::ModChange(i) => {
                        let Some(key) = self.mod_key(i) else { return };
                        (Row::Mod(i), keys.get_mod(key))
                    }
                    _ => return,
                };
                let key = input.display();
                let conflict = !self.conflicts(keys, row).is_empty();
                let main = gui::text_color(look);
                let parts: Vec<(&str, Color)> = if self.selected == Some(row) {
                    vec![("> ", YELLOW), (&key, WHITE), (" <", YELLOW)]
                } else if conflict {
                    vec![("[ ", YELLOW), (&key, WHITE), (" ]", YELLOW)]
                } else {
                    vec![(&key, main)]
                };
                let width: f32 = parts.iter().map(|(t, _)| Ui::text_width(t)).sum();
                let [x, y, w, h] = rect;
                if width > w - 8.0 {
                    // Too wide for the button ("Left Control"): one colour,
                    // scrolling inside it like any other long label.
                    let text: String = parts.iter().map(|(t, _)| *t).collect();
                    gui::label_text(ui, rect, &text, 4.0, parts[parts.len() / 2].1);
                    if conflict {
                        ui.rect(x - 6.0, y + 1.0, 3.0, h - 1.0, YELLOW);
                    }
                    return;
                }
                let mut pen = (x + (w - width) / 2.0).floor();
                let ty = y + ((h - 8.0) / 2.0).floor();
                for (i, (text, colour)) in parts.iter().enumerate() {
                    ui.text(pen, ty, text, *colour);
                    if i == 1 && self.selected == Some(row) {
                        // Underlined while it waits for a key.
                        ui.rect(pen, ty + 9.0, Ui::text_width(text) - 1.0, 1.0, WHITE);
                    }
                    pen += Ui::text_width(text);
                }
                if conflict {
                    ui.rect(x - 6.0, y + 1.0, 3.0, h - 1.0, YELLOW);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mod_key(id: &str, code: KeyCode) -> ModKey {
        ModKey {
            name: format!("m:{id}"),
            mod_id: "m".into(),
            mod_name: "M".into(),
            id: id.into(),
            label: id.into(),
            default: Input::Key(code),
            pad: None,
        }
    }

    /// The letters `sdk/rust/src/key.rs` calls free are: the debug keys on
    /// some of them work only with F3 held, and take that press.
    #[test]
    fn a_mods_key_clashes_with_what_it_is_pressed_with_and_not_with_debug_keys() {
        use KeyCode::*;
        let mut keys = Bindings::default();
        let free = [KeyB, KeyI, KeyJ, KeyK, KeyN, KeyO, KeyU, KeyY, KeyZ];
        let list: Vec<ModKey> = free.iter().map(|&code| mod_key(&format!("{code:?}"), code)).collect();
        let binds = KeyBinds::default();
        binds.mods.set(list.into()).unwrap();
        for (i, code) in free.into_iter().enumerate() {
            assert!(binds.conflicts(&keys, Row::Mod(i)).is_empty(), "{code:?}");
        }
        for a in [Action::ShowHitboxes, Action::CopyData, Action::CycleSpectator] {
            assert!(a.with_modifier());
            assert!(binds.conflicts(&keys, Row::Action(a)).is_empty(), "{}", a.label());
        }
        // A key both are pressed with is still marked on both, defaults or not.
        keys.set(Action::Advancements, Input::Key(KeyB));
        assert_eq!(binds.conflicts(&keys, Row::Mod(0)), ["Advancements"]);
        assert_eq!(binds.conflicts(&keys, Row::Action(Action::Advancements)), ["Show Hitboxes", "KeyB"]);
    }
}
