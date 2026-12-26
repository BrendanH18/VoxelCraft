//! Procedural sound: every sound is synthesized in code (see [`sounds`])
//! and mixed on the audio device's callback thread (see
//! [`mixer`]). The game talks to the mixer only through [`Audio`], which
//! sends small `Copy` commands over a bounded lock-free channel.
//!
//! Synthesis and device setup happen on a background thread, so startup is
//! never blocked. Without an output device the game runs silently.
//!
//! Nearly every sound is synthesized on its first use ([`Bank::lazy`]): the
//! blocks' own since v1.0 Track 3 (owner, 2026-11-25), and all but the few
//! a session always needs since 2026-12-16. The first play of one goes to
//! that background thread, which renders its buffers and then hands the play
//! to the mixer; the device callback never synthesizes. Walking onto a block
//! asks for its sounds ahead of time ([`Audio::prefetch_block`]).

mod ambience;
pub mod block_sounds;
mod breeze;
pub mod building;
mod bundle;
mod combat;
mod crafter;
pub mod creatures;
mod cue_sounds;
mod dsp;
mod environment;
pub mod event_sounds;
mod events;
mod export;
mod flight;
mod fox;
mod goat;
pub mod horns;
mod illager;
pub mod instances;
mod leads;
mod minecart;
pub mod mixer;
mod mounts;
pub mod pack;
mod pet_sounds;
mod raid;
mod record;
mod sniffer;
pub mod sounds;
mod source;
pub mod subtitles;
mod sulfur_cube;
mod voices;
mod warden;
mod weapons;
mod wither;
mod work;

use std::sync::Arc;
use std::time::Instant;

use crossbeam_channel::{Sender, TrySendError};
use glam::{DVec3, IVec3};

use crate::player::{HALF_WIDTH, Player};
use crate::world::World;
use crate::world::block::Block;
use crate::world::terrain::Dimension;
use dsp::Rng;
pub use export::{export_music, export_sounds};
use mixer::{Command, Mixer};
pub use sounds::{Bank, BlockCue, Sound};

pub use source::SoundSource;
use voxelcraft::music::{Context, MusicStream};

/// Horizontal distance between footsteps, in blocks (Minecraft's ~1.67).
/// v1.0 second gap round R16: a player's `Entity.move` sound state
/// (`moveDist`, `nextStep`, `crystalSoundIntensity` and when it last rang).
#[derive(Clone, Copy, Debug, Default)]
pub struct StepState {
    pub move_dist: f64,
    pub next_step: f64,
    pub crystal: f32,
    pub crystal_at: f64,
}

/// Interval between hit sounds while mining a block: Java's
/// `MultiPlayerGameMode.continueDestroyBlock` plays one every fourth tick.
const HIT_INTERVAL: f64 = 0.2;

/// A sound copied for LAN clients: (sound, position or `None` for the host's own, gain, pitch range).
pub type Tapped = (Sound, Option<DVec3>, f32, (f32, f32), SoundSource);

/// v1.0 Track 3: a lazily synthesized sound for the audio thread to
/// render, and the mixer command to send once it has (`None`: prefetch).
pub(crate) struct Synth {
    sound: Sound,
    play: Option<Command>,
}

pub struct Audio {
    /// Sounds for LAN guests since the last snapshot. Client effects
    /// derived from that snapshot play through [`Audio::local_only`].
    pub tap: Option<Vec<Tapped>>,
    tx: Option<Sender<Command>>,
    /// The bank the mixer plays from; lazy sounds fill in as they're used.
    bank: Arc<Bank>,
    /// First uses of lazy sounds, to the audio thread.
    synth: Option<Sender<Synth>>,
    /// Lazy sounds already asked for ahead of time, by `Sound::key`.
    prefetched: Vec<bool>,
    music: MusicStream,
    /// Dropping this ends the audio thread (and closes the device).
    _stop: Option<Sender<()>>,
    /// v1.0 R17b: the sound Device option's requests to the audio thread,
    /// and the output devices it last found.
    device: Option<Sender<DeviceRequest>>,
    devices: Arc<std::sync::Mutex<device::Found>>,
    muted: bool,
    /// v1.0 final F11: a level nobody is in is ticking; nothing it plays
    /// reaches the player (or a LAN guest's tap, or the captions).
    suppressed: bool,
    /// The source of new sounds, swapped with the level's LAN tap.
    level: Dimension,
    volume: f32,
    rng: Rng,
    // Player-state tracking for footsteps, landings, jumps and water.
    was_in_water: bool,
    /// Last muffle sent: the share of listeners with their head underwater.
    muffle: f32,
    /// The player's feet last frame: steps and strokes count the distance
    /// actually moved (velocity is kept after friction, as Java's is).
    prev_pos: Option<glam::DVec3>,
    /// v1.0 second gap round R16: the listener's `moveDist`, `nextStep`
    /// and amethyst chime.
    steps: StepState,
    /// The block underfoot, whose step sound footsteps play.
    ground: Option<Block>,
    ambience_timer: f64,
    dimension_ambience: [ambience::State; mixer::MAX_OTHERS + 1],
    /// Eyes of the listeners deep in caves, where drips play.
    caves: Vec<DVec3>,
    drip_timer: f64,
    hit_timer: f64,
    /// v0.18 Track 9: Closed Captions, and the captions while it is on.
    show_subtitles: bool,
    subtitles: subtitles::Subtitles,
    /// v1.0 second gap round R16: Notification Time, the captions' display
    /// time multiplier.
    notification_time: f64,
    /// The host first, then the other views. Keep full precision here for
    /// captions and instance selection. The device uses a compact copy.
    listeners: [(Dimension, DVec3); mixer::MAX_OTHERS + 1],
    listener_count: usize,
    /// When this `Audio` started: captions time their sounds from it.
    clock: Instant,
    /// R16b: `BubbleColumnAmbientSoundHandler.wasInBubbleColumn`, `None`
    /// before its first tick.
    bubble_column: Option<bool>,
    /// R18: the sound instances playing (Java's `TickableSoundInstance`s).
    instances: instances::Instances,
    /// v1.6 Track 4 (DEF-05): the resource packs' sounds, and where their
    /// decoded files go to the mixer.
    pack: Option<pack::PackSounds>,
    pack_tx: Option<Sender<mixer::PackBuffers>>,
    /// v1.7 Track 4 (DEF-05): the packs' records, and where the mixer
    /// takes them.
    records: Option<record::Records>,
    records_tx: Option<Sender<mixer::RecordCommand>>,
}

impl Audio {
    /// R16b: `BubbleColumnAmbientSoundHandler.tick`: entering a bubble
    /// column (`Some(drags)` while the listener's box, 0.4 shorter at each
    /// end, is in one) plays its inside sound at the listener, unless it
    /// spectates.
    pub fn bubble_column(&mut self, column: Option<bool>, spectator: bool) {
        let was = self.bubble_column.replace(column.is_some());
        if let (Some(false), Some(drags)) = (was, column)
            && !spectator
        {
            let cue = if drags {
                voxelcraft::event_cues::Cue::BubbleColumnWhirlpoolInside
            } else {
                voxelcraft::event_cues::Cue::BubbleColumnUpwardsInside
            };
            self.local_only(|audio| audio.play_event(cue, None, None));
        }
    }

    /// v1.0 final F11: while `on`, nothing played reaches anyone (a level
    /// nobody is in is ticking). Returns the previous setting.
    pub fn suppress(&mut self, on: bool) -> bool {
        std::mem::replace(&mut self.suppressed, on)
    }

    /// Change the level emitting sounds without moving any ears.
    pub fn set_level(&mut self, level: Dimension) {
        self.level = level;
    }

    pub fn listens_to(&self, level: Dimension) -> bool {
        self.listeners[..self.listener_count].iter().any(|(d, _)| *d == level)
    }

