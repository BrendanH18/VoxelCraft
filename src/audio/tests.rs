use std::sync::{Arc, OnceLock};

use super::dsp::{self, RATE};
use super::export::{stats, wav_bytes};
use super::mixer::{Command, Ear, MAX_OTHERS, MAX_VOICES, Mixer, linear_attenuation, pan_gains};
use super::sounds::{Call, ContainerCue, Material, Voice, material};
use super::*;
use crate::world::gadgets::Instrument;

fn bank() -> Arc<Bank> {
    static BANK: OnceLock<Arc<Bank>> = OnceLock::new();
    BANK.get_or_init(|| Arc::new(Bank::synthesize())).clone()
}

#[test]
fn every_sound_renders_clean_buffers() {
    let bank = bank();
    for sound in Sound::all() {
        let (first, count) = bank.variants(sound);
        assert_eq!(count as u32, sound.variants(), "{}", sound.name());
        for v in 0..count {
            let buf = &bank.buffers[first + v];
            let name = format!("{}#{v}", sound.name());
            assert!(buf.len() > samples_ms(20), "{name} too short: {}", buf.len());
            assert!(buf.len() < samples_ms(13_000), "{name} too long");
            assert!(buf.iter().all(|s| s.is_finite() && s.abs() <= 1.0), "{name} out of range");
            let s = stats(buf);
            assert!(s.peak > 0.1 && s.peak <= 0.95, "{name} peak {}", s.peak);
            assert!(s.rms > 0.005, "{name} nearly silent");
            assert!(s.dc.abs() < 0.01, "{name} DC offset {}", s.dc);
            if sound.is_loop() {
                // Seamless: the wrap-around step is no bigger than typical steps.
                let jump = (buf[0] - buf[buf.len() - 1]).abs();
                let typical = buf.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
                assert!(jump <= typical, "{name} loop seam {jump} > {typical}");
            } else {
                // Faded at both ends: no clicks at buffer boundaries.
                assert!(s.edge < 0.01, "{name} edge {}", s.edge);
            }
        }
    }
}

fn samples_ms(ms: u32) -> usize {
    (ms as f32 / 1000.0 * RATE) as usize
}

#[test]
fn materials_have_distinct_character() {
    let bank = bank();
    let brightness = |s: Sound| {
        let (first, count) = bank.variants(s);
        (0..count).map(|v| stats(&bank.buffers[first + v]).zcr_hz).sum::<f32>() / count as f32
    };
    // Stone is crunchier/brighter than dirt; glass shatter is the brightest break.
    assert!(brightness(Sound::Break(Material::Stone)) > brightness(Sound::Break(Material::Dirt)) * 1.5);
    assert!(brightness(Sound::Break(Material::Glass)) > brightness(Sound::Break(Material::Stone)));
    // Landing thud is low.
    assert!(brightness(Sound::Land) < 500.0);
    // Steps are shorter than breaks.
    for m in Material::ALL {
        let len = |s: Sound| bank.buffers[bank.variants(s).0].len();
        assert!(len(Sound::Step(m)) < len(Sound::Break(m)), "{m:?}");
    }
}

#[test]
fn block_materials() {
    assert_eq!(material(Block::STONE), Material::Stone);
    assert_eq!(material(Block::DIAMOND_ORE), Material::Stone);
    assert_eq!(material(Block::PLANKS), Material::Wood);
    assert_eq!(material(Block::GRASS), Material::Grass);
    assert_eq!(material(Block::SNOWY_GRASS), Material::Snow);
    assert_eq!(material(Block::SPRUCE_LEAVES), Material::Leaves);
    assert_eq!(material(Block::GLASS), Material::Glass);
    assert_eq!(material(Block::flowing_water(3)), Material::Water);
    assert_eq!(material(Block::GRAVEL), Material::Gravel);
    assert_eq!(material(Block::SAND), Material::Sand);
    // Every sound key is unique and dense.
    let mut keys: Vec<usize> = Sound::all().map(Sound::key).collect();
    keys.sort();
    assert_eq!(keys, (0..Sound::COUNT).collect::<Vec<_>>());
}

#[test]
fn attenuation_curve() {
    // v1.0 second gap round R16: Java's linear falloff for every sound.
    assert_eq!(linear_attenuation(0.0, 16.0), 1.0);
    assert_eq!(linear_attenuation(8.0, 16.0), 0.5);
    assert_eq!(linear_attenuation(16.0, 16.0), 0.0);
    assert_eq!(linear_attenuation(32.0, 16.0), 0.0);
    assert_eq!(Sound::Click.java_range(), 16.0);
    // `sounds.json`'s own distances, and louder sounds carry farther.
    assert_eq!(Sound::Container(super::sounds::ContainerCue::ChestOpen).java_range(), 12.0);
    assert_eq!(Sound::Explosion.java_range(), 64.0);
    assert_eq!(Sound::Note(Instrument::ALL[0]).java_range(), 48.0);
    assert_eq!(Sound::Warden(crate::entity::warden::Cue::Step).java_range(), 160.0);
}

#[test]
fn panning() {
    // Facing +X (yaw 0): right is +Z, as in `Player`.
    let (l, r) = pan_gains([0.0, 0.0, 5.0], 0.0);
    assert!(r > l * 2.0, "source on the right: {l} {r}");
    let (l, r) = pan_gains([0.0, 0.0, -5.0], 0.0);
    assert!(l > r * 2.0, "source on the left: {l} {r}");
    let (l, r) = pan_gains([5.0, 0.0, 0.0], 0.0);
    assert!((l - 1.0).abs() < 1e-5 && (r - 1.0).abs() < 1e-5, "straight ahead is centred");
    let (l, r) = pan_gains([0.0, 4.0, 0.0], 1.0);
    assert_eq!((l, r), (1.0, 1.0), "straight above is centred");
    // Turning 90° to the right (yaw +π/2 faces +Z) puts a +Z source ahead.
    let (l, r) = pan_gains([0.0, 0.0, 5.0], std::f32::consts::FRAC_PI_2);
    assert!((l - r).abs() < 1e-4);
    // Behind is slightly quieter than in front; power is otherwise constant.
    let front = pan_gains([5.0, 0.0, 0.0], 0.0);
    let back = pan_gains([-5.0, 0.0, 0.0], 0.0);
    assert!(back.0 < front.0);
    let (l, r) = pan_gains([3.0, 0.0, 4.0], 0.0);
    let behind = 0.9 + 0.1 * 0.6;
    assert!(((l * l + r * r) / (behind * behind) - 2.0).abs() < 1e-4);
}

fn test_mixer(buf: Vec<f32>) -> (Mixer, crossbeam_channel::Sender<Command>) {
    let (tx, rx) = crossbeam_channel::bounded(1024);
    (Mixer::new(Arc::new(Bank::uniform(buf)), rx, RATE, 1.0), tx)
}

fn listeners(list: &[Ear]) -> Command {
    let mut ears = [Ear::default(); MAX_OTHERS + 1];
    ears[..list.len()].copy_from_slice(list);
    Command::Listeners { count: list.len() as u8, ears }
}

fn play(gain: f32, pos: Option<[f32; 3]>) -> Command {
    play_in(SoundSource::Ui, gain, pos)
}

fn play_in(source: SoundSource, gain: f32, pos: Option<[f32; 3]>) -> Command {
    play_at(Dimension::default(), source, gain, pos)
}

fn play_at(level: Dimension, source: SoundSource, gain: f32, pos: Option<[f32; 3]>) -> Command {
    Command::Play { level, sound: Sound::Click, variant: 0, gain, pitch: 1.0, source, pos, range: 0.0, event: None }
}

#[test]
fn mixer_plays_voice_unchanged() {
    let buf: Vec<f32> = (0..1000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
    let (mut mixer, tx) = test_mixer(buf.clone());
    tx.send(play(0.8, None)).unwrap();
    let mut out = vec![0.0; 2 * 1200];
    mixer.render(&mut out, 2);
    for i in 0..999 {
        assert!((out[2 * i] - buf[i] * 0.8).abs() < 1e-5, "frame {i}");
        assert_eq!(out[2 * i], out[2 * i + 1]);
    }
    assert!(out[2 * 1100..].iter().all(|&s| s == 0.0), "voice ended");
    assert_eq!(mixer.active_voices(), 0);
}

#[test]
fn mixer_resamples_and_mixes_channels() {
    let buf = vec![0.25; 4800];
    // Device at 24 kHz: a 48 kHz buffer plays at double step, half the frames.
    let (tx, rx) = crossbeam_channel::bounded(16);
    let mut mixer = Mixer::new(Arc::new(Bank::uniform(buf)), rx, RATE / 2.0, 1.0);
    tx.send(play(1.0, None)).unwrap();
    tx.send(play(1.0, None)).unwrap();
    let mut out = vec![0.0; 3000];
    mixer.render(&mut out, 1); // mono
    assert!((out[10] - 0.5).abs() < 1e-5, "two voices sum: {}", out[10]);
    assert!(out[2390] > 0.4 && out[2410] == 0.0, "half as many frames at half the rate");
}

#[test]
fn mixer_limits_and_caps_voices() {
    let buf = vec![0.9; 48_000];
    let (mut mixer, tx) = test_mixer(buf);
    for _ in 0..300 {
        tx.send(play(1.0, None)).unwrap();
    }
    let mut out = vec![0.0; 2 * 4096];
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_voices(), MAX_VOICES);
    assert_eq!(MAX_VOICES, 247, "Java's static channel pool on OpenAL Soft");
    assert!(out.iter().all(|s| s.abs() <= 1.0 && s.is_finite()));
    assert!(out[out.len() - 1] > 0.8, "limited but still loud: {}", out[out.len() - 1]);
}

