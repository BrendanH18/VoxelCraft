//! Select a Preset (`PresetFlatWorldScreen`), from Superflat Customization:
//! Java's flat presets with their icons, and a box with the layers and the
//! biome as text, to share or to paste someone else's.
//!
//! A preset fills the box, and Use Preset reads whatever is in it. The text
//! has no lakes, features or structures: those are the ones of the preset
//! chosen last, or else of the settings being edited.
//!
//! Difference from Java: settings this version can't generate a world of are
//! refused here, with the reason, instead of making a world of something else.

use std::cell::RefCell;
use std::rc::Rc;

use super::flat::{ROW_H, ROW_W, draw_item, list_rect};
use super::tr;
use crate::app::gui::{BUTTON_H, GREY, Look, Notice, Rect, Screen, Size, Step, TextField, Widget, fit, style};
use crate::app::title::TitleHost;
use crate::render::ui::Ui;
use crate::world::world_type::flat::presets;
use crate::world::world_type::{FlatPreset, FlatSettings, WorldKind, WorldOptions};

/// `EditBox.setMaxLength`.
const TEXT_MAX: usize = 1230;
/// The list's top, and what is left under it.
const TOP: f32 = 80.0;
const FOOTER: f32 = 37.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    Text,
    Preset(usize),
    Use,
    Cancel,
}

pub(in crate::app) struct Presets {
    /// Superflat Customization's.
    settings: Rc<RefCell<FlatSettings>>,
    text: TextField,
    /// Where what the text doesn't say comes from.
    base: FlatSettings,
    chosen: Option<usize>,
}

/// `flat_world_preset.minecraft.*`.
fn name(preset: &FlatPreset) -> String {
    let english = match preset.id {
        "classic_flat" => "Classic Flat",
        "tunnelers_dream" => "Tunnelers' Dream",
        "water_world" => "Water World",
        "overworld" => "Overworld",
        "snowy_kingdom" => "Snowy Kingdom",
        "bottomless_pit" => "Bottomless Pit",
        "desert" => "Desert",
        "redstone_ready" => "Redstone Ready",
        "the_void" => "The Void",
        id => id,
    };
    tr(&format!("flat_world_preset.minecraft.{}", preset.id), english)
}

impl Presets {
    pub fn new(settings: Rc<RefCell<FlatSettings>>) -> Self {
        let base = settings.borrow().clone();
        let mut out = Self { text: TextField::new(TEXT_MAX), settings, base, chosen: None };
        out.show_text();
        out
    }

    /// `PresetsList.Entry.select`.
    fn choose(&mut self, i: usize) {
        let Some(preset) = presets().get(i) else { return };
        self.chosen = Some(i);
        self.base = preset.settings.clone();
        self.show_text();
    }

    /// The settings as text, from its beginning.
    fn show_text(&mut self) {
        self.text.set(&self.base.to_text());
        self.text.move_to_start();
    }
}

impl<H: TitleHost> Screen<H> for Presets {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        tr("createWorld.customize.presets.title", "Select a Preset")
    }

    fn widgets(&self, _: &H, (sw, sh): Size) -> Vec<Widget<Id>> {
        let [x, top, ..] = list_rect(sw, TOP, 0.0);
        let cx = (sw / 2.0).floor();
        let mut out = vec![Widget::field(Id::Text, [50.0, 40.0, sw - 100.0, BUTTON_H])];
        out.extend(
            (0..presets().len())
                .map(|i| Widget::custom(Id::Preset(i), [x, top + i as f32 * ROW_H, ROW_W, ROW_H]).scrolling()),
        );
        let y = sh - 28.0;
        let label = tr("createWorld.customize.presets.select", "Use Preset");
        out.push(Widget::button(Id::Use, [cx - 155.0, y, 150.0, BUTTON_H], label));
        out.push(Widget::button(Id::Cancel, [cx + 5.0, y, 150.0, BUTTON_H], tr("gui.cancel", "Cancel")));
        out
    }

    fn activate(&mut self, _: &mut H, id: Id) -> Step<H> {
        match id {
            Id::Text => {}
            Id::Preset(i) => self.choose(i),
            Id::Use => {
                let settings = self.base.with_text(self.text.text());
                if let Err(e) = WorldOptions::new(WorldKind::Flat(settings.clone())).check() {
                    return Step::push(Notice::new(
                        "This preset can't be used",
                        vec![format!("This world can't be created: {e}.")],
                    ));
                }
                *self.settings.borrow_mut() = settings;
                return Step::Pop;
            }
            Id::Cancel => return Step::Pop,
        }
        Step::Stay
    }

    fn field(&mut self, id: Id) -> Option<&mut TextField> {
        (id == Id::Text).then_some(&mut self.text)
    }

    fn field_ref(&self, id: Id) -> Option<&TextField> {
        (id == Id::Text).then_some(&self.text)
    }

    fn list(&self, _: &H, (sw, sh): Size) -> Option<Rect> {
        Some(list_rect(sw, TOP, sh - TOP - FOOTER))
    }

    fn entry_row(&self, from_below: bool) -> Option<Id> {
        let end = if from_below { presets().len() - 1 } else { 0 };
        Some(Id::Preset(self.chosen.unwrap_or(end)))
    }

    fn scroll_step(&self) -> f32 {
        ROW_H / 2.0
    }

    fn title_y(&self, _: Size, _: f32) -> f32 {
        8.0
    }

    fn draw(&self, _: &H, ui: &mut Ui, (sw, _): Size, _: f32) {
        let share =
            tr("createWorld.customize.presets.share", "Want to share your preset with someone? Use the box below!");
        let list = tr("createWorld.customize.presets.list", "Alternatively, here are some we made earlier!");
        for (y, text) in [(30.0, share), (68.0, list)] {
            // Over the box's left edge, or in the middle of a window too
            // narrow for that.
            let text = fit(&text, sw - 4.0);
            let x = ((sw - Ui::text_width(&text)) / 2.0).floor().min(51.0);
            ui.text(x, y, &text, GREY);
        }
    }

    fn draw_custom(&self, _: &H, ui: &mut Ui, id: Id, rect: Rect, look: Look) {
        let Id::Preset(i) = id else { return };
        let Some(preset) = presets().get(i) else { return };
        style::row(ui, rect, self.chosen == Some(i), look.hovered, look.focused);
        // The Void's barrier is no item of the game yet: its slot stays empty.
        let icon = voxelcraft::java_registry::item(preset.icon, "");
        draw_item(ui, rect, icon, &name(preset), ROW_W);
    }
}