    /// Sync every local listener together, including before the next tick
    /// after travel. Closed captions still belong to the host's view.
    pub fn listen<'a>(&mut self, players: impl IntoIterator<Item = (Dimension, &'a Player)>) {
        let mut ears = [mixer::Ear::default(); mixer::MAX_OTHERS + 1];
        let host = self.listeners[0].0;
        let mut changed = false;
        let mut count = 0;
        for (ear, (level, p)) in ears.iter_mut().zip(players) {
            let eye = p.eye();
            *ear = mixer::Ear { level, pos: eye.as_vec3().to_array(), yaw: p.yaw };
            changed |= self.listeners[count].0 != level;
            self.listeners[count] = (level, eye);
            count += 1;
        }
        if self.listeners[0].0 != host {
            self.subtitles.clear();
            self.prev_pos = None;
            self.bubble_column = None;
        }
        if changed || self.listener_count != count {
            self.caves.clear();
            self.ambience_timer = 0.0;
        }
        if count < self.listener_count {
            self.dimension_ambience[count..self.listener_count].fill_with(Default::default);
        }
        self.listener_count = count;
        self.send(Command::Listeners { count: count as u8, ears });
    }

    /// Starts the audio thread. `volume` is the master volume (0..1);
    /// `device` the output device's name, empty for the system default.
    pub fn new(muted: bool, volume: f32, device: &str) -> Self {
        Self::start(muted, volume, device, true)
    }

    /// v1.11 Track 0: a dedicated server's, which opens no device and runs
    /// no audio thread. What the game plays still reaches the LAN guests'
    /// tap ([`Audio::tap`]) and nothing else.
    pub fn silent() -> Self {
        Self::start(true, 0.0, "", false)
    }

    fn start(muted: bool, volume: f32, device: &str, output: bool) -> Self {
        let volume = volume.clamp(0.0, 1.0);
        let (tx, rx) = crossbeam_channel::bounded::<Command>(256);
        let (synth_tx, synth_rx) = crossbeam_channel::bounded::<Synth>(256);
        let (stop_tx, stop_rx) = crossbeam_channel::bounded::<()>(0);
        let (device_tx, device_rx) = crossbeam_channel::bounded::<DeviceRequest>(8);
        let (pack_tx, pack_rx) = crossbeam_channel::bounded::<mixer::PackBuffers>(4);
        let (records_tx, records_rx) = crossbeam_channel::bounded::<mixer::RecordCommand>(64);
        let devices = Arc::new(std::sync::Mutex::new(device::Found::default()));
        let (thread_devices, wanted) = (Arc::clone(&devices), device.to_string());
        let seed =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
        let (music, reader) = MusicStream::new(seed);
        let master = if muted { 0.0 } else { volume };
        // Read the block sound types now rather than at the first footstep.
        block_sounds::warm();
        voxelcraft::session::stats::registry();
        events::warm_ranges();
        let bank = Arc::new(Bank::empty());
        let thread_bank = Arc::clone(&bank);
        let mixer_tx = tx.clone();
        let spawned = output.then(|| {
            std::thread::Builder::new().name("audio".into()).spawn(move || {
                let start = Instant::now();
                thread_bank.render_startup();
                log::info!(
                    "synthesized {} sounds ({} buffers, {:.1} s of audio; the rest on first use) in {:.1} ms",
                    Sound::COUNT,
                    thread_bank.buffers.len(),
                    thread_bank.total_samples() as f32 / dsp::RATE,
                    start.elapsed().as_secs_f64() * 1000.0
                );
                let mixer = Mixer::new(Arc::clone(&thread_bank), rx, 48_000.0, master)
                    .with_music(reader)
                    .with_pack_sounds(pack_rx)
                    .with_records(records_rx);
                match device::Output::open(mixer, wanted, thread_devices) {
                    Ok(mut output) => {
                        // Serve first uses until the game drops its `Audio`.
                        serve(&thread_bank, &synth_rx, &mixer_tx, &stop_rx, Some((&device_rx, &mut output)));
                    }
                    Err(e) => log::warn!("audio disabled, running silently: {e}"),
                }
            })
        });
        // Without an audio thread nothing takes the packs' sounds, and
        // `set_pack_sounds` needn't warn that nothing did.
        let pack_tx = matches!(spawned, Some(Ok(_))).then_some(pack_tx);
        let (tx, synth, stop, device) = match spawned {
            Some(Ok(_)) => (Some(tx), Some(synth_tx), Some(stop_tx), Some(device_tx)),
            Some(Err(e)) => {
                log::warn!("audio disabled, could not start audio thread: {e}");
                (None, None, None, None)
            }
            None => (None, None, None, None),
        };

        Self {
            tap: None,
            tx,
            bank,
            synth,
            prefetched: vec![false; Sound::COUNT],
            music,
            _stop: stop,
            device,
            devices,
            muted,
            suppressed: false,
            level: Dimension::default(),
            volume,
            rng: Rng::new(seed),
            was_in_water: false,
            muffle: 0.0,
            prev_pos: None,
            steps: StepState::default(),
            ground: None,
            ambience_timer: 0.0,
            dimension_ambience: Default::default(),
            caves: Vec::new(),
            drip_timer: 5.0,
            hit_timer: 0.0,
            show_subtitles: false,
            subtitles: Default::default(),
            notification_time: 1.0,
            listeners: [(Dimension::default(), DVec3::ZERO); mixer::MAX_OTHERS + 1],
            listener_count: 1,
            clock: Instant::now(),
            bubble_column: None,
            instances: Default::default(),
            pack: None,
            pack_tx,
            records: None,
            records_tx: Some(records_tx),
        }
    }

    /// v1.7 Track 4 (DEF-05): the resource packs' music and records from
    /// now on, played from `stack`'s files ([`voxelcraft::music::pack`],
    /// [`record`]). Every sound stops, as Java's sound engine stops them
    /// when resources reload (`SoundEngine.reload` destroys the engine,
    /// `stopAll`): the sounds playing, records, and (v1.8 Track 4) the
    /// music, which starts again after its usual delay as Java's
    /// `MusicManager` does once its track is no longer active. A sound
    /// instance whose source is still there begins again on its next tick.
    pub fn set_pack_streams(
        &mut self,
        stack: voxelcraft::resource_pack::stack::Stack,
        registry: voxelcraft::resource_pack::sounds::Registry,
    ) {
        let stack = Arc::new(stack);
        self.music.set_overrides(voxelcraft::music::pack::Overrides::new(Arc::clone(&stack), registry.clone()));
        self.stop_instances();
        self.stop_event(None, None, None);
        self.stop_records();
        self.records = Some(record::Records::new(stack, registry));
    }

    /// v1.7 Track 4: song `song`'s record starting at the jukebox at `pos`.
    /// `true` when a pack's choice plays instead of the game's tune (a file,
    /// or nothing), so the tune's notes stay silent.
    pub fn start_record(&mut self, pos: IVec3, song: &str) -> bool {
        let Some(records) = &self.records else { return false };
        let choice = records.choose(song, &mut self.rng);
        // v1.8 Track 4: a pack's subtitle for the record's event, heard as
        // far as the record (`forJukeboxSong`: volume 4).
        if self.level == self.listeners[0].0
            && self.show_subtitles
            && !self.muted
            && !matches!(choice, record::Choice::Silent)
            && let Some(key) = records.subtitle(song)
        {
            let distance = match &choice {
                record::Choice::File(sound) => sound.attenuation as f32,
                _ => 16.0,
            };
            let text = voxelcraft::resource_pack::lang::text(key, key).into_owned();
            let time = self.clock.elapsed().as_secs_f64();
            self.subtitles.play_record(text, 4.0 * distance, pos.as_dvec3() + DVec3::splat(0.5), time);
        }
        match choice {
            record::Choice::Own => false,
            record::Choice::Silent => true,
            record::Choice::File(sound) => {
                if !self.suppressed
                    && self.listens_to(self.level)
                    && let Some(tx) = &self.records_tx
                {
                    // `forJukeboxSong`: volume 4, so heard 4 times the
                    // entry's attenuation distance.
                    let range = 4.0 * sound.attenuation as f32;
                    let feed = records.start(sound);
                    let at = (pos.as_dvec3() + DVec3::splat(0.5)).as_vec3().to_array();
                    let start = mixer::RecordCommand::Start {
                        id: (self.level, record::id(pos)),
                        feed,
                        gain: 1.0,
                        pos: at,
                        range,
                    };
                    if tx.try_send(start).is_err() {
                        log::warn!("the audio thread didn't take a record");
                    }
                }
                true
            }
        }
    }

    /// v1.7 Track 4: the record at `pos` stops (level event 1011).
    pub fn stop_record(&mut self, pos: IVec3) {
        if let Some(tx) = &self.records_tx {
            let _ = tx.try_send(mixer::RecordCommand::Stop((self.level, record::id(pos))));
        }
    }

    /// v1.7 Track 4: every record stops.
    pub fn stop_records(&mut self) {
        if let Some(tx) = &self.records_tx {
            let _ = tx.try_send(mixer::RecordCommand::StopAll);
        }
    }

    /// v1.6 Track 4 (DEF-05): the resource packs' sounds from now on.
    pub fn set_pack_sounds(&mut self, sounds: pack::PackSounds) {
        if let Some(tx) = &self.pack_tx
            && tx.try_send((sounds.generation, Arc::clone(&sounds.buffers))).is_err()
        {
            log::warn!("the audio thread didn't take the resource packs' sounds");
        }
        self.pack = Some(sounds);
    }

    /// v1.0 R17b: plays on the output device named `name` (empty: the
    /// system default) from now on, as Java's sound Device option reloads
    /// the sound engine on it.
    pub fn set_device(&self, name: &str) {
        if let Some(tx) = &self.device {
            let _ = tx.try_send(DeviceRequest::Use(name.to_string()));
        }
    }

    /// v1.0 R17b: the output devices' names the audio thread last found,
    /// for the sound Device option. Asks it to look again when the list is
    /// a few seconds old (as Java's `DeviceTracker` does), so the list
    /// follows devices plugged in while the screen is open.
    pub fn devices(&self) -> Vec<String> {
        let found = self.devices.lock().unwrap_or_else(|e| e.into_inner());
        if found.at.is_none_or(|at| at.elapsed() > std::time::Duration::from_secs(3))
            && let Some(tx) = &self.device
        {
            let _ = tx.try_send(DeviceRequest::List);
        }
        found.names.clone()
    }

    fn send(&mut self, cmd: Command) {
        if let Some(tx) = &self.tx
            && let Err(TrySendError::Disconnected(_)) = tx.try_send(cmd)
        {
            // The audio thread gave up (no device): stop sending.
            self.tx = None;
        }
        // A full queue just drops the command: sounds are best-effort.
    }

    /// Plays `sound` at a world position (or at the listener if `None`),
    /// with a random pitch in `pitch`.
    pub fn play(&mut self, sound: Sound, pos: Option<DVec3>, gain: f32, pitch: (f32, f32)) {
        self.play_in(sound.source(), sound, pos, gain, pitch);
    }

    /// Each client produces these sounds itself. Keep the current level's
    /// queued gameplay sounds intact, including when there is no local ear.
    pub fn local_only(&mut self, play: impl FnOnce(&mut Self)) {
        let tap = self.tap.take();
        play(self);
        self.tap = tap;
    }

    /// v1.7: hands LAN guests a sound without playing it here: a record
    /// note under a record this game's resource packs replaced, which the
    /// guests, with their own packs, still hear.
    pub fn tap_only(&mut self, sound: Sound, pos: Option<DVec3>, gain: f32, pitch: (f32, f32)) {
        if let Some(tap) = &mut self.tap
            && tap.len() < 512
        {
            tap.push((sound, pos, gain, pitch, sound.source()));
        }
    }

    /// Like [`Audio::play`], for a sound Java plays in a different category
    /// than the sound's own (see [`Sound::source`]), such as a footstep
    /// standing in for a hoe tilling soil (`BLOCKS`).
    pub fn play_in(&mut self, source: SoundSource, sound: Sound, pos: Option<DVec3>, gain: f32, pitch: (f32, f32)) {
        self.play_ranged(source, sound, pos, gain, pitch, 0.0);
    }

    /// [`Audio::play_in`] heard to `range` blocks (0: the sound's own).
    fn play_ranged(
        &mut self,
        source: SoundSource,
        sound: Sound,
        pos: Option<DVec3>,
        gain: f32,
        pitch: (f32, f32),
        range: f32,
    ) {
        if self.suppressed {
            return;
        }
        if let Some(tap) = &mut self.tap
            && tap.len() < 512
        {
            tap.push((sound, pos, gain, pitch, source));
        }
        // Every attended level has its own LAN tap. Only levels with a
        // local view also send their sounds to this computer's speakers.
        if !self.listens_to(self.level) {
            return;
        }
        if self.level == self.listeners[0].0 && self.show_subtitles && !self.muted && gain > 0.0 {
            let time = self.clock.elapsed().as_secs_f64();
            // v1.6 Track 4: a pack that registers the event anew gives its
            // own caption, or none.
            match self.pack.as_ref().and_then(|p| p.subtitle(sound)) {
                None => self.subtitles.play(sound, pos.unwrap_or(self.listeners[0].1), pos.is_none(), gain, time),
                Some(Some(key)) => {
                    let text = voxelcraft::resource_pack::lang::text(key, key).into_owned();
                    self.subtitles.play_text(sound, text, pos.unwrap_or(self.listeners[0].1), pos.is_none(), gain, time)
                }
                Some(None) => {}
            }
        }
        if self.muted || self.tx.is_none() {
            return;
        }
        let variant = self.rng.next_u32();
        let mut pitch = self.rng.range(pitch.0, pitch.1);
        let mut gain = gain;
        // v1.6 Track 4 (DEF-05): an event a resource pack changed plays one
        // of its entries by weight: the game's own sound or a pack's file.
        if let Some(pick) = self.pack.as_ref().and_then(|p| p.pick(sound, &mut self.rng)) {
            match pick {
                pack::Choice::Own { sound: picked, volume, pitch: p } => {
                    gain *= volume;
                    pitch *= p;
                    // v1.13 Track 4: another event's sound, for this one.
                    if picked != sound {
                        self.play_own(picked, source, pos, gain, pitch.clamp(0.5, 2.0), range, Some(sound.into()));
                        return;
                    }
                }
                pack::Choice::Stream(file) => {
                    self.play_stream(file, source, pos, gain, pitch, sound.into());
                    return;
                }
                pack::Choice::File { buf, volume, pitch: p, attenuation } => {
                    let generation = self.pack.as_ref().map_or(0, |s| s.generation);
                    let gain = gain * volume;
                    // `SoundEngine.play`: the range is the attenuation
                    // distance times the volume when that is above 1.
                    let range = gain.max(1.0) * attenuation;
                    let pos = pos.map(|p| p.as_vec3().to_array());
                    self.send(Command::PlayPack {
                        level: self.level,
                        buf,
                        generation,
                        gain,
                        pitch: pitch * p,
                        source,
                        pos,
                        range,
                        event: sound.into(),
                    });
                    return;
                }
            }
        }
        let pos = pos.map(|p| p.as_vec3().to_array());
        let play = Command::Play { level: self.level, sound, variant, gain, pitch, source, pos, range, event: None };
        if Bank::lazy(sound) && !self.bank.is_ready(sound) {
            // First use: the audio thread renders it, then plays it.
            self.request(Synth { sound, play: Some(play) });
        } else {
            self.send(play);
        }
    }

    /// v1.13 Track 4: plays `sound` for `event` (`None`: its own).
    #[allow(clippy::too_many_arguments)]
    fn play_own(
        &mut self,
        sound: Sound,
        source: SoundSource,
        pos: Option<DVec3>,
        gain: f32,
        pitch: f32,
        range: f32,
        event: Option<mixer::Event>,
    ) {
        let variant = self.rng.next_u32();
        let pos = pos.map(|p| p.as_vec3().to_array());
        let play = Command::Play { level: self.level, sound, variant, gain, pitch, source, pos, range, event };
        if Bank::lazy(sound) && !self.bank.is_ready(sound) {
            self.request(Synth { sound, play: Some(play) });
        } else {
            self.send(play);
        }
    }

    /// v1.13 Track 4: plays a pack's file as it is decoded, for `event`.
    fn play_stream(
        &mut self,
        mut file: voxelcraft::resource_pack::sounds::Sound,
        source: SoundSource,
        pos: Option<DVec3>,
        volume: f32,
        pitch: f32,
        event: mixer::Event,
    ) {
        let (Some(records), Some(tx)) = (&self.records, &self.records_tx) else { return };
        let gain = volume * file.volume;
        let range = gain.max(1.0) * file.attenuation as f32;
        // The mixer's voice has the volume; the decoder keeps the pitch
        // within 0.5 to 2.
        file.volume = 1.0;
        file.pitch *= pitch;
        let feed = records.start(file);
        let pos = pos.map(|p| p.as_vec3().to_array());
        if tx.try_send(mixer::RecordCommand::Play { level: self.level, feed, gain, source, pos, range, event }).is_err()
        {
            log::warn!("the audio thread didn't take a sound");
        }
    }

    /// v1.13 Track 4: plays sound event `event` by name on this computer
    /// alone, as Java's `SoundEngine.play` does: the game's own sound for
    /// it, or an entry of the resource packs' by weight. `volume` above 1
    /// carries it farther and no louder, and the pitch stays within 0.5 to
    /// 2. An event neither the game nor a pack has is silent.
    pub fn play_named(&mut self, source: SoundSource, event: &str, pos: Option<DVec3>, volume: f32, pitch: f32) {
        if self.suppressed || !self.listens_to(self.level) || !volume.is_finite() || volume <= 0.0 || !pitch.is_finite()
        {
            return;
        }
        if pos.is_some_and(|p| !p.is_finite()) {
            return;
        }
        let event = voxelcraft::resource_pack::sounds::full(event);
        let own = pack::own(&event);
        let choice = match self.pack.as_ref().and_then(|p| p.pick_named(&event, &mut self.rng)) {
            Some(choice) => choice,
            None => match own {
                Some(sound) => pack::Choice::Own { sound, volume: 1.0, pitch: 1.0 },
                None => return,
            },
        };
        // What it plays at 1, and how far that carries.
        let (scale, distance) = match &choice {
            pack::Choice::Own { sound, volume, .. } => (*volume, sound.java_range() / sound.java_loudness().max(1.0)),
            pack::Choice::File { volume, attenuation, .. } => (*volume, *attenuation),
            pack::Choice::Stream(file) => (file.volume, file.attenuation as f32),
        };
        let loudness = volume * scale;
        if loudness.is_nan() || loudness <= 0.0 {
            return;
        }
        let range = loudness.max(1.0) * distance;
        if self.level == self.listeners[0].0 && self.show_subtitles && !self.muted {
            let time = self.clock.elapsed().as_secs_f64();
            // A pack that registers the event anew gives its caption, or
            // none.
            let (text, own) = match self.pack.as_ref().and_then(|p| p.subtitle_named(&event)) {
                Some(key) => (key.map(|k| voxelcraft::resource_pack::lang::text(k, k).into_owned()), None),
                None => (None, own),
            };
            self.subtitles.play_named(text, own, range, pos.unwrap_or(self.listeners[0].1), pos.is_none(), time);
        }
        if self.muted || self.tx.is_none() {
            return;
        }
        // What `/stopsound` stops it by.
        let number = || self.pack.as_ref().and_then(|p| p.number(&event)).map(mixer::Event::Named);
        let Some(tag) = own.map(mixer::Event::Own).or_else(number) else { return };
        match choice {
            pack::Choice::Own { sound, pitch: p, .. } => {
                let (gain, pitch) = (loudness.min(1.0), (pitch * p).clamp(0.5, 2.0));
                self.play_own(sound, source, pos, gain, pitch, range, (own != Some(sound)).then_some(tag));
            }
            pack::Choice::File { buf, pitch: p, .. } => {
                let generation = self.pack.as_ref().map_or(0, |s| s.generation);
                let pos = pos.map(|p| p.as_vec3().to_array());
                let (gain, pitch) = (loudness, pitch * p);
                self.send(Command::PlayPack {
                    level: self.level,
                    buf,
                    generation,
                    gain,
                    pitch,
                    source,
                    pos,
                    range,
                    event: tag,
                });
            }
            pack::Choice::Stream(file) => self.play_stream(file, source, pos, volume, pitch, tag),
        }
    }

    /// v1.13 Track 4: `/stopsound` for an event by name on this computer.
    pub fn stop_named(&mut self, source: Option<SoundSource>, event: &str) {
        let event = voxelcraft::resource_pack::sounds::full(event);
        // Several of the game's sounds can stand for one event.
        if let Some(java) = event.strip_prefix("minecraft:") {
            if let Some(sound) = ambience::fallback(java) {
                self.stop(source, Some(sound));
            }
            for sound in Sound::all().filter(|s| s.java_event().as_deref() == Some(java)) {
                self.stop(source, Some(sound));
            }
        }
        if let Some(number) = self.pack.as_ref().and_then(|p| p.number(&event)) {
            self.stop_event(Some(self.level), source, Some(mixer::Event::Named(number)));
        }
    }

    fn stop_event(&mut self, level: Option<Dimension>, source: Option<SoundSource>, event: Option<mixer::Event>) {
        self.send(Command::Stop { level, source, sound: event });
        if let Some(tx) = &self.records_tx {
            let _ = tx.try_send(mixer::RecordCommand::StopPlayed { level, source, event });
        }
    }

    /// Hands a lazy sound to the audio thread.
    fn request(&mut self, synth: Synth) {
        if let Some(tx) = &self.synth
            && let Err(TrySendError::Disconnected(_)) = tx.try_send(synth)
        {
            self.synth = None;
        }
    }

    /// v1.0 Track 3: asks the audio thread for `block`'s step, break and
    /// place sounds ahead of their first use (when the player walks onto
    /// it, or first hears it), so those uses don't wait for synthesis.
    fn prefetch_block(&mut self, block: Block) {
        if self.muted || self.synth.is_none() {
            return;
        }
        for cue in [BlockCue::Step, BlockCue::Break, BlockCue::Place] {
            let Some((sound, ..)) = block_sounds::play(block, cue) else { continue };
            if Bank::lazy(sound) && !self.prefetched[sound.key()] && !self.bank.is_ready(sound) {
                self.prefetched[sound.key()] = true;
                self.request(Synth { sound, play: None });
            }
        }
    }

    fn at_block(pos: IVec3) -> Option<DVec3> {
        Some(pos.as_dvec3() + DVec3::splat(0.5))
    }

    /// v0.18 Track 9: one of a block's own sounds ([`block_sounds::play`])
    /// at `pos`, `gain` times Java's volume for it, in `source`.
    fn block_sound(&mut self, block: Block, cue: BlockCue, pos: Option<DVec3>, gain: f32, source: SoundSource) {
        // A block heard once (a step, a mining hit) is soon heard breaking
        // or being placed: ask for those now.
        self.prefetch_block(block);
        if let Some((sound, volume, pitch)) = block_sounds::play(block, cue) {
            self.play_in(source, sound, pos, volume * gain, (pitch, pitch));
        }
    }

    /// v1.0 second gap round R16: a mob's `Entity.playStepSound`, the
    /// block's own step at Java's volume and pitch, in the mob's category.
    pub fn block_step(&mut self, block: Block, pos: DVec3, source: SoundSource) {
        self.block_sound(block, BlockCue::Step, Some(pos), 1.0, source);
    }

    /// v1.0 second gap round R16: Java's `1 + (nextFloat() - nextFloat()) *
    /// width`, the triangular pitch spread many sounds use.
    pub fn spread(&mut self, width: f32) -> f32 {
        1.0 + (self.rng.f32() - self.rng.f32()) * width
    }

    /// v1.0 second gap round R16: one of the Java events that used to play
    /// a stand-in, at Java's volume (gain at most 1; louder carries farther,
    /// [`Sound::java_range`]) and pitch roll, in its category unless
    /// `source` says otherwise (an entity's or the player's own).
    pub fn play_event(&mut self, cue: voxelcraft::event_cues::Cue, pos: Option<DVec3>, source: Option<SoundSource>) {
        let (a, b) = (self.rng.f32(), self.rng.f32());
        let pitch = cue.pitch().roll(a, b);
        self.play_event_at(cue, pos, source, pitch);
    }

    /// [`Audio::play_event`] at a pitch the caller worked out.
    pub fn play_event_at(
        &mut self,
        cue: voxelcraft::event_cues::Cue,
        pos: Option<DVec3>,
        source: Option<SoundSource>,
        pitch: f32,
    ) {
        let volume = cue.volume_roll(self.rng.f32()).min(1.0);
        let sound = Sound::Event(cue);
        self.play_in(source.unwrap_or(sound.source()), sound, pos, volume, (pitch, pitch));
    }

    /// v1.0 second gap round R16: one of the event cues at a volume and
    /// pitch the caller rolled as Java does: gain at most 1, and a volume
    /// above 1 carries it farther (`max(volume, 1)` times its distance).
    pub fn play_event_with(
        &mut self,
        cue: voxelcraft::event_cues::Cue,
        pos: Option<DVec3>,
        source: Option<SoundSource>,
        volume: f32,
        pitch: f32,
    ) {
        let sound = Sound::Event(cue);
        let distance = sound.java_range() / sound.java_loudness().max(1.0);
        let source = source.unwrap_or(sound.source());
        self.play_ranged(source, sound, pos, volume.min(1.0), (pitch, pitch), distance * volume.max(1.0));
    }

    /// R16c: an event cue placed at `pos` but heard without falling off
    /// with distance (Java's `Attenuation.NONE`), at its own volume and
    /// pitch roll.
    pub fn play_event_unattenuated(&mut self, cue: voxelcraft::event_cues::Cue, pos: DVec3) {
        let pitch = cue.pitch().roll(self.rng.f32(), self.rng.f32());
        let sound = Sound::Event(cue);
        let volume = cue.volume().min(1.0);
        self.play_ranged(sound.source(), sound, Some(pos), volume, (pitch, pitch), 1.0e6);
    }

    /// v1.0 second gap round R16: a uniform roll in `0..1` (Java's
    /// `nextFloat`) for a sound's pitch or volume.
    pub fn uniform(&mut self) -> f32 {
        self.rng.f32()
    }

    /// v1.0 second gap round R16: true one time in `1 / p` (Java's
    /// `random.nextInt(n) == 0` for sounds the client rolls).
    pub fn chance(&mut self, p: f32) -> bool {
        self.rng.f32() < p
    }

    pub fn block_break(&mut self, block: Block, pos: IVec3) {
        self.block_sound(block, BlockCue::Break, Self::at_block(pos), 1.0, SoundSource::Blocks);
    }

    pub fn block_place(&mut self, block: Block, pos: IVec3) {
        self.block_sound(block, BlockCue::Place, Self::at_block(pos), 1.0, SoundSource::Blocks);
    }

    /// Call every frame while a block is being mined: its hit sound every
    /// fourth tick, in `BLOCKS`.
    pub fn block_hit(&mut self, block: Block, pos: IVec3, dt: f64) {
        self.hit_timer -= dt;
        if self.hit_timer <= 0.0 {
            self.hit_timer = HIT_INTERVAL;
            self.block_sound(block, BlockCue::Hit, Self::at_block(pos), 1.0, SoundSource::Blocks);
        }
    }

    /// v0.18 Track 9: turns Closed Captions on or off (captions on screen
    /// go with it).
    pub fn set_subtitles(&mut self, on: bool) {
        if !on {
            self.subtitles.clear();
        }
        self.show_subtitles = on;
    }

    /// v1.0 second gap round R16: Notification Time (0.5 to 10).
    pub fn set_notification_time(&mut self, multiplier: f64) {
        self.notification_time = multiplier.clamp(0.5, 10.0);
    }

    /// v1.10 Track 2 (UX-03b): Directional Audio (`directionalAudio`): the
    /// mixer's binaural cues ([`mixer::binaural`]) instead of stereo
    /// panning, for every positioned sound from the next mixed block.
    pub fn set_directional(&mut self, on: bool) {
        self.send(Command::Directional(on));
    }

    /// The captions to draw now for a listener at `ear` looking along
    /// `forward` (`right` to its right), oldest first.
    pub fn subtitles(&mut self, ear: DVec3, forward: DVec3, right: DVec3) -> Vec<subtitles::Shown> {
        if !self.show_subtitles || self.subtitles.is_empty() {
            return Vec::new();
        }
        let time = self.clock.elapsed().as_secs_f64();
        self.subtitles.shown(ear, forward, right, time, self.notification_time)
    }

    /// Fades out the world's ambience and lifts underwater muffling (back
    /// to the title screen).
    pub fn leave_world(&mut self) {
        // The title screen reuses this mixer. The next save may open
        // at identical coordinates and with the same level key.
        self.stop_event(None, None, None);
        self.level = Dimension::default();
        self.listeners.fill((self.level, DVec3::ZERO));
        self.listener_count = 1;
        self.send(Command::Listeners { count: 1, ears: [mixer::Ear::default(); mixer::MAX_OTHERS + 1] });
        self.prev_pos = None;
        self.steps = StepState::default();
        self.bubble_column = None;
        self.caves.clear();
        self.ambience_timer = 0.0;
        self.suppressed = false;
        self.tap = None;
        self.subtitles.clear();
        self.music.set_context(Context::default());
        self.dimension_ambience = Default::default();
        self.muffle = 0.0;
        self.send(Command::Muffle(0.0));
        self.send(Command::Ambience { wind: 0.0, cave: 0.0, rain: 0.0 });
        self.stop_instances();
        self.pause_instances(false);
        self.stop_records();
    }

    /// v1.7 Track 6: `/stopsound` on this computer ([`Command::Stop`]).
    pub fn stop(&mut self, source: Option<SoundSource>, sound: Option<Sound>) {
        self.instances.silence(self.level, source, sound);
        self.stop_event(Some(self.level), source, sound.map(Into::into));
    }

    /// v1.8 Track 6: `/stopsound` on the music stream: the playing track
    /// ends at once, if it is `event`'s (a Java id without `minecraft:`)
    /// or for any with `None`, and the music waits as after a track ends.
    pub fn stop_music(&self, event: Option<&str>) {
        // A stop addressed to another level leaves the host's stream alone.
        if self.level == self.listeners[0].0 {
            self.music.stop(event);
        }
    }

    pub fn ui_click(&mut self) {
        self.play(Sound::Click, None, 0.8, (0.97, 1.03));
    }

    /// v1.0 second gap round R15: one of [`voxelcraft::env_cues::Cue`] at
    /// Java's volume and pitch, at `pos` (a screen's own sounds pass `None`).
    pub fn env(&mut self, cue: voxelcraft::env_cues::Cue, pos: Option<DVec3>) {
        let (volume, pitch) = voxelcraft::env_cues::volume_pitch(cue);
        self.play(Sound::Environment(cue), pos, volume, pitch);
    }

    /// Sets a category's volume (0..1). Master takes effect when not muted;
    /// every other category is multiplied by it. Playing sounds follow at once.
    pub fn set_volume(&mut self, source: SoundSource, volume: f32) {
        let volume = if volume.is_nan() { 0.0 } else { volume.clamp(0.0, 1.0) };
        if source == SoundSource::Master {
            self.volume = volume;
            if self.muted {
                return;
            }
        }
        self.send(Command::Volume(source, volume));
    }

    /// Sets every category from `volume` (the player's options).
    pub fn set_volumes(&mut self, volume: impl Fn(SoundSource) -> f32) {
        for source in SoundSource::ALL {
            self.set_volume(source, volume(source));
        }
    }

    /// The primary player's biome and dimension choose the shared stream.
    pub fn update_music(&self, player: &Player, world: &World, creative: bool, dragon: bool, credits: bool) {
        use crate::world::terrain::Biome;
        let at = player.eye().floor().as_ivec3();
        let biome = Biome::from_name(world.biome_name_at(at)).unwrap_or_else(|| world.biome_at(at));
        let context = Context {
            title: false,
            credits,
            dimension: world.generator.dimension,
            creative,
            underwater: player.head_in_water(world),
            biome,
            nether: biome
                .nether()
                .map_or(voxelcraft::music::Situation::NetherWastes, voxelcraft::music::Situation::nether),
            dragon,
        };
        self.music.set_context(context);
    }

    /// Toggles mute; returns whether sound is now muted.
    pub fn toggle_mute(&mut self) -> bool {
        self.muted = !self.muted;
        let master = if self.muted { 0.0 } else { self.volume };
        self.send(Command::Volume(SoundSource::Master, master));
        self.muted
    }

    /// Another player's footsteps and strokes as Java's `Entity.move`
    /// plays them (`state` is theirs), at their feet.
    pub fn other_steps(&mut self, player: &Player, world: &World, moved: DVec3, state: &mut StepState) {
        self.player_steps(player, world, moved, state, Some(player.pos));
    }

    /// v1.0 second gap round R16: a player's `Entity.move` sounds for this
    /// frame's move. `moveDist` grows by 0.6 of the horizontal move (all
    /// of it on a climbable block); passing `nextStep` (`(int) moveDist +
    /// 1`) over a block that isn't air plays `Player.playStepSound` on the
    /// ground or a ladder (in water a stroke and the muffled step), or a
    /// stroke while swimming (`waterSwimSound`). Flying and sneaking on the
    /// ground emit nothing (`MovementEmission.NONE`). `at` is `None` for the
    /// listener's own.
    fn player_steps(&mut self, player: &Player, world: &World, moved: DVec3, state: &mut StepState, at: Option<DVec3>) {
        if player.flying || (player.on_ground && player.sneaking) {
            return;
        }
        let feet = player.pos.floor().as_ivec3();
        let below = (player.pos - DVec3::Y * 0.2).floor().as_ivec3();
        let supporting = world.get_block(below).unwrap_or(Block::AIR);
        let climbing = world.get_block(feet).is_some_and(|b| b.is_climbable());
        let distance = if climbing { moved.length() } else { moved.with_y(0.0).length() };
        state.move_dist += distance * 0.6;
        if state.move_dist <= state.next_step || (supporting == Block::AIR && !climbing) {
            return;
        }
        let stroke = |audio: &mut Self| {
            // `waterSwimSound`: `min(1, √(x²·0.2 + y² + z²·0.2) · 0.35)`.
            let v = player.vel / 20.0;
            let volume = ((v.x * v.x * 0.2 + v.y * v.y + v.z * v.z * 0.2).sqrt() * 0.35).min(1.0) as f32;
            let pitch = audio.spread(0.4);
            audio.play_in(SoundSource::Players, Sound::Swim, at, volume, (pitch, pitch));
        };
        if (player.on_ground || climbing) && !player.swimming {
            state.next_step = state.move_dist.floor() + 1.0;
            let ground = if climbing && supporting == Block::AIR { world.get_block(feet) } else { Some(supporting) };
            let Some(ground) = ground else { return };
            // Every screen derives footsteps from player positions and
            // the block underfoot. Keep sending strokes: replicas have
            // neither fluid contact nor the velocity for their volume.
            if player.in_water {
                stroke(self);
                self.local_only(|audio| audio.muffled_step(ground, at));
                return;
            }
            self.local_only(|audio| {
                // `getPrimaryStepSoundBlockPos`: a block above the one walked
                // on in `#inside_step_sound_blocks` or
                // `#combination_step_sound_blocks` steps instead.
                let above = world.get_block(below + IVec3::Y).unwrap_or(Block::AIR);
                let step = voxelcraft::entity::mob_steps::player_step(ground, above);
                audio.block_sound(step.primary, BlockCue::Step, at, 1.0, SoundSource::Players);
                if step.muffled_ground {
                    audio.muffled_step(ground, at);
                }
                // `shouldPlayAmethystStepSound`: at most once a second on
                // `#crystal_sound_blocks`, louder the longer it goes on.
                let now = audio.clock.elapsed().as_secs_f64();
                if step.crystal && now >= state.crystal_at + 1.0 {
                    let ticks = ((now - state.crystal_at) * 20.0).min(1.0e6);
                    state.crystal = (state.crystal * 0.997f32.powf(ticks as f32) + 0.07).min(1.0);
                    let pitch = 0.5 + state.crystal * audio.uniform() * 1.2;
                    let volume = 0.1 + state.crystal * 1.2;
                    let cue = voxelcraft::event_cues::Cue::AmethystChime;
                    audio.play_event_with(cue, at, Some(SoundSource::Players), volume, pitch);
                    state.crystal_at = now;
                }
            });
        } else if player.in_water {
            state.next_step = state.move_dist.floor() + 1.0;
            stroke(self);
        }
    }

    /// `Entity.playMuffledStepSound`: the block's step at a third of its
    /// volume (`× 0.05` for `× 0.15`) and 0.8 of its pitch.
    fn muffled_step(&mut self, block: Block, at: Option<DVec3>) {
        if let Some((sound, gain, pitch)) = block_sounds::play(block, BlockCue::Step) {
            self.play_in(SoundSource::Players, sound, at, gain / 3.0, (pitch * 0.8, pitch * 0.8));
        }
    }

    /// v1.0 second gap round R16: the listener's landing that hurt
    /// (`LivingEntity.causeFallDamage`): `entity.player.small_fall` (big
    /// above 4 damage) at 1 and 1, then `playBlockFallSound`. A landing in
    /// powder snow from 4 blocks or more (`PowderSnowBlock.fallOn`) plays
    /// only the small (under 7 blocks) or big fall.
    /// `at` is `None` for the listener's own landing.
    pub fn fall_sounds(
        &mut self,
        damage: f32,
        powder_snow_fall: Option<f64>,
        landed_on: Option<Block>,
        at: Option<DVec3>,
    ) {
        let big = match powder_snow_fall {
            Some(d) if d >= 4.0 => d >= 7.0,
            Some(_) => return,
            None if damage > 0.0 => damage > 4.0,
            None => return,
        };
        if big {
            self.play_in(SoundSource::Players, Sound::Land, at, 1.0, (1.0, 1.0));
        } else {
            self.play_event(voxelcraft::event_cues::Cue::PlayerSmallFall, at, None);
        }
        // `playBlockFallSound`: the block 0.2 below the feet, unless air.
        if powder_snow_fall.is_none()
            && let Some(block) = landed_on.filter(|&b| b != Block::AIR)
        {
            self.block_sound(block, BlockCue::Fall, at, 1.0, SoundSource::Players);
        }
    }

    /// Per-frame update from the player's state: listener position,
    /// footsteps, jumps, landings, water entry, underwater muffling and
    /// ambience. `rain` is how hard it's raining where the player stands
    /// (0..1). Each split-screen player supplies their world and local rain.
    /// Each voice uses the loudest ear in its level. The speakers share
    /// ambience and muffling.
    pub fn update(&mut self, player: &Player, world: &World, rain: f32, others: &[(&Player, &World, f32)], dt: f64) {
        let listeners = || std::iter::once((player, world, rain)).chain(others.iter().copied());
        self.listen(listeners().map(|(p, w, _)| (w.generator.dimension, p)));
        self.level = world.generator.dimension;
        if self.tx.is_none() {
            return;
        }
        // Fully muffled only when everyone is underwater, so one diver
        // doesn't deafen the others.
        let wet = listeners().filter(|&(p, world, _)| p.head_in_water(world)).count();
        let muffle = wet as f32 / (1 + others.len()) as f32;
        if muffle != self.muffle {
            self.muffle = muffle;
            self.send(Command::Muffle(muffle));
        }

        // A jump of more than a few blocks in one frame is a teleport, not a walk.
        let moved = self.prev_pos.map_or(glam::DVec3::ZERO, |p| player.pos - p);
        let moved = if moved.length_squared() > 16.0 { glam::DVec3::ZERO } else { moved };
        self.prev_pos = Some(player.pos);
        if player.on_ground
            && !player.in_water
            && let Some(b) = ground_block(player, world)
        {
            if self.ground != Some(b) {
                self.prefetch_block(b);
            }
            self.ground = Some(b);
        }
        // v1.0 second gap round R16: Java's steps and strokes
        // (`Entity.move`); landings sound from the fall damage
        // ([`Audio::fall_sounds`]), as Java's `causeFallDamage` plays them, and
        // a jump makes none.
        let mut state = std::mem::take(&mut self.steps);
        self.player_steps(player, world, moved, &mut state, None);
        self.steps = state;
        // `Entity.doWaterSplashEffect`: entering water splashes at
        // `min(1, √(x²·0.2 + y² + z²·0.2) · 0.2)` of the move a tick, the
        // high-speed splash from 0.25, pitch `1 ± 0.4`.
        if player.in_water && !self.was_in_water && !player.flying {
            let v = player.vel / 20.0;
            let speed = ((v.x * v.x * 0.2 + v.y * v.y + v.z * v.z * 0.2).sqrt() * 0.2).min(1.0) as f32;
            let pitch = self.spread(0.4);
            if speed < 0.25 {
                self.play_in(SoundSource::Players, Sound::Splash, None, speed, (pitch, pitch));
            } else {
                let cue = voxelcraft::event_cues::Cue::PlayerSplashHighSpeed;
                self.play_in(SoundSource::Players, Sound::Event(cue), None, speed, (pitch, pitch));
            }
        }

        self.was_in_water = player.in_water;

        // Ambience: re-evaluated twice a second, faded by the mixer. Each
        // loop plays at the loudest level any listener would hear.
        self.ambience_timer -= dt;
        if self.ambience_timer <= 0.0 {
            self.ambience_timer = 0.5;
            self.caves.clear();
            let (mut wind, mut cave, mut rain) = (0.0f32, 0.0f32, 0.0f32);
            let mut caption_rain = 0.0f32;
            for (p, world, rain_here) in listeners() {
                let eye = p.eye();
                let underwater = p.head_in_water(world);
                let (w, c, covered) = ambience(eye, world);
                // Positional drips, like captions, still come from the
                // host's level. A shared loop uses each view's own world.
                if c > 0.5 && world.generator.dimension == self.level {
                    self.caves.push(eye);
                }
                wind = wind.max(if underwater { w * 0.3 } else { w });
                cave = cave.max(c);
                // Rain drums on the roof when sheltered and fades out deep underground.
                let r = rain_here
                    * (1.0 - c)
                    * if underwater {
                        0.2
                    } else if covered {
                        0.4
                    } else {
                        1.0
                    };
                rain = rain.max(r);
                if world.generator.dimension == self.level {
                    caption_rain = caption_rain.max(r);
                }
            }
            self.send(Command::Ambience { wind, cave, rain });
            // Java's rain plays `weather.rain` again and again around the
            // player; the loop here refreshes its caption instead.
            if caption_rain > 0.05 && self.show_subtitles && !self.muted {
                let time = self.clock.elapsed().as_secs_f64();
                self.subtitles.play(Sound::Rain, self.listeners[0].1, true, caption_rain, time);
            }
        }
        if !self.caves.is_empty() {
            self.drip_timer -= dt;
            if self.drip_timer <= 0.0 {
                self.drip_timer = self.rng.range(4.0, 14.0) as f64;
                let eye = self.caves[self.rng.next_u32() as usize % self.caves.len()];
                let off = DVec3::new(
                    self.rng.range(-8.0, 8.0) as f64,
                    self.rng.range(1.0, 5.0) as f64,
                    self.rng.range(-8.0, 8.0) as f64,
                );
                self.local_only(|audio| audio.play(Sound::Drip, Some(eye + off), 0.7, (0.85, 1.15)));
            }
        }
    }
}

