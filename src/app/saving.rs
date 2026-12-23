//! v1.14 Track 7: "Saving world" in the bottom right corner while the world
//! saves (`Hud.tickAutosaveIndicator`, `Hud.extractSavingIndicator`,
//! Java 26.4.1), under the Autosave Indicator option.

use std::sync::Arc;

use voxelcraft::text::Text;

use super::Game;
use crate::render::ui::Ui;

/// `menu.savingLevel`.
const SAVING: &str = "Saving world";

/// Seconds in a client tick: the indicator eases in real time, a paused
/// game's save included.
const TICK: f32 = 0.05;

/// How far the words have eased in.
#[derive(Default)]
pub(super) struct Indicator {
    /// A save began since the last tick: one that ended before it still
    /// shows for that tick.
    began: bool,
    /// Held by each save whose records the I/O thread is still writing.
    writing: Arc<()>,
    value: f32,
    last: f32,
    /// Seconds into the current tick.
    into: f32,
}

impl Indicator {
    /// The world is being saved.
    pub fn begin(&mut self) {
        self.began = true;
    }

    /// Fully shown, for a capture of it.
    pub fn hold(&mut self) {
        (self.began, self.last, self.value) = (true, 1.0, 1.0);
    }

    /// The save goes on until `world`'s I/O thread has written what is
    /// queued now.
    pub fn follow(&self, world: &crate::world::World) {
        if let Some(regions) = world.regions() {
            let writing = self.writing.clone();
            regions.after_writes(move || {
                drop(writing);
                Ok(())
            });
        }
    }

    /// `dt` real seconds pass.
    pub fn advance(&mut self, dt: f32) {
        self.into += dt.min(1.0);
        while self.into >= TICK {
            self.into -= TICK;
            let saving = std::mem::take(&mut self.began) || Arc::strong_count(&self.writing) > 1;
            self.last = self.value;
            self.value += (f32::from(u8::from(saving)) - self.value) * 0.2;
        }
    }

    /// The words' opacity now, in the 256 steps Java draws text in.
    fn opacity(&self) -> f32 {
        let shown = self.last + (self.value - self.last) * (self.into / TICK);
        (255.0 * shown.clamp(0.0, 1.0)).floor() / 255.0
    }
}

impl Game {
    /// Draws the indicator, over a screen too and with the HUD hidden.
    pub(super) fn saving_ui(&self, ui: &mut Ui) {
        let opacity = self.saving.opacity();
        if !self.settings.show_autosave_indicator || opacity <= 0.0 {
            return;
        }
        let text = Text::from(SAVING);
        let (w, h) = ui.size();
        let x = w - voxelcraft::text::width(&text) as f32 - 5.0;
        self.backed_text(ui, x, h - 9.0 - 5.0, &text, [1.0, 1.0, 1.0, opacity]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fifth of the way to full each tick while a save runs, and back
    /// down after it.
    #[test]
    fn the_words_ease_in_and_out() {
        let mut shown = Indicator::default();
        shown.advance(TICK * 1.01);
        assert_eq!(shown.opacity(), 0.0, "nothing saves");
        shown.begin();
        let save = shown.writing.clone();
        shown.advance(TICK);
        assert!((shown.value - 0.2).abs() < 1e-6);
        shown.advance(TICK);
        assert!((shown.value - 0.36).abs() < 1e-6);
        shown.advance(1.0);
        assert!(shown.opacity() > 0.95);
        drop(save);
        shown.advance(TICK);
        assert!(shown.value < 0.85);
        for _ in 0..3 {
            shown.advance(1.0);
        }
        assert_eq!(shown.opacity(), 0.0);
        // A save over within a tick still flickers in.
        let mut shown = Indicator::default();
        shown.begin();
        shown.advance(TICK * 1.01);
        assert!((shown.value - 0.2).abs() < 1e-6);
    }
}
