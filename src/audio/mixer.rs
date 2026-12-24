//! Real-time mixer. Runs inside the audio device callback: drains game
//! commands from a bounded lock-free channel, mixes up to [`STATIC_CHANNELS`]
//! resampled, panned and distance-attenuated voices and sound instances
//! (together, as Java's static channel pool) plus the ambient loops,
//! then applies the underwater low-pass, master gain and a peak limiter. Every
//! voice, loop and the music stream is scaled by its sound category's volume
//! (see [`SoundSource`]), smoothed per block so sliders can move while sounds
//! play.
//!
//! Nothing here allocates or locks after construction: voices index into the
//! shared [`Bank`] (whose lazily synthesized buffers are set once, by another
//! thread, and read without locking), and all scratch space is fixed-size.

use std::sync::Arc;

use crate::world::terrain::Dimension;
use crossbeam_channel::Receiver;

use super::dsp::{OnePole, RATE};
use super::sounds::{Bank, Sound};
use super::source::SoundSource;

/// v1.2 Track 7: Java's static channel pool (`Library.init`): OpenAL Soft's
/// 255 mono sources (`ALC_MONO_SOURCES`, attribute 4112) less the
/// streaming pool's `clamp(sqrt(255), 2, 8)` = 8, `clamp(247, 8, 255)`.
/// One-shot voices and sound instances share it, as every Java
/// `SoundInstance` takes a static channel (`ChannelAccess.createHandle(Pool.STATIC)`);
/// music has its own stream. A sound played while all of them are busy
/// doesn't start (`SoundEngine.play`'s `NOT_STARTED`), as Java's
/// `CountingChannelPool.acquire` returns none.
pub const STATIC_CHANNELS: usize = 247;
pub const MAX_VOICES: usize = STATIC_CHANNELS;
/// R18: sound instances (Java's `TickableSoundInstance`s: loops that follow
/// their entity) playing at once: v1.2 Track 7, as many as the static
/// channels, which they share with the one-shot voices.
pub const MAX_INSTANCES: usize = STATIC_CHANNELS;
/// Frames mixed per inner block; gains ramp linearly across a block.
const BLOCK: usize = 256;
/// Extra split-screen listeners besides the host.
pub const MAX_OTHERS: usize = 3;
/// Largest left/right pan, so nothing is ever fully in one ear.
const MAX_PAN: f32 = 0.75;
const LIMIT: f32 = 0.9;

/// v1.13 Track 4: what `/stopsound` knows a playing sound by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// The event of one of the game's sounds.
    Own(Sound),
    /// An event only the resource packs have ([`super::pack::PackSounds::named`]).
    Named(u32),
}

impl From<Sound> for Event {
    fn from(sound: Sound) -> Self {
        Event::Own(sound)
    }
}

/// One split-screen listener, including the level its coordinates belong to.
#[derive(Clone, Copy, Debug, Default)]
pub struct Ear {
    pub level: Dimension,
    pub pos: [f32; 3],
    pub yaw: f32,
}

/// An entity ID or a block position is only unique within its level.
pub type LevelId = (Dimension, u64);

#[derive(Clone, Copy, Debug)]
pub enum Command {
    Play {
        level: Dimension,
        sound: Sound,
        /// Random number used to pick the variant.
        variant: u32,
        gain: f32,
        pitch: f32,
        /// The category whose volume scales this sound.
        source: SoundSource,
        /// World position, or `None` for sounds at the listener (UI, own
        /// footsteps).
        pos: Option<[f32; 3]>,
        /// v1.0 second gap round R16: Java's range for this play in blocks,
        /// or 0 for the sound's own ([`Sound::java_range`]); a play louder
        /// than 1 carries farther.
        range: f32,
        /// v1.13 Track 4: the event it plays for, when not its own.
        event: Option<Event>,
    },
    /// Replace all ears at once so a dropped command can't leave a mix of
    /// old and new levels after a trip. The host is first.
    Listeners { count: u8, ears: [Ear; MAX_OTHERS + 1] },
    /// A category's volume, 0..1 (Master up to 2). The mixer multiplies the
    /// master volume and the sound's category on every sound.
    Volume(SoundSource, f32),
    /// Low-pass the whole mix, 0..1: the share of split-screen players
    /// whose head is underwater.
    Muffle(f32),
    /// Target levels of the wind, cave and rain loops, 0..1.
    Ambience { wind: f32, cave: f32, rain: f32 },
    /// R18: one tick of a sound instance (Java's `TickableSoundInstance`):
    /// its volume, pitch and position for this tick. `start` begins it (a
    /// variant picked with `variant`); without it an instance the mixer
    /// doesn't have is begun only if it loops (its start was dropped), so a
    /// one-shot instance that has finished stays finished.
    Instance {
        id: LevelId,
        sound: Sound,
        variant: u32,
        gain: f32,
        pitch: f32,
        source: SoundSource,
        pos: Option<[f32; 3]>,
        /// Linear range in blocks, set when the instance starts.
        range: f32,
        looping: bool,
        start: bool,
    },
    /// R18: stops a sound instance (it fades over one block).
    StopInstance(LevelId),
    /// R18: stops every sound instance (leaving a world).
    StopInstances,
    /// v1.7 Track 6: `/stopsound` (`SoundEngine.stop`): the voices and
    /// sound instances of a category, of a sound, or of both; every one
    /// without either. v1.8 Track 6: a resource pack's file stops with the
    /// event it played for, and a pack's records with a stop of every
    /// sound or of the records category.
    Stop {
        /// A resource reload stops sounds in every level.
        level: Option<Dimension>,
        source: Option<SoundSource>,
        sound: Option<Event>,
    },
    /// R18: pauses (true) or resumes the sound instances, as Java's
    /// `SoundEngine.pause` does for the pause screen.
    PauseInstances(bool),
    /// v1.10 Track 2 (UX-03b): Directional Audio on or off ([`binaural`]).
    Directional(bool),
    /// v1.6 Track 4 (DEF-05): plays a resource pack's sound, buffer `buf`
    /// of the pack buffers of apply `generation` (see
    /// [`Mixer::with_pack_sounds`]); a play of an older apply is dropped.
    PlayPack {
        level: Dimension,
        buf: u16,
        generation: u32,
        gain: f32,
        pitch: f32,
        source: SoundSource,
        pos: Option<[f32; 3]>,
        range: f32,
        /// v1.8 Track 6: the event it plays for, which `/stopsound` names.
        event: Event,
    },
}

