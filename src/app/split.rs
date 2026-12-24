//! Split-screen: extra first-person views of other players in the same
//! window, each with its own HUD. The host always keeps the top (or left)
//! view, so mouse coordinates for its menus need no offset.

use std::time::Instant;

use glam::DVec3;

use super::Game;
use super::agents::Bot;
use super::guest_travel::Place;
use crate::entity::model::flying::line::{self, Lens};
use crate::render::ui::{Ui, UiVertex, WHITE};
use crate::render::{Frame, FrameParams, Viewport};
use crate::world::terrain::Dimension;
use voxelcraft::session::PlayerSession;

#[cfg(test)]
mod level_tests;
mod streaming;

/// Fog blends the plain biome quarts itself. Fuzzy gameplay sampling
/// here would introduce a second blend and shift borders with height.
fn fog_biome(world: &crate::world::World, p: glam::IVec3) -> &'static str {
    world
        .biome_edits
        .get(p)
        .or_else(|| world.generator.nether_biome(p.x, p.z).map(|b| b.name()))
        .unwrap_or_else(|| world.generated_biome_name(p))
}

/// Most views in one window, like Bedrock's four-player split-screen.
pub(super) const MAX_VIEWS: usize = 4;

#[derive(Default)]
pub(super) struct Split {
    /// Agent profiles shown in the extra views, in order.
    pub follow: Vec<String>,
    /// Two views sit left/right instead of top/bottom.
    pub side_by_side: bool,
    /// Screenshot-only destination of the virtual controller player.
    pub capture_dimension: Option<Dimension>,
    /// v1.5 Track 5: each view's own toasts, by player.
    pub toasts: std::collections::BTreeMap<String, super::toasts::Toasts>,
    /// v1.6 Track 6: each view's custom boss bars' easing, by player.
    pub boss_bar_lerps: std::cell::RefCell<std::collections::BTreeMap<String, voxelcraft::bossbar::Lerping>>,
    /// Followers submit their lines one view at a time. Keep the allocation
    /// for a large structure preview across views and frames.
    pub(super) markers: crate::render::debug_lines::Lines,
}

/// EndFlashState belongs to the level, including a sound pending when
/// travelling between two different levels with an End sky.
#[derive(Default)]
pub(super) struct LevelFlash {
    level: Option<Dimension>,
    state: voxelcraft::atmosphere::EndFlash,
    delay: u8,
}

impl LevelFlash {
    fn tick(&mut self, level: Dimension, end: i64, day: i64, time: f64, silent: bool) -> Option<[f32; 3]> {
        use crate::world::custom_dimension::Clock;
        if self.level != Some(level) {
            *self = Self { level: Some(level), ..Self::default() };
        }
        if level.skybox() != Dimension::End {
            return None;
        }
        let clock = match level.default_clock() {
            Some(Clock::End) => end,
            Some(Clock::Overworld) => {
                day.saturating_mul(24_000).saturating_add((time.rem_euclid(1.0) * 24_000.0) as i64)
            }
            None => 0,
        };
        self.state.tick(clock);
        // ClientLevel.tick queues WEATHER_END_FLASH outside the credits.
        // Losing the last local view also cancels a pending sound.
        if silent {
            self.delay = 0;
            return None;
        }
        if self.state.started() {
            self.delay = 30;
        }
        if self.delay == 0 {
            return None;
        }
        self.delay -= 1;
        (self.delay == 0).then(|| self.state.sound_direction())
    }

    fn intensity(&self, level: Dimension, partial: f32) -> f32 {
        if self.level == Some(level) { self.state.intensity(partial) } else { 0.0 }
    }
}

impl Split {
    /// The level's own players decide whether it needs client work. A
    /// traveller keeps a rectangle but has left the source level already.
    pub(super) fn views_level(&self, players: &std::collections::BTreeMap<String, Bot>) -> bool {
        self.follow.iter().any(|name| players.get(name).is_some_and(|b| b.active))
    }
}

/// Lighting and sky shared by views of one level in this frame.
pub(super) struct Scene {
    pub sky: super::SkyState,
    pub celestials: Option<voxelcraft::atmosphere::Celestials>,
    pub rain: f32,
    pub time: f32,
    pub alpha: f64,
    pub now: Instant,
    /// Game ticks since the last frame (0 while paused), for the fog's smoothing.
    pub ticks: f32,
}

impl Scene {
    pub fn caster_light(
        &self,
        settings: &super::settings::Settings,
        camera: DVec3,
        has_sun: bool,
    ) -> Option<(DVec3, glam::Vec3)> {
        (has_sun
            && settings.enhanced_graphics
            && settings.entity_shadows
            && settings.sun_shadows != crate::render::Quality::Off
            && self.rain < 1.0)
            .then(|| crate::render::shadow_light(self.sky.sun_dir, self.celestials))
            .flatten()
            .map(|light| (camera, light))
    }
}

/// One eye's atmosphere state between frames: its biome blend, smoothed
/// rain fog and water vision (`LocalPlayer.waterVisionTime`, in ticks).
#[derive(Default)]
pub(super) struct ViewAtmosphere {
    dimension: Option<Dimension>,
    sampler: voxelcraft::atmosphere::Sampler,
    layer: Option<(i32, u32)>,
    rain: voxelcraft::atmosphere::RainFog,
    water_ticks: f32,
    reveal: crate::render::horizon::Reveal,
    last_draw: Option<Instant>,
}

/// One eye's fog, sky and clouds for this frame (sRGB colours).
#[derive(Clone, Copy)]
pub(super) struct Atmosphere {
    pub medium: voxelcraft::atmosphere::Medium,
    pub coverage: crate::render::horizon::Coverage,
    pub fog: voxelcraft::atmosphere::Fog,
    /// `visual/sky_light_factor` and `visual/sky_light_color`.
    pub sky_light: (f32, [f32; 3]),
    pub cloud_color: [f32; 4],
    celestials: Option<voxelcraft::atmosphere::Celestials>,
    sky_flash: bool,
    /// The lightmap's night-vision strength (`Effects::lightmap_vision`):
    /// Night Vision's scale, or Conduit Power's underwater vision.
    pub night_vision: f32,
}

impl Atmosphere {
    /// The renderer's linear fog colour.
    pub fn fog_color(&self) -> [f32; 3] {
        voxelcraft::atmosphere::linear(self.fog.color)
    }

    /// How far entities and beams need building: nothing past this shows.
    pub fn end(&self) -> f32 {
        self.fog.end()
    }

    /// v1.0 Track 2: Java's entity, beam and conduit draw distances for a
    /// view of `player`'s world drawn `render_distance` storage chunks
    /// around it, within this fog.
    pub fn draw_distance(
        &self,
        player: DVec3,
        render_distance: i32,
    ) -> voxelcraft::entity::draw_distance::DrawDistance {
        voxelcraft::entity::draw_distance::DrawDistance::new(
            player,
            render_distance,
            self.fog.environmental_end,
            self.fog.render_distance_end,
        )
    }

