//! v1.13 Track 4: sound events played and stopped by name
//! ([`Audio::play_named`]), with a resource pack written to a temporary
//! folder.

use std::path::PathBuf;

use crossbeam_channel::{Receiver, bounded};
use voxelcraft::resource_pack::{Repository, Stack, sounds};

use super::mixer::{Event, PackBuffers, RecordCommand};
use super::*;

const TONE: &[u8] = include_bytes!("../../tests/fixtures/sounds/tone.ogg");

/// The pack's events. `mypack` is a namespace of its own.
const SOUNDS: &str = r#"{
    "roar": {"subtitle": "subtitles.mypack.roar", "sounds": [
        {"name": "mypack:roar", "weight": 3, "volume": 0.5, "pitch": 1.5, "attenuation_distance": 32},
        "mypack:hiss"]},
    "hiss": {"sounds": ["mypack:hiss"]},
    "theme": {"subtitle": "subtitles.mypack.theme",
        "sounds": [{"name": "mypack:theme", "stream": true, "volume": 0.5}]},
    "nested": {"sounds": [{"name": "mypack:hiss", "type": "event", "volume": 0.5, "pitch": 0.5}]},
    "bell": {"sounds": [{"name": "block.bell.use", "type": "event", "volume": 0.5}]},
    "disc": {"sounds": [{"name": "music_disc.cat", "type": "event"}]},
    "loop": {"sounds": [{"name": "mypack:loop", "type": "event"}]},
    "nothing": {"subtitle": "subtitles.mypack.nothing", "sounds": []},
    "broken": {"subtitle": "subtitles.mypack.broken", "sounds": ["mypack:broken"]},
    "gone": {"sounds": ["mypack:gone"]}
}"#;

const JAVA: &str = r#"{
    "music_disc.cat": {"replace": true, "sounds": [{"name": "mypack:theme", "stream": true}]},
    "music_disc.13": {"replace": true, "sounds": [{"name": "mypack:theme", "stream": true}]},
    "block.glass.break": {"replace": true, "sounds": [{"name": "block.bell.use", "type": "event"}]},
    "block.bell.use": {"subtitle": "subtitles.mypack.bell", "sounds": []}
}"#;

/// The test pack's folder, removed with it.
pub(crate) struct Pack(PathBuf);

impl Pack {
    pub(crate) fn new(name: &str) -> Self {
        Self::with_java(name, JAVA)
    }

    pub(crate) fn with_java(name: &str, java: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("voxelcraft-named-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let files: [(&str, &[u8]); 7] = [
            ("pack.mcmeta", br#"{"pack":{"min_format":[104,0],"max_format":[104,0],"description":"Test"}}"#),
            ("assets/mypack/sounds.json", SOUNDS.as_bytes()),
            ("assets/minecraft/sounds.json", java.as_bytes()),
            ("assets/mypack/sounds/roar.ogg", TONE),
            ("assets/mypack/sounds/hiss.ogg", TONE),
            ("assets/mypack/sounds/theme.ogg", TONE),
            ("assets/mypack/sounds/broken.ogg", b"OggS"),
        ];
        for (path, bytes) in files {
            let path = dir.join("test").join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }
        Pack(dir)
    }

    fn stack(&self) -> Stack {
        let mut repo = Repository::new(Some(self.0.clone()));
        repo.set_selected(&["vanilla".into(), "file/test".into()]);
        Stack::open(&repo)
    }
}

impl Drop for Pack {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What an [`Audio`] with no device would have sent to one.
pub(crate) struct Ear {
    pub(crate) rx: Receiver<Command>,
    synth: Receiver<Synth>,
    streams: Receiver<RecordCommand>,
    buffers: Receiver<PackBuffers>,
}

/// One play that reached the mixer.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Heard {
    pub(crate) level: Dimension,
    /// `None` for a pack's file.
    pub(crate) sound: Option<Sound>,
    pub(crate) stream: bool,
    pub(crate) source: SoundSource,
    pub(crate) pos: Option<[f32; 3]>,
    pub(crate) gain: f32,
    pub(crate) range: f32,
    buf: u16,
    pub(crate) pitch: f32,
    event: Option<Event>,
}

impl Ear {
    /// Gives `audio` somewhere to play, with `pack`'s sounds or none.
    pub(crate) fn new(audio: &mut Audio, pack: Option<&Pack>) -> Ear {
        let (tx, rx) = bounded(1024);
        let (synth_tx, synth) = bounded(1024);
        let (records_tx, streams) = bounded(64);
        let (pack_tx, buffers) = bounded(4);
        audio.muted = false;
        audio.tx = Some(tx);
        audio.synth = Some(synth_tx);
        audio.records_tx = Some(records_tx);
        audio.pack_tx = Some(pack_tx);
        let ear = Ear { rx, synth, streams, buffers };
        if let Some(pack) = pack {
            let registry = sounds::load(&pack.stack());
            audio.set_pack_sounds(pack::PackSounds::new(&pack.stack(), registry.clone(), 1));
            audio.set_pack_streams(pack.stack(), registry);
        }
        ear.heard();
        ear
    }

