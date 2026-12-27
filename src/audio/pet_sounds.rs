//! v1.0 second gap round R16b: original procedural sounds for the wolves'
//! and cats' sound sets (`WolfSoundVariant`, `CatSoundVariant`), the
//! pufferfish's puffing and sting, and the animated blocks' ambience
//! (beehives, bubble columns, eyeblossoms, trial spawners, vaults, dried
//! ghasts and the creaking heart). Nothing is sampled: each call is built
//! from the game's own voices ([`super::voices`]) or small generators, and
//! a sound set's calls are the classic set's made its own (transposed,
//! filtered, roughened or sweetened).

use super::dsp::{self, Biquad, Mode, Rng, add_mode, crackle, mix_into, noise, pad, resample, samples};
use super::sounds::Sound;
use super::voices::{Call, Voice};
use voxelcraft::event_cues::{Cue, PetCall, PetSet};

/// A growl: a low, rough buzz under a snarling band of noise.
fn growl(rng: &mut Rng) -> Vec<f32> {
    let secs = rng.range(0.7, 0.95);
    let n = samples(secs);
    let f0 = rng.range(78.0, 92.0);
    let mut phase = 0.0f32;
    let mut out: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / dsp::RATE;
            let env = dsp::ad(t, 0.08, secs * 0.45) * (1.0 + 0.35 * (t * 23.0).sin());
            phase = (phase + f0 * (1.0 + 0.04 * (t * 7.0).sin()) / dsp::RATE).fract();
            (2.0 * phase - 1.0) * env
        })
        .collect();
    Biquad::lowpass(900.0, 0.9).run(&mut out);
    let mut snarl = noise(rng, n, |t| dsp::ad(t, 0.06, secs * 0.4) * (0.6 + 0.4 * (t * 31.0).sin().abs()));
    Biquad::bandpass(620.0, 1.6).run(&mut snarl);
    mix_into(&mut out, &snarl, 0.8, 0);
    out
}

/// Panting: quick breaths in and out, four to six of them.
fn pant(rng: &mut Rng) -> Vec<f32> {
    let count = 4 + rng.next_u32() % 3;
    let gap = rng.range(0.13, 0.17);
    let n = samples(gap * count as f32 + 0.2);
    let mut out = vec![0.0; n];
    for i in 0..count {
        let len = samples(gap * 0.8);
        let out_breath = i % 2 == 0;
        let mut b = noise(rng, len, |t| dsp::ad(t, 0.015, gap * if out_breath { 0.3 } else { 0.22 }));
        Biquad::bandpass(if out_breath { 1250.0 } else { 1700.0 }, 1.1).run(&mut b);
        mix_into(&mut out, &b, if out_breath { 1.0 } else { 0.7 }, samples(gap * i as f32));
    }
    out
}

/// A whine: a thin, nasal tone rising and falling.
fn whine(rng: &mut Rng) -> Vec<f32> {
    let secs = rng.range(0.65, 0.85);
    let n = samples(secs);
    let base = rng.range(820.0, 900.0);
    let mut phase = 0.0f32;
    let mut out: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / dsp::RATE;
            let x = t / secs;
            let f = base * (1.0 + 0.35 * (x * std::f32::consts::PI).sin()) * (1.0 + 0.012 * (t * 38.0).sin());
            phase = (phase + f / dsp::RATE).fract();
            let env = (x * std::f32::consts::PI).sin().powf(0.7);
            ((phase * std::f32::consts::TAU).sin() + 0.3 * (phase * 2.0 * std::f32::consts::TAU).sin()) * env
        })
        .collect();
    let mut nose = noise(rng, n, |t| (t / secs * std::f32::consts::PI).sin() * 0.15);
    Biquad::bandpass(2400.0, 2.0).run(&mut nose);
    mix_into(&mut out, &nose, 1.0, 0);
    out
}

/// A wet shake: flapping fur in quick bursts, with droplets flung off.
fn shake(rng: &mut Rng) -> Vec<f32> {
    let secs = 0.9;
    let mut out = vec![0.0; samples(secs)];
    let mut t = 0.0;
    while t < secs * 0.85 {
        let len = samples(0.06);
        let mut flap = noise(rng, len, |u| dsp::ad(u, 0.006, 0.02));
        Biquad::bandpass(rng.range(900.0, 1500.0), 1.0).run(&mut flap);
        let fade = 1.0 - t / secs;
        mix_into(&mut out, &flap, fade, samples(t));
        t += rng.range(0.045, 0.07);
    }
    for _ in 0..14 {
        let at = samples(rng.range(0.05, secs * 0.9));
        add_mode(
            &mut out,
            at,
            Mode { freq: rng.range(1400.0, 3200.0), amp: rng.range(0.1, 0.3), tau: 0.012, glide: 1.4, glide_tau: 0.01 },
        );
    }
    out
}

/// A purr: a low rumble beating about 25 times a second.
fn purr(rng: &mut Rng) -> Vec<f32> {
    let secs = rng.range(1.1, 1.4);
    let n = samples(secs);
    let beat = rng.range(23.0, 27.0);
    let mut out = noise(rng, n, |t| {
        let breath = (t / secs * std::f32::consts::TAU).sin().abs().max(0.2);
        (0.5 + 0.5 * (std::f32::consts::TAU * beat * t).sin()).powi(3) * breath
    });
    Biquad::lowpass(420.0, 1.1).run(&mut out);
    Biquad::highpass(60.0, 0.7).run(&mut out);
    out
}

/// A hiss: a hard burst of breath through the teeth.
fn hiss(rng: &mut Rng) -> Vec<f32> {
    let secs = rng.range(0.55, 0.7);
    let mut out = noise(rng, samples(secs), |t| dsp::ad(t, 0.03, secs * 0.4));
    Biquad::highpass(2600.0, 0.8).run(&mut out);
    let mut body = noise(rng, out.len(), |t| dsp::ad(t, 0.02, 0.08) * 0.5);
    Biquad::bandpass(1500.0, 1.5).run(&mut body);
    mix_into(&mut out, &body, 1.0, 0);
    out
}

