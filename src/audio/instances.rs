//! R18: Java's `TickableSoundInstance`s. A sound instance keeps playing
//! from one tick to the next, following its entity, with the volume and
//! pitch its `tick` sets, until it stops: the bees' flying and aggressive
//! loops, the guardian's beam, minecarts rolling and being ridden, the
//! elytra's wind, riding a happy ghast or a nautilus, and the sniffer's
//! digging.
//!
//! The game builds the list of instances it wants playing once a tick
//! (`Game::tick_sound_instances`) and hands it to [`Audio::tick_instances`],
//! which starts the new ones, sends every playing one its tick, and stops
//! those no longer wanted. The mixer plays them from fixed slots
//! ([`super::mixer::MAX_INSTANCES`]); neither side allocates per tick.

use glam::DVec3;

use super::mixer::{Command, LevelId, MAX_INSTANCES};
use super::{Audio, Bank, Sound, SoundSource, Synth};
use crate::world::terrain::Dimension;

/// Which of Java's sound instance classes an instance is: with its owner's
/// id, it names the instance from tick to tick.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// `BeeFlyingSoundInstance`.
    BeeFlying = 1,
    /// `BeeAggressiveSoundInstance`.
    BeeAggressive,
    /// `GuardianAttackSoundInstance`.
    Guardian,
    /// `MinecartSoundInstance`.
    Minecart,
    /// `RidingMinecartSoundInstance` (`MINECART_INSIDE`).
    RidingMinecart,
    /// `RidingMinecartSoundInstance` (`MINECART_INSIDE_UNDERWATER`).
    RidingMinecartUnderwater,
    /// `ElytraOnPlayerSoundInstance`.
    Elytra,
    /// `RidingEntitySoundInstance` (a happy ghast or a nautilus).
    RidingEntity,
    /// `SnifferSoundInstance`.
    Sniffer,
    /// Local biome loop. Never sent as an entity instance.
    Ambience,
}

/// One tick of a sound instance the game wants playing.
#[derive(Clone, Copy, Debug)]
pub struct Instance {
    /// The level and its local ID, the same every tick while it plays.
    pub id: LevelId,
    pub sound: Sound,
    pub source: SoundSource,
    pub pos: DVec3,
    /// Java's instance volume; `SoundEngine.calculateVolume` clamps it to 1.
    pub volume: f32,
    /// Java's instance pitch; `calculatePitch` clamps it to 0.5..2.
    pub pitch: f32,
    pub looping: bool,
    /// `Attenuation.LINEAR` (heard to the sound's distance, times the
    /// starting volume when above 1) or `NONE` (heard anywhere).
    pub linear: bool,
    /// Whether it may begin this tick: a one-shot instance begins only on
    /// its entity's event (the sniffer's dig), and isn't begun again after
    /// it ends while it is still wanted.
    pub starts: bool,
}

impl Instance {
    /// The id of `kind`'s instance for the entity (or seat) `owner`.
    pub fn id(kind: Kind, owner: u64) -> u64 {
        (kind as u64) << 56 | (owner & ((1 << 56) - 1))
    }

    /// A looping instance heard to its sound's distance, which may begin
    /// at any tick.
    pub fn looping(
        level: Dimension,
        kind: Kind,
        owner: u64,
        sound: Sound,
        pos: DVec3,
        volume: f32,
        pitch: f32,
    ) -> Self {
        Instance {
            id: (level, Self::id(kind, owner)),
            sound,
            source: sound.source(),
            pos,
            volume,
            pitch,
            looping: true,
            linear: true,
            starts: true,
        }
    }
}

#[derive(Clone, Copy)]
struct Playing {
    id: LevelId,
    range: f32,
    linear: bool,
    /// The tick it was last wanted and kept.
    seen: u32,
    /// v1.8 Track 6: what `/stopsound` matches it by.
    sound: Sound,
    source: SoundSource,
    /// v1.8 Track 6: `/stopsound` stopped it. Java's instance is done, and
    /// its owner doesn't begin another while it goes on wanting one (a
    /// minecart's begins when the cart is added again, the elytra's when
    /// gliding starts again), so it stays silent until no longer wanted.
    silenced: bool,
}

/// [`Audio`]'s side of the sound instances.
pub(super) struct Instances {
    playing: [Option<Playing>; MAX_INSTANCES],
    /// Ticks run (`SoundEngine.tickCount`): looping instances refresh their
    /// caption every 10.
    ticks: u32,
    paused: bool,
}

impl Default for Instances {
    fn default() -> Self {
        Self { playing: [None; MAX_INSTANCES], ticks: 0, paused: false }
    }
}

impl Instances {
    /// v1.8 Track 6: `/stopsound` stops the playing instances of a
    /// category, of a sound, or of both (the mixer stops them sounding).
    pub(super) fn silence(&mut self, level: Dimension, source: Option<SoundSource>, sound: Option<Sound>) {
        for p in self.playing.iter_mut().flatten() {
            if level == p.id.0 && source.is_none_or(|s| s == p.source) && sound.is_none_or(|s| s == p.sound) {
                p.silenced = true;
            }
        }
    }

