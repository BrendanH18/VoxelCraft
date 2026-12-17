//! v1.4 Track 3: Java 26.3's toasts over the game (`ToastManager`,
//! `AdvancementToast`, `RecipeToast`), with original drawing: five 32-pixel
//! slots down the right edge, the rest waiting their turn.
//!
//! [`Game::show_advancement_toast`] is the one way an advancement toast
//! starts.

use std::collections::VecDeque;

use voxelcraft::advancement::{self, AdvancementId, Frame};
use voxelcraft::crafting::book as rb;
use voxelcraft::env_cues::Cue;

use super::Game;
use super::advancements::{self, art};
use super::gui::style::{self, srgb, srgba};
use super::pad_menu::{self, Lists, Menu, Tab};
use crate::inventory::Stack;
use crate::item::Item;
use crate::render::ui::{Ui, WHITE};

const SLOTS: usize = 5;
const W: f32 = 160.0;
const H: f32 = 32.0;
/// `ToastInstance.SLIDE_ANIMATION_DURATION_MS`.
const SLIDE_MS: u64 = 600;
/// `AdvancementToast.DISPLAY_TIME` and `RecipeToast.DISPLAY_TIME`.
const DISPLAY_MS: f64 = rb::TOAST_MILLIS as f64;

/// One recipe toast entry: the workstation and the unlocked result.
#[derive(Clone, Copy, Debug)]
pub(super) struct RecipeEntry {
    pub station: Item,
    pub result: Stack,
}

#[derive(Clone, Debug)]
enum Toast {
    Advancement(AdvancementId),
    /// All unlocked recipes share one toast, shown for a while after the
    /// last of them (`shown` is when, in time fully visible).
    Recipes {
        entries: Vec<RecipeEntry>,
        changed: bool,
        shown: u64,
    },
}

impl Toast {
    fn wants_to_stay(&mut self, visible_for: u64, time: f64) -> bool {
        let since = match self {
            Toast::Advancement(_) => 0,
            Toast::Recipes { changed, shown, .. } => {
                if std::mem::take(changed) {
                    *shown = visible_for;
                }
                *shown
            }
        };
        ((visible_for - since) as f64) < DISPLAY_MS * time
    }
}

struct Shown {
    toast: Toast,
    slot: usize,
    /// When the current slide began; `None` before the first update.
    slide: Option<u64>,
    visible_at: u64,
    visible_for: u64,
    /// Pause both the slide and reading time while this row is offscreen.
    paused_at: Option<u64>,
    showing: bool,
    /// The part of the toast on screen.
    portion: f32,
}

#[derive(Default)]
pub(super) struct Toasts {
    shown: Vec<Shown>,
    /// Rows reserved by the current system notice above this stack.
    top: usize,
    queued: VecDeque<Toast>,
    /// Captures (`--toast`): toasts stay up.
    pub hold: bool,
}

impl Toasts {
    /// `AdvancementToast`, for an advancement that has one.
    fn advancement(&mut self, id: AdvancementId) {
        if advancement::get(id).toast {
            self.queued.push_back(Toast::Advancement(id));
        }
    }

    /// v1.5 Track 5: a copy of these advancement toasts, on screen or
    /// waiting, to wait their turn again in another view (captures).
    pub fn copy_advancements(&self) -> Self {
        let shown = self.shown.iter().map(|s| &s.toast);
        let queued = shown.chain(&self.queued).filter(|t| matches!(t, Toast::Advancement(_))).cloned().collect();
        Self { shown: Vec::new(), top: 0, queued, hold: self.hold }
    }

    /// v1.6: a data pack reload changed the advancement tree, so the
    /// advancement toasts' ids name nothing any more.
    pub fn forget_advancements(&mut self) {
        self.shown.retain(|s| !matches!(s.toast, Toast::Advancement(_)));
        self.queued.retain(|t| !matches!(t, Toast::Advancement(_)));
    }

    /// `RecipeToast.addOrUpdate`.
    pub fn recipe(&mut self, entry: RecipeEntry) {
        for toast in self.shown.iter_mut().map(|s| &mut s.toast).chain(&mut self.queued) {
            if let Toast::Recipes { entries, changed, .. } = toast {
                entries.push(entry);
                *changed = true;
                return;
            }
        }
        self.queued.push_back(Toast::Recipes { entries: vec![entry], changed: true, shown: 0 });
    }

