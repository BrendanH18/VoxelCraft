//! Player options, kept across worlds in `saves/options.txt` as
//! `key=value` lines. Unknown keys and bad values fall back to defaults.

use std::path::Path;

use crate::audio::SoundSource;

/// A session flag stays out of options.txt until the player changes
/// that setting. Retire it on the first edit, even if a later edit in
/// the same menu returns to the command-line value. `name in group` is a
/// field of `Settings::group`.
macro_rules! session_options {
    ($args:ident, $($name:ident $(in $group:ident)? : $ty:ty = $value:expr),+ $(,)?) => {
        #[derive(Default)]
        pub(super) struct SessionOptions {
            $($name: Option<($ty, $ty)>),+
        }

        impl SessionOptions {
            pub fn apply(settings: &mut Settings, $args: &crate::Args) -> Self {
                let mut options = Self::default();
                $(
                    if let Some(value) = $value {
                        options.$name = Some((settings$(.$group)?.$name, value));
                        settings$(.$group)?.$name = value;
                    }
                )+
                options
            }

            pub fn edited(&mut self, settings: &Settings) {
                $(
                    if self.$name.is_some_and(|(_, value)| settings$(.$group)?.$name != value) {
                        self.$name = None;
                    }
                )+
            }

            pub fn persistent(&self, mut settings: Settings) -> Settings {
                $(
                    if let Some((old, value)) = self.$name && settings$(.$group)?.$name == value {
                        settings$(.$group)?.$name = old;
                    }
                )+
                settings
            }
        }
    }
}

session_options! {
    args,
    render_distance: i32 = args.render_distance,
    left_handed: bool = args.left_handed,
    skin_model: voxelcraft::entity::player_skin::ArmModel = args.skin_model,
    volume: f32 = args.volume,
    vsync: bool = (args.no_vsync || args.benchmark_scene.is_some()).then_some(false),
    enhanced_graphics: bool = args.enhanced_graphics,
    sun_shadows: crate::render::Quality = args.sun_shadows,
    reflections: crate::render::Quality = args.reflections,
    edge_smoothing: bool = args.edge_smoothing,
    ambient_occlusion in effects: crate::render::Quality = args.graphics_effects.map(|e| e.ambient_occlusion),
    bloom in effects: crate::render::Quality = args.graphics_effects.map(|e| e.bloom),
    light_shafts in effects: crate::render::Quality = args.graphics_effects.map(|e| e.light_shafts),
    water in effects: crate::render::Quality = args.graphics_effects.map(|e| e.water),
    surfaces in effects: crate::render::Quality = args.graphics_effects.map(|e| e.surfaces),
    sky in effects: bool = args.graphics_effects.map(|e| e.sky),
    foliage in effects: bool = args.graphics_effects.map(|e| e.foliage),
    colored_light in effects: bool = args.graphics_effects.map(|e| e.colored_light),
    screen_reflections in effects: crate::render::Quality = args.graphics_effects.map(|e| e.screen_reflections),
    volumetric_clouds in effects: crate::render::Quality = args.graphics_effects.map(|e| e.volumetric_clouds),
    volumetric_fog in effects: crate::render::Quality = args.graphics_effects.map(|e| e.volumetric_fog),
    dynamic_lights in effects: bool = args.graphics_effects.map(|e| e.dynamic_lights),
    particles in effects: bool = args.graphics_effects.map(|e| e.particles),
    contact_shadows in effects: bool = args.graphics_effects.map(|e| e.contact_shadows),
    colored_shadows in effects: bool = args.graphics_effects.map(|e| e.colored_shadows),
    heat_haze in effects: bool = args.graphics_effects.map(|e| e.heat_haze),
    eye_adaptation in effects: bool = args.graphics_effects.map(|e| e.eye_adaptation),
    temporal in effects: crate::render::Quality = args.graphics_effects.map(|e| e.temporal),
    motion_blur in effects: crate::render::Quality = args.graphics_effects.map(|e| e.motion_blur),
    depth_of_field in effects: crate::render::Quality = args.graphics_effects.map(|e| e.depth_of_field),
    lens_flare in effects: bool = args.graphics_effects.map(|e| e.lens_flare),
    color_grading in effects: crate::render::Quality = args.graphics_effects.map(|e| e.color_grading),
    render_scale: u8 = args.render_scale,
    weather_opacity: u8 = args.weather_opacity,
    queue_notifications: bool = args.queue_notifications,
    improved_fog: bool = args.improved_fog,
    gui_scale: u32 = args.gui_scale,
}

/// v1.0 round 2 R1: Java's `sprintWindow` default and `IntRange` top.
pub const SPRINT_WINDOW_DEFAULT: u8 = 7;
pub const SPRINT_WINDOW_MAX: u8 = 10;

/// v1.0 R17b: Java's `soundDevice`: the output device's name, empty for
/// the system default. Kept in a buffer of its own so `Settings` stays
/// `Copy`; a longer name is cut at a character boundary (it then matches no
/// device, so the system default plays, as for a device that's gone).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SoundDevice {
    len: u8,
    bytes: [u8; SoundDevice::MAX],
}

impl SoundDevice {
    pub const MAX: usize = 120;

    pub fn new(name: &str) -> Self {
        let mut end = name.len().min(Self::MAX);
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        let mut bytes = [0; Self::MAX];
        bytes[..end].copy_from_slice(&name.as_bytes()[..end]);
        Self { len: end as u8, bytes }
    }

    pub fn name(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or("")
    }
}

impl Default for SoundDevice {
    fn default() -> Self {
        Self::new("")
    }
}

impl std::fmt::Debug for SoundDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.name())
    }
}

/// v1.5 Track 6 (DEF-04): the chosen skin's file name in the skins folder
/// (`skin`), empty for the default skin. Fixed-size, as [`SoundDevice`], so
/// [`Settings`] stays `Copy`; a name that isn't a plain `.png` file name
/// ([`voxelcraft::entity::player_skin::valid_file_name`]) reads as empty.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SkinFile {
    len: u8,
    bytes: [u8; SkinFile::MAX],
}

impl SkinFile {
    pub const MAX: usize = 64;

    pub fn new(name: &str) -> Self {
        let mut bytes = [0; Self::MAX];
        if !voxelcraft::entity::player_skin::valid_file_name(name) {
            return Self { len: 0, bytes };
        }
        bytes[..name.len()].copy_from_slice(name.as_bytes());
        Self { len: name.len() as u8, bytes }
    }

    pub fn name(&self) -> &str {
        std::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or("")
    }

    pub fn is_default(&self) -> bool {
        self.len == 0
    }
}

impl Default for SkinFile {
    fn default() -> Self {
        Self::new("")
    }
}

impl std::fmt::Debug for SkinFile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.name())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// In 32-block chunks.
    pub render_distance: i32,
    /// In Java 16-block chunks.
    pub simulation_distance: i32,
    /// Vertical field of view, degrees.
    pub fov: f32,
    /// Multiplier on the base mouse sensitivity.
    pub sensitivity: f32,
    /// Master volume, 0..1.
    pub volume: f32,
    /// Music category, multiplied by master volume.
    pub music_volume: f32,
    pub vsync: bool,
    pub enhanced_graphics: bool,
    pub sun_shadows: crate::render::Quality,
    pub reflections: crate::render::Quality,
    pub edge_smoothing: bool,
    /// The other Enhanced effects, each under its own key.
    pub effects: crate::render::Effects,
    /// Render Scale (`renderScale`): the share of the window's pixels an
    /// Enhanced world is drawn at, in percent ([`RENDER_SCALE`]).
    pub render_scale: u8,
    /// The compact FPS counter. v0.18 Track 2: off unless a saved
    /// `show_fps` line says otherwise; files that have one keep it.
    pub show_fps: bool,
    pub view_bobbing: bool,
    pub particles: crate::particles::Setting,
    pub fullscreen: super::fullscreen::Mode,
    /// Ask GitHub for a newer release on the title screen.
    pub check_updates: bool,
    /// A release the player chose to skip.
    pub skip_update: Option<crate::update::Version>,
    /// The other sound categories, multiplied by master volume
    /// (`volume` and `music_volume` above are Master and Music).
    pub record_volume: f32,
    pub weather_volume: f32,
    pub block_volume: f32,
    pub hostile_volume: f32,
    pub neutral_volume: f32,
    pub player_volume: f32,
    pub ambient_volume: f32,
    pub ui_volume: f32,
    // Display, accessibility and controls (v0.11), under Java's option names.
    /// GUI Scale: 0 is Auto, otherwise a fixed scale (capped to what fits).
    pub gui_scale: u32,
    /// Max Framerate in fps, 10 to 260 in steps of 10; 260 is Unlimited.
    pub max_fps: u32,
    /// Java's gamma, "Brightness": 0 Moody, 0.5 Default, 1 Bright.
    pub brightness: f32,
    /// FOV Effects, 0..1: how much speed, flying and bows change the FOV.
    pub fov_effects: f32,
    /// Distortion Effects, 0..1: the nausea and portal warp.
    pub distortion: f32,
    /// Damage Tilt, 0..1: the camera roll when hurt.
    pub damage_tilt: f32,
    /// Sneak and Sprint: Toggle instead of Hold.
    pub toggle_sneak: bool,
    pub toggle_sprint: bool,
    pub invert_mouse_x: bool,
    pub invert_mouse_y: bool,
    /// Scroll Sensitivity: Java's `mouseWheelSensitivity`, 0.01 to 10.
    pub scroll_sensitivity: f64,
    /// Discrete Scrolling: every wheel event counts as one notch.
    pub discrete_scroll: bool,
    /// v0.18 Track 9: Java's Closed Captions (`showSubtitles`, off).
    pub show_subtitles: bool,
    /// v1.0 gap track 6b: Java's `advancedItemTooltips` (F3+H, off): item
    /// tooltips add the durability, the item's id and its component count.
    pub advanced_tooltips: bool,
    /// Text Background Opacity (`textBackgroundOpacity`, 0..1, 0.5): the
    /// text backing where Text Background is Everywhere.
    pub text_background_opacity: f32,
    /// Text Background (`backgroundForChatOnly`): Chat (true, the default)
    /// keeps each overlay's own backing; Everywhere uses the opacity above.
    pub background_for_chat_only: bool,
    /// v1.2 Track 9: Java's Biome Blend (`biomeBlendRadius`, 0..=7, 2): the
    /// radius in blocks over which biome colours are averaged.
    pub biome_blend: u8,
    /// v0.18 Track 3: Java's Mipmap Levels (`mipmapLevels`, 0..=4, 4): how
    /// many of the block textures' smaller levels distant surfaces may use.
    pub mipmap_levels: u32,
    /// v0.18 Track 2: Menu Background Blur (`menuBackgroundBlurriness`,
    /// 0 to 10, default 5; 0 is OFF): the blur radius behind menus.
    pub menu_blur: u32,
    /// v0.18 Track 7: Panorama Scroll Speed (`panoramaScrollSpeed`, 0..1,
    /// 1): how fast the title panorama turns.
    pub panorama_speed: f64,
    /// v1.0 second gap round R16: Notification Time
    /// (`notificationDisplayTime`, 0.5 to 10 in tenths, default 1): how long
    /// captions (and Java's toasts) stay up.
    pub notification_time: f64,
    /// Wait for free space beside containers before showing notifications.
    pub queue_notifications: bool,
    /// v0.18 Track 8: Java's Clouds (`renderClouds`: Fancy).
    pub clouds: voxelcraft::atmosphere::Clouds,
    /// Cloud Distance (`cloudRange`) in Java chunks, 2..128 (64, Java's
    /// Fancy preset; v1.0 Track 2).
    pub cloud_range: u32,
    /// Hide Sky Flashes (`hideLightningFlashes`, off): lightning no longer
    /// lights up the sky; the bolts still show.
    pub hide_lightning_flashes: bool,
    /// v1.7 Track 4 (DEF-05): Hide Splash Texts (`hideSplashTexts`, off):
    /// the title screen draws no splash (`TitleScreen.extractRenderState`).
    pub hide_splash_texts: bool,
    /// v0.18 Track 6: Java's Entity Shadows (`entityShadows`, on).
    pub entity_shadows: bool,
    /// v1.0 Track 9: Java's Attack/Destroy and Use Item/Place Block
    /// (`toggleAttack`, `toggleUse`, both Hold): Toggle makes a press flip
    /// the button's held state, as `ToggleKeyMapping` does.
    pub toggle_attack: bool,
    pub toggle_use: bool,
    /// Auto-Jump (`autoJump`, off in Java 26.3): `LocalPlayer.updateAutoJump`.
    pub auto_jump: bool,
    /// v1.5 Track 4: Operator Items Tab (`operatorItemsTab`, off): the
    /// creative Operator Utilities tab for an operator in Creative.
    pub operator_items_tab: bool,
    /// v1.0 round 2 R1: Sprint Window (`sprintWindow`, 0 to 10, 7): the
    /// ticks a second tap of forward has to start a sprint; 0 is OFF.
    pub sprint_window: u8,
    /// Reduce FPS When (`inactivityFpsLimit`, AFK).
    pub inactivity_fps: InactivityFps,
    /// Attack Indicator (`attackIndicator`, Crosshair).
    pub attack_indicator: AttackIndicator,
    /// v1.14 Track 7: Autosave Indicator (`showAutosaveIndicator`, on).
    pub show_autosave_indicator: bool,
    /// v1.0 final F6: Entity Distance (`entityDistanceScaling`, 0.5 to 5 in
    /// quarters, 1): multiplies `Entity.viewScale`, how far entities draw.
    pub entity_distance: f64,
    /// Weather Effect Radius (`weatherRadius`, 3 to 10 blocks, 10).
    pub weather_radius: u32,
    /// Visibility of rain and snow sheets, independent of weather, sound and fog.
    pub weather_opacity: u8,
    /// v1.9 Track 8: Improved Fog (`improvedFog`, Java 26.4's
    /// `Options.improvedFog`, default true). Java's graphics preset turns it
    /// off on Fast and on on Fancy and Fabulous; here the Graphics button
    /// does the same for Classic and Enhanced.
    pub improved_fog: bool,
    /// v1.10 Track 2 (UX-03b): Directional Audio (`directionalAudio`, Java
    /// 26.4's `Options.directionalAudio`, off): Java turns OpenAL's HRTF on;
    /// here the mixer's binaural panning ([`crate::audio::mixer`]).
    pub directional_audio: bool,
    /// v1.10 Track 2 (UX-03b): Web Links (`chatLinks`, on) and Prompt on
    /// Links (`chatLinksPrompt`, on): `Screen.clickUrlAction` for styled
    /// text's `open_url` clicks.
    pub chat_links: bool,
    pub chat_links_prompt: bool,
    /// v1.14 Track 9: `pauseOnLostFocus` (F3+P, on): switching away from
    /// the window opens the pause menu.
    pub pause_on_lost_focus: bool,
    /// v1.14 Track 9: Reduced Debug Info (`reducedDebugInfo`, off): the
    /// `reduced_debug_info` game rule's limits for this player alone.
    pub reduced_debug_info: bool,
    /// v1.14 Track 9: Debug Text GUI Scale (`debugGuiScale`): -1 the same
    /// as the rest of the screen, 0 Auto.
    pub debug_gui_scale: i32,
    /// v1.10 Track 2 (UX-03b): Monochrome Logo
    /// (`darkMojangStudiosBackground`, off): the loading overlay's
    /// background black instead of the brand red (`LoadingOverlay`).
    pub monochrome_logo: bool,
    /// Darkness Pulsing (`darknessEffectScale`, 0..1, 1): scales Darkness's
    /// dimming and pulse in the lightmap (`LightmapRenderStateExtractor`).
    pub darkness_effect_scale: f32,
    /// Narrator/Voice (`soundCategory_voice`, 1): Java's Voice category,
    /// which only the narrator plays in.
    pub voice_volume: f32,
    /// Chat Settings (`ChatOptionsScreen`), each under Java's key and default.
    pub chat: ChatOptions,
    /// v1.0 R17b: Skin Customization's toggles (`modelPart_<part>`, all on).
    pub model_parts: voxelcraft::entity::player_model::ModelParts,
    /// v1.0 R17b: the sound Device (`soundDevice`, the system default).
    pub sound_device: SoundDevice,
    /// v1.0 R17c: Main Hand (`mainHand`, Right): `true` for Left.
    pub left_handed: bool,
    /// v1.5 Track 6 (DEF-04): the chosen skin (`skin`, a file in the skins
    /// folder; empty: the default skin) and its arm model (`skinModel`,
    /// `PlayerModelType`'s id: `wide` or `slim`).
    pub skin: SkinFile,
    pub skin_model: voxelcraft::entity::player_skin::ArmModel,
    /// v1.6 Track 4 (DEF-05): Java's `resourcePacks` (the selected packs
    /// not fixed in place, bottom first) and `incompatibleResourcePacks`
    /// (those of them chosen though incompatible), JSON lists of pack ids.
    pub resource_packs: voxelcraft::resource_pack::PackList,
    pub incompatible_resource_packs: voxelcraft::resource_pack::PackList,
    /// v1.8 Track 4 (DEF-05): the language (`lang`, `en_us`): Java's
    /// `Options.languageCode`, read over English when a selected resource
    /// pack supplies it.
    pub lang: voxelcraft::resource_pack::lang::Code,
    /// v1.6 Track 6: the skin and arms of each split-screen player profile,
    /// `Player2` to `Player8` ([`seat_skin_index`]), saved as
    /// `skin_<profile>` and `skinModel_<profile>` when not the default.
    pub seat_skins: [(SkinFile, voxelcraft::entity::player_skin::ArmModel); SEAT_SKINS],
    pub keys: super::keys::Bindings,
}