#[test]
fn mixer_master_and_distance() {
    let buf = vec![0.5; 48_000];
    let (mut mixer, tx) = test_mixer(buf);
    tx.send(listeners(&[Ear::default()])).unwrap();
    // Out of earshot: never becomes a voice.
    tx.send(play(1.0, Some([17.0, 0.0, 0.0]))).unwrap();
    let mut out = vec![0.0; 2 * 512];
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_voices(), 0);
    // To the right, 10 blocks away: attenuated and panned right.
    tx.send(play(1.0, Some([0.0, 0.0, 10.0]))).unwrap();
    mixer.render(&mut out, 2);
    let (l, r) = (out[1000], out[1001]);
    let (pl, pr) = pan_gains([0.0, 0.0, 10.0], 0.0);
    let a = linear_attenuation(10.0, 16.0) * 0.5;
    assert!((l - pl * a).abs() < 1e-4 && (r - pr * a).abs() < 1e-4, "{l} {r}");
    // Muting fades to silence within a few blocks.
    tx.send(Command::Volume(SoundSource::Master, 0.0)).unwrap();
    for _ in 0..20 {
        mixer.render(&mut out, 2);
    }
    assert!(out.iter().all(|s| s.abs() < 1e-3));
}

/// v1.0 final Track F4: a goat horn is heard linearly to 256 blocks and a
/// jukebox's song to 64 (Java's `Attenuation.LINEAR` to `16 * volume`),
/// where an ordinary sound has gone quiet at 16.
#[test]
fn horns_and_discs_reach_java_s_linear_range() {
    assert_eq!(Sound::Horn(3).java_range(), 256.0);
    assert_eq!(Sound::Disc(Instrument::ALL[0]).java_range(), 64.0);
    assert!((linear_attenuation(128.0, 256.0) - 0.5).abs() < 1e-6);
    assert_eq!(linear_attenuation(300.0, 256.0), 0.0);
    for (sound, dist) in [(Sound::Horn(0), 200.0f32), (Sound::Disc(Instrument::ALL[0]), 48.0)] {
        let (mut mixer, tx) = test_mixer(vec![0.5; 48_000]);
        tx.send(listeners(&[Ear::default()])).unwrap();
        let pos = Some([dist, 0.0, 0.0]);
        tx.send(Command::Play {
            level: Dimension::default(),
            sound,
            variant: 0,
            gain: 1.0,
            pitch: 1.0,
            source: SoundSource::Records,
            pos,
            range: 0.0,
            event: None,
        })
        .unwrap();
        let mut out = vec![0.0; 2 * 512];
        mixer.render(&mut out, 2);
        assert_eq!(mixer.active_voices(), 1, "{} heard at {dist} blocks", sound.name());
        let expected = linear_attenuation(dist, sound.java_range()) * 0.5;
        let (pl, pr) = pan_gains([dist, 0.0, 0.0], 0.0);
        assert!((out[1000] - pl * expected).abs() < 1e-4 && (out[1001] - pr * expected).abs() < 1e-4);
    }
    // A disc out of its range takes no voice.
    let (mut mixer, tx) = test_mixer(vec![0.5; 48_000]);
    tx.send(listeners(&[Ear::default()])).unwrap();
    let sound = Sound::Disc(Instrument::ALL[0]);
    tx.send(Command::Play {
        level: Dimension::default(),
        sound,
        variant: 0,
        gain: 1.0,
        pitch: 1.0,
        source: SoundSource::Records,
        pos: Some([65.0, 0.0, 0.0]),
        range: 0.0,
        event: None,
    })
    .unwrap();
    mixer.render(&mut vec![0.0; 2 * 512], 2);
    assert_eq!(mixer.active_voices(), 0);
}

/// v1.0 final Track F4: the eight horns are distinct, the disc's notes
/// share the note block's buffers, and the mobs that borrowed a voice
/// have their own.
#[test]
fn horns_discs_and_own_voices_have_their_own_buffers() {
    let bank = bank();
    let first = |s: Sound| bank.variants(s).0;
    let horns: std::collections::BTreeSet<usize> = (0..8).map(|k| first(Sound::Horn(k))).collect();
    assert_eq!(horns.len(), 8);
    for i in Instrument::ALL {
        assert_eq!(bank.variants(Sound::Disc(i)), bank.variants(Sound::Note(i)));
    }
    for k in 0..8 {
        let (start, _) = bank.variants(Sound::Horn(k));
        let secs = bank.buffers[start].len() as f32 / RATE;
        assert!((3.0..9.0).contains(&secs), "horn {k} lasts {secs} s");
    }
    for v in [
        Voice::IronGolem,
        Voice::Llama,
        Voice::Camel,
        Voice::SnowGolem,
        Voice::Phantom,
        Voice::Silverfish,
        Voice::Turtle,
    ] {
        assert_ne!(first(Sound::Mob(v, Call::Hurt)), first(Sound::Mob(Voice::Cow, Call::Hurt)));
        assert_eq!(Sound::Mob(v, Call::Hurt).java_event().unwrap(), format!("entity.{}.hurt", v.name()));
    }
    assert_eq!(Sound::Mob(Voice::BabyTurtle, Call::Death).java_event().unwrap(), "entity.turtle.death_baby");
    assert_eq!(Sound::Horn(7).java_event().unwrap(), "item.goat_horn.sound.7");
}

#[test]
fn a_lan_tap_keeps_mob_steps_and_strokes_but_leaves_player_steps_and_drips_local() {
    use crate::world::terrain::Generator;

    let generator = Generator::new(1).sibling(Dimension::Nether);
    let mut world = World::new_headless(Arc::new(generator), Default::default(), 2);
    world.load_test_column(glam::IVec2::ZERO, 63);
    let mut player = Player::new(DVec3::new(8.5, 64., 8.5));
    player.on_ground = true;
    let mut audio = Audio::silent();
    let ear = super::named_tests::Ear::new(&mut audio, None);
    audio.tap = Some(Vec::new());
    audio.update(&player, &world, 0., &[], 6.);
    let step = block_sounds::play(Block::STONE, BlockCue::Step).unwrap().0;
    audio.block_step(Block::STONE, player.pos, SoundSource::Hostile);
    player.pos.x += 1.;
    audio.update(&player, &world, 0., &[], 0.05);
    player.pos.x += 1.;
    player.in_water = true;
    player.vel = DVec3::X * 4.;
    audio.update(&player, &world, 0., &[], 0.05);
    let heard = ear.heard();
    assert!(heard.iter().any(|s| s.sound == Some(Sound::Drip)));
    let steps = heard.iter().filter(|s| s.sound == Some(step) && s.source == SoundSource::Players);
    assert_eq!(steps.count(), 2, "one dry step and one muffled step");
    let tapped = audio.tap.unwrap();
    assert_eq!(tapped.iter().map(|s| s.0).collect::<Vec<_>>(), [step, Sound::Swim, Sound::Splash]);
    assert_eq!(tapped[0].4, SoundSource::Hostile);
}

#[test]
fn split_screen_leaving_a_world_stops_voices_and_resets_the_mixer() {
    let mut audio = Audio::silent();
    let ear = super::named_tests::Ear::new(&mut audio, None);
    let player = Player::new(DVec3::splat(100.0));
    audio.listen([(Dimension::End, &player), (Dimension::Nether, &player)]);
    audio.set_level(Dimension::End);
    audio.prev_pos = Some(player.pos);
    audio.tap = Some(vec![]);
    audio.leave_world();
    assert_eq!(audio.listener_count, 1);
    assert_eq!(audio.level, Dimension::Overworld);
    assert!(audio.listens_to(Dimension::Overworld));
    assert_eq!(audio.prev_pos, None);
    assert!(audio.tap.is_none());
    let commands: Vec<_> = ear.rx.try_iter().collect();
    assert!(commands.iter().any(|c| matches!(c, Command::Stop { level: None, source: None, sound: None })));
    let last = commands.iter().rev().find_map(|c| match c {
        Command::Listeners { count, ears } => Some((*count, ears[0].level)),
        _ => None,
    });
    assert_eq!(last, Some((1, Dimension::Overworld)));
}

