//! v0.15 Track B screens: the stonecutter (`StonecutterMenu`), loom
//! (`LoomMenu`) and cartography table (`CartographyTableMenu`). Their
//! inputs are the player's `work` slots; the chosen recipe or pattern is
//! `work_choice`. Every input path (desktop, controller seat, LAN peer)
//! goes through the shared [`Screen`] transactions here.

use glam::IVec3;

use crate::inventory::{HOTBAR_SLOTS, SLOTS, Stack, move_into};
use crate::item::Item;
use crate::render::ui::Ui;
use crate::world::World;
use crate::world::block::Block;
use voxelcraft::content::banner_patterns as bp;
use voxelcraft::crafting::stonecutting;
use voxelcraft::env_cues::Cue;
use voxelcraft::inventory::components::BannerPattern;
use voxelcraft::session::PlayerSession;

use super::gui::style;
use super::hud::SlotRef;
use super::screen::Screen;
use super::{Container, Game};

/// v1.0 R17: the stonecutter's recipe and the loom's pattern buttons, in
/// the colours of Java 26.3's sprites (`container/stonecutter/recipe*`,
/// `container/loom/pattern*`): a light top and left edge, a fill and a dark
/// bottom and right edge, the two odd corners in the fill; selected ones
/// sunk (dark edge first).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ListButton {
    Normal,
    Highlighted,
    Selected,
}

impl ListButton {
    pub fn of(selected: bool, hovered: bool) -> Self {
        if selected {
            Self::Selected
        } else if hovered {
            Self::Highlighted
        } else {
            Self::Normal
        }
    }

    /// The top-left edge, the fill and the bottom-right edge.
    pub fn colours(self) -> [u32; 3] {
        match self {
            Self::Normal => [0xE0CA9F, 0xA09172, 0x544C3B],
            Self::Highlighted => [0xFAB9EF, 0xB688AE, 0x654C61],
            Self::Selected => [0x211D17, 0x51493A, 0x6B614C],
        }
    }

    pub fn draw(self, ui: &mut Ui, x: f32, y: f32, w: f32, h: f32) {
        let [light, fill, dark] = self.colours().map(style::srgb);
        ui.rect(x, y, w, h, fill);
        ui.rect(x, y, w - 1.0, 1.0, light);
        ui.rect(x, y + 1.0, 1.0, h - 2.0, light);
        ui.rect(x + 1.0, y + h - 1.0, w - 1.0, 1.0, dark);
        ui.rect(x + w - 1.0, y + 1.0, 1.0, h - 2.0, dark);
    }
}

/// Java's 12 x 15 list scroller, grooved, or flat and darker when disabled.
pub(super) fn scroller(ui: &mut Ui, x: f32, y: f32, active: bool) {
    let (light, fill, groove, dark) =
        if active { (0xFFFFFF, 0xC6C6C6, 0x8B8B8B, 0x555555) } else { (0xFFFFFF, 0x8B8B8B, 0x555555, 0x555555) };
    ui.rect(x, y, 11.0, 1.0, style::srgb(light));
    ui.rect(x + 11.0, y, 1.0, 1.0, style::srgb(0x8B8B8B));
    ui.rect(x, y + 1.0, 1.0, 13.0, style::srgb(light));
    ui.rect(x + 1.0, y + 1.0, 10.0, 13.0, style::srgb(fill));
    for row in (2..13).step_by(2) {
        ui.rect(x + 2.0, y + row as f32, 8.0, 1.0, style::srgb(groove));
    }
    ui.rect(x + 11.0, y + 1.0, 1.0, 14.0, style::srgb(dark));
    ui.rect(x, y + 14.0, 1.0, 1.0, style::srgb(0x8B8B8B));
    ui.rect(x + 1.0, y + 14.0, 10.0, 1.0, style::srgb(dark));
}

/// Visible recipe buttons: 4 × 3 on the stonecutter, 4 × 4 on the loom.
pub(super) const COLS: usize = 4;
pub(super) const CUT_ROWS: usize = 3;
pub(super) const LOOM_ROWS: usize = 4;

pub(super) fn is_workstation(c: Container) -> bool {
    matches!(c, Container::Stonecutter(_) | Container::Loom(_) | Container::Cartography(_) | Container::Beacon(_))
}

/// The work slot a workstation input slot uses.
pub(super) fn work_index(slot: SlotRef) -> Option<usize> {
    Some(match slot {
        SlotRef::CutInput | SlotRef::LoomBanner | SlotRef::MapInput | SlotRef::BeaconPayment => 0,
        SlotRef::LoomDye | SlotRef::MapExtra => 1,
        SlotRef::LoomPattern => 2,
        _ => return None,
    })
}

pub(super) fn is_workstation_slot(slot: SlotRef) -> bool {
    work_index(slot).is_some()
        || matches!(
            slot,
            SlotRef::CutResult
                | SlotRef::CutRecipe(_)
                | SlotRef::LoomResult
                | SlotRef::LoomChoice(_)
                | SlotRef::MapResult
                | SlotRef::BeaconPower(_)
                | SlotRef::BeaconDone
                | SlotRef::BeaconCancel
        )
}

// ---- Shared state -----------------------------------------------------------

/// The stonecutter's recipe list for its input (`getVisibleRecipes`).
pub(super) fn cut_list(session: &PlayerSession) -> voxelcraft::datapack::active::View<[(Item, u8)]> {
    session.work[0].map_or(voxelcraft::datapack::active::View::Builtin(&[]), |s| stonecutting::menu(s.item))
}

/// `selectedRecipeIndex`, valid for the current input.
pub(super) fn cut_selected(session: &PlayerSession) -> Option<usize> {
    let input = session.work[0].map(|s| s.item);
    (session.work_input == input)
        .then_some(session.work_choice?)
        .map(usize::from)
        .filter(|&i| i < cut_list(session).len())
}

pub(super) fn cut_result(session: &PlayerSession) -> Option<Stack> {
    let &(item, count) = cut_list(session).get(cut_selected(session)?)?;
    Some(Stack::new(item, count))
}