/// v1.6 Track 6: how many split-screen profiles have a skin of their own:
/// `Player2` to `Player8`, the names controller seats take.
pub const SEAT_SKINS: usize = 7;

/// v1.6 Track 6: the [`Settings::seat_skins`] entry of split-screen profile
/// `name` (`Player2` is 0).
pub fn seat_skin_index(name: &str) -> Option<usize> {
    let n: usize = name.strip_prefix("Player")?.parse().ok()?;
    (2..2 + SEAT_SKINS).contains(&n).then(|| n - 2)
}

/// v1.6 Track 6: a saved skin file name, as written: every space kept, and
/// one pair of quotes around it dropped (Java writes strings quoted).
fn saved_file_name(raw: &str) -> &str {
    let quoted = raw.trim();
    match quoted.strip_prefix('"').and_then(|q| q.strip_suffix('"')) {
        Some(inner) if quoted.len() >= 2 => inner,
        _ => raw,
    }
}

/// Java's `ChatVisiblity`, saved as its id (0, 1, 2; `LEGACY_CODEC`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatVisibility {
    #[default]
    Full,
    System,
    Hidden,
}

impl ChatVisibility {
    pub const ALL: [Self; 3] = [Self::Full, Self::System, Self::Hidden];

    pub fn id(self) -> i32 {
        self as i32
    }

    pub fn from_id(id: i32) -> Self {
        Self::ALL[id.rem_euclid(3) as usize]
    }

    pub fn next(self) -> Self {
        Self::from_id(self.id() + 1)
    }

    /// `options.chat.visibility.full`, `.system`, `.hidden`.
    pub fn caption(self) -> &'static str {
        match self {
            Self::Full => "Shown",
            Self::System => "Commands Only",
            Self::Hidden => "Hidden",
        }
    }
}

/// Java 26.3's chat options (`Options.chat*`), with `ChatComponent`'s sizes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChatOptions {
    /// Chat (`chatVisibility`, Shown).
    pub visibility: ChatVisibility,
    /// Colors (`chatColors`, on).
    pub colors: bool,
    /// Chat Text Opacity (`chatOpacity`, 1): text alpha `0.1 + 0.9 * v`.
    pub opacity: f32,
    /// Chat Text Size (`chatScale`, 1; OFF at 0).
    pub scale: f32,
    /// Line Spacing (`chatLineSpacing`, 0).
    pub line_spacing: f32,
    /// Chat Delay (`chatDelay`, 0 to 6 seconds in tenths, 0).
    pub delay: f32,
    /// Width (`chatWidth`, 1: 320 pixels).
    pub width: f32,
    /// Focused Height (`chatHeightFocused`, 1: 180 pixels).
    pub height_focused: f32,
    /// Unfocused Height (`chatHeightUnfocused`, 90 pixels).
    pub height_unfocused: f32,
    /// v1.14 Track 9: Command Suggestions (`autoSuggestions`, on): the list
    /// opens as a command is typed; Tab opens it either way.
    pub suggestions: bool,
    /// v1.14 Track 9: Save Unsent Chats (`saveChatDrafts`, off): Escape
    /// keeps what was typed for the next time the chat opens.
    pub drafts: bool,
}

impl Default for ChatOptions {
    fn default() -> Self {
        Self {
            visibility: ChatVisibility::Full,
            colors: true,
            opacity: 1.0,
            scale: 1.0,
            line_spacing: 0.0,
            delay: 0.0,
            width: 1.0,
            height_focused: 1.0,
            height_unfocused: CHAT_HEIGHT_UNFOCUSED_DEFAULT,
            suggestions: true,
            drafts: false,
        }
    }
}

/// `ChatComponent.defaultUnfocusedPct`: 70 / 160.
pub const CHAT_HEIGHT_UNFOCUSED_DEFAULT: f32 = 70.0 / 160.0;

impl ChatOptions {
    /// `ChatComponent.getWidth`: 40 to 320 pixels.
    pub fn width_px(pct: f32) -> i32 {
        (f64::from(pct) * 280.0 + 40.0).floor() as i32
    }

    /// `ChatComponent.getHeight`: 20 to 180 pixels.
    pub fn height_px(pct: f32) -> i32 {
        (f64::from(pct) * 160.0 + 20.0).floor() as i32
    }

    /// `ChatComponent.getLineHeight`.
    pub fn line_height(&self) -> i32 {
        (9.0 * (f64::from(self.line_spacing) + 1.0)) as i32
    }

    /// `ChatComponent.getLinesPerPage` for the focused or unfocused chat.
    pub fn lines_per_page(&self, focused: bool) -> usize {
        let h = Self::height_px(if focused { self.height_focused } else { self.height_unfocused });
        (h / self.line_height().max(1)).max(0) as usize
    }

    fn clamped(mut self) -> Self {
        for v in [
            &mut self.opacity,
            &mut self.scale,
            &mut self.line_spacing,
            &mut self.width,
            &mut self.height_focused,
            &mut self.height_unfocused,
        ] {
            *v = v.clamp(0.0, 1.0);
        }
        // `IntRange(0, 60).xmap(v / 10)`: tenths of a second.
        self.delay = (self.delay.clamp(0.0, 6.0) * 10.0).round() / 10.0;
        self
    }
}

/// Java's `InactivityFpsLimit` (Reduce FPS When), saved by name as
/// `inactivityFpsLimit`: whether a player who has gone away lowers the frame
/// rate, or only a minimised window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum InactivityFps {
    Minimized,
    #[default]
    Afk,
}

impl InactivityFps {
    /// The value `options.txt` holds (`StringRepresentable`).
    pub fn saved(self) -> &'static str {
        match self {
            Self::Minimized => "minimized",
            Self::Afk => "afk",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        // Java quotes an enum's name in `options.txt`.
        match text.trim().trim_matches('"') {
            "minimized" => Some(Self::Minimized),
            "afk" => Some(Self::Afk),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Minimized => Self::Afk,
            Self::Afk => Self::Minimized,
        }
    }

    /// `options.inactivityFpsLimit.minimized` and `.afk`.
    pub fn caption(self) -> &'static str {
        match self {
            Self::Minimized => "Minimized",
            Self::Afk => "AFK",
        }
    }

    /// The caption's `.tooltip`.
    pub fn tooltip(self) -> &'static str {
        match self {
            Self::Minimized => "Limits framerate only when the game window is minimized.",
            Self::Afk => {
                "Limits framerate to 30 when the game is not getting any player input for more than a minute. Further limits it to 10 after 9 more minutes."
            }
        }
    }
}

/// Java's `AttackIndicatorStatus`, saved as its id (0, 1, 2) like Java's
/// `LEGACY_CODEC`; an id out of range wraps (`ByIdMap.OutOfBoundsStrategy.WRAP`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AttackIndicator {
    Off,
    #[default]
    Crosshair,
    Hotbar,
}