#[test]
fn split_screen_players_hear_nearby_sounds() {
    let buf = vec![0.5; 48_000];
    let (mut mixer, tx) = test_mixer(buf);
    let other = Ear { pos: [500.0, 0.0, 0.0], ..Default::default() };
    tx.send(listeners(&[Ear::default(), other])).unwrap();
    // Far from the host but beside the other player: heard at their ear.
    tx.send(play(1.0, Some([500.0, 0.0, 2.0]))).unwrap();
    let mut out = vec![0.0; 2 * 512];
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_voices(), 1);
    let (pl, pr) = pan_gains([0.0, 0.0, 2.0], 0.0);
    let a = linear_attenuation(2.0, 16.0) * 0.5;
    assert!((out[1000] - pl * a).abs() < 1e-4 && (out[1001] - pr * a).abs() < 1e-4);
    // Once that player is gone, a new sound there is out of earshot.
    tx.send(listeners(&[Ear::default()])).unwrap();
    tx.send(play(1.0, Some([500.0, 0.0, 2.0]))).unwrap();
    mixer.render(&mut out, 2);
    assert!(mixer.active_voices() <= 1);
}

#[test]
fn split_screen_voices_use_only_the_ears_in_their_level() {
    let host = Ear::default();
    let other = Ear { level: Dimension::Nether, yaw: std::f32::consts::PI, ..host };
    let pos = Some([0.0, 0.0, 2.0]);
    for directional in [false, true] {
        let (mut mixer, _) = test_mixer(vec![0.25; 4096]);
        mixer.apply(Command::Directional(directional));
        let mut out = [0.0; 1024];
        // Coincident ears face opposite directions. Only the Nether ear
        // should pan this source, even with the host first on a tie.
        mixer.apply(listeners(&[host, other]));
        mixer.apply(play_at(other.level, SoundSource::Blocks, 1.0, pos));
        mixer.render(&mut out, 2);
        assert!(out[1022] > out[1023] && out[1023] > 0.0);
        // No Nether view left. Neither the playing voice, a new one nor
        // a sound with no distance falloff can leak to the host.
        mixer.apply(listeners(&[host]));
        for at in [pos, None] {
            mixer.apply(play_at(other.level, SoundSource::Blocks, 1.0, at));
        }
        mixer.render(&mut out, 2);
        assert!(out.iter().all(|&sample| sample == 0.0));
        assert_eq!(mixer.active_voices(), 0);
        // The host's sound has no listener nearby in its own level.
        mixer.apply(listeners(&[Ear { pos: [100.0; 3], ..host }, other]));
        mixer.apply(play_at(host.level, SoundSource::Blocks, 1.0, pos));
        mixer.render(&mut out, 2);
        assert_eq!(mixer.active_voices(), 0);
    }
}

#[test]
fn split_screen_matching_instance_ids_update_and_stop_independently() {
    let (mut mixer, _) = test_mixer(vec![0.25; 4096]);
    let host = Ear::default();
    let other = Ear { level: Dimension::Nether, ..host };
    mixer.apply(listeners(&[host, other]));
    let mut out = [0.0; 1024];
    mixer.apply(instance(7, 0.25, true, true));
    mixer.apply(instance_at(other.level, 7, 1.0, true, true));
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_instances(), 2);
    assert_eq!(out[1023], 0.3125);
    mixer.apply(instance_at(other.level, 7, 0.5, true, false));
    mixer.apply(Command::StopInstance((host.level, 7)));
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_instances(), 1);
    assert_eq!(out[1023], 0.125);
    mixer.apply(Command::Stop { level: Some(host.level), source: None, sound: None });
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_instances(), 1);
    mixer.apply(listeners(&[host]));
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_instances(), 0);
    assert!(out.iter().all(|&sample| sample == 0.0));
}

#[test]
fn muffle_removes_highs() {
    // Alternating samples = Nyquist tone; the underwater low-pass kills it.
    let buf: Vec<f32> = (0..96_000).map(|i| if i % 2 == 0 { 0.3 } else { -0.3 }).collect();
    let (mut mixer, tx) = test_mixer(buf);
    tx.send(play(1.0, None)).unwrap();
    tx.send(Command::Muffle(1.0)).unwrap();
    let mut out = vec![0.0; 2 * 48_000];
    mixer.render(&mut out, 2);
    let tail = &out[out.len() - 2000..];
    assert!(tail.iter().all(|s| s.abs() < 0.01), "high tone muffled");
}

#[test]
fn partial_muffle_keeps_more_highs() {
    // One of two split-screen players underwater muffles the mix halfway.
    let tone = |muffle: f32| {
        let buf: Vec<f32> =
            (0..96_000).map(|i| 0.3 * (i as f32 * 2000.0 * std::f32::consts::TAU / 48_000.0).sin()).collect();
        let (mut mixer, tx) = test_mixer(buf);
        tx.send(play(1.0, None)).unwrap();
        tx.send(Command::Muffle(muffle)).unwrap();
        let mut out = vec![0.0; 2 * 48_000];
        mixer.render(&mut out, 2);
        let tail = &out[out.len() - 4000..];
        (tail.iter().map(|s| s * s).sum::<f32>() / tail.len() as f32).sqrt()
    };
    let (half, full) = (tone(0.5), tone(1.0));
    assert!(half > 2.0 * full, "half {half} vs full {full}");
}

#[test]
fn ambience_loops_fade_in() {
    let (tx, rx) = crossbeam_channel::bounded(16);
    let mut mixer = Mixer::new(bank(), rx, RATE, 1.0);
    let mut out = vec![0.0; 2 * 4800];
    mixer.render(&mut out, 2);
    assert!(out.iter().all(|&s| s == 0.0), "silent until requested");
    tx.send(Command::Ambience { wind: 1.0, cave: 0.0, rain: 0.0 }).unwrap();
    for _ in 0..20 {
        mixer.render(&mut out, 2);
    }
    let rms = (out.iter().map(|s| s * s).sum::<f32>() / out.len() as f32).sqrt();
    assert!(rms > 0.03, "wind audible after fading in: {rms}");
}

#[test]
fn wav_header() {
    let bytes = wav_bytes(&[0.0, 1.0, -1.0]);
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..16], b"WAVEfmt ");
    assert_eq!(bytes.len(), 44 + 6);
    assert_eq!(i16::from_le_bytes([bytes[46], bytes[47]]), 32767);
    assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), RATE as u32);
}

#[test]
fn fades_and_finish() {
    let mut rng = dsp::Rng::new(1);
    let buf = dsp::noise(&mut rng, 4800, |_| 1.0);
    let out = dsp::finish(buf, 0.5);
    assert!((stats(&out).peak - 0.5).abs() < 1e-5);
    assert!(out[0].abs() < 1e-6 && out[out.len() - 1].abs() < 1e-3);
}

#[test]
fn synthesis_is_fast() {
    let start = std::time::Instant::now();
    let startup = Bank::startup();
    let startup_ms = start.elapsed().as_secs_f64() * 1000.0;
    println!(
        "the startup bank: {:.1} s of audio ({:.1} MB) in {startup_ms:.1} ms",
        startup.total_samples() as f32 / RATE,
        startup.total_samples() as f32 * 4.0 / 1e6
    );
    assert!(startup_ms < 2000.0, "startup synthesis took {startup_ms} ms");
}

/// The mixer's heaviest load: one second of 48 kHz stereo with every voice
/// busy, positional, plus both ambient loops and the underwater filter.
/// `each` sees the mixer and each rendered block; returns the time the
/// mixing took (the bank is built before the clock starts).
fn mix_a_busy_second(mut each: impl FnMut(&Mixer, &[f32])) -> std::time::Duration {
    let (tx, rx) = crossbeam_channel::bounded(1024);
    let mut mixer = Mixer::new(bank(), rx, RATE, 1.0);
    tx.send(Command::Ambience { wind: 1.0, cave: 1.0, rain: 1.0 }).unwrap();
    tx.send(Command::Muffle(1.0)).unwrap();
    let mut out = vec![0.0; 2 * 512];
    let start = std::time::Instant::now();
    for block in 0..94 {
        for i in 0..MAX_VOICES {
            let pos = Some([i as f32 - 16.0, 0.0, 3.0]);
            let _ = tx.try_send(Command::Play {
                level: Dimension::default(),
                sound: Sound::Break(Material::Glass),
                variant: i as u32,
                gain: 1.0,
                pitch: 1.1,
                source: SoundSource::Blocks,
                pos,
                range: 0.0,
                event: None,
            });
        }
        tx.send(listeners(&[Ear { pos: [0.0, 0.0, block as f32 * 0.01], yaw: 0.3, ..Default::default() }])).unwrap();
        mixer.render(&mut out, 2);
        each(&mixer, &out);
    }
    start.elapsed()
}

#[test]
fn mixer_mixes_a_busy_second_cleanly() {
    // The load `mixer_is_cheap` times, checked for what it renders: every
    // voice taken, and every sample finite, limited and not all silence.
    let (mut peak, mut loudest) = (0, 0.0f32);
    mix_a_busy_second(|mixer, out| {
        assert!(out.iter().all(|s| s.is_finite() && s.abs() <= 1.0), "unlimited or broken samples");
        peak = peak.max(mixer.active_voices());
        loudest = out.iter().fold(loudest, |m, s| m.max(s.abs()));
    });
    assert_eq!(peak, MAX_VOICES, "every voice busy");
    assert!(loudest > 0.01, "the busy second is audible: loudest sample {loudest}");
}