fn pattern_index(p: BannerPattern) -> u16 {
    BannerPattern::all().position(|q| q == p).unwrap_or(0) as u16
}

fn pattern_at(i: u16) -> Option<BannerPattern> {
    BannerPattern::all().nth(i as usize)
}

/// The loom's pattern list, the selected entry and the result.
pub(super) fn loom_view(session: &PlayerSession) -> (Vec<BannerPattern>, Option<usize>, Option<Stack>) {
    let [banner, dye, pattern] = session.work;
    let (Some(banner), Some(dye)) = (banner, dye) else { return (Vec::new(), None, None) };
    let list = bp::selectable(pattern);
    let selected = if list.len() == 1 {
        Some(0)
    } else {
        session.work_choice.and_then(pattern_at).and_then(|c| list.iter().position(|&p| p == c))
    };
    let full = bp::patterns(&banner).layers.len() >= bp::MAX_LAYERS;
    let result = selected.filter(|_| !full).and_then(|i| bp::loom_result(banner, dye, list[i]));
    (list, selected.filter(|_| !full), result)
}

/// R15c (AUT-04c): `LoomScreen`'s tooltip over choice `i`: the pattern's
/// name in the dye slot's colour (`DataComponents.DYE`, white without one).
pub(super) fn loom_choice_tooltip(session: &PlayerSession, i: usize) -> Option<String> {
    let (list, _, _) = loom_view(session);
    let dye = session.work[1].and_then(|d| bp::loom_dye(d.item)).unwrap_or(crate::color::DyeColor::White);
    list.get(i).map(|&p| bp::layer_title(p, dye))
}

pub(super) fn cartography_result(session: &PlayerSession, world: &World) -> Option<Stack> {
    world.maps.cartography_result(session.work[0], session.work[1])
}

/// `slotsChanged`: the stonecutter forgets its recipe when the input item
/// changes; the loom keeps its pattern only while it's still offered (and
/// takes the only one when one is offered).
pub(super) fn sync_work_menu(container: Container, session: &mut PlayerSession) {
    match container {
        Container::Stonecutter(_) => {
            let input = session.work[0].map(|s| s.item);
            if session.work_input != input {
                session.work_input = input;
                session.work_choice = None;
            }
        }
        Container::Loom(_) => {
            let (list, selected, _) = loom_view(session);
            session.work_choice = selected.map(|i| pattern_index(list[i]));
            let full = session.work[0].is_some_and(|b| bp::patterns(&b).layers.len() >= bp::MAX_LAYERS);
            if full {
                session.work_choice = None;
            }
        }
        _ => {}
    }
}

/// v1.0 R17b: the cartography table's arrow from the inputs toward the
/// preview: a 3-pixel shaft and a head narrowing to a point, 22 x 15.
fn map_arrow(ui: &mut Ui, x: f32, y: f32, colour: crate::render::ui::Color) {
    ui.rect(x, y + 6.0, 14.0, 3.0, colour);
    for i in 0..8 {
        let half = 7.0 - i as f32;
        ui.rect(x + 14.0 + i as f32, y + 7.5 - half, 1.0, 2.0 * half, colour);
    }
}

/// `cartography_table/error` (28 x 21) over the arrow: the panel grey, the
/// arrow, and a red cross over it.
/// R15c (AUT-04c): `container/loom/error`, 26 × 26 over the result slot: a
/// red cross on the slot's recess (original drawing in the sprite's
/// colours).
fn loom_error(ui: &mut Ui, x: f32, y: f32) {
    let (edge, middle) = (style::srgb(0x962300), style::srgb(0xBA370F));
    for i in 0..18 {
        let (a, b) = (x + 4.0 + i as f32, y + 4.0 + i as f32);
        let back = y + 21.0 - i as f32;
        for (cx, cy) in [(a, b), (a, back)] {
            ui.rect(cx, cy, 2.0, 1.0, edge);
            ui.rect(cx + 1.0, cy, 1.0, 1.0, middle);
        }
    }
}

fn map_error(ui: &mut Ui, x: f32, y: f32) {
    ui.rect(x, y, 28.0, 21.0, style::srgb(style::token::PANEL));
    map_arrow(ui, x + 2.0, y + 3.0, style::srgb(style::token::SLOT));
    let (edge, middle) = (style::srgb(0x962300), style::srgb(0xBA370F));
    for i in 0..14 {
        let (a, b) = (x + 6.0 + i as f32, y + 3.0 + i as f32);
        let back = y + 16.0 - i as f32;
        for (cx, cy) in [(a, b), (a, back)] {
            ui.rect(cx, cy, 2.0, 1.0, edge);
            ui.rect(cx + 1.0, cy, 1.0, 1.0, middle);
        }
    }
}

/// A sheet of map paper `w` wide and 66 tall (`cartography_table/map`,
/// `scaled_map` and `duplicated_map`): a dark edge, a brown rim and the
/// paper; `scaled` marks the smaller map's square with a dotted line.
fn map_sheet(ui: &mut Ui, x: f32, y: f32, w: f32, scaled: bool) {
    let h = if w < 66.0 { 61.0 } else { 66.0 };
    ui.rect(x, y, w, h, style::srgb(0x373737));
    ui.rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, style::srgb(0x99876C));
    ui.rect(x + 2.0, y + 2.0, w - 4.0, h - 4.0, style::srgb(0xD6BE96));
    if scaled {
        let ink = style::srgb(0x000000);
        let mut t = 4.0;
        while t < 62.0 {
            ui.rect(x + t, y + 4.0, 2.0, 1.0, ink);
            ui.rect(x + t, y + 61.0, 2.0, 1.0, ink);
            ui.rect(x + 4.0, y + t, 1.0, 2.0, ink);
            ui.rect(x + 61.0, y + t, 1.0, 2.0, ink);
            t += 3.0;
        }
    }
}