/// Chewing: a few soft crunches.
fn crunch(rng: &mut Rng) -> Vec<f32> {
    let mut out = vec![0.0; samples(0.6)];
    for i in 0..3 {
        let mut c = crackle(rng, samples(0.12), (0.3, 1.0), |t| 2200.0 * dsp::ad(t, 0.004, 0.035));
        Biquad::bandpass(1800.0, 0.9).run(&mut c);
        mix_into(&mut out, &c, 1.0 - i as f32 * 0.2, samples(0.17 * i as f32 + rng.range(0.0, 0.03)));
    }
    out
}

/// A meow `call` from `voice`, with a purring trill on its start (the
/// purreow) or stretched into a pleading cry (begging).
fn meow(voice: Voice, rng: &mut Rng, trill: bool, beg: bool) -> Vec<f32> {
    let src = super::voices::render(voice, Call::Ambient, rng);
    let mut out = if beg { resample(&src, 0.82) } else { src };
    if trill {
        let n = out.len();
        for (i, s) in out.iter_mut().enumerate() {
            let t = i as f32 / dsp::RATE;
            let x = i as f32 / n as f32;
            if x < 0.45 {
                *s *= 1.0 - 0.6 * (0.5 + 0.5 * (std::f32::consts::TAU * 28.0 * t).sin()) * (1.0 - x / 0.45);
            }
        }
    }
    if beg {
        let n = out.len();
        for (i, s) in out.iter_mut().enumerate() {
            let t = i as f32 / dsp::RATE;
            *s *= 1.0 + 0.25 * (std::f32::consts::TAU * 6.0 * t).sin() * (i as f32 / n as f32);
        }
    }
    out
}

/// A cat's stray call: its meow, rougher and breathier.
fn stray(voice: Voice, rng: &mut Rng) -> Vec<f32> {
    let src = super::voices::render(voice, Call::Ambient, rng);
    let mut out = resample(&src, 0.94);
    let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1e-6);
    let len = out.len() as f32 / dsp::RATE;
    let mut breath = noise(rng, out.len(), |t| (t / len * std::f32::consts::PI).sin() * 0.3);
    Biquad::bandpass(3000.0, 1.2).run(&mut breath);
    mix_into(&mut out, &breath, peak, 0);
    out
}

/// How a sound set changes the classic set's calls: playback rate,
/// low-pass and high-pass corners (0 for none), and a rasp or hum mixed in.
struct Colour {
    rate: f32,
    low: f32,
    high: f32,
    rasp: f32,
    hum: f32,
}

fn colour(set: PetSet) -> Colour {
    let c = |rate, low, high, rasp, hum| Colour { rate, low, high, rasp, hum };
    match set {
        PetSet::Wolf | PetSet::Cat => c(1.0, 0.0, 0.0, 0.0, 0.0),
        // A pug-like, snuffly, nasal wolf.
        PetSet::WolfPuglin => c(1.2, 0.0, 450.0, 0.25, 0.0),
        // A slower, duller, mournful wolf.
        PetSet::WolfSad => c(0.86, 2000.0, 0.0, 0.0, 0.1),
        // A harsh, rasping wolf.
        PetSet::WolfAngry => c(0.95, 0.0, 120.0, 0.45, 0.0),
        // A low, muttering wolf.
        PetSet::WolfGrumpy => c(0.8, 1700.0, 0.0, 0.15, 0.0),
        // A deep, heavy wolf.
        PetSet::WolfBig => c(0.72, 2600.0, 0.0, 0.0, 0.15),
        // A small, bright wolf.
        PetSet::WolfCute => c(1.38, 0.0, 600.0, 0.0, 0.0),
        PetSet::BabyWolf => c(1.3, 0.0, 500.0, 0.0, 0.0),
        // A rounder, statelier cat with a hum under it.
        PetSet::CatRoyal => c(0.9, 3200.0, 0.0, 0.0, 0.2),
        PetSet::BabyCat => c(1.3, 0.0, 600.0, 0.0, 0.0),
    }
}

/// A wolf's or cat's `call` in sound set `set`.
fn pet(set: PetSet, call: PetCall, rng: &mut Rng) -> Vec<f32> {
    let cat = matches!(set, PetSet::Cat | PetSet::CatRoyal | PetSet::BabyCat);
    let voice = if cat { Voice::Cat } else { Voice::Wolf };
    let base = match call {
        PetCall::Ambient => super::voices::render(voice, Call::Ambient, rng),
        PetCall::Hurt => super::voices::render(voice, Call::Hurt, rng),
        PetCall::Death => super::voices::render(voice, Call::Death, rng),
        PetCall::Growl => growl(rng),
        PetCall::Pant => pant(rng),
        PetCall::Whine => whine(rng),
        PetCall::StrayAmbient => stray(voice, rng),
        PetCall::Purr => purr(rng),
        PetCall::Purreow => meow(voice, rng, true, false),
        PetCall::Hiss => hiss(rng),
        PetCall::Beg => meow(voice, rng, false, true),
        PetCall::Eat => crunch(rng),
    };
    let c = colour(set);
    // A purr's beat and a hiss's breath keep their speed; their colour
    // changes them a little less.
    let rate =
        if matches!(call, PetCall::Purr | PetCall::Hiss | PetCall::Eat) { 1.0 + (c.rate - 1.0) * 0.4 } else { c.rate };
    let mut out = if (rate - 1.0).abs() > 1e-3 { resample(&base, rate) } else { base };
    if c.low > 0.0 {
        Biquad::lowpass(c.low, 0.7).run(&mut out);
    }
    if c.high > 0.0 {
        Biquad::highpass(c.high, 0.7).run(&mut out);
    }
    let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1e-6);
    let secs = out.len() as f32 / dsp::RATE;
    let env = |t: f32| (t / secs * std::f32::consts::PI).sin().max(0.0);
    if c.rasp > 0.0 {
        let mut r = crackle(rng, out.len(), (0.2, 0.7), |t| 1800.0 * env(t));
        Biquad::bandpass(1400.0, 1.0).run(&mut r);
        mix_into(&mut out, &r, c.rasp * peak, 0);
    }
    if c.hum > 0.0 {
        let f = rng.range(110.0, 140.0);
        let h: Vec<f32> = (0..out.len())
            .map(|i| {
                let t = i as f32 / dsp::RATE;
                (std::f32::consts::TAU * f * t).sin() * env(t)
            })
            .collect();
        mix_into(&mut out, &h, c.hum * peak, 0);
    }
    out
}