/// The mixer's wall-clock budget: its heaviest second in under a quarter
/// of a second. Beside the rest of the suite on CI's 4-core Linux runner one
/// measurement took 256 to 293 ms on commits that didn't touch audio
/// (issue #193), so the ordinary test run skips it. CI's "Audio mixer timing"
/// step runs it alone after the tests, and it keeps the fastest of five
/// runs, as the time the work itself takes is the least any run shows.
#[test]
#[ignore = "wall-clock timing: CI runs it alone after the tests (issue #193)"]
fn mixer_is_cheap() {
    let runs: Vec<f64> = (0..5).map(|_| mix_a_busy_second(|_, _| {}).as_secs_f64() * 1000.0).collect();
    let ms = runs.iter().copied().fold(f64::INFINITY, f64::min);
    println!("1 s of audio with {MAX_VOICES} voices mixed in {ms:.2} ms (fastest of {runs:.2?})");
    assert!(ms < 250.0, "mixing too slow: {ms} ms per second of audio");
}

#[test]
fn copper_notes_have_their_own_keys_events_and_timbres() {
    let bank = bank();
    let last = Sound::Environment(*voxelcraft::env_cues::Cue::ALL.last().unwrap()).key();
    assert_eq!(last, 2037, "the pre-copper keys are stable");
    let mut previous = f32::INFINITY;
    let events = ["trumpet", "trumpet_exposed", "trumpet_weathered", "trumpet_oxidized"];
    for (index, (voice, event)) in Instrument::TRUMPETS.into_iter().zip(events).enumerate() {
        let sound = Sound::Note(voice);
        assert_eq!(sound.key(), last + 1 + index);
        assert_eq!(Sound::from_key(sound.key()), Some(sound));
        assert_eq!(sound.java_event(), Some(format!("block.note_block.{event}")));
        assert_eq!(sound.source(), SoundSource::Records);
        assert_eq!(sound.java_loudness(), 3.0);
        assert_eq!(sound.java_range(), 48.0);
        let (first, count) = bank.variants(sound);
        assert_eq!(count, 1);
        // Adjacent-sample differences weight the high harmonics more.
        // Normalise by total energy so a volume change alone cannot pass.
        let buf = &bank.buffers[first][..samples_ms(100)];
        let high: f32 = buf.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum();
        let brightness = high / buf.iter().map(|s| s * s).sum::<f32>();
        assert!(brightness > 0.0 && brightness < previous, "{voice:?}: {brightness}");
        previous = brightness;
    }
}

#[test]
fn every_sound_round_trips_through_its_key() {
    for sound in Sound::all() {
        assert_eq!(Sound::from_key(sound.key()), Some(sound));
    }
    assert_eq!(Sound::from_key(Sound::COUNT), None);
}

#[test]
fn every_sound_plays_in_a_java_category() {
    use SoundSource::*;
    for sound in Sound::all() {
        let source = sound.source();
        assert!(!matches!(source, Master | Music), "{}: Master and Music are not sound categories", sound.name());
    }
    // Where Java plays the matching sound event.
    let expect = [
        (Sound::Break(Material::Stone), Blocks),
        (Sound::Place(Material::Wood), Blocks),
        (Sound::Door(true), Blocks),
        (Sound::Bell, Blocks),
        (Sound::Explosion, Blocks),
        (Sound::Step(Material::Grass), Players),
        (Sound::Hurt, Players),
        (Sound::Pop, Players),
        (Sound::Orb, Players),
        (Sound::Note(Instrument::ALL[0]), Records),
        (Sound::Rain, Weather),
        (Sound::Wind, Ambient),
        (Sound::Cave, Ambient),
        (Sound::Click, Ui),
        (Sound::Fuse, Hostile),
        (Sound::Scream, Hostile),
        (Sound::DragonGrowl, Hostile),
        (Sound::PortalSpawn, Hostile),
        (Sound::EyeDeath, Neutral),
        (Sound::Mob(Voice::Zombie, Call::Hurt), Hostile),
        (Sound::Mob(Voice::Hoglin, Call::Ambient), Hostile),
        (Sound::Mob(Voice::Cow, Call::Death), Neutral),
        (Sound::Mob(Voice::Villager, Call::Ambient), Neutral),
        (Sound::Mob(Voice::Strider, Call::Ambient), Neutral),
        // `Monster.getSoundSource`: the endermite's calls are hostile.
        (Sound::Mob(Voice::Endermite, Call::Hurt), Hostile),
        (Sound::Mob(Voice::Endermite, Call::Death), Hostile),
    ];
    for (sound, source) in expect {
        assert_eq!(sound.source(), source, "{}", sound.name());
    }
    // Every category is used by some sound (or is Master/Music).
    for source in SoundSource::ALL.into_iter().skip(2) {
        assert!(Sound::all().any(|s| s.source() == source), "{source:?} has no sounds");
    }
}

#[test]
fn categories_have_java_labels_and_unique_option_keys() {
    let labels: Vec<_> = SoundSource::ALL.iter().map(|s| s.label()).collect();
    assert_eq!(
        labels,
        [
            "Master Volume",
            "Music",
            "Jukebox/Note Blocks",
            "Weather",
            "Blocks",
            "Hostile Mobs",
            "Friendly Mobs",
            "Players",
            "Ambient/Environment",
            "UI"
        ]
    );
    for (i, source) in SoundSource::ALL.into_iter().enumerate() {
        assert_eq!(source.index(), i);
        assert_eq!(SoundSource::from_option_key(source.option_key()), Some(source));
    }
    assert_eq!(SoundSource::from_option_key("volume"), Some(SoundSource::Master));
    assert_eq!(SoundSource::from_option_key("music_volume"), Some(SoundSource::Music));
    assert_eq!(SoundSource::from_option_key("fov"), None);
}

/// A mixer playing one long constant voice in `source`, settled at `volumes`.
fn settled(source: SoundSource, volumes: &[(SoundSource, f32)]) -> (Mixer, crossbeam_channel::Sender<Command>, f32) {
    let (mut mixer, tx) = test_mixer(vec![0.5; 4 * 48_000]);
    for &(s, v) in volumes {
        tx.send(Command::Volume(s, v)).unwrap();
    }
    // Let the glide to the new volumes finish before the voice starts.
    let mut out = vec![0.0; 2 * 4800];
    for _ in 0..4 {
        mixer.render(&mut out, 2);
    }
    tx.send(play_in(source, 0.8, None)).unwrap();
    for _ in 0..4 {
        mixer.render(&mut out, 2);
    }
    (mixer, tx, out[out.len() - 1])
}

#[test]
fn master_and_category_multiply() {
    let level = |volumes: &[(SoundSource, f32)]| settled(SoundSource::Players, volumes).2;
    assert!((level(&[]) - 0.4).abs() < 1e-3, "full volume plays the voice unchanged");
    assert!((level(&[(SoundSource::Master, 0.5)]) - 0.2).abs() < 1e-3);
    assert!((level(&[(SoundSource::Players, 0.5)]) - 0.2).abs() < 1e-3);
    assert!((level(&[(SoundSource::Master, 0.5), (SoundSource::Players, 0.5)]) - 0.1).abs() < 1e-3);
    assert!((level(&[(SoundSource::Master, 0.25), (SoundSource::Players, 0.8)]) - 0.08).abs() < 1e-3);
    // Other categories leave the voice alone.
    let others =
        [(SoundSource::Music, 0.0), (SoundSource::Blocks, 0.0), (SoundSource::Hostile, 0.1), (SoundSource::Ui, 0.0)];
    assert!((level(&others) - 0.4).abs() < 1e-3);
    assert!(level(&[(SoundSource::Players, 0.0)]).abs() < 1e-6);
}

#[test]
fn category_volume_changes_reach_playing_sounds() {
    let (mut mixer, tx, loud) = settled(SoundSource::Blocks, &[]);
    assert_eq!(mixer.active_voices(), 1);
    let mut out = vec![0.0; 2 * 4800];
    tx.send(Command::Volume(SoundSource::Blocks, 0.25)).unwrap();
    mixer.render(&mut out, 2);
    mixer.render(&mut out, 2);
    let quiet = out[out.len() - 1];
    assert!((quiet / loud - 0.25).abs() < 0.01, "{loud} -> {quiet}");
    assert_eq!(mixer.active_voices(), 1, "the same voice, no restart");
    // It glides rather than jumping: no step between samples bigger than a
    // small fraction of the change.
    let (mut mixer, tx, loud) = settled(SoundSource::Blocks, &[]);
    tx.send(Command::Volume(SoundSource::Blocks, 0.0)).unwrap();
    let mut out = vec![0.0; 2 * 4800];
    mixer.render(&mut out, 2);
    // Consecutive left-channel samples, starting from the level before the
    // change, so a jump on the first frame counts too.
    let left: Vec<f32> = std::iter::once(loud).chain(out.iter().step_by(2).copied()).collect();
    let step = left.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max);
    assert!(step < loud * 0.05, "volume change clicks: step {step} for a {loud} voice");
    mixer.render(&mut out, 2);
    mixer.render(&mut out, 2);
    assert!(out.iter().all(|s| s.abs() < 1e-3), "and ends in silence");
}