    /// Fills the fog, sky and cloud fields of a frame.
    pub fn apply(&self, p: &mut FrameParams) {
        use voxelcraft::atmosphere::linear;
        p.fog_color = self.fog_color();
        p.sky_color = p.fog_color.map(f64::from);
        p.zenith_color = linear(self.fog.sky);
        p.fog_start = self.fog.environmental_start;
        p.fog_end = self.fog.environmental_end;
        p.fog_render = [self.fog.render_distance_start, self.fog.render_distance_end];
        p.sky_end = self.fog.sky_end;
        p.cloud_end = self.fog.cloud_end;
        p.sky_occluder = self.fog.sky_occluder;
        let [r, g, b] = linear([self.fog.sunrise[0], self.fog.sunrise[1], self.fog.sunrise[2]]);
        p.sunrise = [r, g, b, self.fog.sunrise[3]];
        p.sky_light_color = self.sky_light.1;
        p.lightmap.celestials = self.celestials;
        p.lightmap.sky_flash = self.sky_flash;
        p.cloud_color = self.cloud_color;
    }
}

impl Game {
    /// `--pad-dimension`: use the returning-player path so a scripted
    /// capture exercises a real level and a real controller player's view.
    pub(super) fn place_capture_pad(&mut self, dimension: Dimension) {
        let Some(name) = self.split.follow.iter().find(|n| self.pads.seated(n)).cloned() else {
            self.renderer.fail_capture("--pad-dimension: no controller seat available".to_owned());
            return;
        };
        if !matches!(self.place_of(&name), Some(Place::Here)) {
            self.bring_home(&name);
        }
        let bot = self.agents.players.get_mut(&name).expect("the virtual controller joined");
        bot.agent.set_mode(self.session.mode);
        let p = &mut bot.agent.session.player;
        let host = &self.session.player;
        p.pos = host.pos;
        p.yaw = host.yaw;
        p.pitch = host.pitch;
        p.flying = host.flying;
        p.vel = DVec3::ZERO;
        p.enter_level();
        bot.agent.previous_pos = host.pos;
        bot.drawn_feet = host.pos;
        bot.dimension = Some(dimension);
        if self.place_returning_guest(&name) != dimension {
            self.renderer.fail_capture(format!("--pad-dimension: could not open {}", dimension.name()));
        }
    }

    /// Include levels held aside by `with_level`. Menus and mods can ask
    /// for a seat's rectangle while any of the levels is swapped in.
    fn view_player(&self, name: &str) -> Option<&Bot> {
        self.agents
            .players
            .get(name)
            .or_else(|| self.levels.iter().chain(&self.across.held).find_map(|l| l.players.get(name)))
            .or_else(|| self.player_trips.iter().find(|t| t.name == name).map(|t| &t.bot))
    }

    /// Followed profiles that are online, in view order, including trips.
    pub(super) fn followed(&self) -> impl Iterator<Item = (&String, &Bot)> {
        self.split
            .follow
            .iter()
            .filter_map(|name| Some((name, self.view_player(name)?)))
            .filter(|(_, b)| b.active)
            .take(MAX_VIEWS - 1)
    }

    /// The eyes actually in the level being simulated or drawn.
    pub(super) fn followed_here(&self) -> impl Iterator<Item = (&String, &Bot)> {
        self.split
            .follow
            .iter()
            .filter_map(|name| self.agents.players.get_key_value(name))
            .filter(|(_, b)| b.active)
            .take(MAX_VIEWS - 1)
    }

    /// This frame's views: the host's first, then each followed player's.
    pub(super) fn viewports(&self) -> Vec<Viewport> {
        Viewport::split(self.renderer.size(), 1 + self.followed().count(), self.split.side_by_side)
    }

    /// Size of the host's view, which its HUD, menus and inventory use.
    pub(super) fn ui_size(&self) -> (u32, u32) {
        let v = self.viewports()[0];
        (v.width, v.height)
    }

    /// Physical pixels per UI pixel for the host's HUD and screens: the GUI
    /// Scale option, smaller when split-screen shrinks its view.
    pub(super) fn ui_scale(&self) -> f32 {
        let (w, h) = self.ui_size();
        self.view_scale((w, h))
    }

    /// v1.5 Track 5: the UI size of split-screen player `name`'s view,
    /// which their HUD and screens are laid out in.
    pub(super) fn view_ui_size(&self, name: &str) -> Option<super::gui::Size> {
        let i = self.followed().position(|(n, _)| n == name)?;
        let v = *self.viewports().get(i + 1)?;
        let scale = self.view_scale((v.width, v.height));
        Some((v.width as f32 / scale, v.height as f32 / scale))
    }

    /// The GUI scale for a view `size` physical pixels big.
    pub(super) fn view_scale(&self, (w, h): (u32, u32)) -> f32 {
        let (ww, wh) = self.renderer.size();
        Ui::view_scale((w as f32, h as f32), (ww as f32, wh as f32), self.settings.gui_scale)
    }

    /// `/splitscreen <player>|off|side|stacked`: follow an agent in another
    /// view (again to stop), close the extra views, or pick the layout.
    pub(super) fn split_command(&mut self, arg: &str) -> Result<String, String> {
        match arg {
            "" => Ok(format!(
                "Split-screen: {} ({})",
                if self.split.follow.is_empty() { "off".into() } else { self.split.follow.join(", ") },
                if self.split.side_by_side { "side by side" } else { "stacked" }
            )),
            "off" => {
                // Controller players keep their views until they leave.
                let pads = &self.pads;
                self.split.follow.retain(|n| pads.seated(n));
                self.sync_listeners();
                Ok("Split-screen off".into())
            }
            "side" | "stacked" => {
                self.split.side_by_side = arg == "side";
                Ok(format!("Two views now sit {}", if arg == "side" { "side by side" } else { "top and bottom" }))
            }
            name => {
                if self.pads.seated(name) {
                    return Err(format!("{name} needs a view while playing on a controller"));
                }
                if let Some(i) = self.split.follow.iter().position(|n| n == name) {
                    self.split.follow.remove(i);
                    self.sync_listeners();
                    return Ok(format!("Stopped following {name}"));
                }
                if self.view_player(name).is_none() {
                    return Err(format!("no player named {name}"));
                }
                if self.split.follow.len() >= MAX_VIEWS - 1 {
                    return Err(format!("at most {} extra views", MAX_VIEWS - 1));
                }
                self.split.follow.push(name.to_string());
                self.sync_listeners();
                Ok(format!("Following {name} in split-screen"))
            }
        }
    }

    /// v1.0 R15b: one client tick of the lightmap's flicker and a Wither
    /// boss bar's darkening (`BossHealthOverlay.shouldDarkenScreen`: any
    /// Wither whose bar the host sees). Other players tick their own
    /// lightmaps in `tick_followed_views`.
    pub(super) fn tick_lightmap_clock(&mut self) {
        let darken = !self.mobs.entities.wither_bars(self.session.player.pos).is_empty();
        self.view.tick_lightmap(darken);
        self.tick_end_flash();
    }

