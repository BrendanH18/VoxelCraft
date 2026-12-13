//! Accessibility Settings: Java 26.3's screen with the options VoxelCraft
//! has, in Java's order. Narrator, high contrast, notification time, glint,
//! narrator hotkey, minecart and block outline options are left out
//! until VoxelCraft has what they change. v1.10 Track 2 adds Monochrome
//! Logo after Hide Sky Flashes (`darkMojangStudiosBackground`), which
//! darkens the loading overlay ([`crate::app::loading`]). v1.0 final F6 adds the chat options Java
//! lists here (Chat Text Opacity, Line Spacing, Chat Delay) and Darkness
//! Pulsing. v0.18 Track 9 adds Closed Captions and the text
//! background pair the captions use, Track 2 Menu Background Blur, Track 8
//! Hide Sky Flashes and Track 7 Panorama Scroll Speed with the title
//! panorama. v1.7 Track 4 adds Hide Splash Texts.

use super::{Controls, OptionsHost, change, close, percent_label};
use crate::app::gui::{OptionList, Rect, Screen, Size, Step, Widget, on_off};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    Controls,
    Subtitles,
    MenuBlur,
    TextBackgroundOpacity,
    TextBackground,
    ChatOpacity,
    ChatLineSpacing,
    ChatDelay,
    NotificationTime,
    QueueNotifications,
    ViewBobbing,
    Distortion,
    FovEffects,
    DarknessPulsing,
    DamageTilt,
    HideSkyFlashes,
    MonochromeLogo,
    PanoramaSpeed,
    HideSplashTexts,
    Done,
}

pub(in crate::app) struct Accessibility;