/// The solid block under the player's feet (centre first, then corners so
/// standing on an edge still finds it).
fn ground_block(player: &Player, world: &World) -> Option<Block> {
    let y = player.pos.y - 0.05;
    let w = HALF_WIDTH - 0.01;
    [(0.0, 0.0), (-w, -w), (w, -w), (-w, w), (w, w)].into_iter().find_map(|(dx, dz)| {
        let p = DVec3::new(player.pos.x + dx, y, player.pos.z + dz).floor().as_ivec3();
        world.get_block(p).filter(|b| b.is_solid())
    })
}

/// Wind and cave ambience levels (0..1) at the listener, and whether
/// something overhead shelters it.
fn ambience(eye: DVec3, world: &World) -> (f32, f32, bool) {
    // Inline types choose their ambient sounds explicitly, including
    // silence. Shelter still changes the sound of the rain.
    let d = world.generator.dimension;
    if d == crate::world::terrain::Dimension::End {
        return (0.0, 0.0, false);
    }
    if d == crate::world::terrain::Dimension::Nether {
        return (0.0, 1.0, true);
    }
    let p = eye.floor().as_ivec3();
    let covered = (1..=32).any(|dy| world.get_block(p + IVec3::Y * dy).is_some_and(|b| b.is_opaque()));
    // Named Nether levels already have their biome loops. A named End
    // type can still have weather outside the End, so keep its shelter.
    if d.visuals().inline || d.skybox() != crate::world::terrain::Dimension::Overworld {
        return (0.0, 0.0, covered);
    }
    let surface = world.generator.column(p.x, p.z).height;
    let depth = (surface - p.y) as f32;
    let cave = if covered { ((depth - 4.0) / 12.0).clamp(0.0, 1.0) } else { 0.0 };
    let altitude = ((eye.y as f32 - world.generator.sea_level() as f32) / 80.0).clamp(0.0, 1.0);
    let shelter = if covered { 0.5 } else { 1.0 };
    let wind = (1.0 - cave) * (0.35 + 0.65 * altitude) * shelter;
    (wind, cave, covered)
}