impl AttackIndicator {
    pub const ALL: [Self; 3] = [Self::Off, Self::Crosshair, Self::Hotbar];

    pub fn id(self) -> i32 {
        self as i32
    }

    pub fn from_id(id: i32) -> Self {
        Self::ALL[id.rem_euclid(Self::ALL.len() as i32) as usize]
    }

    /// The option button's cycle (`OptionInstance.Enum`): the next value.
    pub fn next(self) -> Self {
        Self::from_id(self.id() + 1)
    }

    /// `options.off`, `options.attack.crosshair`, `options.attack.hotbar`.
    pub fn caption(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Crosshair => "Crosshair",
            Self::Hotbar => "Hotbar",
        }
    }
}

pub const RENDER_DISTANCE: (i32, i32) = (2, 32);
pub const FOV: (f32, f32) = (30.0, 110.0);
pub const SENSITIVITY: (f32, f32) = (0.25, 3.0);
/// Max Framerate's range; the top value is Unlimited.
pub const MAX_FPS: (u32, u32) = (10, 260);
/// Menu Background Blur's range and default (`Options.menuBackgroundBlurriness`).
pub const MENU_BLUR: (u32, u32) = (0, 10);
pub const MENU_BLUR_DEFAULT: u32 = 5;
/// Java's Scroll Sensitivity slider: 10^(n/100) for n in -200..=100.
pub const SCROLL_STEPS: (i32, i32) = (-200, 100);
/// v1.2 Track 9: Biome Blend's range (Java 26.3's `biomeBlendRadius`).
pub const BIOME_BLEND: (u8, u8) = voxelcraft::world::biome_tint::BLEND_RADIUS;

/// Mipmap Levels' range (Java 26.3; `tests/fixtures/java/26.3/mipmap_levels.json`).
pub const MIPMAP_LEVELS: (u32, u32) = (0, 4);
/// Entity Distance's range (`IntRange(2, 20).xmap(v / 4.0)`).
pub const ENTITY_DISTANCE: (f64, f64) = (0.5, 5.0);
/// Weather Effect Radius's range and default in blocks.
pub const WEATHER_RADIUS: (u32, u32) = (3, 10);
/// Render Scale's range in percent, in steps of [`RENDER_SCALE_STEP`]. The
/// top is the window's own size and the default.
pub const RENDER_SCALE: (u8, u8) = (50, 100);
pub const RENDER_SCALE_STEP: u8 = 5;

impl Default for Settings {
    fn default() -> Self {
        Self {
            render_distance: 8,
            simulation_distance: crate::world::activity::DEFAULT_SIMULATION_DISTANCE,
            fov: 70.0,
            sensitivity: 1.0,
            volume: 1.0,
            music_volume: 1.0,
            vsync: true,
            enhanced_graphics: true,
            sun_shadows: Default::default(),
            reflections: Default::default(),
            edge_smoothing: false,
            effects: Default::default(),
            render_scale: RENDER_SCALE.1,
            show_fps: false,
            view_bobbing: true,
            particles: Default::default(),
            fullscreen: Default::default(),
            check_updates: true,
            skip_update: None,
            record_volume: 1.0,
            weather_volume: 1.0,
            block_volume: 1.0,
            hostile_volume: 1.0,
            neutral_volume: 1.0,
            player_volume: 1.0,
            ambient_volume: 1.0,
            ui_volume: 1.0,
            gui_scale: 0,
            max_fps: 120,
            brightness: 0.5,
            fov_effects: 1.0,
            distortion: 1.0,
            damage_tilt: 1.0,
            toggle_sneak: false,
            toggle_sprint: false,
            invert_mouse_x: false,
            invert_mouse_y: false,
            scroll_sensitivity: 1.0,
            discrete_scroll: false,
            show_subtitles: false,
            advanced_tooltips: false,
            text_background_opacity: 0.5,
            background_for_chat_only: true,
            biome_blend: voxelcraft::world::biome_tint::DEFAULT_BLEND_RADIUS,
            mipmap_levels: MIPMAP_LEVELS.1,
            menu_blur: MENU_BLUR_DEFAULT,
            panorama_speed: voxelcraft::title::options::PANORAMA_SPEED_DEFAULT,
            notification_time: 1.0,
            queue_notifications: false,
            clouds: voxelcraft::atmosphere::Clouds::Fancy,
            cloud_range: voxelcraft::atmosphere::DEFAULT_CLOUD_RANGE,
            hide_lightning_flashes: false,
            hide_splash_texts: false,
            entity_shadows: voxelcraft::entity::shadow::OPTION_DEFAULT,
            toggle_attack: false,
            toggle_use: false,
            auto_jump: false,
            operator_items_tab: false,
            sprint_window: SPRINT_WINDOW_DEFAULT,
            inactivity_fps: InactivityFps::Afk,
            attack_indicator: AttackIndicator::Crosshair,
            show_autosave_indicator: true,
            entity_distance: 1.0,
            weather_radius: WEATHER_RADIUS.1,
            weather_opacity: 100,
            improved_fog: true,
            directional_audio: false,
            chat_links: true,
            chat_links_prompt: true,
            pause_on_lost_focus: true,
            reduced_debug_info: false,
            debug_gui_scale: 0,
            monochrome_logo: false,
            darkness_effect_scale: 1.0,
            voice_volume: 1.0,
            chat: ChatOptions::default(),
            model_parts: Default::default(),
            sound_device: SoundDevice::default(),
            left_handed: false,
            skin: SkinFile::default(),
            skin_model: Default::default(),
            resource_packs: Default::default(),
            incompatible_resource_packs: Default::default(),
            lang: Default::default(),
            seat_skins: Default::default(),
            keys: Default::default(),
        }
    }
}

impl Settings {
    /// The volume of a sound category, 0..1.
    pub fn sound_volume(&self, source: SoundSource) -> f32 {
        *self.sound_volume_ref(source)
    }

    pub fn set_sound_volume(&mut self, source: SoundSource, volume: f32) {
        *self.sound_volume_mut(source) = volume;
    }

    fn sound_volume_ref(&self, source: SoundSource) -> &f32 {
        match source {
            SoundSource::Master => &self.volume,
            SoundSource::Music => &self.music_volume,
            SoundSource::Records => &self.record_volume,
            SoundSource::Weather => &self.weather_volume,
            SoundSource::Blocks => &self.block_volume,
            SoundSource::Hostile => &self.hostile_volume,
            SoundSource::Neutral => &self.neutral_volume,
            SoundSource::Players => &self.player_volume,
            SoundSource::Ambient => &self.ambient_volume,
            SoundSource::Ui => &self.ui_volume,
        }
    }

    fn sound_volume_mut(&mut self, source: SoundSource) -> &mut f32 {
        match source {
            SoundSource::Master => &mut self.volume,
            SoundSource::Music => &mut self.music_volume,
            SoundSource::Records => &mut self.record_volume,
            SoundSource::Weather => &mut self.weather_volume,
            SoundSource::Blocks => &mut self.block_volume,
            SoundSource::Hostile => &mut self.hostile_volume,
            SoundSource::Neutral => &mut self.neutral_volume,
            SoundSource::Players => &mut self.player_volume,
            SoundSource::Ambient => &mut self.ambient_volume,
            SoundSource::Ui => &mut self.ui_volume,
        }
    }

    /// A missing or unreadable file gives defaults. Skip malformed lines
    /// before both parsing values and checking for legacy key bindings.
    pub fn load(path: &Path) -> Self {
        let Ok(bytes) = std::fs::read(path) else { return Self::default() };
        let text = String::from_utf8(bytes).unwrap_or_else(|error| {
            log::warn!("Ignoring lines with invalid UTF-8 in {}", path.display());
            error
                .as_bytes()
                .split_inclusive(|&byte| byte == b'\n')
                .filter_map(|line| std::str::from_utf8(line).ok())
                .collect()
        });
        Self::parse(&text)
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(path, self.serialize())
    }