    /// The plays since the last call.
    pub(crate) fn heard(&self) -> Vec<Heard> {
        self.heard_with(|_| {})
    }

    /// Also inspect commands in the order the mixer would process them.
    pub(crate) fn heard_with(&self, observe: impl FnMut(&Command)) -> Vec<Heard> {
        let later = self.synth.try_iter().filter_map(|s| s.play);
        let plays = self.rx.try_iter().chain(later).inspect(observe).filter_map(|c| match c {
            Command::Play { level, sound, gain, pitch, source, pos, range, event, .. } => {
                Some(Heard { level, sound: Some(sound), stream: false, source, pos, gain, range, buf: 0, pitch, event })
            }
            Command::PlayPack { level, buf, gain, pitch, source, pos, range, event, .. } => Some(Heard {
                level,
                sound: None,
                stream: false,
                source,
                pos,
                gain,
                range,
                buf,
                pitch,
                event: Some(event),
            }),
            _ => None,
        });
        let streams = self.streams.try_iter().filter_map(|c| match c {
            RecordCommand::Play { level, gain, source, pos, range, event, .. } => Some(Heard {
                level,
                sound: None,
                stream: true,
                source,
                pos,
                gain,
                range,
                buf: 0,
                pitch: 1.0,
                event: Some(event),
            }),
            _ => None,
        });
        plays.chain(streams).collect()
    }
}

fn audio(name: &str) -> (Audio, Ear, Pack) {
    let mut audio = Audio::silent();
    let pack = Pack::new(name);
    let ear = Ear::new(&mut audio, Some(&pack));
    (audio, ear, pack)
}

fn bell() -> Sound {
    pack::own("minecraft:block.bell.use").unwrap()
}

const AT: DVec3 = DVec3::new(1.0, 2.0, 3.0);

/// The horn's instance volume is 16, even though the original synth's
/// calibrated gain is 1. Its replacement has volume 0.5 and distance 24.
const HORN: &str = r#"{
    "item.goat_horn.sound.0": {"replace":true, "subtitle":"subtitles.test.horn",
        "sounds":[{"name":"mypack:hiss", "volume":0.5, "attenuation_distance":24}]},
    "item.goat_horn.sound.1": {"replace":true,
        "sounds":[{"name":"mypack:theme", "type":"event", "volume":0.25}]},
    "item.goat_horn.sound.2": {"replace":true,
        "sounds":[{"name":"block.bell.use", "type":"event", "volume":0.25}]},
    "item.goat_horn.sound.3": {"replace":true, "subtitle":"subtitles.test.silent", "sounds":[]},
    "item.goat_horn.sound.4": {"sounds":[{"name":"mypack:hiss", "volume":0.5, "attenuation_distance":24}]},
    "block.fire.ambient": {"replace":true,
        "sounds":[{"name":"mypack:hiss", "volume":2.0, "attenuation_distance":12}]}
}"#;

fn check_caption(a: &mut Audio, at: DVec3, range: f64, text: &str) {
    let mut shown = |distance| a.subtitles(at + DVec3::X * distance, DVec3::NEG_Z, DVec3::X);
    let inside = shown(range - 0.01);
    assert_eq!(inside.len(), 1, "{inside:?}");
    assert_eq!(&*inside[0].text, text);
    assert!(shown(range).is_empty());
}