/// v1.0 R17b: the sound Device option's requests to the audio thread.
pub(crate) enum DeviceRequest {
    /// Play on this device (empty: the system default).
    Use(String),
    /// Look for output devices again.
    List,
}

/// v1.0 Track 3: the audio thread's work once the device is open: render
/// each lazy sound on its first use and pass its play on to the mixer,
/// until the game drops its `Audio` (`stop` closes) or stops asking.
/// v1.0 R17b: it also changes the output device when asked, and every
/// second checks for one lost, a new system default (when following it)
/// or the chosen device coming back (`SoundEngine.shouldChangeDevice`).
pub(crate) fn serve(
    bank: &Bank,
    synth: &crossbeam_channel::Receiver<Synth>,
    mixer: &Sender<Command>,
    stop: &crossbeam_channel::Receiver<()>,
    mut device: Option<(&crossbeam_channel::Receiver<DeviceRequest>, &mut device::Output)>,
) {
    // Without an output (tests), the device's channels never fire.
    let never = crossbeam_channel::never();
    let requests = device.as_ref().map_or(&never, |(requests, _)| *requests);
    let check = if device.is_some() {
        crossbeam_channel::tick(std::time::Duration::from_secs(1))
    } else {
        crossbeam_channel::never()
    };
    loop {
        crossbeam_channel::select! {
            recv(stop) -> _ => return,
            recv(synth) -> msg => {
                let Ok(Synth { sound, play }) = msg else { return };
                bank.ensure(sound);
                if let Some(play) = play {
                    // A full queue drops it, as for any other sound.
                    let _ = mixer.try_send(play);
                }
            }
            recv(requests) -> msg => match (msg, device.as_mut()) {
                (Ok(DeviceRequest::Use(name)), Some((_, output))) => output.choose(name),
                (Ok(DeviceRequest::List), Some((_, output))) => output.list(),
                _ => return,
            },
            recv(check) -> _ => {
                if let Some((_, output)) = device.as_mut() {
                    output.check();
                }
            }
        }
    }
}

