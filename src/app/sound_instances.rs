//! R18: the sound instances the game keeps playing (Java's
//! `TickableSoundInstance`s), worked out once a tick from the entities and
//! local players and handed to [`crate::audio::Audio::tick_instances`].
//! Each follows its Java class's `tick`: who starts it, its volume and
//! pitch, and when it stops.

use glam::DVec3;

use super::Game;
use super::agents::{Agents, Bot};
use super::levels::Level;
use super::split::{MAX_VIEWS, Split};
use crate::audio::instances::{Instance, Kind};
use crate::audio::sounds::{Call, Sound, Voice};
use crate::world::{World, terrain::Dimension};
use voxelcraft::entity::{MobKind, PlayerId};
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

/// Listeners in view order. A traveller between levels has no ear until
/// they arrive. The host's and each background level's players have the
/// same view limit, regardless of how many levels are loaded.
fn other_listeners<'a>(
    split: &'a Split,
    agents: &'a Agents,
    world: &'a World,
    levels: impl Iterator<Item = &'a Level> + Clone,
) -> impl Iterator<Item = (&'a Bot, &'a World)> {
    split
        .follow
        .iter()
        .filter_map(move |name| {
            std::iter::once((&agents.players, world)).chain(levels.clone().map(|l| (&l.players, &l.world))).find_map(
                |(players, world)| {
                    let bot = players.get(name).filter(|b| b.active)?;
                    Some((bot, world))
                },
            )
        })
        .take(MAX_VIEWS - 1)
}

impl Game {
    /// Commands and sounds must use the same active, view-limited list.
    /// LAN guests receive directed events over their connection.
    pub(super) fn local_sound_level(&self, id: PlayerId) -> Option<Dimension> {
        if id == PlayerId::HOST {
            return Some(self.host_dimension_now());
        }
        let levels = self.levels.iter().chain(&self.across.held);
        other_listeners(&self.split, &self.agents, &self.world, levels)
            .find_map(|(b, w)| (b.id == id && !b.lan_guest).then_some(w.generator.dimension))
    }

    /// Travel can complete inside `with_level`. The host may be in a
    /// level held aside, while sounds still come from the current one.
    pub(super) fn sync_listeners(&mut self) {
        let levels = self.levels.iter().chain(&self.across.held);
        let others = other_listeners(&self.split, &self.agents, &self.world, levels)
            .map(|(bot, w)| (w.generator.dimension, &bot.agent.session.player));
        let host = (self.host_dimension_now(), &self.session.player);
        self.audio.listen(std::iter::once(host).chain(others));
        self.audio.set_level(self.dimension);
        // The current level's LAN tap starts with the first arrival and
        // quiets with the last departure, including mid-tick.
        if self.unattended {
            self.audio.suppress(!self.agents.players.values().any(|b| b.active));
        }
    }

