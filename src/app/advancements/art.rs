//! The advancement screen's frames, bars and tabs: original drawings on
//! Java's sizes and colours, as rectangles.

use std::sync::OnceLock;

use voxelcraft::advancement::Frame;

use crate::app::gui::style::{srgb, token};
use crate::render::ui::Ui;

/// Outline, lit edge, fill and shaded edge.
type Palette = [u32; 4];
const PLAIN: Palette = [token::OUTLINE, 0xFFFFFF, 0xC6C6C6, 0x555555];
const GOLD: Palette = [token::OUTLINE, 0xDBA213, 0xAA7E0F, 0x493606];
/// Title bars, done and not.
const BAR_DONE: Palette = [token::OUTLINE, 0xDBA213, 0xB98F2C, 0x493606];
const BAR: Palette = [token::OUTLINE, 0x0489C1, 0x036A96, 0x012E40];
const CARD: Palette = [token::OUTLINE, 0x555555, 0x212121, 0x555555];

/// A frame's side, with its margins.
pub const FRAME: i32 = 26;

/// Whether a frame covers pixel (x, y) of its 26: a square for a task, an
/// upright barrel for a goal, a square with a point on every side for a
/// challenge.
fn covers(frame: Frame, x: i32, y: i32) -> bool {
    // Distances from the centre, 1 for the two middle rows and columns.
    let side = |v: i32| ((2 * v - (FRAME - 1)).abs() + 1) / 2;
    let (dx, dy) = (side(x), side(y));
    match frame {
        Frame::Task => dx <= 12 && dy <= 12 && dx + dy < 24,
        Frame::Goal => dx <= 11 && dy <= 13 && dx + (dy - 9).max(0) * 2 <= 13,
        Frame::Challenge => {
            (dx <= 11 && dy <= 11) || (dx.max(dy) <= 13 && dx.min(dy) <= 2 + (13 - dx.max(dy)) * 3)
        }
    }
}

/// Runs of one palette entry: x, y, length, entry.
type Run = (i32, i32, i32, usize);

fn runs(frame: Frame) -> &'static [Run] {
    static RUNS: OnceLock<[Vec<Run>; 3]> = OnceLock::new();
    let all = RUNS.get_or_init(|| {
        [Frame::Task, Frame::Goal, Frame::Challenge].map(|f| {
            let inside = |x: i32, y: i32| (0..FRAME).contains(&x) && (0..FRAME).contains(&y) && covers(f, x, y);
            let edge = |x: i32, y: i32| !(inside(x - 1, y) && inside(x + 1, y) && inside(x, y - 1) && inside(x, y + 1));
            let shade = |x: i32, y: i32| match () {
                _ if !inside(x, y) => None,
                _ if edge(x, y) => Some(0),
                _ if edge(x, y - 1) || edge(x - 1, y) => Some(1),
                _ if edge(x, y + 1) || edge(x + 1, y) => Some(3),
                _ => Some(2),
            };
            let mut out: Vec<Run> = Vec::new();
            for y in 0..FRAME {
                for x in 0..FRAME {
                    let Some(s) = shade(x, y) else { continue };
                    match out.last_mut() {
                        Some((rx, ry, n, rs)) if (*ry, *rs, *rx + *n) == (y, s, x) => *n += 1,
                        _ => out.push((x, y, 1, s)),
                    }
                }
            }
            out
        })
    });
    &all[match frame {
        Frame::Task => 0,
        Frame::Goal => 1,
        Frame::Challenge => 2,
    }]
}

/// An advancement's 26 x 26 frame, gold once obtained.
pub fn frame(ui: &mut Ui, x: f32, y: f32, frame: Frame, done: bool) {
    let colours = if done { GOLD } else { PLAIN }.map(srgb);
    for &(rx, ry, n, s) in runs(frame) {
        ui.rect(x + rx as f32, y + ry as f32, n as f32, 1.0, colours[s]);
    }
}

/// A box with a 1-pixel outline, its corners cut, and a 1-pixel bevel.
fn bevelled(ui: &mut Ui, [x, y, w, h]: [f32; 4], [outline, light, fill, shade]: Palette) {
    ui.rect(x + 1.0, y, w - 2.0, h, srgb(outline));
    ui.rect(x, y + 1.0, w, h - 2.0, srgb(outline));
    ui.rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, srgb(shade));
    ui.rect(x + 1.0, y + 1.0, w - 3.0, h - 3.0, srgb(light));
    ui.rect(x + 2.0, y + 2.0, w - 4.0, h - 4.0, srgb(fill));
}

