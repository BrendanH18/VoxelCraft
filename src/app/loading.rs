//! v1.10 Track 2 (UX-03b): the loading overlay, after Java 26.4's
//! `LoadingOverlay`, which the Monochrome Logo option
//! (`darkMojangStudiosBackground`) darkens.
//!
//! Java shows it while resources load: over the first screen at startup
//! (no fade in), and over the screen when resource packs are reloaded
//! (fading in over 500 ms, ready to fade out a second after that). Once the
//! load is done it fades out: the progress bar over a second, then the
//! background and logo over another, and the overlay goes. VoxelCraft loads
//! its resources before the first frame and reloads packs at once, so the
//! overlay follows Java's timeline from the moment it opens, with the load
//! already done.
//!
//! The logo and background colour are VoxelCraft's own: the title
//! wordmark's glyphs in flat white (Java draws the Mojang Studios logo in
//! white) over the wordmark's dark moss green (Java's is the Mojang Studios
//! red), or black with Monochrome Logo on, as Java's `BRAND_BACKGROUND`
//! picks `LOGO_BACKGROUND_COLOR_DARK`.

use std::time::Instant;

use crate::render::ui::Ui;

use super::gui::style;

/// VoxelCraft's brand background (sRGB), and Monochrome Logo's black
/// (`LOGO_BACKGROUND_COLOR_DARK`).
pub(super) const BRAND_BACKGROUND: u32 = 0x2F4A2A;
pub(super) const MONOCHROME_BACKGROUND: u32 = 0x000000;
/// `FADE_IN_TIME` and `FADE_OUT_TIME`, and `isReadyToFadeOut`'s second
/// after the fade in starts, in milliseconds.
const FADE_IN_MS: f32 = 500.0;
const FADE_OUT_MS: f32 = 1000.0;
const READY_MS: f32 = 1000.0;

/// The background colour for the Monochrome Logo option.
pub(super) fn background(monochrome: bool) -> u32 {
    if monochrome { MONOCHROME_BACKGROUND } else { BRAND_BACKGROUND }
}

/// A loading overlay on screen.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Overlay {
    opened: Instant,
    /// Reloading over a screen (`fadeIn`), rather than starting up.
    fade_in: bool,
}

/// What the overlay draws at a moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Look {
    /// The background's opacity, 0..1 (whole 255ths, `Mth.ceil`).
    pub background: f32,
    /// The logo's opacity (`ARGB.white(logoAlpha)`).
    pub logo: f32,
    /// The progress bar's opacity while it shows (until the fade out's
    /// first second ends).
    pub bar: Option<f32>,
}

impl Overlay {
    /// The overlay over the first screen (`Minecraft`'s initial reload,
    /// `fadeIn` false).
    pub fn startup(now: Instant) -> Self {
        Self { opened: now, fade_in: false }
    }

    /// The overlay over the open screen for a resource pack reload
    /// (`reloadResourcePacks`, `fadeIn` true).
    pub fn reload(now: Instant) -> Self {
        Self { opened: now, fade_in: true }
    }

    /// What it draws at `now`, or `None` once it has gone.
    pub fn look(&self, now: Instant) -> Option<Look> {
        look_at(self.fade_in, now.saturating_duration_since(self.opened).as_secs_f32() * 1000.0)
    }
}

/// `LoadingOverlay.extractRenderState` `ms` milliseconds after it opened,
/// the load done at once: `fadeOutStart` is set at the first tick that
/// `isReadyToFadeOut` (at once, or a second after the fade in began), and
/// `update` removes the overlay when `fadeOutAnim` reaches 2.
pub(super) fn look_at(fade_in: bool, ms: f32) -> Option<Look> {
    let ready = if fade_in { READY_MS } else { 0.0 };
    let fade_out = if ms >= ready { (ms - ready) / FADE_OUT_MS } else { -1.0 };
    if fade_out >= 2.0 {
        return None;
    }
    let fade_in_anim = if fade_in { ms / FADE_IN_MS } else { -1.0 };
    let ceil255 = |v: f32| (v * 255.0).ceil() / 255.0;
    let (background, logo) = if fade_out >= 1.0 {
        let gone = (fade_out - 1.0).clamp(0.0, 1.0);
        (ceil255(1.0 - gone), 1.0 - gone)
    } else if fade_in {
        (ceil255(fade_in_anim.clamp(0.15, 1.0)), fade_in_anim.clamp(0.0, 1.0))
    } else {
        // The clear colour: opaque.
        (1.0, 1.0)
    };
    let bar = (fade_out < 1.0).then(|| ((1.0 - fade_out.clamp(0.0, 1.0)) * 255.0).round() / 255.0);
    Some(Look { background, logo, bar })
}