/// `cartography_table/locked` (10 x 14): a padlock.
fn map_padlock(ui: &mut Ui, x: f32, y: f32) {
    let (dark, body, light) = (style::srgb(0x2A2A2A), style::srgb(0xA0A0A0), style::srgb(0xD6D6D6));
    ui.rect(x + 2.0, y, 6.0, 1.0, dark);
    ui.rect(x + 1.0, y + 1.0, 1.0, 5.0, dark);
    ui.rect(x + 8.0, y + 1.0, 1.0, 5.0, dark);
    ui.rect(x + 2.0, y + 1.0, 6.0, 1.0, light);
    ui.rect(x, y + 6.0, 10.0, 8.0, dark);
    ui.rect(x + 1.0, y + 7.0, 8.0, 6.0, body);
    ui.rect(x + 1.0, y + 7.0, 8.0, 1.0, light);
    ui.rect(x + 4.0, y + 9.0, 2.0, 3.0, style::srgb(0x454545));
}

/// The map's 128 x 128 colours drawn `k` UI pixels per map pixel with its
/// top left at (x, y), as `MapRenderer` draws the map (nearest texels):
/// map pixels are taken in blocks no smaller than a screen pixel, and runs
/// of one colour along a row become one quad.
fn draw_map(ui: &mut Ui, data: Option<&voxelcraft::world::maps::MapData>, x: f32, y: f32, k: f32) {
    let Some(data) = data else { return };
    let step = (1.0 / (k * ui.scale)).ceil().max(1.0) as usize;
    let cell = k * step as f32;
    for (row, my) in (0..128).step_by(step).enumerate() {
        let mut col = 0;
        let cols: Vec<u8> = (0..128).step_by(step).map(|mx| data.colors[my * 128 + mx]).collect();
        while col < cols.len() {
            let c = cols[col];
            let start = col;
            while col < cols.len() && cols[col] == c {
                col += 1;
            }
            let [r, g, b, a] = voxelcraft::world::maps::rgba(c);
            if a > 0 {
                let colour = [r, g, b].map(|v| f32::from(v) / 255.0);
                ui.rect(
                    x + start as f32 * cell,
                    y + row as f32 * cell,
                    (col - start) as f32 * cell,
                    cell,
                    [colour[0], colour[1], colour[2], 1.0],
                );
            }
        }
    }
}

/// v1.0 R17c: the map's markers over [`draw_map`]'s pixels, as
/// `MapRenderer.render` places them: each 8 map pixels across at its
/// half-pixel spot (`MapData::decoration_view`), turned by its sixteenths.
/// The glyphs are original, in Java's colours: a white arrow for a player
/// (a dot when off the map), a green one for an item frame, a red cross
/// for a treasure or target, and the structure icons the held map uses.
fn draw_markers(ui: &mut Ui, data: Option<&voxelcraft::world::maps::MapData>, x: f32, y: f32, k: f32) {
    let Some(data) = data else { return };
    for d in &data.decorations {
        let Some((mx, my, rotation, outside)) = data.decoration_view(d) else { continue };
        let (cx, cy) = (x + mx * k, y + my * k);
        let angle = (rotation as f32 * 22.5).to_radians();
        // A point `(dx, dy)` map pixels from the marker's centre, turned.
        let p = |dx: f32, dy: f32| {
            let (s, c) = angle.sin_cos();
            [cx + (dx * c - dy * s) * k, cy + (dx * s + dy * c) * k]
        };
        let solid = |ui: &mut Ui, pts: [[f32; 2]; 4], colour: u32| {
            ui.quad(pts, [[0.0; 2]; 4], crate::render::ui::SOLID, style::srgb(colour));
        };
        if outside {
            solid(ui, [p(-1.5, -1.5), p(1.5, -1.5), p(1.5, 1.5), p(-1.5, 1.5)], 0xFFFFFF);
            continue;
        }
        match d.kind.as_str() {
            // Java's player marker points along its rotation (south at 0).
            "player" => {
                solid(ui, [p(0.0, 4.5), p(3.5, -3.5), p(0.0, -1.5), p(-3.5, -3.5)], 0x202020);
                solid(ui, [p(0.0, 3.0), p(2.5, -2.5), p(0.0, -1.0), p(-2.5, -2.5)], 0xFFFFFF);
            }
            "frame" => {
                solid(ui, [p(0.0, 4.5), p(3.5, -3.5), p(0.0, -1.5), p(-3.5, -3.5)], 0x0F3A0F);
                solid(ui, [p(0.0, 3.0), p(2.5, -2.5), p(0.0, -1.0), p(-2.5, -2.5)], 0x3FBF3F);
            }
            // R15c (AUT-04c): a banner's marker, upright (Java turns every
            // one 180°): a dark crossbar over a cloth in the banner's dye
            // (original glyph).
            kind if voxelcraft::world::maps::banner_decoration_colour(kind).is_some() => {
                let colour = voxelcraft::world::maps::banner_decoration_colour(kind).unwrap_or(0);
                let [r, g, b] = crate::color::DyeColor::ALL[colour as usize].rgb();
                let cloth = u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b);
                let rect = |ui: &mut Ui, x0: f32, y0: f32, x1: f32, y1: f32, c: u32| {
                    ui.rect(cx + x0 * k, cy + y0 * k, (x1 - x0) * k, (y1 - y0) * k, style::srgb(c));
                };
                rect(ui, -3.5, -4.5, 3.5, 4.5, 0x202020);
                rect(ui, -2.5, -2.5, 2.5, 3.5, cloth);
            }
            kind if kind.contains("treasure") || kind == "target_x" || kind == "red_x" => {
                for (a, b) in [((-3.0, -3.0), (3.0, 3.0)), ((3.0, -3.0), (-3.0, 3.0))] {
                    let n = 0.9;
                    let pts = |(ax, ay): (f32, f32), (bx, by): (f32, f32)| {
                        let (ux, uy) = ((by - ay) * n / 8.5, -(bx - ax) * n / 8.5);
                        [p(ax + ux, ay + uy), p(bx + ux, by + uy), p(bx - ux, by - uy), p(ax - ux, ay - uy)]
                    };
                    solid(ui, pts(a, b), 0xBF1F1F);
                }
            }
            kind => {
                let layer =
                    voxelcraft::world::explorer_maps::decoration_layer(kind).unwrap_or(if kind.contains("monument") {
                        2956
                    } else if kind.contains("jungle") {
                        2957
                    } else if kind.contains("swamp") {
                        2958
                    } else {
                        2959
                    });
                ui.quad(
                    [p(-4.0, -4.0), p(4.0, -4.0), p(4.0, 4.0), p(-4.0, 4.0)],
                    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
                    f32::from(layer),
                    [1.0; 4],
                );
            }
        }
    }
    // v1.1 Track 1 (AUT-04c): the markers' names over every marker
    // (`MapRenderer.render` submits them in a later order), white on Java's
    // half-black text background.
    for d in &data.decorations {
        let Some(name) = d.name.as_str() else { continue };
        let Some((mx, my, _, _)) = data.decoration_view(d) else { continue };
        let Some(layout) = voxelcraft::world::maps::NameLayout::new(name, mx, my) else { continue };
        let [x0, y0, x1, y1] = layout.background();
        let shade = [0.0, 0.0, 0.0, voxelcraft::world::maps::NAME_BACKGROUND_ALPHA];
        ui.rect(x + x0 * k, y + y0 * k, (x1 - x0) * k, (y1 - y0) * k, shade);
        for [gx, gy, gw, gh] in layout.glyphs(name) {
            ui.rect(x + gx * k, y + gy * k, gw * k, gh * k, crate::render::ui::WHITE);
        }
    }
}