/// Output device setup (cpal). v1.0 R17b: the mixer is shared with the
/// stream's callback, so the stream can be closed and opened again on
/// another device (Java's sound Device option) without losing it.
pub(crate) mod device {
    use std::sync::Mutex;

    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use cpal::{FromSample, SampleFormat, SizedSample, Stream, StreamConfig};

    use super::*;

    /// The output devices last found, by name.
    #[derive(Default)]
    pub struct Found {
        pub names: Vec<String>,
        pub at: Option<Instant>,
    }

    /// A device's name, as the option saves it.
    fn name(device: &cpal::Device) -> Option<String> {
        device.description().ok().map(|d| d.name().to_string())
    }

    pub struct Output {
        mixer: Arc<Mutex<Mixer>>,
        stream: Option<Stream>,
        /// The device chosen (empty: the system default) and the one playing.
        wanted: String,
        playing: Option<String>,
        /// Whether the stream reported an error (a device unplugged).
        lost: Arc<std::sync::atomic::AtomicBool>,
        found: Arc<Mutex<Found>>,
        /// The system default's name when last checked.
        default: Option<String>,
        /// A failure to open was logged; quiet retries until one works.
        failed: bool,
    }

    impl Output {
        /// Opens the stream on `wanted` (or the default). An error means no
        /// device could be opened at all.
        pub fn open(mixer: Mixer, wanted: String, found: Arc<Mutex<Found>>) -> Result<Self, String> {
            let mut output = Self {
                mixer: Arc::new(Mutex::new(mixer)),
                stream: None,
                wanted,
                playing: None,
                lost: Arc::default(),
                found,
                default: None,
                failed: false,
            };
            output.list();
            output.reopen()?;
            Ok(output)
        }

