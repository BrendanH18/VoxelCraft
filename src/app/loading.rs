//! v1.10 Track 2 (UX-03b): the loading overlay, after Java 26.4's
//! `LoadingOverlay`, which the Monochrome Logo option
//! (`darkMojangStudiosBackground`) darkens.
//!
//! Java covers the screen with it while resources load: at startup, and for
//! about three seconds around a resource pack reload. VoxelCraft has its
//! resources loaded before it can draw the overlay at all, so there is
//! nothing to wait for and no progress to show: the overlay is gone in
//! [`FADE_MS`], a short fade into the screen that is already usable
//! underneath (owner, 2026-12-16: menus should feel instant).
//!
//! The logo and background colour are VoxelCraft's own: the title
//! wordmark's glyphs in flat white (Java draws the Mojang Studios logo in
//! white) over the wordmark's dark moss green (Java's is the Mojang Studios
//! red), or black with Monochrome Logo on, as Java's `BRAND_BACKGROUND`
//! picks `LOGO_BACKGROUND_COLOR_DARK`.

use std::time::{Duration, Instant};

use crate::render::ui::Ui;

use super::gui::style;

/// VoxelCraft's brand background (sRGB), and Monochrome Logo's black
/// (`LOGO_BACKGROUND_COLOR_DARK`).
pub(super) const BRAND_BACKGROUND: u32 = 0x2F4A2A;
pub(super) const MONOCHROME_BACKGROUND: u32 = 0x000000;
/// How long the overlay takes to fade, in milliseconds.
pub(super) const FADE_MS: u64 = 250;

/// The background colour for the Monochrome Logo option.
pub(super) fn background(monochrome: bool) -> u32 {
    if monochrome { MONOCHROME_BACKGROUND } else { BRAND_BACKGROUND }
}

/// A loading overlay on screen: the load is done when it opens.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Overlay {
    opened: Instant,
}

impl Overlay {
    pub fn new(now: Instant) -> Self {
        Self { opened: now }
    }

    /// The opacity to draw it with at `now`, or `None` once it has gone.
    pub fn opacity(&self, now: Instant) -> Option<f32> {
        let gone =
            now.saturating_duration_since(self.opened).as_secs_f32() / Duration::from_millis(FADE_MS).as_secs_f32();
        (gone < 1.0).then_some(1.0 - gone * gone)
    }
}

/// The logo's box in a `w` x `h` GUI, as Java lays it out: its height a
/// quarter of the smaller of three quarters of the width and the height,
/// four times as wide, centred.
pub(super) fn layout(w: f32, h: f32) -> [f32; 4] {
    let logo_h = ((w * 0.75).min(h) * 0.25).floor();
    let half_w = (logo_h * 4.0 * 0.5).floor();
    let (cx, cy) = ((w * 0.5).floor(), (h * 0.5).floor());
    [cx - half_w, cy - (logo_h * 0.5).floor(), half_w * 2.0, logo_h]
}

/// Draws the overlay over the whole GUI at `opacity`, with Monochrome Logo's
/// black background when `monochrome`.
pub(super) fn draw(ui: &mut Ui, opacity: f32, monochrome: bool) {
    super::pacing::moving();
    let (w, h) = ui.size();
    ui.rect(0.0, 0.0, w, h, style::srgba(background(monochrome), opacity));
    let logo = layout(w, h);
    // The wordmark's glyphs, as flat white cells fitted to the logo's box.
    let (cells, (cols, rows)) = super::title::art::wordmark_cells();
    let cell = (logo[2] / cols as f32).min(logo[3] / rows as f32).floor().max(1.0);
    let x0 = (logo[0] + (logo[2] - cell * cols as f32) / 2.0).floor();
    let y0 = (logo[1] + (logo[3] - cell * rows as f32) / 2.0).floor();
    let white = [1.0, 1.0, 1.0, opacity];
    for (c, r) in cells {
        ui.rect(x0 + c as f32 * cell, y0 + r as f32 * cell, cell, cell, white);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Opaque when it opens, then straight into the screen below: gone a
    /// quarter of a second later, with nothing held for show.
    #[test]
    fn the_overlay_is_gone_in_a_quarter_of_a_second() {
        let opened = Instant::now();
        let at = |ms| Overlay::new(opened).opacity(opened + Duration::from_millis(ms));
        assert_eq!(at(0), Some(1.0));
        assert!((at(125).unwrap() - 0.75).abs() < 1e-3);
        assert!(at(249).is_some_and(|a| a < 0.02));
        assert_eq!(at(250), None);
    }

    /// Monochrome Logo picks black; the logo's box follows Java's numbers.
    #[test]
    fn monochrome_logo_turns_the_background_black() {
        assert_eq!(background(true), 0x000000);
        assert_ne!(background(false), 0x000000);
        // 480 x 270 (1920 x 1080 at GUI scale 4): the logo is 67 high and
        // 268 wide, centred.
        assert_eq!(layout(480.0, 270.0), [106.0, 102.0, 268.0, 67.0]);
        // A narrow window: three quarters of the width rules.
        assert_eq!(layout(200.0, 400.0)[3], 37.0);
    }

    /// The wordmark's cells fill a 50 x 7 grid with gaps between glyphs.
    #[test]
    fn the_logo_is_the_wordmarks_glyphs() {
        let (cells, (cols, rows)) = super::super::title::art::wordmark_cells();
        assert_eq!((cols, rows), (50, 7));
        assert!(cells.iter().all(|&(c, r)| c < cols && r < rows));
        assert!(cells.contains(&(0, 0)) && cells.contains(&(4, 0)), "the V's arms");
        assert!(!cells.iter().any(|&(c, _)| c == 5), "a gap after the V");
    }
}