    /// One flash per level. During the host's credits a local player can
    /// still be watching this sky. Place the delayed sound at the eye
    /// watching now, as each LAN client does from the replicated clock.
    pub(super) fn tick_end_flash(&mut self) {
        let eye = if self.host_here() && self.credits.is_none() {
            Some(self.session.player.eye())
        } else {
            self.followed_here().next().map(|(_, bot)| bot.agent.session.player.eye())
        };
        let direction =
            self.end_flash.tick(self.dimension, self.end_clock, self.day_count, self.day_time, eye.is_none());
        if let (Some(eye), Some(direction)) = (eye, direction) {
            let at = eye + DVec3::from_array(direction.map(f64::from)) * 10.0;
            self.audio
                .local_only(|audio| audio.play_event_unattenuated(voxelcraft::event_cues::Cue::WeatherEndFlash, at));
        }
    }

    /// v1.0 R15b: the lightmap inputs for a frame `partial` ticks on.
    pub(super) fn lightmap_inputs(&self, view: &super::view::View, partial: f32) -> crate::render::LightmapInputs {
        let flash = self.end_flash.intensity(self.dimension, partial);
        crate::render::LightmapInputs {
            block_factor: view.lightmap.block_factor(),
            celestials: None,
            sky_flash: false,
            boss_darkening: view.lightmap.boss_darkening(partial),
            end_flash: (flash > 1.0e-5).then(|| {
                let [x, y, z] = self.end_flash.state.direction();
                [x, y, z, flash]
            }),
        }
    }

    /// v1.0 R15b: `LightmapRenderStateExtractor`'s End flash on the sky
    /// factor (unless Hide Sky Flashes is on): all of it, or a third under
    /// a boss bar that fogs the world (the dragon's).
    pub(super) fn end_flash_light(&self, pos: DVec3, partial: f32) -> f32 {
        if self.settings.hide_lightning_flashes || self.dimension.skybox() != Dimension::End {
            return 0.0;
        }
        let flash = self.end_flash.intensity(self.dimension, partial);
        let fog = self.mobs.entities.fight.as_ref().is_some_and(|f| f.boss_bar(pos).is_some());
        if fog { flash / 3.0 } else { flash }
    }

    /// Java 26.3's fog, sky and clouds seen from this eye in the player's
    /// own level, looking along `forward`.
    pub(super) fn atmosphere(
        &self,
        scene: &Scene,
        player_view: &super::view::View,
        camera: DVec3,
        forward: glam::Vec3,
        session: &PlayerSession,
    ) -> Atmosphere {
        use voxelcraft::atmosphere::{self as atm, Medium};
        use voxelcraft::simulation::effects::Effect;
        let vitals = &session.vitals;
        let spectator = session.mode == super::GameMode::Spectator;
        let cell = camera.floor().as_ivec3();
        let fluid = self.world.get_block(cell).filter(|b| b.is_water() || b.is_lava()).filter(|b| {
            let above = self.world.get_block(cell + glam::IVec3::Y);
            let covered = above.is_some_and(|a| if b.is_water() { a.is_water() } else { a.is_lava() });
            camera.y - camera.y.floor() < 1.0 - if covered { 0.0 } else { b.fluid_drop() as f64 / 16.0 }
        });
        let medium = if self.world.get_block(cell) == Some(crate::world::scaffolding::POWDER_SNOW) {
            Medium::PowderSnow
        } else {
            match fluid {
                Some(b) if b.is_lava() => Medium::Lava,
                Some(_) => Medium::Water,
                None => Medium::Air,
            }
        };
        let dimension = self.dimension;
        let base = atm::dimension(dimension);
        let world = &self.world;
        // Read the biome at the camera's height, including fixed biomes
        // and /fillbiome edits. End biomes carry their own sky and fog.
        let visuals = |p: glam::IVec3| {
            let name = fog_biome(world, p);
            if let Some(nether) = crate::world::nether_biome::NetherBiome::from_name(name) {
                atm::nether_biome(nether)
            } else {
                atm::overworld_biome(crate::world::terrain::Biome::from_name(name).unwrap_or_else(|| world.biome_at(p)))
            }
        };
        let state = &mut *player_view.atmosphere.borrow_mut();
        if state.dimension != Some(dimension) {
            *state = ViewAtmosphere { dimension: Some(dimension), ..Default::default() };
        }
        let layer = (cell.y.div_euclid(4), world.biome_edits.revision());
        if state.layer != Some(layer) {
            state.sampler = Default::default();
            state.layer = Some(layer);
        }
        let local = state.sampler.sample(camera.x, camera.z, |qx, qz| {
            atm::Local::resolve(base, visuals(glam::IVec3::new(qx * 4, cell.y, qz * 4)))
        });
        let effects = &vitals.effects;
        // `LocalPlayer.waterVisionTime`: up a tick per tick under water, down ten out of it.
        if medium == Medium::Water {
            state.water_ticks = (state.water_ticks + scene.ticks * if spectator { 10.0 } else { 1.0 }).min(600.0);
        } else {
            state.water_ticks = (state.water_ticks - scene.ticks * 10.0).max(0.0);
        }
        // `DarknessFogEnvironment` applies while the effect is on, scaled by
        // its blend factor (`getEffectBlendFactor`), which fades in and out.
        let darkness = effects.has(Effect::Darkness).then(|| effects.darkness_blend(scene.alpha as f32));
        let weather = if dimension.can_have_weather() {
            atm::Weather { rain: self.weather.rain_level(), thunder: self.weather.thunder_level() }
        } else {
            atm::Weather::default()
        };
        let coverage = self.renderer.terrain_coverage(self.world.render_distance(), camera, dimension);
        let dt =
            state.last_draw.replace(scene.now).map_or(0.0, |t| scene.now.saturating_duration_since(t).as_secs_f32());
        let render_distance = state.reveal.distance(
            coverage,
            camera,
            dimension,
            dt,
            self.settings.enhanced_graphics
                && self.settings.improved_fog
                && medium == Medium::Air
                && dimension.skybox() == Dimension::Overworld
                && darkness.is_none()
                && !effects.has(Effect::Blindness),
        );
        let eye = atm::Eye {
            dimension,
            flat: self.world.generator.is_flat(),
            local,
            precipitation: dimension.can_have_weather() && visuals(cell).precipitation,
            day_ticks: self.day_time * atm::DAY_TICKS,
            weather,
            sky_flash: dimension.can_have_weather()
                && !self.settings.hide_lightning_flashes
                && self.mobs.entities.lightning.iter().any(|b| b.visible()),
            render_distance,
            cloud_range: self.settings.cloud_range,
            sky_light: self.world.sky_light(cell).unwrap_or(15),
            camera_y: camera.y as f32,
            // Detailed Sky draws the sunset round the sun, so its fog colour
            // doesn't turn with the camera.
            forward_x: if self.settings.enhanced_graphics
                && self.settings.effects.sky
                && self.renderer.effects_supported
            {
                0.0
            } else {
                forward.x
            },
            medium,
            spectator,
            fire_resistance: effects.has(Effect::FireResistance),
            blindness: effects.get(Effect::Blindness).map(|e| e.ticks),
            darkness,
            night_vision: if darkness.is_some() { 0.0 } else { effects.night_vision(scene.alpha as f32) },
            water_vision: if medium == Medium::Water { atm::water_vision(state.water_ticks as u32) } else { 0.0 },
            boss_darkening: player_view.lightmap.boss_darkening(scene.alpha as f32),
        };
        state.rain.update(&eye, scene.ticks);
        Atmosphere {
            medium,
            coverage,
            fog: atm::fog(&eye, state.rain),
            sky_light: atm::sky_light(&eye),
            cloud_color: atm::cloud_color(&eye),
            celestials: scene.celestials,
            sky_flash: eye.sky_flash,
            night_vision: effects.lightmap_vision(scene.alpha as f32, eye.water_vision),
        }
    }

