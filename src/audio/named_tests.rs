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
        let dir = std::env::temp_dir().join(format!("voxelcraft-named-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let files: [(&str, &[u8]); 7] = [
            ("pack.mcmeta", br#"{"pack":{"min_format":[104,0],"max_format":[104,0],"description":"Test"}}"#),
            ("assets/mypack/sounds.json", SOUNDS.as_bytes()),
            ("assets/minecraft/sounds.json", JAVA.as_bytes()),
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
    pitch: f32,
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
        let later = self.synth.try_iter().filter_map(|s| s.play);
        let plays = self.rx.try_iter().chain(later).filter_map(|c| match c {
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