    /// `ToastManager.update`, every frame, paused or not: slides, retires
    /// and starts toasts. `now` is in milliseconds and `time` the
    /// Notification Time option. Returns the sounds to play.
    pub fn update(&mut self, now: u64, time: f64) -> Vec<Cue> {
        self.update_in(now, time, 0..SLOTS, SLOTS)
    }

    fn visible(&self) -> impl Iterator<Item = &Shown> {
        self.shown.iter().filter(|s| s.paused_at.is_none())
    }

    fn update_in(&mut self, now: u64, time: f64, view: std::ops::Range<usize>, rows: usize) -> Vec<Cue> {
        self.top = view.start;
        let slots = rows.saturating_sub(view.start).min(view.len());
        let time = if self.hold { f64::INFINITY } else { time };
        let mut sounds = Vec::new();
        // Panels only affect admissions. A system notice or smaller view
        // can push a row offscreen. Reuse any holes before pausing it.
        let mut occupied = [false; SLOTS];
        for s in &self.shown {
            occupied[s.slot] = true;
        }
        self.shown.retain_mut(|s| {
            if s.slot >= view.len() {
                let Some(free) = occupied[..view.len()].iter().position(|&used| !used) else {
                    s.paused_at.get_or_insert(now);
                    return true;
                };
                occupied[free] = true;
                s.slot = free;
            }
            if let Some(start) = s.paused_at.take() {
                let paused = now - start;
                s.visible_at += paused;
                if let Some(slide) = &mut s.slide {
                    *slide += paused;
                }
            }
            let before = s.showing;
            let start = *s.slide.get_or_insert_with(|| {
                s.showing = true;
                now
            });
            if s.showing && now - start <= SLIDE_MS {
                s.visible_at = now;
            }
            s.visible_for = now - s.visible_at;
            let t = ((now - start) as f32 / SLIDE_MS as f32).min(1.0).powi(2);
            s.portion = if s.showing { t } else { 1.0 - t };
            let stay = s.toast.wants_to_stay(s.visible_for, time);
            if stay != s.showing {
                // A toast turned back partway keeps its place on screen.
                s.slide = Some(now.saturating_sub(((1.0 - s.portion) * SLIDE_MS as f32) as u64));
                s.showing = stay;
            }
            if s.showing != before && sounds.is_empty() {
                sounds.push(if s.showing { Cue::ToastIn } else { Cue::ToastOut });
            }
            s.showing || now - s.slide.unwrap_or(now) <= SLIDE_MS
        });
        let mut challenge = false;
        while self.shown.len() < slots
            && !self.queued.is_empty()
            && let Some(slot) = (0..slots).find(|i| self.shown.iter().all(|s| s.slot != *i))
        {
            let Some(toast) = self.queued.pop_front() else { break };
            challenge |= matches!(toast, Toast::Advancement(id) if advancement::get(id).frame == Frame::Challenge);
            self.shown.push(Shown {
                toast,
                slot,
                slide: None,
                visible_at: now,
                visible_for: 0,
                paused_at: None,
                showing: false,
                portion: 0.0,
            });
        }
        // Once however many start together.
        sounds.extend(challenge.then_some(Cue::ChallengeComplete));
        sounds
    }
}

/// Fixed layout only. Dragged stacks and tooltips follow the pointer and
/// must never cause a notice to blink in and out.
fn free_rows((w, h): (f32, f32), panel: Option<(f32, f32)>, captions: usize) -> usize {
    if w < W || h < H {
        return 0;
    }
    let gap = 2.;
    let mut height = if captions == 0 { h } else { (h - 40. - 10. * (captions - 1) as f32).floor() - gap };
    if let Some((right, top)) = panel
        && right + gap > w - W
    {
        height = height.min(top - gap);
    }
    ((height / H) as usize).min(SLOTS)
}

/// Controller inventories have a different grid and scale from the
/// host's. Include the one-pixel outline. Only the host draws captions.
fn follower_rows(size: super::gui::Size, items: Option<(Tab, Lists)>) -> usize {
    let panel = items.map(|(tab, lists)| {
        let ([x, y, w, _], _) = pad_menu::item_panel(size, tab, lists);
        (x + w + 1., y - 1.)
    });
    free_rows(size, panel, 0)
}

/// `AdvancementType.getDisplayName`.
fn heading(frame: Frame) -> &'static str {
    match frame {
        Frame::Task => "Advancement Made!",
        Frame::Challenge => "Challenge Complete!",
        Frame::Goal => "Goal Reached!",
    }
}

