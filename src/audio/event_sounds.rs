//! v1.0 second gap round R16: original procedural sounds for the Java
//! events that used to play a stand-in ([`voxelcraft::event_cues`]). Each
//! is built from a few small generators (knocks, scrapes, swishes, pours,
//! glints and voiced blips) tuned to the event; nothing is sampled.

use super::dsp::{self, Biquad, Mode, Rng, add_mode, crackle, mix_into, noise, samples};
use voxelcraft::event_cues::Cue;

/// A damped knock: a body mode under a short band of noise.
pub(super) fn knock(rng: &mut Rng, secs: f32, body: f32, bright: f32, ring: f32) -> Vec<f32> {
    let mut out = noise(rng, samples(secs), |t| dsp::ad(t, 0.002, secs * 0.15) * 0.7);
    Biquad::bandpass(bright, 1.0).run(&mut out);
    add_mode(
        &mut out,
        0,
        Mode { freq: body * rng.range(0.96, 1.04), amp: 1.0, tau: secs * ring, glide: 0.95, glide_tau: 0.03 },
    );
    out
}

/// A scrape: grainy noise dragged through a moving band.
pub(super) fn scrape(rng: &mut Rng, secs: f32, from: f32, to: f32, grain: (f32, f32)) -> Vec<f32> {
    let mut out = crackle(rng, samples(secs), grain, |t| 2200.0 * dsp::ad(t, secs * 0.2, secs * 0.4));
    let mid = (from + to) * 0.5;
    Biquad::bandpass(mid, 0.9).run(&mut out);
    out
}

/// A swish of air: band-passed noise swelling and fading.
pub(super) fn swish(rng: &mut Rng, secs: f32, centre: f32, q: f32) -> Vec<f32> {
    let mut out = noise(rng, samples(secs), |t| {
        let x = t / secs;
        (x * std::f32::consts::PI).sin().powf(1.5)
    });
    Biquad::bandpass(centre, q).run(&mut out);
    out
}

/// Bubbles: rising damped modes, `count` of them over `secs`.
pub(super) fn bubbles(out: &mut [f32], rng: &mut Rng, secs: f32, count: u32, pitch: f32, amp: f32) {
    for _ in 0..count {
        let at = samples(rng.range(0.0, secs * 0.85));
        let f = pitch * rng.range(0.7, 1.5);
        add_mode(out, at, Mode { freq: f, amp: amp * rng.range(0.5, 1.0), tau: 0.03, glide: 1.8, glide_tau: 0.02 });
    }
}

/// A glint: a few high partials ringing out.
pub(super) fn glint(out: &mut [f32], at: f32, base: f32, amp: f32) {
    let start = samples(at);
    for (k, a) in [(1.0, 1.0), (2.7, 0.5), (5.1, 0.25)] {
        add_mode(out, start, Mode { freq: base * k, amp: amp * a, tau: 0.12, glide: 1.0, glide_tau: 1.0 });
    }
}

/// A pour: hiss through a low band with bubbles in it.
pub(super) fn pour(rng: &mut Rng, secs: f32, band: f32, bubble: f32, count: u32) -> Vec<f32> {
    let mut out = noise(rng, samples(secs), |t| dsp::ad(t, 0.03, secs * 0.35) * 0.6);
    Biquad::bandpass(band, 0.8).run(&mut out);
    bubbles(&mut out, rng, secs, count, bubble, 0.5);
    out
}

/// A voiced blip: a short tone gliding from `from` to `to` Hz.
pub(super) fn blip(rng: &mut Rng, secs: f32, from: f32, to: f32, buzz: f32) -> Vec<f32> {
    let mut out = vec![0.0; samples(secs)];
    add_mode(&mut out, 0, Mode { freq: from, amp: 1.0, tau: secs * 0.4, glide: to / from, glide_tau: secs * 0.3 });
    if buzz > 0.0 {
        let mut b = noise(rng, out.len(), |t| dsp::ad(t, 0.005, secs * 0.3) * buzz);
        Biquad::bandpass(from * 2.0, 2.0).run(&mut b);
        mix_into(&mut out, &b, 1.0, 0);
    }
    out
}

/// A shimmering warp (teleports): a swept band with a glassy tail.
pub(super) fn warp(rng: &mut Rng, secs: f32, from: f32, to: f32, tail: f32) -> Vec<f32> {
    let n = samples(secs);
    let mut out = noise(rng, n, |t| dsp::ad(t, secs * 0.1, secs * 0.3));
    // A crude swept band: two passes at the ends of the sweep.
    let mut a = out.clone();
    Biquad::bandpass(from, 3.0).run(&mut a);
    Biquad::bandpass(to, 3.0).run(&mut out);
    mix_into(&mut out, &a, 0.8, 0);
    if tail > 0.0 {
        glint(&mut out, secs * 0.2, tail, 0.4);
    }
    out
}

