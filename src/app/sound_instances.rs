//! R18: the sound instances the game keeps playing (Java's
//! `TickableSoundInstance`s), worked out once a tick from the entities and
//! the host's player and handed to [`crate::audio::Audio::tick_instances`].
//! Each follows its Java class's `tick`: who starts it, its volume and
//! pitch, and when it stops.

use glam::DVec3;

use super::Game;
use crate::audio::instances::{Instance, Kind};
use crate::audio::sounds::{Call, Sound, Voice};
use voxelcraft::entity::MobKind;
use voxelcraft::event_cues::Cue as C;

/// Entities farther than this from every listener start no instance
/// (Java's entity tracking range: bees and minecarts are tracked to 8
/// chunks, so their instances exist that far out; they're silent past 16
/// blocks anyway).
const TRACKED: f64 = 128.0;

/// `Mth.lerp`.
fn lerp(delta: f32, a: f32, b: f32) -> f32 {
    a + delta * (b - a)
}

/// `BeeSoundInstance.tick` for a bee moving at `speed` blocks a tick: its
/// pitch and volume (silent and at pitch 0 below 0.01).
pub(crate) fn bee_loop(speed: f32, baby: bool) -> (f32, f32) {
    let (min, max) = if baby { (1.1, 1.5) } else { (0.7, 1.1) };
    if speed >= 0.01 {
        (lerp(speed.clamp(min, max), min, max), lerp(speed.clamp(0.0, 0.5), 0.0, 1.2))
    } else {
        (0.0, 0.0)
    }
}

/// `ElytraOnPlayerSoundInstance.tick` at its `time`'th tick for a player
/// moving `speed_sqr` (squared blocks a tick): volume and pitch.
pub(crate) fn elytra_wind(time: u32, speed_sqr: f32) -> (f32, f32) {
    let mut volume = if speed_sqr >= 1.0e-7 { (speed_sqr / 4.0).clamp(0.0, 1.0) } else { 0.0 };
    if time < 20 {
        volume = 0.0;
    } else if time < 40 {
        volume *= (time - 20) as f32 / 20.0;
    }
    let pitch = if volume > 0.8 { 1.0 + (volume - 0.8) } else { 1.0 };
    (volume, pitch)
}

/// `RidingEntitySoundInstance.tick`'s volume for a mount moving at
/// `speed`: `amplifier × clampedLerp(speed, min, max)` (`min` below 0.01
/// or while the sound's water doesn't match).
pub(crate) fn riding_volume(speed: f32, max: f32, amplifier: f32, wrong_water: bool) -> f32 {
    if wrong_water || speed < 0.01 { 0.0 } else { amplifier * lerp(speed.clamp(0.0, 1.0), 0.0, max) }
}