/// A rising pop of air: the pufferfish swelling (`blow_up`) or the hiss
/// of it letting the water out (`blow_out`).
fn puff(rng: &mut Rng, up: bool) -> Vec<f32> {
    let secs = if up { 0.45 } else { 0.6 };
    let mut out = vec![0.0; samples(secs)];
    let (from, glide) = if up { (220.0, 2.2) } else { (420.0, 0.45) };
    add_mode(&mut out, 0, Mode { freq: from, amp: 1.0, tau: secs * 0.35, glide, glide_tau: secs * 0.3 });
    let mut water = noise(rng, out.len(), |t| dsp::ad(t, 0.02, secs * 0.3) * 0.5);
    Biquad::bandpass(if up { 900.0 } else { 650.0 }, 1.0).run(&mut water);
    mix_into(&mut out, &water, 1.0, 0);
    for _ in 0..6 {
        let at = samples(rng.range(0.0, secs * 0.7));
        add_mode(
            &mut out,
            at,
            Mode { freq: rng.range(500.0, 1100.0), amp: 0.25, tau: 0.02, glide: 1.7, glide_tau: 0.015 },
        );
    }
    out
}

/// A sharp prick with a little splash.
fn sting(rng: &mut Rng) -> Vec<f32> {
    let mut out = vec![0.0; samples(0.35)];
    add_mode(&mut out, 0, Mode { freq: 1900.0, amp: 0.8, tau: 0.03, glide: 0.8, glide_tau: 0.02 });
    let mut prick = noise(rng, out.len(), |t| dsp::ad(t, 0.002, 0.025));
    Biquad::highpass(3000.0, 0.8).run(&mut prick);
    mix_into(&mut out, &prick, 0.8, 0);
    let mut wet = noise(rng, out.len(), |t| dsp::ad(t, 0.01, 0.08) * 0.4);
    Biquad::bandpass(800.0, 1.0).run(&mut wet);
    mix_into(&mut out, &wet, 1.0, 0);
    out
}

/// Bees humming in a hive, `count` buzzes long, and a wooden knock where
/// one comes or goes.
fn hive(rng: &mut Rng, knock_at: Option<f32>, secs: f32) -> Vec<f32> {
    let n = samples(secs);
    let mut out = vec![0.0; n];
    for _ in 0..3 {
        let f = rng.range(190.0, 260.0);
        let wob = rng.range(4.0, 9.0);
        let mut phase = 0.0f32;
        let b: Vec<f32> = (0..n)
            .map(|i| {
                let t = i as f32 / dsp::RATE;
                phase = (phase + f * (1.0 + 0.03 * (t * wob).sin()) / dsp::RATE).fract();
                (2.0 * phase - 1.0) * (t / secs * std::f32::consts::PI).sin().powf(0.6)
            })
            .collect();
        mix_into(&mut out, &b, 0.3, 0);
    }
    Biquad::lowpass(1400.0, 0.8).run(&mut out);
    if let Some(at) = knock_at {
        add_mode(&mut out, samples(at), Mode { freq: 240.0, amp: 1.0, tau: 0.05, glide: 0.95, glide_tau: 0.03 });
        let mut k = noise(rng, samples(0.05), |t| dsp::ad(t, 0.002, 0.01));
        Biquad::bandpass(1800.0, 1.0).run(&mut k);
        mix_into(&mut out, &k, 0.6, samples(at));
    }
    out
}

/// Bubbles welling up (`up`) or swirling down in a column.
fn column(rng: &mut Rng, up: bool, secs: f32, inside: bool) -> Vec<f32> {
    let n = samples(secs);
    let mut out = noise(rng, n, |t| (t / secs * std::f32::consts::PI).sin() * if inside { 0.6 } else { 0.3 });
    Biquad::lowpass(if up { 1100.0 } else { 600.0 }, 0.8).run(&mut out);
    let count = if inside { 30 } else { 16 };
    for _ in 0..count {
        let at = samples(rng.range(0.0, secs * 0.9));
        let (f, glide) = if up { (rng.range(400.0, 1200.0), 1.8) } else { (rng.range(250.0, 700.0), 0.6) };
        add_mode(&mut out, at, Mode { freq: f, amp: rng.range(0.2, 0.6), tau: 0.025, glide, glide_tau: 0.02 });
    }
    out
}

/// A soft papery unfurl (opening) or fold (closing); the long version
/// opens slowly with a glow in it.
fn blossom(rng: &mut Rng, open: bool, long: bool) -> Vec<f32> {
    let secs = if long { 1.3 } else { 0.5 };
    let mut out = noise(rng, samples(secs), |t| {
        let x = t / secs;
        if open { x.powf(0.6) * (1.0 - x).powf(0.4) } else { (1.0 - x).powf(0.6) * x.powf(0.3) }
    });
    Biquad::bandpass(if open { 2600.0 } else { 1700.0 }, 0.9).run(&mut out);
    let base = if open { 520.0 } else { 390.0 };
    for (i, k) in [1.0, 1.5, 2.0].into_iter().enumerate() {
        let at = if open { secs * (0.3 + 0.15 * i as f32) } else { secs * 0.05 * i as f32 };
        add_mode(
            &mut out,
            samples(at),
            Mode { freq: base * k, amp: if long { 0.4 } else { 0.2 }, tau: secs * 0.25, glide: 1.0, glide_tau: 1.0 },
        );
    }
    out
}

/// A faint whispering drone (an eyeblossom's or creaking heart's idle,
/// Java's "ambient.sound" subtitle).
fn whisper(rng: &mut Rng, centre: f32, groan: f32) -> Vec<f32> {
    let secs = 1.6;
    let mut out = noise(rng, samples(secs), |t| (t / secs * std::f32::consts::PI).sin().powi(2) * 0.6);
    Biquad::bandpass(centre, 1.4).run(&mut out);
    if groan > 0.0 {
        add_mode(&mut out, samples(0.2), Mode { freq: groan, amp: 0.6, tau: 0.6, glide: 0.85, glide_tau: 0.8 });
    }
    out
}