/// v1.6 Track 4: a resource pack apply's decoded sounds, with its generation.
pub type PackBuffers = (u32, Arc<Vec<Vec<f32>>>);

/// v1.7 Track 4 (DEF-05): records a resource pack changes, streamed from
/// their own decoders ([`super::record`]).
pub enum RecordCommand {
    /// Plays `feed` at `pos` (`Records`, heard to `range` blocks).
    Start { id: LevelId, feed: super::record::Feed, gain: f32, pos: [f32; 3], range: f32 },
    /// v1.13 Track 4: plays `feed` for an event named by a command, in its
    /// category; `None` at the listener.
    Play {
        level: Dimension,
        feed: super::record::Feed,
        gain: f32,
        source: SoundSource,
        pos: Option<[f32; 3]>,
        range: f32,
        event: Event,
    },
    /// v1.13 Track 4: `/stopsound` for those plays ([`Command::Stop`]). It
    /// comes this way so that one played after it isn't stopped with them.
    StopPlayed { level: Option<Dimension>, source: Option<SoundSource>, event: Option<Event> },
    /// Stops record `id` (it fades over one block).
    Stop(LevelId),
    /// Stops every record (leaving a world).
    StopAll,
}

/// The most records that play at once.
const MAX_RECORDS: usize = 8;

/// A playing record: its feed, resampled from [`RATE`] to the output.
struct Record {
    /// Its jukebox's ([`super::record::id`]).
    id: Option<LevelId>,
    feed: super::record::Feed,
    voice: Voice,
    /// The two samples the output lies between, and where.
    a: f32,
    b: f32,
    phase: f64,
    stopping: bool,
}

#[derive(Clone, Copy)]
struct Voice {
    level: Dimension,
    buf: u16,
    /// v1.6 Track 4: `buf` is one of the resource packs' buffers.
    pack: bool,
    /// v1.8 Track 6: a pack buffer's event (`/stopsound` names it).
    /// v1.13 Track 4: or one of the game's sounds' that plays for another.
    event: Option<Event>,
    pos: f64,
    step: f64,
    gain: f32,
    spatial: Option<[f32; 3]>,
    /// Java's linear range in blocks ([`Sound::java_range`]; v1.0 final
    /// Track F4 for horns and discs, v1.0 second gap round R16 for all).
    range: f32,
    source: u8,
    /// Gains applied at the end of the last block (ramp start).
    cur: (f32, f32),
    /// v1.10 Track 2: Directional Audio's per-ear delay and filters.
    ears: Ears,
}

/// v1.10 Track 2 (UX-03b): a voice's Directional Audio state: each ear's
/// delay behind the sound, in source samples, and its head-shadow filter.
#[derive(Clone, Copy, Default)]
struct Ears {
    delay: (f64, f64),
    lp: [OnePole; 2],
    /// The delays have been set once (they ramp from then on).
    primed: bool,
}

/// R18: a playing sound instance.
#[derive(Clone, Copy)]
struct Instance {
    id: LevelId,
    buf: u16,
    pos: f64,
    pitch: f32,
    gain: f32,
    spatial: Option<[f32; 3]>,
    range: f32,
    source: u8,
    looping: bool,
    /// Fading out over the next block, then freed.
    stopping: bool,
    cur: (f32, f32),
    ears: Ears,
}