#[test]
fn loud_replacements_use_the_instance_volume_and_the_selected_entry() {
    use voxelcraft::event_cues::Cue;
    let mut a = Audio::silent();
    let pack = Pack::with_java("horn", HORN);
    let ear = Ear::new(&mut a, Some(&pack));
    a.set_subtitles(true);
    a.tap = Some(Vec::new());
    let horn = Sound::Horn(0);
    a.play(horn, Some(AT), 1., (1., 1.));
    let heard = ear.heard();
    let [h] = heard.as_slice() else { panic!("{heard:?}") };
    assert_eq!((h.sound, h.stream, h.gain, h.range, h.event), (None, false, 8., 192., Some(horn.into())));
    assert_eq!(a.tap.as_ref().unwrap()[0], (horn, Some(AT), 1., (1., 1.), SoundSource::Records, None));
    check_caption(&mut a, AT, 192., "subtitles.test.horn");

    // A streamed file through two events: 16 × 0.25 × 0.5 = 2.
    a.play(Sound::Horn(1), Some(AT), 1., (1., 1.));
    let heard = ear.heard();
    assert_eq!((heard[0].stream, heard[0].gain, heard[0].range), (true, 2., 32.));
    // A redirect to a built-in sound inherits its file distance, not
    // the bell's usual instance volume of 2.
    a.play(Sound::Horn(2), Some(AT), 1., (1., 1.));
    let heard = ear.heard();
    assert_eq!((heard[0].sound, heard[0].gain, heard[0].range), (Some(bell()), 1., 64.));
    assert_eq!(heard[0].event, Some(Sound::Horn(2).into()));
    a.subtitles.clear();
    a.play(Sound::Horn(3), Some(AT), 1., (1., 1.));
    assert!(ear.heard().is_empty() && a.subtitles.is_empty());

    // An explicit volume supersedes the usual one, for a command or a
    // game event with its own rolled volume.
    a.play_named(SoundSource::Players, "item.goat_horn.sound.0", Some(AT), 1.5, 1.);
    let heard = ear.heard();
    assert_eq!((heard[0].gain, heard[0].range), (0.75, 24.));
    check_caption(&mut a, AT, 24., "subtitles.test.horn");
    a.play_event_with(Cue::FireAmbient, Some(AT), None, 1.75, 1.);
    let heard = ear.heard();
    assert_eq!((heard[0].gain, heard[0].range), (3.5, 42.));
    a.play_event_at(Cue::FireAmbient, Some(AT), None, 1.);
    let heard = ear.heard();
    assert_eq!((heard[0].gain, heard[0].range), (4., 48.));
    a.play_event_unattenuated(Cue::FireAmbient, AT);
    assert!(ear.heard()[0].range.is_infinite());
}

#[test]
fn an_appended_entry_and_the_original_share_a_caption_but_keep_their_own_ranges() {
    let mut a = Audio::silent();
    let pack = Pack::with_java("horn-append", HORN);
    let ear = Ear::new(&mut a, Some(&pack));
    a.set_subtitles(true);
    a.rng = Rng::new(123);
    let mut picked = [false; 2];
    for _ in 0..32 {
        a.subtitles.clear();
        a.play(Sound::Horn(4), Some(AT), 0.75, (1., 1.));
        let heard = ear.heard();
        let [h] = heard.as_slice() else { panic!("{heard:?}") };
        if let Some(sound) = h.sound {
            assert_eq!((sound, h.gain), (Sound::Horn(4), 0.75));
            check_caption(&mut a, AT, 256., "Goat Horn plays");
            picked[0] = true;
        } else {
            assert_eq!((h.gain, h.range), (8., 192.));
            check_caption(&mut a, AT, 192., "Goat Horn plays");
            picked[1] = true;
        }
    }
    assert_eq!(picked, [true; 2]);
}