/// The trial spawner's or vault's hum: a breathy drone with a crackle of
/// flame (ominous: lower and colder) or a chime (the vault).
fn trial_hum(rng: &mut Rng, ominous: bool, vault: bool) -> Vec<f32> {
    let secs = 1.2;
    let n = samples(secs);
    let f = if ominous { 98.0 } else { 131.0 };
    let mut out: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / dsp::RATE;
            let env = (t / secs * std::f32::consts::PI).sin();
            ((std::f32::consts::TAU * f * t).sin() + 0.4 * (std::f32::consts::TAU * f * 1.5 * t).sin()) * env * 0.5
        })
        .collect();
    let mut air = noise(rng, n, |t| (t / secs * std::f32::consts::PI).sin() * 0.3);
    Biquad::bandpass(if ominous { 700.0 } else { 1100.0 }, 1.0).run(&mut air);
    mix_into(&mut out, &air, 1.0, 0);
    if vault {
        for k in [1.0, 2.76] {
            add_mode(
                &mut out,
                samples(0.2),
                Mode { freq: 880.0 * k, amp: 0.25, tau: 0.35, glide: 1.0, glide_tau: 1.0 },
            );
        }
    } else {
        let mut c = crackle(rng, n, (0.2, 0.7), |t| 700.0 * (t / secs * std::f32::consts::PI).sin());
        Biquad::highpass(2500.0, 0.7).run(&mut c);
        mix_into(&mut out, &c, 0.4, 0);
    }
    out
}

/// A dried ghast's dry creak and sigh (in water: a wet, bubbling sigh),
/// its soak (`transition`) and its splash into water.
fn dried_ghast(rng: &mut Rng, cue: Cue) -> Vec<f32> {
    match cue {
        Cue::DriedGhastAmbient => {
            let mut out = crackle(rng, samples(0.8), (0.4, 1.2), |t| 700.0 * dsp::ad(t, 0.1, 0.3));
            Biquad::bandpass(1900.0, 1.0).run(&mut out);
            add_mode(&mut out, samples(0.05), Mode { freq: 310.0, amp: 0.5, tau: 0.25, glide: 0.8, glide_tau: 0.3 });
            out
        }
        Cue::DriedGhastAmbientWater => {
            let mut out = vec![0.0; samples(0.9)];
            add_mode(&mut out, samples(0.05), Mode { freq: 330.0, amp: 0.6, tau: 0.3, glide: 0.85, glide_tau: 0.4 });
            for _ in 0..8 {
                let at = samples(rng.range(0.0, 0.7));
                add_mode(
                    &mut out,
                    at,
                    Mode { freq: rng.range(400.0, 900.0), amp: 0.3, tau: 0.03, glide: 1.6, glide_tau: 0.02 },
                );
            }
            out
        }
        Cue::DriedGhastTransition => {
            let mut out = noise(rng, samples(1.0), |t| dsp::ad(t, 0.2, 0.35) * 0.6);
            Biquad::bandpass(800.0, 0.9).run(&mut out);
            add_mode(&mut out, samples(0.1), Mode { freq: 260.0, amp: 0.7, tau: 0.4, glide: 1.25, glide_tau: 0.5 });
            out
        }
        _ => {
            let mut out = noise(rng, samples(0.6), |t| dsp::ad(t, 0.01, 0.15));
            Biquad::bandpass(1000.0, 0.8).run(&mut out);
            for _ in 0..10 {
                let at = samples(rng.range(0.02, 0.5));
                add_mode(
                    &mut out,
                    at,
                    Mode { freq: rng.range(500.0, 1200.0), amp: 0.3, tau: 0.025, glide: 1.7, glide_tau: 0.02 },
                );
            }
            out
        }
    }
}

/// The creaking heart's hurt (a deep, cracking groan of wood), its spawn
/// (a creak rising out of the ground) and the creaking's own spawn.
fn creaking(rng: &mut Rng, cue: Cue) -> Vec<f32> {
    let secs = if cue == Cue::CreakingHeartHurt { 0.7 } else { 1.1 };
    let mut out = crackle(rng, samples(secs), (0.6, 2.0), |t| 900.0 * dsp::ad(t, 0.05, secs * 0.4));
    Biquad::bandpass(if cue == Cue::CreakingSpawn { 900.0 } else { 600.0 }, 1.2).run(&mut out);
    let (f, glide) = match cue {
        Cue::CreakingHeartHurt => (120.0, 0.8),
        Cue::CreakingHeartSpawn => (70.0, 1.6),
        _ => (95.0, 1.3),
    };
    add_mode(&mut out, samples(0.02), Mode { freq: f, amp: 0.8, tau: secs * 0.4, glide, glide_tau: secs * 0.5 });
    out
}

/// These two 26.4.1 `sounds.json` imitations refer to events outside
/// `Voice`. Keep the reference so a pack can replace the call itself.
pub(super) fn imitation_source(sound: Sound) -> Option<(Sound, f32, f32)> {
    match sound {
        Sound::Event(Cue::ParrotImitateWarden) => {
            Some((Sound::Warden(crate::entity::warden::Cue::TendrilClicks), 0.8, 2.0))
        }
        Sound::Event(Cue::ParrotImitateEnderDragon) => Some((Sound::Event(Cue::EnderDragonAmbient), 0.2, 1.8)),
        _ => None,
    }
}

/// A parrot's imitation of `mob`'s call (Java's `entity.parrot.imitate.*`):
/// the mob's own call, sped up and thinned, with a squawk's rasp.
fn imitation(rng: &mut Rng, mob: &str) -> Vec<f32> {
    let voice = Voice::ALL.iter().copied().find(|v| v.name() == mob).unwrap_or(Voice::Parrot);
    let src = super::voices::render(voice, Call::Ambient, rng);
    let mut out = resample(&src, 1.35);
    Biquad::highpass(450.0, 0.7).run(&mut out);
    let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1e-6);
    let secs = out.len() as f32 / dsp::RATE;
    let mut rasp = crackle(rng, out.len(), (0.2, 0.6), |t| 1500.0 * (t / secs * std::f32::consts::PI).sin());
    Biquad::bandpass(2600.0, 1.2).run(&mut rasp);
    mix_into(&mut out, &rasp, 0.3 * peak, 0);
    out
}