impl Instance {
    fn voice(&self) -> Voice {
        Voice {
            level: self.id.0,
            buf: self.buf,
            pack: false,
            event: None,
            pos: self.pos,
            step: 1.0,
            gain: self.gain,
            spatial: self.spatial,
            range: self.range,
            source: self.source,
            cur: self.cur,
            ears: self.ears,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Loop {
    buf: u16,
    source: u8,
    pos: f64,
    gain: f32,
    target: f32,
}

/// v1.0 final Track F4: Java's `Attenuation.LINEAR` (OpenAL's linear
/// distance model with reference distance 0): full at the source, silent
/// at `range`.
pub fn linear_attenuation(dist: f32, range: f32) -> f32 {
    (1.0 - dist / range.max(1.0)).clamp(0.0, 1.0)
}

/// Left/right gains for a source at `rel` (source minus listener) heard by a
/// listener facing `yaw`. Centre is (1, 1); total power stays constant.
pub fn pan_gains(rel: [f32; 3], yaw: f32) -> (f32, f32) {
    let (s, c) = yaw.sin_cos();
    // Must match `Player::forward`/strafe: forward (cos, sin), right (-sin, cos).
    let (x, z) = (rel[0], rel[2]);
    let side = -s * x + c * z;
    let front = c * x + s * z;
    let horiz = (x * x + z * z).sqrt();
    // Sources within a block of the head (or straight above/below) stay centred.
    let pan = (side / horiz.max(1.0)).clamp(-1.0, 1.0) * MAX_PAN;
    // Slightly quieter behind the listener as a front/back cue.
    let behind = if horiz > 1e-3 { 0.9 + 0.1 * (front / horiz) } else { 1.0 };
    ((1.0 - pan).sqrt() * behind, (1.0 + pan).sqrt() * behind)
}

/// v1.10 Track 2 (UX-03b): Directional Audio's cues for a source at `rel`
/// heard by a listener facing `yaw`. Java's option turns on OpenAL Soft's
/// HRTF; the game's own mixer has no measured HRTF, so it models the three
/// cues one carries: the interaural time difference (Woodworth's spherical
/// head of 8.75 cm, up to about 0.66 ms in the far ear), the interaural
/// level difference, and the head's and outer ear's shadow (the far ear
/// low-passed down to 1.8 kHz at the side, both ears darker behind). Off,
/// the mixer pans as before ([`pan_gains`], Java's "Classic stereo sound").
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Binaural {
    /// Left and right gains; centre is (1, 1) and the power stays 2.
    pub gains: (f32, f32),
    /// How far each ear hears the sound after the other, in seconds.
    pub delay: (f32, f32),
    /// Each ear's low-pass cutoff, in Hz.
    pub cutoff: (f32, f32),
}

/// The head's radius in metres (blocks) and the speed of sound, for the
/// interaural time difference.
const HEAD_RADIUS: f32 = 0.0875;
const SPEED_OF_SOUND: f32 = 343.0;
/// An unshadowed ear's cutoff, the far ear's at the side, and the share
/// of both left directly behind.
const OPEN_EAR: f32 = 20_000.0;
const SHADOWED_EAR: f32 = 1_800.0;
const BEHIND_SHADE: f32 = 0.45;

/// [`Binaural`] cues for a source at `rel` (source minus ear).
pub fn binaural(rel: [f32; 3], yaw: f32) -> Binaural {
    let (s, c) = yaw.sin_cos();
    let (x, y, z) = (rel[0], rel[1], rel[2]);
    // As `pan_gains`: forward (cos, sin), right (-sin, cos).
    let side = -s * x + c * z;
    let front = c * x + s * z;
    // Sources within a block of the head lean less to either side.
    let dist = (x * x + y * y + z * z).sqrt().max(1.0);
    let lateral = (side / dist).clamp(-1.0, 1.0);
    let ahead = (front / dist).clamp(-1.0, 1.0);
    let theta = lateral.abs().asin();
    let itd = HEAD_RADIUS / SPEED_OF_SOUND * (theta + theta.sin());
    let (near, far) = (1.0 + 0.25 * lateral.abs(), 1.0 - 0.45 * lateral.abs());
    let k = (2.0 / (near * near + far * far)).sqrt();
    let behind = 1.0 + (BEHIND_SHADE - 1.0) * (-ahead).max(0.0);
    let near_fc = OPEN_EAR * behind;
    let far_fc = OPEN_EAR * (SHADOWED_EAR / OPEN_EAR).powf(lateral.abs()) * behind;
    if lateral >= 0.0 {
        // On the right: the left ear is the far one.
        Binaural { gains: (far * k, near * k), delay: (itd, 0.0), cutoff: (far_fc, near_fc) }
    } else {
        Binaural { gains: (near * k, far * k), delay: (0.0, itd), cutoff: (near_fc, far_fc) }
    }
}

/// Current left/right gains of a voice for the given listener, with its
/// [`Binaural`] cues when Directional Audio is on and the voice has a place.
fn voice_gains(v: &Voice, listener: [f32; 3], yaw: f32, directional: bool) -> ((f32, f32), Option<Binaural>) {
    let Some(p) = v.spatial else { return ((v.gain, v.gain), None) };
    let rel = [p[0] - listener[0], p[1] - listener[1], p[2] - listener[2]];
    let dist = (rel[0] * rel[0] + rel[1] * rel[1] + rel[2] * rel[2]).sqrt();
    let fall = linear_attenuation(dist, v.range);
    let a = fall * v.gain;
    if directional {
        let b = binaural(rel, yaw);
        return ((b.gains.0 * a, b.gains.1 * a), Some(b));
    }
    let (l, r) = pan_gains(rel, yaw);
    ((l * a, r * a), None)
}

/// Choose the loudest ear in the source level, keeping the first ear on
/// ties. Even unattenuated sounds need a listener in their level.
fn heard(v: &Voice, ears: &[Ear], directional: bool) -> Option<((f32, f32), Option<Binaural>)> {
    let mut matching = ears.iter().filter(|ear| ear.level == v.level);
    let first = matching.next()?;
    let mut best = voice_gains(v, first.pos, first.yaw, directional);
    for ear in matching {
        let g = voice_gains(v, ear.pos, ear.yaw, directional);
        if g.0.0.max(g.0.1) > best.0.0.max(best.0.1) {
            best = g;
        }
    }
    Some(best)
}

/// v1.10 Track 2: sets `ears`' filters for this block and returns each
/// ear's delay at the block's start and its change per output sample, in
/// source samples (a voice reads its buffer `step` samples per output
/// sample).
fn steer_ears(ears: &mut Ears, b: &Binaural, step: f64, out_rate: f32, n: usize) -> ((f64, f64), (f64, f64)) {
    let nyquist = 0.45 * out_rate;
    for (lp, fc) in ears.lp.iter_mut().zip([b.cutoff.0, b.cutoff.1]) {
        lp.a = if fc >= nyquist { 1.0 } else { OnePole::coef(fc, out_rate) };
    }
    let rate = out_rate as f64 * step;
    let target = (b.delay.0 as f64 * rate, b.delay.1 as f64 * rate);
    if !ears.primed {
        ears.delay = target;
        ears.primed = true;
    }
    let start = ears.delay;
    let per = 1.0 / n.max(1) as f64;
    ears.delay = target;
    (start, ((target.0 - start.0) * per, (target.1 - start.1) * per))
}

/// A buffer read at fractional `p`: silence before the start (or, looping,
/// the end), and a loop's end running on into its start.
#[inline]
fn read_at(buf: &[f32], p: f64, looping: bool) -> f32 {
    let len = buf.len();
    let p = if p < 0.0 {
        if !looping || len < 2 {
            return 0.0;
        }
        p + len as f64
    } else {
        p
    };
    let idx = p as usize;
    if idx >= len {
        return 0.0;
    }
    let next = if idx + 1 < len {
        idx + 1
    } else if looping {
        0
    } else {
        return buf[idx];
    };
    let frac = (p - idx as f64) as f32;
    buf[idx] + (buf[next] - buf[idx]) * frac
}

pub struct Mixer {
    bank: Arc<Bank>,
    rx: Receiver<Command>,
    out_rate: f32,
    voices: [Option<Voice>; MAX_VOICES],
    last_variant: [u16; Sound::COUNT],
    ears: [Ear; MAX_OTHERS + 1],
    ear_count: usize,
    music: Option<voxelcraft::music::MusicReader>,
    /// Each category's volume: where it is heading and where it is now
    /// (smoothed so dragging a slider doesn't click). Master is index 0 and
    /// applies to the whole mix at the end; the rest scale their own voices.
    volume_target: [f32; SoundSource::COUNT],
    volume: [f32; SoundSource::COUNT],
    muffle: f32,
    muffle_target: f32,
    lp: [OnePole; 4],
    limiter: f32,
    ambient: [Loop; 3],
    /// R18: the sound instances, and whether they are paused.
    instances: [Option<Instance>; MAX_INSTANCES],
    instances_paused: bool,
    /// v1.10 Track 2 (UX-03b): Directional Audio.
    directional: bool,
    /// v1.6 Track 4: the resource packs' decoded sounds and their apply's
    /// generation, replaced from `pack_rx`.
    pack: PackBuffers,
    pack_rx: Option<Receiver<PackBuffers>>,
    /// v1.7 Track 4: the playing records, and where they arrive.
    records: Vec<Record>,
    records_rx: Option<Receiver<RecordCommand>>,
    left: [f32; BLOCK],
    right: [f32; BLOCK],
}

impl Mixer {
    pub fn new(bank: Arc<Bank>, rx: Receiver<Command>, out_rate: f32, master: f32) -> Self {
        let loop_buf = |s: Sound| bank.variants(s).0 as u16;
        let ambient = [Sound::Wind, Sound::Cave, Sound::Rain].map(|s| Loop {
            buf: loop_buf(s),
            source: s.source().index() as u8,
            ..Default::default()
        });
        let mut volume = [1.0; SoundSource::COUNT];
        volume[SoundSource::Master.index()] = master;
        Self {
            bank,
            rx,
            out_rate,
            voices: [None; MAX_VOICES],
            last_variant: [u16::MAX; Sound::COUNT],
            ears: [Ear::default(); MAX_OTHERS + 1],
            ear_count: 1,
            music: None,
            volume_target: volume,
            volume,
            muffle: 0.0,
            muffle_target: 0.0,
            lp: [OnePole::default(); 4],
            limiter: 1.0,
            ambient,
            instances: [None; MAX_INSTANCES],
            instances_paused: false,
            directional: false,
            pack: (0, Arc::new(Vec::new())),
            pack_rx: None,
            records: Vec::with_capacity(MAX_RECORDS),
            records_rx: None,
            left: [0.0; BLOCK],
            right: [0.0; BLOCK],
        }
    }

    /// v1.0 R17b: the output's sample rate, when the sound Device changes.
    /// Sounds already playing keep the step they started with.
    pub fn set_out_rate(&mut self, out_rate: f32) {
        self.out_rate = out_rate;
    }

    pub fn with_music(mut self, music: voxelcraft::music::MusicReader) -> Self {
        self.music = Some(music);
        self
    }

    /// v1.6 Track 4 (DEF-05): where the resource packs' sounds arrive when
    /// packs are applied.
    pub fn with_pack_sounds(mut self, rx: Receiver<PackBuffers>) -> Self {
        self.pack_rx = Some(rx);
        self
    }

    /// v1.7 Track 4 (DEF-05): where records a resource pack changes arrive.
    pub fn with_records(mut self, rx: Receiver<RecordCommand>) -> Self {
        self.records_rx = Some(rx);
        self
    }

    /// v1.7 Track 4: starts and stops records.
    fn take_records(&mut self) {
        let Some(rx) = &self.records_rx else { return };
        while let Ok(cmd) = rx.try_recv() {
            let start = match cmd {
                RecordCommand::Start { id, feed, gain, pos, range } => {
                    // A jukebox plays one record: a new one replaces it.
                    for r in self.records.iter_mut().filter(|r| r.id == Some(id)) {
                        r.stopping = true;
                    }
                    Some((id.0, Some(id), feed, gain, SoundSource::Records, Some(pos), range, None))
                }
                RecordCommand::Play { level, feed, gain, source, pos, range, event } => {
                    Some((level, None, feed, gain, source, pos, range, Some(event)))
                }
                RecordCommand::StopPlayed { level, source, event } => {
                    for r in self.records.iter_mut().filter(|r| r.id.is_none()) {
                        let v = &r.voice;
                        if level.is_none_or(|d| d == v.level)
                            && source.is_none_or(|s| s.index() as u8 == v.source)
                            && (event.is_none() || event == v.event)
                        {
                            r.stopping = true;
                        }
                    }
                    None
                }
                RecordCommand::Stop(id) => {
                    for r in self.records.iter_mut().filter(|r| r.id == Some(id)) {
                        r.stopping = true;
                    }
                    None
                }
                RecordCommand::StopAll => {
                    for r in &mut self.records {
                        r.stopping = true;
                    }
                    None
                }
            };
            let Some((level, id, feed, gain, source, pos, range, event)) = start else { continue };
            if self.records.len() >= MAX_RECORDS || gain.is_nan() {
                continue;
            }
            let voice = Voice {
                level,
                buf: 0,
                pack: false,
                event,
                pos: 0.0,
                step: 1.0,
                gain: gain.clamp(0.0, 1.0),
                spatial: pos,
                range: range.max(1.0),
                source: source.index() as u8,
                cur: (0.0, 0.0),
                ears: Ears::default(),
            };
            self.records.push(Record { id, feed, voice, a: 0.0, b: 0.0, phase: 0.0, stopping: false });
        }
    }

    /// v1.6 Track 4: takes the newest pack sounds; voices playing the old
    /// ones stop.
    fn take_pack_sounds(&mut self) {
        let Some(rx) = &self.pack_rx else { return };
        let mut newest = None;
        while let Ok(p) = rx.try_recv() {
            newest = Some(p);
        }
        if let Some(p) = newest {
            for v in &mut self.voices {
                if v.is_some_and(|v| v.pack) {
                    *v = None;
                }
            }
            self.pack = p;
        }
    }

    /// v1.2 Track 7: the static channels in use: one-shot voices and sound
    /// instances, fading ones included (Java frees a channel when its
    /// source stops).
    fn channels_used(&self) -> usize {
        self.voices.iter().filter(|v| v.is_some()).count() + self.instances.iter().filter(|i| i.is_some()).count()
    }

    #[cfg(test)]
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.is_some()).count()
    }

    /// The records and streamed sounds playing (not fading out).
    #[cfg(test)]
    pub fn active_records(&self) -> usize {
        self.records.iter().filter(|r| !r.stopping).count()
    }

    /// R18: the sound instances playing (not fading out).
    #[cfg(test)]
    pub fn active_instances(&self) -> usize {
        self.instances.iter().flatten().filter(|i| !i.stopping).count()
    }

    /// Fills an interleaved output buffer with `channels` channels.
    pub fn render(&mut self, out: &mut [f32], channels: usize) {
        self.take_pack_sounds();
        self.take_records();
        while let Ok(cmd) = self.rx.try_recv() {
            self.apply(cmd);
        }
        let channels = channels.max(1);
        for chunk in out.chunks_mut(BLOCK * channels) {
            let frames = chunk.len() / channels;
            self.mix_block(frames);
            for (i, frame) in chunk.chunks_exact_mut(channels).enumerate() {
                let (l, r) = (self.left[i], self.right[i]);
                if channels == 1 {
                    frame[0] = 0.5 * (l + r);
                } else {
                    frame[0] = l;
                    frame[1] = r;
                    frame[2..].fill(0.0);
                }
            }
        }
    }

    pub fn apply(&mut self, cmd: Command) {
        match cmd {
            Command::Play { level, sound, variant, gain, pitch, source, pos, range, event } => {
                self.play(level, sound, variant, gain, pitch, source, pos, range, event)
            }
            Command::Listeners { count, ears } => {
                self.ears = ears;
                self.ear_count = (count as usize).min(ears.len());
            }
            Command::Volume(source, g) => {
                let max = if source == SoundSource::Master { 2.0 } else { 1.0 };
                if !g.is_nan() {
                    self.volume_target[source.index()] = g.clamp(0.0, max);
                }
            }
            Command::Muffle(amount) => self.muffle_target = amount.clamp(0.0, 1.0),
            Command::Ambience { wind, cave, rain } => {
                self.ambient[0].target = wind.clamp(0.0, 1.0);
                self.ambient[1].target = cave.clamp(0.0, 1.0);
                self.ambient[2].target = rain.clamp(0.0, 1.0);
            }
            Command::Instance { id, sound, variant, gain, pitch, source, pos, range, looping, start } => {
                self.instance(id, sound, variant, gain, pitch, source, pos, range, looping, start)
            }
            Command::StopInstance(id) => {
                for i in self.instances.iter_mut().flatten().filter(|i| i.id == id) {
                    i.stopping = true;
                }
            }
            Command::StopInstances => {
                for i in self.instances.iter_mut().flatten() {
                    i.stopping = true;
                }
            }
            Command::PauseInstances(paused) => self.instances_paused = paused,
            Command::Directional(on) => self.directional = on,
            Command::Stop { level, source, sound } => self.stop(level, source, sound),
            Command::PlayPack { level, buf, generation, gain, pitch, source, pos, range, event } => {
                self.play_pack(level, buf, generation, gain, pitch, source, pos, range, event)
            }
        }
    }

    /// v1.6 Track 4: a resource pack's sound, as [`Mixer::play`] plays the
    /// game's (Java's `SoundEngine.calculatePitch` keeps the pitch within
    /// 0.5 to 2).
    #[allow(clippy::too_many_arguments)]
    fn play_pack(
        &mut self,
        level: Dimension,
        buf: u16,
        generation: u32,
        gain: f32,
        pitch: f32,
        source: SoundSource,
        pos: Option<[f32; 3]>,
        range: f32,
        event: Event,
    ) {
        if generation != self.pack.0 || self.pack.1.get(buf as usize).is_none_or(|b| b.len() < 2) {
            return;
        }
        if gain.is_nan() || pitch.is_nan() || gain <= 0.0 {
            return;
        }
        let mut voice = Voice {
            level,
            buf,
            pack: true,
            event: Some(event),
            pos: 0.0,
            step: pitch.clamp(0.5, 2.0) as f64 * RATE as f64 / self.out_rate as f64,
            gain: gain.min(1.0),
            spatial: pos,
            range: range.max(1.0),
            source: source.index() as u8,
            cur: (0.0, 0.0),
            ears: Ears::default(),
        };
        let category = self.volume[source.index()];
        let Some((g, _)) = heard(&voice, &self.ears[..self.ear_count], self.directional) else { return };
        let g = (g.0 * category, g.1 * category);
        if g.0.max(g.1) < 1e-4 || self.channels_used() >= STATIC_CHANNELS {
            return;
        }
        voice.cur = g;
        let Some(slot) = self.voices.iter().position(Option::is_none) else { return };
        self.voices[slot] = Some(voice);
    }

    /// [`Command::Stop`].
    fn stop(&mut self, level: Option<Dimension>, source: Option<SoundSource>, sound: Option<Event>) {
        let bufs = sound.map(|e| match e {
            Event::Own(s) => {
                let (first, count) = self.bank.variants(s);
                first..first + count
            }
            Event::Named(_) => 0..0,
        });
        let hit = |v: &Voice| {
            level.is_none_or(|d| d == v.level)
                && source.is_none_or(|s| s.index() as u8 == v.source)
                && match (&bufs, v.event) {
                    (None, _) => true,
                    (Some(_), Some(event)) => sound == Some(event),
                    (Some(b), None) => !v.pack && b.contains(&(v.buf as usize)),
                }
        };
        for slot in &mut self.voices {
            if slot.as_ref().is_some_and(hit) {
                *slot = None;
            }
        }
        for i in self.instances.iter_mut().flatten() {
            if hit(&i.voice()) {
                i.stopping = true;
            }
        }
        // A pack's records name no game sound; what a command streamed
        // stops by [`RecordCommand::StopPlayed`].
        if sound.is_none() && source.is_none_or(|s| s == SoundSource::Records) {
            for r in self.records.iter_mut().filter(|r| r.id.is_some() && level.is_none_or(|d| d == r.voice.level)) {
                r.stopping = true;
            }
        }
    }

    /// R18: a sound instance's tick: updates the playing one with `id`, or
    /// begins it (see [`Command::Instance`]).
    #[allow(clippy::too_many_arguments)]
    fn instance(
        &mut self,
        id: LevelId,
        sound: Sound,
        variant: u32,
        gain: f32,
        pitch: f32,
        source: SoundSource,
        pos: Option<[f32; 3]>,
        range: f32,
        looping: bool,
        start: bool,
    ) {
        let gain = if gain.is_finite() { gain.clamp(0.0, 1.0) } else { 0.0 };
        // `SoundEngine.calculatePitch`: 0.5 to 2.
        let pitch = if pitch.is_finite() { pitch.clamp(0.5, 2.0) } else { 1.0 };
        if let Some(i) = self.instances.iter_mut().flatten().find(|i| i.id == id && !i.stopping) {
            i.gain = gain;
            i.pitch = pitch;
            i.spatial = pos;
            return;
        }
        if !start && !looping {
            return;
        }
        let (first, count) = self.bank.variants(sound);
        if count == 0 {
            return;
        }
        let buf = first + variant as usize % count;
        // A lazily synthesized sound waits until it's ready (`Audio::tick_instances`
        // asks for it), and a loop then starts on a later tick.
        if self.bank.buffers[buf].len() < 2 {
            return;
        }
        let instance = Instance {
            id,
            buf: buf as u16,
            pos: 0.0,
            pitch,
            gain,
            spatial: pos,
            range: if range > 0.0 { range } else { sound.java_range() },
            source: source.index() as u8,
            looping,
            stopping: false,
            cur: (0.0, 0.0),
            ears: Ears::default(),
        };
        // v1.2 Track 7: no free static channel, no instance (a looping one
        // begins on a later tick once one frees).
        if self.channels_used() >= STATIC_CHANNELS {
            return;
        }
        let Some(slot) = self.instances.iter().position(Option::is_none) else { return };
        self.instances[slot] = Some(instance);
    }

    #[allow(clippy::too_many_arguments)]
    fn play(
        &mut self,
        level: Dimension,
        sound: Sound,
        variant: u32,
        gain: f32,
        pitch: f32,
        source: SoundSource,
        pos: Option<[f32; 3]>,
        range: f32,
        event: Option<Event>,
    ) {
        let (start, count) = self.bank.variants(sound);
        if count == 0 || gain.is_nan() || pitch.is_nan() || gain <= 0.0 || pitch <= 0.0 {
            return;
        }
        // Pick a variant, never the same one twice in a row.
        let key = sound.key();
        let mut idx = (variant as usize % count) as u16;
        if count > 1 && idx == self.last_variant[key] {
            idx = (idx + 1) % count as u16;
        }
        // v1.0 Track 3: a lazily synthesized sound plays only once ready
        // (`Audio::play_in` routes its first use through the synthesis thread).
        if self.bank.buffers[start + idx as usize].len() < 2 {
            return;
        }
        self.last_variant[key] = idx;
        let mut voice = Voice {
            level,
            buf: start as u16 + idx,
            pack: false,
            event,
            pos: 0.0,
            step: pitch as f64 * RATE as f64 / self.out_rate as f64,
            gain,
            spatial: pos,
            range: if range > 0.0 { range } else { sound.java_range() },
            source: source.index() as u8,
            cur: (0.0, 0.0),
            ears: Ears::default(),
        };
        // A category turned right down takes no voice at all.
        let category = self.volume[source.index()];
        let Some((g, _)) = heard(&voice, &self.ears[..self.ear_count], self.directional) else { return };
        let g = (g.0 * category, g.1 * category);
        if g.0.max(g.1) < 1e-4 {
            return; // out of earshot
        }
        voice.cur = g;
        // v1.2 Track 7: Java's pool steals nothing: with every static
        // channel busy the new sound doesn't start.
        if self.channels_used() >= STATIC_CHANNELS {
            return;
        }
        let Some(slot) = self.voices.iter().position(Option::is_none) else { return };
        self.voices[slot] = Some(voice);
    }

    fn mix_block(&mut self, n: usize) {
        let (left, right) = (&mut self.left[..n], &mut self.right[..n]);
        left.fill(0.0);
        right.fill(0.0);
        let inv_n = 1.0 / n.max(1) as f32;

        // Category volumes glide to their targets (about 30 ms) and ramp
        // across the block like every other gain. Master is applied last.
        let vk = 1.0 - (-(n as f32) / (0.03 * self.out_rate)).exp();
        let mut ramp = [(0.0f32, 0.0f32); SoundSource::COUNT];
        for (i, r) in ramp.iter_mut().enumerate() {
            let v0 = self.volume[i];
            self.volume[i] += (self.volume_target[i] - v0) * vk;
            *r = (v0, self.volume[i]);
        }

        // --- One-shot voices ------------------------------------------------
        for slot in 0..MAX_VOICES {
            let Some(mut v) = self.voices[slot] else { continue };
            let Some((target, cues)) = heard(&v, &self.ears[..self.ear_count], self.directional) else {
                self.voices[slot] = None;
                continue;
            };
            let category = ramp[v.source as usize].1;
            let target = (target.0 * category, target.1 * category);
            let buf: &[f32] = if v.pack { &self.pack.1[v.buf as usize] } else { &self.bank.buffers[v.buf as usize] };
            let len = buf.len();
            let (dl, dr) = ((target.0 - v.cur.0) * inv_n, (target.1 - v.cur.1) * inv_n);
            let (mut gl, mut gr) = v.cur;
            let mut done = false;
            if let Some(cues) = cues {
                // v1.10 Track 2: each ear reads the buffer its own delay
                // behind and through its own shadow filter.
                let ((mut el, mut er), (del, der)) = steer_ears(&mut v.ears, &cues, v.step, self.out_rate, n);
                for i in 0..n {
                    if v.pos as usize + 1 >= len {
                        done = true;
                        break;
                    }
                    let sl = v.ears.lp[0].process(read_at(buf, v.pos - el, false));
                    let sr = v.ears.lp[1].process(read_at(buf, v.pos - er, false));
                    gl += dl;
                    gr += dr;
                    el += del;
                    er += der;
                    left[i] += sl * gl;
                    right[i] += sr * gr;
                    v.pos += v.step;
                }
            } else {
                v.ears.primed = false;
                for i in 0..n {
                    let idx = v.pos as usize;
                    if idx + 1 >= len {
                        done = true;
                        break;
                    }
                    let frac = (v.pos - idx as f64) as f32;
                    let s = buf[idx] + (buf[idx + 1] - buf[idx]) * frac;
                    gl += dl;
                    gr += dr;
                    left[i] += s * gl;
                    right[i] += s * gr;
                    v.pos += v.step;
                }
            }
            v.cur = target;
            self.voices[slot] = if done { None } else { Some(v) };
        }

        // --- Sound instances (R18) -----------------------------------------
        // Each follows its last tick's gain, pitch and position, ramping
        // the gain across the block as voices do; a looping one wraps, a
        // one-shot ends with its buffer, and a stopped one fades out over
        // the block. Paused instances fade out and hold their place.
        for slot in 0..MAX_INSTANCES {
            let Some(mut inst) = self.instances[slot] else { continue };
            let silent = inst.stopping || self.instances_paused;
            let Some((g, cues)) = heard(&inst.voice(), &self.ears[..self.ear_count], self.directional) else {
                self.instances[slot] = None;
                continue;
            };
            let target = if silent {
                (0.0, 0.0)
            } else {
                let category = ramp[inst.source as usize].1;
                (g.0 * category, g.1 * category)
            };
            if self.instances_paused && !inst.stopping && inst.cur.0.max(inst.cur.1) < 1e-6 {
                continue;
            }
            let buf: &[f32] = &self.bank.buffers[inst.buf as usize];
            let len = buf.len();
            let step = inst.pitch as f64 * RATE as f64 / self.out_rate as f64;
            let (dl, dr) = ((target.0 - inst.cur.0) * inv_n, (target.1 - inst.cur.1) * inv_n);
            let (mut gl, mut gr) = inst.cur;
            let mut done = len < 2;
            // v1.10 Track 2: Directional Audio, as for voices.
            if let Some(cues) = cues.filter(|_| !done) {
                let ((mut el, mut er), (del, der)) = steer_ears(&mut inst.ears, &cues, step, self.out_rate, n);
                for i in 0..n {
                    if inst.pos as usize >= len || (!inst.looping && inst.pos as usize + 1 >= len) {
                        done = true;
                        break;
                    }
                    let sl = inst.ears.lp[0].process(read_at(buf, inst.pos - el, inst.looping));
                    let sr = inst.ears.lp[1].process(read_at(buf, inst.pos - er, inst.looping));
                    gl += dl;
                    gr += dr;
                    el += del;
                    er += der;
                    left[i] += sl * gl;
                    right[i] += sr * gr;
                    inst.pos += step;
                    if inst.looping && inst.pos >= len as f64 {
                        inst.pos %= len as f64;
                    }
                }
                inst.cur = target;
                self.instances[slot] = if done || inst.stopping { None } else { Some(inst) };
                continue;
            }
            inst.ears.primed = false;
            for i in 0..n {
                if done {
                    break;
                }
                let idx = inst.pos as usize;
                // A loop's last sample runs on into its first.
                let next = match idx + 1 {
                    next if next < len => next,
                    _ if inst.looping && idx < len => 0,
                    _ => {
                        done = true;
                        break;
                    }
                };
                let frac = (inst.pos - idx as f64) as f32;
                let s = buf[idx] + (buf[next] - buf[idx]) * frac;
                gl += dl;
                gr += dr;
                left[i] += s * gl;
                right[i] += s * gr;
                inst.pos += step;
                if inst.looping && inst.pos >= len as f64 {
                    inst.pos %= len as f64;
                }
            }
            inst.cur = target;
            self.instances[slot] = if done || inst.stopping { None } else { Some(inst) };
        }

        // --- Records (v1.7 Track 4) ------------------------------------------
        // Each reads its decoder's ring at [`RATE`], ramping its gain across
        // the block like a voice; paused ones hold their place silently,
        // stopped ones fade out over the block.
        let step = RATE as f64 / self.out_rate as f64;
        for r in &mut self.records {
            let Some((g, _)) = heard(&r.voice, &self.ears[..self.ear_count], self.directional) else {
                r.stopping = true;
                continue;
            };
            let silent = r.stopping || self.instances_paused;
            let target = if silent {
                (0.0, 0.0)
            } else {
                let category = ramp[r.voice.source as usize].1;
                (g.0 * category, g.1 * category)
            };
            if self.instances_paused && !r.stopping && r.voice.cur.0.max(r.voice.cur.1) < 1e-6 {
                continue;
            }
            let (dl, dr) = ((target.0 - r.voice.cur.0) * inv_n, (target.1 - r.voice.cur.1) * inv_n);
            let (mut gl, mut gr) = r.voice.cur;
            for i in 0..n {
                r.phase += step;
                while r.phase >= 1.0 {
                    r.a = r.b;
                    r.b = r.feed.pop().unwrap_or(0.0);
                    r.phase -= 1.0;
                }
                let s = r.a + (r.b - r.a) * r.phase as f32;
                gl += dl;
                gr += dr;
                left[i] += s * gl;
                right[i] += s * gr;
            }
            r.voice.cur = target;
        }
        self.records.retain(|r| !r.stopping && !r.feed.ended());

        // --- Ambient loops --------------------------------------------------
        // ~1.5 s time constant so ambience fades rather than switches.
        let k = 1.0 - (-(n as f32) / (1.5 * self.out_rate)).exp();
        let step = RATE as f64 / self.out_rate as f64;
        for amb in self.ambient.iter_mut() {
            let (c0, c1) = ramp[amb.source as usize];
            let start = amb.gain * c0;
            amb.gain += (amb.target - amb.gain) * k;
            let end = amb.gain * c1;
            let buf: &[f32] = &self.bank.buffers[amb.buf as usize];
            let len = buf.len() as f64;
            if start.max(end) < 1e-4 || len < 2.0 {
                amb.pos = (amb.pos + step * n as f64) % len.max(1.0);
                continue;
            }
            let dg = (end - start) * inv_n;
            let mut g = start;
            for i in 0..n {
                let idx = amb.pos as usize;
                let next = if idx + 1 >= buf.len() { 0 } else { idx + 1 };
                let frac = (amb.pos - idx as f64) as f32;
                let s = (buf[idx] + (buf[next] - buf[idx]) * frac) * g;
                g += dg;
                left[i] += s;
                right[i] += s;
                amb.pos += step;
                if amb.pos >= len {
                    amb.pos -= len;
                }
            }
        }

        // --- Master bus: muffle, volume, limiter -------------------------------
        let k = 1.0 - (-(n as f32) / (0.15 * self.out_rate)).exp();
        let m0 = self.muffle;
        self.muffle += (self.muffle_target - self.muffle) * k;
        if m0.max(self.muffle) > 1e-3 {
            // Cutoff sweeps exponentially from 16 kHz down to 600 Hz.
            let fc = 16_000.0 * (600.0f32 / 16_000.0).powf(self.muffle);
            let a = OnePole::coef(fc.min(self.out_rate * 0.45), self.out_rate);
            for lp in self.lp.iter_mut() {
                lp.a = a;
            }
            let wet_gain = 1.0 + 0.4 * self.muffle; // low-passing loses energy
            for i in 0..n {
                let l = self.lp[0].process(left[i]);
                left[i] = self.lp[1].process(l) * wet_gain;
                let r = self.lp[2].process(right[i]);
                right[i] = self.lp[3].process(r) * wet_gain;
            }
        } else if n > 0 {
            // Park the filters on the dry signal so engaging them is click-free.
            let (l, r) = (left[n - 1], right[n - 1]);
            for (i, lp) in self.lp.iter_mut().enumerate() {
                lp.z = if i < 2 { l } else { r };
            }
        }

        // Non-positional stereo Music category bypasses environmental
        // muffling. This is one shared stream for every split-screen ear.
        if let Some(music) = &mut self.music {
            let (start, end) = ramp[SoundSource::Music.index()];
            let dg = (end - start) * inv_n;
            let mut gain = start;
            for i in 0..n {
                gain += dg;
                let s = music.sample(self.out_rate);
                left[i] += s[0] * gain;
                right[i] += s[1] * gain;
            }
        }

        let (m_start, m_end) = ramp[SoundSource::Master.index()];
        let dm = (m_end - m_start) * inv_n;
        let release = (-1.0 / (0.12 * self.out_rate)).exp();
        let mut m = m_start;
        for i in 0..n {
            m += dm;
            let (l, r) = (left[i] * m, right[i] * m);
            let peak = l.abs().max(r.abs());
            let want = if peak > LIMIT { LIMIT / peak } else { 1.0 };
            self.limiter = if want < self.limiter { want } else { want + (self.limiter - want) * release };
            left[i] = (l * self.limiter).clamp(-1.0, 1.0);
            right[i] = (r * self.limiter).clamp(-1.0, 1.0);
        }
    }
}