/// A real mixer, with the same 440 Hz test signal at three distances.
#[test]
fn a_replacement_horn_fades_linearly_to_the_caption_boundary() {
    let pack = Pack::with_java("horn-mix", HORN);
    let peak = |distance| {
        let mut a = Audio::silent();
        let ear = Ear::new(&mut a, Some(&pack));
        let mut mixer = Mixer::new(Arc::new(Bank::empty()), ear.rx, 48_000., 1.).with_pack_sounds(ear.buffers);
        a.play(Sound::Horn(0), Some(DVec3::X * distance), 1., (1., 1.));
        let mut out = [0.0; 2 * 512];
        mixer.render(&mut out, 2);
        out.into_iter().map(f32::abs).fold(0., f32::max)
    };
    let near = peak(0.);
    assert!(near > 0.05 && near < 0.2, "unity gain for test tone, got {near}");
    assert!((peak(96.) / near - 0.5).abs() < 1e-4);
    assert_eq!(peak(192.), 0.);
}

#[test]
fn record_gain_is_applied_once_and_captions_follow_its_range() {
    let mut a = Audio::silent();
    let pack = Pack::with_java(
        "records",
        r#"{
        "music_disc.cat": {"replace":true, "subtitle":"subtitles.test.disc",
            "sounds":[{"name":"mypack:theme", "stream":true, "volume":0.5, "attenuation_distance":20}]},
        "music_disc.13": {"replace":true, "subtitle":"subtitles.test.disc",
            "sounds":[{"name":"mypack:theme", "volume":0.125, "attenuation_distance":20}]}
    }"#,
    );
    let ear = Ear::new(&mut a, Some(&pack));
    a.set_subtitles(true);
    let mut peaks = Vec::new();
    for (disc, expected_gain, expected_range) in [("cat", 1., 40.), ("13", 0.5, 20.)] {
        a.subtitles.clear();
        assert!(a.start_record(IVec3::ZERO, disc));
        let RecordCommand::Start { mut feed, gain, range, pos, .. } = ear.streams.try_recv().unwrap() else {
            panic!("expected a record to start");
        };
        assert_eq!((gain, range, pos), (expected_gain, expected_range, [0.5; 3]));
        check_caption(&mut a, DVec3::splat(0.5), f64::from(range), "subtitles.test.disc");
        let started = Instant::now();
        let mut peak = 0.0f32;
        while !feed.ended() {
            while let Some(s) = feed.pop() {
                peak = peak.max(s.abs());
            }
            assert!(started.elapsed().as_secs() < 20, "decoder stalled");
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
        peaks.push(peak);
    }
    assert!(peaks[0] > 0.05);
    assert_eq!(peaks[0], peaks[1], "the decoder must leave the gain to the mixer");
}

#[test]
fn a_parrot_uses_the_wardens_clicks_and_the_dragons_call_in_its_own_category() {
    use voxelcraft::event_cues::Cue;
    let mut a = Audio::silent();
    let ear = Ear::new(&mut a, None);
    a.tap = Some(Vec::new());
    for (cue, call, gain, rate) in [
        (Cue::ParrotImitateWarden, Sound::Warden(crate::entity::warden::Cue::TendrilClicks), 0.8, 2.0),
        (Cue::ParrotImitateEnderDragon, Sound::Event(Cue::EnderDragonAmbient), 0.2, 1.8),
    ] {
        let bird = Sound::Event(cue);
        a.play_event_at(cue, Some(AT), None, 0.9);
        let heard = ear.heard();
        let [h] = heard.as_slice() else { panic!("{heard:?}") };
        assert_eq!((h.sound, h.source, h.event), (Some(call), SoundSource::Neutral, Some(bird.into())));
        assert_eq!((h.gain, h.pitch, h.range), (0.7 * gain, 0.9 * rate, 16.));
        let tap = a.tap.as_mut().unwrap().pop().unwrap();
        assert_eq!(tap, (bird, Some(AT), 0.7, (0.9, 0.9), SoundSource::Neutral, None));

        // On a player's shoulder, the final pitch is clamped after scaling.
        a.play_event_with(cue, Some(AT), Some(SoundSource::Players), 1., 1.15);
        let heard = ear.heard();
        assert_eq!((heard[0].source, heard[0].gain, heard[0].pitch), (SoundSource::Players, gain, 2.));
        a.play_named(SoundSource::Neutral, cue.event(), Some(AT), 1., 1.);
        let heard = ear.heard();
        assert_eq!((heard[0].sound, heard[0].gain, heard[0].pitch), (Some(call), gain, rate));

        // Standalone sound exports use the same original source.
        let rendered = bird.render(0);
        assert!((0..call.variants()).any(|variant| {
            let expected = dsp::resample(&call.render(variant), rate);
            rendered.iter().copied().eq(expected.into_iter().map(|s| s * gain))
        }));
    }
}