/// An animal eating from the hand: crunches coloured by who eats.
fn eating(rng: &mut Rng, cue: Cue) -> Vec<f32> {
    let (rate, low, wet) = match cue {
        Cue::PigEat | Cue::PigBigEat | Cue::PigMiniEat => (0.9, 2600.0, false),
        Cue::BabyPigEat => (1.3, 0.0, false),
        Cue::GoatEat | Cue::GoatScreamingEat => (1.05, 0.0, false),
        Cue::SnifferEat => (0.7, 1800.0, false),
        Cue::ArmadilloEat => (1.25, 0.0, false),
        Cue::NautilusEat | Cue::ZombieNautilusEat => (0.85, 2000.0, true),
        Cue::BabyNautilusEat => (1.3, 2600.0, true),
        _ => (1.15, 0.0, false),
    };
    let mut out = resample(&crunch(rng), rate);
    if low > 0.0 {
        Biquad::lowpass(low, 0.7).run(&mut out);
    }
    let snort = match cue {
        Cue::PigEat | Cue::PigMiniEat | Cue::BabyPigEat => Some(1.0),
        Cue::PigBigEat => Some(0.8),
        Cue::GoatScreamingEat => Some(1.4),
        _ => None,
    };
    if let Some(k) = snort {
        let mut s = noise(rng, samples(0.12), |t| dsp::ad(t, 0.01, 0.04));
        Biquad::bandpass(700.0 * k, 2.0).run(&mut s);
        mix_into(&mut out, &s, 0.7, samples(0.02));
    }
    if wet {
        let secs = out.len() as f32 / dsp::RATE;
        for _ in 0..5 {
            let at = samples(rng.range(0.0, secs * 0.8));
            add_mode(
                &mut out,
                at,
                Mode { freq: rng.range(400.0, 900.0), amp: 0.3, tau: 0.02, glide: 1.6, glide_tau: 0.02 },
            );
        }
    }
    out
}

/// Wolf armor: a dull knock of scute on a hit it takes, a brittle crack,
/// a shattering break, a scraping repair and a buckle undone.
fn wolf_armor(rng: &mut Rng, cue: Cue) -> Vec<f32> {
    let knock = |rng: &mut Rng, f: f32, secs: f32| {
        let mut o = noise(rng, samples(secs), |t| dsp::ad(t, 0.002, secs * 0.2));
        Biquad::bandpass(f * 4.0, 1.2).run(&mut o);
        add_mode(&mut o, 0, Mode { freq: f, amp: 0.8, tau: secs * 0.3, glide: 0.97, glide_tau: 0.03 });
        o
    };
    match cue {
        Cue::WolfArmorDamage => knock(rng, 320.0, 0.2),
        Cue::WolfArmorCrack => {
            let mut o = knock(rng, 420.0, 0.25);
            let mut c = crackle(rng, o.len(), (0.2, 0.5), |t| 4000.0 * dsp::ad(t, 0.002, 0.04));
            Biquad::highpass(2500.0, 0.7).run(&mut c);
            mix_into(&mut o, &c, 0.8, 0);
            o
        }
        Cue::WolfArmorBreak => {
            let mut o = knock(rng, 260.0, 0.5);
            for i in 0..6 {
                let shard = knock(rng, 700.0 + 260.0 * i as f32, 0.12);
                mix_into(&mut o, &shard, 0.5, samples(0.015 + 0.035 * i as f32));
            }
            o
        }
        Cue::WolfArmorRepair => {
            let mut o = crackle(rng, samples(0.35), (0.3, 1.0), |t| 1800.0 * dsp::ad(t, 0.04, 0.12));
            Biquad::bandpass(1900.0, 0.9).run(&mut o);
            let k = knock(rng, 520.0, 0.12);
            mix_into(&mut o, &k, 0.8, samples(0.2));
            o
        }
        _ => {
            let mut o = noise(rng, samples(0.3), |t| dsp::ad(t, 0.03, 0.08) * 0.6);
            Biquad::bandpass(1600.0, 1.0).run(&mut o);
            let k = knock(rng, 600.0, 0.08);
            mix_into(&mut o, &k, 0.7, samples(0.12));
            o
        }
    }
}

/// Milk squirting into a pail or bowl: rhythmic squirts with a ringing
/// vessel; suspicious milk has a strange glimmer in it.
fn milking(rng: &mut Rng, cue: Cue) -> Vec<f32> {
    let mut out = vec![0.0; samples(0.7)];
    // v1.1 Track 4: a goat's pail rings between the cow's and the bowl.
    let ring = match cue {
        Cue::CowMilk => 520.0,
        Cue::GoatMilk | Cue::GoatScreamingMilk => 610.0,
        _ => 760.0,
    };
    for i in 0..3 {
        let at = 0.05 + 0.2 * i as f32 + rng.range(0.0, 0.03);
        let mut squirt = noise(rng, samples(0.12), |t| dsp::ad(t, 0.01, 0.04));
        Biquad::bandpass(rng.range(2200.0, 2800.0), 1.4).run(&mut squirt);
        mix_into(&mut out, &squirt, 0.8, samples(at));
        add_mode(
            &mut out,
            samples(at),
            Mode { freq: ring * rng.range(0.98, 1.02), amp: 0.3, tau: 0.08, glide: 1.0, glide_tau: 1.0 },
        );
    }
    // A screaming goat's milking: a shrill wobble over the squirts.
    if cue == Cue::GoatScreamingMilk {
        for (at, f) in [(0.12, 1320.0), (0.38, 1460.0)] {
            add_mode(&mut out, samples(at), Mode { freq: f, amp: 0.2, tau: 0.12, glide: 0.82, glide_tau: 0.1 });
        }
    }
    if cue == Cue::MooshroomSuspiciousMilk {
        for f in [1180.0, 1570.0] {
            add_mode(&mut out, samples(0.1), Mode { freq: f, amp: 0.25, tau: 0.3, glide: 1.06, glide_tau: 0.3 });
        }
    }
    out
}