    pub fn parse(text: &str) -> Self {
        let mut s = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            if s.parse_skin(key.trim(), value) {
                continue;
            }
            let value = value.trim();
            let num = || value.parse::<f32>().ok().filter(|v| v.is_finite());
            match key.trim() {
                "render_distance" => {
                    if let Ok(v) = value.parse::<i32>() {
                        s.render_distance = v;
                    }
                }
                "simulation_distance" => {
                    if let Ok(v) = value.parse::<i32>() {
                        s.simulation_distance = v;
                    }
                }
                "fov" => s.fov = num().unwrap_or(s.fov),
                "sensitivity" => s.sensitivity = num().unwrap_or(s.sensitivity),
                key if let Some(source) = SoundSource::from_option_key(key) => {
                    s.set_sound_volume(source, num().unwrap_or(s.sound_volume(source)))
                }
                // Java's key is `bobView`; files before v1.0 wrote `view_bobbing`.
                "view_bobbing" | "bobView" if value == "true" => s.view_bobbing = true,
                "view_bobbing" | "bobView" if value == "false" => s.view_bobbing = false,
                "vsync" => s.vsync = value != "false",
                "show_fps" if value == "true" => s.show_fps = true,
                "show_fps" if value == "false" => s.show_fps = false,
                "graphics" if value == "classic" => s.enhanced_graphics = false,
                "graphics" if value == "enhanced" => s.enhanced_graphics = true,
                "particles" if value == "all" => s.particles = crate::particles::Setting::All,
                "particles" if value == "decreased" => s.particles = crate::particles::Setting::Decreased,
                "particles" if value == "minimal" => s.particles = crate::particles::Setting::Minimal,
                "fullscreen" => s.fullscreen = super::fullscreen::Mode::parse(value).unwrap_or(s.fullscreen),
                "check_updates" => s.check_updates = value != "false",
                "skip_update" => s.skip_update = crate::update::Version::parse(value),
                key => {
                    s.parse_display_controls(key, value);
                }
            }
        }
        s.keys.migrate(text);
        s.clamped()
    }

    /// The display, accessibility and control lines; false for other keys.
    fn parse_display_controls(&mut self, key: &str, value: &str) -> bool {
        let num = || value.parse::<f64>().ok().filter(|v| v.is_finite());
        let flag = |v: &mut bool| match value {
            "true" => *v = true,
            "false" => *v = false,
            _ => {}
        };
        match key {
            "guiScale" => self.gui_scale = value.parse().unwrap_or(self.gui_scale),
            "maxFps" => self.max_fps = value.parse().unwrap_or(self.max_fps),
            "gamma" => self.brightness = num().map_or(self.brightness, |v| v as f32),
            "fovEffectScale" => self.fov_effects = num().map_or(self.fov_effects, |v| v as f32),
            "screenEffectScale" => self.distortion = num().map_or(self.distortion, |v| v as f32),
            "damageTiltStrength" => self.damage_tilt = num().map_or(self.damage_tilt, |v| v as f32),
            "toggleCrouch" => flag(&mut self.toggle_sneak),
            "toggleSprint" => flag(&mut self.toggle_sprint),
            "invertXMouse" => flag(&mut self.invert_mouse_x),
            "invertYMouse" => flag(&mut self.invert_mouse_y),
            "mouseWheelSensitivity" => self.scroll_sensitivity = num().unwrap_or(self.scroll_sensitivity),
            "discrete_mouse_scroll" => flag(&mut self.discrete_scroll),
            "showSubtitles" => flag(&mut self.show_subtitles),
            "advancedItemTooltips" => flag(&mut self.advanced_tooltips),
            "textBackgroundOpacity" => {
                self.text_background_opacity = num().map_or(self.text_background_opacity, |v| v as f32)
            }
            "backgroundForChatOnly" => flag(&mut self.background_for_chat_only),
            "mipmapLevels" => self.mipmap_levels = value.parse().unwrap_or(self.mipmap_levels),
            // Java's `IntRange(0, 7)` codec rejects other values, keeping the default.
            "biomeBlendRadius" => {
                self.biome_blend = value.parse().ok().filter(|v| *v <= BIOME_BLEND.1).unwrap_or(self.biome_blend)
            }
            "menuBackgroundBlurriness" => self.menu_blur = value.parse().unwrap_or(self.menu_blur),
            "panoramaScrollSpeed" => self.panorama_speed = num().unwrap_or(self.panorama_speed),
            "notificationDisplayTime" => self.notification_time = num().unwrap_or(self.notification_time),
            "queueNotifications" => flag(&mut self.queue_notifications),
            // Java also reads a boolean here (true: Fancy, false: OFF).
            "renderClouds" => {
                self.clouds = voxelcraft::atmosphere::Clouds::parse(value).unwrap_or(self.clouds);
            }
            "cloudRange" => self.cloud_range = value.parse().unwrap_or(self.cloud_range),
            "hideLightningFlashes" => flag(&mut self.hide_lightning_flashes),
            "hideSplashTexts" => flag(&mut self.hide_splash_texts),
            "entityShadows" => flag(&mut self.entity_shadows),
            "toggleAttack" => flag(&mut self.toggle_attack),
            "toggleUse" => flag(&mut self.toggle_use),
            "autoJump" => flag(&mut self.auto_jump),
            "operatorItemsTab" => flag(&mut self.operator_items_tab),
            // `IntRange(0, 10)`: a value outside it keeps the option as it was.
            "sprintWindow" => {
                if let Some(ticks) = value.parse::<u8>().ok().filter(|&t| t <= SPRINT_WINDOW_MAX) {
                    self.sprint_window = ticks;
                }
            }
            "inactivityFpsLimit" => {
                self.inactivity_fps = InactivityFps::parse(value).unwrap_or(self.inactivity_fps);
            }
            "attackIndicator" => {
                if let Ok(id) = value.parse::<i32>() {
                    self.attack_indicator = AttackIndicator::from_id(id);
                }
            }
            "showAutosaveIndicator" => flag(&mut self.show_autosave_indicator),
            // v1.0 final F6.
            "entityDistanceScaling" => self.entity_distance = num().unwrap_or(self.entity_distance),
            "weatherOpacity" => self.weather_opacity = value.parse().unwrap_or(self.weather_opacity),
            "weatherRadius" => self.weather_radius = value.parse().unwrap_or(self.weather_radius),
            "improvedFog" => flag(&mut self.improved_fog),
            "edgeSmoothing" => flag(&mut self.edge_smoothing),
            key if crate::render::Effects::KEYS.contains(&key) => {
                self.effects.set(key, value);
            }
            "renderScale" => self.render_scale = value.parse().unwrap_or(self.render_scale),
            "sunShadows" => self.sun_shadows = crate::render::Quality::parse(value).unwrap_or(self.sun_shadows),
            "reflections" => self.reflections = crate::render::Quality::parse(value).unwrap_or(self.reflections),
            "directionalAudio" => flag(&mut self.directional_audio),
            "chatLinks" => flag(&mut self.chat_links),
            "chatLinksPrompt" => flag(&mut self.chat_links_prompt),
            "pauseOnLostFocus" => flag(&mut self.pause_on_lost_focus),
            "reducedDebugInfo" => flag(&mut self.reduced_debug_info),
            "debugGuiScale" => self.debug_gui_scale = value.parse().unwrap_or(self.debug_gui_scale),
            "autoSuggestions" => flag(&mut self.chat.suggestions),
            "saveChatDrafts" => flag(&mut self.chat.drafts),
            "darkMojangStudiosBackground" => flag(&mut self.monochrome_logo),
            "darknessEffectScale" => {
                self.darkness_effect_scale = num().map_or(self.darkness_effect_scale, |v| v as f32)
            }
            "soundCategory_voice" => self.voice_volume = num().map_or(self.voice_volume, |v| v as f32),
            // Java's keys for the other categories, as a Java file has them.
            key if let Some(source) = key
                .strip_prefix("soundCategory_")
                .and_then(|name| SoundSource::ALL.into_iter().find(|s| s.java_name() == name)) =>
            {
                if let Some(v) = num() {
                    self.set_sound_volume(source, v as f32);
                }
            }
            "chatVisibility" => {
                if let Ok(id) = value.parse::<i32>() {
                    self.chat.visibility = ChatVisibility::from_id(id);
                }
            }
            "chatColors" => flag(&mut self.chat.colors),
            "chatOpacity" => self.chat.opacity = num().map_or(self.chat.opacity, |v| v as f32),
            "chatScale" => self.chat.scale = num().map_or(self.chat.scale, |v| v as f32),
            "chatLineSpacing" => self.chat.line_spacing = num().map_or(self.chat.line_spacing, |v| v as f32),
            "chatDelay" => self.chat.delay = num().map_or(self.chat.delay, |v| v as f32),
            "chatWidth" => self.chat.width = num().map_or(self.chat.width, |v| v as f32),
            "chatHeightFocused" => self.chat.height_focused = num().map_or(self.chat.height_focused, |v| v as f32),
            "chatHeightUnfocused" => {
                self.chat.height_unfocused = num().map_or(self.chat.height_unfocused, |v| v as f32)
            }
            // v1.0 R17b: the device's name as it is (empty: the default).
            "soundDevice" => self.sound_device = SoundDevice::new(value),
            // v1.0 R17c: `HumanoidArm`'s serialized name (Java's file
            // writes it quoted); anything else keeps the default.
            "mainHand" => match value.trim_matches('"') {
                "left" => self.left_handed = true,
                "right" => self.left_handed = false,
                _ => {}
            },
            // v1.6 Track 4 (DEF-05): `Options.readListOfStrings`.
            "resourcePacks" => {
                self.resource_packs =
                    voxelcraft::resource_pack::PackList::new(&voxelcraft::resource_pack::repository::read_list(value))
            }
            "incompatibleResourcePacks" => {
                self.incompatible_resource_packs =
                    voxelcraft::resource_pack::PackList::new(&voxelcraft::resource_pack::repository::read_list(value))
            }
            // v1.8 Track 4 (DEF-05): `Options.languageCode`.
            "lang" => self.lang = voxelcraft::resource_pack::lang::Code::new(value.trim_matches('"')),
            // v1.0 R17b: Java's `modelPart_<id>` lines.
            key if let Some((bit, _, _)) = key.strip_prefix("modelPart_").and_then(|id| {
                voxelcraft::entity::player_model::ModelParts::JAVA.into_iter().find(|(_, name, _)| *name == id)
            }) =>
            {
                match value {
                    "true" => self.model_parts.set(bit, true),
                    "false" => self.model_parts.set(bit, false),
                    _ => {}
                }
            }
            _ => return self.keys.parse_line(key, value),
        }
        true
    }

    /// v1.5 Track 6 (DEF-04): the skin file and arm model (v1.6 Track 6:
    /// and each split-screen profile's); a name or model that isn't one
    /// keeps the default. The file name is read untrimmed (v1.6 Track 6):
    /// spaces at its ends are part of it. False for other keys.
    fn parse_skin(&mut self, key: &str, raw: &str) -> bool {
        use voxelcraft::entity::player_skin::ArmModel;
        let (name, seat) = match key.split_once('_') {
            Some((name, profile)) => match seat_skin_index(profile) {
                Some(i) => (name, Some(i)),
                None => return false,
            },
            None => (key, None),
        };
        let (skin, model) = match seat {
            Some(i) => (&mut self.seat_skins[i].0, &mut self.seat_skins[i].1),
            None => (&mut self.skin, &mut self.skin_model),
        };
        match name {
            "skin" => *skin = SkinFile::new(saved_file_name(raw)),
            "skinModel" => *model = ArmModel::from_id(raw.trim()).unwrap_or(*model),
            _ => return false,
        }
        true
    }

    fn serialize_display_controls(&self, out: &mut String) {
        out.push_str(&format!(
            "guiScale={}\nmaxFps={}\ngamma={}\nfovEffectScale={}\nscreenEffectScale={}\ndamageTiltStrength={}\ntoggleCrouch={}\ntoggleSprint={}\ninvertXMouse={}\ninvertYMouse={}\nmouseWheelSensitivity={:.4}\ndiscrete_mouse_scroll={}\nshowSubtitles={}\ntextBackgroundOpacity={}\nbackgroundForChatOnly={}\nmipmapLevels={}\nmenuBackgroundBlurriness={}\npanoramaScrollSpeed={}\nrenderClouds={}\ncloudRange={}\nhideLightningFlashes={}\nentityShadows={}\ntoggleAttack={}\ntoggleUse={}\nautoJump={}\nattackIndicator={}\nbobView={}\n",
            self.gui_scale,
            self.max_fps,
            self.brightness,
            self.fov_effects,
            self.distortion,
            self.damage_tilt,
            self.toggle_sneak,
            self.toggle_sprint,
            self.invert_mouse_x,
            self.invert_mouse_y,
            self.scroll_sensitivity,
            self.discrete_scroll,
            self.show_subtitles,
            self.text_background_opacity,
            self.background_for_chat_only,
            self.mipmap_levels,
            self.menu_blur,
            self.panorama_speed,
            self.clouds.saved(),
            self.cloud_range,
            self.hide_lightning_flashes,
            self.entity_shadows,
            self.toggle_attack,
            self.toggle_use,
            self.auto_jump,
            self.attack_indicator.id(),
            self.view_bobbing,
        ));
        out.push_str(&format!("inactivityFpsLimit={}\n", self.inactivity_fps.saved()));
        out.push_str(&format!("showAutosaveIndicator={}\n", self.show_autosave_indicator));
        out.push_str(&format!("sprintWindow={}\n", self.sprint_window));
        out.push_str(&format!("hideSplashTexts={}\n", self.hide_splash_texts));
        out.push_str(&format!("operatorItemsTab={}\n", self.operator_items_tab));
        out.push_str(&format!("biomeBlendRadius={}\n", self.biome_blend));
        // Java's `Codec.doubleRange` writes the double ("1.0").
        out.push_str(&format!("notificationDisplayTime={:?}\n", self.notification_time));
        out.push_str(&format!("queueNotifications={}\n", self.queue_notifications));
        out.push_str(&format!("advancedItemTooltips={}\n", self.advanced_tooltips));
        out.push_str(&format!("weatherOpacity={}\n", self.weather_opacity));
        out.push_str(&format!("improvedFog={}\n", self.improved_fog));
        out.push_str(&format!("edgeSmoothing={}\n", self.edge_smoothing));
        for key in crate::render::Effects::KEYS {
            out.push_str(&format!("{key}={}\n", self.effects.get(key).unwrap_or_default()));
        }
        out.push_str(&format!("renderScale={}\n", self.render_scale));
        out.push_str(&format!("sunShadows={}\nreflections={}\n", self.sun_shadows.name(), self.reflections.name()));
        // v1.10 Track 2: Java's keys, after the v1.9 options so older files
        // (which lack them) load the defaults.
        out.push_str(&format!(
            "directionalAudio={}\nchatLinks={}\nchatLinksPrompt={}\ndarkMojangStudiosBackground={}\n",
            self.directional_audio, self.chat_links, self.chat_links_prompt, self.monochrome_logo
        ));
        // v1.14 Track 9.
        out.push_str(&format!(
            "pauseOnLostFocus={}\nreducedDebugInfo={}\ndebugGuiScale={}\nautoSuggestions={}\nsaveChatDrafts={}\n",
            self.pause_on_lost_focus,
            self.reduced_debug_info,
            self.debug_gui_scale,
            self.chat.suggestions,
            self.chat.drafts
        ));
        let c = &self.chat;
        out.push_str(&format!(
            "entityDistanceScaling={}\nweatherRadius={}\ndarknessEffectScale={}\nsoundCategory_voice={:.2}\nchatVisibility={}\nchatColors={}\nchatOpacity={}\nchatScale={}\nchatLineSpacing={}\nchatDelay={}\nchatWidth={}\nchatHeightFocused={}\nchatHeightUnfocused={}\n",
            self.entity_distance,
            self.weather_radius,
            self.darkness_effect_scale,
            self.voice_volume,
            c.visibility.id(),
            c.colors,
            c.opacity,
            c.scale,
            c.line_spacing,
            c.delay,
            c.width,
            c.height_focused,
            c.height_unfocused,
        ));
        for (bit, id, _) in voxelcraft::entity::player_model::ModelParts::JAVA {
            out.push_str(&format!("modelPart_{id}={}\n", self.model_parts.shows(bit)));
        }
        out.push_str(&format!("soundDevice={}\n", self.sound_device.name()));
        out.push_str(&format!("mainHand={}\n", if self.left_handed { "left" } else { "right" }));
        out.push_str(&format!("skin={}\nskinModel={}\n", self.skin.name(), self.skin_model.id()));
        let list = |l: voxelcraft::resource_pack::PackList| voxelcraft::resource_pack::repository::write_list(&l.ids());
        out.push_str(&format!(
            "resourcePacks={}\nincompatibleResourcePacks={}\n",
            list(self.resource_packs),
            list(self.incompatible_resource_packs)
        ));
        out.push_str(&format!("lang={}\n", self.lang.as_str()));
        for (i, (skin, model)) in self.seat_skins.iter().enumerate() {
            if !skin.is_default() || *model != Default::default() {
                let profile = format!("Player{}", i + 2);
                out.push_str(&format!("skin_{profile}={}\nskinModel_{profile}={}\n", skin.name(), model.id()));
            }
        }
        self.keys.serialize(out);
    }

    pub fn serialize(&self) -> String {
        let volumes: String = SoundSource::ALL
            .into_iter()
            .filter(|&source| !matches!(source, SoundSource::Master | SoundSource::Music))
            .map(|source| format!("{}={:.2}\n", source.option_key(), self.sound_volume(source)))
            .collect();
        let mut out = format!(
            "render_distance={}\nsimulation_distance={}\nfov={}\nsensitivity={:.2}\nvolume={:.2}\nmusic_volume={:.2}\nvsync={}\ngraphics={}\nshow_fps={}\nview_bobbing={}\nparticles={}\nfullscreen={}\ncheck_updates={}\nskip_update={}\n{volumes}",
            self.render_distance,
            self.simulation_distance,
            self.fov,
            self.sensitivity,
            self.volume,
            self.music_volume,
            self.vsync,
            if self.enhanced_graphics { "enhanced" } else { "classic" },
            self.show_fps,
            self.view_bobbing,
            self.particles.name().to_ascii_lowercase(),
            self.fullscreen.name().to_ascii_lowercase(),
            self.check_updates,
            self.skip_update.map_or(String::new(), |v| v.to_string())
        );
        self.serialize_display_controls(&mut out);
        out
    }

    /// Every value pulled into its valid range.
    pub fn clamped(mut self) -> Self {
        self.render_distance = self.render_distance.clamp(RENDER_DISTANCE.0, RENDER_DISTANCE.1);
        let (lo, hi) = crate::world::activity::SIMULATION_DISTANCE_RANGE;
        self.simulation_distance = self.simulation_distance.clamp(lo, hi);
        self.fov = self.fov.round().clamp(FOV.0, FOV.1);
        self.sensitivity = self.sensitivity.clamp(SENSITIVITY.0, SENSITIVITY.1);
        for source in SoundSource::ALL {
            self.set_sound_volume(source, self.sound_volume(source).clamp(0.0, 1.0));
        }
        self.gui_scale = self.gui_scale.min(MAX_GUI_SCALE);
        self.debug_gui_scale = self.debug_gui_scale.clamp(-1, MAX_GUI_SCALE as i32);
        self.mipmap_levels = self.mipmap_levels.clamp(MIPMAP_LEVELS.0, MIPMAP_LEVELS.1);
        self.biome_blend = self.biome_blend.min(BIOME_BLEND.1);
        self.menu_blur = self.menu_blur.clamp(MENU_BLUR.0, MENU_BLUR.1);
        // Java stores the framerate in steps of ten.
        self.max_fps = (self.max_fps.clamp(MAX_FPS.0, MAX_FPS.1) + 5) / 10 * 10;
        for v in [
            &mut self.brightness,
            &mut self.fov_effects,
            &mut self.distortion,
            &mut self.damage_tilt,
            &mut self.text_background_opacity,
        ] {
            *v = v.clamp(0.0, 1.0);
        }
        self.panorama_speed = self.panorama_speed.clamp(0.0, 1.0);
        // `IntRange(5, 100)` over ten: tenths from 0.5 to 10.
        self.notification_time = (self.notification_time.clamp(0.5, 10.0) * 10.0).round() / 10.0;
        let (lo, hi) = SCROLL_STEPS;
        self.scroll_sensitivity = self.scroll_sensitivity.clamp(scroll_sensitivity(lo), scroll_sensitivity(hi));
        let (lo, hi) = voxelcraft::atmosphere::CLOUD_RANGE;
        self.cloud_range = self.cloud_range.clamp(lo, hi);
        // Entity Distance moves in quarters.
        let (lo, hi) = ENTITY_DISTANCE;
        self.entity_distance = (self.entity_distance.clamp(lo, hi) * 4.0).round() / 4.0;
        self.weather_radius = self.weather_radius.clamp(WEATHER_RADIUS.0, WEATHER_RADIUS.1);
        self.weather_opacity = self.weather_opacity.clamp(25, 100);
        // The nearest step.
        let step = RENDER_SCALE_STEP;
        self.render_scale = (self.render_scale.clamp(RENDER_SCALE.0, RENDER_SCALE.1) + step / 2) / step * step;
        self.darkness_effect_scale = self.darkness_effect_scale.clamp(0.0, 1.0);
        self.voice_volume = self.voice_volume.clamp(0.0, 1.0);
        self.chat = self.chat.clamped();
        self
    }

    /// The Max Framerate cap, or `None` for Unlimited.
    /// `Options.getBackgroundColor(defaultOpacity)`: the backing alpha of
    /// an overlay whose own opacity is `default`.
    pub fn background_opacity(&self, default: f32) -> f32 {
        if self.background_for_chat_only { default } else { self.text_background_opacity }
    }

    pub fn frame_cap(&self) -> Option<u32> {
        (self.max_fps < MAX_FPS.1).then_some(self.max_fps)
    }
}

