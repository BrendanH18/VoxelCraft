//! v1.0 R17: Edit World's Optimize World. Java 26.3's `BackupConfirmScreen`
//! with its Erase Cached Data checkbox (as `EditWorldScreen` opens it), then
//! `OptimizeWorldScreen` while [`voxelcraft::optimize`] (Java's
//! `WorldUpgrader`) runs on its own thread, back to the world list when it
//! finishes or is canceled.
//!
//! v1.1 Track 1 (#129): Java's Cancel joins the worker
//! (`WorldUpgrader.cancel`), so its screen stays until the worker has
//! stopped at a safe boundary. Here the render thread doesn't block: Cancel
//! greys out, the status line says [`CANCELING`] (Java has no string for
//! it: its frozen screen says nothing), and the screen goes back to the
//! world list once the worker has stopped and released the world.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use super::{TitleHost, prompts};
use crate::app::gui::{BUTTON_H, Look, Notice, Rect, Screen, Size, Step, Widget, style, wrap};
use crate::render::ui::{Ui, WHITE};
use voxelcraft::optimize::{self, Progress, Stage};

const LINE: f32 = 9.0;
/// `optimizeWorld.confirm.description`.
const DESCRIPTION: &str = "This will attempt to optimize your world by making sure all data is stored in the most \
                           recent game format. This can take a very long time, depending on your world. Once done, \
                           your world may play faster but will no longer be compatible with older versions of the \
                           game. Are you sure you wish to proceed?";
/// The checkbox label's colour (`-2039584`, 0xFFE0E0E0) and the progress
/// screen's grey (`-6250336`, 0xFFA0A0A0).
const CHECKBOX_TEXT: u32 = 0xE0E0E0;
const INFO_TEXT: u32 = 0xA0A0A0;
/// `Checkbox.getBoxSize`: the font's line height plus 8.
const BOX: f32 = 17.0;
/// The status line while a canceled job finishes its current safe write
/// boundary (original: Java's screen freezes instead).
pub(in crate::app) const CANCELING: &str = "Canceling...";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum ConfirmId {
    EraseCache,
    Backup,
    Skip,
    Cancel,
}

/// "Optimize World": back up and optimize, optimize, or cancel, with the
/// Erase Cached Data checkbox.
pub(in crate::app) struct OptimizeConfirm {
    dir: String,
    name: String,
    stale: Rc<Cell<bool>>,
    erase_cache: bool,
}

impl OptimizeConfirm {
    pub fn new(dir: String, name: String, stale: Rc<Cell<bool>>) -> Self {
        Self { dir, name, stale, erase_cache: false }
    }

    /// The description's lines and `textSize`, `(lines + 1) * 9`.
    fn text(size: Size) -> (Vec<String>, f32) {
        let lines = wrap(DESCRIPTION, size.0 - 50.0);
        let n = lines.len();
        (lines, (n + 1) as f32 * LINE)
    }

    fn proceed<H: TitleHost>(&self, host: &mut H, backup: bool) -> Step<H> {
        let (dir, name, erase, stale) = (self.dir.clone(), self.name.clone(), self.erase_cache, self.stale.clone());
        if !backup {
            return Step::replace(OptimizeWorld::start(host, &dir, &name, erase, stale));
        }
        // The upgrade starts once the backup is made, or has failed: v1.0
        // R17b, Java's toast says which, and the world is optimized either
        // way (`conditionallyMakeBackupAndShowToast`).
        Step::replace(prompts::backup(host, &self.dir, move |host: &mut H, made| {
            prompts::backup_toast(host, &dir, made);
            Step::push(OptimizeWorld::start(host, &dir, &name, erase, stale))
        }))
    }
}

impl<H: TitleHost> Screen<H> for OptimizeConfirm {
    type Id = ConfirmId;

    fn title(&self, _: &H) -> String {
        // Drawn at Java's y 50 by `draw`.
        String::new()
    }