#[test]
fn a_silent_category_takes_no_voice() {
    let (mut mixer, tx) = test_mixer(vec![0.5; 48_000]);
    tx.send(Command::Volume(SoundSource::Hostile, 0.0)).unwrap();
    let mut out = vec![0.0; 2 * 4800];
    for _ in 0..3 {
        mixer.render(&mut out, 2);
    }
    tx.send(play_in(SoundSource::Hostile, 1.0, None)).unwrap();
    tx.send(play_in(SoundSource::Neutral, 1.0, None)).unwrap();
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_voices(), 1, "only the audible category plays");
    // Out-of-range and non-finite volumes are clamped or ignored.
    tx.send(Command::Volume(SoundSource::Neutral, f32::NAN)).unwrap();
    tx.send(Command::Volume(SoundSource::Players, 7.0)).unwrap();
    tx.send(Command::Volume(SoundSource::Ui, -3.0)).unwrap();
    mixer.render(&mut out, 2);
    assert!(out.iter().all(|s| s.is_finite()));
}

#[test]
fn glass_shelters_the_listener_from_rain_without_changing_wind_or_caves() {
    let mut world = World::new_headless(Arc::new(crate::world::terrain::Generator::new(7)), Default::default(), 2);
    world.load_test_column(glam::IVec2::ZERO, 64);
    let eye = DVec3::new(8.5, 66.5, 8.5);
    let (wind, cave, covered) = ambience(eye, &world);
    assert!(!covered);
    assert!(world.set_block(IVec3::new(8, 69, 8), Block::GLASS));
    assert_eq!(ambience(eye, &world), (wind, cave, true));
    assert!(!ambience(eye + DVec3::Y * 4.0, &world).2);
}

#[test]
fn ambience_loops_follow_their_own_categories() {
    let energy = |volumes: &[(SoundSource, f32)], wind: f32, rain: f32| {
        let (tx, rx) = crossbeam_channel::bounded(64);
        let mut mixer = Mixer::new(bank(), rx, RATE, 1.0);
        for &(s, v) in volumes {
            tx.send(Command::Volume(s, v)).unwrap();
        }
        tx.send(Command::Ambience { wind, cave: 0.0, rain }).unwrap();
        let mut out = vec![0.0; 2 * 4800];
        let mut total = 0.0;
        // Four seconds, past the loops' fade-in.
        for block in 0..40 {
            mixer.render(&mut out, 2);
            if block >= 30 {
                total += out.iter().map(|s| s * s).sum::<f32>();
            }
        }
        total
    };
    let rain = energy(&[], 0.0, 1.0);
    assert!(rain > 1.0, "rain is audible: {rain}");
    assert!(energy(&[(SoundSource::Weather, 0.0)], 0.0, 1.0) < rain * 1e-4, "Weather silences rain");
    assert!(energy(&[(SoundSource::Ambient, 0.0)], 0.0, 1.0) > rain * 0.99, "Ambient leaves rain alone");
    let wind = energy(&[], 1.0, 0.0);
    assert!(wind > 1.0, "wind is audible: {wind}");
    assert!(energy(&[(SoundSource::Ambient, 0.0)], 1.0, 0.0) < wind * 1e-4, "Ambient silences wind");
    assert!(energy(&[(SoundSource::Weather, 0.0)], 1.0, 0.0) > wind * 0.99, "Weather leaves wind alone");
    let half = energy(&[(SoundSource::Master, 0.5), (SoundSource::Weather, 0.5)], 0.0, 1.0);
    assert!((half / rain - 0.0625).abs() < 0.01, "master x weather: {}", half / rain);
}

/// v0.18 Track 9: every sound names a Java 26.3 sound event (only the
/// synthesized wind and cave room tone have none), and the Java subtitles
/// the game never plays are listed.
#[test]
fn every_sound_has_a_java_event_and_unplayed_subtitles_are_listed() {
    use std::collections::BTreeSet;
    let java = super::block_sounds::fixture();
    let silent: BTreeSet<&str> = java["silent_events"].as_array().unwrap().iter().filter_map(|e| e.as_str()).collect();
    let mut unmapped = Vec::new();
    let mut unknown = Vec::new();
    for sound in Sound::all() {
        // A block family's cue that no `SoundType` plays is never played.
        if matches!(sound, Sound::Block(f, c) if !f.has(c)) {
            continue;
        }
        match sound.java_event() {
            None => unmapped.push(sound.name()),
            Some(e) if java["subtitles"].get(&e).is_none() && !silent.contains(e.as_str()) => {
                unknown.push(format!("{} -> {e}", sound.name()))
            }
            Some(_) => {}
        }
    }
    assert_eq!(unmapped, ["wind", "cave"], "played sounds with no Java event");
    assert!(unknown.is_empty(), "events Java 26.3 doesn't have:\n{}", unknown.join("\n"));
    let played: BTreeSet<&str> =
        Sound::all().filter_map(|s| java["subtitles"][s.java_event()?.as_str()].as_str()).collect();
    let all: BTreeSet<&str> = java["subtitles"].as_object().unwrap().values().filter_map(|v| v.as_str()).collect();
    let never: Vec<&str> = all.difference(&played).copied().collect();
    println!("{} of {} Java subtitles are played; never played:\n{}", played.len(), all.len(), never.join("\n"));
    assert!(played.len() >= 250, "only {} subtitles are played", played.len());
    // A sample of captions, as Java shows them.
    for (sound, text) in [
        (Sound::Break(Material::Stone), "Block broken"),
        (Sound::Step(Material::Grass), "Footsteps"),
        (Sound::Container(ContainerCue::ChestOpen), "Chest opens"),
        (Sound::Container(ContainerCue::BarrelClose), "Barrel closes"),
        (Sound::Explosion, "Explosion"),
        (Sound::Mob(Voice::Zombie, Call::Ambient), "Zombie groans"),
    ] {
        assert_eq!(subtitles::subtitle(sound), Some(text), "{}", sound.name());
    }
    assert_eq!(subtitles::subtitle(Sound::Click), None, "`ui.button.click` has no subtitle");
}

/// v0.18 Track 9: blocks play their Java `SoundType` (from the fixture, by
/// Java ID), every family a block can play has its own recipe, and the
/// volume and pitch follow Java's call sites.
#[test]
fn planting_a_crop_makes_a_sound() {
    use super::block_sounds::play;
    use super::sounds::BlockCue;
    let wheat = crate::world::block::Block::wheat(0);
    assert!(play(wheat, BlockCue::Place).is_some(), "Java plants crops with item.crop.plant");
}

#[test]
fn blocks_play_their_own_java_sound_types() {
    use super::block_sounds::{Family, GAIN, has_recipe, play, sound_type};
    use crate::world::block::{Block, STATE_CAPACITY};
    for (name, java) in [
        ("stone", "STONE"),
        ("deepslate", "DEEPSLATE"),
        ("tuff", "TUFF"),
        ("mud", "MUD"),
        ("mud bricks", "MUD_BRICKS"),
        ("block of copper", "COPPER"),
        ("cherry planks", "CHERRY_WOOD"),
        ("bamboo planks", "BAMBOO_WOOD"),
        ("crimson planks", "NETHER_WOOD"),
        ("block of amethyst", "AMETHYST"),
        ("oak planks", "WOOD"),
        ("chest", "WOOD"),
        ("glass", "GLASS"),
        ("white wool", "WOOL"),
    ] {
        let block = if name == "block of copper" {
            Block(231)
        } else {
            Block::from_name(name).unwrap_or_else(|| panic!("{name} is registered"))
        };
        assert_eq!(sound_type(block).map(|t| t.0), Some(java), "{name}");
    }
    let mut resolved = 0;
    let mut unresolved = std::collections::BTreeSet::new();
    let mut borrowing = std::collections::BTreeSet::new();
    for i in 0..STATE_CAPACITY as u16 {
        let block = Block(i);
        if block.name().is_empty() {
            continue;
        }
        let Some((name, t)) = sound_type(block) else {
            unresolved.insert(block.name());
            continue;
        };
        resolved += 1;
        for (cue, family) in BlockCue::ALL.into_iter().zip(t.families) {
            // v1.9 Track 6: Java 26.4's `block_sound_set/fire` breaks with
            // `block.fire.extinguish` over 26.3's wool sound type
            // (`fire_breaks_with_the_extinguish_sound`).
            if cue == BlockCue::Break && block.is_fire() {
                continue;
            }
            match family {
                Some(f) if !has_recipe(f) => {
                    borrowing.insert(format!("{name} {cue:?}: {}", f.name()));
                }
                Some(f) => {
                    let (sound, gain, pitch) = play(block, cue).unwrap();
                    assert_eq!(sound, Sound::Block(f, cue));
                    let (volume, java_pitch) = match cue {
                        BlockCue::Break | BlockCue::Place => ((t.volume + 1.0) / 2.0, t.pitch * 0.8),
                        BlockCue::Step => (t.volume * 0.15, t.pitch),
                        BlockCue::Hit => ((t.volume + 1.0) / 8.0, t.pitch * 0.5),
                        BlockCue::Fall => (t.volume * 0.5, t.pitch * 0.75),
                    };
                    assert_eq!((gain, pitch), (volume * GAIN[cue as usize], java_pitch), "{name} {cue:?}");
                }
                None => {}
            }
        }
    }
    // v1.0 second gap round R16: crops and nether wart plant with their own
    // `item.*` events; an empty event plays nothing.
    let find = |java: &str| {
        (0..STATE_CAPACITY as u16)
            .map(Block)
            .find(|&b| !b.name().is_empty() && sound_type(b).is_some_and(|t| t.0 == java))
    };
    use voxelcraft::event_cues::Cue as C;
    for (java, cue) in [("CROP", C::CropPlant), ("NETHER_WART", C::NetherWartPlant)] {
        let block = find(java).unwrap_or_else(|| panic!("a {java} block"));
        assert_eq!(play(block, BlockCue::Place).map(|p| p.0), Some(Sound::Event(cue)), "{java}");
    }
    if let Some(ghast) = find("DRIED_GHAST") {
        assert_eq!(play(ghast, BlockCue::Place), None, "intentionally_empty plays nothing");
    }
    println!("{resolved} states play their Java sound type; {} names have no Java block:", unresolved.len());
    for name in &unresolved {
        println!("  {name}");
    }
    assert!(resolved > 2000, "only {resolved} states resolved");
    assert!(borrowing.is_empty(), "families without their own sounds:\n{borrowing:#?}");
    assert!(Family::all().all(has_recipe), "every Java family has a recipe");
}