/// A door, trapdoor or fence gate of a wood set: the game's door hinge
/// and latch, resized and recoloured by kind and set (iron rings, cherry
/// is brighter, bamboo hollow, the nether woods dense and dull).
fn door_set(rng: &mut Rng, kind: u8, set: u8, open: bool) -> Vec<f32> {
    let src = super::sounds::door(rng, open);
    // Playback rate: trapdoors and gates are lighter and quicker.
    let rate = match (kind, set) {
        (1, 1) => 1.1,
        (1, _) => 1.25,
        (2, _) => 1.12,
        (_, 1) => 0.85,
        (_, 2) => 1.08,
        (_, 3) => 1.15,
        (_, 4) => 0.92,
        _ => 1.0,
    };
    let len = (src.len() as f32 / rate) as usize;
    let mut out: Vec<f32> = (0..len)
        .map(|i| {
            let x = i as f32 * rate;
            let j = x as usize;
            let f = x - j as f32;
            let a = src.get(j).copied().unwrap_or(0.0);
            let b = src.get(j + 1).copied().unwrap_or(0.0);
            a + (b - a) * f
        })
        .collect();
    match set {
        1 => {
            // Iron: a heavy ring over the knock.
            let at = if open { 0.02 } else { 0.0 };
            add_mode(&mut out, samples(at), Mode { freq: 310.0, amp: 0.5, tau: 0.25, glide: 1.0, glide_tau: 1.0 });
            add_mode(&mut out, samples(at), Mode { freq: 845.0, amp: 0.25, tau: 0.15, glide: 1.0, glide_tau: 1.0 });
        }
        2 => Biquad::highpass(220.0, 0.7).run(&mut out),
        3 => {
            let at = if open { 0.03 } else { 0.0 };
            add_mode(&mut out, samples(at), Mode { freq: 520.0, amp: 0.4, tau: 0.06, glide: 1.0, glide_tau: 1.0 });
        }
        4 => Biquad::lowpass(2400.0, 0.7).run(&mut out),
        _ => {}
    }
    if kind == 2 {
        // A gate's latch clacks.
        let clack = knock(rng, 0.06, 900.0, 3000.0, 0.15);
        let at = if open { 0 } else { out.len().saturating_sub(clack.len() + 1) };
        mix_into(&mut out, &clack, 0.4, at);
    }
    out
}