impl Game {
    /// R18: this tick's sound instances (`SoundEngine.tickInGameSound`):
    ///
    /// - every bee: `BeeFlyingSoundInstance`, or `BeeAggressiveSoundInstance`
    ///   while it's angry (`shouldSwitchSounds` swaps them), at
    ///   `lerp(clamp(speed, 0, 0.5), 0, 1.2)` and a pitch between 0.7 and 1.1
    ///   (1.1 and 1.5 for a baby) by its horizontal speed;
    /// - a guardian charging its beam: `GuardianAttackSoundInstance`, heard
    ///   without distance at `scale²` and pitch `0.7 + 0.5 × scale`;
    /// - every minecart: `MinecartSoundInstance`, `0.7 × clamp(speed, 0,
    ///   0.5)` of its horizontal speed (its pitch field shadows the sound's,
    ///   which stays 1);
    /// - a sniffer's dig: `SnifferSoundInstance`, begun by the dig's start
    ///   (entity event 63) and played once, stopped early when it stops
    ///   searching or digging;
    /// - the host riding a minecart: `RidingMinecartSoundInstance` for
    ///   `MINECART_INSIDE` and `_UNDERWATER`, the one matching their head's
    ///   water at `0.75 × clamp(speed, 0, 1)`, the other silent; riding a
    ///   happy ghast (out of water) or a nautilus (under water):
    ///   `RidingEntitySoundInstance` at `5 × clamp(speed, 0, 1)` of its
    ///   speed; both heard without distance;
    /// - the host gliding: `ElytraOnPlayerSoundInstance` from the glide's
    ///   start until it ends (but at least 20 ticks), silent for 20 ticks and
    ///   fading in over the next 20.
    pub(super) fn tick_sound_instances(&mut self) {
        let mut wanted = std::mem::take(&mut self.sound_instances);
        wanted.clear();
        let ears: Vec<DVec3> = std::iter::once(self.session.player.pos)
            .chain(self.followed().map(|(_, b)| b.agent.session.player.pos))
            .collect();
        let near = |p: DVec3| ears.iter().any(|e| e.distance_squared(p) < TRACKED * TRACKED);
        self.world_sound_instances(&near, &mut wanted);
        self.host_sound_instances(&mut wanted);
        self.audio.tick_instances(&mut wanted);
        self.sound_instances = wanted;
    }

    /// The entities' instances (heard by every player).
    pub(super) fn world_sound_instances(&self, near: &dyn Fn(DVec3) -> bool, wanted: &mut Vec<Instance>) {
        for m in self.mobs.entities.mobs.iter().filter(|m| m.alive() && near(m.pos)) {
            let owner = u64::from(m.uid);
            match m.kind {
                MobKind::Bee => {
                    let angry = m.bee.as_ref().is_some_and(|s| s.anger > 0);
                    let speed = (m.vel.with_y(0.0) / 20.0).length() as f32;
                    let (pitch, volume) = bee_loop(speed, m.is_baby());
                    let (kind, sound) = if angry {
                        (Kind::BeeAggressive, Sound::Event(C::BeeLoopAggressive))
                    } else {
                        (Kind::BeeFlying, Sound::Mob(Voice::Bee, Call::Ambient))
                    };
                    wanted.push(Instance::looping(kind, owner, sound, m.pos, volume, pitch));
                }
                MobKind::Guardian | MobKind::ElderGuardian => {
                    if let Some(scale) = m.guardian_beam_scale() {
                        let sound = Sound::Event(C::GuardianAttack);
                        let mut inst =
                            Instance::looping(Kind::Guardian, owner, sound, m.pos, scale * scale, 0.7 + 0.5 * scale);
                        inst.linear = false;
                        wanted.push(inst);
                    }
                }
                MobKind::Sniffer => {
                    if let Some(starts) = m.sniffer_digging_sound() {
                        let sound = Sound::Sniffer(crate::entity::sniffer::Cue::Digging);
                        let mut inst = Instance::looping(Kind::Sniffer, owner, sound, m.pos, 1.0, 1.0);
                        inst.looping = false;
                        inst.starts = starts;
                        wanted.push(inst);
                    }
                }
                _ => {}
            }
        }
        for c in self.mobs.entities.minecarts.iter().filter(|c| c.kind.is_minecart() && near(c.pos)) {
            let volume = crate::entity::minecart::rolling_volume(c.vel.with_y(0.0).length() / 20.0);
            let sound = Sound::Minecart(crate::entity::minecart::Cue::Rolling);
            wanted.push(Instance::looping(Kind::Minecart, u64::from(c.id), sound, c.pos, volume, 1.0));
        }
    }