    fn find(&self, id: LevelId) -> Option<usize> {
        self.playing.iter().position(|p| p.is_some_and(|p| p.id == id))
    }

    pub(super) fn any(&self) -> bool {
        self.playing.iter().any(Option::is_some)
    }
}

/// The linear distance an instance starting at `volume` is heard to
/// (`Sound.getAttenuationDistance`: the sound's distance times the volume
/// when above 1).
fn range(sound: Sound, volume: f32) -> f32 {
    sound.java_range() / sound.java_loudness().max(1.0) * volume.max(1.0)
}

/// A rough loudness of `inst` at the nearest ear, to choose which to keep
/// when more are wanted than fit: 0 out of range.
fn loudness(inst: &Instance, range: f32, linear: bool, ears: &[(Dimension, DVec3)]) -> f32 {
    let volume = inst.volume.clamp(0.0, 1.0);
    let mut matching = ears.iter().filter(|(level, _)| *level == inst.id.0);
    if !linear {
        return if matching.next().is_some() { volume.max(1e-3) } else { 0.0 };
    }
    let nearest = matching.map(|(_, e)| e.distance(inst.pos) as f32).fold(f32::INFINITY, f32::min);
    if nearest >= range {
        return 0.0;
    }
    volume.max(1e-3) * (1.0 - nearest / range)
}

impl Audio {
    /// R18: one tick of the sound instances (`SoundEngine.tickInGameSound`
    /// for the ticking sounds): `wanted` is every instance the game wants
    /// playing this tick. New ones begin (and caption), playing ones take
    /// their volume, pitch and position, and those no longer wanted stop. A
    /// looping one with some volume refreshes its caption every 10 ticks.
    /// When more are wanted than the mixer has slots, the loudest at the
    /// nearest ear play (those already playing count half again). `wanted`
    /// is reordered.
    pub fn tick_instances(&mut self, wanted: &mut [Instance]) {
        // A level nobody is in ticking (v1.0 final F11) plays nothing and
        // leaves the attended level's instances as they are.
        if self.suppressed {
            return;
        }
        self.instances.ticks = self.instances.ticks.wrapping_add(1);
        let tick = self.instances.ticks;
        if self.tx.is_none() {
            self.instances.playing = [None; MAX_INSTANCES];
            return;
        }
        let score = |s: &Self, inst: &Instance| {
            let (range, linear, bonus) = match s.instances.find(inst.id).and_then(|i| s.instances.playing[i]) {
                Some(p) => (p.range, p.linear, 1.5),
                None if inst.starts => (range(inst.sound, inst.volume), inst.linear, 1.0),
                None => return 0.0,
            };
            loudness(inst, range, linear, &s.listeners[..s.listener_count]) * bonus
        };
        wanted.sort_unstable_by(|a, b| score(self, b).total_cmp(&score(self, a)));
        let kept = wanted.iter().take(MAX_INSTANCES).take_while(|inst| score(self, inst) > 0.0).count();
        let wanted = &wanted[..kept];
        // Playing ones take their tick; those not kept stop; then new ones begin.
        for inst in wanted {
            let Some(i) = self.instances.find(inst.id) else { continue };
            let Some(p) = self.instances.playing[i].as_mut() else { continue };
            p.seen = tick;
            if p.silenced {
                continue;
            }
            let range = if p.linear { p.range } else { 1.0e6 };
            self.send(Command::Instance {
                id: inst.id,
                sound: inst.sound,
                variant: 0,
                gain: inst.volume.clamp(0.0, 1.0),
                pitch: inst.pitch,
                source: inst.source,
                pos: Some(inst.pos.as_vec3().to_array()),
                range,
                looping: inst.looping,
                start: false,
            });
            if inst.looping && inst.volume > 0.0 && tick.is_multiple_of(10) {
                self.caption_instance(inst);
            }
        }
        for slot in 0..MAX_INSTANCES {
            if let Some(p) = self.instances.playing[slot]
                && p.seen != tick
            {
                self.instances.playing[slot] = None;
                self.send(Command::StopInstance(p.id));
            }
        }
        for inst in wanted {
            if self.instances.find(inst.id).is_some() || !inst.starts {
                continue;
            }
            let Some(slot) = self.instances.playing.iter().position(Option::is_none) else { break };
            if Bank::lazy(inst.sound) && !self.bank.is_ready(inst.sound) {
                self.request(Synth { sound: inst.sound, play: None });
                continue;
            }
            let range_blocks = range(inst.sound, inst.volume);
            self.instances.playing[slot] = Some(Playing {
                id: inst.id,
                range: range_blocks,
                linear: inst.linear,
                seen: tick,
                sound: inst.sound,
                source: inst.source,
                silenced: false,
            });
            let variant = self.rng.next_u32();
            self.send(Command::Instance {
                id: inst.id,
                sound: inst.sound,
                variant,
                gain: inst.volume.clamp(0.0, 1.0),
                pitch: inst.pitch,
                source: inst.source,
                pos: Some(inst.pos.as_vec3().to_array()),
                range: if inst.linear { range_blocks } else { 1.0e6 },
                looping: inst.looping,
                start: true,
            });
            // `SoundEngine.play` captions it as it begins, even silently.
            self.caption_instance(inst);
        }
    }