/// A creature scooped up in a bucket: a slosh and its splashing.
fn scoop(rng: &mut Rng, cue: Cue) -> Vec<f32> {
    let mut out = noise(rng, samples(0.5), |t| dsp::ad(t, 0.02, 0.12) * 0.7);
    Biquad::bandpass(900.0, 0.8).run(&mut out);
    let (count, pitch) = match cue {
        Cue::BucketFillAxolotl => (6, 700.0),
        Cue::BucketFillTadpole => (10, 1100.0),
        _ => (8, 850.0),
    };
    for _ in 0..count {
        let at = samples(rng.range(0.0, 0.4));
        add_mode(
            &mut out,
            at,
            Mode { freq: pitch * rng.range(0.7, 1.4), amp: 0.35, tau: 0.025, glide: 1.7, glide_tau: 0.02 },
        );
    }
    add_mode(&mut out, 0, Mode { freq: 210.0, amp: 0.5, tau: 0.06, glide: 1.5, glide_tau: 0.08 });
    out
}

/// A call Java picks by the mob's state (`entity.<mob>.<call>`): the mob's
/// own voice in the call's mood: wet and bubbling in water, drier on land,
/// airy aloft, harsher when angry, quicker in retreat, warm and humming
/// while admiring gold, bouncing while celebrating, shrill for a
/// screaming goat.
fn state_call(rng: &mut Rng, cue: Cue) -> Option<Vec<f32>> {
    let (entity, call) = cue.event().strip_prefix("entity.")?.split_once('.')?;
    let mood = [
        "ambient_water",
        "ambient_land",
        "hurt_land",
        "death_land",
        "idle_air",
        "angry",
        "retreat",
        "admiring_item",
        "celebrate",
        "screaming.ambient",
        "screaming.hurt",
        "screaming.death",
    ];
    if !mood.contains(&call) {
        return None;
    }
    let name = if entity == "baby_nautilus" { "baby_nautilus" } else { entity };
    let voice = Voice::ALL.iter().copied().find(|v| v.name() == name).unwrap_or(Voice::Parrot);
    let base = if call.contains("hurt") {
        Call::Hurt
    } else if call.contains("death") {
        Call::Death
    } else {
        Call::Ambient
    };
    let src = super::voices::render(voice, base, rng);
    let rate = match call {
        "angry" => 0.9,
        "retreat" => 1.2,
        "admiring_item" => 1.05,
        "celebrate" => 1.15,
        c if c.starts_with("screaming") => 1.3,
        "idle_air" => 1.1,
        _ => 1.0,
    };
    let mut out = resample(&src, rate);
    let peak = out.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1e-6);
    let secs = out.len() as f32 / dsp::RATE;
    let env = |t: f32| (t / secs * std::f32::consts::PI).sin().max(0.0);
    match call {
        "ambient_water" => {
            for _ in 0..8 {
                let at = samples(rng.range(0.0, secs * 0.9));
                add_mode(
                    &mut out,
                    at,
                    Mode { freq: rng.range(400.0, 1000.0), amp: 0.3 * peak, tau: 0.02, glide: 1.6, glide_tau: 0.015 },
                );
            }
        }
        "ambient_land" | "hurt_land" | "death_land" => Biquad::lowpass(1600.0, 0.7).run(&mut out),
        "idle_air" => {
            let mut air = noise(rng, out.len(), |t| env(t) * 0.4);
            Biquad::bandpass(2500.0, 0.8).run(&mut air);
            mix_into(&mut out, &air, peak, 0);
        }
        "angry" => {
            let mut rasp = crackle(rng, out.len(), (0.2, 0.7), |t| 2000.0 * env(t));
            Biquad::bandpass(1200.0, 1.0).run(&mut rasp);
            mix_into(&mut out, &rasp, 0.4 * peak, 0);
        }
        "admiring_item" => {
            let f = rng.range(180.0, 220.0);
            let hum: Vec<f32> =
                (0..out.len()).map(|i| (std::f32::consts::TAU * f * i as f32 / dsp::RATE).sin()).collect();
            mix_into(&mut out, &hum, 0.15 * peak, 0);
        }
        "celebrate" => {
            for (i, s) in out.iter_mut().enumerate() {
                *s *= 0.75 + 0.25 * (std::f32::consts::TAU * 7.0 * i as f32 / dsp::RATE).sin();
            }
        }
        c if c.starts_with("screaming") => Biquad::highpass(600.0, 0.7).run(&mut out),
        _ => {}
    }
    Some(out)
}

/// The armadillo's shell: plates clicking shut as it rolls, a dull thump
/// landing rolled, a creak opening, a peek's soft click, a scute's tick as
/// it falls, a brush's bristles, and a muffled cry inside the shell.
fn armadillo(rng: &mut Rng, cue: Cue) -> Vec<f32> {
    let clicks = |rng: &mut Rng, n: usize, gap: f32, f: f32| {
        let mut o = vec![0.0; samples(gap * n as f32 + 0.15)];
        for i in 0..n {
            let at = samples(gap * i as f32 + rng.range(0.0, gap * 0.3));
            add_mode(
                &mut o,
                at,
                Mode { freq: f * rng.range(0.9, 1.1), amp: 0.6, tau: 0.015, glide: 1.0, glide_tau: 1.0 },
            );
        }
        o
    };
    match cue {
        Cue::ArmadilloRoll => clicks(rng, 6, 0.035, 1400.0),
        Cue::ArmadilloUnrollFinish => clicks(rng, 5, 0.05, 1100.0),
        Cue::ArmadilloUnrollStart => {
            let mut o = crackle(rng, samples(0.4), (0.6, 1.6), |t| 900.0 * dsp::ad(t, 0.05, 0.15));
            Biquad::bandpass(900.0, 1.2).run(&mut o);
            o
        }
        Cue::ArmadilloLand => {
            let mut o = noise(rng, samples(0.25), |t| dsp::ad(t, 0.003, 0.04));
            Biquad::lowpass(700.0, 0.8).run(&mut o);
            add_mode(&mut o, 0, Mode { freq: 170.0, amp: 0.8, tau: 0.06, glide: 0.9, glide_tau: 0.05 });
            o
        }
        Cue::ArmadilloPeek => clicks(rng, 2, 0.06, 1800.0),
        Cue::ArmadilloScuteDrop => {
            let mut o = clicks(rng, 1, 0.05, 2200.0);
            let tap = clicks(rng, 2, 0.04, 1300.0);
            mix_into(&mut o, &tap, 0.6, samples(0.06));
            o
        }
        Cue::ArmadilloBrush => {
            let mut o = noise(rng, samples(0.45), |t| (t / 0.45 * std::f32::consts::PI).sin() * 0.7);
            Biquad::bandpass(4200.0, 1.0).run(&mut o);
            o
        }
        _ => {
            let src = super::voices::render(Voice::Armadillo, Call::Hurt, rng);
            let mut o = resample(&src, 0.9);
            Biquad::lowpass(1200.0, 0.7).run(&mut o);
            o
        }
    }
}