    /// Sample rain, immersion and shelter in the world each ear is in.
    pub(super) fn update_audio(&mut self, dt: f64, alpha: f64, paused: bool) {
        let rain = super::weather::rain_at(&self.world, &self.weather, self.session.player.pos);
        let others: Vec<_> = other_listeners(&self.split, &self.agents, &self.world, self.levels.iter())
            .map(|(bot, world)| {
                let p = &bot.agent.session.player;
                (p, world, super::weather::rain_at(world, &self.weather, p.pos))
            })
            .collect();
        self.audio.update(&self.session.player, &self.world, rain, &others, dt);
        self.agent_sounds();
        for i in 0..self.levels.len() {
            let viewed = self.audio.listens_to(self.levels[i].dimension);
            if viewed || self.levels[i].players.values().any(|b| !b.agent.events.is_empty()) {
                self.with_level(i, |g| {
                    g.agent_sounds();
                    // Footsteps and swimming strokes use the interpolated
                    // movement that also drives each view's hand animation.
                    if viewed {
                        g.animate_hands(dt as f32, alpha, paused);
                    }
                });
            }
        }
    }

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
    /// - the host or a followed player riding a minecart:
    ///   `RidingMinecartSoundInstance` for
    ///   `MINECART_INSIDE` and `_UNDERWATER`, the one matching their head's
    ///   water at `0.75 × clamp(speed, 0, 1)`, the other silent; riding a
    ///   happy ghast (out of water) or a nautilus (under water):
    ///   `RidingEntitySoundInstance` at `5 × clamp(speed, 0, 1)` of its
    ///   speed; both heard without distance;
    /// - the same players gliding: `ElytraOnPlayerSoundInstance` from the glide's
    ///   start until it ends (but at least 20 ticks), silent for 20 ticks and
    ///   fading in over the next 20.
    pub(super) fn tick_sound_instances(&mut self) {
        let mut wanted = std::mem::take(&mut self.sound_instances);
        wanted.clear();
        // One shared selection pass. Ticking the mixer once per level
        // would stop the previous level's loops on each call.
        let mut ears = [(self.dimension, self.session.player.pos); MAX_VIEWS];
        let mut viewers = [PlayerId::HOST; MAX_VIEWS];
        let mut count = 1;
        let others = other_listeners(&self.split, &self.agents, &self.world, self.levels.iter());
        for (slot, (bot, world)) in ears[1..].iter_mut().zip(others) {
            viewers[count] = bot.id;
            *slot = (world.generator.dimension, bot.agent.session.player.pos);
            count += 1;
        }
        let ears = &ears[..count];
        let mut collect = |level, entities: &crate::entity::Entities| {
            if ears.iter().any(|(d, _)| *d == level) {
                let near =
                    |p: DVec3| ears.iter().any(|(d, e)| *d == level && e.distance_squared(p) < TRACKED * TRACKED);
                Self::world_sound_instances(level, entities, &near, &mut wanted);
            }
        };
        collect(self.dimension, &self.mobs.entities);
        for level in &self.levels {
            collect(level.dimension, &level.entities);
        }
        self.player_sound_instances(&mut wanted);
        // A view may change levels while a glide continues. Find the
        // player's own mount and timer even in the host's level. Stop
        // tracking glides when a player is no longer being followed.
        let viewers = &viewers[1..count];
        let current = (&mut self.agents.players, &self.world, &self.mobs.entities);
        let others = self.levels.iter_mut().map(|l| (&mut l.players, &l.world, &l.entities));
        for (players, world, entities) in std::iter::once(current).chain(others) {
            for bot in players.values_mut() {
                let Some(view) = viewers.iter().position(|id| *id == bot.id) else {
                    bot.elytra_sound.interrupt();
                    continue;
                };
                let s = &bot.agent.session;
                let own =
                    Own { world, entities, id: bot.id, player: &s.player, dead: s.vitals.is_dead(), replica: false };
                own_sound_instances(own, &mut bot.elytra_sound, &mut wanted);
                self.audio.dimension_ambience(view + 1, bot.id, s.player.eye(), world, &mut wanted);
            }
        }
        self.audio.tick_instances(&mut wanted);
        self.sound_instances = wanted;
    }