impl Game {
    /// Shows the toast for an advancement the player at this screen has
    /// just completed, if it has one. Later ones wait for a free slot.
    pub(super) fn show_advancement_toast(&mut self, id: AdvancementId) {
        self.toasts.advancement(id);
    }

    /// v1.5 Track 5: the same for split-screen player `name`, in their own
    /// view; a player without a view of their own here sees none.
    pub(super) fn show_split_advancement_toast(&mut self, name: &str, id: AdvancementId) {
        if self.split.follow.iter().any(|n| n == name) {
            self.split.toasts.entry(name.to_string()).or_default().advancement(id);
        }
    }

    /// Once a frame: the host's toasts and each split-screen view's, whose
    /// sounds all play here (`ToastManager` plays them as UI sounds).
    pub(super) fn toasts_frame(&mut self, screen: Option<((f32, f32), bool)>) {
        let now = self.started.elapsed().as_millis() as u64;
        let time = self.settings.notification_time;
        let mut cues = if self.settings.queue_notifications {
            let rows = screen.map_or(SLOTS, |(size, container)| {
                let bounds = container.then(|| self.notification_panel(size));
                free_rows(size, bounds, self.captions.len())
            });
            let top = self
                .system_toast
                .as_ref()
                .filter(|s| !s.finished(std::time::Instant::now()))
                .map_or(0, |s| (s.height() / H).ceil() as usize);
            let bottom = screen.map_or(SLOTS, |(size, _)| free_rows(size, None, 0));
            self.toasts.update_in(now, time, top..bottom, rows)
        } else {
            self.toasts.update(now, time)
        };
        let mut queues = std::mem::take(&mut self.split.toasts);
        queues.retain(|name, _| self.split.follow.contains(name));
        for (name, toasts) in &mut queues {
            if toasts.shown.is_empty() && toasts.queued.is_empty() {
                continue;
            }
            let (bottom, rows) = if self.settings.queue_notifications {
                self.view_ui_size(name).map_or((0, 0), |size| {
                    let bottom = free_rows(size, None, 0);
                    if toasts.queued.is_empty() {
                        return (bottom, bottom);
                    }
                    let items = match self.pad_menu(name) {
                        Some(Menu::Items { tab, .. }) => Some((tab, self.pad_lists(name, tab))),
                        _ => None,
                    };
                    (bottom, follower_rows(size, items))
                })
            } else {
                (SLOTS, SLOTS)
            };
            cues.extend(toasts.update_in(now, time, 0..bottom, rows));
        }
        self.split.toasts = queues;
        for cue in cues {
            self.audio.env(cue, None);
        }
    }

    pub(super) fn toasts_ui(&self, ui: &mut Ui) {
        self.toasts_of_ui(ui, &self.toasts);
    }

    /// v1.5 Track 5: one view's toasts, down its right edge.
    pub(super) fn toasts_of_ui(&self, ui: &mut Ui, toasts: &Toasts) {
        for s in toasts.visible() {
            super::pacing::moving();
            let (x, y) = (ui.size().0 - W * s.portion, (s.slot + toasts.top) as f32 * H);
            match &s.toast {
                Toast::Advancement(id) => self.advancement_toast_ui(ui, x, y, *id, s.visible_for),
                Toast::Recipes { entries, .. } => self.recipe_toast_ui(ui, x, y, entries, s.visible_for),
            }
        }
    }

    fn advancement_toast_ui(&self, ui: &mut Ui, x: f32, y: f32, id: AdvancementId, visible_for: u64) {
        let a = advancement::get(id);
        art::toast(ui, x, y, W, H);
        let colour = if a.frame == Frame::Challenge { 0xFF88FF } else { 0xFFFF00 };
        let lines = advancements::lines(&a.title, 125);
        if let [line] = &lines[..] {
            ui.text_flat(x + 30.0, y + 7.0, heading(a.frame), srgb(colour));
            ui.text_flat(x + 30.0, y + 18.0, line, WHITE);
        } else if visible_for < 1500 {
            // A long title takes the heading's place after a second and a half.
            let alpha = ((1500 - visible_for) as f32 / 300.0).min(1.0);
            ui.text_flat(x + 30.0, y + 11.0, heading(a.frame), srgba(colour, alpha));
        } else {
            let alpha = ((visible_for - 1500) as f32 / 300.0).min(1.0) * 252.0 / 255.0;
            let top = y + 16.0 - (lines.len() * 9 / 2) as f32;
            for (i, line) in lines.iter().enumerate() {
                ui.text_flat(x + 30.0, top + i as f32 * 9.0, line, srgba(0xFFFFFF, alpha));
            }
        }
        self.advancement_icon_ui(ui, x + 8.0, y + 8.0, id);
    }

