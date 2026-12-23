//! Superflat Customization (`CreateFlatWorldScreen`), which Customize opens
//! for a Superflat world: its layers from the top down, Remove Layer and
//! Presets ([`super::presets`]). Done gives the settings to the world being
//! created and Cancel drops the changes.
//!
//! Difference from Java: its Remove Layer takes the layer out of the world's
//! own settings at once, so Cancel doesn't bring it back.

use std::cell::RefCell;
use std::rc::Rc;

use voxelcraft::commands::text::format as fill_in;
use voxelcraft::resource_pack::lang;

use super::presets::Presets;
use super::tr;
use crate::app::gui::{BUTTON_H, HEADER, Look, Rect, Screen, Size, Step, Widget, fit, style};
use crate::app::hud::draw_stack;
use crate::app::title::TitleHost;
use crate::inventory::Stack;
use crate::item::{Dial, Item};
use crate::render::ui::{Ui, WHITE};
use crate::world::block::Block;
use crate::world::world_type::{FlatSettings, Layer, WorldKind, WorldOptions};

/// The footer's two rows of buttons.
const FOOTER: f32 = 64.0;
/// The columns' headings, over the list.
const COLUMNS: f32 = 14.0;
/// `getRowWidth` and the height of a row.
pub(super) const ROW_W: f32 = 220.0;
pub(super) const ROW_H: f32 = 24.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    /// A layer, counted from the top.
    Layer(usize),
    Remove,
    Presets,
    Done,
    Cancel,
}

pub(in crate::app) struct FlatLand {
    /// The world being created.
    world: Rc<RefCell<WorldOptions>>,
    /// Shared with Select a Preset.
    settings: Rc<RefCell<FlatSettings>>,
    selected: Option<usize>,
}

/// The rows' place in a list `[top, height]` high, with the room beside them
/// for the scroll bar.
pub(super) fn list_rect(sw: f32, top: f32, height: f32) -> Rect {
    [((sw - ROW_W) / 2.0).floor(), top, ROW_W + 14.0, height.max(ROW_H)]
}

/// An item's icon in a slot and its name after it, in a row of [`ROW_H`]
/// with `room` for both.
pub(super) fn draw_item(ui: &mut Ui, [x, y, ..]: Rect, item: Option<Item>, name: &str, room: f32) {
    style::slot(ui, x + 3.0, y + 3.0);
    if let Some(item) = item {
        draw_stack(ui, x + 3.0, y + 3.0, Stack::new(item, 1), false, Dial::default());
    }
    ui.text(x + 27.0, y + 8.0, &fit(name, room - 30.0), WHITE);
}

/// `getDisplayItem`: what a layer is shown as. Water and lava are no items,
/// so their buckets are; air is nothing.
fn shown(block: Block) -> Option<Item> {
    match block {
        Block::AIR => None,
        Block::WATER => Some(Item::WATER_BUCKET),
        Block::LAVA => Some(Item::LAVA_BUCKET),
        b => Some(voxelcraft::session::interact::picked_item(b)),
    }
}

/// The name of what a layer is shown as.
fn name(block: Block) -> String {
    let Some(item) = shown(block) else { return tr("block.minecraft.air", "Air") };
    let stack = Stack::new(item, 1);
    let named = lang::item_key(item).and_then(|key| {
        let (section, id) = key.split_once(".minecraft.")?;
        let english = voxelcraft::java_registry::registry_names()[format!("{section}s")][id].as_str()?;
        Some(tr(key, english))
    });
    named.unwrap_or_else(|| lang::stack_title(&stack, stack.display_name().to_owned()))
}

/// `createWorld.customize.flat.layer*`. A single layer is the top one.
fn height(layer: Layer, k: usize, layers: usize) -> String {
    let template = match k {
        0 => tr("createWorld.customize.flat.layer.top", "Top - %s"),
        k if k + 1 == layers => tr("createWorld.customize.flat.layer.bottom", "Bottom - %s"),
        _ => tr("createWorld.customize.flat.layer", "%s"),
    };
    fill_in(&template, &[layer.height.to_string()])
}

impl FlatLand {
    pub fn new(world: Rc<RefCell<WorldOptions>>, settings: FlatSettings) -> Self {
        Self { world, settings: Rc::new(RefCell::new(settings)), selected: None }
    }

    pub fn presets(&self) -> Presets {
        Presets::new(Rc::clone(&self.settings))
    }

    /// The layer `k` from the top, and how many there are.
    fn layer(&self, k: usize) -> Option<(Layer, usize)> {
        let settings = self.settings.borrow();
        Some((*settings.layers.iter().rev().nth(k)?, settings.layers.len()))
    }

    /// `resetRows`: a preset with fewer layers can leave none selected.
    fn selected(&self) -> Option<usize> {
        self.selected.filter(|&k| k < self.settings.borrow().layers.len())
    }

    /// `deleteLayer`: the one under it is selected next, or else the last.
    fn remove(&mut self) {
        let Some(k) = self.selected() else { return };
        let layers = &mut self.settings.borrow_mut().layers;
        layers.remove(layers.len() - 1 - k);
        self.selected = layers.len().checked_sub(1).map(|last| k.min(last));
    }
}