    /// The entities' instances in one level.
    fn world_sound_instances(
        level: Dimension,
        entities: &crate::entity::Entities,
        near: &dyn Fn(DVec3) -> bool,
        wanted: &mut Vec<Instance>,
    ) {
        for m in entities.mobs.iter().filter(|m| m.alive() && !m.silent() && near(m.pos)) {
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
                    wanted.push(Instance::looping(level, kind, owner, sound, m.pos, volume, pitch));
                }
                MobKind::Guardian | MobKind::ElderGuardian => {
                    if let Some(scale) = m.guardian_beam_scale() {
                        let sound = Sound::Event(C::GuardianAttack);
                        let mut inst = Instance::looping(
                            level,
                            Kind::Guardian,
                            owner,
                            sound,
                            m.pos,
                            scale * scale,
                            0.7 + 0.5 * scale,
                        );
                        inst.linear = false;
                        wanted.push(inst);
                    }
                }
                MobKind::Sniffer => {
                    if let Some(starts) = m.sniffer_digging_sound() {
                        let sound = Sound::Sniffer(crate::entity::sniffer::Cue::Digging);
                        let mut inst = Instance::looping(level, Kind::Sniffer, owner, sound, m.pos, 1.0, 1.0);
                        inst.looping = false;
                        inst.starts = starts;
                        wanted.push(inst);
                    }
                }
                _ => {}
            }
        }
        for c in entities
            .minecarts
            .iter()
            .filter(|c| c.kind.is_minecart() && !c.map_data.has(voxelcraft::entity::flags::Flag::Silent) && near(c.pos))
        {
            let volume = crate::entity::minecart::rolling_volume(c.vel.with_y(0.0).length() / 20.0);
            let sound = Sound::Minecart(crate::entity::minecart::Cue::Rolling);
            wanted.push(Instance::looping(level, Kind::Minecart, u64::from(c.id), sound, c.pos, volume, 1.0));
        }
    }

    /// This window's player's own instances: riding and gliding
    /// ([`own_sound_instances`]), on the host and on a LAN guest.
    pub(super) fn player_sound_instances(&mut self, wanted: &mut Vec<Instance>) {
        let dead = self.session.vitals.is_dead();
        let replica = self.lan.client.is_some();
        let ctx = Own {
            world: &self.world,
            entities: &self.mobs.entities,
            id: PlayerId::HOST,
            player: &self.session.player,
            dead,
            replica,
        };
        own_sound_instances(ctx, &mut self.elytra_sound, wanted);
        self.audio.dimension_ambience(0, self.session.id, self.session.player.eye(), &self.world, wanted);
    }
}

/// What [`own_sound_instances`] reads: the player's level, its entities (on
/// a LAN guest, the host's replicas) and the player.
pub(super) struct Own<'a> {
    pub world: &'a crate::world::World,
    pub entities: &'a crate::entity::Entities,
    pub id: PlayerId,
    pub player: &'a voxelcraft::player::Player,
    pub dead: bool,
    /// A LAN guest's replicas, whose mobs carry no velocity.
    pub replica: bool,
}