/// Where a stack goes when shift-clicked into the open workstation:
/// `quickMoveStack`'s routing.
fn input_for(container: Container, item: Item) -> Option<usize> {
    match container {
        Container::Stonecutter(_) => stonecutting::accepts(item).then_some(0),
        Container::Loom(_) => bp::loom_slot_for(item),
        Container::Cartography(_) => {
            if item.is_map() && item != Item::MAP {
                Some(0)
            } else {
                takes_extra(item).then_some(1)
            }
        }
        _ => None,
    }
}

/// The cartography table's additional slot: paper, an empty map or a
/// glass pane.
fn takes_extra(item: Item) -> bool {
    item == Item::PAPER || item == Item::MAP || item == Item::from_block(Block::GLASS_PANE)
}

/// Whether the input slot `slot` takes `stack` (`Slot.mayPlace`).
pub(super) fn accepts(slot: SlotRef, stack: &Stack) -> bool {
    match slot {
        SlotRef::CutInput => true,
        SlotRef::LoomBanner => bp::banner_color(stack.item).is_some(),
        SlotRef::LoomDye => bp::loom_dye(stack.item).is_some(),
        SlotRef::LoomPattern => bp::loom_pattern(stack.item).is_some(),
        SlotRef::MapInput => voxelcraft::world::maps::has_map_id(stack),
        SlotRef::MapExtra => takes_extra(stack.item),
        SlotRef::BeaconPayment => voxelcraft::world::beacon::is_payment(stack.item),
        _ => false,
    }
}

fn to_player_order() -> Vec<usize> {
    (0..HOTBAR_SLOTS).rev().chain((HOTBAR_SLOTS..SLOTS).rev()).collect()
}