        /// Looks for the output devices again.
        pub fn list(&mut self) {
            let host = cpal::default_host();
            let names: Vec<String> =
                host.output_devices().map(|devices| devices.filter_map(|d| name(&d)).collect()).unwrap_or_default();
            self.default = host.default_output_device().and_then(|d| name(&d));
            let mut found = self.found.lock().unwrap_or_else(|e| e.into_inner());
            *found = Found { names, at: Some(Instant::now()) };
        }

        pub fn choose(&mut self, wanted: String) {
            if wanted == self.wanted {
                return;
            }
            self.wanted = wanted;
            if let Err(e) = self.reopen() {
                log::warn!("audio: {e}");
            }
        }

        /// `shouldChangeDevice`, once a second: the device was lost, the
        /// system default changed while following it, or the chosen device
        /// came back.
        pub fn check(&mut self) {
            let lost = self.lost.swap(false, std::sync::atomic::Ordering::AcqRel);
            let host = cpal::default_host();
            let default = host.default_output_device().and_then(|d| name(&d));
            let moved = self.wanted.is_empty() && default != self.default;
            let back = !self.wanted.is_empty() && self.playing.as_deref() != Some(self.wanted.as_str()) && {
                self.list();
                self.found.lock().unwrap_or_else(|e| e.into_inner()).names.contains(&self.wanted)
            };
            self.default = default;
            if lost || moved || back || self.stream.is_none() {
                if lost {
                    log::info!("audio device was lost");
                }
                match self.reopen() {
                    Ok(()) => self.failed = false,
                    Err(e) if !self.failed => {
                        log::warn!("audio: {e}");
                        self.failed = true;
                    }
                    Err(_) => {}
                }
            }
        }