#[test]
fn a_pack_can_replace_either_the_imitation_or_the_imitated_call() {
    use voxelcraft::event_cues::Cue;
    let mut a = Audio::silent();
    let pack = Pack::with_java(
        "imitations",
        r#"{
        "entity.warden.tendril_clicks": {"replace":true,
            "sounds":[{"name":"mypack:hiss", "pitch":0.75, "volume":0.5, "attenuation_distance":30}]},
        "entity.parrot.imitate.ender_dragon": {"replace":true, "sounds":[{"name":"mypack:roar", "pitch":0.75}]}
    }"#,
    );
    let ear = Ear::new(&mut a, Some(&pack));
    for (cue, gain, pitch, range) in
        [(Cue::ParrotImitateWarden, 0.7 * 0.8 * 0.5, 1.5, 30.), (Cue::ParrotImitateEnderDragon, 0.7, 0.75, 16.)]
    {
        a.play_event_at(cue, Some(AT), None, 1.);
        let heard = ear.heard();
        let [h] = heard.as_slice() else { panic!("{heard:?}") };
        assert_eq!((h.sound, h.event, h.source), (None, Some(Sound::Event(cue).into()), SoundSource::Neutral));
        assert_eq!((h.gain, h.pitch, h.range), (gain, pitch, range));
    }
}

#[test]
fn weapon_entry_modifiers_belong_to_the_selected_file() {
    use crate::weapons::Cue;
    let mut a = Audio::silent();
    let ear = Ear::new(&mut a, None);
    a.rng = Rng::new(42);
    let mut rates = [false; 3];
    for _ in 0..64 {
        a.play(Sound::Weapon(Cue::TridentReturn), Some(AT), 1., (1., 1.));
        let heard = ear.heard();
        let h = &heard[0];
        assert_eq!((h.gain, h.range), (1., 128.));
        rates[[0.8, 1., 1.2].iter().position(|&p| p == h.pitch).unwrap()] = true;
    }
    assert_eq!(rates, [true; 3]);
    a.play(Sound::Weapon(Cue::TridentHitGround), Some(AT), 1., (1.2, 1.2));
    let heard = ear.heard();
    assert_eq!((heard[0].gain, heard[0].pitch, heard[0].range), (0.9, 1.2, 16.));
    a.play(Sound::Weapon(Cue::WindBurst), Some(AT), 1., (0.7, 0.7));
    let heard = ear.heard();
    assert_eq!((heard[0].pitch, heard[0].range), (0.7 * 1.25, 32.));
    let pack = Pack::with_java(
        "weapon",
        r#"{
        "item.trident.return": {"replace":true, "sounds":[{"name":"mypack:hiss", "pitch":1.1}]}
    }"#,
    );
    let ear = Ear::new(&mut a, Some(&pack));
    a.play(Sound::Weapon(Cue::TridentReturn), Some(AT), 1., (1., 1.));
    let heard = ear.heard();
    assert_eq!((heard[0].sound, heard[0].pitch, heard[0].range), (None, 1.1, 160.));
}