/// The hover card's title bar over `h` pixels (3 clear above and below),
/// the first `split` pixels in the obtained colour.
pub fn bar(ui: &mut Ui, x: f32, y: f32, w: f32, h: f32, split: f32) {
    let (y, h) = (y + 3.0, h - 6.0);
    bevelled(ui, [x, y, w, h], if split >= w { BAR_DONE } else { BAR });
    if split > 0.0 && split < w {
        let start = ui.verts.len();
        bevelled(ui, [x, y, w, h], BAR_DONE);
        ui.clip(start, [x, y, split, h]);
    }
}

/// The card behind a description (3 clear above and below).
pub fn card(ui: &mut Ui, x: f32, y: f32, w: f32, h: f32) {
    bevelled(ui, [x, y + 3.0, w, h - 6.0], CARD);
}

/// A toast's dark backing, with a 2-pixel border.
pub fn toast(ui: &mut Ui, x: f32, y: f32, w: f32, h: f32) {
    ui.rect(x + 1.0, y, w - 2.0, h, srgb(token::OUTLINE));
    ui.rect(x, y + 1.0, w, h - 2.0, srgb(token::OUTLINE));
    ui.rect(x + 1.0, y + 1.0, w - 2.0, h - 2.0, srgb(0x555555));
    ui.rect(x + 3.0, y + 3.0, w - 6.0, h - 6.0, srgb(0x212121));
}

pub const TAB_W: f32 = 28.0;
pub const TAB_H: f32 = 32.0;

/// A tab above a window whose top edge is 28 pixels under the tab's; the
/// selected one opens into the window, over its left border if `first`.
pub fn tab(ui: &mut Ui, x: f32, y: f32, selected: bool, first: bool) {
    let (top, bottom) = if selected { (y, y + TAB_H) } else { (y + 4.0, y + 28.0) };
    let h = bottom - top;
    let fill = srgb(if selected { token::PANEL } else { token::SLOT });
    let (black, light, shade) = (srgb(token::OUTLINE), srgb(token::PANEL_LIGHT), srgb(token::PANEL_SHADE));
    ui.rect(x + 2.0, top, TAB_W - 4.0, 1.0, black);
    ui.rect(x + 1.0, top + 1.0, TAB_W - 2.0, 1.0, black);
    // The sides stop at the window's outline, which the opening replaces.
    let side = if selected { 28.0 } else { h };
    ui.rect(x, top + 2.0, 1.0, if first { h } else { side } - 2.0, black);
    ui.rect(x + TAB_W - 1.0, top + 2.0, 1.0, side - 2.0, black);
    ui.rect(x + 1.0, top + 2.0, TAB_W - 2.0, h - 2.0, fill);
    ui.rect(x + 2.0, top + 1.0, TAB_W - 4.0, 2.0, light);
    ui.rect(x + 1.0, top + 2.0, 2.0, h - 2.0, light);
    ui.rect(x + TAB_W - 3.0, top + 3.0, 2.0, side - 3.0, shade);
    if !selected {
        return;
    }
    // Beside the opening, the window's lit edge joins the tab's sides.
    if !first {
        ui.rect(x, y + 28.0, 1.0, 1.0, black);
        ui.rect(x, y + 29.0, 2.0, 2.0, light);
    }
    ui.rect(x + TAB_W - 2.0, y + 28.0, 2.0, 1.0, black);
    ui.rect(x + TAB_W - 2.0, y + 29.0, 2.0, 2.0, light);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_fill_javas_boxes_symmetrically() {
        for (frame, left, top) in [(Frame::Task, 1, 1), (Frame::Goal, 2, 0), (Frame::Challenge, 0, 0)] {
            let px: Vec<(i32, i32)> =
                runs(frame).iter().flat_map(|&(x, y, n, _)| (x..x + n).map(move |x| (x, y))).collect();
            assert_eq!(px.iter().map(|p| p.0).min(), Some(left), "{frame:?}");
            assert_eq!(px.iter().map(|p| p.1).min(), Some(top), "{frame:?}");
            for &(x, y) in &px {
                assert!(covers(frame, FRAME - 1 - x, y) && covers(frame, x, FRAME - 1 - y), "{frame:?} {x},{y}");
            }
            // The 16 x 16 icon at (5, 5) sits inside.
            assert!((5..21).all(|x| covers(frame, x, 5) && covers(frame, x, 20)));
        }
    }
}
