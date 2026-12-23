//! Superflat Customization (`CreateFlatWorldScreen`), which Customize opens
//! for a Superflat world: its layers from the top down, Remove Layer and
//! Presets ([`super::presets`]). Done gives the settings to the world being
//! created and Cancel drops the changes.
//!
//! Difference from Java: its Remove Layer takes the layer out of the world's
//! own settings at once, so Cancel doesn't bring it back.

use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;

use voxelcraft::commands::text::format as fill_in;
use voxelcraft::java_registry;
use voxelcraft::resource_pack::lang;

use super::presets::Presets;
use super::tr;
use crate::app::gui::{BUTTON_H, HEADER, Look, Rect, Screen, Size, Step, Widget, fit, style};
use crate::app::hud::draw_stack;
use crate::app::title::TitleHost;
use crate::inventory::Stack;
use crate::item::{Dial, Item};
use crate::render::ui::{Ui, WHITE};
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

/// `Block.asItem`: Java's id of the item one of its blocks is, `None` for a
/// block that is no item. Water and lava aren't either, but the screen shows
/// their buckets (`getDisplayItem`).
fn item_id(block: &str) -> Option<Cow<'_, str>> {
    Some(Cow::Borrowed(match block {
        "water" => "water_bucket",
        "lava" => "lava_bucket",
        "powder_snow" => "powder_snow_bucket",
        "water_cauldron" | "lava_cauldron" | "powder_snow_cauldron" => "cauldron",
        "redstone_wire" => "redstone",
        "tripwire" => "string",
        "wheat" => "wheat_seeds",
        "carrots" => "carrot",
        "potatoes" => "potato",
        "beetroots" => "beetroot_seeds",
        "pumpkin_stem" => "pumpkin_seeds",
        "melon_stem" => "melon_seeds",
        "torchflower_crop" => "torchflower_seeds",
        "pitcher_crop" => "pitcher_pod",
        "cocoa" => "cocoa_beans",
        "sweet_berry_bush" => "sweet_berries",
        "cave_vines" => "glow_berries",
        "big_dripleaf_stem" => "big_dripleaf",
        "air"
        | "cave_air"
        | "void_air"
        | "fire"
        | "soul_fire"
        | "nether_portal"
        | "end_portal"
        | "end_gateway"
        | "piston_head"
        | "moving_piston"
        | "bubble_column"
        | "frosted_ice"
        | "tall_seagrass"
        | "kelp_plant"
        | "cave_vines_plant"
        | "weeping_vines_plant"
        | "twisting_vines_plant"
        | "bamboo_sapling"
        | "attached_pumpkin_stem"
        | "attached_melon_stem" => return None,
        b if b.starts_with("potted_") || b.ends_with("candle_cake") => return None,
        // On a wall: the item of the one on the floor.
        b if b.contains("wall_") => return Some(Cow::Owned(b.replacen("wall_", "", 1))),
        b => b,
    }))
}

/// `getDisplayItem` with its name (`getHoverName`): what a layer is shown as.
/// A block that is no item has an empty slot and is called Air.
fn shown(layer: Layer) -> (Option<Item>, String) {
    let id = layer.id();
    let Some(id) = id.strip_prefix("minecraft:") else {
        // A mod's.
        let stack = Stack::new(voxelcraft::session::interact::picked_item(layer.block), 1);
        return (Some(stack.item), lang::stack_title(&stack, stack.display_name().to_owned()));
    };
    let Some(id) = item_id(id) else { return (None, tr("block.minecraft.air", "Air")) };
    let names = java_registry::registry_names();
    let english = names["items"][&*id].as_str().unwrap_or(&id);
    let kind = if names["blocks"].get(&*id).is_some() { "block" } else { "item" };
    (java_registry::item(&id, english), tr(&format!("{kind}.minecraft.{id}"), english))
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

    /// A layer that went with the last preset isn't selected again when
    /// another brings one to its place.
    fn tick(&mut self, _: &mut H) -> Step<H> {
        self.selected = self.selected();
        Step::Stay
    }

    fn list(&self, _: &H, (sw, sh): Size) -> Option<Rect> {
        Some(list_rect(sw, HEADER + COLUMNS, sh - HEADER - COLUMNS - FOOTER))
    }

    fn entry_row(&self, from_below: bool) -> Option<Id> {
        let end = if from_below { self.settings.borrow().layers.len().saturating_sub(1) } else { 0 };
        Some(Id::Layer(self.selected().unwrap_or(end)))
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
        let (item, name) = shown(layer);
        draw_item(ui, rect, item, &name, ROW_W - w - 10.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::Block;
    use crate::world::world_type::flat::presets;

    /// `LayerEntry.extractContent` and `getDisplayItem`, with the names of
    /// Java 26.4.1's language file.
    #[test]
    fn layers_are_named_as_javas() {
        let rows = |text: &str| -> Vec<String> {
            let layers = FlatSettings::default().with_text(text).layers;
            let n = layers.len();
            let rows = layers.iter().rev().enumerate();
            rows.map(|(k, l)| format!("{} / {}", shown(*l).1, height(*l, k, n))).collect()
        };
        assert_eq!(
            rows(&FlatSettings::default().to_text()),
            ["Grass Block / Top - 1", "Dirt / 2", "Bedrock / Bottom - 1"]
        );
        assert_eq!(rows("lava,90*water"), ["Water Bucket / Top - 90", "Lava Bucket / Bottom - 1"]);
        assert_eq!(rows("air"), ["Air / Top - 1"], "one layer is the top");
        assert_eq!(rows("snow,snow_block"), ["Snow Block / Top - 1", "Snow / Bottom - 1"]);
        // Every layer of the presets but air has something to show.
        for preset in presets() {
            for layer in &preset.settings.layers {
                assert_eq!(shown(*layer).0.is_none(), layer.block == Block::AIR, "{layer}");
            }
        }
    }

    /// `Block.asItem` of every block a text can name, as Java 26.4.1 answered
    /// it (`block_items.json` has the blocks whose item isn't their own id).
    #[test]
    fn every_block_is_shown_as_javas_item() {
        let others: serde_json::Value = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/java/26.4.1/block_items.json"
        )))
        .unwrap();
        let names = java_registry::registry_names();
        let (mut seen, mut without) = (0, Vec::new());
        for id in names["blocks"].as_object().unwrap().keys() {
            let settings = FlatSettings::default().with_text(&format!("7*{id}"));
            // Blocks the game doesn't have give the default layers.
            let [layer @ Layer { height: 7, .. }] = settings.layers[..] else { continue };
            seen += 1;
            let item = others["items"].get(id).map_or(id.as_str(), |i| i.as_str().unwrap());
            let (icon, name) = shown(layer);
            match id.as_str() {
                "water" => assert_eq!((icon, name.as_str()), (Some(Item::WATER_BUCKET), "Water Bucket")),
                "lava" => assert_eq!((icon, name.as_str()), (Some(Item::LAVA_BUCKET), "Lava Bucket")),
                _ if item == "air" => assert_eq!((icon, name.as_str()), (None, "Air"), "{id}"),
                _ => {
                    assert_eq!(name, names["items"][item].as_str().unwrap(), "{id}");
                    if icon.is_none() {
                        without.push(id);
                    }
                }
            }
        }
        assert!(seen > 1290, "{seen}");
        assert!(without.is_empty(), "no icon: {without:?}");
    }
}