    fn widgets(&self, _: &H, size: Size) -> Vec<Widget<ConfirmId>> {
        let (_, text) = Self::text(size);
        let cx = (size.0 / 2.0).floor();
        let label = "Erase Cached Data";
        vec![
            Widget::custom(
                ConfirmId::EraseCache,
                [cx - 155.0 + 80.0, 76.0 + text, BOX + 4.0 + Ui::text_width(label), BOX],
            ),
            Widget::button(
                ConfirmId::Backup,
                [cx - 155.0, 100.0 + text, 150.0, BUTTON_H],
                "Create Backup and Optimize",
            ),
            Widget::button(
                ConfirmId::Skip,
                [cx - 155.0 + 160.0, 100.0 + text, 150.0, BUTTON_H],
                "I Know What I'm Doing!",
            ),
            Widget::button(ConfirmId::Cancel, [cx - 155.0 + 80.0, 124.0 + text, 150.0, BUTTON_H], "Cancel"),
        ]
    }

    fn activate(&mut self, host: &mut H, id: ConfirmId) -> Step<H> {
        match id {
            ConfirmId::EraseCache => {
                self.erase_cache = !self.erase_cache;
                Step::Stay
            }
            ConfirmId::Backup => self.proceed(host, true),
            ConfirmId::Skip => self.proceed(host, false),
            ConfirmId::Cancel => Step::Pop,
        }
    }

    fn draw(&self, _: &H, ui: &mut Ui, size: Size, _: f32) {
        let centred = |ui: &mut Ui, y: f32, text: &str| {
            ui.text(((size.0 - Ui::text_width(text)) / 2.0).floor(), y, text, WHITE);
        };
        centred(ui, 50.0, "Optimize World");
        for (i, line) in Self::text(size).0.iter().enumerate() {
            centred(ui, 70.0 + i as f32 * LINE, line);
        }
    }

    /// Java's `Checkbox`: a box with a tick when selected, its label right
    /// of it.
    fn draw_custom(&self, _: &H, ui: &mut Ui, _: ConfirmId, [x, y, _, _]: Rect, look: Look) {
        style::inset(ui, x, y, BOX, BOX, style::token::SLOT);
        if look.hovered || look.focused {
            style::outline(ui, [x, y, BOX, BOX], style::srgb(style::token::PANEL_LIGHT));
        }
        if self.erase_cache {
            // A tick: a short stroke down-right, then a long one up-right.
            for i in 0..4 {
                ui.rect(x + 4.0 + i as f32, y + 8.0 + i as f32, 2.0, 2.0, WHITE);
            }
            for i in 0..7 {
                ui.rect(x + 7.0 + i as f32, y + 10.0 - i as f32, 2.0, 2.0, WHITE);
            }
        }
        ui.text(x + BOX + 4.0, y + ((BOX - 8.0) / 2.0).floor(), "Erase Cached Data", style::srgb(CHECKBOX_TEXT));
    }
}

/// `OptimizeWorldScreen`: the counts, a bar split by dimension, the stage,
/// and Cancel.
pub(in crate::app) struct OptimizeWorld {
    name: String,
    stale: Rc<Cell<bool>>,
    progress: Arc<Progress>,
    /// Cancel was pressed: waiting for the worker to stop.
    canceling: bool,
}

impl OptimizeWorld {
    fn start<H: TitleHost>(host: &H, dir: &str, name: &str, erase_cache: bool, stale: Rc<Cell<bool>>) -> Self {
        let progress = optimize::start(host.saves_dir().join(dir), erase_cache);
        Self::with_progress(name, stale, progress)
    }

    /// The screen for a job already started.
    pub(in crate::app) fn with_progress(name: &str, stale: Rc<Cell<bool>>, progress: Arc<Progress>) -> Self {
        Self { name: name.to_string(), stale, progress, canceling: false }
    }

    /// The line above the bar: the stage, or [`CANCELING`] until a
    /// canceled job has stopped.
    pub(in crate::app) fn status(&self) -> &'static str {
        let stage = self.progress.stage();
        if self.canceling && !self.progress.finished() { CANCELING } else { stage.label() }
    }

    /// Back to the world list: this screen and Edit World go.
    fn to_list<H: TitleHost>(&self) -> Step<H> {
        self.stale.set(true);
        Step::Pop.then(Step::Pop)
    }
}

