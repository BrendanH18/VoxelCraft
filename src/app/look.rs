//! What round 2 of the Enhanced effects needs from the game each frame
//! ([`FrameParams::look`]), one function per track. The host's view and
//! each split-screen view call [`Game::look`] once the rest of their
//! parameters are set. Each track fills only its own function; the
//! renderer reads the result only for an Enhanced view.

use glam::DVec3;
use voxelcraft::session::PlayerSession;

use super::{Game, GameMode};
use crate::entity::MobKind;
use crate::entity::equipment::Slot;
use crate::item::Item;
use crate::render::{FrameParams, look};
use crate::world::block::Block;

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
fn temporal(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Temporal {
    Default::default()
}

/// T2: screen reflections.
fn reflections(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Reflections {
    Default::default()
}

/// T3: flowing water, lava and heat haze.
fn water(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Water {
    Default::default()
}

/// T4: volumetric clouds and the night sky.
fn sky(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Sky {
    Default::default()
}

/// T5: the camera.
fn camera(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Camera {
    Default::default()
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
        people.push((&game.session, game.rendered_eye, game.body.actions.selected, game.settings.left_handed));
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
            } else if let Some((level, color)) = glow(m.kind) {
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
/// enough that they only warm what is near.
fn glow(kind: MobKind) -> Option<(f32, [f32; 3])> {
    match kind {
        MobKind::Blaze => Some((10.0, crate::render::lights::block_color(Block::FIRE))),
        MobKind::MagmaCube => Some((8.0, crate::render::lights::block_color(Block::LAVA))),
        MobKind::GlowSquid => Some((5.0, [0.35, 1.0, 0.9])),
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
    if !game.dimension.has_sky() {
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

/// T7: surfaces.
fn surfaces(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Surfaces {
    Default::default()
}

/// T8: contact and coloured shadows.
fn shadows(_game: &Game, _params: &FrameParams, _player: &PlayerSession) -> look::Shadows {
    Default::default()
}