pub fn render(cue: Cue, rng: &mut Rng) -> Vec<f32> {
    use Cue::*;
    if let Some((kind, set, open)) = cue.door() {
        return dsp::finish(door_set(rng, kind, set, open), 0.55);
    }
    // R16b: wolves' and cats' sound sets, the pufferfish and animated blocks.
    if let Some(out) = super::pet_sounds::render(cue, rng) {
        return out;
    }
    // R16c: the events R16b left never played.
    if let Some(out) = super::cue_sounds::render(cue, rng) {
        return out;
    }
    let (out, peak) = match cue {
        // Wooden frames and stands: knocks; glow frames add a glint.
        ItemFramePlace | GlowItemFramePlace => {
            let mut o = knock(rng, 0.18, 260.0, 1800.0, 0.3);
            if cue == GlowItemFramePlace {
                glint(&mut o, 0.02, 2100.0, 0.25);
            }
            (o, 0.5)
        }
        ItemFrameAddItem | GlowItemFrameAddItem => {
            let mut o = knock(rng, 0.12, 420.0, 2600.0, 0.2);
            let tap = knock(rng, 0.08, 620.0, 3200.0, 0.2);
            mix_into(&mut o, &tap, 0.6, samples(0.04));
            if cue == GlowItemFrameAddItem {
                glint(&mut o, 0.03, 2400.0, 0.2);
            }
            (o, 0.45)
        }
        ItemFrameRotateItem | GlowItemFrameRotateItem => {
            let mut o = scrape(rng, 0.12, 2500.0, 3500.0, (0.3, 0.8));
            add_mode(&mut o, samples(0.09), Mode { freq: 1900.0, amp: 0.5, tau: 0.015, glide: 1.0, glide_tau: 1.0 });
            if cue == GlowItemFrameRotateItem {
                glint(&mut o, 0.06, 2600.0, 0.15);
            }
            (o, 0.4)
        }
        ItemFrameRemoveItem | GlowItemFrameRemoveItem => {
            let mut o = blip(rng, 0.1, 700.0, 420.0, 0.3);
            let k = knock(rng, 0.1, 300.0, 2000.0, 0.2);
            mix_into(&mut o, &k, 0.6, 0);
            if cue == GlowItemFrameRemoveItem {
                glint(&mut o, 0.02, 1900.0, 0.2);
            }
            (o, 0.45)
        }
        ItemFrameBreak | GlowItemFrameBreak => {
            let mut o = knock(rng, 0.3, 190.0, 1500.0, 0.25);
            let mut splinter = crackle(rng, o.len(), (0.3, 1.0), |t| 3000.0 * dsp::ad(t, 0.003, 0.06));
            Biquad::highpass(2500.0, 0.7).run(&mut splinter);
            mix_into(&mut o, &splinter, 0.5, 0);
            if cue == GlowItemFrameBreak {
                glint(&mut o, 0.01, 1800.0, 0.3);
            }
            (o, 0.6)
        }
        PaintingPlace => {
            let mut o = swish(rng, 0.18, 1400.0, 1.2);
            let k = knock(rng, 0.15, 210.0, 1500.0, 0.3);
            mix_into(&mut o, &k, 0.8, samples(0.08));
            (o, 0.5)
        }
        PaintingBreak => {
            let mut o = scrape(rng, 0.3, 1200.0, 2200.0, (0.6, 1.6));
            let k = knock(rng, 0.2, 180.0, 1300.0, 0.25);
            mix_into(&mut o, &k, 0.9, samples(0.04));
            (o, 0.6)
        }
        ArmorStandPlace => (knock(rng, 0.25, 150.0, 1200.0, 0.3), 0.55),
        ArmorStandHit => (knock(rng, 0.12, 330.0, 2200.0, 0.25), 0.5),
        ArmorStandBreak => {
            let mut o = knock(rng, 0.35, 140.0, 1100.0, 0.25);
            for i in 1..4 {
                let k = knock(rng, 0.12, 300.0 + 90.0 * i as f32, 2400.0, 0.2);
                mix_into(&mut o, &k, 0.5, samples(0.06 * i as f32));
            }
            (o, 0.6)
        }
        // The anchor: deep crystal thrums.
        RespawnAnchorCharge => {
            let mut o = vec![0.0; samples(0.9)];
            add_mode(&mut o, 0, Mode { freq: 82.0, amp: 1.0, tau: 0.35, glide: 1.5, glide_tau: 0.3 });
            glint(&mut o, 0.15, 520.0, 0.4);
            let s = swish(rng, 0.6, 900.0, 1.5);
            mix_into(&mut o, &s, 0.4, 0);
            (o, 0.6)
        }
        RespawnAnchorSetSpawn => {
            let mut o = vec![0.0; samples(1.4)];
            for (f, a) in [(98.0, 1.0), (147.0, 0.6), (196.0, 0.4)] {
                add_mode(&mut o, 0, Mode { freq: f, amp: a, tau: 0.6, glide: 1.0, glide_tau: 1.0 });
            }
            glint(&mut o, 0.05, 780.0, 0.3);
            (o, 0.6)
        }
        RespawnAnchorDeplete => {
            let mut o = vec![0.0; samples(1.1)];
            add_mode(&mut o, 0, Mode { freq: 160.0, amp: 1.0, tau: 0.45, glide: 0.45, glide_tau: 0.4 });
            let s = swish(rng, 0.8, 600.0, 1.2);
            mix_into(&mut o, &s, 0.5, 0);
            (o, 0.6)
        }
        RespawnAnchorAmbient => {
            let mut o = vec![0.0; samples(1.6)];
            add_mode(&mut o, samples(0.1), Mode { freq: 70.0, amp: 1.0, tau: 0.7, glide: 1.0, glide_tau: 1.0 });
            add_mode(&mut o, samples(0.1), Mode { freq: 140.5, amp: 0.4, tau: 0.6, glide: 1.0, glide_tau: 1.0 });
            (o, 0.4)
        }
        // Buckets and bottles.
        BucketFill => {
            let mut o = pour(rng, 0.45, 700.0, 500.0, 8);
            add_mode(&mut o, 0, Mode { freq: 180.0, amp: 0.6, tau: 0.08, glide: 1.6, glide_tau: 0.1 });
            (o, 0.55)
        }
        BucketFillLava => {
            let mut o = pour(rng, 0.5, 400.0, 220.0, 5);
            add_mode(&mut o, 0, Mode { freq: 110.0, amp: 0.8, tau: 0.12, glide: 1.4, glide_tau: 0.1 });
            (o, 0.55)
        }
        BucketFillPowderSnow => (scrape(rng, 0.35, 1600.0, 2600.0, (0.8, 2.0)), 0.5),
        BucketEmpty => (pour(rng, 0.6, 1100.0, 600.0, 12), 0.55),
        BucketEmptyLava => (pour(rng, 0.7, 450.0, 200.0, 6), 0.55),
        BucketEmptyPowderSnow => {
            let mut o = scrape(rng, 0.3, 1400.0, 2200.0, (1.0, 2.5));
            let k = knock(rng, 0.15, 150.0, 900.0, 0.3);
            mix_into(&mut o, &k, 0.5, samples(0.1));
            (o, 0.5)
        }
        BucketEmptyFish | BucketEmptyAxolotl | BucketEmptyTadpole => {
            let mut o = pour(rng, 0.5, 1000.0, 650.0, 10);
            let body = match cue {
                BucketEmptyAxolotl => 220.0,
                BucketEmptyTadpole => 520.0,
                _ => 300.0,
            };
            let flop = knock(rng, 0.08, body, 2600.0, 0.2);
            mix_into(&mut o, &flop, 0.6, samples(0.2));
            (o, 0.55)
        }
        BottleFill => {
            let mut o = pour(rng, 0.35, 1500.0, 900.0, 7);
            glint(&mut o, 0.0, 1700.0, 0.15);
            (o, 0.5)
        }
        BottleEmpty => {
            let mut o = pour(rng, 0.45, 1300.0, 800.0, 9);
            glint(&mut o, 0.0, 1500.0, 0.15);
            (o, 0.5)
        }
        BeehiveShear => {
            let mut o = scrape(rng, 0.25, 2600.0, 3600.0, (0.2, 0.5));
            let k = knock(rng, 0.12, 360.0, 2400.0, 0.2);
            mix_into(&mut o, &k, 0.6, samples(0.05));
            (o, 0.5)
        }
        // Items in hand.
        ItemBreak => {
            let mut o = knock(rng, 0.25, 420.0, 3200.0, 0.15);
            let mut crack = crackle(rng, o.len(), (0.2, 0.6), |t| 4000.0 * dsp::ad(t, 0.001, 0.04));
            Biquad::highpass(2800.0, 0.7).run(&mut crack);
            mix_into(&mut o, &crack, 0.7, 0);
            (o, 0.6)
        }
        SpyglassUse | SpyglassStopUsing => {
            let up = cue == SpyglassUse;
            let (a, b) = if up { (900.0, 1600.0) } else { (1600.0, 900.0) };
            let mut o = scrape(rng, 0.25, a, b, (0.2, 0.5));
            let mut ring = vec![0.0; o.len()];
            add_mode(&mut ring, samples(0.2), Mode { freq: b * 1.4, amp: 0.5, tau: 0.05, glide: 1.0, glide_tau: 1.0 });
            mix_into(&mut o, &ring, 1.0, 0);
            (o, 0.4)
        }
        ChorusFruitTeleport => (warp(rng, 0.6, 500.0, 1400.0, 900.0), 0.55),
        PlayerTeleport => (warp(rng, 0.5, 1200.0, 450.0, 650.0), 0.55),
        SnowballThrow => (swish(rng, 0.25, 1100.0, 1.0), 0.5),
        EggThrow => (swish(rng, 0.22, 1600.0, 1.2), 0.5),
        EnderPearlThrow => {
            let mut o = swish(rng, 0.3, 1300.0, 1.4);
            glint(&mut o, 0.05, 1900.0, 0.12);
            (o, 0.5)
        }
        SplashPotionThrow | LingeringPotionThrow => {
            let mut o = swish(rng, 0.28, 1500.0, 1.1);
            let base = if cue == SplashPotionThrow { 2300.0 } else { 1800.0 };
            glint(&mut o, 0.02, base, 0.15);
            bubbles(&mut o, rng, 0.2, 3, 900.0, 0.2);
            (o, 0.5)
        }
        ExperienceBottleThrow => {
            let mut o = swish(rng, 0.28, 1700.0, 1.1);
            glint(&mut o, 0.02, 2600.0, 0.2);
            (o, 0.5)
        }
        FishingBobberThrow => {
            let mut o = swish(rng, 0.35, 2200.0, 2.0);
            let mut whir = crackle(rng, o.len(), (0.2, 0.4), |t| 1500.0 * dsp::ad(t, 0.05, 0.15));
            Biquad::bandpass(3000.0, 1.5).run(&mut whir);
            mix_into(&mut o, &whir, 0.4, 0);
            (o, 0.5)
        }
        EnderEyeLaunch => {
            let mut o = warp(rng, 0.7, 700.0, 1600.0, 1200.0);
            let s = swish(rng, 0.5, 900.0, 1.0);
            mix_into(&mut o, &s, 0.6, 0);
            (o, 0.55)
        }
        SweetBerryBushPickBerries | CaveVinesPickBerries => {
            let mut o = scrape(rng, 0.2, 1800.0, 2600.0, (0.4, 1.2));
            let n = 2 + rng.next_u32() % 2;
            for i in 0..n {
                let p = blip(rng, 0.06, if cue == CaveVinesPickBerries { 820.0 } else { 650.0 }, 380.0, 0.2);
                mix_into(&mut o, &p, 0.6, samples(0.05 + 0.05 * i as f32));
            }
            (o, 0.5)
        }
        AxeStrip => {
            let mut o = scrape(rng, 0.4, 900.0, 1800.0, (0.6, 1.6));
            let k = knock(rng, 0.12, 240.0, 1400.0, 0.3);
            mix_into(&mut o, &k, 0.6, 0);
            (o, 0.55)
        }
        HoeTill => {
            let mut o = scrape(rng, 0.3, 600.0, 1300.0, (1.0, 2.5));
            let k = knock(rng, 0.12, 130.0, 700.0, 0.3);
            mix_into(&mut o, &k, 0.7, 0);
            (o, 0.55)
        }
        LodestoneCompassLock => {
            let mut o = knock(rng, 0.2, 180.0, 1500.0, 0.3);
            glint(&mut o, 0.05, 1300.0, 0.35);
            let mut hum = vec![0.0; samples(0.6)];
            add_mode(&mut hum, 0, Mode { freq: 330.0, amp: 0.4, tau: 0.25, glide: 1.0, glide_tau: 1.0 });
            o.resize(hum.len(), 0.0);
            mix_into(&mut o, &hum, 1.0, 0);
            (o, 0.5)
        }
        PumpkinCarve => {
            let mut o = scrape(rng, 0.3, 700.0, 1500.0, (0.8, 2.0));
            let mut wet = noise(rng, o.len(), |t| dsp::ad(t, 0.01, 0.06) * 0.6);
            Biquad::bandpass(480.0, 2.0).run(&mut wet);
            mix_into(&mut o, &wet, 0.7, 0);
            (o, 0.55)
        }
        TntPrimed => {
            let mut o = crackle(rng, samples(0.9), (0.2, 0.7), |t| 3200.0 * dsp::ad(t, 0.02, 0.5));
            Biquad::highpass(2200.0, 0.7).run(&mut o);
            let mut hiss = noise(rng, o.len(), |t| dsp::ad(t, 0.05, 0.4) * 0.4);
            Biquad::bandpass(4200.0, 1.0).run(&mut hiss);
            mix_into(&mut o, &hiss, 1.0, 0);
            (o, 0.5)
        }
        FlintAndSteelUse => {
            let mut o = scrape(rng, 0.12, 3000.0, 5000.0, (0.2, 0.5));
            let mut spark = crackle(rng, samples(0.12), (0.1, 0.3), |t| 5000.0 * dsp::ad(t, 0.002, 0.03));
            Biquad::highpass(4500.0, 0.7).run(&mut spark);
            mix_into(&mut o, &spark, 0.7, 0);
            (o, 0.5)
        }
        FireChargeUse => {
            let mut o = swish(rng, 0.5, 700.0, 0.8);
            let mut roar = crackle(rng, o.len(), (0.4, 1.2), |t| 2200.0 * dsp::ad(t, 0.02, 0.2));
            Biquad::lowpass(1800.0, 0.7).run(&mut roar);
            mix_into(&mut o, &roar, 0.6, 0);
            (o, 0.55)
        }
        DecoratedPotInsert => {
            let mut o = knock(rng, 0.25, 230.0, 1200.0, 0.4);
            let mut hollow = vec![0.0; o.len()];
            add_mode(&mut hollow, 0, Mode { freq: 410.0, amp: 0.5, tau: 0.09, glide: 1.0, glide_tau: 1.0 });
            mix_into(&mut o, &hollow, 1.0, 0);
            (o, 0.5)
        }
        GenericEat => {
            let mut o = crackle(rng, samples(0.16), (0.4, 1.2), |t| 2600.0 * dsp::ad(t, 0.004, 0.05));
            Biquad::bandpass(1600.0, 0.8).run(&mut o);
            add_mode(&mut o, 0, Mode { freq: 140.0, amp: 0.5, tau: 0.03, glide: 0.9, glide_tau: 0.02 });
            (o, 0.45)
        }
        GenericDrink => {
            let mut o = vec![0.0; samples(0.3)];
            for i in 0..2 {
                add_mode(
                    &mut o,
                    samples(0.03 + 0.12 * i as f32),
                    Mode { freq: rng.range(240.0, 300.0), amp: 0.9, tau: 0.05, glide: 1.5, glide_tau: 0.04 },
                );
            }
            let mut wet = noise(rng, o.len(), |t| dsp::ad(t, 0.01, 0.08) * 0.3);
            Biquad::lowpass(900.0, 0.8).run(&mut wet);
            mix_into(&mut o, &wet, 1.0, 0);
            (o, 0.45)
        }
        PlayerBurp => {
            let mut o = blip(rng, 0.35, 110.0, 95.0, 0.8);
            let mut throat = noise(rng, o.len(), |t| dsp::ad(t, 0.02, 0.1) * 0.5);
            Biquad::bandpass(500.0, 3.0).run(&mut throat);
            mix_into(&mut o, &throat, 1.0, 0);
            (o, 0.5)
        }
        // Mobs.
        ShulkerOpen | ShulkerClose => {
            let open = cue == ShulkerOpen;
            let mut o =
                scrape(rng, 0.35, if open { 500.0 } else { 800.0 }, if open { 900.0 } else { 450.0 }, (0.8, 2.0));
            let k = knock(rng, 0.15, if open { 260.0 } else { 200.0 }, 1300.0, 0.3);
            mix_into(&mut o, &k, 0.7, if open { 0 } else { samples(0.2) });
            (o, 0.5)
        }
        ShulkerShoot => {
            let mut o = swish(rng, 0.25, 1800.0, 1.5);
            glint(&mut o, 0.0, 1400.0, 0.3);
            (o, 0.55)
        }
        ShulkerTeleport => (warp(rng, 0.45, 900.0, 400.0, 0.0), 0.5),
        ShulkerBulletHit => {
            let mut o = blip(rng, 0.2, 1200.0, 600.0, 0.4);
            glint(&mut o, 0.0, 1600.0, 0.3);
            (o, 0.5)
        }
        ShulkerBulletHurt => {
            let mut o = crackle(rng, samples(0.18), (0.2, 0.6), |t| 3500.0 * dsp::ad(t, 0.002, 0.04));
            Biquad::bandpass(2600.0, 1.0).run(&mut o);
            glint(&mut o, 0.0, 1100.0, 0.25);
            (o, 0.5)
        }
        FrogTongue => {
            let mut o = blip(rng, 0.18, 900.0, 300.0, 0.3);
            let s = swish(rng, 0.12, 2200.0, 2.0);
            mix_into(&mut o, &s, 0.5, 0);
            (o, 0.5)
        }
        FrogEat => {
            let mut o = blip(rng, 0.2, 260.0, 170.0, 0.5);
            bubbles(&mut o, rng, 0.15, 2, 400.0, 0.3);
            (o, 0.5)
        }
        FrogLongJump => {
            let mut o = blip(rng, 0.25, 180.0, 340.0, 0.2);
            let s = swish(rng, 0.2, 1300.0, 1.0);
            mix_into(&mut o, &s, 0.5, 0);
            (o, 0.5)
        }
        FrogLaySpawn => {
            let mut o = noise(rng, samples(0.4), |t| dsp::ad(t, 0.02, 0.12) * 0.7);
            Biquad::lowpass(900.0, 1.0).run(&mut o);
            bubbles(&mut o, rng, 0.35, 6, 500.0, 0.4);
            (o, 0.5)
        }
        FrogspawnHatch => {
            let mut o = vec![0.0; samples(0.4)];
            bubbles(&mut o, rng, 0.35, 8, 900.0, 0.6);
            (o, 0.45)
        }
        TadpoleGrowUp => {
            let mut o = blip(rng, 0.35, 300.0, 700.0, 0.2);
            bubbles(&mut o, rng, 0.3, 5, 800.0, 0.4);
            (o, 0.45)
        }
        WanderingTraderDisappeared | WanderingTraderReappeared => {
            let out = cue == WanderingTraderDisappeared;
            let (a, b) = if out { (1400.0, 500.0) } else { (500.0, 1400.0) };
            let mut o = warp(rng, 0.7, a, b, if out { 0.0 } else { 1500.0 });
            let mut hum = vec![0.0; o.len()];
            add_mode(
                &mut hum,
                0,
                Mode { freq: 220.0, amp: 0.4, tau: 0.25, glide: if out { 0.7 } else { 1.4 }, glide_tau: 0.3 },
            );
            mix_into(&mut o, &hum, 1.0, 0);
            (o, 0.5)
        }
        // R8c: the elder's curse: a slow, falling wail over a low swell.
        ElderGuardianCurse => {
            let mut o = warp(rng, 1.6, 900.0, 260.0, 0.0);
            let mut moan = vec![0.0; o.len()];
            add_mode(&mut moan, 0, Mode { freq: 330.0, amp: 0.5, tau: 0.9, glide: 0.6, glide_tau: 0.8 });
            add_mode(&mut moan, samples(0.1), Mode { freq: 165.0, amp: 0.35, tau: 1.1, glide: 0.7, glide_tau: 0.9 });
            mix_into(&mut o, &moan, 1.0, 0);
            Biquad::lowpass(2200.0, 0.7).run(&mut o);
            (o, 0.55)
        }
        PandaEat => {
            let mut o = crackle(rng, samples(0.3), (0.6, 1.6), |t| 2000.0 * dsp::ad(t, 0.01, 0.1));
            Biquad::bandpass(1000.0, 0.8).run(&mut o);
            add_mode(&mut o, 0, Mode { freq: 110.0, amp: 0.6, tau: 0.05, glide: 0.9, glide_tau: 0.02 });
            (o, 0.5)
        }
        ArrowHit => {
            let mut o = knock(rng, 0.15, 260.0, 2200.0, 0.2);
            let mut thunk = vec![0.0; o.len()];
            add_mode(&mut thunk, 0, Mode { freq: 140.0, amp: 0.6, tau: 0.04, glide: 0.9, glide_tau: 0.02 });
            mix_into(&mut o, &thunk, 1.0, 0);
            (o, 0.5)
        }
        TotemUse => {
            let mut o = vec![0.0; samples(1.4)];
            for (i, f) in [523.0, 659.0, 784.0, 1046.0].into_iter().enumerate() {
                glint(&mut o, 0.08 * i as f32, f, 0.5);
            }
            let w = warp(rng, 1.0, 400.0, 1500.0, 0.0);
            mix_into(&mut o, &w, 0.5, 0);
            (o, 0.6)
        }
        StonecutterTakeResult => {
            let mut o = scrape(rng, 0.3, 2400.0, 3600.0, (0.2, 0.5));
            let k = knock(rng, 0.1, 380.0, 2600.0, 0.2);
            mix_into(&mut o, &k, 0.6, samples(0.2));
            (o, 0.5)
        }
        LoomTakeResult => {
            let mut o = swish(rng, 0.25, 1600.0, 1.0);
            let k = knock(rng, 0.12, 240.0, 1500.0, 0.3);
            mix_into(&mut o, &k, 0.5, samples(0.12));
            (o, 0.5)
        }
        CartographyTableTakeResult => {
            let mut o = swish(rng, 0.3, 2400.0, 1.4);
            let s2 = scrape(rng, 0.2, 2000.0, 3000.0, (0.3, 0.8));
            mix_into(&mut o, &s2, 0.6, samples(0.08));
            (o, 0.5)
        }
        SmithingTableUse => {
            let mut o = knock(rng, 0.3, 300.0, 2800.0, 0.2);
            add_mode(&mut o, 0, Mode { freq: 1250.0, amp: 0.4, tau: 0.12, glide: 1.0, glide_tau: 1.0 });
            (o, 0.55)
        }
        AnvilUse => {
            let mut o = vec![0.0; samples(0.8)];
            for (f, a, tau) in [(820.0, 1.0, 0.3), (1960.0, 0.5, 0.2), (3150.0, 0.3, 0.12)] {
                add_mode(&mut o, 0, Mode { freq: f * rng.range(0.98, 1.02), amp: a, tau, glide: 1.0, glide_tau: 1.0 });
            }
            let k = knock(rng, 0.1, 200.0, 2500.0, 0.2);
            mix_into(&mut o, &k, 0.5, 0);
            (o, 0.6)
        }
        AnvilDestroy => {
            let mut o = knock(rng, 0.6, 160.0, 1800.0, 0.3);
            for i in 0..4 {
                let k = knock(rng, 0.15, 600.0 + 250.0 * i as f32, 3000.0, 0.2);
                mix_into(&mut o, &k, 0.5, samples(0.07 * i as f32));
            }
            (o, 0.65)
        }
        BookPut => {
            let mut o = knock(rng, 0.15, 210.0, 1400.0, 0.3);
            let s2 = swish(rng, 0.12, 2200.0, 1.0);
            mix_into(&mut o, &s2, 0.5, 0);
            (o, 0.5)
        }
        BookPageTurn => (swish(rng, 0.22, 2800.0, 0.9), 0.45),
        ChorusFlowerGrow => {
            let mut o = scrape(rng, 0.35, 600.0, 1100.0, (0.6, 1.5));
            glint(&mut o, 0.1, 880.0, 0.25);
            (o, 0.5)
        }
        ChorusFlowerDeath => {
            let mut o = knock(rng, 0.3, 190.0, 1300.0, 0.3);
            let w = warp(rng, 0.3, 900.0, 300.0, 0.0);
            mix_into(&mut o, &w, 0.5, 0);
            (o, 0.5)
        }
        BrewingStandBrew => {
            let mut o = vec![0.0; samples(0.8)];
            bubbles(&mut o, rng, 0.75, 12, 700.0, 0.6);
            (o, 0.5)
        }
        EnchantmentTableUse => {
            let mut o = vec![0.0; samples(1.0)];
            for (i, f) in [392.0, 523.0, 659.0, 880.0, 1175.0].into_iter().enumerate() {
                glint(&mut o, 0.05 * i as f32, f * rng.range(0.99, 1.01), 0.35);
            }
            let s2 = swish(rng, 0.8, 2600.0, 0.8);
            mix_into(&mut o, &s2, 0.3, 0);
            (o, 0.5)
        }
        BoneMealUse => {
            let mut o = crackle(rng, samples(0.3), (0.3, 0.9), |t| 2600.0 * dsp::ad(t, 0.01, 0.1));
            Biquad::bandpass(2200.0, 1.0).run(&mut o);
            glint(&mut o, 0.05, 1500.0, 0.15);
            (o, 0.45)
        }
        PlayerHurtDrown | PlayerHurtOnFire | PlayerHurtFreeze | PlayerHurtSweetBerryBush => {
            // The player's "oof" with the cause's colour: bubbles, a hiss,
            // frost or a prickle.
            let mut o = blip(rng, 0.25, 210.0, 150.0, 0.7);
            match cue {
                PlayerHurtDrown => bubbles(&mut o, rng, 0.22, 6, 600.0, 0.5),
                PlayerHurtOnFire => {
                    let mut h = crackle(rng, o.len(), (0.2, 0.6), |t| 3000.0 * dsp::ad(t, 0.01, 0.1));
                    Biquad::highpass(3000.0, 0.7).run(&mut h);
                    mix_into(&mut o, &h, 0.5, 0);
                }
                PlayerHurtFreeze => glint(&mut o, 0.0, 2400.0, 0.3),
                _ => {
                    let s2 = scrape(rng, 0.15, 2600.0, 3600.0, (0.2, 0.5));
                    mix_into(&mut o, &s2, 0.5, 0);
                }
            }
            (o, 0.55)
        }
        SkeletonShoot => {
            let mut o = vec![0.0; samples(0.3)];
            add_mode(
                &mut o,
                0,
                Mode { freq: rng.range(190.0, 210.0), amp: 1.0, tau: 0.08, glide: 0.92, glide_tau: 0.05 },
            );
            let mut rattle = crackle(rng, o.len(), (0.2, 0.5), |t| 1600.0 * dsp::ad(t, 0.002, 0.04));
            Biquad::bandpass(2400.0, 1.2).run(&mut rattle);
            mix_into(&mut o, &rattle, 0.6, 0);
            let s = swish(rng, 0.2, 1500.0, 1.0);
            mix_into(&mut o, &s, 0.5, samples(0.02));
            (o, 0.55)
        }
        DecoratedPotShatter => {
            let mut o = knock(rng, 0.4, 260.0, 2600.0, 0.2);
            for i in 0..6 {
                let shard = knock(rng, 0.1, 900.0 + 300.0 * i as f32, 4000.0, 0.15);
                mix_into(&mut o, &shard, 0.5, samples(0.02 + 0.04 * i as f32));
            }
            (o, 0.6)
        }
        PlayerSmallFall => (knock(rng, 0.2, 140.0, 900.0, 0.3), 0.5),
        PlayerSplashHighSpeed => {
            let mut o = noise(rng, samples(0.8), |t| dsp::ad(t, 0.01, 0.25));
            Biquad::bandpass(1300.0, 0.6).run(&mut o);
            bubbles(&mut o, rng, 0.7, 14, 700.0, 0.5);
            (o, 0.6)
        }
        AmethystChime => {
            let mut o = vec![0.0; samples(1.2)];
            for f in [1318.0, 1976.0, 2637.0] {
                glint(&mut o, rng.range(0.0, 0.05), f * rng.range(0.99, 1.01), 0.4);
            }
            (o, 0.45)
        }
        CropPlant | NetherWartPlant => {
            let wart = cue == NetherWartPlant;
            let mut o = crackle(rng, samples(0.25), (0.5, 1.5), |t| 1600.0 * dsp::ad(t, 0.005, 0.06));
            Biquad::lowpass(if wart { 1400.0 } else { 2400.0 }, 0.8).run(&mut o);
            let k = knock(rng, 0.12, if wart { 140.0 } else { 190.0 }, 900.0, 0.3);
            mix_into(&mut o, &k, 0.6, 0);
            if wart {
                let mut wet = noise(rng, o.len(), |t| dsp::ad(t, 0.01, 0.05) * 0.5);
                Biquad::bandpass(500.0, 2.0).run(&mut wet);
                mix_into(&mut o, &wet, 0.6, 0);
            }
            (o, 0.45)
        }
        // Blocks' ambient sounds.
        SandIdle => {
            let mut o =
                crackle(rng, samples(1.2), (0.3, 1.0), |t| 900.0 * (t * 2.6).sin().abs() * dsp::ad(t, 0.2, 0.5));
            Biquad::bandpass(3400.0, 0.7).run(&mut o);
            (o, 0.35)
        }
        DeadBushIdle => {
            let mut o = crackle(rng, samples(0.6), (0.4, 1.2), |t| 1600.0 * dsp::ad(t, 0.05, 0.2));
            Biquad::bandpass(2600.0, 1.0).run(&mut o);
            (o, 0.35)
        }
        DryGrassAmbient => {
            let mut o = noise(rng, samples(1.8), |t| (t * 1.7).sin().max(0.0) * 0.6);
            Biquad::bandpass(2200.0, 0.6).run(&mut o);
            let rustle = crackle(rng, o.len(), (0.3, 0.9), |t| 500.0 * (t * 1.7).sin().max(0.0));
            mix_into(&mut o, &rustle, 0.3, 0);
            (o, 0.3)
        }
        FireflyBushIdle => {
            let mut o = vec![0.0; samples(1.0)];
            for i in 0..5 {
                let at = 0.1 + 0.15 * i as f32 + rng.range(0.0, 0.05);
                add_mode(
                    &mut o,
                    samples(at),
                    Mode { freq: rng.range(3800.0, 4600.0), amp: 0.5, tau: 0.03, glide: 1.0, glide_tau: 1.0 },
                );
            }
            (o, 0.3)
        }
        PoplarLeavesAmbient => (swish(rng, 1.2, 1800.0, 0.6), 0.3),
        FurnaceFireCrackle | BlastFurnaceFireCrackle => {
            let blast = cue == BlastFurnaceFireCrackle;
            let mut o =
                crackle(rng, samples(0.8), (0.3, 1.0), |t| if blast { 1500.0 } else { 900.0 } * dsp::ad(t, 0.02, 0.35));
            Biquad::bandpass(if blast { 2600.0 } else { 1800.0 }, 0.8).run(&mut o);
            let mut roar = noise(rng, o.len(), |t| dsp::ad(t, 0.1, 0.3) * 0.3);
            Biquad::lowpass(500.0, 0.7).run(&mut roar);
            mix_into(&mut o, &roar, 1.0, 0);
            (o, 0.45)
        }
        SmokerSmoke => {
            let mut o = noise(rng, samples(0.9), |t| dsp::ad(t, 0.15, 0.35) * 0.7);
            Biquad::bandpass(1400.0, 0.7).run(&mut o);
            (o, 0.4)
        }
        CampfireCrackle | FireAmbient => {
            let fire = cue == FireAmbient;
            let secs = if fire { 1.5 } else { 0.7 };
            let mut o = crackle(rng, samples(secs), (0.3, 1.2), |t| 1100.0 * dsp::ad(t, 0.05, secs * 0.4));
            Biquad::bandpass(2000.0, 0.8).run(&mut o);
            if fire {
                let mut roar = noise(rng, o.len(), |t| dsp::ad(t, 0.3, 0.6) * 0.6);
                Biquad::lowpass(700.0, 0.7).run(&mut roar);
                mix_into(&mut o, &roar, 1.0, 0);
            }
            (o, 0.45)
        }
        LavaPop => {
            let mut o = blip(rng, 0.12, 180.0, 420.0, 0.4);
            let mut sizzle = crackle(rng, o.len(), (0.2, 0.6), |t| 2500.0 * dsp::ad(t, 0.005, 0.05));
            Biquad::highpass(2500.0, 0.7).run(&mut sizzle);
            mix_into(&mut o, &sizzle, 0.4, 0);
            (o, 0.45)
        }
        LavaAmbient => {
            let mut o = noise(rng, samples(1.6), |t| dsp::ad(t, 0.3, 0.7) * 0.5);
            Biquad::lowpass(400.0, 0.8).run(&mut o);
            bubbles(&mut o, rng, 1.4, 6, 160.0, 0.6);
            (o, 0.45)
        }
        WaterAmbient => {
            let mut o = noise(rng, samples(1.4), |t| dsp::ad(t, 0.2, 0.6) * 0.4);
            Biquad::bandpass(900.0, 0.7).run(&mut o);
            bubbles(&mut o, rng, 1.2, 10, 600.0, 0.4);
            (o, 0.4)
        }
        // Doors, trapdoors and gates are rendered above.
        _ => (door_set(rng, 0, 0, true), 0.55),
    };
    dsp::finish(out, peak)
}