    /// The host's own instances: riding and gliding (`LocalPlayer`'s).
    fn host_sound_instances(&mut self, wanted: &mut Vec<Instance>) {
        use crate::entity::minecart::{Cue as Cart, inside_volume};
        let player = &self.session.player;
        let none = |mut inst: Instance| {
            inst.linear = false;
            inst
        };
        if let Some(id) = player.vehicle {
            if let Some(cart) = self.mobs.entities.cart(id).filter(|c| c.kind.is_minecart()) {
                let speed = cart.vel.with_y(0.0).length() / 20.0;
                let under = player.head_in_water(&self.world);
                for (kind, cue, underwater) in [
                    (Kind::RidingMinecartUnderwater, Cart::InsideUnderwater, true),
                    (Kind::RidingMinecart, Cart::Inside, false),
                ] {
                    let volume = if under == underwater { inside_volume(speed) } else { 0.0 };
                    let inst = Instance::looping(kind, u64::from(id), Sound::Minecart(cue), cart.pos, volume, 1.0);
                    wanted.push(none(inst));
                }
            } else if let Some(m) = self.mobs.entities.mount(id) {
                let riding = match m.kind {
                    MobKind::HappyGhast => Some((C::HappyGhastRiding, false)),
                    MobKind::Nautilus | MobKind::ZombieNautilus => Some((C::NautilusRiding, true)),
                    _ => None,
                };
                if let Some((cue, underwater)) = riding {
                    // `Entity.isUnderWater`: the mount's eyes in water.
                    let eye = m.pos + DVec3::Y * m.shape().height * 0.85;
                    let eye_in_water = self.world.get_block(eye.floor().as_ivec3()).is_some_and(|b| b.holds_water());
                    let speed = (m.vel / 20.0).length() as f32;
                    let volume = riding_volume(speed, 1.0, 5.0, eye_in_water != underwater);
                    let sound = Sound::Event(cue);
                    let inst = Instance::looping(Kind::RidingEntity, u64::from(id), sound, m.pos, volume, 1.0);
                    wanted.push(none(inst));
                }
            }
        }
        // `LocalPlayer.onSyncedDataUpdated`: a new instance each time the
        // glide starts; it keeps going for at least 20 ticks.
        let gliding = player.fall_flying;
        if gliding && !self.elytra_sound.was_gliding {
            self.elytra_sound.started = self.elytra_sound.started.wrapping_add(1);
            self.elytra_sound.time = Some(0);
        }
        self.elytra_sound.was_gliding = gliding;
        if let Some(time) = self.elytra_sound.time.as_mut() {
            *time += 1;
            if !self.session.vitals.is_dead() && (*time <= 20 || gliding) {
                let speed_sqr = (player.vel / 20.0).length_squared() as f32;
                let (volume, pitch) = elytra_wind(*time, speed_sqr);
                let sound = Sound::Flight(voxelcraft::content::fireworks::Cue::ElytraFlying);
                let owner = u64::from(self.elytra_sound.started);
                wanted.push(Instance::looping(Kind::Elytra, owner, sound, player.pos, volume, pitch));
            } else {
                self.elytra_sound.time = None;
            }
        }
    }
}

impl Game {
    /// R18: the entities' sound instances near any LAN client, for
    /// [`lan_loops`].
    pub(super) fn lan_world_instances(&self) -> Vec<Instance> {
        let clients: Vec<DVec3> = self.agents.positions();
        let mut wanted = Vec::new();
        if !clients.is_empty() {
            let near = |p: DVec3| clients.iter().any(|c| c.distance_squared(p) < TRACKED * TRACKED);
            self.world_sound_instances(&near, &mut wanted);
        }
        wanted
    }