/// Saves `settings` to `path`; a failure is logged and returned as the
/// line an error notice shows.
pub fn save_or_report(settings: &Settings, path: &Path) -> Result<(), String> {
    settings.save(path).map_err(|e| {
        log::error!("failed to save options to {}: {e}", path.display());
        format!("{}: {e}", path.display())
    })
}

/// The largest fixed GUI Scale kept in the file (Java's encodable maximum is
/// far larger; no display reaches this).
pub const MAX_GUI_SCALE: u32 = voxelcraft::capture::MAX_GUI_SCALE;

/// Java's `logMouse`: a Scroll Sensitivity slider step to its value.
pub fn scroll_sensitivity(step: i32) -> f64 {
    10f64.powf(step as f64 / 100.0)
}

/// Java's `unlogMouse`, rounded rather than floored so a saved step reads
/// back as itself.
pub fn scroll_step(value: f64) -> i32 {
    (value.log10() * 100.0).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The options file each desktop release wrote (beside its save
    /// fixture, `tests/fixtures/saves`) loads with
    /// its values, and saving it again changes nothing this build reads.
    #[test]
    fn every_release_options_file_loads_and_resaves_stably() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saves");
        let mut seen = 0;
        for entry in std::fs::read_dir(&root).unwrap() {
            let path = entry.unwrap().path().join("options.txt");
            if !path.exists() {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let s = Settings::parse(&text);
            // Each run used `--rd 2` and changed nothing else.
            assert_eq!((s.render_distance, s.simulation_distance, s.fov), (2, 10, 70.0), "{}", path.display());
            assert_eq!(s.show_fps, text.contains("show_fps=true"), "{}: a saved choice is kept", path.display());
            assert_eq!(Settings::parse(&s.serialize()), s, "{}", path.display());
            seen += 1;
        }
        assert!(seen >= 14, "{seen} options files");
    }

    /// v1.7 Track 4: Java's `hideSplashTexts`, off by default, written as
    /// a boolean and read back.
    #[test]
    fn hide_splash_texts_saves_and_loads_like_java() {
        assert!(!Settings::default().hide_splash_texts);
        assert!(!Settings::parse("render_distance=12\n").hide_splash_texts);
        let s = Settings { hide_splash_texts: true, ..Settings::default() };
        let text = s.serialize();
        assert!(text.contains("hideSplashTexts=true\n"), "{text}");
        assert_eq!(Settings::parse(&text), s);
        assert!(!Settings::parse("hideSplashTexts=false").hide_splash_texts);
    }

    #[test]
    fn cloud_and_sky_flash_options_save_load_and_default_like_java() {
        use voxelcraft::atmosphere::Clouds;
        // An options file from before v0.18 has none of them: Java's defaults.
        let old = Settings::parse("render_distance=12\nshowSubtitles=true\n");
        assert_eq!((old.clouds, old.cloud_range, old.hide_lightning_flashes), (Clouds::Fancy, 64, false));
        // A value saved by v0.18 (whose default was 128) stays the player's.
        assert_eq!(Settings::parse("cloudRange=128\n").cloud_range, 128);
        for clouds in Clouds::ALL {
            let s = Settings { clouds, cloud_range: 37, hide_lightning_flashes: true, ..Settings::default() };
            let text = s.serialize();
            assert!(text.contains(&format!("renderClouds={}\n", clouds.saved())), "{text}");
            assert_eq!(Settings::parse(&text), s);
        }
        // Java's legacy booleans, and the range's ends.
        assert_eq!(Settings::parse("renderClouds=false").clouds, Clouds::Off);
        assert_eq!(Settings::parse("renderClouds=true").clouds, Clouds::Fancy);
        assert_eq!(Settings::parse("renderClouds=fast").clouds, Clouds::Fast);
        assert_eq!(Settings::parse("renderClouds=junk").clouds, Clouds::Fancy);
        assert_eq!(Settings::parse("cloudRange=1").cloud_range, 2);
        assert_eq!(Settings::parse("cloudRange=500").cloud_range, 128);
        assert!(Settings::parse("hideLightningFlashes=true").hide_lightning_flashes);
    }

    /// v1.0 round 2 R1: Sprint Window under Java's `sprintWindow` key,
    /// 7 by default, 0 to 10, kept across a save; a value outside the range
    /// is ignored.
    #[test]
    fn sprint_window_uses_javas_key_range_and_default() {
        let d = Settings::default();
        assert_eq!(d.sprint_window, 7);
        assert!(d.serialize().contains("sprintWindow=7\n"));
        for ticks in [0, 3, 10] {
            let s = Settings { sprint_window: ticks, ..Settings::default() };
            assert_eq!(Settings::parse(&s.serialize()).sprint_window, ticks);
        }
        assert_eq!(Settings::parse("sprintWindow=11").sprint_window, 7);
        assert_eq!(Settings::parse("sprintWindow=-1").sprint_window, 7);
        assert_eq!(Settings::parse("sprintWindow=x").sprint_window, 7);
    }

    /// v1.0 Track 9: Java 26.3's control options under its `options.txt`
    /// keys and defaults (Hold, Hold, Auto-Jump off, Crosshair), kept across a
    /// save; an attack indicator id out of range wraps like Java's codec.
    /// v1.0 R17b: the sound Device under Java's `soundDevice`, empty for
    /// the system default; a name with `=` in it reads back whole.
    #[test]
    fn the_sound_device_uses_javas_key() {
        assert_eq!(Settings::default().sound_device.name(), "");
        assert_eq!(Settings::parse("fov=70").sound_device.name(), "");
        let s = Settings::parse("soundDevice=Speakers (Realtek(R) Audio)");
        assert_eq!(s.sound_device.name(), "Speakers (Realtek(R) Audio)");
        assert!(s.serialize().contains("soundDevice=Speakers (Realtek(R) Audio)\n"));
        assert_eq!(Settings::parse("soundDevice=a=b").sound_device.name(), "a=b");
        let long = "é".repeat(100);
        let cut = SoundDevice::new(&long);
        assert!(cut.name().len() <= SoundDevice::MAX && long.starts_with(cut.name()));
    }

    /// v1.0 R17b: Skin Customization's parts under Java's `modelPart_<id>`
    /// keys, all shown by default and in older files without them.
    #[test]
    fn skin_customization_uses_javas_model_part_keys() {
        use voxelcraft::entity::player_model::ModelParts;
        assert_eq!(Settings::default().model_parts, ModelParts::ALL);
        assert_eq!(Settings::parse("fov=70").model_parts, ModelParts::ALL);
        let s = Settings::parse("modelPart_hat=false\nmodelPart_left_sleeve=false\nmodelPart_jacket=maybe");
        assert!(!s.model_parts.shows(ModelParts::HAT) && !s.model_parts.shows(ModelParts::LEFT_SLEEVE));
        assert!(s.model_parts.shows(ModelParts::JACKET) && s.model_parts.shows(ModelParts::RIGHT_SLEEVE));
        let saved = s.serialize();
        assert!(saved.contains("modelPart_hat=false\n") && saved.contains("modelPart_cape=true\n"));
        assert_eq!(Settings::parse(&saved).model_parts, s.model_parts);
    }

    /// v1.0 R17c: Main Hand under Java's `mainHand`, Right by default and
    /// in older files without it; Java's quoted value reads too.
    #[test]
    fn main_hand_uses_javas_key() {
        assert!(!Settings::default().left_handed);
        assert!(!Settings::parse("fov=70").left_handed);
        assert!(Settings::parse("mainHand=left").left_handed);
        assert!(Settings::parse("mainHand=\"left\"").left_handed);
        assert!(!Settings::parse("mainHand=middle").left_handed);
        let s = Settings { left_handed: true, ..Settings::default() };
        let saved = s.serialize();
        assert!(saved.contains("mainHand=left\n"));
        assert!(Settings::parse(&saved).left_handed);
        assert!(Settings::default().serialize().contains("mainHand=right\n"));
    }

    /// v1.6 Track 4 (DEF-05): Java's `resourcePacks` and
    /// `incompatibleResourcePacks`, JSON lists of pack ids, empty by default
    /// and in older files; anything but a list reads as an empty one.
    #[test]
    fn resource_pack_lists_are_saved_and_old_files_load() {
        use voxelcraft::resource_pack::PackList;
        let d = Settings::default();
        assert!(d.resource_packs.is_empty() && d.incompatible_resource_packs.is_empty());
        assert!(d.serialize().contains("resourcePacks=[]\nincompatibleResourcePacks=[]\n"));
        let s = Settings::parse(
            r#"resourcePacks=["vanilla","file/Old Pack.zip"]
incompatibleResourcePacks=["file/Old Pack.zip"]"#,
        );
        assert_eq!(s.resource_packs.ids(), ["vanilla", "file/Old Pack.zip"]);
        assert_eq!(s.incompatible_resource_packs.ids(), ["file/Old Pack.zip"]);
        let saved = s.serialize();
        assert!(saved.contains(r#"resourcePacks=["vanilla","file/Old Pack.zip"]"#), "{saved}");
        assert_eq!(Settings::parse(&saved), s);
        assert_eq!(Settings::parse("resourcePacks=vanilla").resource_packs, PackList::default());
        assert!(Settings::parse("fov=70\n").resource_packs.is_empty());
    }

    /// v1.8 Track 4 (DEF-05): Java's `lang` option: `en_us` by default and
    /// in older files without it, saved as Java names it, and anything
    /// that couldn't name a language file read as `en_us`.
    #[test]
    fn the_language_saves_and_loads_like_java() {
        let d = Settings::default();
        assert_eq!(d.lang.as_str(), "en_us");
        assert!(d.serialize().contains("lang=en_us\n"));
        assert_eq!(Settings::parse("fov=70\n").lang.as_str(), "en_us");
        let s = Settings::parse("lang=xx_yy\n");
        assert_eq!(s.lang.as_str(), "xx_yy");
        let saved = s.serialize();
        assert!(saved.contains("lang=xx_yy\n"), "{saved}");
        assert_eq!(Settings::parse(&saved), s);
        for bad in ["lang=", "lang=../../level", "lang=a_code_longer_than_16", "lang=FR_FR"] {
            assert_eq!(Settings::parse(bad).lang.as_str(), "en_us", "{bad}");
        }
    }

    /// v1.5 Track 6 (DEF-04): the chosen skin and arm model under `skin`
    /// and `skinModel`: the default skin and classic arms by default and in
    /// older files without them; a name that isn't a plain `.png` file, or
    /// an unknown model, keeps the default.
    #[test]
    fn the_skin_and_arm_model_are_saved_and_old_files_load() {
        use voxelcraft::entity::player_skin::ArmModel;
        let d = Settings::default();
        assert!(d.skin.is_default() && d.skin_model == ArmModel::Classic);
        let old = Settings::parse("fov=70\nmainHand=left\nmodelPart_hat=false\n");
        assert!(old.skin.is_default() && old.skin_model == ArmModel::Classic && old.left_handed);
        let s = Settings::parse("skin=Alex Two.png\nskinModel=slim");
        assert_eq!((s.skin.name(), s.skin_model), ("Alex Two.png", ArmModel::Slim));
        let saved = s.serialize();
        assert!(saved.contains("skin=Alex Two.png\n") && saved.contains("skinModel=slim\n"), "{saved}");
        assert_eq!(Settings::parse(&saved), s);
        assert!(d.serialize().contains("skin=\nskinModel=wide\n"));
        for bad in ["skin=../../level.dat", "skin=notes.txt", "skin=a/b.png", "skin=.png"] {
            assert!(Settings::parse(bad).skin.is_default(), "{bad}");
        }
        assert_eq!(Settings::parse("skinModel=thin").skin_model, ArmModel::Classic);
        assert_eq!(Settings::parse("skinModel=default").skin_model, ArmModel::Classic);
    }

    /// v1.6 Track 6: a skin file name keeps the spaces at its ends (they
    /// are part of the file's name), quoted or not.
    #[test]
    fn a_skin_file_name_keeps_spaces_at_its_ends() {
        let s = Settings::parse("skin=  Steve 2.png\nfov=70");
        assert_eq!(s.skin.name(), "  Steve 2.png");
        assert_eq!(Settings::parse(&s.serialize()).skin.name(), "  Steve 2.png");
        assert_eq!(Settings::parse("skin=\" Alex.png\"").skin.name(), " Alex.png");
        assert_eq!(Settings::parse("skin=\"x\".png").skin.name(), "\"x\".png");
        assert!(Settings::parse("skin=   ").skin.is_default());
        assert!(Settings::parse("skin=a.png ").skin.is_default(), "not a .png name");
    }

    /// v1.6 Track 6: each split-screen profile's skin and arms, saved only
    /// when chosen; older files (and other builds' keys) load with the
    /// default skin for every profile.
    #[test]
    fn split_screen_profiles_have_their_own_skins() {
        use voxelcraft::entity::player_skin::ArmModel;
        let old = Settings::parse("skin=mine.png\nskinModel=slim\nfov=70\n");
        assert!(old.seat_skins.iter().all(|(s, m)| s.is_default() && *m == ArmModel::Classic));
        assert!(!Settings::default().serialize().contains("skin_Player"));
        let mut s = old;
        s.seat_skins[seat_skin_index("Player3").unwrap()] = (SkinFile::new("alex.png"), ArmModel::Slim);
        s.seat_skins[seat_skin_index("Player8").unwrap()].1 = ArmModel::Slim;
        let saved = s.serialize();
        assert!(saved.contains("skin_Player3=alex.png\nskinModel_Player3=slim\n"), "{saved}");
        assert!(saved.contains("skin_Player8=\nskinModel_Player8=slim\n"));
        assert!(!saved.contains("skin_Player2"));
        let back = Settings::parse(&saved);
        assert_eq!(back, s);
        assert_eq!(back.skin.name(), "mine.png", "the local player's is apart");
        assert_eq!(seat_skin_index("Player1"), None);
        assert_eq!(seat_skin_index("Player9"), None);
        assert_eq!(seat_skin_index("Alex"), None);
        assert!(Settings::parse("skin_Player9=a.png").seat_skins.iter().all(|(s, _)| s.is_default()));
    }

    #[test]
    fn reduce_fps_when_uses_javas_key_and_names() {
        assert_eq!(Settings::default().inactivity_fps, InactivityFps::Afk);
        assert!(Settings::default().serialize().contains("inactivityFpsLimit=afk\n"));
        for (text, value) in [
            ("minimized", InactivityFps::Minimized),
            ("\"minimized\"", InactivityFps::Minimized),
            ("afk", InactivityFps::Afk),
            ("sometimes", InactivityFps::Afk),
        ] {
            assert_eq!(Settings::parse(&format!("inactivityFpsLimit={text}")).inactivity_fps, value, "{text}");
        }
        assert_eq!(InactivityFps::Afk.next().next(), InactivityFps::Afk);
    }

    #[test]
    fn control_toggles_auto_jump_and_attack_indicator_use_javas_keys() {
        let d = Settings::default();
        assert_eq!((d.toggle_attack, d.toggle_use, d.auto_jump), (false, false, false));
        assert_eq!(d.attack_indicator, AttackIndicator::Crosshair);
        assert_eq!(Settings::parse("render_distance=8\n"), d, "files without the keys get the defaults");
        let text = d.serialize();
        for line in
            ["toggleAttack=false\n", "toggleUse=false\n", "autoJump=false\n", "attackIndicator=1\n", "bobView=true\n"]
        {
            assert!(text.contains(line), "{line:?} in {text}");
        }
        for indicator in AttackIndicator::ALL {
            let s =
                Settings { toggle_attack: true, toggle_use: true, auto_jump: true, attack_indicator: indicator, ..d };
            assert_eq!(Settings::parse(&s.serialize()), s);
        }
        assert_eq!(Settings::parse("attackIndicator=2").attack_indicator, AttackIndicator::Hotbar);
        assert_eq!(Settings::parse("attackIndicator=0").attack_indicator, AttackIndicator::Off);
        assert_eq!(Settings::parse("attackIndicator=4").attack_indicator, AttackIndicator::Crosshair, "wraps");
        assert_eq!(Settings::parse("attackIndicator=-1").attack_indicator, AttackIndicator::Hotbar, "wraps");
        assert_eq!(Settings::parse("attackIndicator=junk").attack_indicator, AttackIndicator::Crosshair);
        assert!(Settings::parse("autoJump=true").auto_jump);
        assert!(!Settings::parse("autoJump=maybe").auto_jump);
        // Java's `bobView` and the older `view_bobbing` both load.
        assert!(!Settings::parse("bobView=false").view_bobbing);
        assert!(d.show_autosave_indicator && text.contains("showAutosaveIndicator=true\n"));
        assert!(!Settings::parse("showAutosaveIndicator=false").show_autosave_indicator);
        assert!(!Settings::parse("view_bobbing=false").view_bobbing);
        assert_eq!(
            [AttackIndicator::Off, AttackIndicator::Crosshair, AttackIndicator::Hotbar].map(AttackIndicator::next),
            [AttackIndicator::Crosshair, AttackIndicator::Hotbar, AttackIndicator::Off]
        );
    }

    #[test]
    fn round_trips_and_clamps() {
        let s = Settings {
            render_distance: 12,
            simulation_distance: 7,
            fov: 90.0,
            sensitivity: 1.5,
            volume: 0.4,
            music_volume: 0.25,
            vsync: false,
            enhanced_graphics: false,
            show_fps: true,
            view_bobbing: false,
            particles: crate::particles::Setting::Decreased,
            fullscreen: super::super::fullscreen::Mode::Exclusive,
            check_updates: false,
            skip_update: Some(crate::update::Version(0, 11, 0)),
            record_volume: 0.1,
            weather_volume: 0.2,
            block_volume: 0.3,
            hostile_volume: 0.55,
            neutral_volume: 0.65,
            player_volume: 0.75,
            ambient_volume: 0.85,
            ui_volume: 0.0,
            ..Settings::default()
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
        let wild = Settings::parse("render_distance=99\nfov=5\nvolume=nan\nsensitivity=abc\njunk\nunknown=1\n");
        assert_eq!(wild, Settings { render_distance: 32, fov: 30.0, ..Settings::default() });
        assert_eq!(Settings::parse("music_volume=3").music_volume, 1.0);
        assert_eq!(Settings::parse("music_volume=-1").music_volume, 0.0);
        assert_eq!(Settings::parse("music_volume=nan").music_volume, 1.0);
        assert_eq!(Settings::parse(""), Settings::default());
        assert_eq!(Settings::parse("skip_update=junk").skip_update, None);
        assert!(Settings::parse("check_updates=junk").check_updates);
    }

    /// v0.18 Track 2: the FPS counter is off for a new options file only;
    /// a saved true or false loads unchanged and survives a save.
    #[test]
    fn fps_counter_defaults_off_only_without_a_saved_preference() {
        assert!(!Settings::default().show_fps);
        assert!(!Settings::parse("").show_fps, "no options file yet");
        assert!(!Settings::parse("fov=80\nvsync=true\n").show_fps, "a file without the line");
        for saved in [true, false] {
            let s = Settings::parse(&format!("render_distance=8\nshow_fps={saved}\n"));
            assert_eq!(s.show_fps, saved, "a saved {saved} is kept");
            assert_eq!(Settings::parse(&s.serialize()).show_fps, saved, "and saved again");
        }
        // A file written by v0.17, whose default was on, keeps the counter.
        let v017 = "render_distance=8\nsimulation_distance=10\nfov=70\nsensitivity=1.00\nvolume=1.00\nmusic_volume=1.00\nvsync=true\ngraphics=enhanced\nshow_fps=true\nview_bobbing=true\n";
        assert!(Settings::parse(v017).show_fps);
        assert!(Settings::default().serialize().contains("show_fps=false\n"));
    }

    /// v1.10 Track 2: Directional Audio, Web Links, Prompt on Links and
    /// Monochrome Logo under Java 26.4's keys and defaults; files from
    /// before v1.10 (without them) load the defaults, and junk keeps them.
    #[test]
    fn v1_10_options_save_under_javas_keys() {
        let d = Settings::default();
        assert_eq!(
            (d.directional_audio, d.chat_links, d.chat_links_prompt, d.monochrome_logo),
            (false, true, true, false)
        );
        let old = Settings::parse("improvedFog=false\nrenderDistance=8\n");
        assert_eq!(
            (old.directional_audio, old.chat_links, old.chat_links_prompt, old.monochrome_logo),
            (false, true, true, false),
            "an options file from v1.9"
        );
        let s = Settings {
            directional_audio: true,
            chat_links: false,
            chat_links_prompt: false,
            monochrome_logo: true,
            ..Settings::default()
        };
        let text = s.serialize();
        for line in [
            "directionalAudio=true\n",
            "chatLinks=false\n",
            "chatLinksPrompt=false\n",
            "darkMojangStudiosBackground=true\n",
        ] {
            assert!(text.contains(line), "{line:?} in {text}");
        }
        let back = Settings::parse(&text);
        assert_eq!(
            (back.directional_audio, back.chat_links, back.chat_links_prompt, back.monochrome_logo),
            (true, false, false, true)
        );
        let junk = Settings::parse("directionalAudio=maybe\nchatLinks=2\ndarkMojangStudiosBackground=\n");
        assert_eq!((junk.directional_audio, junk.chat_links, junk.monochrome_logo), (false, true, false));
    }

    #[test]
    fn enhanced_effects_default_and_round_trip_independently_of_the_preset() {
        use crate::render::Quality::*;
        for text in ["", "graphics=classic", "sunShadows=bad\nreflections=-1"] {
            let s = Settings::parse(text);
            assert_eq!((s.sun_shadows, s.reflections), (Medium, Medium));
            assert!(!s.edge_smoothing);
            assert_eq!(s.effects, crate::render::Effects::default());
            assert_eq!(s.weather_opacity, 100);
        }
        for level in [Off, Medium, High] {
            let effects = crate::render::Effects::all(level);
            let s = Settings { enhanced_graphics: false, effects, ..Settings::default() };
            assert_eq!(Settings::parse(&s.serialize()).effects, effects);
        }
        assert_eq!(Settings::parse("bloom=max\nwavingPlants=2").effects, crate::render::Effects::default());
        // A file from before round 2 keeps its eight and gets the defaults
        // of the rest.
        let old = Settings::parse("ambientOcclusion=off\nbloom=high\ndetailedSky=off\ncoloredLight=off");
        assert_eq!(
            old.effects,
            crate::render::Effects {
                ambient_occlusion: Off,
                bloom: High,
                sky: false,
                colored_light: false,
                ..Default::default()
            }
        );
        assert_eq!(old.render_scale, 100);
        for (saved, loaded) in [("70", 70), ("50", 50), ("52", 50), ("73", 75), ("20", 50), ("140", 100), ("x", 100)] {
            assert_eq!(Settings::parse(&format!("renderScale={saved}")).render_scale, loaded, "{saved}");
        }
        let s = Settings { render_scale: 85, ..Settings::default() };
        assert!(s.serialize().contains("renderScale=85\n"));
        assert_eq!(Settings::parse(&s.serialize()).render_scale, 85);
        assert_eq!(Settings::parse("weatherOpacity=0").weather_opacity, 25);
        assert_eq!(Settings::parse("weatherOpacity=110").weather_opacity, 100);
        for sun_shadows in [Off, Medium, High] {
            for reflections in [Off, Medium, High] {
                let s = Settings {
                    enhanced_graphics: false,
                    sun_shadows,
                    reflections,
                    edge_smoothing: true,
                    weather_opacity: 45,
                    ..Settings::default()
                };
                let loaded = Settings::parse(&s.serialize());
                assert_eq!((loaded.sun_shadows, loaded.reflections), (sun_shadows, reflections));
                assert_eq!(loaded.weather_opacity, 45);
                assert!(loaded.edge_smoothing);
                assert!(!loaded.enhanced_graphics);
            }
        }
    }

    /// v1.9 Track 8: Improved Fog under Java 26.4's key, on by default
    /// (Java's default and its Fancy and Fabulous presets), saved either way.
    #[test]
    fn improved_fog_saves_under_javas_key() {
        assert!(Settings::default().improved_fog);
        assert!(Settings::parse("").improved_fog, "files from before v1.9 get the default");
        for saved in [true, false] {
            let s = Settings { improved_fog: saved, ..Settings::default() };
            assert!(s.serialize().contains(&format!("improvedFog={saved}\n")));
            assert_eq!(Settings::parse(&s.serialize()).improved_fog, saved);
        }
        assert!(Settings::parse("improvedFog=junk").improved_fog, "junk keeps the default");
    }

    /// Menu Background Blur: Java's key, range 0 to 10 and default 5,
    /// kept across a save; out-of-range and junk values clamp or fall back.
    #[test]
    fn menu_blur_round_trips_with_javas_range() {
        assert_eq!(Settings::default().menu_blur, 5);
        assert_eq!(Settings::parse("").menu_blur, 5, "old files get the default");
        for v in 0..=10 {
            let s = Settings { menu_blur: v, ..Settings::default() };
            assert!(s.serialize().contains(&format!("menuBackgroundBlurriness={v}\n")));
            assert_eq!(Settings::parse(&s.serialize()).menu_blur, v);
        }
        assert_eq!(Settings::parse("menuBackgroundBlurriness=99").menu_blur, 10);
        assert_eq!(Settings::parse("menuBackgroundBlurriness=junk").menu_blur, 5);
        assert_eq!(Settings::parse("menuBackgroundBlurriness=-3").menu_blur, 5, "not a u32");
    }

    #[test]
    fn every_sound_category_persists_and_old_files_still_load() {
        // A file from before the categories existed: master and music only.
        let old = Settings::parse("volume=0.4\nmusic_volume=0.25\nfov=80\n");
        assert_eq!((old.volume, old.music_volume, old.fov), (0.4, 0.25, 80.0));
        for source in SoundSource::ALL.into_iter().skip(2) {
            assert_eq!(old.sound_volume(source), 1.0, "{source:?} defaults to full volume");
        }
        // Each category has its own key, and each one round-trips alone.
        let text = Settings::default().serialize();
        for source in SoundSource::ALL {
            assert!(
                text.contains(&format!("\n{}=1.00\n", source.option_key())) || text.starts_with(source.option_key())
            );
            let mut s = Settings::default();
            s.set_sound_volume(source, 0.37);
            let back = Settings::parse(&s.serialize());
            assert_eq!(back, s, "{source:?}");
            for other in SoundSource::ALL.into_iter().filter(|&o| o != source) {
                assert_eq!(back.sound_volume(other), 1.0, "{source:?} leaves {other:?} alone");
            }
        }
        // Wild values are pulled into range, one category at a time.
        let wild = Settings::parse("volume_ui=9\nvolume_block=-2\nvolume_weather=nan\nvolume_hostile=0.5\n");
        assert_eq!(wild.ui_volume, 1.0);
        assert_eq!(wild.block_volume, 0.0);
        assert_eq!(wild.weather_volume, 1.0);
        assert_eq!(wild.hostile_volume, 0.5);
        assert_eq!(Settings { ui_volume: 4.0, record_volume: -1.0, ..Settings::default() }.clamped().ui_volume, 1.0);
    }

    /// v0.18 Track 9: Closed Captions and the text background options keep
    /// Java's keys and defaults, survive a save, and old files get the defaults.
    #[test]
    fn subtitle_and_text_background_options_round_trip() {
        let d = Settings::default();
        assert!(!d.show_subtitles && d.background_for_chat_only);
        assert_eq!(d.text_background_opacity, 0.5);
        assert_eq!(d.background_opacity(0.8), 0.8, "Chat keeps the overlay's own backing");
        let s = Settings {
            show_subtitles: true,
            text_background_opacity: 0.25,
            background_for_chat_only: false,
            ..Settings::default()
        };
        let text = s.serialize();
        assert!(text.contains("\nshowSubtitles=true\n") && text.contains("\nbackgroundForChatOnly=false\n"));
        let back = Settings::parse(&text);
        assert_eq!(back, s);
        assert_eq!(back.background_opacity(0.8), 0.25, "Everywhere uses the opacity");
        assert!(!Settings::parse("fov=80\n").show_subtitles);
        assert_eq!(Settings::parse("textBackgroundOpacity=7\n").text_background_opacity, 1.0);
    }

    /// v0.18 Track 6: Entity Shadows keeps Java's key and default (on),
    /// survives a save, and files from before it existed get the default.
    #[test]
    fn entity_shadows_round_trip() {
        assert!(Settings::default().entity_shadows);
        let off = Settings { entity_shadows: false, ..Settings::default() };
        let text = off.serialize();
        assert!(text.contains(&format!("\n{}=false\n", voxelcraft::entity::shadow::OPTION_KEY)));
        assert_eq!(Settings::parse(&text), off);
        assert!(Settings::parse(&Settings::default().serialize()).entity_shadows);
        assert!(Settings::parse("fov=80\nshowSubtitles=true\n").entity_shadows, "an older file");
        assert!(Settings::parse("entityShadows=maybe\n").entity_shadows, "a bad value keeps the default");
    }

    /// v0.18 Track 7: Panorama Scroll Speed keeps Java's key, default and
    /// 0..1 range, survives a save, and old files get the default.
    #[test]
    fn notification_time_round_trips_with_javas_key_and_range() {
        assert!(!Settings::parse("notificationDisplayTime=2.0\n").queue_notifications);
        let original = Settings::parse("queueNotifications=true\n");
        assert!(original.queue_notifications);
        assert!(Settings::parse(&original.serialize()).queue_notifications);
        assert_eq!(Settings::default().notification_time, 1.0);
        let s = Settings { notification_time: 2.5, ..Settings::default() };
        let text = s.serialize();
        assert!(text.contains("notificationDisplayTime=2.5\n"), "{text}");
        assert_eq!(Settings::parse(&text).notification_time, 2.5);
        assert_eq!(Settings::parse("fov=80\n").notification_time, 1.0, "old files keep the default");
        assert_eq!(Settings::parse("notificationDisplayTime=40\n").notification_time, 10.0);
        assert_eq!(Settings::parse("notificationDisplayTime=0.1\n").notification_time, 0.5);
    }

    #[test]
    fn panorama_speed_round_trips_with_javas_key_and_default() {
        use voxelcraft::title::options::{PANORAMA_SPEED_DEFAULT, PANORAMA_SPEED_KEY};
        assert_eq!(Settings::default().panorama_speed, PANORAMA_SPEED_DEFAULT);
        assert_eq!(PANORAMA_SPEED_KEY, "panoramaScrollSpeed");
        let s = Settings { panorama_speed: 0.37, ..Settings::default() };
        let text = s.serialize();
        assert!(text.contains("\npanoramaScrollSpeed=0.37\n"), "{text}");
        assert_eq!(Settings::parse(&text), s);
        assert_eq!(Settings::parse("fov=80\n").panorama_speed, 1.0, "old files keep the default");
        assert_eq!(Settings::parse("panoramaScrollSpeed=4\n").panorama_speed, 1.0);
        assert_eq!(Settings::parse("panoramaScrollSpeed=-1\n").panorama_speed, 0.0);
        assert_eq!(Settings::parse("panoramaScrollSpeed=nan\n").panorama_speed, 1.0);
        assert_eq!(Settings::parse("panoramaScrollSpeed=0\n").panorama_speed, 0.0, "zero stops it");
    }

    #[test]
    fn effect_sliders_keep_their_exact_value_across_a_save() {
        // FOV Effects stores the slider position squared (0.25 -> 0.0625).
        let s = Settings {
            fov_effects: 0.0625,
            distortion: 0.3025,
            damage_tilt: 0.01,
            brightness: 0.37,
            ..Settings::default()
        };
        assert_eq!(Settings::parse(&s.serialize()), s);
    }

    /// v1.0 R17 (UX-05a): every option, each away from its default, is
    /// written to `options.txt` on disk, read back by a fresh load and
    /// comes back whole. The literal names every field, so a new option
    /// can't be added without joining this check.
    #[test]
    fn every_option_survives_a_save_and_reload() {
        use super::super::keys::{Action, Input};
        let mut keys = super::super::keys::Bindings::default();
        keys.set(Action::Jump, Input::Mouse(winit::event::MouseButton::Back));
        keys.set(Action::Drop, Input::Unbound);
        let s = Settings {
            render_distance: 12,
            simulation_distance: 6,
            fov: 95.0,
            sensitivity: 1.5,
            volume: 0.75,
            music_volume: 0.25,
            vsync: false,
            enhanced_graphics: false,
            show_fps: true,
            view_bobbing: false,
            particles: crate::particles::Setting::Minimal,
            fullscreen: super::super::fullscreen::Mode::Borderless,
            check_updates: false,
            skip_update: crate::update::Version::parse("1.2.0"),
            record_volume: 0.1,
            weather_volume: 0.2,
            block_volume: 0.3,
            hostile_volume: 0.4,
            neutral_volume: 0.5,
            player_volume: 0.6,
            ambient_volume: 0.7,
            ui_volume: 0.8,
            gui_scale: 2,
            max_fps: 90,
            brightness: 1.0,
            fov_effects: 0.25,
            distortion: 0.5,
            damage_tilt: 0.75,
            toggle_sneak: true,
            toggle_sprint: true,
            invert_mouse_x: true,
            invert_mouse_y: true,
            scroll_sensitivity: 0.5,
            discrete_scroll: true,
            show_subtitles: true,
            advanced_tooltips: true,
            text_background_opacity: 0.25,
            background_for_chat_only: false,
            biome_blend: 5,
            mipmap_levels: 2,
            menu_blur: 9,
            panorama_speed: 0.5,
            notification_time: 2.5,
            queue_notifications: false,
            clouds: voxelcraft::atmosphere::Clouds::Fast,
            cloud_range: 32,
            hide_lightning_flashes: true,
            hide_splash_texts: true,
            entity_shadows: false,
            toggle_attack: true,
            toggle_use: true,
            auto_jump: true,
            operator_items_tab: true,
            inactivity_fps: InactivityFps::Minimized,
            attack_indicator: AttackIndicator::Hotbar,
            show_autosave_indicator: false,
            entity_distance: 2.5,
            weather_radius: 5,
            improved_fog: false,
            sun_shadows: crate::render::Quality::High,
            reflections: crate::render::Quality::Off,
            edge_smoothing: true,
            effects: crate::render::Effects::all(crate::render::Quality::High),
            render_scale: 60,
            weather_opacity: 55,
            directional_audio: true,
            chat_links: false,
            chat_links_prompt: false,
            pause_on_lost_focus: false,
            reduced_debug_info: true,
            debug_gui_scale: 2,
            monochrome_logo: true,
            darkness_effect_scale: 0.5,
            voice_volume: 0.25,
            sprint_window: 3,
            chat: ChatOptions {
                visibility: ChatVisibility::System,
                colors: false,
                opacity: 0.5,
                scale: 0.75,
                line_spacing: 0.5,
                delay: 1.5,
                width: 0.5,
                height_focused: 0.25,
                height_unfocused: 0.75,
                suggestions: false,
                drafts: true,
            },
            model_parts: voxelcraft::entity::player_model::ModelParts(0b010_1010),
            sound_device: SoundDevice::new("USB Audio Device = Speakers"),
            left_handed: true,
            skin: SkinFile::new("My Skin.png"),
            skin_model: voxelcraft::entity::player_skin::ArmModel::Slim,
            resource_packs: voxelcraft::resource_pack::PackList::new(&["vanilla".into(), "file/a pack.zip".into()]),
            incompatible_resource_packs: voxelcraft::resource_pack::PackList::new(&["file/a pack.zip".into()]),
            lang: voxelcraft::resource_pack::lang::Code::new("xx_yy"),
            seat_skins: {
                let mut seats: [(SkinFile, voxelcraft::entity::player_skin::ArmModel); SEAT_SKINS] = Default::default();
                seats[0] = (SkinFile::new(" Alex 2.png"), voxelcraft::entity::player_skin::ArmModel::Slim);
                seats[6].0 = SkinFile::new("Steve.png");
                seats
            },
            keys,
        };
        let dir = std::env::temp_dir().join(format!("voxelcraft-options-reload-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("saves").join("options.txt");
        assert_eq!(save_or_report(&s, &path), Ok(()));
        let read = Settings::load(&path);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read, s);
        assert_ne!(read, Settings::default());
    }

    #[test]
    fn invalid_utf8_only_discards_the_damaged_option_even_after_resaving() {
        let dir = std::env::temp_dir().join(format!("voxelcraft-options-utf8-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("options.txt");
        // A damaged duplicate must not replace the intact device name.
        std::fs::write(
            &path,
            b"fov=95\r\nsoundDevice=Caf\xc3\xa9\r\nsoundDevice=Head\xffphones\r\nskin=  Alex.png\r\nvolume=0.25",
        )
        .unwrap();
        let settings = Settings::load(&path);
        settings.save(&path).unwrap();
        let reloaded = Settings::load(&path);
        let _ = std::fs::remove_dir_all(dir);
        assert_eq!(settings.fov, 95.0);
        assert_eq!(settings.sound_device.name(), "Café");
        assert_eq!(settings.skin.name(), "  Alex.png");
        assert_eq!(settings.volume, 0.25);
        assert_eq!(reloaded, settings);
    }

    /// v1.0 R17 (UX-05a): a file that can't be written is reported with
    /// its path, for the notice and the in-world message.
    #[test]
    fn an_unwritable_options_file_is_reported_with_its_path() {
        let dir = std::env::temp_dir().join(format!("voxelcraft-options-unwritable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // A folder where the file should be can't be written over.
        let path = dir.join("options.txt");
        std::fs::create_dir_all(&path).unwrap();
        let reason = save_or_report(&Settings::default(), &path).unwrap_err();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(reason.starts_with(&format!("{}: ", path.display())), "{reason}");
        assert!(super::super::options::save_failed_line(&reason).starts_with("Could not save options: "));
    }

    #[test]
    fn display_and_control_options_round_trip() {
        use super::super::keys::{Action, Input};
        let mut keys = super::super::keys::Bindings::default();
        keys.set(Action::Jump, Input::Mouse(winit::event::MouseButton::Back));
        keys.set(Action::Drop, Input::Unbound);
        let s = Settings {
            gui_scale: 3,
            max_fps: 60,
            brightness: 1.0,
            fov_effects: 0.25,
            distortion: 0.0,
            damage_tilt: 0.5,
            toggle_sneak: true,
            toggle_sprint: true,
            invert_mouse_x: true,
            invert_mouse_y: true,
            scroll_sensitivity: scroll_sensitivity(-37),
            discrete_scroll: true,
            keys,
            ..Settings::default()
        };
        let text = s.serialize();
        assert!(text.contains("key_key.jump=key.mouse.4\n") && text.contains("guiScale=3\n"));
        let read = Settings::parse(&text);
        assert_eq!(scroll_step(read.scroll_sensitivity), -37);
        assert_eq!(read, Settings { scroll_sensitivity: read.scroll_sensitivity, ..s });
        assert_eq!(read.frame_cap(), Some(60));
        assert_eq!(Settings::default().frame_cap(), Some(120), "Java's default is 120 fps");
        assert_eq!(Settings { max_fps: 260, ..s }.frame_cap(), None, "260 is Unlimited");
    }

    #[test]
    fn old_files_load_with_new_defaults_and_bad_values_are_clamped() {
        // A v0.10 options.txt: none of the new keys.
        let old = "render_distance=12\nsimulation_distance=8\nfov=90\nsensitivity=1.50\nvolume=0.40\nmusic_volume=0.25\nvsync=false\ngraphics=classic\nshow_fps=false\nview_bobbing=false\nparticles=decreased\nfullscreen=off\ncheck_updates=true\nskip_update=\n";
        let s = Settings::parse(old);
        assert_eq!((s.render_distance, s.fov, s.vsync, s.view_bobbing), (12, 90.0, false, false));
        let d = Settings::default();
        assert_eq!((s.gui_scale, s.max_fps, s.brightness, s.keys), (d.gui_scale, d.max_fps, d.brightness, d.keys));
        let wild = Settings::parse(
            "maxFps=5000\ngamma=7\nguiScale=-1\nfovEffectScale=nan\nmouseWheelSensitivity=1e9\ntoggleCrouch=maybe\nkey_key.forward=nonsense\n",
        );
        assert_eq!(wild.max_fps, 260);
        assert_eq!(wild.brightness, 1.0);
        assert_eq!(wild.gui_scale, 0);
        assert_eq!(wild.fov_effects, 1.0);
        assert_eq!(wild.scroll_sensitivity, 10.0);
        assert!(!wild.toggle_sneak);
        assert_eq!(wild.keys, d.keys);
        assert_eq!(Settings::parse("maxFps=33").max_fps, 30, "steps of ten");
    }

    /// v0.18 Track 3: Mipmap Levels has Java's key, range and default, and
    /// an options file from before it loads with the default.
    /// v1.2 Track 9: Biome Blend under Java's key, range and default
    /// (`Options.biomeBlendRadius`: `IntRange(0, 7)`, 2), saved and read
    /// back; a file from before it, or a value out of range, gives 2.
    #[test]
    fn biome_blend_matches_java_and_persists() {
        assert_eq!(Settings::default().biome_blend, 2);
        assert_eq!(BIOME_BLEND, (0, 7));
        let s = Settings { biome_blend: 7, ..Settings::default() };
        assert!(s.serialize().contains("biomeBlendRadius=7\n"));
        assert_eq!(Settings::parse(&s.serialize()).biome_blend, 7);
        assert_eq!(Settings::parse("biomeBlendRadius=0").biome_blend, 0);
        assert_eq!(Settings::parse("render_distance=12\n").biome_blend, 2, "older files get the default");
        assert_eq!(Settings::parse("biomeBlendRadius=8").biome_blend, 2);
        assert_eq!(Settings::parse("biomeBlendRadius=-1").biome_blend, 2);
    }

    #[test]
    fn mipmap_levels_match_java_and_persist() {
        let java: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/mipmap_levels.json")).unwrap();
        let m = &java["mipmapLevels"];
        assert_eq!(m["key"], "mipmapLevels");
        assert_eq!((m["min"].as_u64().unwrap() as u32, m["max"].as_u64().unwrap() as u32), MIPMAP_LEVELS);
        assert_eq!(Settings::default().mipmap_levels as u64, m["default"].as_u64().unwrap());
        let s = Settings { mipmap_levels: 2, ..Settings::default() };
        assert!(s.serialize().contains("mipmapLevels=2\n"));
        assert_eq!(Settings::parse(&s.serialize()), s);
        assert_eq!(Settings::parse("render_distance=12\n").mipmap_levels, 4, "older files get the default");
        assert_eq!(Settings::parse("mipmapLevels=9").mipmap_levels, 4);
        assert_eq!(Settings::parse("mipmapLevels=-1").mipmap_levels, 4);
        assert_eq!(Settings::parse("mipmapLevels=0").mipmap_levels, 0);
    }
}
