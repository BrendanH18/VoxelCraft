//! v1.0 R17b: Java 26.3's `SystemToast` as `ToastManager` shows it, for the
//! title screens' world backups (`EditWorldScreen.makeBackupAndShowToast`).
//!
//! The toast slides in from the top right over 600 ms (`ToastInstance`:
//! the visible part is the animation's progress squared), stays for
//! `SystemToastId`'s 5000 ms, and slides out over 600 ms. Its title is
//! yellow (`-256`) at (18, 7), the message lines white below it every 12
//! pixels, without shadows; lines are cut at 200 pixels, and the toast is
//! `max(160, widest line) + 30` wide and `20 + 12 * lines` tall. The
//! background follows `toast/system`'s look (a black edge, a 2-pixel
//! #286485 border, a #082C4C field, an exclamation mark at the left) drawn
//! with rectangles; the mark is VoxelCraft's own.

use std::time::Instant;

use super::wrap;
use crate::render::ui::{Ui, rgb};

/// `ToastInstance`'s slide, in milliseconds.
const SLIDE_MS: f32 = 600.0;
/// `SystemToastId`'s default display time.
const DISPLAY_MS: f32 = 5000.0;
/// `SystemToast.MAX_LINE_SIZE`.
const LINE_WIDTH: f32 = 200.0;
const LINE: f32 = 12.0;
const TEXT_X: f32 = 18.0;

pub(in crate::app) struct SystemToast {
    title: Vec<String>,
    message: Vec<String>,
    shown: Instant,
}

impl SystemToast {
    pub fn new(title: &str, message: &str, now: Instant) -> Self {
        let lines = |text: &str| if text.is_empty() { Vec::new() } else { wrap(text, LINE_WIDTH) };
        Self { title: wrap(title, LINE_WIDTH), message: lines(message), shown: now }
    }

    /// `recalculateWidth`: the widest line, at least 160, and 30 more.
    pub fn width(&self) -> f32 {
        let widest = self.title.iter().chain(&self.message).map(|l| Ui::text_width(l)).fold(0.0, f32::max);
        widest.max(160.0) + 30.0
    }

    /// `height`: 20, 12 per title line after the first, 12 per message
    /// line (at least one).
    pub fn height(&self) -> f32 {
        20.0 + (self.title.len().max(1) - 1) as f32 * LINE + self.message.len().max(1) as f32 * LINE
    }

    /// The part of the toast on screen `ms` after it was shown.
    pub fn portion(ms: f32) -> f32 {
        let ease = |t: f32| (t / SLIDE_MS).clamp(0.0, 1.0).powi(2);
        if ms < SLIDE_MS + DISPLAY_MS { ease(ms) } else { 1.0 - ease(ms - SLIDE_MS - DISPLAY_MS) }
    }

    pub fn finished(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.shown).as_secs_f32() * 1000.0 > 2.0 * SLIDE_MS + DISPLAY_MS
    }

    /// The title's and message's lines.
    #[cfg(test)]
    pub fn lines(&self) -> (&[String], &[String]) {
        (&self.title, &self.message)
    }

    /// Draws the toast in the first slot at the top right of `ui`.
    pub fn draw(&self, ui: &mut Ui, now: Instant) {
        let ms = now.saturating_duration_since(self.shown).as_secs_f32() * 1000.0;
        let portion = Self::portion(ms);
        if portion <= 0.0 || self.finished(now) {
            return;
        }
        crate::app::pacing::moving();
        let (w, h) = (self.width(), self.height());
        let x = ui.size().0 - w * portion;
        // `toast/system`: a black edge, a 2-pixel border and the field.
        ui.rect(x, 0.0, w, h, rgb(0x000000));
        ui.rect(x + 1.0, 1.0, w - 2.0, h - 2.0, rgb(0x286485));
        ui.rect(x + 3.0, 3.0, w - 6.0, h - 6.0, rgb(0x082C4C));
        // The exclamation mark left of the text.
        let (mark, edge) = (rgb(0xCAB60D), rgb(0x5C5C00));
        for (top, rows) in [(8.0, 11.0), (21.0, 4.0)] {
            ui.rect(x + 8.0, top, 4.0, rows, edge);
            ui.rect(x + 8.0, top, 3.0, rows - 1.0, mark);
            ui.rect(x + 8.0, top, 1.0, rows - 1.0, rgb(0xFFFFFF));
        }
        let mut y = if self.message.is_empty() { 12.0 } else { 7.0 };
        for line in &self.title {
            ui.text_flat(x + TEXT_X, y, line, rgb(0xFFFF00));
            y += LINE;
        }
        for line in &self.message {
            ui.text_flat(x + TEXT_X, y, line, rgb(0xFFFFFF));
            y += LINE;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_system_toast_is_sized_and_timed_as_javas() {
        let now = Instant::now();
        let toast = SystemToast::new("Backed up: New World", "Size: 1 MB", now);
        assert_eq!((toast.width(), toast.height()), (190.0, 32.0));
        let reason = "The backup couldn't be written because the disk holding the backups folder is full";
        let wide = SystemToast::new("Backup failed", reason, now);
        let lines = wide.lines().1.len();
        assert!(lines >= 2, "message lines are cut at 200 pixels");
        assert!(wide.width() <= 230.0 && wide.width() > 190.0, "{}", wide.width());
        assert_eq!(wide.height(), 20.0 + 12.0 * lines as f32);
        assert_eq!(SystemToast::new("Title", "", now).height(), 32.0);
        // In over 600 ms (eased), 5 s shown, out over 600 ms.
        assert_eq!(SystemToast::portion(0.0), 0.0);
        assert_eq!(SystemToast::portion(300.0), 0.25);
        assert_eq!(SystemToast::portion(600.0), 1.0);
        assert_eq!(SystemToast::portion(5600.0), 1.0);
        assert_eq!(SystemToast::portion(5900.0), 0.75);
        assert_eq!(SystemToast::portion(6200.0), 0.0);
        assert!(!toast.finished(now + std::time::Duration::from_millis(6000)));
        assert!(toast.finished(now + std::time::Duration::from_millis(6300)));
        let mut ui = Ui::with_scale(640.0, 360.0, 1.0);
        toast.draw(&mut ui, now + std::time::Duration::from_millis(1000));
        let xs = ui.verts.iter().map(|v| (v.pos[0] + 1.0) / 2.0 * 640.0);
        let left = xs.fold(f32::MAX, f32::min);
        assert!((left - (640.0 - 190.0)).abs() < 0.5, "fully in at the top right: {left}");
    }
}