impl Screen<'_> {
    /// The result the open workstation would give now.
    fn workstation_result(&self) -> Option<Stack> {
        match *self.container {
            Container::Stonecutter(_) => cut_result(self.session),
            Container::Loom(_) => loom_view(self.session).2,
            Container::Cartography(_) => cartography_result(self.session, self.world),
            _ => None,
        }
    }

    /// `Slot.onTake` of the result: uses up the inputs and plays the
    /// station's sound; the map table also applies its post-processing.
    fn take_workstation_result(&mut self) -> Option<Stack> {
        let mut result = self.workstation_result()?;
        let pos = match *self.container {
            Container::Stonecutter(p) | Container::Loom(p) | Container::Cartography(p) => p,
            _ => return None,
        };
        match *self.container {
            Container::Stonecutter(_) => {
                take_one(&mut self.session.work[0]);
                self.crafted(result);
            }
            Container::Loom(_) => {
                let [banner, dye, _] = &mut self.session.work;
                take_one(banner);
                take_one(dye);
                if banner.is_none() || dye.is_none() {
                    self.session.work_choice = None;
                }
            }
            _ => {
                take_one(&mut self.session.work[0]);
                take_one(&mut self.session.work[1]);
                self.world.maps.post_process(&mut result);
            }
        }
        sync_work_menu(*self.container, self.session);
        // v1.0 second gap round R15: each menu's own take sound at the
        // block (`StonecutterMenu`, `LoomMenu`, `CartographyTableMenu`).
        let at = pos.as_dvec3() + glam::DVec3::splat(0.5);
        // R16: each menu's own take sound, `BLOCKS`, 1, 1.
        let cue = match *self.container {
            Container::Stonecutter(_) => voxelcraft::event_cues::Cue::StonecutterTakeResult,
            Container::Loom(_) => voxelcraft::event_cues::Cue::LoomTakeResult,
            _ => voxelcraft::event_cues::Cue::CartographyTableTakeResult,
        };
        self.audio.play_event(cue, Some(at), None);
        Some(result)
    }

    /// A click on a workstation slot or button; false when `slot` isn't one.
    pub(super) fn workstation_click(&mut self, slot: SlotRef, right: bool) -> bool {
        if !is_workstation_slot(slot) || !is_workstation(*self.container) {
            return false;
        }
        if let Container::Beacon(pos) = *self.container {
            return self.beacon_click(pos, slot, right);
        }
        match slot {
            SlotRef::CutRecipe(i) => {
                // `clickMenuButton`: a valid other recipe becomes the choice.
                if i < cut_list(self.session).len() && cut_selected(self.session) != Some(i) {
                    self.session.work_choice = Some(i as u16);
                    self.session.work_input = self.session.work[0].map(|s| s.item);
                    // `StonecutterScreen.mouseClicked`: the UI select sound.
                    self.audio.env(Cue::StonecutterSelectRecipe, None);
                }
            }
            SlotRef::LoomChoice(i) => {
                let (list, _, _) = loom_view(self.session);
                if let Some(&p) = list.get(i) {
                    self.session.work_choice = Some(pattern_index(p));
                    // `LoomScreen.mouseClicked`: the UI select sound.
                    self.audio.env(Cue::LoomSelectPattern, None);
                }
            }
            SlotRef::CutResult | SlotRef::LoomResult | SlotRef::MapResult => {
                let Some(result) = self.workstation_result() else { return true };
                let cursor = self.session.inventory.cursor;
                let fits = match cursor {
                    None => true,
                    Some(c) => c.stacks_with(&result) && c.count as u16 + result.count as u16 <= c.max() as u16,
                };
                if fits && let Some(out) = self.take_workstation_result() {
                    match &mut self.session.inventory.cursor {
                        Some(c) => c.count += out.count,
                        None => self.session.inventory.cursor = Some(out),
                    }
                }
            }
            input => {
                let i = work_index(input).expect("an input slot");
                if self.session.inventory.cursor.is_none_or(|c| accepts(input, &c)) {
                    crate::inventory::click_slot(&mut self.session.work[i], &mut self.session.inventory.cursor, right);
                }
            }
        }
        sync_work_menu(*self.container, self.session);
        true
    }

    /// Shift-click on a workstation slot: inputs go back to the inventory;
    /// the result is made again and again into the inventory while the
    /// inputs last (`doClick`'s `QUICK_MOVE` loop), any part that doesn't
    /// fit dropped at the player. False when `slot` isn't one.
    pub(super) fn workstation_quick_move(&mut self, slot: SlotRef) -> bool {
        if !is_workstation_slot(slot) || !is_workstation(*self.container) {
            return false;
        }
        if let Some(i) = work_index(slot) {
            if let Some(stack) = self.session.work[i].take() {
                self.session.work[i] = self.move_to_player(stack);
            }
        } else if matches!(slot, SlotRef::CutResult | SlotRef::LoomResult | SlotRef::MapResult) {
            let order = to_player_order();
            for _ in 0..64 * 9 {
                let Some(result) = self.workstation_result() else { break };
                let mut slots = self.session.inventory.slots;
                let left = move_into(result, &mut slots, &order);
                if left == Some(result) {
                    break;
                }
                let Some(made) = self.take_workstation_result() else { break };
                // The map table's take gives the result its new map id.
                let left = if made == result {
                    self.session.inventory.slots = slots;
                    left
                } else {
                    move_into(made, &mut self.session.inventory.slots, &order)
                };
                if let Some(rest) = left {
                    self.entities.throw(rest, self.session.player.eye(), self.session.player.forward().as_dvec3());
                    break;
                }
            }
        } else {
            return self.workstation_click(slot, false);
        }
        sync_work_menu(*self.container, self.session);
        true
    }

    /// Shift-click from the inventory into the open workstation. `None`
    /// when the stack has no input there (it moves between the hotbar and
    /// the main grid instead).
    pub(super) fn move_to_workstation(&mut self, stack: Stack) -> Option<Option<Stack>> {
        // `BeaconMenu.quickMoveStack`: a lone payment item into the empty slot.
        if let Container::Beacon(_) = *self.container {
            let fits =
                self.session.work[0].is_none() && stack.count == 1 && voxelcraft::world::beacon::is_payment(stack.item);
            if !fits {
                return None;
            }
            self.session.work[0] = Some(stack);
            return Some(None);
        }
        let i = input_for(*self.container, stack.item)?;
        let left = move_into(stack, std::slice::from_mut(&mut self.session.work[i]), &[0]);
        sync_work_menu(*self.container, self.session);
        Some(left)
    }
}

fn take_one(slot: &mut Option<Stack>) {
    if let Some(s) = slot {
        s.count -= 1;
        if s.count == 0 {
            *slot = None;
        }
    }
}

// ---- Desktop presentation ----------------------------------------------------

/// A recipe or pattern button: (x, y, width, height) from the panel origin.
fn button_rect(container: Container, i: usize, scroll: usize) -> Option<(f32, f32, f32, f32)> {
    let rows = match container {
        Container::Stonecutter(_) => CUT_ROWS,
        Container::Loom(_) => LOOM_ROWS,
        _ => return None,
    };
    let first = scroll * COLS;
    if i < first || i >= first + rows * COLS {
        return None;
    }
    button_rect_any(container, i, scroll)
}

/// v1.9 Track 8: where button `i` sits with the list at `scroll`, shown or
/// scrolled out of the window (above it, rows go negative), for keyboard
/// navigation through the whole list.
pub(super) fn button_rect_any(container: Container, i: usize, scroll: usize) -> Option<(f32, f32, f32, f32)> {
    let (x, y, w, h) = match container {
        Container::Stonecutter(_) => (52.0, 14.0, 16.0, 18.0),
        Container::Loom(_) => (60.0, 13.0, 14.0, 14.0),
        _ => return None,
    };
    let row = (i / COLS) as f32 - scroll as f32;
    Some((x + (i % COLS) as f32 * w, y + row * h, w, h))
}

impl Game {
    pub(super) fn open_workstation(&mut self, container: Container) {
        if self.inventory_open {
            return;
        }
        self.body.container = container;
        self.work_scroll = 0;
        self.session.work_choice = None;
        self.session.work_input = None;
        self.toggle_inventory();
    }

    /// How many entries the open workstation's list has, and how many rows
    /// show at once.
    pub(super) fn work_list(&self) -> (usize, usize) {
        match self.body.container {
            Container::Stonecutter(_) => (cut_list(&self.session).len(), CUT_ROWS),
            Container::Loom(_) => (loom_view(&self.session).0.len(), LOOM_ROWS),
            _ => (0, 0),
        }
    }

