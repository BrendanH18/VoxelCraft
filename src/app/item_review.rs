//! v1.0 gap track 6: `--item-review DIR`, contact sheets for reviewing every
//! registered item's icon, dropped model and held model against the world.
//!
//! With `--screenshot`, once the scene has settled every registered item is
//! staged (or the `--item-review-range` part of the list): each Java 26.3
//! item id the game resolves, in the reference's order
//! (`registry_names.json`), then the game's other items (its potions,
//! tipped arrows and other variants Java tells apart by components), each
//! for one frame: held in the first-person hand, lying at rest (the lowest
//! point of its bob, turned to show two sides) on a block 1.15 ahead of
//! the pose, a little left and one up, and drawn in the corner as its
//! 16-pixel slot icon and the same icon three times as large, under its
//! list index and Java id (or name). Each frame is read back and laid into a sheet of
//! [`COLUMNS`] x [`ROWS`] tiles, written as `items-NN.png` in DIR; the
//! screenshot is taken after the last sheet. Run it at the smallest
//! `--size`, 320x320 (1920x1600 sheets), with that block placed.
use std::path::PathBuf;

use glam::DVec3;

use super::Game;
use crate::inventory::Stack;
use crate::item::Item;
use crate::render::ui::{Ui, WHITE};

/// Tiles across and down a sheet.
pub(super) const COLUMNS: u32 = 6;
pub(super) const ROWS: u32 = 5;
/// How far ahead of the pose and to its left the dropped item lies.
const AHEAD: f64 = 1.15;
const LEFT: f64 = 0.3;
/// The dropped model's turn: two sides and the top show.
const SPIN: f32 = 0.6;
/// The stage is the top of a block one up from the pose's feet (the scene
/// places it), so the dropped item is seen from just above.
const RISE: f64 = 1.0;

pub(super) struct ItemReview {
    dir: PathBuf,
    /// List indices, labels and items, in sheet order.
    items: Vec<(usize, String, Item)>,
    next: usize,
    /// The item staged for the frame being read back.
    staged: Option<(usize, Item)>,
    sheet: Vec<u8>,
    tile: (u32, u32),
    sheets: u32,
}

impl ItemReview {
    pub(super) fn new(dir: PathBuf, ranges: &[(usize, usize)]) -> Self {
        let items = registered()
            .into_iter()
            .enumerate()
            .filter(|(i, _)| ranges.is_empty() || ranges.iter().any(|&(from, to)| (from..=to).contains(i)))
            .map(|(i, (label, item))| (i, label, item))
            .collect();
        Self { dir, items, next: 0, staged: None, sheet: Vec::new(), tile: (0, 0), sheets: 0 }
    }

    /// Lays a read-back frame into the sheet, writing the sheet once full.
    fn paste(&mut self, w: u32, h: u32, pixels: &[u8]) -> Result<(), String> {
        if self.sheet.is_empty() || self.tile != (w, h) {
            self.flush()?;
            self.tile = (w, h);
            self.sheet = vec![0; (w * COLUMNS * h * ROWS * 4) as usize];
        }
        let n = self.next as u32 % (COLUMNS * ROWS);
        let (tx, ty) = ((n % COLUMNS) * w, (n / COLUMNS) * h);
        let stride = (w * COLUMNS * 4) as usize;
        for row in 0..h {
            let from = (row * w * 4) as usize;
            let to = (ty + row) as usize * stride + (tx * 4) as usize;
            self.sheet[to..to + (w * 4) as usize].copy_from_slice(&pixels[from..from + (w * 4) as usize]);
        }
        self.next += 1;
        if (self.next as u32).is_multiple_of(COLUMNS * ROWS) {
            self.flush()?;
        }
        Ok(())
    }

