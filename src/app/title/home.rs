//! Java's title screen (`TitleScreen`): the logo, Singleplayer, Multiplayer,
//! then Options... and Quit Game side by side, with the version in the
//! bottom-left corner. VoxelCraft has no Realms, so Mods has its row (v1.13
//! Track 9), where Java's mod loaders put theirs too. The icon row under it
//! (Friends, Language, Accessibility) is left out and the rows close up,
//! evenly spaced. The update offer sits in the bottom-right
//! corner, where Java puts its copyright line. v0.18 Track 7: VoxelCraft's
//! own pixel-art wordmark (`art.rs`) takes Java's logo place, 30 GUI pixels
//! down and centred, over the panorama with no overlay (Java 26.3's
//! `panorama_overlay.png` is a single transparent pixel).

use super::{TitleHost, art, create, select};
use crate::app::gui::{BUTTON_H, BUTTON_W, Screen, Size, Step, Widget};
use crate::app::mods::screen::ModList;
use crate::app::options;
use crate::render::ui::{Ui, WHITE};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    Singleplayer,
    Multiplayer,
    Mods,
    Options,
    Quit,
    Update,
}

/// Quit Game writes `options.txt` first (v1.0 R17); if it can't, the
/// player sees why and chooses Quit Anyway or Cancel.
pub(in crate::app) fn quit<H: TitleHost>(host: &mut H) -> Step<H> {
    match host.save_settings() {
        Ok(()) => Step::Out(super::Action::Quit),
        Err(reason) => Step::push(options::quit_unsaved(reason, |_| Step::Out(super::Action::Quit))),
    }
}

/// Java's half-width buttons (Options... and Quit Game).
const HALF_W: f32 = 98.0;
const UPDATE_W: f32 = 100.0;
/// `LogoRenderer.DEFAULT_HEIGHT_OFFSET`.
const LOGO_Y: f32 = 30.0;

pub(in crate::app) struct Home;

impl Home {
    /// Java's `height / 4 + 48`, raised on short windows so the buttons
    /// stay clear of the version line and the update button.
    fn top((_, sh): Size) -> f32 {
        (sh / 4.0 + 48.0).min(sh - 116.0).max(64.0).floor()
    }
}

impl<H: TitleHost> Screen<H> for Home {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        String::new()
    }

    fn widgets(&self, host: &H, size: Size) -> Vec<Widget<Id>> {
        let (sw, sh) = size;
        let cx = (sw / 2.0).floor();
        let y = Self::top(size);
        let mut out = vec![
            Widget::button(Id::Singleplayer, [cx - 100.0, y, BUTTON_W, BUTTON_H], "Singleplayer").primary(),
            Widget::button(Id::Multiplayer, [cx - 100.0, y + 24.0, BUTTON_W, BUTTON_H], "Multiplayer"),
            Widget::button(Id::Mods, [cx - 100.0, y + 48.0, BUTTON_W, BUTTON_H], "Mods"),
            Widget::button(Id::Options, [cx - 100.0, y + 72.0, HALF_W, BUTTON_H], "Options..."),
            Widget::button(Id::Quit, [cx + 2.0, y + 72.0, HALF_W, BUTTON_H], "Quit Game"),
        ];
        if let Some(label) = host.update_offer() {
            out.push(Widget::button(Id::Update, [sw - UPDATE_W - 2.0, sh - BUTTON_H - 2.0, UPDATE_W, BUTTON_H], label));
        }
        out
    }

    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        match id {
            Id::Singleplayer => {
                let worlds = select::SelectWorld::new(host);
                // Java goes straight to Create New World while there are none.
                if worlds.is_empty() { Step::push(create::CreateWorld::new()) } else { Step::push(worlds) }
            }
            Id::Multiplayer => host.multiplayer(),
            Id::Mods => Step::push(ModList::default()),
            Id::Options => Step::push(options::Options),
            Id::Quit => quit(host),
            Id::Update => host.updates(),
        }
    }

    /// Escape does nothing on Java's title screen.
    fn back(&mut self, _: &mut H) -> Step<H> {
        Step::Stay
    }

    /// Nothing over the panorama, as in Java.
    fn background(&self, _: &H, _: &mut Ui, _: Size) {}

    fn draw(&self, host: &H, ui: &mut Ui, (sw, sh): Size, _: f32) {
        let (w, h) = art::wordmark_size();
        let (w, h) = (w as f32, h as f32);
        ui.image(((sw - w) / 2.0).floor(), LOGO_Y, w, h, [0.0, 0.0, w, h], WHITE);
        // v1.6 Track 4 (DEF-05): `SplashRenderer`, the packs' splash in
        // yellow, turned and pulsing beside the logo; v1.7 Track 4: not
        // with Hide Splash Texts on (`TitleScreen.extractRenderState`).
        if let Some((text, millis)) = host.splash().filter(|_| !host.settings().hide_splash_texts) {
            use voxelcraft::resource_pack::splash;
            let tw = Ui::text_width(&text);
            let k = splash::scale(millis, tw);
            let (ox, oy) = ((sw / 2.0).floor() + splash::OFFSET.0, splash::OFFSET.1);
            let (sin, cos) = splash::ANGLE.sin_cos();
            let start = ui.verts.len();
            ui.text(-(tw / 2.0).floor(), -8.0, &text, splash::COLOUR);
            ui.transform_since(start, |x, y| (ox + (x * cos - y * sin) * k, oy + (x * sin + y * cos) * k));
        }
        let version = format!("VoxelCraft {}", crate::update::Version::current().short());
        ui.text(2.0, sh - 10.0, &version, WHITE);
        if let Some(notice) = host.update_notice() {
            let room = sw - UPDATE_W - 12.0;
            ui.text(2.0, sh - 22.0, &crate::app::gui::fit(&notice, room), [0.6, 1.0, 0.6, 1.0]);
        }
    }
}