impl<H: OptionsHost> Screen<H> for Accessibility {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        "Accessibility Settings".into()
    }

    fn list(&self, _: &H, size: Size) -> Option<Rect> {
        Some(OptionList::<Id>::rect(size))
    }

    fn widgets(&self, host: &H, size: Size) -> Vec<Widget<Id>> {
        let s = host.settings();
        let z = [0.0; 4];
        let mut list = OptionList::new(size);
        // Java's first row is Narrator and a link to Controls.
        list.pair(Widget::button(Id::Controls, z, "Controls..."), None);
        list.pairs(vec![
            Widget::button(Id::Subtitles, z, format!("Closed Captions: {}", on_off(s.show_subtitles)))
                .tooltip("Enables captions for sounds played in the game."),
            super::menu_blur_slider(Id::MenuBlur, s.menu_blur),
            // `Options.percentValueLabel`: no OFF at zero.
            Widget::slider(
                Id::TextBackgroundOpacity,
                z,
                format!("Text Background Opacity: {}%", (s.text_background_opacity * 100.0).round() as i32),
                s.text_background_opacity,
                100,
            ),
            Widget::button(
                Id::TextBackground,
                z,
                format!("Text Background: {}", if s.background_for_chat_only { "Chat" } else { "Everywhere" }),
            ),
            super::chat::opacity_slider(Id::ChatOpacity, &s.chat),
            super::chat::line_spacing_slider(Id::ChatLineSpacing, &s.chat),
            super::chat::delay_slider(Id::ChatDelay, &s.chat),
            // v1.0 second gap round R16: Java's Notification Time after the
            // chat options: `options.multiplier` ("1.0x"), tenths from 0.5
            // to 10 (`IntRange(5, 100)` over ten).
            Widget::slider(
                Id::NotificationTime,
                z,
                notification_time_label(s.notification_time),
                ((s.notification_time - 0.5) / 9.5) as f32,
                95,
            )
            .tooltip("Affects the length of time that all notifications stay visible on the screen."),
            Widget::button(Id::ViewBobbing, z, format!("View Bobbing: {}", on_off(s.view_bobbing))),
            Widget::slider(Id::Distortion, z, percent_label("Distortion Effects", s.distortion), s.distortion, 100)
                .tooltip(
                    "Strength of Nausea and Nether Portal screen distortion effects.\nAt lower values, the Nausea effect is replaced with a green overlay.",
                ),
            // Java's slider moves the square root of the value.
            Widget::slider(Id::FovEffects, z, percent_label("FOV Effects", s.fov_effects), s.fov_effects.sqrt(), 100)
                .tooltip("Controls how much the field of view can change with gameplay effects."),
            // `percentValueOrOffLabel`; like FOV Effects the slider moves
            // the square root (`UnitDouble.xmap(Mth::square, Math::sqrt)`).
            Widget::slider(
                Id::DarknessPulsing,
                z,
                percent_label("Darkness Pulsing", s.darkness_effect_scale),
                s.darkness_effect_scale.sqrt(),
                100,
            )
            .tooltip("Controls how much the Darkness effect pulses when a Warden or Sculk Shrieker gives it to you."),
            Widget::slider(Id::DamageTilt, z, percent_label("Damage Tilt", s.damage_tilt), s.damage_tilt, 100)
                .tooltip("The amount of camera shake caused by being hurt."),
            // Java's `options.hideLightningFlashes`, after Darkness Pulsing
            // (not in VoxelCraft yet) and Damage Tilt.
            Widget::button(
                Id::HideSkyFlashes,
                z,
                format!("Hide Sky Flashes: {}", on_off(s.hide_lightning_flashes)),
            )
            .tooltip(
                "Prevents Lightning Bolts or other environmental effects from making the sky flash. The sources of flashes themselves will still be visible.",
            ),
            // v1.10 Track 2: `options.darkMojangStudiosBackgroundColor`,
            // after Hide Lightning Flashes as in Java's list.
            Widget::button(Id::MonochromeLogo, z, format!("Monochrome Logo: {}", on_off(s.monochrome_logo)))
                .tooltip(MONOCHROME_LOGO_TOOLTIP),
            // `Options.percentValueLabel`, like the text background's.
            Widget::slider(
                Id::PanoramaSpeed,
                z,
                format!(
                    "{}: {}%",
                    voxelcraft::title::options::PANORAMA_SPEED_LABEL,
                    (s.panorama_speed * 100.0).round() as i32
                ),
                s.panorama_speed as f32,
                100,
            ),
            // v1.7 Track 4 (DEF-05): `options.hideSplashTexts`, after
            // Panorama Scroll Speed as in Java's list.
            Widget::button(Id::HideSplashTexts, z, format!("Hide Splash Texts: {}", on_off(s.hide_splash_texts)))
                .tooltip("Hides the yellow splash text in the main menu."),
            Widget::button(Id::QueueNotifications, z, format!("Queue Notices: {}", on_off(s.queue_notifications)))
                .tooltip("Wait for space above inventory panels and subtitles before showing new recipe and advancement notices. Visible notices finish normally."),
        ]);
        list.done(Widget::button(Id::Done, z, "Done"), size)
    }

    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        match id {
            Id::Controls => return Step::push(Controls),
            Id::ViewBobbing => change(host, |s| s.view_bobbing = !s.view_bobbing),
            Id::Subtitles => change(host, |s| s.show_subtitles = !s.show_subtitles),
            Id::TextBackground => change(host, |s| s.background_for_chat_only = !s.background_for_chat_only),
            Id::HideSkyFlashes => change(host, |s| s.hide_lightning_flashes = !s.hide_lightning_flashes),
            Id::HideSplashTexts => change(host, |s| s.hide_splash_texts = !s.hide_splash_texts),
            Id::QueueNotifications => change(host, |s| s.queue_notifications = !s.queue_notifications),
            Id::MonochromeLogo => change(host, |s| s.monochrome_logo = !s.monochrome_logo),
            Id::Done => return close(host),
            _ => {}
        }
        Step::Stay
    }

    fn slide(&mut self, host: &mut H, id: Id, t: f32) {
        if id == Id::ChatDelay {
            change(host, |s| s.chat.delay = super::chat::delay_at(t));
            return;
        }
        if id == Id::NotificationTime {
            change(host, |s| s.notification_time = notification_time_at(t));
            return;
        }
        let t = (t * 100.0).round() / 100.0;
        match id {
            Id::Distortion => change(host, |s| s.distortion = t),
            Id::FovEffects => change(host, |s| s.fov_effects = t * t),
            Id::DarknessPulsing => change(host, |s| s.darkness_effect_scale = t * t),
            Id::ChatOpacity => change(host, |s| s.chat.opacity = t),
            Id::ChatLineSpacing => change(host, |s| s.chat.line_spacing = t),
            Id::ChatDelay | Id::NotificationTime => {}
            Id::DamageTilt => change(host, |s| s.damage_tilt = t),
            Id::TextBackgroundOpacity => change(host, |s| s.text_background_opacity = t),
            Id::MenuBlur => change(host, |s| s.menu_blur = super::menu_blur_at(t)),
            Id::PanoramaSpeed => change(host, |s| s.panorama_speed = f64::from(t)),
            _ => {}
        }
    }

    fn back(&mut self, host: &mut H) -> Step<H> {
        close(host)
    }
}

/// v1.10 Track 2: Java's `options.darkMojangStudiosBackgroundColor.tooltip`,
/// naming the game's own loading screen rather than Mojang Studios'.
pub(in crate::app) const MONOCHROME_LOGO_TOOLTIP: &str = "Changes the loading screen background color to black.";

/// v1.0 second gap round R16: Java's Notification Time label,
/// `options.multiplier` of the double ("Notification Time: 1.0x").
pub(in crate::app) fn notification_time_label(value: f64) -> String {
    format!("Notification Time: {value:?}x")
}

/// The slider position `t` (0..1) as Notification Time: one of 96 tenths
/// from 0.5 to 10.
pub(in crate::app) fn notification_time_at(t: f32) -> f64 {
    f64::from((5.0 + (t.clamp(0.0, 1.0) * 95.0).round()) as u16) / 10.0
}