    /// R18: a LAN client takes the host's sound instances
    /// ([`Game::lan_sound_instances`]) as the ones it plays until the next
    /// snapshot.
    pub(super) fn apply_lan_sound_instances(&mut self, loops: &[serde_json::Value]) {
        self.sound_instances.clear();
        for l in loops.iter().take(64) {
            let f = |i: usize| l.get(i).and_then(serde_json::Value::as_f64);
            let (
                Some(kind),
                Some(owner),
                Some(sound),
                Some(x),
                Some(y),
                Some(z),
                Some(volume),
                Some(pitch),
                Some(flags),
            ) = (
                l.get(0).and_then(serde_json::Value::as_u64),
                l.get(1).and_then(serde_json::Value::as_u64),
                l.get(2).and_then(serde_json::Value::as_u64).and_then(|k| Sound::from_key(k as usize)),
                f(3),
                f(4),
                f(5),
                f(6),
                f(7),
                l.get(8).and_then(serde_json::Value::as_u64),
            )
            else {
                continue;
            };
            let pos = DVec3::new(x, y, z);
            if !pos.is_finite() || !(volume.is_finite() && pitch.is_finite()) {
                continue;
            }
            self.sound_instances.push(Instance {
                id: (kind.min(255)) << 56 | (owner & ((1 << 56) - 1)),
                sound,
                source: sound.source(),
                pos,
                volume: volume.clamp(0.0, 10.0) as f32,
                pitch: pitch.clamp(0.0, 4.0) as f32,
                looping: flags & 1 != 0,
                linear: flags & 2 != 0,
                starts: flags & 4 != 0,
            });
        }
    }
}

/// R18: a LAN snapshot's sound instances for a client at `me`:
/// `[kind, owner, sound, x, y, z, volume, pitch, flags]` (flags: 1
/// looping, 2 linear, 4 starts).
pub(super) fn lan_loops(instances: &[Instance], me: DVec3) -> Vec<serde_json::Value> {
    instances
        .iter()
        .filter(|i| i.pos.distance_squared(me) < TRACKED * TRACKED)
        .take(64)
        .map(|i| {
            let flags = u8::from(i.looping) | u8::from(i.linear) << 1 | u8::from(i.starts) << 2;
            serde_json::json!([
                i.id >> 56,
                i.id & ((1 << 56) - 1),
                i.sound.key(),
                i.pos.x,
                i.pos.y,
                i.pos.z,
                i.volume,
                i.pitch,
                flags
            ])
        })
        .collect()
}

/// R18: the host's `ElytraOnPlayerSoundInstance`: which glide it belongs to
/// and its `time`.
#[derive(Default)]
pub(super) struct ElytraSound {
    pub was_gliding: bool,
    pub started: u32,
    pub time: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bee_loop_follows_speed_as_java() {
        // Hovering: silent at pitch 0 (`calculatePitch` lifts it to 0.5).
        assert_eq!(bee_loop(0.005, false), (0.0, 0.0));
        // `lerp(clamp(0.2, 0, 0.5), 0, 1.2)`; pitch clamps to 0.7..1.1.
        let (pitch, volume) = bee_loop(0.2, false);
        assert!((volume - 0.24).abs() < 1e-6 && (pitch - (0.7 + 0.7 * 0.4)).abs() < 1e-6, "{pitch} {volume}");
        assert_eq!(bee_loop(0.9, false).1, 0.6);
        let (pitch, _) = bee_loop(0.2, true);
        assert!((pitch - (1.1 + 1.1 * 0.4)).abs() < 1e-6, "{pitch}");
    }

    #[test]
    fn elytra_wind_waits_then_fades_in() {
        assert_eq!(elytra_wind(10, 2.0), (0.0, 1.0));
        assert_eq!(elytra_wind(30, 2.0).0, 0.25);
        // Full and higher at more than 0.8 of the volume.
        let (volume, pitch) = elytra_wind(60, 4.0);
        assert_eq!(volume, 1.0);
        assert!((pitch - 1.2).abs() < 1e-6);
    }

    #[test]
    fn riding_volume_is_clamped_lerp() {
        assert_eq!(riding_volume(0.005, 1.0, 5.0, false), 0.0);
        assert_eq!(riding_volume(0.5, 1.0, 5.0, false), 2.5);
        assert_eq!(riding_volume(0.5, 1.0, 5.0, true), 0.0);
        assert_eq!(riding_volume(3.0, 0.75, 1.0, false), 0.75);
    }
}