    /// All eyes use the same instant and interpolation, but each sees
    /// the daylight and weather of the level containing that player.
    pub(super) fn view_scene(&self, now: Instant, alpha: f64, ticks: f32) -> Scene {
        // Weather, the two sky timelines and the skybox are independent.
        let mut sky = super::sky_state(self.day_time);
        if !self.dimension.has_sun() {
            sky.daylight = self.dimension.visual_sky_light_factor();
        }
        let celestials = self.dimension.visuals().inline.then(|| {
            voxelcraft::atmosphere::celestials(
                self.dimension,
                (self.day_time.rem_euclid(1.0) * voxelcraft::atmosphere::DAY_TICKS) as u32,
                self.day_count,
                voxelcraft::atmosphere::Weather {
                    rain: self.weather.rain_level(),
                    thunder: self.weather.thunder_level(),
                },
            )
        });
        if let Some(c) = celestials {
            sky.sun_dir = glam::Vec3::from_array(c.sun);
        }
        Scene {
            sky,
            celestials,
            rain: if self.dimension.can_have_weather() { self.weather.strength } else { 0.0 },
            time: self.animation_time.unwrap_or_else(|| (now - self.started).as_secs_f32()),
            alpha,
            now,
            ticks,
        }
    }

    /// The clouds this frame draws: Java draws none where the cloud colour
    /// is transparent (the Nether and the End) or with Clouds OFF. They
    /// drift with the animation clock, so held captures keep them still.
    pub(super) fn cloud_params(&self, scene: &Scene, color: [f32; 4]) -> Option<crate::render::clouds::CloudParams> {
        (color[3] > 0.0 && self.settings.clouds != voxelcraft::atmosphere::Clouds::Off).then(|| {
            crate::render::clouds::CloudParams {
                mode: self.settings.clouds,
                range: self.settings.cloud_range,
                ticks: f64::from(scene.time) * 20.0,
                height: voxelcraft::atmosphere::dimension(self.dimension).cloud_height,
            }
        })
    }

    /// Consume events even without a local view. They can carry particles
    /// for LAN peers and must not replay on a later visit.
    pub(super) fn animate_players(&mut self, dt: f32, alpha: f64, paused: bool) {
        self.for_occupied_levels(|game| {
            game.agent_sounds();
            game.animate_hands(dt, alpha, paused);
        });
    }

    /// Plays what agents did since last frame: breaking, placing, chewing.
    pub(super) fn agent_sounds(&mut self) {
        use voxelcraft::agent::Event;
        for bot in self.agents.players.values_mut() {
            for event in bot.agent.events.drain(..) {
                match event {
                    Event::Broke(pos, block) => self.audio.block_break(block, pos),
                    Event::Placed(pos, block) => self.audio.block_place(block, pos),
                    Event::Bucket(effect) => {
                        super::bucket::feedback(&mut self.audio, effect, bot.agent.session.player.pos)
                    }
                    Event::HoneyDrink => {
                        let at = bot.agent.session.player.pos;
                        self.audio.play(crate::audio::Sound::HoneyDrink, Some(at), 0.5, (0.9, 1.0));
                    }
                    // R16: `entity.generic.eat` (an agent's drinks chew too).
                    // R16: their landing's sounds, at their feet.
                    Event::Landed { damage, landed, on } => {
                        let powder = on == Some(crate::world::scaffolding::POWDER_SNOW) && landed > 0.0;
                        let at = Some(bot.agent.session.player.pos);
                        self.audio.fall_sounds(damage, powder.then_some(landed), on, at);
                    }
                    Event::Chew => {
                        let at = bot.agent.session.player.pos;
                        self.audio.play_event(voxelcraft::event_cues::Cue::GenericEat, Some(at), None);
                    }
                    // v1.0 gap Track 2h: the eating particles of a CLI
                    // player (`spawnItemParticles`).
                    Event::EatParticles(item, count) => {
                        let player = &bot.agent.session.player;
                        let (eye, forward) = (player.eye(), player.forward().as_dvec3());
                        let seed = eye.x.to_bits() ^ eye.z.to_bits().rotate_left(17) ^ u64::from(count);
                        for p in voxelcraft::particles::living_item_particles(item, eye, forward, count, seed) {
                            self.world.particles.push(p);
                        }
                    }
                    Event::Shot(shot) => super::items::shot_sound(&mut self.audio, shot.ranged),
                    Event::Xp(chime) => {
                        super::items::xp_sounds(&mut self.audio, Some(bot.agent.session.player.eye()), chime)
                    }
                    Event::EyeThrown(from) => super::items::eye_thrown_sound(&mut self.audio, from),
                    Event::FrameFilled(pos, opened) => super::items::frame_filled_sounds(&mut self.audio, pos, opened),
                    Event::Brushed(stroke) => super::hands::brush_sound(&mut self.audio, stroke),
                    Event::Horn(kind, from) => super::items::horn_sound(&mut self.audio, kind, from),
                    // v1.2 Track 5 (UX-02): a CLI player's chorus teleport,
                    // heard where they landed, with its particle events.
                    Event::ChorusTeleport(from) => {
                        let player = &bot.agent.session.player;
                        let cue = voxelcraft::event_cues::Cue::ChorusFruitTeleport;
                        self.audio.play_event(cue, Some(player.pos), None);
                        let shape = player.collision_shape();
                        for effect in voxelcraft::content::chorus::teleport_effects(from, player.pos, shape) {
                            self.world.particles.push(effect);
                        }
                    }
                    Event::BundleThrown(out) => {
                        use voxelcraft::content::bundle::Cue;
                        super::items::bundle_sound(&mut self.audio, Cue::RemoveOne, Some(out.at));
                        let block = out.at.floor() + glam::DVec3::splat(0.5);
                        super::items::bundle_sound(&mut self.audio, Cue::DropContents, Some(block));
                    }
                }
            }
        }
    }

    /// Swing, bob and item changes for every online player's hand, and their footsteps.
    pub(super) fn animate_hands(&mut self, dt: f32, alpha: f64, paused: bool) {
        for bot in self.agents.players.values_mut().filter(|b| b.active) {
            let a = &bot.agent;
            let feet = a.previous_pos.lerp(a.player.pos, alpha);
            let moved = feet - bot.drawn_feet;
            bot.drawn_feet = feet;
            let moved = if paused || moved.length() > 4.0 { DVec3::ZERO } else { moved };
            self.audio.other_steps(&a.player, &self.world, moved, &mut bot.stride);
            if a.swings != bot.seen_swings {
                bot.seen_swings = a.swings;
                bot.hand.swing();
            }
            // v1.0 second gap round R5: the off-hand's stack and draw; on a
            // LAN client the use comes from the host's snapshot
            // (`PlayerSession::show_using`).
            bot.hand.follow(&a.session, a.selected);
            bot.hand.fishing = self.mobs.entities.has_bobber(bot.id);
            bot.hand.update(
                dt,
                a.inventory.get(a.selected).map(|s| s.item),
                a.session.item_swap_scale(a.selected, 1.0),
                a.session.player.hands_busy,
            );
        }
    }

