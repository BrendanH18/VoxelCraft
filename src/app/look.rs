//! What round 2 of the Enhanced effects needs from the game each frame
//! ([`FrameParams::look`]), one function per track. The host's view and
//! each split-screen view call [`Game::look`] once the rest of their
//! parameters are set. Each track fills only its own function; the
//! renderer reads the result only for an Enhanced view.

use glam::{DVec3, IVec3};
use voxelcraft::session::PlayerSession;

use super::{Game, GameMode};
use crate::entity::equipment::Slot;
use crate::entity::{Mob, MobKind};
use crate::item::Item;
use crate::render::{FrameParams, look};
use crate::world::block::Block;
use crate::world::terrain::Dimension;

impl Game {
    /// Every track's inputs for a view of `player`, after `params` has the
    /// view's camera and atmosphere.
    pub(super) fn look(&self, params: &FrameParams, player: &PlayerSession) -> look::Look {
        look::Look {
            temporal: temporal(self, params, player),

            reflections: reflections(self, params, player),

            water: water(self, params, player),

            sky: sky(self, params, player),

            camera: camera(self, params, player),

            lights: lights(self, params, player),

            surfaces: surfaces(self, params, player),

            shadows: shadows(self, params, player),
        }
    }
}

/// T1: temporal smoothing, Render Scale and motion blur.
fn temporal(game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Temporal {
    let shared = game.agents.host.is_some() || game.lan.host.is_some() || game.lan.client.is_some();
    look::Temporal { paused: super::pauses_simulation(game.menu.pauses(), shared) }
}

/// T2: screen reflections.
fn reflections(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Reflections {
    Default::default()
}

/// T3: flowing water, lava and heat haze. Distortion Effects, the water's
/// colour at the eye and, for an eye in water, how far up the surface is
/// (through water to the first cell open to the air, at most
/// [`SURFACE_REACH`] blocks up) and the sky's light over it.
fn water(game: &Game, params: &FrameParams, _player: &PlayerSession) -> look::Water {
    use crate::world::block::Fluid;
    use voxelcraft::world::biome_tint::TintKind;
    let eye = params.camera;
    let cell = eye.floor().as_ivec3();
    let mut water = look::Water {
        distortion: game.settings.distortion,
        water: game.world.biome_tint(cell.x, cell.z, TintKind::Water).unwrap_or(TintKind::Water.reference()),
        ..Default::default()
    };
    if params.medium != voxelcraft::atmosphere::Medium::Water {
        return water;
    }
    for y in 0..SURFACE_REACH {
        let p = cell + glam::IVec3::Y * y;
        let Some(b) = game.world.get_block(p) else { break };
        if b.fluid() == Some(Fluid::Water) || b.is_waterlogged() {
            continue;
        }
        if y > 0 && !b.is_solid() {
            // A source's surface lies 2/16 under its cell's top, and so
            // does that of a waterlogged block.
            let top = game.world.get_block(p - glam::IVec3::Y).filter(|b| b.is_fluid()).map_or(2, |b| b.fluid_drop());
            water.surface = Some((f64::from(p.y) - f64::from(top) / 16.0 - eye.y) as f32);
            water.daylight = game.world.sky_light(p).map_or(0.0, |l| f32::from(l) / 15.0);
        }
        break;
    }
    water
}

/// How far up [`water`] looks for the surface.
const SURFACE_REACH: i32 = 48;

/// T4: volumetric clouds and the night sky: the moon's phase, how wet the
/// air still is after rain, how much of the land round the eye is cold and
/// the nearest lightning bolt. All of them belong to the Overworld's sky.
fn sky(game: &Game, params: &FrameParams, _player: &PlayerSession) -> look::Sky {
    if params.dimension.skybox() != Dimension::Overworld {
        return Default::default();
    }
    let mut memory = game.sky_memory.get();
    memory.enter(params.dimension, game.world.biome_edits.revision());
    let rain = if params.dimension.can_have_weather() { game.weather.rain_level() } else { 0.0 };
    let wet = if params.dimension.can_have_weather() { memory.wetness(game.clock.ticks(), rain) } else { 0.0 };
    let cell = params.camera.floor().as_ivec3();
    let cell = IVec3::new(cell.x, cell.y.clamp(SURFACE.0, SURFACE.1), cell.z);
    // Rain that fell as rain, where it falls at all.
    let rainbow = if wet > 0.0 {
        let here = game.world.biome_at(cell);
        if here.is_dry() || here.is_cold() { 0.0 } else { rainbow(wet, rain) }
    } else {
        0.0
    };
    // The aurora shows only in the dark; the sun is well down by then.
    let snowy = if params.sun_dir.y < 0.2 { memory.snowy(cell, |p| game.world.biome_at(p).is_cold()) } else { 0.0 };
    game.sky_memory.set(memory);
    let bolt = if game.settings.hide_lightning_flashes || !params.dimension.can_have_weather() {
        None
    } else {
        game.mobs
            .entities
            .lightning
            .iter()
            .filter(|b| b.visible())
            .map(|b| b.pos - params.camera)
            .min_by(|a, b| (a.x * a.x + a.z * a.z).total_cmp(&(b.x * b.x + b.z * b.z)))
            .map(|d| [d.x as f32, d.z as f32])
    };
    look::Sky { moon_phase: params.dimension.visual_moon_phase(game.day_count), rainbow, snowy, bolt }
}

/// The ticks the air takes to dry after rain. The rainbow holds for the
/// first two thirds of them and fades over the rest.
const DRYING_TICKS: f32 = 2400.0;

/// The heights the land's biomes are read between: the eye's, kept near
/// the surface so caves and the sky above don't count.
const SURFACE: (i32, i32) = (63, 160);

/// Where the land's cold share is read round the eye, 48 blocks each way.
const AROUND: [(i32, i32); 5] = [(0, 0), (48, 0), (-48, 0), (0, 48), (0, -48)];

/// What the sky remembers between frames: how wet the air is, and the
/// cold share of the land round the last 16-block cell it was read in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct SkyMemory {
    level: Option<Dimension>,
    biome_revision: u32,
    tick: u64,
    wet: f32,
    snowy_at: Option<IVec3>,
    snowy: f32,
}

impl SkyMemory {
    /// Two levels can put different weather and biomes at the same position.
    fn enter(&mut self, dimension: Dimension, revision: u32) {
        if self.level != Some(dimension) {
            *self = Self { level: Some(dimension), ..Self::default() };
        }
        if self.biome_revision != revision {
            self.biome_revision = revision;
            self.snowy_at = None;
        }
    }

    /// Wet through while it rains (Java's `isRaining`, above 0.2), then
    /// drying over [`DRYING_TICKS`] of game time.
    fn wetness(&mut self, tick: u64, rain: f32) -> f32 {
        let since = tick.saturating_sub(self.tick) as f32;
        self.tick = tick;
        self.wet = if rain > 0.2 { 1.0 } else { (self.wet - since / DRYING_TICKS).max(0.0) };
        self.wet
    }

    /// The share of [`AROUND`] that is cold, read again only when the eye
    /// moves to another 16-block cell.
    fn snowy(&mut self, cell: IVec3, cold: impl Fn(IVec3) -> bool) -> f32 {
        let key = cell >> 4;
        if self.snowy_at != Some(key) {
            let count = AROUND.iter().filter(|(x, z)| cold(cell + IVec3::new(*x, 0, *z))).count();
            self.snowy = count as f32 / AROUND.len() as f32;
            self.snowy_at = Some(key);
        }
        self.snowy
    }
}

/// The bow's strength: while the air is wet and once the rain has all
/// but stopped.
fn rainbow(wet: f32, rain: f32) -> f32 {
    smoothstep(0.0, 0.35, wet) * (1.0 - smoothstep(0.02, 0.3, rain))
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// T5: the camera: Blindness, the sky light and thunder at the eye, and
/// colour grading's moods round it.
fn camera(game: &Game, params: &FrameParams, player: &PlayerSession) -> look::Camera {
    use crate::world::terrain::Dimension;
    use voxelcraft::simulation::effects::Effect;
    let mut camera = look::Camera::default();
    if !params.enhanced_graphics {
        return camera;
    }
    // Java's Blindness fog fades over its last second.
    let blind = player.vitals.effects.get(Effect::Blindness);
    camera.blindness = blind.map_or(0.0, |e| (e.ticks as f32 / 20.0).min(1.0));
    let eye = params.camera.floor().as_ivec3();
    camera.sky_light = game.world.sky_light(eye).map_or(1.0, |l| f32::from(l) / 15.0);
    if params.dimension.can_have_weather() {
        camera.thunder = game.weather.thunder_level();
    }
    if params.dimension.shape() == Dimension::Overworld && params.effects.color_grading != crate::render::Quality::Off {
        moods(game, params.camera, &mut camera);
    }
    camera
}

/// The biomes round the eye for colour grading: nine on a 12-block grid
/// fixed to the world, weighed by a quadratic B-spline of the eye's place,
/// so the mood turns smoothly as the eye moves and nine lookups do.
fn moods(game: &Game, camera: glam::DVec3, inputs: &mut look::Camera) {
    const STEP: f64 = 12.0;
    let middle = (camera / STEP).round();
    let spline = |f: f64| [0.5 * (0.5 - f).powi(2), 0.75 - f * f, 0.5 * (0.5 + f).powi(2)];
    let (wx, wz) = (spline(camera.x / STEP - middle.x), spline(camera.z / STEP - middle.z));
    for (i, wx) in wx.into_iter().enumerate() {
        for (j, wz) in wz.into_iter().enumerate() {
            let x = (middle.x + i as f64 - 1.0) * STEP;
            let z = (middle.z + j as f64 - 1.0) * STEP;
            let at = glam::IVec3::new(x as i32, camera.y.floor() as i32, z as i32);
            inputs.add_biome(game.world.biome_at(at).name(), (wx * wz) as f32);
        }
    }
}

/// T6: dynamic lights, volumetric fog and particles.
///
/// The lights round the view's eye ([`dl::Gather`]): lit items in every
/// player's and mob's hands, dropped ones, burning and glowing mobs and
/// players, fireballs, burning arrows, shulker bullets and rockets, and
/// the flashes of firework bursts, lightning and explosions. Their levels
/// are their blocks' light (Java's), and a mob's that Java draws lit but
/// gives no light is this track's choice. Nothing is gathered unless the
/// view draws them, nor the fog's surroundings unless it draws the fog.
fn lights(game: &Game, params: &FrameParams, player: &PlayerSession) -> look::Lights {
    use crate::render::lights::{self as dl, Kind, Source};
    if !params.enhanced_graphics {
        return Default::default();
    }
    // The frame's own: a pause draws the last tick whole.
    let paused = super::pauses_simulation(
        game.menu.pauses(),
        game.agents.host.is_some() || game.lan.host.is_some() || game.lan.client.is_some(),
    );
    let alpha = if paused { 1.0 } else { game.clock.alpha() };
    let mut sources = Vec::new();
    if params.effects.dynamic_lights {
        let mut gather = dl::Gather::new(params.camera);
        let fire = dl::block_color(Block::FIRE);
        let hands = |gather: &mut dl::Gather, at: [DVec3; 2], held: [Option<Item>; 2]| {
            for (at, item) in at.into_iter().zip(held) {
                if let Some((level, color)) = item.and_then(dl::item_light) {
                    gather.add(Source { kind: Kind::Held, at, level, color, gain: 1.0 });
                }
            }
        };
        // Players: the host, then everyone else in the world.
        let viewer_first = |id| {
            if id == game.session.id {
                game.camera.first_person()
            } else {
                game.agents.players.values().any(|b| b.agent.session.id == id && b.camera.first_person())
            }
        };
        let mut people: Vec<(&PlayerSession, DVec3, usize, bool)> = Vec::with_capacity(1 + game.agents.players.len());
        if game.host_present() {
            people.push((&game.session, game.rendered_eye, game.body.actions.selected, game.settings.left_handed));
        }
        for b in game.agents.players.values().filter(|b| b.active) {
            let s = &b.agent.session;
            let feet = b.agent.previous_pos.lerp(s.player.pos, alpha);
            people.push((s, feet + (s.player.eye() - s.player.pos), b.agent.selected, b.look.1));
        }
        for (s, eye, selected, left_handed) in people {
            if !s.vitals.visible() || s.mode == GameMode::Spectator {
                continue;
            }
            // The viewer's own hands in first person are where the view
            // draws them, under the camera.
            let first_person = s.id == player.id && viewer_first(s.id);
            let eye = if first_person { params.camera } else { eye };
            let held = [s.inventory.get(selected), s.inventory.offhand].map(|s| s.map(|s| s.item));
            hands(&mut gather, dl::hands(eye, s.player.yaw, left_handed, first_person), held);
            if s.vitals.burning() {
                let at = eye - (s.player.eye() - s.player.pos) + DVec3::Y * 0.9;
                gather.add(Source { kind: Kind::Body, at, level: 15.0, color: fire, gain: 1.0 });
            }
        }
        let e = &game.mobs.entities;
        for m in &e.mobs {
            let feet = m.previous_pos.lerp(m.pos, alpha);
            let height = m.shape().height;
            let middle = feet + DVec3::Y * height * 0.5;
            if m.burning {
                gather.add(Source { kind: Kind::Body, at: middle, level: 15.0, color: fire, gain: 1.0 });
            } else if let Some((level, color)) = glow(m) {
                gather.add(Source { kind: Kind::Body, at: middle, level, color, gain: 1.0 });
            }
            let held = [m.equipment.main_hand(), m.equipment.get(Slot::OffHand)].map(|s| s.map(|s| s.item));
            if held.iter().flatten().any(|&i| dl::item_light(i).is_some()) {
                let eye = feet + DVec3::Y * height * 0.85;
                hands(&mut gather, dl::hands(eye, m.yaw, false, false), held);
            }
        }
        for i in &e.items {
            if let Some((level, color)) = dl::item_light(i.stack.item) {
                let at = i.previous_pos.lerp(i.pos, alpha) + DVec3::Y * 0.25;
                gather.add(Source { kind: Kind::Dropped, at, level, color, gain: 1.0 });
            }
        }
        for f in &e.fireballs {
            let level = if f.is_large() { 15.0 } else { 12.0 };
            let at = f.previous_pos.lerp(f.pos, alpha);
            gather.add(Source { kind: Kind::Shot, at, level, color: fire, gain: 1.0 });
        }
        for a in e.arrows.iter().filter(|a| a.burning()) {
            let at = a.previous_pos.lerp(a.pos, alpha);
            gather.add(Source { kind: Kind::Shot, at, level: 10.0, color: fire, gain: 1.0 });
        }
        for b in &e.shulker_bullets {
            let at = b.previous_pos.lerp(b.pos, alpha);
            gather.add(Source { kind: Kind::Shot, at, level: 8.0, color: BULLET, gain: 1.0 });
        }
        for r in &e.fireworks {
            let at = r.previous_pos.lerp(r.pos, alpha);
            gather.add(Source { kind: Kind::Shot, at, level: 10.0, color: fire, gain: 1.0 });
        }
        // Flashes rise at once and die away with what makes them.
        for b in e.lightning.iter().filter(|b| b.visible()) {
            let at = b.pos + DVec3::Y * 4.0;
            gather.add(Source { kind: Kind::Flash, at, level: 15.0, color: BOLT, gain: 3.0 });
        }
        for (at, age) in game.particles.explosions() {
            let left = 1.0 - (f32::from(age) + alpha as f32) / 8.0;
            gather.add(Source { kind: Kind::Flash, at, level: 15.0, color: BLAST, gain: 2.0 * left });
        }
        for p in game.particles.pool.iter().filter(|p| p.style == crate::particles::Kind::FireworkFlash) {
            let left = 1.0 - (f32::from(p.age) + alpha as f32) / f32::from(p.lifetime.max(1));
            let at = p.previous.lerp(p.pos, alpha);
            let color = linear(p.color);
            gather.add(Source { kind: Kind::Flash, at, level: 15.0, color, gain: 1.5 * left });
        }
        sources = gather.finish();
    }
    let fog = if params.effects.volumetric_fog == crate::render::Quality::Off {
        dl::Fog::default()
    } else {
        dl::Fog { swamp: swamp(game, params.camera), sky: crate::entity::sky_light(&game.world, params.camera) }
    };
    look::Lights { sources, fog }
}

/// A shulker bullet's pale glow, lightning's blue-white and an explosion's
/// orange, linear.
const BULLET: [f32; 3] = [1.0, 0.92, 0.7];
const BOLT: [f32; 3] = [0.72, 0.8, 1.0];
const BLAST: [f32; 3] = [1.0, 0.68, 0.38];

/// The light of a mob Java draws lit (`getBlockLightLevel` is 15 for a
/// blaze and a magma cube, and a glow squid and an allay are drawn
/// bright). Java gives no light to the world; this track's levels are low
/// enough that they only warm what is near. A glow squid's goes out and
/// comes back with its own after a hit.
fn glow(m: &Mob) -> Option<(f32, [f32; 3])> {
    match m.kind {
        MobKind::Blaze => Some((10.0, crate::render::lights::block_color(Block::FIRE))),
        MobKind::MagmaCube => Some((8.0, crate::render::lights::block_color(Block::LAVA))),
        MobKind::GlowSquid => m.own_light().filter(|&lit| lit > 0.0).map(|lit| (5.0 * lit, [0.35, 1.0, 0.9])),
        MobKind::Allay => Some((6.0, [0.55, 0.85, 1.0])),
        _ => None,
    }
}

/// A particle's colour as a light's: linear, its brightest channel 1.
fn linear(c: [f32; 4]) -> [f32; 3] {
    let c = [c[0], c[1], c[2]].map(|v| v.max(0.0).powf(2.2));
    let top = c[0].max(c[1]).max(c[2]);
    if top > 0.0 { c.map(|v| v / top) } else { [1.0; 3] }
}

/// How much of the ground round the eye is swamp, from nine biome samples
/// 24 blocks apart. Only the Overworld has swamps.
fn swamp(game: &Game, eye: DVec3) -> f32 {
    use voxelcraft::world::terrain::Biome;
    if game.dimension.shape() != Dimension::Overworld {
        return 0.0;
    }
    let at = eye.floor().as_ivec3();
    let mut hits = 0;
    for dz in -1..=1 {
        for dx in -1..=1 {
            let biome = game.world.biome_at(at + glam::IVec3::new(dx * 24, 0, dz * 24));
            hits += u32::from(matches!(biome, Biome::Swamp | Biome::MangroveSwamp));
        }
    }
    hits as f32 / 9.0
}

/// T7: surfaces: how wet and snowy the weather has made open ground, and
/// where it rains and snows round the eye.
fn surfaces(game: &Game, params: &FrameParams, _player: &PlayerSession) -> look::Surfaces {
    if !params.dimension.can_have_weather() {
        return Default::default();
    }
    look::Surfaces::new(&game.weathering, params.camera, |x, z| game.world.snow_line_at(x, z))
}

/// T8: contact and coloured shadows, and the moon's phase for its light:
/// Java's count from the day, as `moon_brightness` in mobs.rs has it.
fn shadows(game: &Game, params: &FrameParams, _player: &PlayerSession) -> look::Shadows {
    look::Shadows { moon_phase: params.dimension.visual_moon_phase(game.day_count) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_biome_edit_refreshes_the_sky_and_a_new_level_clears_the_rain() {
        let mut sky = SkyMemory::default();
        sky.enter(Dimension::Overworld, 0);
        assert_eq!(sky.wetness(10, 1.0), 1.0);
        assert_eq!(sky.snowy(IVec3::ZERO, |_| true), 1.0);
        sky.enter(Dimension::Overworld, 1);
        assert_eq!(sky.snowy(IVec3::ZERO, |_| false), 0.0);
        assert_eq!(sky.wetness(10, 0.0), 1.0);
        sky.enter(Dimension::End, 1);
        assert_eq!(sky.wetness(10, 0.0), 0.0);
        assert_eq!(sky.snowy(IVec3::ZERO, |_| true), 1.0);
    }

    /// The air stays wet through the rain and dries over two minutes of
    /// game time after it; the bow shows only once the rain has stopped.
    #[test]
    fn the_air_dries_after_rain() {
        let mut memory = SkyMemory::default();
        assert_eq!(memory.wetness(10, 0.0), 0.0);
        assert_eq!(memory.wetness(20, 1.0), 1.0);
        assert_eq!(rainbow(1.0, 1.0), 0.0, "no bow in the rain");
        assert_eq!(memory.wetness(1220, 0.0), 0.5);
        assert_eq!(rainbow(memory.wet, 0.0), 1.0);
        // A second look in the same tick (split screen) changes nothing.
        assert_eq!(memory.wetness(1220, 0.0), 0.5);
        assert!(rainbow(memory.wetness(2100, 0.0), 0.0) < 0.5);
        assert_eq!(memory.wetness(2500, 0.0), 0.0);
        assert_eq!(memory.wetness(9000, 0.0), 0.0);
        assert_eq!(rainbow(0.0, 0.0), 0.0);
        // Rain coming back wets it through again; a clock that went back
        // (a world loaded again) doesn't make the air wetter.
        assert_eq!(memory.wetness(9010, 0.5), 1.0);
        assert_eq!(memory.wetness(100, 0.0), 1.0);
    }

    /// The cold share is a count of the five places round the eye, read
    /// once a 16-block cell.
    #[test]
    fn the_cold_share_is_read_once_a_cell() {
        let mut memory = SkyMemory::default();
        let reads = std::cell::Cell::new(0);
        let cold = |p: IVec3| {
            reads.set(reads.get() + 1);
            p.x < 0
        };
        assert_eq!(memory.snowy(IVec3::new(8, 70, 8), cold), 0.2);
        assert_eq!(reads.get(), 5);
        assert_eq!(memory.snowy(IVec3::new(15, 75, 0), cold), 0.2);
        assert_eq!(reads.get(), 5, "the same cell");
        assert_eq!(memory.snowy(IVec3::new(-30, 70, 8), cold), 0.8);
        assert_eq!(reads.get(), 10);
    }

    /// Dynamic Lights: a glow squid lights nothing while a hit has put it
    /// out, and comes back over ten ticks as it does.
    #[test]
    fn a_dark_glow_squid_casts_no_light() {
        let mut m = Mob::new(MobKind::GlowSquid, DVec3::ZERO, 0.0);
        assert_eq!(glow(&m).map(|g| g.0), Some(5.0));
        for (dark, level) in [(100, None), (10, None), (5, Some(2.5)), (0, Some(5.0))] {
            m.aquatic.as_mut().unwrap().dark = dark;
            assert_eq!(glow(&m).map(|g| g.0), level, "{dark} ticks of dark");
        }
        assert!(glow(&Mob::new(MobKind::Squid, DVec3::ZERO, 0.0)).is_none());
        assert_eq!(glow(&Mob::new(MobKind::Allay, DVec3::ZERO, 0.0)).map(|g| g.0), Some(6.0));
    }
}