#[test]
fn a_bubble_column_applies_only_the_selected_entrys_volume() {
    use voxelcraft::event_cues::Cue;
    let mut a = Audio::silent();
    let pack = Pack::with_java(
        "bubble-volume",
        r#"{
        "block.bubble_column.whirlpool_ambient": {"replace":true, "sounds":[{"name":"mypack:hiss", "volume":0.5}]}
    }"#,
    );
    let ear = Ear::new(&mut a, Some(&pack));
    for (cue, volume) in [(Cue::BubbleColumnUpwardsAmbient, 0.6), (Cue::BubbleColumnWhirlpoolAmbient, 0.5)] {
        a.play_event_with(cue, Some(AT), None, 0.3, 0.95);
        let heard = ear.heard();
        let [h] = heard.as_slice() else { panic!("{heard:?}") };
        assert_eq!((h.source, h.gain, h.pitch, h.range), (SoundSource::Blocks, 0.3 * volume, 0.95, 16.));
    }
}

#[test]
fn a_packs_event_plays_its_entries_by_weight_with_their_volume_and_pitch() {
    let (mut a, ear, _pack) = audio("weights");
    let mut count = [0; 2];
    for _ in 0..500 {
        a.play_named(SoundSource::Hostile, "mypack:roar", Some(AT), 4.0, 1.0);
        let heard = ear.heard();
        let [h] = heard.as_slice() else { panic!("one play, not {heard:?}") };
        assert_eq!((h.source, h.pos, h.sound, h.stream), (SoundSource::Hostile, Some([1.0, 2.0, 3.0]), None, false));
        // The volume above 1 only carries it farther: the mixer's voice
        // is at most 1.
        if h.pitch == 1.5 {
            assert_eq!((h.gain, h.range), (2.0, 64.0));
            count[0] += 1;
        } else {
            assert_eq!((h.gain, h.range, h.pitch), (4.0, 64.0, 1.0));
            count[1] += 1;
        }
    }
    // 3 to 1.
    assert!((325..=425).contains(&count[0]), "{count:?}");
}

#[test]
fn mannequin_falls_reach_the_neutral_channel_without_a_pack() {
    let mut audio = Audio::silent();
    let ear = Ear::new(&mut audio, None);
    for (event, sound) in [
        ("entity.generic.big_fall", Sound::Land),
        ("entity.generic.small_fall", Sound::Event(voxelcraft::event_cues::Cue::PlayerSmallFall)),
    ] {
        audio.play_named(SoundSource::Neutral, event, Some(AT), 1., 1.);
        let heard = ear.heard();
        assert_eq!(heard.len(), 1);
        assert_eq!((heard[0].source, heard[0].sound), (SoundSource::Neutral, Some(sound)));
    }
}

#[test]
fn the_games_own_sounds_follow_the_commands_volume_and_pitch() {
    let mut a = Audio::silent();
    let ear = Ear::new(&mut a, None);
    let mut play = |event: &str, volume, pitch| {
        a.play_named(SoundSource::Master, event, Some(AT), volume, pitch);
        ear.heard()
    };
    // Bells ring at volume 2, 32 blocks; a command's volume is its own.
    let heard = play("minecraft:block.bell.use", 1.0, 1.0);
    assert_eq!(heard.len(), 1);
    assert_eq!((heard[0].sound, heard[0].gain, heard[0].range), (Some(bell()), 1.0, 16.0));
    assert_eq!((heard[0].event, heard[0].source), (None, SoundSource::Master));
    let heard = play("block.bell.use", 4.0, 0.0);
    assert_eq!((heard[0].gain, heard[0].range, heard[0].pitch), (1.0, 64.0, 0.5));
    assert_eq!(play("block.bell.use", 0.25, 9.0)[0].pitch, 2.0);
    // What nobody has, and what nobody should send.
    for event in ["mypack:roar", "", ":", "minecraft:", "mypack:block.bell.use", "block.bell", "\u{0}", "a:b:c"] {
        assert_eq!(play(event, 1.0, 1.0), [], "{event:?}");
    }
    for (volume, pitch) in [(0.0, 1.0), (-1.0, 1.0), (f32::NAN, 1.0), (f32::INFINITY, 1.0), (1.0, f32::NAN)] {
        assert_eq!(play("block.bell.use", volume, pitch), [], "{volume} {pitch}");
    }
    let far = play("block.bell.use", f32::MAX, 1.0);
    assert_eq!((far.len(), far[0].gain), (1, 1.0));
    a.play_named(SoundSource::Master, "block.bell.use", Some(DVec3::NAN), 1.0, 1.0);
    a.suppress(true);
    a.play_named(SoundSource::Master, "block.bell.use", None, 1.0, 1.0);
    assert_eq!(ear.heard(), []);
}