    /// Submit the host's level first, then one group per other level. A
    /// seat retains the same slot in the HUD and every renderer cache no
    /// matter which group it is in or which groups have closed.
    pub(super) fn draw_followers(&mut self, frame: &mut Frame, scene: &Scene, viewports: &[Viewport]) {
        if viewports.len() == 1 {
            return;
        }
        let names: Vec<_> = self.followed().map(|(name, _)| name.clone()).collect();
        self.for_viewed_levels(|game| {
            let local = game.unattended.then(|| game.view_scene(scene.now, scene.alpha, scene.ticks));
            let scene = local.as_ref().unwrap_or(scene);
            for (index, name) in names.iter().enumerate() {
                if game.agents.players.contains_key(name) {
                    let slot = index + 1;
                    game.draw_follower(frame, scene, slot, name, viewports[slot]);
                }
            }
        });
        for (index, name) in names.iter().enumerate() {
            if let Some(trip) = self.player_trips.iter().find(|t| t.name == *name) {
                let slot = index + 1;
                let vp = viewports[slot];
                let mut ui = Ui::with_scale(vp.width as f32, vp.height as f32, self.view_scale((vp.width, vp.height)));
                if let Some(super::credits::GuestCredits::Controller(elapsed)) = trip.credits {
                    super::credits::panel(&mut ui, elapsed, "Press Start to skip");
                    self.renderer.draw_panel(frame, slot, vp, &ui.verts);
                    continue;
                }
                let (w, h) = ui.size();
                ui.rect(0.0, 0.0, w, h, [0.06, 0.06, 0.06, 1.0]);
                let center = |text| ((w - Ui::text_width(text)) / 2.0).floor();
                let y = (h / 2.0).floor();
                ui.text(center(name), y - 11.0, name, [0.7, 0.7, 0.7, 1.0]);
                let message = "Loading terrain...";
                ui.text(center(message), y + 3.0, message, WHITE);
                self.renderer.draw_panel(frame, slot, vp, &ui.verts);
            }
        }
        self.feed_item_scene();
    }

