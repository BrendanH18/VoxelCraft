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
    // v1.8 Track 5: the name with its styles.
    ui.styled(((sw - Ui::styled_width(&bar.name)) / 2.0).floor(), y - 9.0, &bar.name, WHITE);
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

/// Where custom bars go: from `y` down, 19 pixels apart, each starting
/// above a third of the screen (`BossHealthOverlay`'s
/// `j >= screenHeight / 3`).
pub(super) fn custom_bar_tops(count: usize, mut y: f32, sh: f32) -> Vec<f32> {
    let mut tops = Vec::new();
    while tops.len() < count && y < sh / 3.0 {
        tops.push(y);
        y += 19.0;
    }
    tops
}

/// Draws `shown` with their eased fills from `y` down ([`custom_bar_tops`]).
pub(super) fn custom_bars_ui(ui: &mut Ui, shown: &[Shown], fills: &[f32], sw: f32, sh: f32, y: f32) {
    for ((bar, &progress), top) in shown.iter().zip(fills).zip(custom_bar_tops(shown.len(), y, sh)) {
        bar_ui(ui, bar, progress, sw, top);
    }
}

impl Game {
    /// The custom bars this screen's player sees: the host's own, or the
    /// ones a LAN guest's snapshots bring.
    pub(super) fn custom_boss_bars(&self) -> Vec<Shown> {
        if self.lan.client.is_some() { self.lan.boss_bars.clone() } else { self.boss_bars.shown_to(&self.lan.profile) }
    }

    /// v1.6 Track 6: the boss bars split-screen player `name` sees, in
    /// their own view, stacked as the host's HUD stacks them: the Ender
    /// Dragon's near them, each Wither's in range, their raid's, then the
    /// `/bossbar` bars they were added to, with their own easing.
    pub(super) fn player_boss_bars_ui(&self, ui: &mut Ui, name: &str, bot: &super::agents::Bot, now: Instant) {
        let (sw, sh) = ui.size();
        let pos = bot.agent.session.player.pos;
        let mut y = 12.0;
        if let Some(health) = self.mobs.entities.fight.as_ref().and_then(|f| f.boss_bar(pos)) {
            super::hud::boss_bar_ui(ui, "Ender Dragon", health, sw);
            y += 19.0;
        }
        for progress in self.mobs.entities.wither_bars(pos) {
            super::wither::boss_bar_ui(ui, progress, sw, y);
            y += 19.0;
        }
        if let Some(bar) = self.mobs.entities.raids.bar_for(bot.id) {
            super::hud::raid_bar_ui(ui, &bar.title.text(), bar.progress, sw, y);
            y += 19.0;
        }
        let shown = self.boss_bars.shown_to(name);
        let fills = self.split.boss_bar_lerps.borrow_mut().entry(name.to_string()).or_default().at(&shown, now);
        custom_bars_ui(ui, &shown, &fills, sw, sh, y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.6 Track 6: bars stack 19 pixels apart from under the built-in
    /// bars and stop at a third of the view, so a split-screen player's
    /// half-height view shows fewer.
    #[test]
    fn custom_bars_stop_at_a_third_of_the_view() {
        assert_eq!(custom_bar_tops(3, 12.0, 480.0), [12.0, 31.0, 50.0]);
        assert_eq!(custom_bar_tops(5, 12.0, 120.0), [12.0, 31.0], "a half-height view's third is 40");
        assert_eq!(custom_bar_tops(2, 31.0, 90.0), Vec::<f32>::new(), "under the dragon's bar");
    }

    /// v1.6 Track 6: a split-screen player sees the bars they were added
    /// to, not the host's.
    #[test]
    fn each_player_sees_their_own_bars() {
        use voxelcraft::bossbar::BossBars;
        let mut bars = BossBars::default();
        bars.add("vc:host", "Host's");
        bars.add("vc:seat", "Player2's");
        bars.add_player("vc:host", "Host");
        bars.add_player("vc:seat", "Player2");
        let names = |p: &str| bars.shown_to(p).into_iter().map(|s| s.name).collect::<Vec<_>>();
        assert_eq!(names("Player2"), ["Player2's"]);
        assert_eq!(names("Host"), ["Host's"]);
    }

    #[test]
    fn fills_in_whole_pixels_as_java_does() {
        assert_eq!(filled(0.0), 0.0);
        assert_eq!(filled(0.001), 1.0);
        assert_eq!(filled(0.5), 91.0);
        assert_eq!(filled(1.0), 182.0);
    }
}
