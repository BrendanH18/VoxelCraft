//! Every Options screen at every window size, driven through the toolkit.

use std::cell::Cell;

use winit::event::MouseButton;
use winit::keyboard::KeyCode;

use super::*;
use crate::app::gui::{Key, Kind, Nav, Stack, inside};
use crate::app::keys::{Action, Input};
use crate::audio::SoundSource;
use crate::render::ui::Ui;

/// An options host without a window, renderer or world.
#[derive(Default)]
pub(in crate::app) struct Host {
    pub settings: Settings,
    pub applied: u32,
    no_shadow_sampling: bool,
    no_effects: bool,
    pub saves: Cell<u32>,
    /// Makes saving fail with this reason.
    pub save_error: Option<String>,
    pub fullscreen: u32,
    pub world: Option<WorldDifficulty>,
    pub window: Option<(u32, u32)>,
    /// v1.0 R17c: the host's game mode and the world's rules, in a world.
    pub mode: Option<crate::app::GameMode>,
    pub rules: Option<voxelcraft::rules::GameRules>,
    /// v1.0 R17d: the world's Allow Cheats and default game mode.
    pub allow: Option<bool>,
    pub default_mode: Option<crate::app::GameMode>,
    /// v1.5 Track 6 (DEF-04): the skins folder and a `--skin` file.
    pub skins: Option<std::path::PathBuf>,
    pub session_skin: Option<String>,
    /// v1.6 Track 4 (DEF-05): the packs, and the selection Done committed.
    pub packs: Option<voxelcraft::resource_pack::Repository>,
    pub committed: Option<Vec<String>>,
    /// v1.6 Track 6: each Choose Skin choice, for the reread it asks for.
    pub chosen: Vec<Option<usize>>,
}

impl super::super::gui::Host for Host {
    type Out = ();
    fn click(&mut self) {}
}

impl OptionsHost for Host {
    fn sun_supported(&self) -> bool {
        !self.no_shadow_sampling
    }
    fn effects_supported(&self) -> bool {
        !self.no_effects
    }
    fn settings(&self) -> &Settings {
        &self.settings
    }
    fn settings_mut(&mut self) -> &mut Settings {
        &mut self.settings
    }
    fn apply_settings(&mut self) {
        self.applied += 1;
    }
    fn save_settings(&self) -> Result<(), String> {
        self.saves.set(self.saves.get() + 1);
        self.save_error.clone().map_or(Ok(()), Err)
    }
    fn apply_fullscreen(&mut self) {
        self.fullscreen += 1;
    }
    fn window_size(&self) -> Option<(u32, u32)> {
        self.window
    }
    fn difficulty(&self) -> Option<WorldDifficulty> {
        self.world
    }
    fn set_difficulty(&mut self, level: Difficulty) {
        if let Some(d) = &mut self.world
            && !d.hardcore
            && !d.locked
        {
            d.level = level;
        }
    }
    fn lock_difficulty(&mut self) {
        if let Some(d) = &mut self.world {
            d.locked = true;
        }
    }
    fn personal_game_mode(&self) -> Option<crate::app::GameMode> {
        self.mode
    }
    fn set_personal_game_mode(&mut self, mode: crate::app::GameMode) {
        self.mode = Some(mode);
    }
    fn game_rules(&self) -> Option<voxelcraft::rules::GameRules> {
        self.rules.clone()
    }
    fn set_game_rules(&mut self, rules: voxelcraft::rules::GameRules) {
        self.rules = Some(rules);
    }
    fn allow_commands(&self) -> Option<bool> {
        self.allow
    }
    fn set_allow_commands(&mut self, allow: bool) {
        self.allow = Some(allow);
        // Force Game Mode: losing commands puts the player in the world's mode.
        if !allow && let Some(default) = self.default_mode {
            self.mode = Some(default);
        }
    }
    fn default_game_mode(&self) -> Option<crate::app::GameMode> {
        self.default_mode
    }
    fn set_default_game_mode(&mut self, mode: crate::app::GameMode) {
        self.default_mode = Some(mode);
    }
    fn skins_dir(&self) -> Option<std::path::PathBuf> {
        self.skins.clone()
    }
    fn session_skin(&self) -> Option<String> {
        self.session_skin.clone()
    }
    fn resource_packs(&self) -> Option<voxelcraft::resource_pack::Repository> {
        self.packs.clone()
    }
    fn commit_resource_packs(
        &mut self,
        mut repo: voxelcraft::resource_pack::Repository,
        model: &voxelcraft::resource_pack::SelectionModel,
    ) {
        model.commit(&mut repo);
        self.committed = Some(repo.selected);
    }

    fn skin_chosen(&mut self, seat: Option<usize>) {
        self.chosen.push(seat);
    }
}

fn world(level: Difficulty, hardcore: bool, locked: bool) -> Option<WorldDifficulty> {
    Some(WorldDifficulty { level, hardcore, locked })
}

/// From the smallest UI a split-screen view allows to a large window.
const SIZES: [Size; 6] =
    [(320.0, 180.0), (320.0, 240.0), (480.0, 270.0), (533.0, 300.0), (640.0, 360.0), (960.0, 540.0)];

/// Settings with the longest labels.
fn longest() -> Settings {
    let mut keys = crate::app::keys::Bindings::default();
    // A conflict, so the bracketed label and its stripe are laid out too.
    keys.set(Action::Drop, Input::Key(KeyCode::KeyW));
    keys.set(Action::Inventory, Input::Mouse(MouseButton::Forward));
    Settings {
        render_distance: 32,
        simulation_distance: 32,
        fov: 109.0,
        sensitivity: 2.95,
        volume: 0.99,
        music_volume: 0.99,
        record_volume: 0.99,
        weather_volume: 0.99,
        block_volume: 0.99,
        hostile_volume: 0.99,
        neutral_volume: 0.99,
        player_volume: 0.99,
        ambient_volume: 0.99,
        ui_volume: 0.99,
        enhanced_graphics: true,
        particles: crate::particles::Setting::Decreased,
        fullscreen: crate::app::fullscreen::Mode::Borderless,
        max_fps: 250,
        brightness: 0.99,
        gui_scale: 3,
        fov_effects: 0.99,
        distortion: 0.99,
        damage_tilt: 0.99,
        toggle_sneak: true,
        toggle_sprint: true,
        scroll_sensitivity: 0.0123,
        keys,
        ..Settings::default()
    }
}

fn check<S: Screen<Host>>(make: impl Fn() -> S, name: &str) {
    check_below(make, name, 20.0);
}

/// [`check`] for a screen whose title sits higher, so its widgets may
/// start at `top` (the Language screen's search box is at 17, under a
/// title at 4, as Java's header lays them out).
fn check_below<S: Screen<Host>>(make: impl Fn() -> S, name: &str, top: f32) {
    let worlds = [None, world(Difficulty::Peaceful, false, false), world(Difficulty::Hard, true, true)];
    for world in worlds {
        for size in SIZES {
            let host = Host { settings: longest(), world, window: Some((1920, 1080)), ..Host::default() };
            let screen = make();
            let widgets = screen.widgets(&host, size);
            let list = screen.list(&host, size);
            for w in &widgets {
                let [x, y, rw, rh] = w.rect;
                assert!(x >= 0.0 && x + rw <= size.0, "{name} {:?} on screen at {size:?}", w.id);
                // Labels wider than their widget scroll, as in Java.
                if let Kind::Button(l) | Kind::Slider { label: l, .. } = &w.kind {
                    assert!(Ui::text_width(l) <= rw * 1.6, "{name} {l:?} is readable while it scrolls");
                }
                if !w.scrolls {
                    assert!(y >= top && y + rh <= size.1, "{name} {:?} on screen at {size:?}", w.id);
                }
            }
            // The list stays clear of the title and the footer's Done.
            if let Some([_, top, _, h]) = list {
                assert!(top >= 20.0 && top + h <= size.1 - 20.0, "{name} list at {size:?}");
            }
            // Tab reaches every widget, each on screen and clickable when focused.
            let mut stack: Stack<Host> = Stack::default();
            stack.open(make());
            let mut host = host;
            let focusable =
                widgets.iter().filter(|w| w.enabled && !matches!(w.kind, Kind::Label(_) | Kind::Heading(_))).count();
            let mut seen = Vec::new();
            for _ in 0..focusable {
                stack.key(&mut host, &Key::new(KeyCode::Tab), size);
                let (shape, focus) = stack.peek(&host, size);
                let i = focus.expect("focused");
                assert!(shape.slots[i].shown, "{name} widget {i} scrolled into view at {size:?}");
                let [x, y, w, h] = shape.slots[i].rect;
                let hit = shape.slots.iter().position(|s| s.shown && inside(s.rect, (x + w / 2.0, y + h / 2.0)));
                assert_eq!(hit, Some(i), "{name} widget {i} overlaps another at {size:?}");
                seen.push(i);
            }
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len(), focusable, "{name}: Tab reaches every widget at {size:?}");
        }
    }
}

#[test]
fn every_options_screen_fits_and_every_widget_is_reachable() {
    check(|| Options, "Options");
    check(|| VideoSettings, "Video Settings");
    check(|| skin::SkinCustomization, "Skin Customization");
    check(|| skin::ChooseSkin::new(&Host::default()), "Choose Skin");
    check(|| MusicAndSounds, "Music & Sounds");
    check(|| Controls, "Controls");
    check(|| MouseSettings, "Mouse Settings");
    check(|| Accessibility, "Accessibility Settings");
    check(|| chat::ChatSettings, "Chat Settings");
    check(WorldOptions::default, "World Options");
    check(KeyBinds::default, "Key Binds");
    check(|| credits::CreditsAndAttribution, "Credits and Attribution");
    check(resource_packs::ResourcePacks::default, "Resource Packs");
    check(ModList::default, "Mods");
    check_below(language::Language::default, "Language", 17.0);
}