/// R16b's sounds: `None` for the other cues.
pub fn render(cue: Cue, rng: &mut Rng) -> Option<Vec<f32>> {
    if let Some((set, call)) = cue.pet() {
        return Some(dsp::finish(pad(pet(set, call, rng)), if call == PetCall::Ambient { 0.55 } else { 0.6 }));
    }
    if let Some(mob) = cue.event().strip_prefix("entity.parrot.imitate.") {
        // Standalone renders include the entry's modifiers. Playback uses
        // the source buffer and applies them together with the bird's pitch.
        if let Some((sound, gain, pitch)) = imitation_source(Sound::Event(cue)) {
            let mut out = resample(&sound.render(rng.next_u32() % sound.variants()), pitch);
            for s in &mut out {
                *s *= gain;
            }
            return Some(out);
        }
        return Some(dsp::finish(pad(imitation(rng, mob)), 0.55));
    }
    if let Some(out) = state_call(rng, cue) {
        return Some(dsp::finish(pad(out), 0.55));
    }
    let (out, peak) = match cue {
        Cue::WolfShake => (shake(rng), 0.5),
        Cue::PufferFishBlowUp => (puff(rng, true), 0.55),
        Cue::PufferFishBlowOut => (puff(rng, false), 0.5),
        Cue::PufferFishSting => (sting(rng), 0.55),
        Cue::BeehiveEnter => (hive(rng, Some(0.05), 0.7), 0.5),
        Cue::BeehiveExit => (hive(rng, Some(0.4), 0.7), 0.5),
        Cue::BeehiveWork => (hive(rng, None, 1.4), 0.45),
        Cue::BeehiveDrip => {
            let mut o = vec![0.0; samples(0.25)];
            add_mode(
                &mut o,
                0,
                Mode { freq: rng.range(520.0, 640.0), amp: 1.0, tau: 0.05, glide: 0.7, glide_tau: 0.04 },
            );
            let mut s = noise(rng, o.len(), |t| dsp::ad(t, 0.004, 0.03) * 0.4);
            Biquad::lowpass(1500.0, 0.7).run(&mut s);
            mix_into(&mut o, &s, 1.0, 0);
            (o, 0.45)
        }
        Cue::BubbleColumnUpwardsAmbient => (column(rng, true, 1.4, false), 0.4),
        Cue::BubbleColumnWhirlpoolAmbient => (column(rng, false, 1.4, false), 0.4),
        Cue::BubbleColumnUpwardsInside => (column(rng, true, 1.0, true), 0.5),
        Cue::BubbleColumnWhirlpoolInside => (column(rng, false, 1.0, true), 0.5),
        Cue::EyeblossomOpen => (blossom(rng, true, false), 0.4),
        Cue::EyeblossomClose => (blossom(rng, false, false), 0.4),
        Cue::EyeblossomOpenLong => (blossom(rng, true, true), 0.4),
        Cue::EyeblossomCloseLong => (blossom(rng, false, true), 0.4),
        Cue::EyeblossomIdle => (whisper(rng, 2400.0, 0.0), 0.3),
        Cue::CreakingHeartIdle => (whisper(rng, 900.0, 85.0), 0.35),
        Cue::TrialSpawnerAmbient => (trial_hum(rng, false, false), 0.4),
        Cue::TrialSpawnerAmbientOminous => (trial_hum(rng, true, false), 0.4),
        Cue::VaultAmbient => (trial_hum(rng, false, true), 0.4),
        Cue::DriedGhastAmbient
        | Cue::DriedGhastAmbientWater
        | Cue::DriedGhastTransition
        | Cue::DriedGhastPlaceInWater => (dried_ghast(rng, cue), 0.45),
        Cue::GhastlingAmbient | Cue::GhastlingHurt | Cue::GhastlingDeath => {
            let call = match cue {
                Cue::GhastlingAmbient => Call::Ambient,
                Cue::GhastlingHurt => Call::Hurt,
                _ => Call::Death,
            };
            let src = super::voices::render(Voice::HappyGhast, call, rng);
            let mut o = resample(&src, 1.6);
            Biquad::highpass(300.0, 0.7).run(&mut o);
            (o, 0.5)
        }
        Cue::GhastlingSpawn => {
            let mut o = super::voices::render(Voice::HappyGhast, Call::Ambient, rng);
            o = resample(&o, 1.5);
            let mut pop = noise(rng, samples(0.15), |t| dsp::ad(t, 0.005, 0.04));
            Biquad::bandpass(1200.0, 1.0).run(&mut pop);
            mix_into(&mut o, &pop, 0.5, 0);
            (o, 0.5)
        }
        Cue::CreakingHeartHurt | Cue::CreakingHeartSpawn | Cue::CreakingSpawn => (creaking(rng, cue), 0.55),
        Cue::PigEat
        | Cue::PigBigEat
        | Cue::PigMiniEat
        | Cue::BabyPigEat
        | Cue::GoatEat
        | Cue::GoatScreamingEat
        | Cue::SnifferEat
        | Cue::ArmadilloEat
        | Cue::NautilusEat
        | Cue::BabyNautilusEat
        | Cue::ZombieNautilusEat
        | Cue::ParrotEat => (eating(rng, cue), 0.5),
        Cue::CowMilk | Cue::MooshroomMilk | Cue::MooshroomSuspiciousMilk | Cue::GoatMilk | Cue::GoatScreamingMilk => {
            (milking(rng, cue), 0.5)
        }
        Cue::MooshroomEat => (eating(rng, Cue::SnifferEat), 0.5),
        Cue::PlayerDeath => {
            let src = super::voices::render(Voice::Villager, Call::Death, rng);
            let mut o = resample(&src, 0.8);
            Biquad::lowpass(1800.0, 0.7).run(&mut o);
            (o, 0.55)
        }
        Cue::EndermanScream => {
            let src = super::voices::render(Voice::Enderman, Call::Hurt, rng);
            let mut o = resample(&src, 1.15);
            let peak = o.iter().fold(0.0f32, |m, s| m.max(s.abs())).max(1e-6);
            let mut shriek = noise(rng, o.len(), |t| dsp::ad(t, 0.05, 0.3) * 0.5);
            Biquad::bandpass(3200.0, 2.0).run(&mut shriek);
            mix_into(&mut o, &shriek, peak, 0);
            (o, 0.6)
        }
        Cue::FishingBobberSplash => {
            let mut o = noise(rng, samples(0.4), |t| dsp::ad(t, 0.005, 0.08));
            Biquad::bandpass(1400.0, 0.8).run(&mut o);
            for _ in 0..6 {
                let at = samples(rng.range(0.0, 0.25));
                add_mode(
                    &mut o,
                    at,
                    Mode { freq: rng.range(600.0, 1300.0), amp: 0.3, tau: 0.02, glide: 1.6, glide_tau: 0.015 },
                );
            }
            (o, 0.5)
        }
        Cue::FishingBobberRetrieve => {
            let mut o = noise(rng, samples(0.3), |t| {
                let x = t / 0.3;
                (x * std::f32::consts::PI).sin()
            });
            Biquad::bandpass(2000.0, 1.0).run(&mut o);
            let mut whirr = crackle(rng, o.len(), (0.1, 0.3), |t| 1500.0 * (t / 0.3 * std::f32::consts::PI).sin());
            Biquad::bandpass(3500.0, 1.5).run(&mut whirr);
            mix_into(&mut o, &whirr, 0.5, 0);
            (o, 0.45)
        }
        Cue::SplashPotionBreak => {
            let mut o = vec![0.0; samples(0.6)];
            for i in 0..5 {
                let f = rng.range(2400.0, 4200.0);
                add_mode(
                    &mut o,
                    samples(0.004 * i as f32),
                    Mode { freq: f, amp: 0.4, tau: 0.06, glide: 1.0, glide_tau: 1.0 },
                );
            }
            let mut slosh = noise(rng, o.len(), |t| dsp::ad(t, 0.01, 0.12) * 0.7);
            Biquad::bandpass(900.0, 0.8).run(&mut slosh);
            mix_into(&mut o, &slosh, 1.0, samples(0.01));
            (o, 0.55)
        }
        Cue::ArmadilloBrush
        | Cue::ArmadilloScuteDrop
        | Cue::ArmadilloRoll
        | Cue::ArmadilloUnrollFinish
        | Cue::ArmadilloUnrollStart
        | Cue::ArmadilloLand
        | Cue::ArmadilloPeek
        | Cue::ArmadilloHurtReduced => (armadillo(rng, cue), 0.5),
        Cue::HorseEat
        | Cue::BabyHorseEat
        | Cue::DonkeyEat
        | Cue::MuleEat
        | Cue::ZombieHorseEat
        | Cue::LlamaEat
        | Cue::CamelEat
        | Cue::CamelHuskEat => {
            let mut o = eating(rng, Cue::SnifferEat);
            let snort = match cue {
                Cue::BabyHorseEat => 1.4,
                Cue::DonkeyEat | Cue::MuleEat => 0.9,
                Cue::ZombieHorseEat => 0.7,
                Cue::LlamaEat => 1.2,
                _ => 1.0,
            };
            let mut s = noise(rng, samples(0.15), |t| dsp::ad(t, 0.01, 0.05));
            Biquad::bandpass(600.0 * snort, 1.5).run(&mut s);
            mix_into(&mut o, &s, 0.6, 0);
            (o, 0.5)
        }
        Cue::DonkeyChest | Cue::MuleChest | Cue::LlamaChest => {
            let mut o = noise(rng, samples(0.35), |t| dsp::ad(t, 0.004, 0.06));
            Biquad::bandpass(500.0, 1.0).run(&mut o);
            add_mode(&mut o, 0, Mode { freq: 180.0, amp: 0.7, tau: 0.08, glide: 0.95, glide_tau: 0.05 });
            let mut strap = noise(rng, samples(0.2), |t| dsp::ad(t, 0.02, 0.05) * 0.5);
            Biquad::bandpass(2400.0, 1.0).run(&mut strap);
            mix_into(&mut o, &strap, 0.7, samples(0.12));
            (o, 0.5)
        }
        Cue::RabbitJump => {
            let mut o = noise(rng, samples(0.18), |t| dsp::ad(t, 0.005, 0.04) * 0.6);
            Biquad::bandpass(1600.0, 1.0).run(&mut o);
            add_mode(&mut o, 0, Mode { freq: 340.0, amp: 0.5, tau: 0.03, glide: 1.3, glide_tau: 0.03 });
            (o, 0.45)
        }
        Cue::ChickenEgg => {
            let mut o = vec![0.0; samples(0.3)];
            add_mode(
                &mut o,
                0,
                Mode { freq: rng.range(820.0, 900.0), amp: 0.6, tau: 0.05, glide: 0.8, glide_tau: 0.05 },
            );
            let mut plop = noise(rng, o.len(), |t| dsp::ad(t, 0.004, 0.03));
            Biquad::bandpass(1100.0, 1.2).run(&mut plop);
            mix_into(&mut o, &plop, 0.6, samples(0.06));
            (o, 0.5)
        }
        Cue::BucketFillFish | Cue::BucketFillAxolotl | Cue::BucketFillTadpole => (scoop(rng, cue), 0.55),
        Cue::ShovelFlatten => {
            let mut o = crackle(rng, samples(0.35), (0.5, 1.6), |t| 2000.0 * dsp::ad(t, 0.01, 0.1));
            Biquad::bandpass(1300.0, 0.8).run(&mut o);
            let mut thud = noise(rng, o.len(), |t| dsp::ad(t, 0.004, 0.05));
            Biquad::lowpass(500.0, 0.8).run(&mut thud);
            mix_into(&mut o, &thud, 0.8, 0);
            (o, 0.5)
        }
        Cue::WolfArmorDamage
        | Cue::WolfArmorCrack
        | Cue::WolfArmorBreak
        | Cue::WolfArmorRepair
        | Cue::ArmorUnequipWolf => (wolf_armor(rng, cue), 0.55),
        _ => return None,
    };
    Some(dsp::finish(pad(out), peak))
}