    /// Everyone else visible from this camera. Read each held recovery
    /// compass from its owner's session while sharing the level's dials.
    pub(super) fn other_avatars<'a>(
        &self,
        viewer: Option<&str>,
        host: &'a PlayerSession,
        agents: &'a super::agents::Agents,
        dial: crate::item::Dial,
        alpha: f64,
    ) -> Vec<super::Avatar<'a>> {
        let (name, mode) = match viewer {
            Some(name) => (name, agents.players[name].agent.session.mode),
            None => (self.lan.profile.as_str(), host.mode),
        };
        let pose = |s: &PlayerSession| crate::item::Dial {
            death: s.last_death,
            ..dial.at(s.player.yaw, s.player.pos.x, s.player.pos.z)
        };
        let mut others = Vec::new();
        let shows = |s: &PlayerSession| s.vitals.visible() && super::spectator::shows_to(s, mode);
        if viewer.is_some() && self.host_present() && shows(host) {
            others.push((
                &host.player,
                self.rendered_eye - (host.player.eye() - host.player.pos),
                crate::entity::model::PlayerAppearance {
                    ghost: host.mode == super::GameMode::Spectator,
                    model_parts: self.settings.model_parts,
                    left_handed: self.settings.left_handed,
                    shoulders: host.shoulders.variants,
                    skin: self.skins.local_ref,
                    // v1.6 Track 5: the outline in the team's colour.
                    outline: Some(self.scoreboard.outline_rgb(&self.lan.profile)),
                    ..Self::stamp_look(
                        pose(host),
                        self.hand.appearance(
                            &host.vitals,
                            alpha,
                            host.inventory.armor,
                            host.inventory.get(self.body.actions.selected),
                            host.inventory.offhand,
                        ),
                    )
                },
                self.name_tag(name, &self.lan.profile),
            ));
        }
        for (other, b) in &agents.players {
            if Some(other.as_str()) != viewer && b.active && shows(&b.agent.session) {
                others.push((
                    &b.agent.session.player,
                    b.agent.previous_pos.lerp(b.agent.session.player.pos, alpha),
                    crate::entity::model::PlayerAppearance {
                        // v1.6 Track 5: the outline in the team's colour.
                        outline: Some(self.scoreboard.outline_rgb(other)),
                        ghost: b.agent.session.mode == super::GameMode::Spectator,
                        ..b.dress(Self::stamp_look(
                            pose(&b.agent.session),
                            b.hand.appearance(
                                &b.agent.session.vitals,
                                alpha,
                                b.agent.session.inventory.armor,
                                b.agent.session.inventory.get(b.agent.selected),
                                b.agent.session.inventory.offhand,
                            ),
                        ))
                    },
                    self.name_tag(name, other),
                ));
            }
        }
        others
    }

    fn draw_follower(&mut self, frame: &mut Frame, scene: &Scene, slot: usize, name: &str, vp: Viewport) {
        self.mobs.entities.frozen = !self.tick_rate.runs_normally();
        let bot = &self.agents.players[name];
        let a = &bot.agent;
        self.feed_player_items(&a.session, a.selected, name, bot.look.1);
        let dial = self.dial_of(&a.player);
        let feet = self.view_feet(a, scene.alpha);
        let eye =
            feet + (a.player.eye() - a.player.pos) + glam::DVec3::Y * a.player.camera_eye_offset(scene.alpha as f32);
        let distance = self.mobs.entities.camera_distance(a.player.vehicle, a.session.third_person_distance());
        let (camera, forward) = match voxelcraft::camera::sleeping_view(&a.player, bot.camera.first_person()) {
            Some((lift, forward)) => (eye + lift, forward),
            None => bot.camera.view_at(&self.world, eye, self.view_look(&a.session, scene.alpha as f32), distance),
        };
        let atmosphere = self.atmosphere(scene, &bot.view, camera, forward, &a.session);
        let fog_end = atmosphere.end();
        let draw =
            atmosphere.draw_distance(a.player.pos, self.world.render_distance()).scaled(self.settings.entity_distance);
        let through = super::spectator::watched(&a.session, &self.world, &self.mobs.entities)
            .filter(|_| bot.camera.first_person());
        let frozen = self.frozen_alpha(scene.alpha);
        let models = self.block_models(frozen, camera, dial, &draw, through);
        let spectates = a.session.mode == super::GameMode::Spectator;
        let highlight = a
            .target(&self.world)
            .filter(|_| !spectates || self.spectator_outline(&a.session, Some(name)))
            .map(|(p, _)| crate::render::selection::Outline::new(&self.world, p));
        let cracks = self.cracks_seen_from(eye);
        let alpha = scene.alpha as f32;
        let (fov, hud_fov) = self.view_fov(&bot.view, &a.vitals, atmosphere.medium, alpha);
        let look = super::screen_effects::Eye { camera, forward, fov, hud_fov, time: scene.time, alpha };
        bot.view.eye.set(Some(look));
        let ui = self.follower_ui(name, bot, (vp.width, vp.height), scene.now);
        let others = self.other_avatars(Some(name), &self.session, &self.agents, dial, scene.alpha);
        self.mobs.entities.set_outline_colors(self.scoreboard.entity_outline_colors());
        let host = self.host_present().then_some(&self.session);
        let players = self.agents.players.iter().filter(|(n, b)| *n != name && b.active);
        let sessions = host.into_iter().chain(players.map(|(_, b)| &b.agent.session));
        self.mobs.entities.set_display_dial(dial);
        self.mobs.entities.set_name_view(
            &self.world,
            &a.session,
            a.selected,
            sessions,
            self.show_hud,
            self.settings.background_opacity(0.25),
        );
        let view_effect = voxelcraft::camera::view_effect(
            &a.player,
            &a.vitals,
            scene.alpha as f32,
            self.settings.view_bobbing,
            self.settings.damage_tilt,
        ) * bot.view.distortion.warp(alpha, self.settings.distortion);
        let fov_y = fov.to_radians();
        let caster_light =
            scene.caster_light(&self.settings, camera, self.renderer.sun_supported && self.dimension.has_sun());
        let visible = crate::render::pose_filter(forward, view_effect, fov_y, vp, caster_light);
        let light = |pos| super::fishing_lines::light_at(&self.world, pos);
        let sight = crate::entity::model::MobView { forward, visible: Some(&visible), light: Some(&light) };
        let in_hand = bot.camera.first_person().then(|| self.in_hand(eye, forward, &vp));
        let lines = self.fishing_lines(bot.id, in_hand.as_ref(), (camera, &draw), scene.alpha);
        self.mobs.entities.seen_through = through;
        let ropers =
            self.ropers(&super::lan::PlayerRef::Agent(name.to_owned()), bot.camera.first_person(), scene.alpha);
        self.mobs.entities.settle(&self.world, camera, &ropers, scene.alpha);
        self.mobs.entities.mesh(&self.world.maps, camera, sight, draw, scene.time, scene.alpha);
        // v0.18 Track 6: ground shadows, for the players drawn in this view too.
        let bodies = others.iter().filter(|o| !o.2.ghost).map(|o| o.1);
        let mut casters = super::shadow_casters(&self.world, bodies, scene.alpha, through);
        if !bot.camera.first_person() && super::casts_shadow(&a.vitals, a.mode) {
            casters.push(voxelcraft::entity::shadow::player(feet));
        }
        let shadows = self.settings.entity_shadows;
        let verts = self.mobs.entities.shadows(&self.world, camera, scene.alpha, &casters, shadows);
        let window = self.renderer.size().0 as f32;
        line::build(&lines, camera, &Lens { forward, fov_y, height: vp.height as f32, window }, verts);
        super::push_avatars(&self.world, &others, (camera, forward), fog_end, scene.time, false, verts);
        crate::render::signs::text(
            &mut self.mobs.sign_text,
            crate::render::signs::FONT_VERSION,
            &self.world,
            camera,
            verts,
        );
        let scoping = a.session.view_scoping(bot.agent.selected);
        crate::entity::model::build_beacon_beams(&self.world, camera, scoping, scene.time, draw, verts);
        crate::entity::model::build_conduits(&self.world, camera, forward, scene.time, draw, verts);
        crate::entity::model::build_lectern_books(&self.world, camera, draw, verts);
        self.mobs.table_books.build(&self.world, camera, draw, frozen, verts);
        crate::entity::model::build_spawner_displays(&self.world, camera, frozen, draw, verts);
        if !bot.camera.first_person() && a.session.camera.is_none() {
            let look = crate::entity::model::PlayerAppearance {
                view: forward,
                ghost: spectates,
                shoulders: a.shoulders.variants,
                // v1.5 Track 6 (DEF-04): this player's skin.
                skin: bot.skin_ref,
                ..Self::stamp_look(
                    dial,
                    bot.hand.appearance(
                        &a.vitals,
                        scene.alpha,
                        a.inventory.armor,
                        a.inventory.get(bot.agent.selected),
                        a.inventory.offhand,
                    ),
                )
            };
            // v1.1 Track 3: this view's own player outlines under
            // Glowing in third person, as the host's view does.
            let glow = verts.glow_start();
            crate::entity::model::build_player(
                &a.player,
                feet,
                camera,
                (
                    crate::entity::sky_light(&self.world, eye),
                    self.world.block_light(eye.floor().as_ivec3()) as f32 / 15.0,
                ),
                scene.time,
                look,
                verts,
            );
            verts.glow_end(glow.in_color(self.scoreboard.outline_rgb(name)), look.glowing);
        }
        self.renderer.set_entities(verts, caster_light);
        super::weather::sheets(
            &self.world,
            camera,
            scene.rain * f32::from(self.settings.weather_opacity) * 0.01,
            self.settings.weather_radius as i32,
            &mut self.weather_verts,
        );
        self.renderer.set_weather(&self.weather_verts);
        let border = self.border_wall(camera, scene.alpha);
        self.renderer.set_world_border(&border);
        // The debug keys belong to the keyboard player's view. Editing
        // outlines follow the game master who can see the structure.
        let markers = &mut self.split.markers;
        markers.clear(camera);
        markers.structures(&self.world, &a.session);
        self.renderer.set_debug_lines(Some(markers));
        let mut params = FrameParams {
            viewer: a.session.id,
            mob_counts: [self.mobs.entities.mobs.len(), self.mobs.entities.rendered],
            flat: self.world.generator.is_flat(),
            camera,
            coverage: atmosphere.coverage,
            forward,
            view_effect,
            fov_y,
            sky_color: [0.0; 3],
            fog_color: [0.0; 3],
            fog_start: 0.0,
            fog_end: 0.0,
            fog_render: [0.0; 2],
            sky_end: 0.0,
            cloud_end: 0.0,
            sky_occluder: None,
            improved_fog: self.settings.improved_fog,
            sunrise: [0.0; 4],
            sky_light_color: [1.0; 3],
            clouds: self.cloud_params(scene, atmosphere.cloud_color),
            cloud_color: [0.0; 4],
            daylight: atmosphere.sky_light.0 + self.end_flash_light(a.player.pos, scene.alpha as f32),
            zenith_color: [0.0; 3],
            sun_dir: scene.sky.sun_dir,
            dimension: self.dimension,
            enhanced_graphics: self.settings.enhanced_graphics,
            sun_shadows: self.settings.sun_shadows,
            reflections: self.settings.reflections,
            edge_smoothing: self.settings.edge_smoothing,
            effects: self.settings.effects,
            render_scale: f32::from(self.settings.render_scale) / 100.0,
            look: Default::default(),
            entity_shadows: self.settings.entity_shadows,
            time: scene.time,
            highlight,
            cracks,
            block_models: {
                let mut models = models;
                crate::render::signs::shelf_items(&self.world, camera, &mut models);
                crate::render::campfires::cooking_items(&self.world, camera, &mut models);
                crate::render::brushable::emerging_items(&self.world, camera, crate::render::signs::RANGE, &mut models);
                models
            },
            signs: crate::render::signs::models(&self.world, camera),
            hand: bot.view.hands(
                (bot.camera.first_person()
                    && self.show_hud
                    && !spectates
                    && !a.vitals.is_dead()
                    && a.session.sleeping.is_none()
                    && !a.session.view_scoping(a.selected))
                .then(|| {
                    let held = a.session.inventory.get(a.selected);
                    // v1.5 Track 6 (DEF-04): this player's skin and arms.
                    let skin = self.skin_of(Some(name));
                    let hand = self.map_hand(
                        &a.session,
                        a.selected,
                        Self::stamp_hand(
                            held.map_or(dial, |s| dial.for_stack(&s)).at(a.player.yaw, a.player.pos.x, a.player.pos.z),
                            bot.hand.view(crate::entity::sky_light(&self.world, camera), self.torch_light(camera)),
                        ),
                    );
                    crate::render::hand::Hand { skin: skin.image.clone(), slim: skin.model.slim(), ..hand }
                }),
                hud_fov,
                alpha,
                self.show_hud,
                self.settings.distortion,
            ),
            rain: scene.rain,
            night_vision: atmosphere.night_vision,
            medium: atmosphere.medium,
            darkness: crate::render::Darkness::of(
                &a.vitals.effects,
                scene.alpha as f32,
                self.settings.darkness_effect_scale,
            ),
            lightmap: self.lightmap_inputs(&bot.view, scene.alpha as f32),
            ui,
            portrait: None,
            // Controller players' screens are in-game panels: no blur.
            blur: 0,
            ui_under_blur: 0,
            spectator_effect: super::spectator::effect_of(&a.session, &self.world, &self.mobs.entities)
                .filter(|_| bot.camera.first_person()),
        };
        atmosphere.apply(&mut params);
        params.look = self.look(&params, &a.session);
        self.renderer.set_particles(&self.particles.pool, &self.world, camera, scene.alpha, a.session.id);
        self.renderer.draw_view_at(frame, slot, &params, vp, Some(&self.world));
    }

    /// A followed player's HUD: name, crosshair, hotbar, health and hunger,
    /// and their death message.
    pub(super) fn follower_ui(&self, name: &str, bot: &Bot, (w, h): (u32, u32), now: Instant) -> Vec<UiVertex> {
        let a = &bot.agent;
        let mut ui = Ui::with_scale(w as f32, h as f32, self.view_scale((w, h)));
        let (sw, sh) = ui.size();
        // v1.14 Track 7: what covers this player's own view, as the host's.
        let (first_person, eye) = (bot.camera.first_person(), bot.view.eye.get());
        if let Some(eye) = eye {
            self.screen_effects_ui(&mut ui, &a.session, first_person, eye);
        }
        // F1 hides the rest, but not the way back from death, a night in
        // bed or the player's screen.
        if !self.show_hud && !a.vitals.is_dead() {
            self.seat_screen_ui(&mut ui, name, &a.session);
            return ui.verts;
        }
        // v1.7 Track 5: the world border's warning in this player's view.
        super::world_border::border_warning_overlay(
            &mut ui,
            sw,
            sh,
            self.world.border.warning(a.player.pos.x, a.player.pos.z),
        );
        if self.show_hud {
            self.camera_overlays_ui(&mut ui, &a.session, a.selected, &bot.view, first_person, eye);
        }
        let underwater = a.player.head_in_water(&self.world);
        let hurt = a.vitals.since_damage();
        if hurt < super::hud::HURT_FLASH {
            ui.rect(0.0, 0.0, sw, sh, [0.8, 0.0, 0.0, 0.35 * (1.0 - hurt / super::hud::HURT_FLASH)]);
        }
        // v1.5 Track 2: the scoreboard's sidebar on this player's screen.
        self.draw_sidebar(&mut ui, name);
        // v1.6 Track 6: the boss bars this player sees, as the host's HUD
        // stacks them (each player has its own `BossHealthOverlay`).
        if self.show_hud {
            self.player_boss_bars_ui(&mut ui, name, bot, now);
        }
        if a.vitals.is_dead() {
            // v1.0 R17: a controller player's death screen is Java's, drawn
            // as its screen below (`pad_menu_ui`); a followed agent's own
            // adapter respawns it.
            if !self.pads.seated(name) {
                ui.rect(0.0, 0.0, sw, sh, [0.5, 0.0, 0.0, 0.45]);
                let msg = crate::simulation::death_message::line(name, a.vitals.death.as_deref());
                ui.text(((sw - Ui::text_width(&msg)) / 2.0).floor(), (sh / 2.0 - 10.0).floor(), &msg, WHITE);
                let hint = "Waiting to respawn";
                ui.text(((sw - Ui::text_width(hint)) / 2.0).floor(), (sh / 2.0 + 4.0).floor(), hint, WHITE);
            }
        } else if first_person
            && (a.session.mode != super::GameMode::Spectator || self.spectator_crosshair(&a.session, Some(name)))
        {
            let (cx, cy) = ((sw / 2.0).floor(), (sh / 2.0).floor());
            ui.rect(cx - 5.0, cy - 0.5, 10.0, 1.0, [1.0, 1.0, 1.0, 0.85]);
            ui.rect(cx - 0.5, cy - 5.0, 1.0, 10.0, [1.0, 1.0, 1.0, 0.85]);
            let pad = self.pad_view(name).unwrap_or_default();
            let eating = if self.pads.seated(name) { pad.eating } else { a.eating() };
            if eating > 0.0 {
                super::hud::eating_bar(&mut ui, cx, cy, eating);
            }
            if let Some(power) = pad.bow {
                super::hud::bow_bar(&mut ui, cx, cy, power);
            }
        }
        let hud = super::hud::HudPlayer {
            inventory: &a.inventory,
            armor: a.session.armor().0,
            vitals: &a.vitals,
            selected: a.selected,
            survival: !a.creative,
            underwater,
            dial: self.dial_of(&a.player),
            vehicle: self.view_vehicle(&a.session),
            shield_cooldown: a.session.shield_cooldown_fraction(),
            hearts: &bot.view.hearts,
            hardcore: self.hardcore,
            // Controller players have no options of their own.
            left_handed: false,
            // v1.8 Track 7: the seat's own waypoints.
            locator: self.seat_bar_view(name, &a.session),
            // v1.14 Track 9: a seat's spectator menu; a followed agent has none.
            spectator: (a.session.mode == super::GameMode::Spectator)
                .then(|| self.pads.spectator_bar(name).unwrap_or(&NO_MENU)),
            pops: &bot.view.pops,
            hand: &bot.hand,
        };
        // Screens cover the hotbar, as Minecraft's do.
        if self.pad_menu(name).is_none() {
            self.bar_ui(&mut ui, &hud, now);
            if a.session.mode != super::GameMode::Spectator {
                self.held_name_ui(&mut ui, &bot.view.name, hud.survival);
            }
        }
        self.mods_hud_ui(&mut ui, name, || hud.dial);
        self.seat_screen_ui(&mut ui, name, &a.session);
        if self.pad_menu(name).is_none() {
            self.action_bar_ui(&mut ui, &bot.view.bar);
        }
        // v1.5 Track 5: Java's toasts draw over every screen, and go with the HUD.
        if self.show_hud
            && let Some(toasts) = self.split.toasts.get(name)
        {
            self.toasts_of_ui(&mut ui, toasts);
        }
        let label = if self.pads.seated(name) { name.to_string() } else { format!("{name} (agent)") };
        ui.rect(2.0, 2.0, Ui::text_width(&label) + 6.0, 12.0, [0.0, 0.0, 0.0, 0.5]);
        ui.text(5.0, 4.0, &label, WHITE);
        // A thin border separates the views.
        ui.rect(0.0, 0.0, sw, 1.0, [0.0, 0.0, 0.0, 0.8]);
        ui.rect(0.0, 0.0, 1.0, sh, [0.0, 0.0, 0.0, 0.8]);
        ui.verts
    }

    /// v1.14 Track 4: the dark of a player's sleep, with their open screen
    /// over it, or Leave Bed.
    fn seat_screen_ui(&self, ui: &mut Ui, name: &str, session: &PlayerSession) {
        use super::pad_menu::Menu;
        super::bed::sleep_ui(ui, session);
        match self.pad_menu(name) {
            Some(Menu::Screens | Menu::Keys { .. }) => self.pad_screens_ui(ui, name),
            Some(menu) => self.pad_menu_ui(ui, name, menu),
            // A controller has no pointer: the button is always chosen.
            None if session.sleeping.is_some() && self.pads.seated(name) => {
                super::in_bed::draw_button(ui, "Leave Bed (A)", true);
            }
            None => {}
        }
    }
}