/// `extractRenderState`'s layout in a `w` x `h` GUI: the logo's box (its
/// height a quarter of the smaller of three quarters of the width and the
/// height, four times as wide, centred) and the bar's rectangle (as wide,
/// 10 high, centred at 83.25% of the height).
pub(super) fn layout(w: f32, h: f32) -> ([f32; 4], [f32; 4]) {
    let logo_h = ((w * 0.75).min(h) * 0.25).floor();
    let half_w = (logo_h * 4.0 * 0.5).floor();
    let (cx, cy) = ((w * 0.5).floor(), (h * 0.5).floor());
    let half_h = (logo_h * 0.5).floor();
    let bar_y = (h * 0.8325).floor();
    ([cx - half_w, cy - half_h, half_w * 2.0, logo_h], [cx - half_w, bar_y - 5.0, half_w * 2.0, 10.0])
}

/// Draws `look` over the whole GUI, with Monochrome Logo's black background
/// when `monochrome`.
pub(super) fn draw(ui: &mut Ui, look: &Look, monochrome: bool) {
    let (w, h) = ui.size();
    ui.rect(0.0, 0.0, w, h, style::srgba(background(monochrome), look.background));
    let (logo, bar) = layout(w, h);
    // The wordmark's glyphs, as flat white cells fitted to the logo's box.
    let (cells, (cols, rows)) = super::title::art::wordmark_cells();
    let cell = (logo[2] / cols as f32).min(logo[3] / rows as f32).floor().max(1.0);
    let x0 = (logo[0] + (logo[2] - cell * cols as f32) / 2.0).floor();
    let y0 = (logo[1] + (logo[3] - cell * rows as f32) / 2.0).floor();
    let white = [1.0, 1.0, 1.0, look.logo];
    for (c, r) in cells {
        ui.rect(x0 + c as f32 * cell, y0 + r as f32 * cell, cell, cell, white);
    }
    // `extractProgressBar` with the load done: the bar full, its outline
    // one pixel in, both white at the bar's opacity.
    if let Some(alpha) = look.bar {
        let [x, y, bw, bh] = bar;
        let c = [1.0, 1.0, 1.0, alpha];
        ui.rect(x + 2.0, y + 2.0, bw - 3.0, bh - 4.0, c);
        ui.rect(x + 1.0, y, bw - 2.0, 1.0, c);
        ui.rect(x + 1.0, y + bh - 1.0, bw - 2.0, 1.0, c);
        ui.rect(x, y, 1.0, bh, c);
        ui.rect(x + bw - 1.0, y, 1.0, bh, c);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Startup: opaque with the bar fading over the first second, then the
    /// background and logo over the next; gone at 2 s.
    #[test]
    fn startup_fades_out_as_javas_overlay() {
        let at = |ms| look_at(false, ms).unwrap();
        assert_eq!(at(0.0), Look { background: 1.0, logo: 1.0, bar: Some(1.0) });
        let half = at(500.0);
        assert_eq!((half.background, half.logo), (1.0, 1.0));
        assert!((half.bar.unwrap() - 128.0 / 255.0).abs() < 1e-6);
        let later = at(1500.0);
        assert_eq!(later.bar, None, "the bar has gone");
        assert!((later.logo - 0.5).abs() < 1e-6);
        assert_eq!(later.background, (0.5f32 * 255.0).ceil() / 255.0);
        assert!(look_at(false, 1999.0).is_some());
        assert_eq!(look_at(false, 2000.0), None);
    }

    /// A pack reload: fades in from 15% over 500 ms, waits until a second
    /// after it began, then fades out as at startup; gone at 3 s.
    #[test]
    fn a_reload_fades_in_then_out() {
        let at = |ms| look_at(true, ms).unwrap();
        let first = at(0.0);
        assert_eq!(first.background, (0.15f32 * 255.0).ceil() / 255.0);
        assert_eq!((first.logo, first.bar), (0.0, Some(1.0)));
        let mid = at(250.0);
        assert_eq!((mid.background, mid.logo), ((0.5f32 * 255.0).ceil() / 255.0, 0.5));
        assert_eq!(at(800.0), Look { background: 1.0, logo: 1.0, bar: Some(1.0) }, "held until ready");
        assert!(at(1500.0).bar.is_some_and(|b| b < 0.6), "the bar fades from 1 s");
        let fading = at(2500.0);
        assert_eq!(fading.bar, None);
        assert!((fading.logo - 0.5).abs() < 1e-6);
        assert!(look_at(true, 2999.0).is_some());
        assert_eq!(look_at(true, 3000.0), None);
    }

    /// Monochrome Logo picks black; the layout follows Java's numbers.
    #[test]
    fn monochrome_logo_turns_the_background_black() {
        assert_eq!(background(true), 0x000000);
        assert_ne!(background(false), 0x000000);
        // 480 x 270 (1920 x 1080 at GUI scale 4): the logo is 67 high and
        // 268 wide, centred; the bar 10 high at 83.25%.
        let (logo, bar) = layout(480.0, 270.0);
        assert_eq!(logo, [106.0, 102.0, 268.0, 67.0]);
        assert_eq!(bar, [106.0, 219.0, 268.0, 10.0]);
        // A narrow window: three quarters of the width rules.
        let (logo, _) = layout(200.0, 400.0);
        assert_eq!(logo[3], 37.0);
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