    /// Scrolls the recipe or pattern list by whole rows (`mouseScrolled`).
    pub(super) fn scroll_work_list(&mut self, rows: i32) -> bool {
        let (len, shown) = self.work_list();
        if shown == 0 {
            return false;
        }
        let max = len.div_ceil(COLS).saturating_sub(shown);
        self.work_scroll = self.work_scroll.saturating_add_signed(rows as isize).min(max);
        true
    }

    /// The recipe or pattern button under (`mx`, `my`), for a panel at
    /// (`px`, `py`).
    pub(super) fn work_button_at(&self, px: f32, py: f32, mx: f32, my: f32) -> Option<SlotRef> {
        if let Container::Beacon(_) = self.body.container {
            return super::beacon::control_at(mx - px, my - py);
        }
        let (len, _) = self.work_list();
        (0..len).find_map(|i| {
            let (x, y, w, h) = button_rect(self.body.container, i, self.work_scroll)?;
            let hit = mx >= px + x && mx < px + x + w && my >= py + y && my < py + y + h;
            hit.then_some(match self.body.container {
                Container::Stonecutter(_) => SlotRef::CutRecipe(i),
                _ => SlotRef::LoomChoice(i),
            })
        })
    }

    /// The stacks the workstation slots show.
    pub(super) fn workstation_slot(&self, slot: SlotRef) -> Option<Stack> {
        match slot {
            SlotRef::CutResult => cut_result(&self.session),
            SlotRef::LoomResult => loom_view(&self.session).2,
            SlotRef::MapResult => cartography_result(&self.session, &self.world),
            s => self.session.work[work_index(s)?],
        }
    }

    /// Slot positions for the open workstation, from the panel's corner.
    pub(super) fn workstation_slots(&self, px: f32, py: f32, out: &mut Vec<(SlotRef, f32, f32)>) {
        match self.body.container {
            Container::Stonecutter(_) => {
                out.push((SlotRef::CutInput, px + 19.0, py + 32.0));
                out.push((SlotRef::CutResult, px + 142.0, py + 32.0));
            }
            Container::Loom(_) => {
                out.push((SlotRef::LoomBanner, px + 12.0, py + 25.0));
                out.push((SlotRef::LoomDye, px + 32.0, py + 25.0));
                out.push((SlotRef::LoomPattern, px + 22.0, py + 44.0));
                out.push((SlotRef::LoomResult, px + 142.0, py + 49.0));
            }
            // v1.0 R17b: `CartographyTableMenu`'s slots, items at (15, 15),
            // (15, 52) and (145, 39).
            Container::Cartography(_) => {
                out.push((SlotRef::MapInput, px + 14.0, py + 14.0));
                out.push((SlotRef::MapExtra, px + 14.0, py + 51.0));
                out.push((SlotRef::MapResult, px + 144.0, py + 38.0));
            }
            Container::Beacon(_) => {
                let (x, y) = super::beacon::PAYMENT;
                out.push((SlotRef::BeaconPayment, px + x, py + y));
            }
            _ => {}
        }
    }