        /// Closes the stream and opens one on the wanted device, or the
        /// default when it isn't there.
        fn reopen(&mut self) -> Result<(), String> {
            self.stream = None;
            self.playing = None;
            let host = cpal::default_host();
            let device = if self.wanted.is_empty() {
                None
            } else {
                host.output_devices()
                    .ok()
                    .and_then(|mut all| all.find(|d| name(d).as_deref() == Some(self.wanted.as_str())))
            };
            let device = match device {
                Some(device) => device,
                None => host.default_output_device().ok_or("no audio output device")?,
            };
            let supported = device.default_output_config().map_err(|e| e.to_string())?;
            let format = supported.sample_format();
            let config: StreamConfig = supported.into();
            self.mixer.lock().unwrap_or_else(|e| e.into_inner()).set_out_rate(config.sample_rate as f32);
            let (mixer, lost) = (Arc::clone(&self.mixer), Arc::clone(&self.lost));
            let stream = match format {
                SampleFormat::F32 => build::<f32>(&device, &config, mixer, lost),
                SampleFormat::I16 => build::<i16>(&device, &config, mixer, lost),
                SampleFormat::U16 => build::<u16>(&device, &config, mixer, lost),
                SampleFormat::I32 => build::<i32>(&device, &config, mixer, lost),
                SampleFormat::F64 => build::<f64>(&device, &config, mixer, lost),
                other => return Err(format!("unsupported sample format {other}")),
            }?;
            stream.play().map_err(|e| e.to_string())?;
            self.playing = name(&device);
            log::info!(
                "audio output: {} ({} Hz, {} channels, {format})",
                self.playing.as_deref().unwrap_or("unnamed device"),
                config.sample_rate,
                config.channels
            );
            self.stream = Some(stream);
            Ok(())
        }
    }

    fn build<T: SizedSample + FromSample<f32>>(
        device: &cpal::Device,
        config: &StreamConfig,
        mixer: Arc<Mutex<Mixer>>,
        lost: Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<Stream, String> {
        let channels = (config.channels as usize).clamp(1, 64);
        let mut scratch = [0.0f32; 2048];
        let chunk = scratch.len() / channels * channels;
        device
            .build_output_stream(
                *config,
                move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                    // Only a device change takes the lock elsewhere.
                    let mut mixer = mixer.lock().unwrap_or_else(|e| e.into_inner());
                    for out in data.chunks_mut(chunk) {
                        let tmp = &mut scratch[..out.len()];
                        mixer.render(tmp, channels);
                        for (d, s) in out.iter_mut().zip(tmp.iter()) {
                            *d = T::from_sample(*s);
                        }
                    }
                },
                move |e| {
                    log::warn!("audio stream error: {e}");
                    lost.store(true, std::sync::atomic::Ordering::Release);
                },
                None,
            )
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
pub(crate) mod named_tests;
#[cfg(test)]
mod tests;