/// v1.6 Track 4 (DEF-05): the Resource Packs screen's icon zones select a
/// pack (onto the top of Selected) and move it, and Escape commits the
/// lists, bottom first.
#[test]
fn resource_packs_screen_selects_moves_and_commits() {
    let dir = std::env::temp_dir().join(format!("voxelcraft-pack-screen-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for name in ["a", "b"] {
        std::fs::create_dir_all(dir.join(name)).unwrap();
        let meta = r#"{"pack":{"description":"Test","min_format":104,"max_format":104}}"#;
        std::fs::write(dir.join(name).join("pack.mcmeta"), meta).unwrap();
    }
    let repo = voxelcraft::resource_pack::Repository::new(Some(dir.clone()));
    let mut host = Host { packs: Some(repo), ..Host::default() };
    let size = (640.0, 360.0);
    let mut stack: Stack<Host> = Stack::default();
    stack.open(Options);
    stack.open(resource_packs::ResourcePacks::default());
    stack.tick(&mut host, size);
    let mut click_at = |host: &mut Host, at: (f32, f32)| {
        stack.mouse_moved(host, at, size);
        stack.mouse_button(host, MouseButton::Left, true, size);
        stack.mouse_button(host, MouseButton::Left, false, size);
    };
    // The lists' first icons: Available's at x 109, Selected's at 339,
    // both from y 68 (header 49, list top 4, list title 13, row inset 2).
    let (available, selected, top) = (109.0, 339.0, 68.0);
    click_at(&mut host, (available + 16.0, top + 16.0));
    click_at(&mut host, (available + 16.0, top + 16.0));
    // Selected is now b, a, Default: move b down past a.
    click_at(&mut host, (selected + 24.0, top + 24.0));
    // The built-in pack can't be unselected: its left half does nothing.
    click_at(&mut host, (selected + 8.0, top + 2.0 * 36.0 + 16.0));
    stack.key(&mut host, &Key::new(KeyCode::Escape), size);
    assert_eq!(host.committed.as_deref(), Some(&["vanilla".to_string(), "file/b".into(), "file/a".into()][..]));
    assert_eq!(host.saves.get(), 1, "Done saves the options");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A slider's position and its number of steps.
fn slider_steps<S: Screen<Host>>(screen: &S, host: &Host, id: S::Id) -> Option<(f32, u32)> {
    screen.widgets(host, (640.0, 360.0)).into_iter().find_map(|w| match w.kind {
        Kind::Slider { value, steps, .. } if w.id == id => Some((value, steps)),
        _ => None,
    })
}

fn label<S: Screen<Host>>(screen: &S, host: &Host, id: S::Id) -> String {
    screen
        .widgets(host, (640.0, 360.0))
        .into_iter()
        .find_map(|w| match w.kind {
            Kind::Button(l) | Kind::Slider { label: l, .. } | Kind::Label(l) if w.id == id => Some(l),
            _ => None,
        })
        .unwrap_or_else(|| panic!("{id:?} has a label"))
}

fn sliders<S: Screen<Host>>(mut screen: S) {
    let mut host = Host::default();
    let ids: Vec<_> = screen
        .widgets(&host, (640.0, 360.0))
        .into_iter()
        .filter(|w| matches!(w.kind, Kind::Slider { .. }))
        .map(|w| w.id)
        .collect();
    assert!(!ids.is_empty());
    for id in ids {
        for t in [0.0, 1.0, 0.5] {
            screen.slide(&mut host, id, t);
            let (v, steps) = slider_steps(&screen, &host, id).unwrap();
            // A slider of few steps lands on its nearest step.
            let tolerance = (0.5 / steps as f32).max(0.03);
            assert!((v - t).abs() <= tolerance + 1e-6, "{id:?} at {t} reads {v}");
            assert_eq!(host.settings.clamped(), host.settings, "{id:?} gives valid settings");
        }
    }
    assert!(host.applied > 0, "slider changes are applied");
}

#[test]
fn sliders_cover_their_whole_range_both_ways() {
    sliders(Options);
    sliders(VideoSettings);
    sliders(MusicAndSounds);
    sliders(MouseSettings);
    sliders(Accessibility);
    sliders(chat::ChatSettings);
    let mut host = Host::default();
    VideoSettings.slide(&mut host, video::Id::RenderDistance, 0.2);
    assert_eq!(host.settings.render_distance, 8);
    assert_eq!(label(&VideoSettings, &host, video::Id::RenderDistance), "Render Distance: 16 Chunks");
}

#[test]
fn max_framerate_and_brightness_map_like_java() {
    let mut host = Host::default();
    let mut video = VideoSettings;
    assert_eq!(label(&video, &host, video::Id::MaxFps), "Max Framerate: 120 fps");
    video.slide(&mut host, video::Id::MaxFps, 1.0);
    assert_eq!((host.settings.max_fps, host.settings.frame_cap()), (260, None));
    assert_eq!(label(&video, &host, video::Id::MaxFps), "Max Framerate: Unlimited");
    video.slide(&mut host, video::Id::MaxFps, 0.0);
    assert_eq!(host.settings.frame_cap(), Some(10));
    // One arrow-key step is ten frames a second.
    let mut stack: Stack<Host> = Stack::default();
    stack.open(VideoSettings);
    stack.key(&mut host, &Key::new(KeyCode::Tab), (640.0, 360.0));
    stack.key(&mut host, &Key::new(KeyCode::ArrowRight), (640.0, 360.0));
    assert_eq!(host.settings.max_fps, 20);

    assert_eq!(label(&video, &host, video::Id::Brightness), "Brightness: Default");
    video.slide(&mut host, video::Id::Brightness, 0.0);
    assert_eq!(label(&video, &host, video::Id::Brightness), "Brightness: Moody");
    video.slide(&mut host, video::Id::Brightness, 1.0);
    assert_eq!(label(&video, &host, video::Id::Brightness), "Brightness: Bright");
    video.slide(&mut host, video::Id::Brightness, 0.37);
    assert_eq!(
        (host.settings.brightness, label(&video, &host, video::Id::Brightness)),
        (0.37, "Brightness: 37".into())
    );
}

#[test]
fn unsupported_sun_shadows_leave_choices_intact() {
    let mut host = Host { no_shadow_sampling: true, ..Default::default() };
    let mut video = VideoSettings;
    let before = host.settings.sun_shadows;
    let controls = video.widgets(&host, (320., 240.));
    let sun = controls.iter().find(|w| w.id == video::Id::SunShadows).unwrap();
    assert!(!sun.enabled);
    assert!(sun.tooltip.as_ref().unwrap().contains("device"));
    assert_eq!(label(&video, &host, video::Id::SunShadows), "Sun Shadows: Unavailable");
    video.activate(&mut host, video::Id::SunShadows);
    assert_eq!(host.settings.sun_shadows, before);
    assert_eq!(host.applied, 0);
}

/// v0.18 Track 6: Java's Entity Shadows toggle, on by default, after Mipmap Levels.
#[test]
fn entity_shadows_toggles_like_java() {
    let mut host = Host::default();
    let mut video = VideoSettings;
    assert_eq!(label(&video, &host, video::Id::EntityShadows), "Entity Shadows: ON");
    video.activate(&mut host, video::Id::EntityShadows);
    assert!(!host.settings.entity_shadows);
    assert_eq!(label(&video, &host, video::Id::EntityShadows), "Entity Shadows: OFF");
    let ids: Vec<_> = video.widgets(&host, (640.0, 360.0)).iter().map(|w| w.id).collect();
    let at = |id| ids.iter().position(|&i| i == id).unwrap();
    assert_eq!(at(video::Id::EntityShadows), at(video::Id::MipmapLevels) + 1);
    // v1.0 final F6: Entity Distance sits between them, as in Java.
    assert_eq!(at(video::Id::EntityDistance), at(video::Id::EntityShadows) + 1);
    assert_eq!(at(video::Id::MenuBlur), at(video::Id::EntityDistance) + 1);
}

/// v0.18 Track 3: Mipmap Levels is Java's slider: 0 to 4 in whole steps,
/// "OFF" at 0, right after Particles.
#[test]
fn mipmap_levels_is_javas_slider() {
    let java: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/java/26.3/mipmap_levels.json")).unwrap();
    let m = &java["mipmapLevels"];
    let format = |n: u32| {
        let label = m["label"].as_str().unwrap();
        if n == 0 {
            m["zero_format"].as_str().unwrap().replacen("%s", label, 1)
        } else {
            m["value_format"].as_str().unwrap().replacen("%s", label, 1).replacen("%s", &n.to_string(), 1)
        }
    };
    let mut host = Host::default();
    let mut video = VideoSettings;
    assert_eq!(label(&video, &host, video::Id::MipmapLevels), format(4));
    for (t, n) in [(0.0, 0), (0.24, 1), (0.5, 2), (0.76, 3), (1.0, 4)] {
        video.slide(&mut host, video::Id::MipmapLevels, t);
        assert_eq!(host.settings.mipmap_levels, n);
        assert_eq!(label(&video, &host, video::Id::MipmapLevels), format(n));
    }
    assert_eq!(format(0), "Mipmap Levels: OFF");
    // Java's order: Particles, then Mipmap Levels.
    let order = java["quality_options"].as_array().unwrap();
    let at = |k: &str| order.iter().position(|v| v == k).unwrap();
    assert_eq!(at("mipmapLevels"), at("particles") + 1);
    let ids: Vec<_> = video.widgets(&host, (640.0, 360.0)).into_iter().map(|w| w.id).collect();
    let pos = |id| ids.iter().position(|&i| i == id).unwrap();
    assert_eq!(pos(video::Id::MipmapLevels), pos(video::Id::Particles) + 1);
}

/// v1.2 Track 9: Biome Blend in Video Settings with Java's labels
/// (`options.biomeBlendRadius.N` in en_us.json), first in Quality &
/// Performance (before Render Distance), stepping 0 to 7.
#[test]
fn biome_blend_slider_uses_javas_labels_and_place() {
    let mut host = Host::default();
    let mut video = VideoSettings;
    assert_eq!(label(&video, &host, video::Id::BiomeBlend), "Biome Blend: 5x5 (Normal)");
    let labels = [
        "OFF (Fastest)",
        "3x3 (Fast)",
        "5x5 (Normal)",
        "7x7 (High)",
        "9x9 (Very High)",
        "11x11 (Extreme)",
        "13x13 (Showoff)",
        "15x15 (Maximum)",
    ];
    for (n, want) in labels.iter().enumerate() {
        video.slide(&mut host, video::Id::BiomeBlend, n as f32 / 7.0);
        assert_eq!(host.settings.biome_blend, n as u8);
        assert_eq!(label(&video, &host, video::Id::BiomeBlend), format!("Biome Blend: {want}"));
    }
    let java: serde_json::Value =
        serde_json::from_str(include_str!("../../../tests/fixtures/java/26.3/mipmap_levels.json")).unwrap();
    let order = java["quality_options"].as_array().unwrap();
    assert_eq!(order[0], "biomeBlendRadius");
    assert_eq!(order[1], "renderDistance");
    let ids: Vec<_> = video.widgets(&host, (640.0, 360.0)).into_iter().map(|w| w.id).collect();
    let pos = |id| ids.iter().position(|&i| i == id).unwrap();
    assert_eq!(pos(video::Id::BiomeBlend), pos(video::Id::Graphics) + 1);
    assert_eq!(pos(video::Id::RenderDistance), pos(video::Id::BiomeBlend) + 1);
}

#[test]
fn gui_scale_cycles_auto_then_each_scale_that_fits() {
    let mut host = Host { window: Some((1920, 1080)), ..Host::default() };
    let mut video = VideoSettings;
    let mut seen = vec![label(&video, &host, video::Id::GuiScale)];
    for _ in 0..5 {
        video.activate(&mut host, video::Id::GuiScale);
        seen.push(label(&video, &host, video::Id::GuiScale));
    }
    assert_eq!(
        seen,
        ["GUI Scale: Auto", "GUI Scale: 1", "GUI Scale: 2", "GUI Scale: 3", "GUI Scale: 4", "GUI Scale: Auto"]
    );
    // A saved scale too big for a smaller window shows and cycles as the largest that fits.
    host.settings.gui_scale = 4;
    host.window = Some((800, 600));
    assert_eq!(label(&video, &host, video::Id::GuiScale), "GUI Scale: 2");
    video.activate(&mut host, video::Id::GuiScale);
    assert_eq!(host.settings.gui_scale, 0);
    assert_eq!(video::next_gui_scale(0, 1), 1);
    assert_eq!(video::next_gui_scale(1, 1), 0);
}

#[test]
fn accessibility_sliders_use_javas_labels_and_curves() {
    let mut host = Host::default();
    let mut screen = Accessibility;
    assert_eq!(label(&screen, &host, accessibility::Id::Distortion), "Distortion Effects: 100%");
    screen.slide(&mut host, accessibility::Id::Distortion, 0.0);
    assert_eq!(label(&screen, &host, accessibility::Id::Distortion), "Distortion Effects: OFF");
    // FOV Effects' slider is the square root of its value.
    screen.slide(&mut host, accessibility::Id::FovEffects, 0.5);
    assert_eq!(host.settings.fov_effects, 0.25);
    assert_eq!(label(&screen, &host, accessibility::Id::FovEffects), "FOV Effects: 25%");
    screen.slide(&mut host, accessibility::Id::DamageTilt, 0.5);
    assert_eq!(label(&screen, &host, accessibility::Id::DamageTilt), "Damage Tilt: 50%");
    // v0.18 Track 7: Panorama Scroll Speed, a percentage with no OFF.
    assert_eq!(label(&screen, &host, accessibility::Id::PanoramaSpeed), "Panorama Scroll Speed: 100%");
    screen.slide(&mut host, accessibility::Id::PanoramaSpeed, 0.0);
    assert_eq!(label(&screen, &host, accessibility::Id::PanoramaSpeed), "Panorama Scroll Speed: 0%");
    screen.slide(&mut host, accessibility::Id::PanoramaSpeed, 0.25);
    assert_eq!(host.settings.panorama_speed, 0.25);
    // v1.0 second gap round R16: Notification Time, Java's "1.0x" in tenths.
    assert_eq!(label(&screen, &host, accessibility::Id::NotificationTime), "Notification Time: 1.0x");
    screen.slide(&mut host, accessibility::Id::NotificationTime, 1.0);
    assert_eq!(host.settings.notification_time, 10.0);
    assert_eq!(label(&screen, &host, accessibility::Id::NotificationTime), "Notification Time: 10.0x");
    screen.slide(&mut host, accessibility::Id::NotificationTime, 0.0);
    assert_eq!(label(&screen, &host, accessibility::Id::NotificationTime), "Notification Time: 0.5x");
    screen.slide(&mut host, accessibility::Id::NotificationTime, 15.0 / 95.0);
    assert_eq!(host.settings.notification_time, 2.0);
    assert_eq!(label(&screen, &host, accessibility::Id::QueueNotifications), "Queue Notices: OFF");
    screen.activate(&mut host, accessibility::Id::QueueNotifications);
    assert!(host.settings.queue_notifications);
    assert_eq!(label(&screen, &host, accessibility::Id::QueueNotifications), "Queue Notices: ON");
    screen.activate(&mut host, accessibility::Id::ViewBobbing);
    assert!(!host.settings.view_bobbing);
    // v1.7 Track 4: Hide Splash Texts, after Panorama Scroll Speed.
    assert_eq!(label(&screen, &host, accessibility::Id::HideSplashTexts), "Hide Splash Texts: OFF");
    screen.activate(&mut host, accessibility::Id::HideSplashTexts);
    assert!(host.settings.hide_splash_texts);
    assert_eq!(label(&screen, &host, accessibility::Id::HideSplashTexts), "Hide Splash Texts: ON");
    assert_eq!(voxelcraft::camera::fov_effects(1.2, 0.0), 1.0, "FOV Effects OFF keeps the FOV");
    assert!((voxelcraft::camera::fov_effects(1.2, 0.5) - 1.1).abs() < 1e-6);
}

/// v1.0 R17b: Skin Customization lists Java's parts in Java's order,
/// without the cape the skin doesn't have, and each button flips its part.
#[test]
fn skin_customization_toggles_each_outer_layer() {
    use voxelcraft::entity::player_model::ModelParts;
    let mut host = Host::default();
    let mut screen = skin::SkinCustomization;
    let labels: Vec<String> = skin::parts().map(|(bit, _)| label(&screen, &host, skin::Id::Part(bit))).collect();
    assert_eq!(
        labels,
        ["Jacket: ON", "Left Sleeve: ON", "Right Sleeve: ON", "Left Pants Leg: ON", "Right Pants Leg: ON", "Hat: ON"]
    );
    screen.activate(&mut host, skin::Id::Part(ModelParts::HAT));
    assert!(!host.settings.model_parts.shows(ModelParts::HAT));
    assert_eq!(label(&screen, &host, skin::Id::Part(ModelParts::HAT)), "Hat: OFF");
    screen.activate(&mut host, skin::Id::Part(ModelParts::HAT));
    assert_eq!(host.settings.model_parts, ModelParts::ALL);
    assert_eq!(label(&Options, &host, Id::Skin), "Skin Customization...");
    // v1.0 R17c: Main Hand ends the list and cycles Right and Left.
    assert_eq!(label(&screen, &host, skin::Id::MainHand), "Main Hand: Right");
    screen.activate(&mut host, skin::Id::MainHand);
    assert!(host.settings.left_handed);
    assert_eq!(label(&screen, &host, skin::Id::MainHand), "Main Hand: Left");
    screen.activate(&mut host, skin::Id::MainHand);
    assert!(!host.settings.left_handed);
}

/// v1.5 Track 6 (DEF-04): Skin Customization's Choose Skin..., Arm Model
/// and Reset Skin: Choose Skin lists the default and each PNG in the skins
/// folder, refusing any that isn't a skin with the reason; choosing one
/// saves it and goes back; Arm Model cycles Classic and Slim; Reset Skin
/// goes back to the default skin with classic arms.
#[test]
fn skin_customization_chooses_a_skin_file_and_arm_model() {
    use voxelcraft::entity::player_skin::{ArmModel, encode_png, test_pattern};
    let dir = std::env::temp_dir().join(format!("voxelcraft-choose-skin-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("legacy.png"), encode_png(64, 32, &test_pattern(true))).unwrap();
    std::fs::write(dir.join("mine.png"), encode_png(64, 64, &test_pattern(false))).unwrap();
    std::fs::write(dir.join("tiny.png"), encode_png(16, 16, &[0; 16 * 16 * 4])).unwrap();
    let mut host = Host { skins: Some(dir.clone()), ..Host::default() };
    let mut screen = skin::SkinCustomization;
    assert_eq!(label(&screen, &host, skin::Id::ArmModel), "Arm Model: Classic");
    assert_eq!(label(&screen, &host, skin::Id::Current), "Skin: Default");
    let enabled = |screen: &skin::SkinCustomization, host: &Host, id| {
        screen.widgets(host, (640.0, 360.0)).into_iter().find(|w| w.id == id).unwrap().enabled
    };
    assert!(!enabled(&screen, &host, skin::Id::ResetSkin), "nothing to reset");
    screen.activate(&mut host, skin::Id::ArmModel);
    assert_eq!(host.settings.skin_model, ArmModel::Slim);
    assert_eq!(label(&screen, &host, skin::Id::ArmModel), "Arm Model: Slim");
    assert!(enabled(&screen, &host, skin::Id::ResetSkin));
    // Choose Skin... opens the list.
    assert!(matches!(screen.activate(&mut host, skin::Id::ChooseSkin), Step::Push(_)));
    let mut choose = skin::ChooseSkin::new(&host);
    assert_eq!(label(&choose, &host, skin::ChooseId::Default), "Default Skin (chosen)");
    assert_eq!(label(&choose, &host, skin::ChooseId::File(0)), "legacy.png");
    assert_eq!(label(&choose, &host, skin::ChooseId::File(1)), "mine.png");
    let tiny = label(&choose, &host, skin::ChooseId::File(2));
    assert_eq!(tiny, "tiny.png: 16 x 16 pixels; a skin is 64 x 64 or 64 x 32");
    let widgets = choose.widgets(&host, (640.0, 360.0));
    assert!(!widgets.iter().find(|w| w.id == skin::ChooseId::File(2)).unwrap().enabled, "refused");
    assert!(matches!(choose.activate(&mut host, skin::ChooseId::File(2)), Step::Stay));
    assert!(host.settings.skin.is_default());
    let saves = host.saves.get();
    assert!(matches!(choose.activate(&mut host, skin::ChooseId::File(1)), Step::Pop));
    assert_eq!(host.settings.skin.name(), "mine.png");
    assert_eq!(host.saves.get(), saves + 1, "saved on the way back");
    assert_eq!(label(&screen, &host, skin::Id::Current), "Skin: mine.png");
    assert_eq!(label(&skin::ChooseSkin::new(&host), &host, skin::ChooseId::File(1)), "mine.png (chosen)");
    // Reset Skin: the default skin and classic arms.
    screen.activate(&mut host, skin::Id::ResetSkin);
    assert!(host.settings.skin.is_default() && host.settings.skin_model == ArmModel::Classic);
    // No folder (a scripted session): only the default.
    let bare = skin::ChooseSkin::new(&Host::default());
    let ids: Vec<_> = bare.widgets(&host, (640.0, 360.0)).into_iter().map(|w| w.id).collect();
    assert!(!ids.iter().any(|id| matches!(id, skin::ChooseId::File(_))));
    // `--skin` names its file for the session.
    host.session_skin = Some("mine.png".into());
    assert_eq!(label(&screen, &host, skin::Id::Current), "Skin: mine.png (this session only)");
    let _ = std::fs::remove_dir_all(&dir);
}

/// v1.6 Track 6 (DEF-04): Choose Skin says why its folder can't be read,
/// and a split-screen profile's chooser sets that profile's own skin and
/// arms, asking for the file to be read again each time it is chosen.
#[test]
fn choose_skin_shows_folder_errors_and_chooses_for_a_profile() {
    use voxelcraft::entity::player_skin::{ArmModel, encode_png, test_pattern};
    let root = std::env::temp_dir().join(format!("voxelcraft-choose-seat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    // A file where the folder should be: it can be neither made nor listed.
    let blocked = root.join("skins-file");
    std::fs::write(&blocked, b"not a folder").unwrap();
    let host = Host { skins: Some(blocked), ..Host::default() };
    let choose = skin::ChooseSkin::new(&host);
    let note = label(&choose, &host, skin::ChooseId::Note(2));
    assert!(note.starts_with("The folder can't be read: "), "{note}");
    // Player3's chooser.
    let dir = root.join("skins");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("mine.png"), encode_png(64, 64, &test_pattern(false))).unwrap();
    let mut host = Host { skins: Some(dir), ..Host::default() };
    let mut choose = skin::ChooseSkin::for_seat(&host, 1);
    assert_eq!(Screen::<Host>::title(&choose, &host), "Choose Skin: Player3");
    assert_eq!(label(&choose, &host, skin::ChooseId::ArmModel), "Arm Model: Classic");
    choose.activate(&mut host, skin::ChooseId::ArmModel);
    assert_eq!(host.settings.seat_skins[1].1, ArmModel::Slim);
    assert!(matches!(choose.activate(&mut host, skin::ChooseId::File(0)), Step::Pop));
    assert_eq!(host.settings.seat_skins[1].0.name(), "mine.png");
    assert!(host.settings.skin.is_default(), "the first player's skin stays");
    let mut again = skin::ChooseSkin::for_seat(&host, 1);
    assert_eq!(label(&again, &host, skin::ChooseId::File(0)), "mine.png (chosen)");
    again.activate(&mut host, skin::ChooseId::File(0));
    assert_eq!(host.chosen, vec![Some(1), Some(1)], "read again when chosen again");
    let _ = std::fs::remove_dir_all(&root);
}

/// v1.0 R17b: the sound Device cycles as Java's `CycleButton` over
/// System Default and each device, and a device that's gone goes back to
/// System Default.
#[test]
fn the_sound_device_cycles_through_the_devices() {
    use sound::{device_label, next_device};
    let devices = ["Speakers".to_string(), "Headphones".to_string()];
    assert_eq!(next_device("", &devices), "Speakers");
    assert_eq!(next_device("Speakers", &devices), "Headphones");
    assert_eq!(next_device("Headphones", &devices), "");
    assert_eq!(next_device("Unplugged", &devices), "");
    assert_eq!(next_device("", &[]), "");
    assert_eq!(device_label(""), "Device: System Default");
    assert_eq!(device_label("Headphones"), "Device: Headphones");
    let host = Host::default();
    assert_eq!(label(&MusicAndSounds, &host, sound::Id::Device), "Device: System Default");
}

/// Every sound category has a slider, laid out as Java's Music & Sound Options.
#[test]
fn music_and_sounds_follows_javas_layout() {
    let host = Host::default();
    let size = (640.0, 360.0);
    let widgets = MusicAndSounds.widgets(&host, size);
    let sliders: Vec<_> = widgets
        .iter()
        .filter_map(|w| match &w.kind {
            Kind::Slider { label, .. } => Some((w.id, label.clone(), w.rect)),
            _ => None,
        })
        .collect();
    let labels: Vec<_> = sliders.iter().map(|(_, l, _)| l.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Master Volume: 100%",
            "Music: 100%",
            "Jukebox/Note Blocks: 100%",
            "Weather: 100%",
            "Blocks: 100%",
            "Hostile Mobs: 100%",
            "Friendly Mobs: 100%",
            "Players: 100%",
            "Ambient/Environment: 100%",
            "Narrator/Voice: 100%",
            "UI: 100%",
        ]
    );
    // Master is full width; the rest are two to a row, left then right.
    let [_, _, master_w, _] = sliders[0].2;
    let [_, _, music_w, _] = sliders[1].2;
    assert!(master_w > music_w * 1.8, "master is wide: {master_w} vs {music_w}");
    for pair in sliders[1..].chunks(2) {
        if let [a, b] = pair {
            assert_eq!(a.2[1], b.2[1], "{} and {} share a row", a.1, b.1);
            assert!(a.2[0] < b.2[0]);
        }
    }
    assert!(sliders[1].2[1] > sliders[0].2[1] && sliders[3].2[1] > sliders[1].2[1], "rows go down");
    // Zero reads OFF.
    let mut quiet = Host::default();
    for source in SoundSource::ALL {
        quiet.settings.set_sound_volume(source, 0.0);
    }
    quiet.settings.voice_volume = 0.0;
    for w in MusicAndSounds.widgets(&quiet, size) {
        if let Kind::Slider { label, .. } = w.kind {
            assert!(label.ends_with(": OFF"), "{label}");
        }
    }
}

#[test]
fn every_sound_slider_sets_its_own_category_over_the_whole_range() {
    for source in SoundSource::ALL {
        for (t, want) in [(0.0, 0.0), (1.0, 1.0), (0.5, 0.5), (0.337, 0.34)] {
            let mut host = Host::default();
            // Start every category elsewhere so only the slid one can move to `want`.
            for other in SoundSource::ALL {
                host.settings.set_sound_volume(other, 0.7);
            }
            MusicAndSounds.slide(&mut host, sound::Id::Volume(source), t);
            for other in SoundSource::ALL {
                let expect = if other == source { want } else { 0.7 };
                assert!((host.settings.sound_volume(other) - expect).abs() < 1e-6, "{source:?} at {t}: {other:?}");
            }
        }
    }
}

/// Keyboard (Tab, arrows) and controller (D-pad) reach and move every slider.
#[test]
fn every_sound_slider_is_reachable_by_keyboard_and_controller() {
    for size in SIZES {
        let mut host = Host::default();
        let mut stack: Stack<Host> = Stack::default();
        stack.open(MusicAndSounds);
        let (shape, _) = stack.peek(&host, size);
        let sliders: Vec<usize> = (0..shape.slots.len()).filter(|&i| shape.slots[i].focusable).collect();
        // Ten sliders, Narrator/Voice (v1.0 final F6), Device (v1.0
        // R17b), Closed Captions (v0.18 Track 9), Directional Audio (v1.10
        // Track 2) and Done.
        assert_eq!(sliders.len(), SoundSource::ALL.len() + 5, "{size:?}");
        for (n, source) in SoundSource::ALL.into_iter().enumerate() {
            // Narrator/Voice sits before UI, the last category.
            let n = if source == SoundSource::Ui { n + 1 } else { n };
            // Tab to slider `n`, lower it with the arrow key, raise it with the D-pad.
            let mut tabs = Host::default();
            let mut keys: Stack<Host> = Stack::default();
            keys.open(MusicAndSounds);
            for _ in 0..=n {
                keys.key(&mut tabs, &Key::new(KeyCode::Tab), size);
            }
            keys.key(&mut tabs, &Key::new(KeyCode::ArrowLeft), size);
            let lowered = tabs.settings.sound_volume(source);
            assert!(lowered < 1.0, "{source:?} lowered by ArrowLeft at {size:?}");
            for other in SoundSource::ALL.into_iter().filter(|&o| o != source) {
                assert_eq!(tabs.settings.sound_volume(other), 1.0);
            }
            keys.nav(&mut tabs, Nav::Right, size);
            assert!(tabs.settings.sound_volume(source) > lowered, "{source:?} raised by the D-pad");
        }
        // The D-pad reaches every slider and Done: as in Java, a slider reached
        // this way isn't adjusted until A is pressed, so Down walks the left
        // column and Right steps across to the other one.
        let mut seen = std::collections::BTreeSet::new();
        for downs in 1..=sliders.len() {
            let mut walk: Stack<Host> = Stack::default();
            walk.open(MusicAndSounds);
            for _ in 0..downs {
                walk.nav(&mut host, Nav::Down, size);
            }
            seen.insert(walk.peek(&host, size).1.expect("focused"));
            walk.nav(&mut host, Nav::Right, size);
            seen.insert(walk.peek(&host, size).1.expect("focused"));
        }
        assert_eq!(seen.into_iter().collect::<Vec<_>>(), sliders, "the D-pad reaches every widget at {size:?}");
        assert!(host.settings == Settings::default(), "navigating changes nothing");
    }
}

#[test]
fn closing_any_options_screen_saves_and_goes_back() {
    let mut stack: Stack<Host> = Stack::default();
    let mut host = Host::default();
    stack.open(Options);
    stack.open(VideoSettings);
    stack.open(MusicAndSounds);
    stack.nav(&mut host, Nav::Back, (640.0, 360.0));
    stack.key(&mut host, &Key::new(KeyCode::Escape), (640.0, 360.0));
    assert_eq!(host.saves.get(), 2);
    stack.nav(&mut host, Nav::Back, (640.0, 360.0));
    assert_eq!(host.saves.get(), 3);
    assert!(!stack.is_open());
}

#[test]
fn an_options_file_that_cant_be_written_shows_a_notice() {
    let size = (640.0, 360.0);
    let mut stack: Stack<Host> = Stack::default();
    let mut host = Host { save_error: Some("options.txt: read-only".into()), ..Host::default() };
    stack.open(Options);
    stack.open(VideoSettings);
    stack.key(&mut host, &Key::new(KeyCode::Escape), size);
    // The notice takes Video Settings' place, so Back returns to Options.
    assert_eq!((host.saves.get(), stack.depth()), (1, 2));
    assert_eq!(stack.peek(&host, size).0.slots.len(), 1, "the notice's Back button");
    stack.key(&mut host, &Key::new(KeyCode::Enter), size);
    assert_eq!(stack.depth(), 1);
    // Once saving works again, leaving closes the screen as usual.
    host.save_error = None;
    stack.key(&mut host, &Key::new(KeyCode::Escape), size);
    assert!(!stack.is_open());
}

#[test]
fn toggles_apply_at_once_and_fullscreen_reaches_the_window() {
    let mut host = Host::default();
    let mut video = VideoSettings;
    video.activate(&mut host, video::Id::Vsync);
    assert!(!host.settings.vsync && host.applied == 1);
    video.activate(&mut host, video::Id::Fullscreen);
    assert_eq!((host.settings.fullscreen, host.fullscreen), (crate::app::fullscreen::Mode::Borderless, 1));
    Options.activate(&mut host, Id::CheckUpdates);
    assert!(!host.settings.check_updates);
    let mut controls = Controls;
    controls.activate(&mut host, controls::ControlsId::Sneak);
    controls.activate(&mut host, controls::ControlsId::Sprint);
    assert!(host.settings.toggle_sneak && host.settings.toggle_sprint);
    assert_eq!(label(&controls, &host, controls::ControlsId::Sneak), "Sneak: Toggle");
    let mut mouse = MouseSettings;
    for id in [controls::MouseId::Discrete, controls::MouseId::InvertX, controls::MouseId::InvertY] {
        mouse.activate(&mut host, id);
    }
    assert!(host.settings.discrete_scroll && host.settings.invert_mouse_x && host.settings.invert_mouse_y);
    assert_eq!(label(&mouse, &host, controls::MouseId::Scroll), "Scroll Sensitivity: 1.00");
    mouse.slide(&mut host, controls::MouseId::Scroll, 1.0);
    assert_eq!(host.settings.scroll_sensitivity, 10.0);
}

/// v1.0 final F6: Difficulty and its lock left Options for World Options,
/// as in Java 26.3, where changes wait for Apply Changes and the lock asks
/// first.
#[test]
fn difficulty_moved_to_world_options_and_locks_like_java() {
    let size = (640.0, 360.0);
    let in_world = Host { world: world(Difficulty::Easy, false, false), ..Host::default() };
    let labels: Vec<_> = Options.widgets(&in_world, size).into_iter().map(|w| format!("{:?}", w.kind)).collect();
    assert!(labels.iter().all(|l| !l.contains("Difficulty")), "Options has no difficulty: {labels:?}");
    let find =
        |screen: &WorldOptions, host: &Host, id: world::Id| screen.widgets(host, size).into_iter().find(|w| w.id == id);
    assert!(find(&WorldOptions::new(&Host::default()), &Host::default(), world::Id::Difficulty).is_none());
    let mut host = in_world;
    let mut screen = WorldOptions::new(&host);
    let button = find(&screen, &host, world::Id::Difficulty).unwrap();
    let lock = find(&screen, &host, world::Id::Lock).unwrap();
    assert!(button.enabled && lock.enabled);
    assert_eq!(button.rect[0] + button.rect[2], lock.rect[0], "the lock sits at the button's end");
    assert_eq!(button.rect[2] + lock.rect[2], 390.0, "alone, they take the row");
    assert!(!find(&screen, &host, world::Id::Apply).unwrap().enabled, "nothing to apply yet");
    screen.activate(&mut host, world::Id::Difficulty);
    assert_eq!(host.world.unwrap().level, Difficulty::Easy, "waits for Apply Changes");
    assert_eq!(label(&screen, &host, world::Id::Difficulty), "Difficulty: Normal");
    assert!(find(&screen, &host, world::Id::Apply).unwrap().enabled);
    assert!(matches!(screen.activate(&mut host, world::Id::Apply), Step::Pop));
    assert_eq!(host.world.unwrap().level, Difficulty::Normal, "applied");
    // Cancel drops a change.
    let mut screen = WorldOptions::new(&host);
    screen.activate(&mut host, world::Id::Difficulty);
    assert!(matches!(screen.activate(&mut host, world::Id::Cancel), Step::Pop));
    assert_eq!(host.world.unwrap().level, Difficulty::Normal);

    // The lock asks on Apply; No goes back to World Options, Yes locks it.
    let mut stack: Stack<Host> = Stack::default();
    stack.open(WorldOptions::new(&host));
    let centre = |stack: &Stack<Host>, host: &Host, id: world::Id| {
        let (shape, _) = stack.peek(host, size);
        let i = WorldOptions::new(host).widgets(host, size).iter().position(|w| w.id == id).unwrap();
        let [x, y, w, h] = shape.slots[i].rect;
        (x + w / 2.0, y + h / 2.0)
    };
    let click = |stack: &mut Stack<Host>, host: &mut Host, at| {
        stack.mouse_moved(host, at, size);
        stack.mouse_button(host, MouseButton::Left, true, size);
    };
    let (lock_at, apply_at) = (centre(&stack, &host, world::Id::Lock), centre(&stack, &host, world::Id::Apply));
    click(&mut stack, &mut host, lock_at);
    click(&mut stack, &mut host, apply_at);
    stack.key(&mut host, &Key::new(KeyCode::Escape), size);
    assert!(!host.world.unwrap().locked, "No keeps it unlocked");
    assert!(stack.is_open(), "back on World Options");
    click(&mut stack, &mut host, apply_at);
    stack.nav(&mut host, Nav::Down, size);
    stack.nav(&mut host, Nav::Activate, size);
    assert!(host.world.unwrap().locked, "Yes locks the difficulty");
    assert!(!stack.is_open(), "and returns to the pause menu");
    let screen = WorldOptions::new(&host);
    let button = find(&screen, &host, world::Id::Difficulty).unwrap();
    assert!(!button.enabled && button.tooltip.as_deref() == Some("Difficulty is locked."));
    assert!(!find(&screen, &host, world::Id::Lock).unwrap().enabled);

    let host = Host { world: world(Difficulty::Hard, true, false), ..Host::default() };
    let hardcore = find(&WorldOptions::new(&host), &host, world::Id::Difficulty).unwrap();
    assert!(!hardcore.enabled);
    assert_eq!(hardcore.tooltip.as_deref(), Some("Cannot change the difficulty in a hardcore world."));
}

/// v1.0 R17c: World Options' Personal Game Mode cycles Java's game types
/// and applies with Apply Changes; Edit Game Rules... opens the rule editor
/// on the world's rules, whose Done changes them; both are greyed in
/// Hardcore.
#[test]
fn world_options_change_the_game_mode_and_the_game_rules() {
    use crate::app::GameMode;
    let size = (640.0, 360.0);
    let find =
        |screen: &WorldOptions, host: &Host, id: world::Id| screen.widgets(host, size).into_iter().find(|w| w.id == id);
    let mut host = Host {
        world: world(Difficulty::Easy, false, false),
        mode: Some(GameMode::Survival),
        rules: Some(voxelcraft::rules::GameRules::default()),
        ..Host::default()
    };
    let mut screen = WorldOptions::new(&host);
    assert_eq!(label(&screen, &host, world::Id::PersonalGameMode), "Personal Game Mode: Survival");
    let rules = find(&screen, &host, world::Id::GameRules).unwrap();
    assert!(rules.enabled);
    for want in ["Creative", "Adventure", "Spectator", "Survival", "Creative"] {
        screen.activate(&mut host, world::Id::PersonalGameMode);
        assert_eq!(label(&screen, &host, world::Id::PersonalGameMode), format!("Personal Game Mode: {want}"));
    }
    assert_eq!(host.mode, Some(GameMode::Survival), "waits for Apply Changes");
    assert!(find(&screen, &host, world::Id::Apply).unwrap().enabled);
    assert!(matches!(screen.activate(&mut host, world::Id::Apply), Step::Pop));
    assert_eq!(host.mode, Some(GameMode::Creative));

    // The rule editor's Done reaches the world once World Options is back on top.
    let mut screen = WorldOptions::new(&host);
    assert!(matches!(screen.activate(&mut host, world::Id::GameRules), Step::Push(_)), "opens the editor");
    screen.editing().unwrap().borrow_mut().set("keep_inventory", "true").unwrap();
    assert!(!host.rules.as_ref().unwrap().bool("keep_inventory"));
    screen.tick(&mut host);
    assert!(host.rules.as_ref().unwrap().bool("keep_inventory"), "Done's rules applied");

    let host = Host { world: world(Difficulty::Hard, true, false), mode: Some(GameMode::Survival), ..host };
    let screen = WorldOptions::new(&host);
    let mode = find(&screen, &host, world::Id::PersonalGameMode).unwrap();
    assert!(!mode.enabled && mode.tooltip.as_deref() == Some("Cannot change the game mode in a hardcore world."));
    let rules = find(&screen, &host, world::Id::GameRules).unwrap();
    assert!(!rules.enabled && rules.tooltip.as_deref() == Some("Cannot change game rules in a hardcore world."));
    // A guest (no world of its own here) sees neither.
    let guest = Host::default();
    assert!(find(&WorldOptions::new(&guest), &guest, world::Id::PersonalGameMode).is_none());
    assert!(find(&WorldOptions::new(&guest), &guest, world::Id::GameRules).is_none());
}

/// v1.0 R17d: World Options' Default Game Mode and Allow Cheats, laid out
/// and gated as Java 26.3's `WorldOptionsScreen` does.
#[test]
fn world_options_default_game_mode_and_allow_cheats_follow_java() {
    use crate::app::GameMode;
    let size = (640.0, 360.0);
    let find =
        |screen: &WorldOptions, host: &Host, id: world::Id| screen.widgets(host, size).into_iter().find(|w| w.id == id);
    let mut host = Host {
        world: world(Difficulty::Easy, false, false),
        mode: Some(GameMode::Survival),
        rules: Some(voxelcraft::rules::GameRules::default()),
        allow: Some(true),
        default_mode: Some(GameMode::Survival),
        ..Host::default()
    };
    let mut screen = WorldOptions::new(&host);
    let ids: Vec<_> = screen.widgets(&host, size).into_iter().map(|w| w.id).collect();
    let at = |id| ids.iter().position(|i| *i == id).unwrap();
    assert!(at(world::Id::DefaultGameMode) < at(world::Id::PersonalGameMode), "Default Game Mode comes first");
    let default = find(&screen, &host, world::Id::DefaultGameMode).unwrap();
    assert_eq!(
        default.rect[2],
        crate::app::gui::list_width(size.0),
        "as wide as the list, like Java's 308-wide button"
    );
    assert_eq!(default.tooltip.as_deref(), Some("Changes the default game mode of the world."));
    let allow = find(&screen, &host, world::Id::AllowCommands).unwrap();
    let difficulty = find(&screen, &host, world::Id::Difficulty).unwrap();
    assert_eq!(allow.rect[1], difficulty.rect[1], "Allow Cheats beside the difficulty, as in Java's grid");
    assert!(allow.rect[0] < difficulty.rect[0]);
    assert_eq!(label(&screen, &host, world::Id::AllowCommands), "Allow Cheats: ON");
    assert_eq!(allow.tooltip.as_deref(), Some("Allows the use of commands in this world."));
    let rules = find(&screen, &host, world::Id::GameRules).unwrap();
    assert!(rules.rect[1] > difficulty.rect[1], "Edit Game Rules... on the next row");

    // The default game mode cycles Java's game types and waits for Apply.
    for want in ["Creative", "Adventure", "Spectator", "Survival", "Creative"] {
        screen.activate(&mut host, world::Id::DefaultGameMode);
        assert_eq!(label(&screen, &host, world::Id::DefaultGameMode), format!("Default Game Mode: {want}"));
    }
    assert_eq!(host.default_mode, Some(GameMode::Survival));
    assert!(matches!(screen.activate(&mut host, world::Id::Apply), Step::Pop));
    assert_eq!(host.default_mode, Some(GameMode::Creative));
    assert_eq!(host.mode, Some(GameMode::Survival), "the player's own mode is apart");

    // Turning Allow Cheats off greys both game modes at once and puts them
    // back to the world's (`updatePermissionDependentButtons`); the rule
    // editor follows the world's flag only once it's applied.
    let mut screen = WorldOptions::new(&host);
    screen.activate(&mut host, world::Id::PersonalGameMode);
    screen.activate(&mut host, world::Id::AllowCommands);
    assert_eq!(label(&screen, &host, world::Id::AllowCommands), "Allow Cheats: OFF");
    for id in [world::Id::DefaultGameMode, world::Id::PersonalGameMode] {
        let w = find(&screen, &host, id).unwrap();
        assert!(!w.enabled, "{id:?}");
        assert_eq!(w.tooltip.as_deref(), Some("Changing the game mode requires operator permissions."));
    }
    assert_eq!(label(&screen, &host, world::Id::PersonalGameMode), "Personal Game Mode: Creative");
    screen.activate(&mut host, world::Id::DefaultGameMode);
    assert_eq!(label(&screen, &host, world::Id::DefaultGameMode), "Default Game Mode: Creative", "greyed");
    assert!(find(&screen, &host, world::Id::GameRules).unwrap().enabled);
    assert!(find(&screen, &host, world::Id::Difficulty).unwrap().enabled, "the owner keeps the difficulty");
    assert!(matches!(screen.activate(&mut host, world::Id::Apply), Step::Pop));
    assert_eq!(host.allow, Some(false));
    assert_eq!(host.mode, Some(GameMode::Creative), "in the world's game mode");

    let mut screen = WorldOptions::new(&host);
    let rules = find(&screen, &host, world::Id::GameRules).unwrap();
    assert!(!rules.enabled);
    assert_eq!(rules.tooltip.as_deref(), Some("Updating game rules requires operator permissions."));
    assert!(matches!(screen.activate(&mut host, world::Id::GameRules), Step::Stay));
    // Turning it back on enables the game modes before Apply.
    screen.activate(&mut host, world::Id::AllowCommands);
    assert!(find(&screen, &host, world::Id::DefaultGameMode).unwrap().enabled);
    assert!(matches!(screen.activate(&mut host, world::Id::Apply), Step::Pop));
    assert_eq!(host.allow, Some(true));

    // Hardcore: the game modes and rules are greyed; Allow Cheats can only
    // be changed by an operator, so a world without commands can't get them.
    let hardcore = Host {
        world: world(Difficulty::Hard, true, false),
        allow: Some(false),
        default_mode: Some(GameMode::Survival),
        ..Host::default()
    };
    let screen = WorldOptions::new(&hardcore);
    let allow = find(&screen, &hardcore, world::Id::AllowCommands).unwrap();
    assert!(!allow.enabled);
    assert_eq!(allow.tooltip.as_deref(), Some("Cannot allow commands in a hardcore world."));
    let default = find(&screen, &hardcore, world::Id::DefaultGameMode).unwrap();
    assert!(!default.enabled && default.tooltip.as_deref() == Some("Cannot change the game mode in a hardcore world."));
    let mut hardcore = Host { allow: Some(true), ..hardcore };
    let mut screen = WorldOptions::new(&hardcore);
    assert!(find(&screen, &hardcore, world::Id::AllowCommands).unwrap().enabled, "an operator may turn them off");
    screen.activate(&mut hardcore, world::Id::AllowCommands);
    assert!(matches!(screen.activate(&mut hardcore, world::Id::Apply), Step::Pop));
    assert_eq!(hardcore.allow, Some(false));

    // A LAN guest has neither.
    let guest = Host::default();
    assert!(find(&WorldOptions::new(&guest), &guest, world::Id::DefaultGameMode).is_none());
    assert!(find(&WorldOptions::new(&guest), &guest, world::Id::AllowCommands).is_none());
}

/// v1.14 Track 9: `Options.autoSuggestions`, `reducedDebugInfo` and
/// `saveChatDrafts`, with Java 26.4.1's labels, defaults and file keys.
#[test]
fn chat_settings_end_with_suggestions_debug_info_and_drafts() {
    let mut host = Host::default();
    let mut c = chat::ChatSettings;
    for (id, name, key, on) in [
        (chat::Id::Suggestions, "Command Suggestions", "autoSuggestions", true),
        (chat::Id::ReducedDebugInfo, "Reduced Debug Info", "reducedDebugInfo", false),
        (chat::Id::Drafts, "Save Unsent Chats", "saveChatDrafts", false),
    ] {
        for on in [on, !on] {
            assert_eq!(label(&c, &host, id), format!("{name}: {}", if on { "ON" } else { "OFF" }));
            let saved = host.settings.serialize();
            assert!(saved.lines().any(|l| l == format!("{key}={on}")), "{key}");
            c.activate(&mut host, id);
        }
    }
}

/// v1.0 final F6: Java 26.3's chat, video, sound and accessibility options
/// with their labels, ranges, defaults and `options.txt` keys.
#[test]
fn final_f6_options_use_javas_labels_ranges_and_keys() {
    let mut host = Host::default();
    let c = chat::ChatSettings;
    assert_eq!(label(&c, &host, chat::Id::Visibility), "Chat: Shown");
    assert_eq!(label(&c, &host, chat::Id::Colors), "Colors: ON");
    assert_eq!(label(&c, &host, chat::Id::Opacity), "Chat Text Opacity: 100%");
    assert_eq!(label(&c, &host, chat::Id::TextBackgroundOpacity), "Text Background Opacity: 50%");
    assert_eq!(label(&c, &host, chat::Id::Scale), "Chat Text Size: 100%");
    assert_eq!(label(&c, &host, chat::Id::LineSpacing), "Line Spacing: 0%");
    assert_eq!(label(&c, &host, chat::Id::Delay), "Chat Delay: None");
    assert_eq!(label(&c, &host, chat::Id::Width), "Width: 320px");
    assert_eq!(label(&c, &host, chat::Id::HeightFocused), "Focused Height: 180px");
    assert_eq!(label(&c, &host, chat::Id::HeightUnfocused), "Unfocused Height: 90px");
    let mut c = chat::ChatSettings;
    for (want, _) in [("Commands Only", 1), ("Hidden", 2), ("Shown", 0)] {
        c.activate(&mut host, chat::Id::Visibility);
        assert_eq!(label(&c, &host, chat::Id::Visibility), format!("Chat: {want}"));
    }
    c.slide(&mut host, chat::Id::Opacity, 0.0);
    assert_eq!(label(&c, &host, chat::Id::Opacity), "Chat Text Opacity: 10%");
    c.slide(&mut host, chat::Id::Scale, 0.0);
    assert_eq!(label(&c, &host, chat::Id::Scale), "Chat Text Size: OFF");
    c.slide(&mut host, chat::Id::Delay, 0.25);
    assert_eq!(label(&c, &host, chat::Id::Delay), "Chat Delay: 1.5 second(s)");
    c.slide(&mut host, chat::Id::Width, 0.0);
    assert_eq!(label(&c, &host, chat::Id::Width), "Width: 40px");
    c.slide(&mut host, chat::Id::HeightUnfocused, 0.0);
    assert_eq!(label(&c, &host, chat::Id::HeightUnfocused), "Unfocused Height: 20px");

    let mut v = VideoSettings;
    let mut host = Host::default();
    assert_eq!(label(&v, &host, video::Id::EntityDistance), "Entity Distance: 100%");
    assert_eq!(label(&v, &host, video::Id::WeatherRadius), "Weather Effect Radius: 10 Blocks");
    v.slide(&mut host, video::Id::EntityDistance, 0.0);
    assert_eq!(
        (host.settings.entity_distance, label(&v, &host, video::Id::EntityDistance).as_str()),
        (0.5, "Entity Distance: 50%")
    );
    v.slide(&mut host, video::Id::EntityDistance, 1.0);
    assert_eq!(host.settings.entity_distance, 5.0);
    v.slide(&mut host, video::Id::WeatherRadius, 0.0);
    assert_eq!(label(&v, &host, video::Id::WeatherRadius), "Weather Effect Radius: 3 Blocks");
    // Java's Quality order ends Entity Shadows, Entity Distance, Menu
    // Background Blur, Cloud Distance ... Weather Effect Radius.
    let ids: Vec<_> = v.widgets(&host, (640.0, 360.0)).into_iter().map(|w| w.id).collect();
    let at = |id| ids.iter().position(|&i| i == id).unwrap();
    assert!(at(video::Id::EntityShadows) + 1 == at(video::Id::EntityDistance));
    assert!(at(video::Id::EntityDistance) + 1 == at(video::Id::MenuBlur));
    assert!(at(video::Id::CloudDistance) + 1 == at(video::Id::WeatherRadius));

    let mut a = Accessibility;
    let mut host = Host::default();
    assert_eq!(label(&a, &host, accessibility::Id::DarknessPulsing), "Darkness Pulsing: 100%");
    a.slide(&mut host, accessibility::Id::DarknessPulsing, 0.5);
    assert_eq!(host.settings.darkness_effect_scale, 0.25, "the slider moves the square root");
    a.slide(&mut host, accessibility::Id::DarknessPulsing, 0.0);
    assert_eq!(label(&a, &host, accessibility::Id::DarknessPulsing), "Darkness Pulsing: OFF");
    a.slide(&mut host, accessibility::Id::ChatDelay, 1.0);
    assert_eq!(host.settings.chat.delay, 6.0);
    let ids: Vec<_> = a.widgets(&host, (640.0, 360.0)).into_iter().map(|w| w.id).collect();
    let at = |id| ids.iter().position(|&i| i == id).unwrap();
    assert!(at(accessibility::Id::TextBackground) + 1 == at(accessibility::Id::ChatOpacity));
    assert!(at(accessibility::Id::FovEffects) + 1 == at(accessibility::Id::DarknessPulsing));

    // Saved under Java's keys; a file without them gets Java's defaults.
    let mut s = Settings {
        entity_distance: 2.25,
        weather_radius: 5,
        darkness_effect_scale: 0.36,
        voice_volume: 0.4,
        ..Settings::default()
    };
    s.chat.visibility = crate::app::settings::ChatVisibility::System;
    s.chat.colors = false;
    s.chat.delay = 2.5;
    s.chat.height_unfocused = 0.25;
    let text = s.serialize();
    for line in [
        "entityDistanceScaling=2.25",
        "weatherRadius=5",
        "darknessEffectScale=0.36",
        "soundCategory_voice=0.40",
        "chatVisibility=1",
        "chatColors=false",
        "chatDelay=2.5",
        "chatHeightUnfocused=0.25",
    ] {
        assert!(text.lines().any(|l| l == line), "{line} in\n{text}");
    }
    assert_eq!(Settings::parse(&text), s);
    let old = Settings::parse("render_distance=4\n");
    assert_eq!(old.chat, crate::app::settings::ChatOptions::default());
    assert_eq!((old.entity_distance, old.weather_radius, old.darkness_effect_scale), (1.0, 10, 1.0));
    // A Java options.txt's sound keys read too.
    let java = Settings::parse("soundCategory_hostile:0.25\nsoundCategory_hostile=0.25\nchatVisibility=2\n");
    assert_eq!(java.hostile_volume, 0.25);
    assert_eq!(java.chat.visibility, crate::app::settings::ChatVisibility::Hidden);
}

/// A Key Binds screen in a stack, and the rect centre of one of its widgets.
fn key_binds() -> (Stack<Host>, Host) {
    let mut stack: Stack<Host> = Stack::default();
    stack.open(Controls);
    stack.open(KeyBinds::default());
    (stack, Host::default())
}

const SIZE: Size = (640.0, 360.0);

fn centre_of(stack: &Stack<Host>, host: &Host, id: keybinds::Id) -> (f32, f32) {
    let (shape, _) = stack.peek(host, SIZE);
    let i = KeyBinds::default().widgets(host, SIZE).iter().position(|w| w.id == id).unwrap();
    let [x, y, w, h] = shape.slots[i].rect;
    assert!(shape.slots[i].shown, "{id:?} is on screen");
    (x + w / 2.0, y + h / 2.0)
}

fn click(stack: &mut Stack<Host>, host: &mut Host, at: (f32, f32), button: MouseButton) {
    stack.mouse_moved(host, at, SIZE);
    stack.mouse_button(host, button, true, SIZE);
    stack.mouse_button(host, button, false, SIZE);
}

#[test]
fn clicking_a_binding_then_a_key_or_button_rebinds_it() {
    let (mut stack, mut host) = key_binds();
    let jump = centre_of(&stack, &host, keybinds::Id::Change(Action::Jump));
    click(&mut stack, &mut host, jump, MouseButton::Left);
    assert_eq!(host.settings.keys.get(Action::Jump), Input::Key(KeyCode::Space), "waiting, not yet changed");
    // Tab is a key like any other while a binding waits.
    stack.key(&mut host, &Key::new(KeyCode::Tab), SIZE);
    assert_eq!(host.settings.keys.get(Action::Jump), Input::Key(KeyCode::Tab));
    // A mouse button, even the one that clicks.
    click(&mut stack, &mut host, jump, MouseButton::Left);
    click(&mut stack, &mut host, jump, MouseButton::Back);
    assert_eq!(host.settings.keys.get(Action::Jump), Input::Mouse(MouseButton::Back));
    // Escape unbinds, as in Java, and leaves the screen open.
    click(&mut stack, &mut host, jump, MouseButton::Left);
    stack.key(&mut host, &Key::new(KeyCode::Escape), SIZE);
    assert_eq!(host.settings.keys.get(Action::Jump), Input::Unbound);
    assert!(stack.is_open());
    assert!(host.applied >= 3);
    // With nothing waiting, Escape saves and goes back.
    stack.key(&mut host, &Key::new(KeyCode::Escape), SIZE);
    assert_eq!(host.saves.get(), 1);
}

#[test]
fn keyboard_and_controller_reach_and_rebind_every_binding() {
    let (mut stack, mut host) = key_binds();
    // Enter on a focused binding starts waiting; the next key binds it.
    stack.key(&mut host, &Key::new(KeyCode::Tab), SIZE);
    let (_, focus) = stack.peek(&host, SIZE);
    let widgets = KeyBinds::default().widgets(&host, SIZE);
    let keybinds::Id::Change(first) = widgets[focus.unwrap()].id else { panic!("first stop is a binding") };
    stack.key(&mut host, &Key::new(KeyCode::Enter), SIZE);
    stack.key(&mut host, &Key::new(KeyCode::KeyK), SIZE);
    assert_eq!(host.settings.keys.get(first), Input::Key(KeyCode::KeyK));
    // The controller's back button lets go of a waiting binding, then leaves.
    stack.nav(&mut host, Nav::Activate, SIZE);
    stack.nav(&mut host, Nav::Back, SIZE);
    assert_eq!(host.settings.keys.get(first), Input::Key(KeyCode::KeyK), "unchanged");
    assert!(stack.is_open());
    // Down reaches the last binding's row through the scrolling list.
    for _ in 0..200 {
        stack.nav(&mut host, Nav::Down, SIZE);
    }
    let (shape, focus) = stack.peek(&host, SIZE);
    assert!(shape.slots[focus.unwrap()].shown);
    stack.nav(&mut host, Nav::Back, SIZE);
    assert_eq!(host.saves.get(), 1);
}

#[test]
fn conflicts_show_in_brackets_and_resets_restore_defaults() {
    let (mut stack, mut host) = key_binds();
    let sneak = centre_of(&stack, &host, keybinds::Id::Change(Action::Sneak));
    click(&mut stack, &mut host, sneak, MouseButton::Left);
    stack.key(&mut host, &Key::new(KeyCode::KeyW), SIZE);
    let widgets = KeyBinds::default().widgets(&host, SIZE);
    let get = |id| widgets.iter().find(|w| w.id == id).unwrap();
    let tip = get(keybinds::Id::Change(Action::Sneak)).tooltip.clone();
    assert_eq!(tip.as_deref(), Some("This key is also used for:\nWalk Forward"));
    assert_eq!(
        get(keybinds::Id::Change(Action::Forward)).tooltip.as_deref(),
        Some("This key is also used for:\nSneak")
    );
    assert!(get(keybinds::Id::Reset(Action::Sneak)).enabled);
    assert!(!get(keybinds::Id::Reset(Action::Forward)).enabled, "Forward is still on its default");
    assert!(get(keybinds::Id::ResetAll).enabled);
    // Drawing the bracketed and waiting labels is safe.
    let mut ui = Ui::with_scale(1280.0, 720.0, 2.0);
    stack.draw(&host, &mut ui);
    click(&mut stack, &mut host, sneak, MouseButton::Left);
    stack.draw(&host, &mut ui);
    stack.nav(&mut host, Nav::Back, SIZE);

    // Reset puts one binding back; Reset Keys puts back every binding.
    let reset = centre_of(&stack, &host, keybinds::Id::Reset(Action::Sneak));
    click(&mut stack, &mut host, reset, MouseButton::Left);
    assert!(host.settings.keys.is_default(Action::Sneak));
    host.settings.keys.set(Action::Jump, Input::Unbound);
    host.settings.keys.set(Action::Attack, Input::Key(KeyCode::KeyJ));
    let all = centre_of(&stack, &host, keybinds::Id::ResetAll);
    click(&mut stack, &mut host, all, MouseButton::Left);
    assert!(host.settings.keys.all_default());
    let widgets = KeyBinds::default().widgets(&host, SIZE);
    assert!(!widgets.iter().find(|w| w.id == keybinds::Id::ResetAll).unwrap().enabled);
}

#[test]
fn key_binds_list_every_action_under_javas_categories() {
    let host = Host::default();
    let widgets = KeyBinds::default().widgets(&host, SIZE);
    let headings: Vec<String> = widgets
        .iter()
        .filter_map(|w| match &w.kind {
            Kind::Heading(l) => Some(l.clone()),
            _ => None,
        })
        .collect();
    // v0.18 Track 4: the saved-hotbar activators bring Java's Creative Mode
    // category; v1.14 Track 9: the spectator keys, Spectator.
    assert_eq!(
        headings,
        [
            "Movement",
            "Miscellaneous",
            "Multiplayer",
            "Gameplay",
            "Inventory",
            "Creative Mode",
            "Spectator",
            "Debug",
            "VoxelCraft"
        ]
    );
    for action in Action::ALL {
        assert!(widgets.iter().any(|w| w.id == keybinds::Id::Change(action)), "{action:?} is listed");
    }
}

#[test]
fn credits_roll_from_options_and_escape_leaves_it() {
    let mut stack: Stack<Host> = Stack::default();
    let mut host = Host::default();
    stack.open(Options);
    stack.open(credits::CreditsAndAttribution);
    stack.nav(&mut host, Nav::Down, SIZE);
    stack.nav(&mut host, Nav::Activate, SIZE);
    let mut ui = Ui::with_scale(1280.0, 720.0, 2.0);
    stack.draw(&host, &mut ui);
    assert!(!ui.verts.is_empty());
    stack.key(&mut host, &Key::new(KeyCode::Escape), SIZE);
    stack.key(&mut host, &Key::new(KeyCode::Escape), SIZE);
    stack.key(&mut host, &Key::new(KeyCode::Escape), SIZE);
    assert!(!stack.is_open());
}

#[test]
fn the_credits_roll_closes_itself_at_its_end() {
    let mut stack: Stack<Host> = Stack::default();
    let mut host = Host::default();
    stack.open(Options);
    stack.open(credits::Roll::default());
    stack.tick(&mut host, SIZE);
    assert_eq!(stack.depth(), 2, "still rolling");
    stack.open(credits::Roll::finished());
    stack.tick(&mut host, SIZE);
    assert_eq!(stack.depth(), 2, "the finished roll closed itself");
}

#[test]
fn labels_follow_java() {
    assert_eq!(fov_label(70.0), "FOV: Normal");
    assert_eq!(fov_label(110.0), "FOV: Quake Pro");
    assert_eq!(fov_label(90.0), "FOV: 90");
    assert_eq!(percent_label("Master Volume", 0.0), "Master Volume: OFF");
    assert_eq!(percent_label("Music", 0.456), "Music: 46%");
    assert_eq!(video::max_fps_label(60), "Max Framerate: 60 fps");
    // f32 values just under a whole percent still show that percent.
    assert_eq!(video::brightness_label(0.53), "Brightness: 53");
    assert_eq!(video::brightness_label(0.59), "Brightness: 59");
}

/// v0.18 Track 9: Closed Captions sits in Music & Sound Options and in
/// Accessibility Settings with Java's label, off by default; the text
/// background pair follows it in Accessibility Settings.
#[test]
fn closed_captions_and_text_background_use_javas_labels() {
    let mut host = Host::default();
    assert_eq!(label(&MusicAndSounds, &host, sound::Id::Subtitles), "Closed Captions: OFF");
    assert_eq!(label(&Accessibility, &host, accessibility::Id::Subtitles), "Closed Captions: OFF");
    MusicAndSounds.activate(&mut host, sound::Id::Subtitles);
    assert!(host.settings.show_subtitles);
    assert_eq!(label(&Accessibility, &host, accessibility::Id::Subtitles), "Closed Captions: ON");
    let mut screen = Accessibility;
    screen.activate(&mut host, accessibility::Id::Subtitles);
    assert!(!host.settings.show_subtitles);
    assert_eq!(label(&screen, &host, accessibility::Id::TextBackgroundOpacity), "Text Background Opacity: 50%");
    assert_eq!(label(&screen, &host, accessibility::Id::TextBackground), "Text Background: Chat");
    screen.activate(&mut host, accessibility::Id::TextBackground);
    assert_eq!(label(&screen, &host, accessibility::Id::TextBackground), "Text Background: Everywhere");
    screen.slide(&mut host, accessibility::Id::TextBackgroundOpacity, 0.0);
    assert_eq!(label(&screen, &host, accessibility::Id::TextBackgroundOpacity), "Text Background Opacity: 0%");
    // Java's order: Closed Captions, then the text background pair, before View Bobbing.
    let ids: Vec<_> = screen.widgets(&host, (640.0, 360.0)).into_iter().map(|w| w.id).collect();
    let at = |id| ids.iter().position(|&i| i == id).unwrap();
    assert!(at(accessibility::Id::Subtitles) < at(accessibility::Id::TextBackgroundOpacity));
    assert!(at(accessibility::Id::TextBackgroundOpacity) < at(accessibility::Id::TextBackground));
    assert!(at(accessibility::Id::TextBackground) < at(accessibility::Id::ViewBobbing));
}

/// v0.18 Track 8: Clouds and Cloud Distance sit in Video Settings' Quality
/// section in Java's order, and Hide Sky Flashes in Accessibility Settings,
/// with Java 26.3's labels, values and defaults.
#[test]
fn cloud_and_sky_flash_options_use_javas_labels_and_order() {
    use voxelcraft::atmosphere::Clouds;
    let mut host = Host::default();
    let mut video = VideoSettings;
    assert_eq!(label(&video, &host, video::Id::Clouds), "Clouds: Fancy");
    for (want, caption) in [(Clouds::Off, "OFF"), (Clouds::Fast, "Fast"), (Clouds::Fancy, "Fancy")] {
        video.activate(&mut host, video::Id::Clouds);
        assert_eq!(host.settings.clouds, want);
        assert_eq!(label(&video, &host, video::Id::Clouds), format!("Clouds: {caption}"));
    }
    // Java's Fancy preset sets 64 (v1.0 Track 2).
    assert_eq!(label(&video, &host, video::Id::CloudDistance), "Cloud Distance: 64 Chunks");
    video.slide(&mut host, video::Id::CloudDistance, 0.0);
    assert_eq!(label(&video, &host, video::Id::CloudDistance), "Cloud Distance: 2 Chunks");
    video.slide(&mut host, video::Id::CloudDistance, 0.5);
    assert_eq!(host.settings.cloud_range, 65);
    let ids: Vec<_> = video.widgets(&host, (640.0, 360.0)).into_iter().map(|w| w.id).collect();
    let at = |id| ids.iter().position(|&i| i == id).unwrap();
    assert!(at(video::Id::SimulationDistance) < at(video::Id::Clouds));
    assert!(at(video::Id::Clouds) < at(video::Id::Particles));
    // Java: Particles, Mipmap Levels, (Entity Shadows), Menu Background Blur, Cloud Distance.
    assert!(at(video::Id::Particles) < at(video::Id::MipmapLevels));
    assert!(at(video::Id::MipmapLevels) < at(video::Id::MenuBlur));
    assert!(at(video::Id::MenuBlur) < at(video::Id::CloudDistance));
    assert!(at(video::Id::CloudDistance) < at(video::Id::PreferencesHeader));

    let mut screen = Accessibility;
    assert_eq!(label(&screen, &host, accessibility::Id::HideSkyFlashes), "Hide Sky Flashes: OFF");
    screen.activate(&mut host, accessibility::Id::HideSkyFlashes);
    assert!(host.settings.hide_lightning_flashes);
    assert_eq!(label(&screen, &host, accessibility::Id::HideSkyFlashes), "Hide Sky Flashes: ON");
    let ids: Vec<_> = screen.widgets(&host, (640.0, 360.0)).into_iter().map(|w| w.id).collect();
    let at = |id| ids.iter().position(|&i| i == id).unwrap();
    assert!(at(accessibility::Id::DamageTilt) < at(accessibility::Id::HideSkyFlashes));
}

/// v1.0 Track 9: Java 26.3's Controls order (Sneak, Sprint, Attack/Destroy,
/// Use Item/Place Block, Auto-Jump) with its labels, and the Attack
/// Indicator cycle in Video Settings' Preferences.
#[test]
fn controls_list_javas_toggles_and_auto_jump_in_order() {
    let mut host = Host::default();
    let mut controls = Controls;
    let ids: Vec<_> = controls.widgets(&host, (640.0, 360.0)).into_iter().map(|w| w.id).collect();
    let at = |id| ids.iter().position(|&i| i == id).unwrap();
    use controls::ControlsId as C;
    assert!(at(C::Sneak) < at(C::Sprint) && at(C::Sprint) < at(C::Attack));
    assert!(at(C::Attack) < at(C::Use) && at(C::Use) < at(C::AutoJump));
    // v1.0 round 2 R1: Sprint Window follows Auto-Jump, 7 ticks by default.
    assert!(at(C::AutoJump) < at(C::SprintWindow));
    // v1.5 Track 4: the Operator Items Tab comes last, off by default.
    assert!(at(C::SprintWindow) < at(C::OperatorItemsTab));
    assert_eq!(label(&controls, &host, C::OperatorItemsTab), "Operator Items Tab: OFF");
    assert_eq!(label(&controls, &host, C::SprintWindow), "Sprint Window: 7");
    controls.slide(&mut host, C::SprintWindow, 0.0);
    assert_eq!(
        (host.settings.sprint_window, label(&controls, &host, C::SprintWindow).as_str()),
        (0, "Sprint Window: OFF")
    );
    controls.slide(&mut host, C::SprintWindow, 1.0);
    assert_eq!(host.settings.sprint_window, 10);
    controls.slide(&mut host, C::SprintWindow, 0.7);
    assert_eq!(host.settings.sprint_window, 7);
    assert_eq!(label(&controls, &host, C::Attack), "Attack/Destroy: Hold");
    assert_eq!(label(&controls, &host, C::Use), "Use Item/Place Block: Hold");
    assert_eq!(label(&controls, &host, C::AutoJump), "Auto-Jump: OFF");
    for id in [C::Attack, C::Use, C::AutoJump] {
        controls.activate(&mut host, id);
    }
    assert!(host.settings.toggle_attack && host.settings.toggle_use && host.settings.auto_jump);
    assert_eq!(label(&controls, &host, C::Attack), "Attack/Destroy: Toggle");
    assert_eq!(label(&controls, &host, C::AutoJump), "Auto-Jump: ON");
    let mut video = VideoSettings;
    assert_eq!(label(&video, &host, video::Id::AttackIndicator), "Attack Indicator: Crosshair");
    video.activate(&mut host, video::Id::AttackIndicator);
    assert_eq!(label(&video, &host, video::Id::AttackIndicator), "Attack Indicator: Hotbar");
    video.activate(&mut host, video::Id::AttackIndicator);
    assert_eq!(label(&video, &host, video::Id::AttackIndicator), "Attack Indicator: OFF");
    // `VideoSettingsScreen.interfaceOptions`' first.
    assert_eq!(label(&video, &host, video::Id::AutosaveIndicator), "Autosave Indicator: ON");
    video.activate(&mut host, video::Id::AutosaveIndicator);
    assert!(!host.settings.show_autosave_indicator);
}

/// v1.9 Track 8: Java 26.4's Improved Fog toggle, on by default, right after
/// Weather Effect Radius. The Graphics button sets it as Java's presets do
/// (Fast off; Fancy and Fabulous on), and it can then be changed alone.
#[test]
fn improved_fog_toggles_after_weather_radius() {
    let mut host = Host::default();
    let mut video = VideoSettings;
    assert_eq!(label(&video, &host, video::Id::ImprovedFog), "Improved Fog: ON");
    video.activate(&mut host, video::Id::ImprovedFog);
    assert!(!host.settings.improved_fog);
    assert_eq!(label(&video, &host, video::Id::ImprovedFog), "Improved Fog: OFF");
    video.activate(&mut host, video::Id::Graphics);
    assert_eq!((host.settings.enhanced_graphics, host.settings.improved_fog), (false, false), "Classic: Fast");
    video.activate(&mut host, video::Id::ImprovedFog);
    assert!(host.settings.improved_fog, "changed alone after the preset");
    video.activate(&mut host, video::Id::Graphics);
    video.activate(&mut host, video::Id::Graphics);
    assert_eq!((host.settings.enhanced_graphics, host.settings.improved_fog), (false, false));
    video.activate(&mut host, video::Id::Graphics);
    assert_eq!((host.settings.enhanced_graphics, host.settings.improved_fog), (true, true), "Enhanced: Fancy");
    let widgets = video.widgets(&host, (640.0, 360.0));
    let at = |id| widgets.iter().position(|w| w.id == id).unwrap();
    assert_eq!(at(video::Id::ImprovedFog), at(video::Id::WeatherRadius) + 1);
    assert!(video::IMPROVED_FOG_TOOLTIP.starts_with("Blends the sky background with render distance-based fog"));
}

/// v1.10 Track 2 (UX-03b): Java 26.4's Directional Audio beside Closed
/// Captions, Web Links and Prompt on Links after Colors, and Monochrome Logo
/// after Hide Lightning Flashes, each with Java's label, default and
/// tooltip, toggling its setting.
#[test]
fn v1_10_options_sit_where_java_puts_them() {
    let mut host = Host::default();
    let size = (640.0, 360.0);
    let mut sounds = MusicAndSounds;
    assert_eq!(label(&sounds, &host, sound::Id::Directional), "Directional Audio: OFF");
    let widgets = sounds.widgets(&host, size);
    let rect = |id| widgets.iter().find(|w| w.id == id).unwrap().rect;
    let (captions, directional) = (rect(sound::Id::Subtitles), rect(sound::Id::Directional));
    assert_eq!(captions[1], directional[1], "one row");
    assert!(captions[0] < directional[0], "captions left, directional right");
    let tip = |w: &[crate::app::gui::Widget<sound::Id>]| {
        w.iter().find(|w| w.id == sound::Id::Directional).unwrap().tooltip.clone()
    };
    assert_eq!(tip(&widgets).as_deref(), Some("Classic stereo sound."));
    sounds.activate(&mut host, sound::Id::Directional);
    assert!(host.settings.directional_audio);
    assert_eq!(label(&sounds, &host, sound::Id::Directional), "Directional Audio: ON");
    assert!(tip(&sounds.widgets(&host, size)).unwrap().starts_with("Uses HRTF-based directional audio"));

    let mut c = chat::ChatSettings;
    assert_eq!(label(&c, &host, chat::Id::Links), "Web Links: ON");
    assert_eq!(label(&c, &host, chat::Id::LinksPrompt), "Prompt on Links: ON");
    let ids: Vec<_> = c.widgets(&host, size).into_iter().map(|w| w.id).collect();
    let at = |id| ids.iter().position(|&i| i == id).unwrap();
    assert_eq!(
        [at(chat::Id::Colors) + 1, at(chat::Id::Links) + 1, at(chat::Id::LinksPrompt) + 1],
        [at(chat::Id::Links), at(chat::Id::LinksPrompt), at(chat::Id::Opacity)],
        "Java's order: Colors, Web Links, Prompt on Links, Chat Text Opacity"
    );
    c.activate(&mut host, chat::Id::Links);
    c.activate(&mut host, chat::Id::LinksPrompt);
    assert!(!host.settings.chat_links && !host.settings.chat_links_prompt);
    assert_eq!(label(&c, &host, chat::Id::Links), "Web Links: OFF");

    let mut a = Accessibility;
    assert_eq!(label(&a, &host, accessibility::Id::MonochromeLogo), "Monochrome Logo: OFF");
    let widgets = a.widgets(&host, size);
    let at = |id| widgets.iter().position(|w| w.id == id).unwrap();
    assert_eq!(at(accessibility::Id::MonochromeLogo), at(accessibility::Id::HideSkyFlashes) + 1);
    assert_eq!(at(accessibility::Id::PanoramaSpeed), at(accessibility::Id::MonochromeLogo) + 1);
    let logo = &widgets[at(accessibility::Id::MonochromeLogo)];
    assert_eq!(logo.tooltip.as_deref(), Some(accessibility::MONOCHROME_LOGO_TOOLTIP));
    a.activate(&mut host, accessibility::Id::MonochromeLogo);
    assert!(host.settings.monochrome_logo);
    assert_eq!(label(&a, &host, accessibility::Id::MonochromeLogo), "Monochrome Logo: ON");
}

#[test]
fn visual_quality_choices_survive_preset_switches_and_cli_bounds() {
    use crate::render::Quality;
    let mut host = Host::default();
    let mut video = VideoSettings;
    video.activate(&mut host, video::Id::SunShadows);
    video.activate(&mut host, video::Id::Reflections);
    video.activate(&mut host, video::Id::Reflections);
    assert_eq!(label(&video, &host, video::Id::EdgeSmoothing), "Edge Smoothing: OFF");
    video.activate(&mut host, video::Id::EdgeSmoothing);
    video.slide(&mut host, video::Id::WeatherOpacity, 0.0);
    video.activate(&mut host, video::Id::Graphics);
    assert_eq!(label(&video, &host, video::Id::Graphics), "Graphics: Classic");
    for w in video.widgets(&host, (320., 240.)) {
        if matches!(w.id, video::Id::SunShadows | video::Id::Reflections | video::Id::EdgeSmoothing) {
            assert!(!w.enabled);
        }
    }
    assert_eq!(label(&video, &host, video::Id::WeatherOpacity), "Rain and Snow: 25%");
    assert_eq!((host.settings.sun_shadows, host.settings.reflections), (Quality::High, Quality::Off));
    assert_eq!(host.settings.weather_radius, 10);
    video.activate(&mut host, video::Id::Graphics);
    assert_eq!(label(&video, &host, video::Id::Graphics), "Graphics: Enhanced (Custom)");
    assert_eq!(label(&video, &host, video::Id::SunShadows), "Sun Shadows: High");
    assert_eq!(label(&video, &host, video::Id::Reflections), "Reflections: OFF");
    assert_eq!(label(&video, &host, video::Id::EdgeSmoothing), "Edge Smoothing: ON");
    let cli = crate::parse_args_from(
        [
            "--sun-shadows",
            "off",
            "--reflections",
            "high",
            "--weather-opacity",
            "40",
            "--queue-notices",
            "on",
            "--edge-smoothing",
            "on",
            "--render-scale",
            "65",
        ]
        .map(String::from),
    )
    .unwrap();
    assert_eq!(
        (cli.sun_shadows, cli.reflections, cli.weather_opacity, cli.queue_notifications, cli.edge_smoothing),
        (Some(Quality::Off), Some(Quality::High), Some(40), Some(true), Some(true))
    );
    assert_eq!(cli.render_scale, Some(65));
    for bad in [
        ["--weather-opacity", "24"],
        ["--weather-opacity", "101"],
        ["--render-scale", "45"],
        ["--render-scale", "105"],
        ["--render-scale", "72"],
        ["--reflections", "max"],
        ["--sun-shadows", "nan"],
        ["--edge-smoothing", "maybe"],
    ] {
        assert!(crate::parse_args_from(bad.map(String::from)).is_err());
    }
}

/// Each Enhanced effect has a button that steps through its own choices and
/// leaves the others alone.
#[test]
fn effect_buttons_step_through_their_choices() {
    use crate::render::Effects;
    let mut host = Host::default();
    host.settings.enhanced_graphics = true;
    let mut screen = VideoSettings;
    for key in Effects::KEYS {
        let id = video::Id::Effect(key);
        let before = host.settings.effects;
        let mut seen = vec![before.get(key).unwrap()];
        loop {
            screen.activate(&mut host, id);
            let now = host.settings.effects.get(key).unwrap();
            for other in Effects::KEYS.into_iter().filter(|&k| k != key) {
                assert_eq!(host.settings.effects.get(other), before.get(other), "{key} changed {other}");
            }
            if now == seen[0] {
                break;
            }
            seen.push(now);
            assert!(seen.len() <= 3, "{key}: {seen:?}");
        }
        assert!(seen.contains(&"off") && seen.len() >= 2, "{key}: {seen:?}");
    }
    assert_eq!(label(&screen, &host, video::Id::Effect("bloom")), "Bloom: Medium");
    host.no_effects = true;
    assert_eq!(label(&screen, &host, video::Id::Effect("bloom")), "Bloom: Unavailable");
}

/// The preset over the effects cycles OFF, Default and High, shows Custom
/// for anything else and never touches the camera's four. Render Scale
/// moves in fives below them. Both need Enhanced and a device for it.
#[test]
fn the_effects_preset_and_render_scale() {
    use crate::render::{Effects, Quality};
    let mut host = Host::default();
    host.settings.enhanced_graphics = true;
    host.settings.effects.lens_flare = true;
    let mut screen = VideoSettings;
    let widgets = screen.widgets(&host, (640.0, 360.0));
    let at = |id| widgets.iter().position(|w| w.id == id).unwrap();
    assert_eq!(at(video::Id::EffectsPreset), at(video::Id::EffectsHeader) + 1);
    assert_eq!(at(video::Id::Effect("ambientOcclusion")), at(video::Id::EffectsPreset) + 1);
    assert_eq!(at(video::Id::RenderScale), at(video::Id::Effect("colorGrading")) + 1);
    assert_eq!(label(&screen, &host, video::Id::EffectsPreset), "Effects: Default");
    for (caption, temporal) in [("High", Quality::High), ("OFF", Quality::Off), ("Default", Quality::Off)] {
        screen.activate(&mut host, video::Id::EffectsPreset);
        assert_eq!(label(&screen, &host, video::Id::EffectsPreset), format!("Effects: {caption}"));
        assert_eq!(host.settings.effects.temporal, temporal);
        assert!(host.settings.effects.lens_flare, "{caption} kept Lens Flare");
    }
    screen.activate(&mut host, video::Id::Effect("bloom"));
    assert_eq!(label(&screen, &host, video::Id::EffectsPreset), "Effects: Custom");
    screen.activate(&mut host, video::Id::EffectsPreset);
    assert_eq!(host.settings.effects, Effects { lens_flare: true, ..Effects::default() }, "Custom goes to Default");

    assert_eq!(label(&screen, &host, video::Id::RenderScale), "Render Scale: 100%");
    screen.slide(&mut host, video::Id::RenderScale, 0.0);
    assert_eq!(host.settings.render_scale, 50);
    screen.slide(&mut host, video::Id::RenderScale, 0.52);
    assert_eq!(label(&screen, &host, video::Id::RenderScale), "Render Scale: 75%");

    host.settings.enhanced_graphics = false;
    let before = host.settings;
    screen.activate(&mut host, video::Id::EffectsPreset);
    screen.slide(&mut host, video::Id::RenderScale, 1.0);
    assert_eq!(host.settings, before, "Classic keeps both");
    for w in screen.widgets(&host, (640.0, 360.0)) {
        if matches!(w.id, video::Id::EffectsPreset | video::Id::RenderScale) {
            assert!(!w.enabled, "{:?}", w.id);
        }
    }
    host.settings.enhanced_graphics = true;
    host.no_effects = true;
    assert_eq!(label(&screen, &host, video::Id::EffectsPreset), "Effects: Unavailable");
    assert_eq!(label(&screen, &host, video::Id::RenderScale), "Render Scale: Unavailable");
    screen.slide(&mut host, video::Id::RenderScale, 1.0);
    assert_eq!(host.settings.render_scale, 75);
}