    pub(super) fn workstation_title(&self) -> &'static str {
        match self.body.container {
            Container::Stonecutter(_) => "Stonecutter",
            Container::Loom(_) => "Loom",
            // v1.1 Track 5: a named beacon's name (`getDisplayName`).
            Container::Beacon(p) => self.world.custom_name(p).unwrap_or("Beacon"),
            _ => "Cartography Table",
        }
    }

    /// The faint item an empty input slot shows.
    pub(super) fn workstation_outline(slot: SlotRef) -> Option<u16> {
        match slot {
            SlotRef::LoomBanner => Some(voxelcraft::world::colour_blocks::tex::BANNER_ICON),
            SlotRef::LoomDye => crate::color::DyeColor::White.dye().icon_layer(),
            SlotRef::LoomPattern => bp::item(0).icon_layer(),
            SlotRef::MapInput => Item::FILLED_MAP.icon_layer(),
            SlotRef::MapExtra => Item::PAPER.icon_layer(),
            _ => None,
        }
    }

    /// Draws the recipe list, pattern list or map preview.
    pub(super) fn workstation_ui(&self, ui: &mut Ui, px: f32, py: f32) {
        let pointer = self.pointer_px();
        let mouse = (pointer.0 / ui.scale, pointer.1 / ui.scale);
        let hovered = self.work_button_at(px, py, mouse.0, mouse.1);
        match self.body.container {
            Container::Stonecutter(_) => {
                style::inset(ui, px + 51.0, py + 13.0, 66.0, 56.0, style::token::SLOT);
                let selected = cut_selected(&self.session);
                for (i, &(item, count)) in cut_list(&self.session).iter().enumerate() {
                    let Some((x, y, w, h)) = button_rect(self.body.container, i, self.work_scroll) else { continue };
                    let look = ListButton::of(selected == Some(i), hovered == Some(SlotRef::CutRecipe(i)));
                    // `StonecutterScreen`: the item one pixel down in its 16 x 18 button.
                    look.draw(ui, px + x, py + y, w, h);
                    self.stack_ui(ui, px + x - 1.0, py + y + 1.0, Stack::new(item, count));
                }
                self.list_scrollbar(ui, px + 119.0, py + 15.0);
            }
            Container::Loom(_) => {
                let (list, selected, result) = loom_view(&self.session);
                ui.rect(px + 59.0, py + 12.0, 58.0, 58.0, [0.55, 0.55, 0.55, 1.0]);
                let banner = self.session.work[0];
                let base = banner.and_then(|b| bp::banner_color(b.item)).unwrap_or(crate::color::DyeColor::White);
                let dye =
                    self.session.work[1].and_then(|d| bp::loom_dye(d.item)).unwrap_or(crate::color::DyeColor::Black);
                for (i, &p) in list.iter().enumerate() {
                    let Some((x, y, w, h)) = button_rect(self.body.container, i, self.work_scroll) else { continue };
                    let look = ListButton::of(selected == Some(i), hovered == Some(SlotRef::LoomChoice(i)));
                    look.draw(ui, px + x, py + y, w, h);
                    // `loom/pattern`'s recess for the flag (not on the selected one).
                    if look != ListButton::Selected {
                        let [_, fill, light] = ListButton::Selected.colours();
                        ui.rect(px + x + 4.0, py + y + 2.0, 6.0, 10.0, style::srgb(0x211D17));
                        ui.rect(px + x + 5.0, py + y + 3.0, 5.0, 9.0, style::srgb(fill));
                        ui.rect(px + x + 5.0, py + y + 11.0, 5.0, 1.0, style::srgb(light));
                        ui.rect(px + x + 9.0, py + y + 3.0, 1.0, 9.0, style::srgb(light));
                    }
                    // Each choice as `LoomScreen` draws it: the pattern in
                    // the dye's colour on a small flag of the banner's.
                    let layer = voxelcraft::inventory::components::BannerLayer { pattern: p, color: dye };
                    super::patterns::draw_flag(ui, px + x + 4.0, py + y + 2.0, 6.0, 10.0, base, &[layer]);
                }
                self.list_scrollbar(ui, px + 119.0, py + 13.0);
                // R15c (AUT-04c): `LoomScreen.extractBackground`: the result's
                // flag, Java's 20 × 40 flag model in the rect from (141, 8),
                // only while there is a result; a banner with its six layers
                // shows the error sprite over the result slot instead.
                // v1.2 Track 6 (AUT-04c): that is Java's framing exactly:
                // `PictureInPictureRenderer` puts the origin at the rect's
                // bottom middle at 16 GUI pixels a unit, the renderer moves
                // it 0.25 (4 pixels) down and `createFlagLayer(true)` hangs
                // the 20 × 40 face 44 pixels up, so the face fills the rect,
                // upright and unmirrored (its north face, `uv` 1..21 ×
                // 1..41); the flag's -0.0025π tilt at phase 0 moves it under
                // a hundredth of a pixel on screen.
                let full = banner.is_some_and(|b| bp::patterns(&b).layers.len() >= bp::MAX_LAYERS);
                if full {
                    loom_error(ui, px + 143.0 - 5.0, py + 57.0 - 5.0);
                } else if let Some(r) = result {
                    let p = bp::patterns(&r);
                    let base = bp::banner_color(r.item).unwrap_or(crate::color::DyeColor::White);
                    super::patterns::draw_flag(ui, px + 141.0, py + 8.0, 20.0, 40.0, base, &p.layers);
                }
            }
            Container::Cartography(_) => self.cartography_ui(ui, px, py),
            Container::Beacon(pos) => {
                let levels = self.world.beacon(pos).map_or(0, |b| b.levels);
                let dial = self.dial_of(&self.session.player);
                super::beacon::draw(ui, &self.session, levels, px, py, hovered, dial);
            }
            _ => {}
        }
    }

    /// v1.0 R17b: `CartographyTableScreen.extractBackground`: the "+"
    /// between the inputs and the arrow toward the preview (the background
    /// texture's), the error cross over the arrow when the paper or glass
    /// can't be used, and the result's preview: the map on a sheet, smaller
    /// on a sheet marked for zooming out, two overlapping sheets for a copy,
    /// or with a padlock for locking, the map's own pixels drawn on it.
    fn cartography_ui(&self, ui: &mut Ui, px: f32, py: f32) {
        let grey = style::srgb(style::token::SLOT);
        ui.rect(px + 20.0, py + 35.0, 3.0, 13.0, grey);
        ui.rect(px + 15.0, py + 40.0, 13.0, 3.0, grey);
        map_arrow(ui, px + 37.0, py + 34.0, grey);
        let [map, extra, _] = self.session.work;
        let extra = extra.map(|e| e.item);
        let (copying, scaling) = (extra == Some(Item::MAP), extra == Some(Item::PAPER));
        let locking = extra == Some(Item::from_block(Block::GLASS_PANE));
        // v1.0 R17c: with its markers, the player's own among them
        // (`MapRenderer.extractRenderState` takes every decoration).
        let marked = self.carried_map(&self.session, map);
        let data = marked.as_ref();
        let mut blocked = false;
        if let (Some(map), Some(data)) = (map, data) {
            if data.locked {
                blocked = true;
                if scaling || locking {
                    map_error(ui, px + 35.0, py + 31.0);
                }
            }
            if scaling
                && (!voxelcraft::world::maps::extendable(map.item) || data.scale >= voxelcraft::world::maps::MAX_SCALE)
            {
                blocked = true;
                map_error(ui, px + 35.0, py + 31.0);
            }
        }
        if scaling && !blocked {
            map_sheet(ui, px + 67.0, py + 13.0, 66.0, true);
            draw_map(ui, data, px + 85.0, py + 31.0, 0.226);
            draw_markers(ui, data, px + 85.0, py + 31.0, 0.226);
        } else if copying {
            map_sheet(ui, px + 83.0, py + 13.0, 50.0, false);
            draw_map(ui, data, px + 86.0, py + 16.0, 0.34);
            draw_markers(ui, data, px + 86.0, py + 16.0, 0.34);
            map_sheet(ui, px + 67.0, py + 29.0, 50.0, false);
            draw_map(ui, data, px + 70.0, py + 32.0, 0.34);
            draw_markers(ui, data, px + 70.0, py + 32.0, 0.34);
        } else {
            map_sheet(ui, px + 67.0, py + 13.0, 66.0, false);
            draw_map(ui, data, px + 71.0, py + 17.0, 0.45);
            draw_markers(ui, data, px + 71.0, py + 17.0, 0.45);
            if locking {
                map_padlock(ui, px + 118.0, py + 60.0);
            }
        }
    }

    /// v1.0 R17: Java's 12 x 15 scroller (`stonecutter/scroller` and
    /// `loom/scroller`, `_disabled` while everything fits), `41 * scrollOffs`
    /// below its top.
    fn list_scrollbar(&self, ui: &mut Ui, x: f32, y: f32) {
        let (len, shown) = self.work_list();
        let rows = len.div_ceil(COLS);
        let active = rows > shown;
        let offs = if active { self.work_scroll as f32 / (rows - shown) as f32 } else { 0.0 };
        scroller(ui, x, y + (41.0 * offs).floor(), active);
    }

    /// The block the open workstation screen belongs to is still there and
    /// in reach.
    pub(super) fn workstation_gone(&self, pos: IVec3, far: impl Fn(IVec3) -> bool) -> bool {
        let base = match self.body.container {
            Container::Stonecutter(_) => Block::STONECUTTER,
            Container::Loom(_) => Block::LOOM,
            Container::Cartography(_) => Block::CARTOGRAPHY_TABLE,
            Container::Beacon(_) => voxelcraft::world::beacon::BEACON,
            _ => return false,
        };
        self.world.get_block(pos).is_none_or(|b| b.base() != base) || far(pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::color::DyeColor;
    use voxelcraft::entity::PlayerId;

    fn session() -> PlayerSession {
        PlayerSession::new(PlayerId::HOST, glam::DVec3::ZERO)
    }

    #[test]
    fn the_stonecutter_forgets_its_recipe_when_the_input_changes() {
        let mut s = session();
        let cut = Container::Stonecutter(IVec3::ZERO);
        s.work[0] = Some(Stack::new(Block::STONE, 3));
        sync_work_menu(cut, &mut s);
        let list = cut_list(&s);
        assert!(list.len() > 1);
        s.work_choice = Some(1);
        assert_eq!(cut_result(&s), Some(Stack::new(list[1].0, list[1].1)));
        // More of the same input keeps the choice (`input.is(this.input.getItem())`).
        s.work[0] = Some(Stack::new(Block::STONE, 5));
        sync_work_menu(cut, &mut s);
        assert_eq!(cut_selected(&s), Some(1));
        s.work[0] = Some(Stack::new(Block::COBBLESTONE, 1));
        sync_work_menu(cut, &mut s);
        assert_eq!((s.work_choice, cut_result(&s)), (None, None));
        s.work[0] = None;
        sync_work_menu(cut, &mut s);
        assert!(cut_list(&s).is_empty());
    }

    #[test]
    fn the_loom_picks_a_pattern_items_pattern_and_drops_a_choice_no_longer_offered() {
        let mut s = session();
        let loom = Container::Loom(IVec3::ZERO);
        s.work[0] = Some(Stack::new(bp::banner_item(DyeColor::White), 1));
        s.work[1] = Some(Stack::new(DyeColor::Blue.dye(), 2));
        sync_work_menu(loom, &mut s);
        let (list, selected, result) = loom_view(&s);
        assert_eq!((list.len(), selected, result), (32, None, None));
        s.work_choice = Some(pattern_index(list[3]));
        assert_eq!(loom_view(&s).1, Some(3));
        s.work[2] = Some(Stack::new(bp::item(4), 1));
        sync_work_menu(loom, &mut s);
        let (list, selected, result) = loom_view(&s);
        assert_eq!((list.len(), selected), (1, Some(0)));
        assert_eq!(bp::patterns(&result.unwrap()).layers[0].pattern.name(), "globe");
        s.work[2] = None;
        sync_work_menu(loom, &mut s);
        assert_eq!(loom_view(&s).1, None, "the globe isn't in the plain list");
    }

    /// v1.0 R17b: the cartography preview draws the map's own pixels at
    /// `CartographyTableScreen`'s scale, in blocks no smaller than a screen
    /// pixel, one quad per run of a colour; an unexplored map draws none.
    #[test]
    fn the_cartography_preview_draws_the_maps_pixels() {
        use voxelcraft::world::maps::MapData;
        let mut data = MapData::fresh(0, 0, 0, voxelcraft::world::terrain::Dimension::Overworld, true, false);
        let mut ui = Ui::with_scale(400.0, 300.0, 2.0);
        draw_map(&mut ui, Some(&data), 71.0, 17.0, 0.45);
        assert!(ui.verts.is_empty());
        for (i, c) in data.colors.iter_mut().enumerate() {
            *c = if i % 128 < 64 { 4 * 7 + 1 } else { 4 * 12 + 2 };
        }
        draw_map(&mut ui, Some(&data), 71.0, 17.0, 0.45);
        // 0.45 UI pixels at GUI scale 2 is 0.9 of a screen pixel: map
        // pixels go in pairs, 64 rows of two runs.
        assert_eq!(ui.verts.len() / 6, 64 * 2);
        let ui_x = |v: &crate::render::ui::UiVertex| (v.pos[0] + 1.0) / 2.0 * 200.0;
        let (lo, hi) = ui.verts.iter().map(ui_x).fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
        assert!(lo >= 70.9 && hi <= 71.0 + 128.0 * 0.45 + 0.6, "{lo} {hi}");
        let mut big = Ui::with_scale(400.0, 300.0, 4.0);
        draw_map(&mut big, Some(&data), 71.0, 17.0, 0.45);
        assert_eq!(big.verts.len() / 6, 128 * 2, "every map pixel at GUI scale 4");
    }

    #[test]
    fn shift_clicks_route_to_the_right_inputs() {
        let loom = Container::Loom(IVec3::ZERO);
        assert_eq!(input_for(loom, bp::banner_item(DyeColor::Red)), Some(0));
        assert_eq!(input_for(loom, DyeColor::Red.dye()), Some(1));
        assert_eq!(input_for(loom, bp::item(0)), Some(2));
        assert_eq!(input_for(loom, Item::PAPER), None);
        let table = Container::Cartography(IVec3::ZERO);
        assert_eq!(input_for(table, Item::FILLED_MAP), Some(0));
        assert_eq!(input_for(table, Item::PAPER), Some(1));
        assert_eq!(input_for(table, Item::MAP), Some(1));
        assert_eq!(input_for(table, Item::from_block(Block::GLASS_PANE)), Some(1));
        let cut = Container::Stonecutter(IVec3::ZERO);
        assert_eq!(input_for(cut, Item::from_block(Block::STONE)), Some(0));
        assert_eq!(input_for(cut, Item::PAPER), None);
    }
}