// --- v1.0 Track 3: the blocks' own sounds on first use ------------------------

/// Every buffer's bits, in `Sound::all` order (FNV-1a over the samples'
/// bit patterns, with each buffer's length).
fn digest(bank: &Bank) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    let mut eat = |x: u64| {
        for byte in x.to_le_bytes() {
            h = (h ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for sound in Sound::all() {
        let (first, count) = bank.variants(sound);
        for b in &bank.buffers[first..first + count] {
            let buf: &[f32] = b;
            eat(buf.len() as u64);
            for x in buf {
                eat(u64::from(x.to_bits()));
            }
        }
    }
    h
}

#[test]
fn lazy_block_sounds_are_the_eager_banks_bits() {
    let eager = bank();
    let lazy = Bank::startup();
    assert_eq!(lazy.buffers.len(), eager.buffers.len());
    for sound in Sound::all() {
        assert_eq!(lazy.variants(sound), eager.variants(sound), "{}", sound.name());
        // Only the lazy sounds ([`Bank::lazy`]) wait for their first use.
        assert_eq!(lazy.is_ready(sound), !Bank::lazy(sound), "{}", sound.name());
    }
    let lazy_bytes = eager.total_samples().saturating_sub(lazy.total_samples()) * 4;
    assert!(lazy_bytes > 40_000_000, "only {lazy_bytes} bytes deferred");
    for sound in Sound::all().filter(|&s| Bank::lazy(s)) {
        lazy.ensure(sound);
        assert!(lazy.is_ready(sound), "{}", sound.name());
    }
    for (i, (a, b)) in lazy.buffers.iter().zip(&eager.buffers).enumerate() {
        let (a, b): (&[f32], &[f32]) = (a, b);
        assert!(a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.to_bits() == y.to_bits()), "buffer {i} differs");
    }
    assert_eq!(digest(&lazy), digest(&eager));
}

#[test]
fn the_audio_thread_renders_a_first_use_then_plays_it() {
    let bank = Arc::new(Bank::startup());
    let (synth_tx, synth_rx) = crossbeam_channel::bounded(16);
    let (mixer_tx, mixer_rx) = crossbeam_channel::bounded(16);
    let (stop_tx, stop_rx) = crossbeam_channel::bounded::<()>(0);
    let served = Arc::clone(&bank);
    let thread = std::thread::spawn(move || serve(&served, &synth_rx, &mixer_tx, &stop_rx, None));
    let (step, ..) = block_sounds::play(Block::STONE, BlockCue::Step).unwrap();
    let (brk, ..) = block_sounds::play(Block::STONE, BlockCue::Break).unwrap();
    assert!(Bank::lazy(step) && !bank.is_ready(step) && !bank.is_ready(brk));
    // A prefetch renders without playing.
    synth_tx.send(Synth { sound: brk, play: None }).unwrap();
    let play = Command::Play {
        level: Dimension::default(),
        sound: step,
        variant: 0,
        gain: 1.0,
        pitch: 1.0,
        source: SoundSource::Players,
        pos: None,
        range: 0.0,
        event: None,
    };
    synth_tx.send(Synth { sound: step, play: Some(play) }).unwrap();
    let forwarded = mixer_rx.recv_timeout(std::time::Duration::from_secs(10)).expect("the play was passed on");
    assert!(matches!(forwarded, Command::Play { sound, .. } if sound == step));
    assert!(bank.is_ready(step) && bank.is_ready(brk));
    assert!(mixer_rx.try_recv().is_err(), "the prefetch played");
    // Ready now, so the mixer can play it.
    let (tx, rx) = crossbeam_channel::bounded(4);
    let mut mixer = Mixer::new(Arc::clone(&bank), rx, RATE, 1.0);
    tx.send(play).unwrap();
    mixer.render(&mut [0.0; 512], 2);
    assert_eq!(mixer.active_voices(), 1);
    drop(stop_tx);
    thread.join().unwrap();
}

#[test]
fn the_mixer_skips_a_lazy_sound_that_isnt_ready() {
    let bank = Arc::new(Bank::startup());
    let (step, ..) = block_sounds::play(Block::STONE, BlockCue::Step).unwrap();
    let (tx, rx) = crossbeam_channel::bounded(4);
    let mut mixer = Mixer::new(bank, rx, RATE, 1.0);
    tx.send(Command::Play {
        level: Dimension::default(),
        sound: step,
        variant: 0,
        gain: 1.0,
        pitch: 1.0,
        source: SoundSource::Players,
        pos: None,
        range: 0.0,
        event: None,
    })
    .unwrap();
    mixer.render(&mut [0.0; 512], 2);
    assert_eq!(mixer.active_voices(), 0);
}

/// The startup bank's cost against v0.18's eager one: run on Boat with
/// `--ignored --nocapture --test-threads=1` for the verification record.
#[test]
#[ignore]
fn startup_bank_memory_and_time() {
    let rss = || {
        std::fs::read_to_string("/proc/self/status").ok().and_then(|s| {
            s.lines().find_map(|l| l.strip_prefix("VmRSS:")?.split_whitespace().next()?.parse::<u64>().ok())
        })
    };
    for _ in 0..2 {
        let before = rss();
        let start = std::time::Instant::now();
        let eager = Bank::synthesize();
        let eager_ms = start.elapsed().as_secs_f64() * 1000.0;
        let eager_rss = rss();
        println!(
            "eager: {:.1} MB of samples in {eager_ms:.0} ms, RSS {before:?} -> {eager_rss:?} kB, digest {:016x}",
            eager.total_samples() as f64 * 4.0 / 1e6,
            digest(&eager)
        );
        drop(eager);
        let before = rss();
        let start = std::time::Instant::now();
        let lazy = Bank::startup();
        let lazy_ms = start.elapsed().as_secs_f64() * 1000.0;
        let lazy_rss = rss();
        println!(
            "startup: {:.1} MB of samples in {lazy_ms:.0} ms, RSS {before:?} -> {lazy_rss:?} kB",
            lazy.total_samples() as f64 * 4.0 / 1e6
        );
        let mut slowest = (0.0f64, String::new());
        let mut total = 0.0;
        for sound in Sound::all().filter(|&s| Bank::lazy(s) && block_sounds::shares(s).is_none()) {
            let start = std::time::Instant::now();
            lazy.ensure(sound);
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            total += ms;
            if ms > slowest.0 {
                slowest = (ms, sound.name());
            }
        }
        println!(
            "first uses: {total:.0} ms for all, slowest {} at {:.2} ms; RSS after all {:?} kB, digest {:016x}",
            slowest.1,
            slowest.0,
            rss(),
            digest(&lazy)
        );
    }
}

/// v1.2 Track 7: one-shot voices and sound instances share Java's 247
/// static channels (`Library.init`); a sound asked for while every one is
/// busy doesn't start, and nothing already playing is cut off for it.
#[test]
fn voices_and_instances_share_javas_static_channels() {
    let (mut mixer, tx) = test_mixer(vec![0.5; 48_000 * 4]);
    for id in 0..200 {
        tx.send(instance(id, 1.0, true, true)).unwrap();
    }
    let mut out = vec![0.0; 2 * 256];
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_instances(), 200);
    for _ in 0..100 {
        tx.send(play(1.0, None)).unwrap();
    }
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_voices(), super::mixer::STATIC_CHANNELS - 200, "only the free channels take voices");
    // A new instance finds no channel; the playing ones all keep theirs.
    tx.send(instance(999, 1.0, true, true)).unwrap();
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_instances(), 200);
    assert_eq!(mixer.active_voices(), super::mixer::STATIC_CHANNELS - 200);
}