    fn caption_instance(&mut self, inst: &Instance) {
        if inst.id.0 == self.listeners[0].0 && self.show_subtitles && !self.muted {
            let time = self.clock.elapsed().as_secs_f64();
            self.subtitles.play(inst.sound, inst.pos, false, inst.volume, time);
        }
    }

    /// R18: stops every sound instance (leaving a world, or nothing to hear).
    pub fn stop_instances(&mut self) {
        if self.instances.any() {
            self.instances.playing = [None; MAX_INSTANCES];
            self.send(Command::StopInstances);
        }
    }

    /// R18: the pause screen pauses the sound instances and resuming
    /// resumes them (`SoundEngine.pause`/`resume`).
    pub fn pause_instances(&mut self, paused: bool) {
        if self.instances.paused != paused {
            self.instances.paused = paused;
            self.send(Command::PauseInstances(paused));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_screen_selects_instances_and_stops_by_level() {
        let (here, there) = (Dimension::Overworld, Dimension::Nether);
        let mut audio = Audio::silent();
        let (tx, rx) = crossbeam_channel::bounded(16);
        audio.tx = Some(tx);
        audio.bank = std::sync::Arc::new(Bank::uniform(vec![0.25; 32]));
        let mut a = Instance::looping(here, Kind::Minecart, 7, Sound::Click, DVec3::ZERO, 1.0, 1.0);
        let b = Instance::looping(there, Kind::Minecart, 7, Sound::Click, DVec3::ZERO, 1.0, 1.0);
        let mut untracked = b;
        untracked.linear = false;
        assert_eq!(loudness(&untracked, 16.0, false, &[(here, DVec3::ZERO)]), 0.0);
        let host = crate::player::Player::new(DVec3::ZERO);
        let guest = crate::player::Player::new(DVec3::X * 100.0);
        audio.listen([(here, &host), (there, &guest)]);
        assert!(matches!(rx.try_recv(), Ok(Command::Listeners { count: 2, .. })));
        audio.tick_instances(&mut [a, b]);
        assert!(matches!(rx.try_recv(), Ok(Command::Instance { id, start: true, .. }) if id == a.id));
        assert!(rx.is_empty(), "the Nether cart is far from its own listener");

        audio.listen([(here, &host), (there, &host)]);
        assert!(matches!(rx.try_recv(), Ok(Command::Listeners { count: 2, .. })));
        audio.tick_instances(&mut [a, b]);
        assert!(matches!(rx.try_recv(), Ok(Command::Instance { id, start: false, .. }) if id == a.id));
        assert!(matches!(rx.try_recv(), Ok(Command::Instance { id, start: true, .. }) if id == b.id));
        audio.stop(None, None);
        assert!(matches!(rx.try_recv(), Ok(Command::Stop { level: Some(d), .. }) if d == here));
        audio.tick_instances(&mut [a, b]);
        assert!(matches!(rx.try_recv(), Ok(Command::Instance { id, start: false, .. }) if id == b.id));
        assert!(rx.is_empty(), "only the host's cart was silenced");

        a.pos = DVec3::X * 100.0;
        audio.tick_instances(&mut [a, b]);
        assert!(matches!(rx.try_recv(), Ok(Command::Instance { id, .. }) if id == b.id));
        assert!(matches!(rx.try_recv(), Ok(Command::StopInstance(id)) if id == a.id));
        assert!(rx.is_empty());
    }

    /// v1.8 Track 6: `/stopsound` silences the matching instances for as
    /// long as they stay wanted (Java's stopped instance isn't begun again).
    #[test]
    fn stopsound_silences_matching_instances() {
        let mut instances = Instances::default();
        let playing = |id, sound, source| Playing {
            id: (Dimension::default(), id),
            range: 16.0,
            linear: true,
            seen: 0,
            sound,
            source,
            silenced: false,
        };
        instances.playing[0] = Some(playing(1, Sound::Click, SoundSource::Neutral));
        instances.playing[1] = Some(playing(2, Sound::Thunder, SoundSource::Neutral));
        instances.playing[2] = Some(playing(3, Sound::Click, SoundSource::Players));
        let silenced = |i: &Instances| i.playing.iter().flatten().map(|p| p.silenced).collect::<Vec<_>>();
        instances.silence(Dimension::default(), Some(SoundSource::Neutral), Some(Sound::Click));
        assert_eq!(silenced(&instances), [true, false, false]);
        instances.silence(Dimension::default(), None, Some(Sound::Thunder));
        assert_eq!(silenced(&instances), [true, true, false]);
        instances.silence(Dimension::default(), Some(SoundSource::Players), None);
        assert_eq!(silenced(&instances), [true, true, true]);
    }
}