impl<H: TitleHost> Screen<H> for FlatLand {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        tr("createWorld.customize.flat.title", "Superflat Customization")
    }

    fn widgets(&self, _: &H, size: Size) -> Vec<Widget<Id>> {
        let (sw, sh) = size;
        let [x, top, ..] = list_rect(sw, HEADER + COLUMNS, 0.0);
        let mut out: Vec<Widget<Id>> = (0..self.settings.borrow().layers.len())
            .map(|k| Widget::custom(Id::Layer(k), [x, top + k as f32 * ROW_H, ROW_W, ROW_H]).scrolling())
            .collect();
        let cx = (sw / 2.0).floor();
        let at = |column: f32, row: f32| {
            [cx - 154.0 + column * 158.0, sh - FOOTER + 10.0 + row * (BUTTON_H + 4.0), 150.0, BUTTON_H]
        };
        out.extend([
            Widget::button(Id::Remove, at(0.0, 0.0), tr("createWorld.customize.flat.removeLayer", "Remove Layer"))
                .enabled(self.selected().is_some()),
            Widget::button(Id::Presets, at(1.0, 0.0), tr("createWorld.customize.presets", "Presets")),
            Widget::button(Id::Done, at(0.0, 1.0), tr("gui.done", "Done")),
            Widget::button(Id::Cancel, at(1.0, 1.0), tr("gui.cancel", "Cancel")),
        ]);
        out
    }

    fn activate(&mut self, _: &mut H, id: Id) -> Step<H> {
        match id {
            Id::Layer(k) => self.selected = Some(k),
            Id::Remove => self.remove(),
            Id::Presets => return Step::push(self.presets()),
            Id::Done => {
                self.world.borrow_mut().kind = WorldKind::Flat(self.settings.borrow().clone());
                return Step::Pop;
            }
            Id::Cancel => return Step::Pop,
        }
        Step::Stay
    }

    fn focus(&mut self, _: &mut H, id: Id) {
        if let Id::Layer(k) = id {
            self.selected = Some(k);
        }
    }

    fn list(&self, _: &H, (sw, sh): Size) -> Option<Rect> {
        Some(list_rect(sw, HEADER + COLUMNS, sh - HEADER - COLUMNS - FOOTER))
    }

    fn entry_row(&self) -> Option<Id> {
        Some(Id::Layer(self.selected().unwrap_or(0)))
    }

    fn scroll_step(&self) -> f32 {
        ROW_H / 2.0
    }

    fn draw(&self, _: &H, ui: &mut Ui, (sw, _): Size, _: f32) {
        let [x, ..] = list_rect(sw, 0.0, 0.0);
        let dim = style::srgb(style::token::MENU_DIM);
        let right = tr("createWorld.customize.flat.height", "Height");
        ui.text(x + 3.0, HEADER, &tr("createWorld.customize.flat.tile", "Layer Material"), dim);
        ui.text((x + ROW_W - 5.0 - Ui::text_width(&right)).floor(), HEADER, &right, dim);
        ui.rect(x, HEADER + 11.0, ROW_W, 1.0, style::srgba(style::token::TEXT, 0.16));
    }

    fn draw_custom(&self, _: &H, ui: &mut Ui, id: Id, rect: Rect, look: Look) {
        let Id::Layer(k) = id else { return };
        let Some((layer, layers)) = self.layer(k) else { return };
        style::row(ui, rect, self.selected() == Some(k), look.hovered, look.focused);
        let height = height(layer, k, layers);
        let w = Ui::text_width(&height);
        ui.text((rect[0] + ROW_W - 5.0 - w).floor(), rect[1] + 8.0, &height, WHITE);
        draw_item(ui, rect, shown(layer.block), &name(layer.block), ROW_W - w - 10.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::world_type::flat::presets;

    /// `LayerEntry.extractContent` and `getDisplayItem`, with the names of
    /// Java 26.4.1's language file.
    #[test]
    fn layers_are_named_as_javas() {
        let rows = |text: &str| -> Vec<String> {
            let layers = FlatSettings::default().with_text(text).layers;
            let n = layers.len();
            let rows = layers.iter().rev().enumerate();
            rows.map(|(k, l)| format!("{} / {}", name(l.block), height(*l, k, n))).collect()
        };
        assert_eq!(
            rows(&FlatSettings::default().to_text()),
            ["Grass Block / Top - 1", "Dirt / 2", "Bedrock / Bottom - 1"]
        );
        assert_eq!(rows("lava,90*water"), ["Water Bucket / Top - 90", "Lava Bucket / Bottom - 1"]);
        assert_eq!(rows("air"), ["Air / Top - 1"], "one layer is the top");
        assert_eq!(rows("snow,snow_block"), ["Snow Block / Top - 1", "Snow / Bottom - 1"]);
        assert!(shown(Block::AIR).is_none());
        // Every layer and icon of the presets has something to show.
        for preset in presets() {
            for layer in &preset.settings.layers {
                assert_eq!(shown(layer.block).is_none(), layer.block == Block::AIR, "{layer}");
                assert!(name(layer.block).starts_with(char::is_uppercase), "{layer}");
            }
        }
    }
}