    /// Writes the sheet so far, if it has any tile.
    fn flush(&mut self) -> Result<(), String> {
        if self.sheet.is_empty() {
            return Ok(());
        }
        // A last sheet keeps only the rows it filled.
        let filled = self.next as u32 % (COLUMNS * ROWS);
        let rows = if filled == 0 { ROWS } else { filled.div_ceil(COLUMNS) };
        let (w, h) = (self.tile.0 * COLUMNS, self.tile.1 * rows);
        self.sheet.truncate((w * h * 4) as usize);
        let path = self.dir.join(format!("items-{:02}.png", self.sheets));
        std::fs::create_dir_all(&self.dir).map_err(|e| format!("--item-review: {}: {e}", self.dir.display()))?;
        crate::render::save_png(&path, w, h, &self.sheet)?;
        log::info!("item review sheet {}", path.display());
        self.sheet.clear();
        self.sheets += 1;
        Ok(())
    }
}

impl Game {
    /// One step of `--item-review`: takes the last frame read back, then
    /// stages the next item and asks for its frame. Done when no item is
    /// left; the screenshot follows.
    pub(super) fn step_item_review(&mut self) -> Result<(), String> {
        let Some(review) = self.item_review.as_mut() else { return Ok(()) };
        if review.staged.is_some() {
            // A skipped frame is still pending. A read failure stays
            // available to the event loop instead of restaging this item.
            let Some((w, h, pixels)) = self.renderer.take_readback() else { return Ok(()) };
            review.paste(w, h, &pixels)?;
        }
        let Some(&(index, _, item)) = review.items.get(review.next) else {
            review.flush()?;
            self.item_review = None;
            return Ok(());
        };
        review.staged = Some((index, item));
        let slot = self.body.actions.selected;
        self.session.inventory.slots[slot] = Some(Stack::new(item, 1));
        self.hand.show_now(Some(item));
        self.renderer.request_readback();
        Ok(())
    }

    /// The staged item's dropped stack, where it lies and its turn.
    pub(super) fn item_review_drop(&self) -> Option<(Stack, DVec3, f32)> {
        let (_, item) = self.item_review.as_ref()?.staged?;
        let p = &self.session.player;
        let forward = p.forward().as_dvec3().with_y(0.0).normalize_or_zero();
        let left = DVec3::new(forward.z, 0.0, -forward.x);
        Some((Stack::new(item, 1), p.pos + forward * AHEAD + left * LEFT + DVec3::Y * RISE, SPIN))
    }

    /// The tile's label and icons; returns whether the review is drawing
    /// (the rest of the HUD stays hidden).
    pub(super) fn item_review_ui(&self, ui: &mut Ui) -> bool {
        let Some(review) = self.item_review.as_ref() else { return false };
        let Some((index, item)) = review.staged else { return false };
        let stack = Stack::new(item, 1);
        let name = review.items.iter().find(|e| e.0 == index).map_or("", |e| e.1.as_str());
        let label = format!("{index} {name}");
        let w = Ui::text_width(&label);
        ui.rect(0.0, 0.0, w + 4.0, 11.0, [0.0, 0.0, 0.0, 0.6]);
        ui.text(2.0, 2.0, &label, WHITE);
        let dial = self.dial_of(&self.session.player);
        super::gui::style::slot(ui, 2.0, 14.0);
        super::hud::draw_stack(ui, 2.0, 14.0, stack, false, dial);
        super::hud::draw_model_sized(ui, 2.0, 34.0, 48.0, stack, dial);
        true
    }
}

/// Every registered item: the Java 26.3 item ids the game resolves, then
/// the game's own items no id stands for, then the mods', each item once,
/// with its label.
fn registered() -> Vec<(String, Item)> {
    let reference = voxelcraft::java_registry::registry_names();
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for (id, english) in reference["items"].as_object().into_iter().flatten() {
        if let Some(item) = voxelcraft::java_registry::item(id, english.as_str().unwrap_or(""))
            && id != "air"
            && seen.insert(item)
        {
            out.push((id.clone(), item));
        }
    }
    for item in Item::all_items().filter(|i| !voxelcraft::mods::content::owns_item(i.0)) {
        if seen.insert(item) {
            out.push((item.name().replace(' ', "_"), item));
        }
    }
    // v1.13 Track 8: with `--mods-dir`, the mods' items come last.
    out.extend(voxelcraft::mods::content::item_ids().map(|(id, item)| (id.to_owned(), item)));
    out
}