/// R18: a sound instance's tick for the test mixer's sound.
fn instance(id: u64, gain: f32, looping: bool, start: bool) -> Command {
    instance_at(Dimension::default(), id, gain, looping, start)
}

fn instance_at(level: Dimension, id: u64, gain: f32, looping: bool, start: bool) -> Command {
    Command::Instance {
        id: (level, id),
        sound: Sound::Click,
        variant: 0,
        gain,
        pitch: 1.0,
        source: SoundSource::Ui,
        pos: None,
        range: 0.0,
        looping,
        start,
    }
}

/// R18: a looping sound instance plays past its buffer's end, follows each
/// tick's volume, pauses and resumes in place, and fades out when stopped.
#[test]
fn sound_instances_loop_follow_their_ticks_and_stop() {
    let (mut mixer, tx) = test_mixer(vec![0.25; 1000]);
    tx.send(instance(7, 1.0, true, true)).unwrap();
    let mut out = vec![0.0; 2 * 4800];
    mixer.render(&mut out, 2);
    assert!(out[1] < 0.25, "ramps in over its first block: {}", out[1]);
    assert!((out[2 * 4000] - 0.25).abs() < 1e-5, "loops past the buffer: {}", out[2 * 4000]);
    assert_eq!(mixer.active_instances(), 1);
    // A quieter tick: the next block ramps down to it.
    tx.send(instance(7, 0.5, true, false)).unwrap();
    mixer.render(&mut out, 2);
    assert!((out[out.len() - 1] - 0.125).abs() < 1e-5, "{}", out[out.len() - 1]);
    // An update for an instance never started begins a loop (its start was
    // dropped), but never a one-shot (it may have finished).
    tx.send(instance(8, 0.0, false, false)).unwrap();
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_instances(), 1);
    tx.send(instance(9, 0.0, true, false)).unwrap();
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_instances(), 2);
    tx.send(Command::StopInstance((Dimension::default(), 9))).unwrap();
    // Paused: silent but kept; resumed: heard again.
    tx.send(Command::PauseInstances(true)).unwrap();
    mixer.render(&mut out, 2);
    mixer.render(&mut out, 2);
    assert_eq!(out[out.len() - 1], 0.0);
    assert_eq!(mixer.active_instances(), 1);
    tx.send(Command::PauseInstances(false)).unwrap();
    mixer.render(&mut out, 2);
    assert!((out[out.len() - 1] - 0.125).abs() < 1e-5, "{}", out[out.len() - 1]);
    // Stopped: fades out over a block and frees its slot.
    tx.send(Command::StopInstance((Dimension::default(), 7))).unwrap();
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_instances(), 0);
    assert_eq!(out[out.len() - 1], 0.0);
    tx.send(Command::StopInstances).unwrap();
}

/// R18: a one-shot instance (the sniffer's dig) ends with its buffer.
#[test]
fn a_one_shot_sound_instance_ends_with_its_buffer() {
    let (mut mixer, tx) = test_mixer(vec![0.25; 1000]);
    tx.send(instance(1, 1.0, false, true)).unwrap();
    let mut out = vec![0.0; 2 * 4800];
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_instances(), 0);
    assert!(out[2 * 500] > 0.2 && out[2 * 1200] == 0.0);
}

/// R18: the sounds Java plays as looping sound instances are seamless
/// loops (`every_sound_renders_clean_buffers` checks their seams).
#[test]
fn sound_instance_sounds_are_loops() {
    use crate::entity::minecart::Cue as Cart;
    use voxelcraft::event_cues::Cue as C;
    for sound in [
        Sound::Mob(Voice::Bee, Call::Ambient),
        Sound::Event(C::BeeLoopAggressive),
        Sound::Event(C::GuardianAttack),
        Sound::Event(C::HappyGhastRiding),
        Sound::Event(C::NautilusRiding),
        Sound::Minecart(Cart::Rolling),
        Sound::Minecart(Cart::Inside),
        Sound::Minecart(Cart::InsideUnderwater),
        Sound::Flight(voxelcraft::content::fireworks::Cue::ElytraFlying),
    ] {
        assert!(sound.is_loop(), "{}", sound.name());
    }
    // The sniffer's dig plays once (`looping = false`), long enough for a dig.
    let dig = Sound::Sniffer(crate::entity::sniffer::Cue::Digging);
    assert!(!dig.is_loop());
    assert!(bank().buffers[bank().variants(dig).0].len() as f32 > 8.0 * RATE);
}

/// v1.2 Track 7 (PRO-07): the heavy core (dry and waterlogged) plays
/// `SoundType.HEAVY_CORE`'s own five events (`block.heavy_core.*`, volume
/// and pitch 1), each with its own recipe, by Java's call-site formulas.
#[test]
fn the_heavy_core_plays_its_own_sound_type() {
    use super::block_sounds::{Family, GAIN, has_recipe, play, sound_type};
    use voxelcraft::world::heavy_core::{HEAVY_CORE, WATERLOGGED};
    let family = Family::from_name("heavy_core").expect("block.heavy_core.* is a family");
    assert!(has_recipe(family));
    for block in [HEAVY_CORE, WATERLOGGED] {
        let (name, t) = sound_type(block).expect("the heavy core is a Java block");
        assert_eq!((name, t.volume, t.pitch), ("HEAVY_CORE", 1.0, 1.0));
        for (cue, volume, pitch) in [
            (BlockCue::Break, 1.0, 0.8),
            (BlockCue::Place, 1.0, 0.8),
            (BlockCue::Step, 0.15, 1.0),
            (BlockCue::Hit, 0.25, 0.5),
            (BlockCue::Fall, 0.5, 0.75),
        ] {
            let (sound, gain, p) = play(block, cue).unwrap();
            assert_eq!(sound, Sound::Block(family, cue), "{cue:?}");
            assert!((gain - volume * GAIN[cue as usize]).abs() < 1e-6 && (p - pitch).abs() < 1e-6, "{cue:?}");
        }
    }
}

#[test]
fn a_pack_event_with_no_sounds_is_silent() {
    use voxelcraft::resource_pack::sounds::{Registration, Registry};
    let (sound, event) = Sound::all().find_map(|s| s.java_event().map(|e| (s, format!("minecraft:{e}")))).unwrap();
    // `"replace": true, "sounds": []` leaves the event with nothing to pick.
    let mut registry = Registry::default();
    registry.events.insert(event, Registration { subtitle: None, vanilla: false, entries: Vec::new() });
    let packs = pack::PackSounds::new(&voxelcraft::resource_pack::stack::Stack::vanilla(), registry, 1);
    let choice = packs.pick(sound, &mut dsp::Rng::new(3));
    assert!(
        matches!(choice, Some(pack::Choice::File { buf: u16::MAX, volume: 0.0, .. })),
        "silence, not the game's own"
    );
}

/// v1.7 Track 6: `/stopsound` stops a category's voices, then a sound's.
#[test]
fn stop_takes_a_sources_voices_then_a_sounds() {
    let (mut mixer, tx) = test_mixer(vec![0.5; 48_000]);
    tx.send(play_in(SoundSource::Ui, 0.8, None)).unwrap();
    tx.send(play_in(SoundSource::Blocks, 0.8, None)).unwrap();
    let mut out = vec![0.0; 2 * 64];
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_voices(), 2);
    tx.send(Command::Stop { level: None, source: Some(SoundSource::Ui), sound: None }).unwrap();
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_voices(), 1);
    tx.send(Command::Stop { level: None, source: Some(SoundSource::Ui), sound: Some(Sound::Click.into()) }).unwrap();
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_voices(), 1, "the Blocks voice isn't a UI sound");
    tx.send(Command::Stop { level: None, source: None, sound: Some(Sound::Click.into()) }).unwrap();
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_voices(), 0);
}

/// v1.8 Track 6: a resource pack's file stops with a `/stopsound` that
/// names the event it played for, not with one naming another.
#[test]
fn stop_takes_a_pack_file_by_its_event() {
    let (mixer, tx) = test_mixer(vec![0.5; 48_000]);
    let (pack_tx, pack_rx) = crossbeam_channel::bounded(1);
    let mut mixer = mixer.with_pack_sounds(pack_rx);
    pack_tx.send((1, Arc::new(vec![vec![0.5; 48_000]]))).unwrap();
    let mut out = vec![0.0; 2 * 64];
    mixer.render(&mut out, 2);
    let pack = || Command::PlayPack {
        level: Dimension::default(),
        buf: 0,
        generation: 1,
        gain: 0.8,
        pitch: 1.0,
        source: SoundSource::Ui,
        pos: None,
        range: 16.0,
        event: Sound::Click.into(),
    };
    tx.send(pack()).unwrap();
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_voices(), 1);
    tx.send(Command::Stop { level: None, source: None, sound: Some(Sound::Thunder.into()) }).unwrap();
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_voices(), 1, "another event's stop");
    tx.send(Command::Stop { level: None, source: Some(SoundSource::Blocks), sound: Some(Sound::Click.into()) })
        .unwrap();
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_voices(), 1, "another category's stop");
    tx.send(Command::Stop { level: None, source: None, sound: Some(Sound::Click.into()) }).unwrap();
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_voices(), 0);
    tx.send(pack()).unwrap();
    tx.send(Command::Stop { level: None, source: Some(SoundSource::Ui), sound: None }).unwrap();
    mixer.render(&mut out, 2);
    assert_eq!(mixer.active_voices(), 0);
}