impl Drop for OptimizeWorld {
    /// `removed`: the upgrader stops with the screen, and the screen waits
    /// for it (`WorldUpgrader.cancel` joins the thread), so closing the
    /// game mid-job leaves the save at a safe boundary. The screen normally
    /// goes only once the job has finished, so this doesn't wait then.
    fn drop(&mut self) {
        self.progress.cancel();
        self.progress.wait();
    }
}

impl<H: TitleHost> Screen<H> for OptimizeWorld {
    type Id = ();

    fn title(&self, _: &H) -> String {
        format!("Optimizing World '{}'", self.name)
    }

    fn widgets(&self, _: &H, (sw, sh): Size) -> Vec<Widget<()>> {
        vec![
            Widget::button((), [(sw / 2.0).floor() - 100.0, (sh / 4.0).floor() + 150.0, 200.0, BUTTON_H], "Cancel")
                .enabled(!self.canceling),
        ]
    }

    /// `WorldUpgrader.cancel`: the job stops at its next safe boundary;
    /// [`Screen::tick`] goes back to the list once it has.
    fn activate(&mut self, _: &mut H, _: ()) -> Step<H> {
        self.progress.cancel();
        self.canceling = true;
        Step::Stay
    }

    /// `shouldCloseOnEsc` is false.
    fn back(&mut self, _: &mut H) -> Step<H> {
        Step::Stay
    }

    fn tick(&mut self, _: &mut H) -> Step<H> {
        match self.progress.stage() {
            Stage::Finished | Stage::Canceled => self.to_list(),
            Stage::Failed => {
                let e = self.progress.error().unwrap_or_default();
                self.to_list().then(Step::push(Notice::new(
                    "Failed to optimize the world",
                    vec![e, "Changes made before the failure were kept; the rest of the world is unchanged.".into()],
                )))
            }
            _ => Step::Stay,
        }
    }

    fn title_y(&self, _: Size, _: f32) -> f32 {
        20.0
    }

    fn draw(&self, _: &H, ui: &mut Ui, (sw, sh): Size, _: f32) {
        let grey = style::srgb(INFO_TEXT);
        let centred = |ui: &mut Ui, y: f32, text: &str| {
            ui.text(((sw - Ui::text_width(text)) / 2.0).floor(), y, text, grey);
        };
        let p = &self.progress;
        let (x0, x1) = ((sw / 2.0).floor() - 150.0, (sw / 2.0).floor() + 150.0);
        let y0 = (sh / 4.0).floor() + 100.0;
        let y1 = y0 + 10.0;
        centred(ui, y0 - LINE - 2.0, self.status());
        let total = p.total();
        if total == 0 {
            return;
        }
        ui.rect(x0 - 1.0, y0 - 1.0, x1 - x0 + 2.0, y1 - y0 + 2.0, [0.0, 0.0, 0.0, 1.0]);
        let (converted, skipped) = (p.converted(), p.skipped());
        let done = converted + skipped;
        ui.text(x0, 40.0, &format!("Upgraded chunks: {converted}"), grey);
        ui.text(x0, 40.0 + LINE + 3.0, &format!("Skipped chunks: {skipped}"), grey);
        ui.text(x0, 40.0 + (LINE + 3.0) * 2.0, &format!("Total chunks: {total}"), grey);
        let mut at = 0.0;
        for (colour, count) in p.bar_ends(done) {
            let end = (count * (x1 - x0) as usize / total) as f32;
            if end > at {
                ui.rect(x0 + at, y0, end - at, y1 - y0, style::argb(colour));
                at = end;
            }
        }
        centred(ui, y0 + 2.0 * LINE + 2.0, &format!("{done} / {total}"));
        centred(ui, y0 + ((y1 - y0) / 2.0).floor() - (LINE / 2.0).floor(), &format!("{}%", done * 100 / total));
    }
}