    /// `RecipeToast`: the newest unlocks in turn.
    fn recipe_toast_ui(&self, ui: &mut Ui, x: f32, y: f32, entries: &[RecipeEntry], visible_for: u64) {
        style::panel(ui, x, y, W, H);
        ui.text_flat(x + 30.0, y + 7.0, rb::TOAST_TITLE, srgb(0x500050));
        ui.text_flat(x + 30.0, y + 18.0, rb::TOAST_DESCRIPTION, srgb(0x000000));
        let per = (DISPLAY_MS * self.settings.notification_time / entries.len() as f64).max(1.0);
        let entry = entries[(visible_for as f64 / per) as usize % entries.len()];
        self.stack_ui(ui, x + 7.0, y + 7.0, Stack { count: 1, ..entry.result });
        // The workstation, small in the corner (`RecipeToast`'s 0.6 scale).
        match (entry.station.icon_layer(), entry.station.block()) {
            (Some(layer), _) => ui.icon(x + 3.0, y + 3.0, 9.6, layer, WHITE),
            (None, Some(block)) => ui.block_icon(x + 3.0, y + 3.0, 9.6, block, false),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxelcraft::advancement::by_key;

    fn queue(t: &mut Toasts, key: &str) {
        t.queued.push_back(Toast::Advancement(by_key(key).unwrap()));
    }

    #[test]
    fn notices_clear_fixed_panels_creative_tabs_and_subtitles() {
        for scale in [1., 2., 3., 4.] {
            let (w, h) = (1280. / scale, 720. / scale);
            let panel = Some(((w + 176.) / 2., (h - 188.) / 2.));
            assert_eq!(free_rows((w, h), panel, 0), if scale < 3. { 5 } else { 0 });
            assert_eq!(free_rows((w, h), Some((w - 16., 70.)), 0), 2);
            assert_eq!(free_rows((w, h), Some((w - 16., 20.)), 0), 0);
        }
        assert_eq!(free_rows((320., 180.), None, 0), 5);
        assert_eq!(free_rows((320., 180.), None, 2), 4);
        assert_eq!(free_rows((320., 180.), None, 6), 2);
    }

    #[test]
    fn split_screen_queues_use_each_players_own_inventory_and_view() {
        let mut left = Toasts::default();
        queue(&mut left, "story/mine_stone");
        let mut right = left.copy_advancements();
        let inventory = Some((Tab::Inventory, Lists::default()));
        let view = (320., 180.);
        left.update_in(0, 1., 0..SLOTS, follower_rows(view, inventory));
        right.update_in(0, 1., 0..SLOTS, follower_rows(view, None));
        assert_eq!((left.queued.len(), right.shown.len()), (1, 1));
        left.update_in(500, 1., 0..SLOTS, follower_rows((640., 180.), inventory));
        assert_eq!(left.shown.len(), 1);
        let chest = Some((Tab::Chest(glam::IVec3::ZERO), Lists { container: 54, ..Default::default() }));
        assert_eq!(follower_rows((320., 280.), inventory), 2);
        assert_eq!(follower_rows((320., 280.), chest), 0);
    }

    #[test]
    fn hold_only_new_notices_and_keep_the_readers_clock() {
        let mut t = Toasts::default();
        queue(&mut t, "story/mine_stone");
        queue(&mut t, "nether/all_effects");
        assert!(t.update_in(500, 1., 0..SLOTS, 0).is_empty());
        assert_eq!(t.queued.len(), 2);
        assert!(t.update_in(1500, 1., 0..SLOTS, 1).is_empty());
        assert_eq!(t.update_in(1500, 1., 0..SLOTS, 1), [Cue::ToastIn]);
        t.update_in(1800, 1., 0..SLOTS, 0);
        assert_eq!(t.shown[0].portion, 0.25);
        t.update_in(2100, 1., 0..SLOTS, 0);
        t.update_in(3100, 1., 0..SLOTS, 0);
        assert_eq!(t.shown[0].visible_for, 1000);
        assert_eq!(t.shown[0].portion, 1.);
        assert_eq!(t.update_in(9000, 1., 0..SLOTS, 0), [Cue::ToastOut]);
        t.update_in(9700, 1., 0..SLOTS, 0);
        assert!(t.shown.is_empty());
        assert_eq!(t.queued.len(), 1);
        assert_eq!(t.update(10000, 1.), [Cue::ChallengeComplete]);
    }

    #[test]
    fn system_notices_reserve_only_the_rows_they_cover() {
        let mut t = Toasts::default();
        for _ in 0..5 {
            queue(&mut t, "story/mine_stone");
        }
        t.update_in(0, 1., 1..SLOTS, 5);
        assert_eq!((t.top, t.shown.len(), t.queued.len()), (1, 4, 1));
        t.update(1, 1.);
        assert_eq!((t.top, t.shown.len(), t.queued.len()), (0, 5, 0));
    }

    #[test]
    fn a_system_notice_pauses_the_last_active_row_without_restarting_it() {
        let mut t = Toasts::default();
        for _ in 0..5 {
            queue(&mut t, "story/mine_stone");
        }
        t.update(0, 1.);
        t.update(0, 1.);
        t.update(600, 1.);
        t.update(1600, 1.);
        assert!(t.update_in(1600, 1., 1..SLOTS, 5).is_empty());
        assert_eq!(t.visible().count(), 4);
        assert!(t.visible().all(|s| (t.top + s.slot + 1) as f32 * H <= 180.));
        assert!(t.update_in(4600, 1., 1..SLOTS, 5).is_empty());
        assert_eq!(t.shown[4].visible_for, 1000);
        assert!(t.update(4600, 1.).is_empty());
        assert_eq!(t.visible().count(), 5);
        assert_eq!((t.shown[4].portion, t.shown[4].visible_for), (1., 1000));
        assert_eq!(t.update(5600, 1.), [Cue::ToastOut]);
        t.update(6201, 1.);
        assert_eq!(t.shown.len(), 1);
        assert_eq!(t.update(8600, 1.), [Cue::ToastOut]);
    }

    #[test]
    fn toasts_are_timed_like_javas() {
        let mut t = Toasts::default();
        queue(&mut t, "story/mine_stone");
        assert!(t.update(1000, 1.0).is_empty(), "placed, not yet sliding");
        assert_eq!(t.update(1000, 1.0), [Cue::ToastIn]);
        t.update(1300, 1.0);
        assert_eq!(t.shown[0].portion, 0.25);
        t.update(1600, 1.0);
        assert_eq!((t.shown[0].portion, t.shown[0].visible_for), (1.0, 0));
        assert!(t.update(6599, 1.0).is_empty());
        assert_eq!(t.update(6600, 1.0), [Cue::ToastOut]);
        t.update(6900, 1.0);
        assert_eq!(t.shown[0].portion, 0.75);
        t.update(7200, 1.0);
        assert_eq!(t.shown.len(), 1);
        t.update(7201, 1.0);
        assert!(t.shown.is_empty());
    }

    #[test]
    fn five_show_at_once_and_a_challenge_sounds_once() {
        let mut t = Toasts::default();
        for _ in 0..7 {
            queue(&mut t, "nether/all_effects");
        }
        assert_eq!(t.update(0, 1.0), [Cue::ChallengeComplete]);
        assert_eq!((t.shown.len(), t.queued.len()), (5, 2));
        assert_eq!(t.update(1, 1.0), [Cue::ToastIn], "one slide sound");
        t.update(700, 1.0);
        t.update(5701, 1.0);
        t.update(6400, 1.0);
        assert_eq!((t.shown.len(), t.queued.len()), (2, 0));
        assert_eq!(t.shown.iter().map(|s| s.slot).collect::<Vec<_>>(), [0, 1]);
    }

    #[test]
    fn recipes_share_a_toast_that_new_ones_keep_up() {
        let entry = RecipeEntry { station: Item::BRICK, result: Stack::new(Item::BRICK, 1) };
        let mut t = Toasts::default();
        t.recipe(entry);
        t.recipe(entry);
        queue(&mut t, "story/mine_stone");
        t.update(0, 1.0);
        t.update(0, 1.0);
        assert_eq!(t.shown.len(), 2);
        t.update(600, 1.0);
        t.update(3600, 1.0);
        t.recipe(entry);
        t.update(3601, 1.0);
        t.update(5600, 1.0);
        t.update(6300, 1.0);
        assert!(matches!(&t.shown[..], [Shown { toast: Toast::Recipes { entries, .. }, .. }] if entries.len() == 3));
        t.update(8700, 1.0);
        t.update(9400, 1.0);
        assert!(t.shown.is_empty());
    }
}