/// v1.9 Track 7: a pack's `block_sound_set` (here as a LAN guest takes its
/// host's, LAN tag 42) changes the sounds, volume and pitch of every block
/// of that set, and the built-in set plays again once it is gone.
#[test]
fn a_pack_block_sound_set_changes_its_blocks_sounds() {
    use voxelcraft::datapack::active::Remote;
    // `blocks_play_their_own_java_sound_types` plays every set.
    if !crate::app::isolated_pack_test() {
        return;
    }
    let wart = (0..voxelcraft::world::block::STATE_CAPACITY as u16)
        .map(Block)
        .find(|&b| block_sounds::sound_type(b).is_some_and(|(n, _)| n == "NETHER_WART"))
        .expect("a nether wart state");
    let (before, gain, pitch) = block_sounds::play(wart, BlockCue::Break).unwrap();
    Remote {
        sound_sets: serde_json::json!({
            "nether_wart": {
                "volume": 3.0,
                "pitch": 1.5,
                "break_sound": "minecraft:block.wood.place",
                "step_sound": "minecraft:block.amethyst_block.chime"
            }
        }),
        ..Default::default()
    }
    .install();
    let changed = block_sounds::play(wart, BlockCue::Break);
    let step = block_sounds::play(wart, BlockCue::Step);
    let fall = block_sounds::play(wart, BlockCue::Fall);
    Remote::default().install();
    let wood_place = Sound::Block(block_sounds::Family::from_name("wood").unwrap(), BlockCue::Place);
    assert_eq!(changed, Some((wood_place, 2.0 * block_sounds::GAIN[0], 1.5 * 0.8)), "(volume + 1) / 2, pitch * 0.8");
    let chime = Sound::Event(voxelcraft::event_cues::Cue::from_event("block.amethyst_block.chime").unwrap());
    assert_eq!(step.map(|s| s.0), Some(chime), "any event the game has");
    assert_eq!(fall, None, "a set without a fall sound plays none");
    assert_eq!(block_sounds::play(wart, BlockCue::Break), Some((before, gain, pitch)), "the built-in set again");
}

/// v1.9 Track 6: Java 26.4's `block_sound_set/fire`: fire and soul fire
/// break with `block.fire.extinguish` at 1 and 0.8, and keep wool's other
/// sounds.
#[test]
fn fire_breaks_with_the_extinguish_sound() {
    let extinguish = Sound::Building(super::building::Cue::FireExtinguish);
    for fire in [Block::FIRE, crate::world::nether_biome_blocks::SOUL_FIRE] {
        assert!(fire.is_fire());
        assert_eq!(block_sounds::play(fire, BlockCue::Break), Some((extinguish, 1.0, 0.8)));
        assert_ne!(block_sounds::play(fire, BlockCue::Step).map(|(s, ..)| s), Some(extinguish));
    }
    // v1.9 integration: a pack's `fire` set that keeps Java's break sound
    // still plays it (the building cues are pack set events too).
    assert_eq!(block_sounds::event_sound("block.fire.extinguish"), Some(extinguish));
}

/// v1.9 Track 1: the ice, snow brick, calcite and chiseled soulshale blocks
/// play their Java 26.4 sound sets (`block_sound_set`), at volume and pitch
/// 1, with the 26.4 subtitles.
#[test]
fn ice_and_calcite_blocks_play_their_java_26_4_sound_sets() {
    use std::collections::BTreeSet;
    let f: serde_json::Value =
        serde_json::from_str(include_str!("../../tests/fixtures/java/26.4/ice_calcite_blocks.json")).unwrap();
    let java = super::block_sounds::fixture();
    let ours: BTreeSet<&str> = super::block_sounds::NEW_BLOCK_SETS.iter().map(|(id, _)| *id).collect();
    let theirs: BTreeSet<&str> = f["new"]
        .as_array()
        .unwrap()
        .iter()
        .chain(f["calcite_forms"].as_array().unwrap())
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(ours, theirs);
    for (id, _) in super::block_sounds::NEW_BLOCK_SETS {
        let set = f["blocks"][id]["sound_set"].as_str().unwrap();
        let block = crate::world::block::Block::from_name(&id.replace('_', " ")).unwrap_or_else(|| panic!("{id}"));
        let (_, t) = super::block_sounds::sound_type(block).unwrap_or_else(|| panic!("{id} has no sound type"));
        assert_eq!((t.volume, t.pitch), (1.0, 1.0), "{id}");
        for (cue, family) in BlockCue::ALL.into_iter().zip(t.families) {
            let name = match cue {
                BlockCue::Break => "break",
                BlockCue::Place => "place",
                BlockCue::Step => "step",
                BlockCue::Hit => "hit",
                BlockCue::Fall => "fall",
            };
            let event = f["sound_sets"][set][format!("{name}_sound")].as_str().unwrap();
            assert_eq!(family.map(|f| format!("block.{}.{name}", f.name())), Some(event.into()));
            assert_eq!(java["subtitles"][event], f["subtitles"][event], "{event}");
            assert!(super::block_sounds::has_recipe(family.unwrap()), "{event}");
        }
    }
}

/// v1.10 Track 2 (UX-03b): Directional Audio's cues. A source on one side
/// reaches the far ear later (Woodworth's interaural delay, about 0.66 ms
/// at 90°), quieter and duller; one ahead reaches both ears alike; one
/// behind is duller than one ahead; the two ears keep the power of a
/// centred sound.
#[test]
fn directional_audio_delays_and_shades_the_far_ear() {
    use super::mixer::binaural;
    let right = binaural([0.0, 0.0, 5.0], 0.0);
    assert!(right.gains.1 > right.gains.0 * 1.5, "{:?}", right.gains);
    assert!(right.delay.0 > 0.00060 && right.delay.0 < 0.00070 && right.delay.1 == 0.0, "{:?}", right.delay);
    assert!(right.cutoff.0 < 2_000.0 && right.cutoff.1 > 15_000.0, "{:?}", right.cutoff);
    let power = right.gains.0 * right.gains.0 + right.gains.1 * right.gains.1;
    assert!((power - 2.0).abs() < 1e-4, "{power}");
    let left = binaural([0.0, 0.0, -5.0], 0.0);
    assert_eq!((left.gains.0, left.gains.1), (right.gains.1, right.gains.0), "mirrored");
    assert_eq!((left.delay.0, left.delay.1), (0.0, right.delay.0));
    let ahead = binaural([5.0, 0.0, 0.0], 0.0);
    assert!((ahead.gains.0 - 1.0).abs() < 1e-5 && (ahead.gains.1 - 1.0).abs() < 1e-5);
    assert_eq!(ahead.delay, (0.0, 0.0));
    let behind = binaural([-5.0, 0.0, 0.0], 0.0);
    assert!(behind.cutoff.0 < ahead.cutoff.0 * 0.5, "{:?} {:?}", behind.cutoff, ahead.cutoff);
    // Turning to face the source puts it ahead.
    let faced = binaural([0.0, 0.0, 5.0], std::f32::consts::FRAC_PI_2);
    assert!(faced.delay.0 < 1e-6 && faced.delay.1 < 1e-6);
}

/// v1.10 Track 2: with Directional Audio on, a click on the right reaches
/// the left channel later and quieter than the right; with it off the
/// mixer pans as before (`mixer_master_and_distance`).
#[test]
fn the_mixer_applies_directional_audio() {
    let mut buf = vec![0.0; 4800];
    // Well after the voice's gains have settled.
    buf[300] = 1.0;
    let (mut mixer, tx) = test_mixer(buf);
    tx.send(listeners(&[Ear::default()])).unwrap();
    tx.send(Command::Directional(true)).unwrap();
    tx.send(play(1.0, Some([0.0, 0.0, 2.0]))).unwrap();
    let mut out = vec![0.0; 2 * 512];
    mixer.render(&mut out, 2);
    let peak = |ch: usize| (0..512).max_by(|&a, &b| out[2 * a + ch].abs().total_cmp(&out[2 * b + ch].abs())).unwrap();
    let (l, r) = (peak(0), peak(1));
    assert!(l > r + 20, "the far ear hears it later: {l} {r}");
    assert!(out[2 * r + 1].abs() > out[2 * l].abs(), "and louder in the near ear");
    assert!(out.iter().all(|s| s.is_finite()));
}
