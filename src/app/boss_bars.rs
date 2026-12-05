//! v1.5 Track 3: `/bossbar`'s bars on the HUD, laid out as Java's
//! `BossHealthOverlay` lays them out: 182 by 5 pixels, centred, the name
//! nine pixels above, 19 pixels a bar, under the dragon's, withers' and
//! the raid's bars, and none past a third of the screen. Drawn in plain
//! colour, as the dragon's and raid's bars are: the game ships none of
//! Java's sprites.

use std::time::Instant;

use voxelcraft::bossbar::{Shown, Style};

use super::Game;
use crate::render::ui::{Ui, WHITE};

/// `Mth.lerpDiscrete(progress, 0, 182)`: whole pixels, and at least one
/// for any progress.
fn filled(progress: f32) -> f32 {
    let p = progress.clamp(0.0, 1.0);
    (p * 181.0).floor() + if p > 0.0 { 1.0 } else { 0.0 }
}

fn rgba([r, g, b]: [u8; 3], a: f32) -> [f32; 4] {
    [f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, a]
}

/// One bar with its name, its top at `y`.
pub(super) fn bar_ui(ui: &mut Ui, bar: &Shown, progress: f32, sw: f32, y: f32) {
    let (w, x) = (182.0, (sw / 2.0 - 91.0).floor());
    let (fill, back) = bar.color.rgb();
    ui.text(((sw - Ui::text_width(&bar.name)) / 2.0).floor(), y - 9.0, &bar.name, WHITE);
    ui.rect(x, y, w, 5.0, [0.0, 0.0, 0.0, 0.8]);
    ui.rect(x + 1.0, y + 1.0, w - 2.0, 3.0, rgba(back, 0.9));
    let inner = (filled(progress) - 1.0).clamp(0.0, w - 2.0);
    if inner > 0.0 {
        ui.rect(x + 1.0, y + 1.0, inner, 3.0, rgba(fill, 1.0));
        let light = fill.map(|c| c.saturating_add((255 - c) / 2));
        ui.rect(x + 1.0, y + 1.0, inner, 1.0, rgba(light, 1.0));
    }
    if bar.style != Style::Progress {
        let n = bar.style.segments();
        for k in 1..n {
            let nx = (x + w * k as f32 / n as f32).floor();
            ui.rect(nx, y + 1.0, 1.0, 3.0, [0.0, 0.0, 0.0, 0.5]);
        }
    }
}

impl Game {
    /// The custom bars this screen's player sees: the host's own, or the
    /// ones a LAN guest's snapshots bring.
    pub(super) fn custom_boss_bars(&self) -> Vec<Shown> {
        if self.lan.client.is_some() { self.lan.boss_bars.clone() } else { self.boss_bars.shown_to(&self.lan.profile) }
    }

    /// Draws them from `y` down, stopping at a third of the screen.
    pub(super) fn custom_boss_bars_ui(&self, ui: &mut Ui, now: Instant, sw: f32, sh: f32, mut y: f32) {
        let shown = self.custom_boss_bars();
        let fills = self.boss_bar_lerp.borrow_mut().at(&shown, now);
        for (bar, progress) in shown.iter().zip(fills) {
            if y >= sh / 3.0 {
                break;
            }
            bar_ui(ui, bar, progress, sw, y);
            y += 19.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_in_whole_pixels_as_java_does() {
        assert_eq!(filled(0.0), 0.0);
        assert_eq!(filled(0.001), 1.0);
        assert_eq!(filled(0.5), 91.0);
        assert_eq!(filled(1.0), 182.0);
    }
}