#[test]
fn an_entry_can_name_another_event() {
    let (mut a, ear, _pack) = audio("nested");
    let mut play = |event: &str| {
        a.play_named(SoundSource::Master, event, None, 1.0, 1.0);
        ear.heard()
    };
    let h = play("mypack:nested");
    assert_eq!((h.len(), h[0].gain, h[0].pitch, h[0].sound), (1, 0.5, 0.5, None));
    let nested = h[0].event;
    assert_ne!(nested, play("mypack:hiss")[0].event, "it stops by the event asked for");
    // The game's own sound, for the pack's event.
    let h = play("mypack:bell");
    assert_eq!((h[0].sound, h[0].gain), (Some(bell()), 0.5));
    assert!(matches!(h[0].event, Some(Event::Named(_))));
    // A disc's file, streamed as the disc's is.
    assert!(play("mypack:disc")[0].stream);
    // An event that names only itself plays nothing, and ends.
    assert_eq!(play("mypack:loop"), []);
    // An event of the game's own that a pack points at another plays that
    // one, by name or as the game plays it.
    let glass = pack::own("minecraft:block.glass.break").unwrap();
    let h = play("block.glass.break");
    assert_eq!((h[0].sound, h[0].event), (Some(bell()), Some(Event::Own(glass))));
    a.play(glass, None, 1.0, (1.0, 1.0));
    let h = ear.heard();
    assert_eq!((h[0].sound, h[0].event), (Some(bell()), Some(Event::Own(glass))));
}

#[test]
fn captions_come_from_the_pack_and_only_for_what_plays() {
    let (mut a, _ear, _pack) = audio("captions");
    a.set_subtitles(true);
    let mut captions = |event: &str, volume, ear: DVec3| {
        a.subtitles.clear();
        a.play_named(SoundSource::Master, event, Some(DVec3::ZERO), volume, 1.0);
        a.subtitles(ear, DVec3::NEG_Z, DVec3::X).iter().map(|s| s.text.to_string()).collect::<Vec<_>>()
    };
    let near = DVec3::X * 2.0;
    assert_eq!(captions("mypack:theme", 1.0, near), ["subtitles.mypack.theme"]);
    // As far as it is heard: 16 blocks, or 32 at volume 4 times its 0.5.
    assert_eq!(captions("mypack:theme", 1.0, DVec3::X * 20.0), [""; 0]);
    assert_eq!(captions("mypack:theme", 4.0, DVec3::X * 20.0), ["subtitles.mypack.theme"]);
    // None of its own, nothing to play, a file that isn't one, unknown.
    for event in ["mypack:hiss", "mypack:nothing", "mypack:broken", "mypack:gone", "mypack:what"] {
        assert_eq!(captions(event, 1.0, near), [""; 0], "{event}");
    }
    // The pack adds nothing to the bell without `replace`: Java's caption.
    assert_eq!(captions("block.bell.use", 1.0, near), ["Bell rings"]);
}