/// The instances a player's own client starts for them (`LocalPlayer`'s):
/// riding and gliding. The host plays its own; v1.2 Track 5 (FOO-04b,
/// UX-02): a LAN guest plays its own too, from its replicas, as Java's
/// client does (the host never sends these).
///
/// - riding a minecart: `RidingMinecartSoundInstance` for `MINECART_INSIDE`
///   and `_UNDERWATER`, the one matching the player's head's water at
///   `0.75 × clamp(speed, 0, 1)` of the cart's horizontal speed, the other
///   silent;
/// - riding a happy ghast (out of water) or a nautilus (under water):
///   `RidingEntitySoundInstance` at `5 × clamp(speed, 0, 1)` of the mount's
///   speed (`getDeltaMovement().length()`: the host's velocity, or a
///   guest's replica's last snapshot step); both heard without distance;
/// - gliding: `ElytraOnPlayerSoundInstance` from the glide's start until it
///   ends (but at least 20 ticks), silent for 20 ticks and fading in over
///   the next 20.
pub(super) fn own_sound_instances(own: Own<'_>, elytra: &mut ElytraSound, wanted: &mut Vec<Instance>) {
    use crate::entity::minecart::{Cue as Cart, inside_volume};
    let Own { world, entities, id: player_id, player, dead, replica } = own;
    let level = world.generator.dimension;
    let none = |mut inst: Instance| {
        inst.linear = false;
        inst
    };
    if let Some(id) = player.vehicle {
        if let Some(cart) = entities
            .cart(id)
            .filter(|c| c.kind.is_minecart() && !c.map_data.has(voxelcraft::entity::flags::Flag::Silent))
        {
            let speed = cart.vel.with_y(0.0).length() / 20.0;
            let under = player.head_in_water(world);
            for (kind, cue, underwater) in [
                (Kind::RidingMinecartUnderwater, Cart::InsideUnderwater, true),
                (Kind::RidingMinecart, Cart::Inside, false),
            ] {
                let volume = if under == underwater { inside_volume(speed) } else { 0.0 };
                let inst = Instance::looping(level, kind, u64::from(id), Sound::Minecart(cue), cart.pos, volume, 1.0);
                wanted.push(none(inst));
            }
        } else if let Some(m) = entities.mount(id).filter(|m| !m.silent()) {
            let riding = match m.kind {
                MobKind::HappyGhast => Some((C::HappyGhastRiding, false)),
                MobKind::Nautilus | MobKind::ZombieNautilus => Some((C::NautilusRiding, true)),
                _ => None,
            };
            if let Some((cue, underwater)) = riding {
                // `Entity.isUnderWater`: the mount's eyes in water.
                let eye = m.pos + DVec3::Y * m.shape().height * 0.85;
                let eye_in_water = world.get_block(eye.floor().as_ivec3()).is_some_and(|b| b.holds_water());
                // A guest's replica has no velocity: its step since the
                // last snapshot (one host tick) is its delta movement.
                let step = if replica { m.pos - m.previous_pos } else { m.vel / 20.0 };
                let volume = riding_volume(step.length() as f32, 1.0, 5.0, eye_in_water != underwater);
                let sound = Sound::Event(cue);
                let inst = Instance::looping(level, Kind::RidingEntity, u64::from(id), sound, m.pos, volume, 1.0);
                wanted.push(none(inst));
            }
        }
    }
    // `LocalPlayer.onSyncedDataUpdated`: a new instance each time the
    // glide starts; it keeps going for at least 20 ticks.
    let gliding = player.fall_flying;
    if gliding && !elytra.was_gliding {
        elytra.started = elytra.started.wrapping_add(1);
        elytra.time = Some(0);
    }
    elytra.was_gliding = gliding;
    if let Some(time) = elytra.time.as_mut() {
        *time += 1;
        if !dead && (*time <= 20 || gliding) {
            let speed_sqr = (player.vel / 20.0).length_squared() as f32;
            let (volume, pitch) = elytra_wind(*time, speed_sqr);
            let sound = Sound::Flight(voxelcraft::content::fireworks::Cue::ElytraFlying);
            // Of the 56 local ID bits, reserve 32 for the player. Two
            // views in one level may start their first glide together.
            let owner = (u64::from(player_id.0) << 24) | u64::from(elytra.started & 0x00ff_ffff);
            wanted.push(Instance::looping(level, Kind::Elytra, owner, sound, player.pos, volume, pitch));
        } else {
            elytra.time = None;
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
            Self::world_sound_instances(self.dimension, &self.mobs.entities, &near, &mut wanted);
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
                id: (self.dimension, (kind.min(255)) << 56 | (owner & ((1 << 56) - 1))),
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
                i.id.1 >> 56,
                i.id.1 & ((1 << 56) - 1),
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

/// R18: a listener's `ElytraOnPlayerSoundInstance`: which glide it belongs to
/// and its `time`.
#[derive(Default)]
pub(super) struct ElytraSound {
    pub was_gliding: bool,
    pub started: u32,
    pub time: Option<u32>,
}

impl ElytraSound {
    pub(super) fn interrupt(&mut self) {
        self.was_gliding = false;
        self.time = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_screen_followed_agent_keeps_its_ear_when_the_host_travels() {
        use crate::app::dimension::Arrival;
        use crate::audio::named_tests::Ear;
        use voxelcraft::agent::Agent;
        use voxelcraft::commands::sound::NamedSound;

        let (mut game, dir) = crate::app::server::tests::open_test_server("sound-host-trip");
        game.server = None;
        game.lan.profile = "Host".into();
        let ear = Ear::new(&mut game.audio, None);
        let (from, to, other) = (game.dimension, Dimension::End, Dimension::Nether);
        let pos = game.session.player.pos;
        let i = game.open_level(other);
        let id = game.with_level(i, |g| {
            g.agents.insert("Ada".into(), Agent::new(pos));
            let bot = g.agents.players.get_mut("Ada").unwrap();
            bot.active = true;
            bot.dimension = Some(other);
            bot.id
        });
        game.split_command("Ada").unwrap();
        assert!(game.audio.listens_to(from) && game.audio.listens_to(other));
        game.split_command("Ada").unwrap();
        assert!(!game.audio.listens_to(other));
        game.split_command("Ada").unwrap();
        game.split_command("off").unwrap();
        assert!(!game.audio.listens_to(other));
        game.split_command("Ada").unwrap();
        assert!(game.switch_dimension(to, Arrival::Command { pos }));
        assert!(!game.audio.listens_to(from));
        assert!(game.audio.listens_to(to) && game.audio.listens_to(other));
        let bell = NamedSound::new("minecraft:block.bell.use", 0);
        assert_eq!(game.play_named_sound(Some(id), None, &bell), Ok(1));
        assert_eq!(ear.heard().iter().map(|s| s.level).collect::<Vec<_>>(), [other]);
        game.audio.play(Sound::Click, Some(pos), 1.0, (1.0, 1.0));
        assert_eq!(ear.heard().iter().map(|s| s.level).collect::<Vec<_>>(), [to]);
        // Joining the agent swaps in an already loaded level.
        assert!(game.switch_dimension(other, Arrival::Command { pos }));
        assert!(!game.audio.listens_to(to) && game.audio.listens_to(other));
        assert_eq!(game.play_named_sound(Some(id), None, &bell), Ok(1));
        assert_eq!(ear.heard().iter().map(|s| s.level).collect::<Vec<_>>(), [other]);
        game.stop_named_sound(Some(id), None, None);
        assert!(ear.rx.try_iter().any(|c| matches!(c, crate::audio::mixer::Command::Stop {
            level: Some(d), ..
        } if d == other)));
        game.agents.players.get_mut("Ada").unwrap().active = false;
        assert_eq!(game.local_sound_level(id), None);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn returning_peers_hear_their_first_tick_in_their_own_level() {
        use voxelcraft::agent::Agent;
        let (mut game, dir) = crate::app::server::tests::open_test_server("sound-returning");
        let pos = DVec3::new(8.5, 64.0, 8.5);
        for (name, d) in [("Lin", None), ("Ren", Some(Dimension::Nether))] {
            game.agents.insert(name.into(), Agent::new(pos));
            let bot = game.agents.players.get_mut(name).unwrap();
            bot.active = true;
            bot.lan_guest = true;
            bot.dimension = d;
            game.place_returning_guest(name);
            game.with_player_level(name, |g| {
                g.audio.play_event(C::PlayerTeleport, Some(pos), None);
                let first = g.audio.tap.as_ref().unwrap().first().unwrap();
                assert_eq!(first.0, Sound::Event(C::PlayerTeleport));
                assert_eq!(first.1, Some(pos));
            })
            .unwrap();
        }
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_lan_arrival_starts_the_tap_and_the_last_departure_stops_it() {
        use crate::app::guest_travel::TripRoute;
        use voxelcraft::agent::Agent;
        let (mut game, dir) = crate::app::server::tests::open_test_server("sound-lan-trip");
        let pos = DVec3::new(8.5, 64.0, 8.5);
        let (from, to) = (game.dimension, Dimension::Nether);
        let i = game.open_level(to);
        game.levels[i].world.load_test_column(glam::IVec2::ZERO, 63);
        assert!(game.levels[i].tap.is_none());
        game.agents.insert("Lin".into(), Agent::new(pos));
        let lin = game.agents.players.get_mut("Lin").unwrap();
        lin.lan_guest = true;
        lin.active = true;
        game.depart_player("Lin", to, TripRoute::Pearl { pos });
        game.resolve_player_trips();
        let tap = game.levels[i].tap.as_ref().unwrap();
        assert!(tap.iter().any(|s| s.0 == Sound::Event(C::PlayerTeleport)));
        game.with_level(i, |g| {
            g.depart_player("Lin", from, TripRoute::At { pos });
            let before = g.audio.tap.as_ref().unwrap().len();
            g.audio.play(Sound::Click, Some(pos), 1.0, (1.0, 1.0));
            assert_eq!(g.audio.tap.as_ref().unwrap().len(), before);
        });
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn split_screen_background_level_plays_only_for_its_view_and_tap() {
        use crate::app::guest_travel::TripRoute;
        use crate::audio::mixer::Command;
        use crate::audio::named_tests::Ear;
        use crate::world::block::Block;
        use voxelcraft::agent::Event;
        use voxelcraft::commands::sound::NamedSound;
        use voxelcraft::entity::minecart::CartKind;

        let (mut game, dir) = crate::app::server::tests::open_test_server("sound-levels");
        game.server = None;
        game.lan.profile = "Host".into();
        game.virtual_pad("none");
        let ear = Ear::new(&mut game.audio, None);
        let here = game.dimension;
        let there = Dimension::Nether;
        let pos = DVec3::new(8.5, 64.0, 8.5);
        game.session.player.pos = pos;
        let other = game.open_level(there);
        let seat = game.agents.players.get_mut("Player2").unwrap();
        let id = seat.id;
        seat.agent.session.player.pos = pos;
        seat.drawn_feet = pos;
        seat.agent.events.push(Event::Chew);
        game.sync_listeners();
        game.depart_player("Player2", there, TripRoute::Pearl { pos });
        assert!(!game.audio.listens_to(there));
        assert_eq!(ear.heard().iter().map(|s| s.level).collect::<Vec<_>>(), [here]);
        game.levels[other].world.load_test_column(glam::IVec2::ZERO, 63);
        game.resolve_player_trips();
        assert!(game.audio.listens_to(here) && game.audio.listens_to(there));
        let arrival = ear.heard();
        assert_eq!(arrival.len(), 1);
        assert_eq!((arrival[0].level, arrival[0].sound), (there, Some(Sound::Event(C::PlayerTeleport))));
        game.levels[other].players.get_mut("Player2").unwrap().agent.events.push(Event::Chew);
        game.levels[other].tap = Some(Vec::new());
        game.audio.tap = Some(Vec::new());
        game.audio.set_subtitles(true);
        game.update_audio(0.0, 1.0, false);
        let sounds = ear.heard();
        assert_eq!(sounds.len(), 1, "{sounds:?}");
        assert_eq!((sounds[0].level, sounds[0].sound), (there, Some(Sound::Event(C::GenericEat))));
        assert!(game.audio.subtitles(pos, DVec3::X, DVec3::Z).is_empty());
        assert_eq!(game.levels[other].tap.as_ref().unwrap().len(), 1);
        assert!(game.audio.tap.as_ref().unwrap().is_empty());

        // Steps use the block under the background player's feet.
        let seat = game.levels[other].players.get_mut("Player2").unwrap();
        seat.agent.session.player.on_ground = true;
        seat.agent.session.player.flying = false;
        seat.drawn_feet = pos - DVec3::X;
        game.update_audio(0.05, 1.0, false);
        let stone = crate::audio::block_sounds::play(Block::STONE, crate::audio::BlockCue::Step).unwrap().0;
        assert_eq!(ear.heard().iter().map(|s| (s.level, s.sound)).collect::<Vec<_>>(), [(there, Some(stone))]);

        // These ears coincide, but only the background eye is underwater.
        let eye = game.session.player.eye().floor().as_ivec3();
        game.levels[other].world.set_block(eye, Block::WATER);
        game.update_audio(0.0, 1.0, false);
        assert!(ear.rx.try_iter().any(|c| matches!(c, Command::Muffle(0.5))));
        game.levels[other].world.set_block(eye, Block::AIR);

        // A command at equal coordinates is one play per level. A play
        // for the controller alone must leave the host's source intact.
        let bell = NamedSound::new("minecraft:block.bell.use", 0);
        assert_eq!(game.play_named_sound(None, None, &bell), Ok(2));
        assert_eq!(ear.heard().iter().map(|s| s.level).collect::<Vec<_>>(), [here, there]);
        assert_eq!(game.play_named_sound(Some(id), None, &bell), Ok(1));
        assert_eq!(ear.heard().iter().map(|s| s.level).collect::<Vec<_>>(), [there]);
        game.stop_named_sound(Some(id), None, None);
        assert!(ear.rx.try_iter().any(|c| matches!(c, Command::Stop { level: Some(d), .. } if d == there)));
        game.audio.play(Sound::Click, Some(pos), 1.0, (1.0, 1.0));
        assert_eq!(ear.heard().iter().map(|s| s.level).collect::<Vec<_>>(), [here]);

        let cart = game.mobs.entities.spawn_cart(CartKind::Rideable, pos);
        let other_cart = game.levels[other].entities.spawn_cart(CartKind::Rideable, pos);
        assert_eq!(cart, other_cart);
        game.levels[other].players.get_mut("Player2").unwrap().agent.session.player.vehicle = Some(other_cart);
        // Profiles travelling or offline must not consume listening slots.
        for n in 0..MAX_VIEWS {
            game.split.follow.insert(0, format!("absent{n}"));
        }
        game.tick_sound_instances();
        let key = Instance::id(Kind::Minecart, u64::from(cart));
        assert!(game.sound_instances.iter().any(|i| i.id == (here, key)));
        assert!(game.sound_instances.iter().any(|i| i.id == (there, key)));
        let inside = Instance::id(Kind::RidingMinecart, u64::from(cart));
        assert!(game.sound_instances.iter().any(|i| i.id == (there, inside)));
        assert!(!game.sound_instances.iter().any(|i| i.id == (here, inside)));

        // A LAN snapshot still carries the local ID. The receiver supplies
        // the dimension of the level the snapshot belongs to.
        game.with_level(other, |g| {
            let wire = lan_loops(&g.lan_world_instances(), pos);
            assert_eq!(wire[0].as_array().unwrap().len(), 9);
            g.apply_lan_sound_instances(&wire);
            assert_eq!(g.sound_instances[0].id, (there, key));
        });

        // A player in a level without a local view still hears its LAN
        // tap. That level's entities no longer take local mixer slots.
        let seat = game.levels[other].players.get_mut("Player2").unwrap();
        seat.agent.session.player.vehicle = None;
        seat.agent.session.player.fall_flying = true;
        game.tick_sound_instances();
        assert_eq!(game.levels[other].players["Player2"].elytra_sound.time, Some(1));
        game.split.follow.clear();
        game.update_audio(0.0, 1.0, false);
        game.with_level(other, |g| g.audio.play(Sound::Click, Some(pos), 1.0, (1.0, 1.0)));
        assert!(ear.heard().is_empty());
        assert_eq!(game.levels[other].tap.as_ref().unwrap().len(), 3);
        game.tick_sound_instances();
        assert_eq!(game.levels[other].players["Player2"].elytra_sound.time, None);
        assert!(game.sound_instances.iter().all(|i| i.id.0 == here));
        // Closing the last extra view before another frame also removes
        // the ear at the next tick.
        game.split.follow.push("Player2".into());
        game.sync_listeners();
        assert!(game.audio.listens_to(there));
        game.split.follow.clear();
        game.tick();
        assert!(!game.audio.listens_to(there));
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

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

    /// v1.2 Track 5 (FOO-04b, UX-02): the loops a player's own client
    /// starts, as a LAN guest plays them from its replicas: a cart's
    /// inside sound from the cart's velocity, a happy ghast's riding sound
    /// from the replica's step since the last snapshot, and the glide's
    /// wind, silent for 20 ticks.
    #[test]
    fn a_guests_own_riding_and_gliding_loops() {
        use std::sync::Arc;
        use voxelcraft::world::{World, terrain::Generator};
        let world = World::new_headless(Arc::new(Generator::new(1)), Default::default(), 1);
        let mut entities = crate::entity::Entities::new(1);
        let mut player = voxelcraft::player::Player::new(DVec3::new(0.5, 80.0, 0.5));
        let mut elytra = ElytraSound::default();
        let run =
            |entities: &crate::entity::Entities, player: &voxelcraft::player::Player, elytra: &mut ElytraSound| {
                let mut wanted = Vec::new();
                let own = Own { world: &world, entities, id: PlayerId::HOST, player, dead: false, replica: true };
                own_sound_instances(own, elytra, &mut wanted);
                wanted
            };
        assert!(run(&entities, &player, &mut elytra).is_empty(), "nothing while walking");

        // In a cart rolling at 0.4 blocks a tick: `MINECART_INSIDE` at 0.75 × 0.4,
        // heard without distance, its underwater twin silent.
        let cart = entities.spawn_cart(crate::entity::minecart::CartKind::Rideable, DVec3::new(0.5, 80.0, 0.5));
        entities.cart_mut(cart).unwrap().vel = DVec3::new(8.0, 0.0, 0.0);
        player.vehicle = Some(cart);
        let loops = run(&entities, &player, &mut elytra);
        let inside = loops.iter().find(|i| i.id.1 == Instance::id(Kind::RidingMinecart, u64::from(cart))).unwrap();
        assert!((inside.volume - 0.3).abs() < 1e-6 && !inside.linear, "{inside:?}");
        let under = loops.iter().find(|i| i.id.1 == Instance::id(Kind::RidingMinecartUnderwater, u64::from(cart)));
        assert_eq!(under.map(|i| i.volume), Some(0.0));

        // On a happy ghast replica that moved 0.2 blocks since the last snapshot.
        let mut ghast = crate::entity::Mob::new(MobKind::HappyGhast, DVec3::new(0.0, 90.0, 0.0), 0.0);
        ghast.uid = 7;
        ghast.previous_pos = ghast.pos - DVec3::new(0.2, 0.0, 0.0);
        entities.mobs.push(ghast);
        player.vehicle = Some(7 | voxelcraft::entity::mounts::MOB_VEHICLE);
        let loops = run(&entities, &player, &mut elytra);
        let id = Instance::id(Kind::RidingEntity, u64::from(7 | voxelcraft::entity::mounts::MOB_VEHICLE));
        let riding = loops.iter().find(|i| i.id.1 == id).unwrap();
        assert!((riding.volume - 1.0).abs() < 1e-5 && !riding.linear, "5 × 0.2: {riding:?}");

        // Gliding: the wind starts silent and fades in after 20 ticks.
        player.vehicle = None;
        player.fall_flying = true;
        player.vel = DVec3::new(40.0, 0.0, 0.0);
        let volumes: Vec<f32> = (0..40)
            .map(|_| {
                run(&entities, &player, &mut elytra)
                    .iter()
                    .find(|i| i.sound == Sound::Flight(voxelcraft::content::fireworks::Cue::ElytraFlying))
                    .unwrap()
                    .volume
            })
            .collect();
        assert_eq!(volumes[18], 0.0);
        assert!(volumes[30] > 0.0 && volumes[39] > volumes[30], "{volumes:?}");
        player.fall_flying = false;
        assert!(run(&entities, &player, &mut elytra).is_empty(), "stops once the glide ends after 20 ticks");
    }

    #[test]
    fn riding_volume_is_clamped_lerp() {
        assert_eq!(riding_volume(0.005, 1.0, 5.0, false), 0.0);
        assert_eq!(riding_volume(0.5, 1.0, 5.0, false), 2.5);
        assert_eq!(riding_volume(0.5, 1.0, 5.0, true), 0.0);
        assert_eq!(riding_volume(3.0, 0.75, 1.0, false), 0.75);
    }
}