/// v1.14 Track 9: the menu of a followed agent, which has none.
static NO_MENU: std::sync::LazyLock<super::spectator::Bar> = std::sync::LazyLock::new(Default::default);

#[cfg(test)]
mod tests {
    use crate::world::{nether_biome::NetherBiome, terrain::Dimension};
    use voxelcraft::atmosphere::{Local, Sampler, biome_visuals, dimension, nether_biome};

    #[test]
    fn the_flash_and_delayed_sound_stay_in_the_level_that_started_them() {
        use crate::world::custom_dimension::Registry;
        let text = serde_json::json!({"sky:other":{
            "type":"minecraft:the_end",
            "generator":{"type":"noise", "settings":"end", "biome_source":{"type":"the_end"}}
        }})
        .to_string();
        let other = Registry::from_text(&text).unwrap().custom()[0];
        let mut flash = super::LevelFlash::default();
        let start = (600..1200)
            .find(|&t| {
                assert_eq!(flash.tick(other, t, 0, 0.0, false), None);
                flash.state.started()
            })
            .unwrap();
        assert!(flash.intensity(other, 1.0) > 0.0);
        assert_eq!(flash.intensity(Dimension::End, 1.0), 0.0);
        // The destination clock hasn't seen a flash yet.
        for t in 0..40 {
            assert_eq!(flash.tick(Dimension::End, t, 0, 0.0, false), None);
            assert_eq!(flash.intensity(Dimension::End, 0.5), 0.0);
        }
        let heard = (start..start + 60).filter(|&t| flash.tick(other, t, 0, 0.0, false).is_some()).collect::<Vec<_>>();
        assert_eq!(heard, [start + 29]);
    }