/// The whole way: a pack's sounds and streams heard, and stopped by name
/// and category, on a real mixer.
#[test]
fn stopsound_stops_a_packs_event_and_nothing_else() {
    let (mut a, ear, pack) = audio("stop");
    let mut mixer = Mixer::new(Arc::new(Bank::empty()), ear.rx.clone(), 48_000.0, 1.0)
        .with_pack_sounds(ear.buffers.clone())
        .with_records(ear.streams.clone());
    let mut out = vec![0.0; 2 * 64];
    let mut playing = |mixer: &mut Mixer| {
        mixer.render(&mut out, 2);
        (mixer.active_voices(), mixer.active_records())
    };
    let play = |a: &mut Audio, event: &str, source| a.play_named(source, event, None, 1.0, 1.0);
    assert_eq!(playing(&mut mixer), (0, 0));
    play(&mut a, "mypack:roar", SoundSource::Hostile);
    play(&mut a, "mypack:hiss", SoundSource::Blocks);
    play(&mut a, "mypack:theme", SoundSource::Music);
    play(&mut a, "music_disc.13", SoundSource::Records);
    assert_eq!(playing(&mut mixer), (2, 2));
    // Neither an unknown event nor the wrong category stops any.
    a.stop_named(None, "mypack:what");
    a.stop_named(None, "block.bell.use");
    a.stop_named(Some(SoundSource::Blocks), "mypack:roar");
    a.stop_named(Some(SoundSource::Blocks), "mypack:theme");
    assert_eq!(playing(&mut mixer), (2, 2));
    a.stop_named(Some(SoundSource::Hostile), "mypack:roar");
    assert_eq!(playing(&mut mixer), (1, 2));
    a.stop_named(None, "mypack:theme");
    assert_eq!(playing(&mut mixer), (1, 1));
    a.stop_named(None, "minecraft:music_disc.13");
    assert_eq!(playing(&mut mixer), (1, 0));
    // One played right after a stop, before the mixer has seen either,
    // plays on.
    a.stop_named(None, "mypack:theme");
    play(&mut a, "mypack:theme", SoundSource::Music);
    assert_eq!(playing(&mut mixer), (1, 1));
    a.stop(Some(SoundSource::Music), None);
    assert_eq!(playing(&mut mixer), (1, 0));
    a.stop(None, None);
    assert_eq!(playing(&mut mixer), (0, 0));

    // It is the file that is heard: the tone, then its end.
    play(&mut a, "mypack:theme", SoundSource::Music);
    let (mut peak, mut tone) = (0.0f32, vec![0.0; 2 * 64]);
    let started = Instant::now();
    while playing(&mut mixer).1 > 0 {
        mixer.render(&mut tone, 2);
        peak = tone.iter().fold(peak, |p, s| p.max(s.abs()));
        assert!(started.elapsed().as_secs() < 20, "the stream ends");
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
    assert!(peak > 0.05, "{peak}");
    // Applying packs again stops what the old ones play.
    play(&mut a, "mypack:hiss", SoundSource::Blocks);
    play(&mut a, "mypack:theme", SoundSource::Music);
    assert_eq!(playing(&mut mixer), (1, 1));
    let registry = sounds::load(&pack.stack());
    a.set_pack_sounds(pack::PackSounds::new(&pack.stack(), registry.clone(), 2));
    a.set_pack_streams(pack.stack(), registry);
    assert_eq!(playing(&mut mixer), (0, 0));

    // The same pack file, streamed event and block position in two views.
    // Neither a targeted stop nor replacing a block in one reaches the other.
    let (here, there) = (Dimension::Overworld, Dimension::Nether);
    let player = Player::new(DVec3::ZERO);
    a.listen([(here, &player), (there, &player)]);
    for level in [here, there] {
        a.set_level(level);
        play(&mut a, "mypack:hiss", SoundSource::Blocks);
        play(&mut a, "mypack:theme", SoundSource::Blocks);
        assert!(a.start_record(IVec3::ZERO, "cat"));
    }
    assert_eq!(playing(&mut mixer), (2, 4));
    a.stop_record(IVec3::ZERO);
    assert_eq!(playing(&mut mixer), (2, 3));
    a.stop(Some(SoundSource::Blocks), None);
    assert_eq!(playing(&mut mixer), (1, 2));
    a.stop(None, None);
    assert_eq!(playing(&mut mixer), (1, 2));
    a.set_level(here);
    a.stop(None, None);
    assert_eq!(playing(&mut mixer), (0, 0));
}

/// However many are asked for, the mixer plays eight streams and the
/// queues hold what they hold.
#[test]
fn a_flood_of_streams_is_bounded() {
    let (mut a, ear, _pack) = audio("flood");
    let mut mixer =
        Mixer::new(Arc::new(Bank::empty()), ear.rx.clone(), 48_000.0, 1.0).with_records(ear.streams.clone());
    for _ in 0..200 {
        a.play_named(SoundSource::Music, "mypack:theme", None, 1.0, 1.0);
    }
    mixer.render(&mut [0.0; 2], 2);
    assert!(mixer.active_records() <= 8);
}
