//! Video Settings: Java 26.3's three sections (Display, Quality &
//! Performance, Preferences) with the options VoxelCraft can honour, in
//! Java's order (Quality & Performance: `tests/fixtures/java/26.3/mipmap_levels.json`).
//! Options that would need renderer work VoxelCraft doesn't have are left
//! out: Smooth Lighting, Chunk Builder, the leaf, transparency and
//! filtering options. v1.2 Track 9 adds Biome Blend, first in Quality &
//! Performance as in Java. v0.18 Track 8 adds Clouds and Cloud Distance;
//! Entity Shadows (Track 6) switches the ground shadows; v1.0 final F6 adds
//! Entity Distance and Weather Effect Radius.

use super::{OptionsHost, change, close, frac, lerp};
use crate::app::gui::{OptionList, Rect, Screen, Size, Step, Widget, on_off};
use crate::app::settings::{
    BIOME_BLEND, ENTITY_DISTANCE, MAX_FPS, MIPMAP_LEVELS, RENDER_DISTANCE, RENDER_SCALE, RENDER_SCALE_STEP,
    WEATHER_RADIUS,
};
use crate::render::ui::Ui;
use crate::render::{Effects, Preset, Quality};
use crate::world::activity::SIMULATION_DISTANCE_RANGE;
use voxelcraft::atmosphere::CLOUD_RANGE;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Id {
    DisplayHeader,
    MaxFps,
    Vsync,
    InactivityFps,
    GuiScale,
    Fullscreen,
    Brightness,
    QualityHeader,
    Graphics,
    BiomeBlend,
    RenderDistance,
    SimulationDistance,
    Clouds,
    Particles,
    MipmapLevels,
    EntityShadows,
    EntityDistance,
    MenuBlur,
    CloudDistance,
    WeatherRadius,
    ImprovedFog,
    SunShadows,
    Reflections,
    EdgeSmoothing,
    WeatherOpacity,
    EffectsHeader,
    /// Off, Default and High for every effect but the camera's.
    EffectsPreset,
    /// One of [`Effects::KEYS`].
    Effect(&'static str),
    RenderScale,
    PreferencesHeader,
    AutosaveIndicator,
    AttackIndicator,
    Fps,
    Done,
}

fn range((lo, hi): (i32, i32)) -> (f32, f32) {
    (lo as f32, hi as f32)
}

fn range_u((lo, hi): (u32, u32)) -> (f32, f32) {
    (lo as f32, hi as f32)
}

/// Cloud Distance's slider range in Java chunks.
fn cloud_range() -> (f32, f32) {
    (CLOUD_RANGE.0 as f32, CLOUD_RANGE.1 as f32)
}

/// Java's Max Framerate label: "Unlimited" at the top.
pub(in crate::app) fn max_fps_label(fps: u32) -> String {
    if fps >= MAX_FPS.1 { "Max Framerate: Unlimited".into() } else { format!("Max Framerate: {fps} fps") }
}

/// Java's Brightness label: Moody, Default and Bright at 0, 50 and 100.
pub(in crate::app) fn brightness_label(v: f32) -> String {
    // Rounded: f32 makes 0.53 * 100 come out as 52.999996.
    match (v * 100.0).round() as i32 {
        0 => "Brightness: Moody".into(),
        50 => "Brightness: Default".into(),
        100 => "Brightness: Bright".into(),
        v => format!("Brightness: {v}"),
    }
}

/// Java's Mipmap Levels label: OFF at 0, otherwise the number.
pub(in crate::app) fn mipmap_label(levels: u32) -> String {
    if levels == 0 { "Mipmap Levels: OFF".into() } else { format!("Mipmap Levels: {levels}") }
}

/// v1.2 Track 9: Java's Biome Blend label (`options.biomeBlendRadius.N`,
/// N = 2r + 1).
pub(in crate::app) fn biome_blend_label(radius: u8) -> String {
    let value = match radius {
        0 => "OFF (Fastest)",
        1 => "3x3 (Fast)",
        2 => "5x5 (Normal)",
        3 => "7x7 (High)",
        4 => "9x9 (Very High)",
        5 => "11x11 (Extreme)",
        6 => "13x13 (Showoff)",
        _ => "15x15 (Maximum)",
    };
    format!("Biome Blend: {value}")
}

/// GUI Scale's top value for this window (Auto picks it).
pub(in crate::app) fn max_gui_scale<H: OptionsHost>(host: &H) -> u32 {
    host.window_size().map_or(4, |(w, h)| Ui::max_gui_scale(w as f32, h as f32))
}

/// Java's GUI Scale cycle: Auto, 1, 2 ... the largest that fits, Auto.
pub(in crate::app) fn next_gui_scale(scale: u32, max: u32) -> u32 {
    if scale >= max { 0 } else { scale + 1 }
}

/// Java 26.4's `options.improvedFog.tooltip`.
pub(in crate::app) const IMPROVED_FOG_TOOLTIP: &str = "Blends the sky background with render distance-based fog to make the boundary between the terrain and the sky less visible. When disabled, the fog is a solid color.\nIf Improved Transparency is also enabled, the clouds will be blended with the fog as well.";

/// The menu's name and tooltip for one of [`Effects::KEYS`].
fn effect_text(key: &str) -> (&'static str, &'static str) {
    match key {
        "ambientOcclusion" => ("Ambient Occlusion", "Darken corners and the ground under nearby objects."),
        "bloom" => ("Bloom", "Let lava, lamps and the sun glow past their edges."),
        "lightShafts" => ("Light Shafts", "Show sunlight and moonlight in the air between shadows. Needs Sun Shadows."),
        "waterDetail" => ("Water Detail", "Bend the view through water. Add waves, foam and light on the bed."),
        "surfaceDetail" => ("Surface Detail", "Add relief and shine to built-in blocks. Rain wets the ground."),
        "detailedSky" => ("Detailed Sky", "Colour the sky by the sun's height. Shade the clouds."),
        "wavingPlants" => ("Waving Plants", "Move leaves, grass and crops in the wind."),
        "coloredLight" => ("Colored Light", "Tint block light with the colour of the block that gives it."),
        "screenReflections" => ("Screen Reflections", "Reflect the world in polished blocks and wet ground."),
        "volumetricClouds" => ("Volumetric Clouds", "Draw clouds with depth that the sun lights through."),
        "volumetricFog" => ("Volumetric Fog", "Let the sun and lamps light up fog and haze in the air."),
        "dynamicLights" => ("Dynamic Lights", "Let carried, dropped and burning things light their surroundings."),
        "particleDetail" => ("Particle Detail", "Make flames and sparks glow and smoke soft, lit by what is near."),
        "contactShadows" => ("Contact Shadows", "Add small sharp shadows where things meet surfaces."),
        "coloredShadows" => {
            ("Colored Shadows", "Tint sunlight that passes through stained glass and other clear blocks.")
        }
        "heatHaze" => ("Heat Haze", "Ripple the air over lava and fire, and the view under water."),
        "eyeAdaptation" => ("Eye Adaptation", "Let the view adjust slowly between bright and dark places."),
        "temporalSmoothing" => ("Temporal Smoothing", "Smooth edges and shimmer over several frames."),
        "motionBlur" => ("Motion Blur", "Blur the world when the camera turns or moves fast."),
        "depthOfField" => ("Depth of Field", "Blur what is far nearer or farther than where you look."),
        "lensFlare" => ("Lens Flare", "Show glare and rings when looking toward the sun."),
        "colorGrading" => ("Color Grading", "Give the picture a film's tone and colour balance."),
        _ => ("", ""),
    }
}

/// Why an Enhanced control can't be used on this device.
const UNSUPPORTED: &str = "This graphics device cannot draw the Enhanced effects. Your saved choice is unchanged.";

/// The preset button over the effects: the preset the choices match, or Custom.
fn effects_preset<H: OptionsHost>(host: &H) -> Widget<Id> {
    let s = host.settings();
    let z = [0.0; 4];
    if !host.effects_supported() {
        return Widget::button(Id::EffectsPreset, z, "Effects: Unavailable").enabled(false).tooltip(UNSUPPORTED);
    }
    let value = s.effects.preset().map_or("Custom", Preset::caption);
    Widget::button(Id::EffectsPreset, z, format!("Effects: {value}")).enabled(s.enhanced_graphics).tooltip(
        "Set every effect at once: OFF, Default or High. Motion Blur, Depth of Field, Lens Flare and Color Grading keep your choice. Requires Enhanced graphics.",
    )
}

/// Render Scale's slider: the share of the window an Enhanced world is drawn at.
fn render_scale<H: OptionsHost>(host: &H) -> Widget<Id> {
    let s = host.settings();
    let z = [0.0; 4];
    let (lo, hi) = (f32::from(RENDER_SCALE.0), f32::from(RENDER_SCALE.1));
    let steps = u32::from((RENDER_SCALE.1 - RENDER_SCALE.0) / RENDER_SCALE_STEP);
    if !host.effects_supported() {
        return Widget::slider(Id::RenderScale, z, "Render Scale: Unavailable", 1.0, steps)
            .enabled(false)
            .tooltip(UNSUPPORTED);
    }
    let label = format!("Render Scale: {}%", s.render_scale);
    Widget::slider(Id::RenderScale, z, label, frac(f32::from(s.render_scale), (lo, hi)), steps)
        .enabled(s.enhanced_graphics)
        .tooltip(
            "Draw the world at fewer pixels and scale it up to the window. Lower is faster. Menus stay sharp. Requires Enhanced graphics.",
        )
}

/// One effect's button: its saved level, or why it can't be used.
fn effect<H: OptionsHost>(host: &H, key: &'static str) -> Widget<Id> {
    let s = host.settings();
    let (name, tooltip) = effect_text(key);
    let z = [0.0; 4];
    if !host.effects_supported() {
        return Widget::button(Id::Effect(key), z, format!("{name}: Unavailable")).enabled(false).tooltip(UNSUPPORTED);
    }
    let value = match s.effects.get(key) {
        Some("medium") => "Medium",
        Some("high") => "High",
        Some("on") => "ON",
        _ => "OFF",
    };
    Widget::button(Id::Effect(key), z, format!("{name}: {value}"))
        .enabled(s.enhanced_graphics)
        .tooltip(format!("{tooltip} Requires Enhanced graphics."))
}

/// Off, Medium, High for a level and Off, On for a switch.
fn next_effect(effects: &mut Effects, key: &str) {
    let now = effects.get(key).unwrap_or_default();
    let switch = if now == "on" { "off" } else { "on" };
    let level = Quality::parse(now).unwrap_or_default().next().name();
    if !effects.set(key, switch) || effects.get(key) == Some(now) {
        effects.set(key, level);
    }
}

pub(in crate::app) struct VideoSettings;

impl<H: OptionsHost> Screen<H> for VideoSettings {
    type Id = Id;

    fn title(&self, _: &H) -> String {
        "Video Settings".into()
    }

    fn list(&self, _: &H, size: Size) -> Option<Rect> {
        Some(OptionList::<Id>::rect(size))
    }

    fn widgets(&self, host: &H, size: Size) -> Vec<Widget<Id>> {
        let s = host.settings();
        let z = [0.0; 4];
        let (rd, sd) = (range(RENDER_DISTANCE), range(SIMULATION_DISTANCE_RANGE));
        let fps_steps = (MAX_FPS.1 - MAX_FPS.0) / 10;
        let gui_scale = match s.gui_scale.min(max_gui_scale(host)) {
            0 => "GUI Scale: Auto".to_string(),
            n => format!("GUI Scale: {n}"),
        };
        let mut list = OptionList::new(size);
        list.heading(Id::DisplayHeader, "Display");
        list.pairs(vec![
            Widget::slider(
                Id::MaxFps,
                z,
                max_fps_label(s.max_fps),
                (s.max_fps - MAX_FPS.0) as f32 / (MAX_FPS.1 - MAX_FPS.0) as f32,
                fps_steps,
            ),
            Widget::button(Id::Vsync, z, format!("VSync: {}", on_off(s.vsync))),
            Widget::button(Id::InactivityFps, z, format!("Reduce FPS When: {}", s.inactivity_fps.caption()))
                .tooltip(s.inactivity_fps.tooltip()),
            Widget::button(Id::GuiScale, z, gui_scale),
            Widget::button(Id::Fullscreen, z, format!("Fullscreen: {}", s.fullscreen.name())),
            Widget::slider(Id::Brightness, z, brightness_label(s.brightness), s.brightness, 100),
        ]);
        list.heading(Id::QualityHeader, "Quality & Performance");
        let custom = s.enhanced_graphics != s.improved_fog
            || (s.enhanced_graphics
                && (s.sun_shadows != crate::render::Quality::Medium
                    || s.reflections != crate::render::Quality::Medium
                    || s.edge_smoothing
                    || s.effects != Effects::default()));
        let preset = if s.enhanced_graphics { "Enhanced" } else { "Classic" };
        let change = if s.enhanced_graphics {
            "Switch to Classic and turn Improved Fog off. Your choices for the Enhanced effects are saved."
        } else {
            "Switch to Enhanced and turn Improved Fog on. Restore your saved shadows, reflections and effects."
        };
        list.wide(
            Widget::button(Id::Graphics, z, format!("Graphics: {preset}{}", if custom { " (Custom)" } else { "" }))
                .tooltip(change),
        );
        list.pairs(vec![
            // v1.2 Track 9: first in Java's Quality & Performance list.
            Widget::slider(
                Id::BiomeBlend,
                z,
                biome_blend_label(s.biome_blend),
                frac(f32::from(s.biome_blend), (f32::from(BIOME_BLEND.0), f32::from(BIOME_BLEND.1))),
                u32::from(BIOME_BLEND.1 - BIOME_BLEND.0),
            ),
            // Stored in 32-block chunks; labelled in Java's 16-block chunks
            // so a distance reads as it does in Java.
            Widget::slider(
                Id::RenderDistance,
                z,
                format!("Render Distance: {} Chunks", s.render_distance * 2),
                frac(s.render_distance as f32, rd),
                (rd.1 - rd.0) as u32,
            ),
            Widget::slider(
                Id::SimulationDistance,
                z,
                format!("Simulation Distance: {} Chunks", s.simulation_distance),
                frac(s.simulation_distance as f32, sd),
                (sd.1 - sd.0) as u32,
            ),
            // Java's Quality order: Clouds before Particles.
            Widget::button(Id::Clouds, z, format!("Clouds: {}", s.clouds.caption())),
            Widget::button(Id::Particles, z, format!("Particles: {}", s.particles.name())),
            Widget::slider(
                Id::MipmapLevels,
                z,
                mipmap_label(s.mipmap_levels),
                frac(s.mipmap_levels as f32, range_u(MIPMAP_LEVELS)),
                MIPMAP_LEVELS.1 - MIPMAP_LEVELS.0,
            ),
            // v0.18 Track 6: after Particles and Mipmap Levels in Java's order.
            Widget::button(
                Id::EntityShadows,
                z,
                format!("{}: {}", crate::entity::shadow::OPTION_LABEL, on_off(s.entity_shadows)),
            ),
            // v1.0 final F6: `percentValueLabel`, in quarters.
            Widget::slider(
                Id::EntityDistance,
                z,
                format!("Entity Distance: {}%", (s.entity_distance * 100.0).round() as i32),
                frac(s.entity_distance as f32, (ENTITY_DISTANCE.0 as f32, ENTITY_DISTANCE.1 as f32)),
                18,
            ),
            // v0.18 Track 2: Java lists it after Entity Distance.
            super::menu_blur_slider(Id::MenuBlur, s.menu_blur),
            // Java's Quality order: Clouds before Particles; Cloud Distance
            // after Menu Background Blur.
            Widget::slider(
                Id::CloudDistance,
                z,
                format!("Cloud Distance: {} Chunks", s.cloud_range),
                frac(s.cloud_range as f32, cloud_range()),
                CLOUD_RANGE.1 - CLOUD_RANGE.0,
            ),
            // v1.0 final F6: last in Java's Quality list.
            Widget::slider(
                Id::WeatherRadius,
                z,
                format!("Weather Effect Radius: {} Blocks", s.weather_radius),
                frac(s.weather_radius as f32, range_u(WEATHER_RADIUS)),
                WEATHER_RADIUS.1 - WEATHER_RADIUS.0,
            )
            .tooltip("Radius of the area where rain and snow effects are visible. Very low performance impact."),
            // v1.9 Track 8: Java 26.4 lists Improved Fog after Weather
            // Effect Radius, Texture Filtering and Anisotropy (the last two
            // VoxelCraft doesn't have) and before Improved Transparency
            // (which it doesn't have either). Its tooltip names Improved
            // Transparency's cloud blend, which VoxelCraft can't offer.
            Widget::button(Id::ImprovedFog, z, format!("Improved Fog: {}", on_off(s.improved_fog)))
                .tooltip(IMPROVED_FOG_TOOLTIP),
            if host.sun_supported() {
                Widget::button(Id::SunShadows, z, format!("Sun Shadows: {}", s.sun_shadows.caption()))
                    .enabled(s.enhanced_graphics)
                    .tooltip(
                        "Cast shadows from the sun and moon across the land. High reaches farther with softer edges. Requires Enhanced graphics.",
                    )
            } else {
                Widget::button(Id::SunShadows, z, "Sun Shadows: Unavailable")
                    .enabled(false)
                    .tooltip("This graphics device cannot compare shadow depths. Your saved level is unchanged.")
            },
            Widget::button(Id::Reflections, z, format!("Reflections: {}", s.reflections.caption()))
                .enabled(s.enhanced_graphics)
                .tooltip("Reflect nearby terrain in water. High draws more detail. Requires Enhanced graphics."),
            Widget::slider(
                Id::WeatherOpacity,
                z,
                format!("Rain and Snow: {}%", s.weather_opacity),
                frac(f32::from(s.weather_opacity), (25.0, 100.0)),
                75,
            )
            .tooltip("Reduce the opacity of falling rain and snow. Fog, sound and gameplay stay the same."),
            Widget::button(Id::EdgeSmoothing, z, format!("Edge Smoothing: {}", on_off(s.edge_smoothing)))
                .enabled(s.enhanced_graphics)
                .tooltip("Smooth diagonal edges in the world. Hands and menus stay sharp. Requires Enhanced graphics."),
        ]);
        list.heading(Id::EffectsHeader, "Enhanced Effects");
        list.wide(effects_preset(host));
        let mut effects: Vec<_> = Effects::KEYS.map(|key| effect(host, key)).into();
        effects.push(render_scale(host));
        list.pairs(effects);
        list.heading(Id::PreferencesHeader, "Preferences");
        // v1.0 Track 9: Java's Preferences list the autosave indicator,
        // the vignette, which VoxelCraft doesn't have, and the attack
        // indicator; the FPS counter is VoxelCraft's own.
        list.pairs(vec![
            Widget::button(
                Id::AutosaveIndicator,
                z,
                format!("Autosave Indicator: {}", on_off(s.show_autosave_indicator)),
            ),
            Widget::button(Id::AttackIndicator, z, format!("Attack Indicator: {}", s.attack_indicator.caption())),
            Widget::button(Id::Fps, z, format!("FPS Counter: {}", on_off(s.show_fps)))
                .tooltip("A compact frame rate at the top left. F3 shows the full debug screen."),
        ]);
        list.done(Widget::button(Id::Done, z, "Done"), size)
    }

    fn activate(&mut self, host: &mut H, id: Id) -> Step<H> {
        match id {
            // Java 26.4's presets set Improved Fog: off on Fast, on on Fancy
            // and Fabulous. Classic and Enhanced stand in for them.
            Id::Graphics => change(host, |s| {
                s.enhanced_graphics = !s.enhanced_graphics;
                s.improved_fog = s.enhanced_graphics;
            }),
            Id::ImprovedFog => change(host, |s| s.improved_fog = !s.improved_fog),
            Id::SunShadows if host.sun_supported() && host.settings().enhanced_graphics => {
                change(host, |s| s.sun_shadows = s.sun_shadows.next())
            }
            Id::EdgeSmoothing if host.settings().enhanced_graphics => {
                change(host, |s| s.edge_smoothing = !s.edge_smoothing)
            }
            Id::Effect(key) if host.settings().enhanced_graphics && host.effects_supported() => {
                change(host, |s| next_effect(&mut s.effects, key))
            }
            // From Custom, Default.
            Id::EffectsPreset if host.settings().enhanced_graphics && host.effects_supported() => change(host, |s| {
                s.effects = s.effects.with_preset(s.effects.preset().map_or(Preset::Default, Preset::next))
            }),
            Id::Reflections if host.settings().enhanced_graphics => {
                change(host, |s| s.reflections = s.reflections.next())
            }
            Id::Vsync => change(host, |s| s.vsync = !s.vsync),
            Id::InactivityFps => change(host, |s| s.inactivity_fps = s.inactivity_fps.next()),
            Id::GuiScale => {
                let max = max_gui_scale(host);
                change(host, |s| s.gui_scale = next_gui_scale(s.gui_scale.min(max), max));
            }
            Id::Fullscreen => {
                change(host, |s| s.fullscreen = s.fullscreen.next());
                host.apply_fullscreen();
            }
            Id::Particles => change(host, |s| s.particles = s.particles.next()),
            Id::Clouds => change(host, |s| s.clouds = s.clouds.next()),
            Id::EntityShadows => change(host, |s| s.entity_shadows = !s.entity_shadows),
            Id::AutosaveIndicator => change(host, |s| s.show_autosave_indicator = !s.show_autosave_indicator),
            Id::Fps => change(host, |s| s.show_fps = !s.show_fps),
            Id::AttackIndicator => change(host, |s| s.attack_indicator = s.attack_indicator.next()),
            Id::Done => return close(host),
            _ => {}
        }
        Step::Stay
    }

    fn slide(&mut self, host: &mut H, id: Id, t: f32) {
        match id {
            Id::RenderDistance => change(host, |s| s.render_distance = lerp(range(RENDER_DISTANCE), t).round() as i32),
            Id::SimulationDistance => {
                change(host, |s| s.simulation_distance = lerp(range(SIMULATION_DISTANCE_RANGE), t).round() as i32)
            }
            Id::MaxFps => {
                let steps = ((MAX_FPS.1 - MAX_FPS.0) / 10) as f32;
                change(host, |s| s.max_fps = MAX_FPS.0 + (t * steps).round() as u32 * 10);
            }
            Id::Brightness => change(host, |s| s.brightness = (t * 100.0).round() / 100.0),
            Id::MipmapLevels => change(host, |s| s.mipmap_levels = lerp(range_u(MIPMAP_LEVELS), t).round() as u32),
            Id::BiomeBlend => {
                let range = (f32::from(BIOME_BLEND.0), f32::from(BIOME_BLEND.1));
                change(host, |s| s.biome_blend = lerp(range, t).round() as u8)
            }
            Id::MenuBlur => change(host, |s| s.menu_blur = super::menu_blur_at(t)),
            Id::CloudDistance => change(host, |s| s.cloud_range = lerp(cloud_range(), t).round() as u32),
            Id::EntityDistance => {
                let (lo, hi) = (ENTITY_DISTANCE.0 as f32, ENTITY_DISTANCE.1 as f32);
                change(host, |s| s.entity_distance = f64::from((lerp((lo, hi), t) * 4.0).round()) / 4.0)
            }
            Id::WeatherOpacity => change(host, |s| s.weather_opacity = lerp((25.0, 100.0), t).round() as u8),
            Id::RenderScale if host.settings().enhanced_graphics && host.effects_supported() => {
                let steps = f32::from((RENDER_SCALE.1 - RENDER_SCALE.0) / RENDER_SCALE_STEP);
                change(host, |s| s.render_scale = RENDER_SCALE.0 + (t * steps).round() as u8 * RENDER_SCALE_STEP)
            }
            Id::WeatherRadius => change(host, |s| s.weather_radius = lerp(range_u(WEATHER_RADIUS), t).round() as u32),
            _ => {}
        }
    }

    fn back(&mut self, host: &mut H) -> Step<H> {
        close(host)
    }
}