    #[test]
    fn an_end_sky_uses_its_declared_clock_and_can_have_no_clock() {
        use crate::world::{custom_dimension::Registry, world_type::WorldKind};
        use serde_json::json;
        let level = |clock: Option<&str>| {
            let mut ty = json!({
                "skybox":"end", "min_y":-64, "height":384, "logical_height":384,
                "has_ceiling":false, "has_skylight":true, "has_ender_dragon_fight":false,
                "coordinate_scale":1, "ambient_light":0, "infiniburn":"#minecraft:infiniburn_end",
                "monster_spawn_light_level":7, "monster_spawn_block_light_limit":0
            });
            if let Some(clock) = clock {
                ty["default_clock"] = json!(clock);
            }
            let text = json!({"sky:room":{"type":ty, "generator":WorldKind::Default.to_json()}}).to_string();
            Registry::from_text(&text).unwrap().custom()[0]
        };
        let mut flashes = super::LevelFlash::default();
        let mut count = |d, end, day| {
            (600..1200)
                .filter(|&t| {
                    let time = if day { t as f64 / 24_000.0 } else { 0.0 };
                    flashes.tick(d, if end { t } else { 0 }, 0, time, false).is_some()
                })
                .count()
        };
        assert_eq!(count(level(None), true, true), 0);
        assert_eq!(count(level(Some("minecraft:overworld")), false, true), 1);
        assert_eq!(count(level(Some("minecraft:the_end")), true, false), 1);
    }

    #[test]
    fn nether_fog_uses_plain_quarts_and_respects_biome_edits() {
        use crate::world::{World, terrain::Generator};
        use glam::IVec3;
        let generator = Generator::new(42).sibling(Dimension::Nether);
        let mut w = World::new_headless(std::sync::Arc::new(generator), Default::default(), 2);
        let p = (-1024..1024)
            .map(|q| IVec3::new(q * 4, 64, 0))
            .find(|p| w.generator.nether_biome(p.x, p.z) != w.generator.nether_biome_at(*p))
            .expect("a biome boundary with a neighbouring quart selected for gameplay");
        let name = w.generator.nether_biome(p.x, p.z).unwrap().name();
        for y in [16, 64, 80, 96, 120] {
            assert_eq!(super::fog_biome(&w, p.with_y(y)), name);
        }
        assert!(w.biome_edits.set(p >> 2, "plains"));
        assert_eq!(super::fog_biome(&w, p), "plains");
        assert_eq!(super::fog_biome(&w, p + 4 * IVec3::Y), name);
    }

    #[test]
    fn each_split_screen_view_blends_the_fog_around_its_own_eye() {
        // Soul sand valley to the west of x = 0 and crimson forest to the east.
        let local = |qx: i32, _qz: i32| {
            let biome = if qx < 0 { NetherBiome::SoulSandValley } else { NetherBiome::CrimsonForest };
            Local::resolve(dimension(Dimension::Nether), nether_biome(biome))
        };
        let (mut host, mut follower) = (Sampler::default(), Sampler::default());
        let west = host.sample(-200.0, 0.0, local);
        let east = follower.sample(200.0, 0.0, local);
        assert_eq!(west.fog, NetherBiome::SoulSandValley.fog_color());
        assert_eq!(east.fog, NetherBiome::CrimsonForest.fog_color());
        // The host's reading is unchanged by the follower sampling elsewhere.
        assert_eq!(host.sample(-200.0, 0.0, local), west);
        assert!(biome_visuals("the_end").is_some());
    }
}
