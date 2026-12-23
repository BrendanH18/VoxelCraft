//! v1.0 second gap round R16c: original procedural sounds for the Java
//! events R16b listed as never played (redstone parts, blocks, mobs'
//! actions, players and combat). Nothing is sampled: each is built from
//! the game's own voices ([`super::voices`]) made over, or from the small
//! generators R16 wrote ([`super::event_sounds`]) and a few of its own.

use super::dsp::{self, Biquad, Mode, Rng, add_mode, crackle, mix_into, noise, samples};
use super::event_sounds::{blip, knock, pour, scrape, swish, warp};
use super::voices::{Call, Voice};
use voxelcraft::event_cues::Cue;

/// Silence before a sound starts, so no buffer begins on a click.
fn pad(mut out: Vec<f32>) -> Vec<f32> {
    let mut v = vec![0.0; samples(0.004)];
    v.append(&mut out);
    v
}

/// `src` played back `rate` times as fast (above 1 is higher and shorter).
fn resample(src: &[f32], rate: f32) -> Vec<f32> {
    let len = ((src.len() as f32) / rate) as usize;
    (0..len)
        .map(|i| {
            let x = i as f32 * rate;
            let j = x as usize;
            let f = x - j as f32;
            let a = src.get(j).copied().unwrap_or(0.0);
            let b = src.get(j + 1).copied().unwrap_or(0.0);
            a + (b - a) * f
        })
        .collect()
}

/// The game's voice `name` making `call`, played `rate` times as fast.
fn voice(rng: &mut Rng, name: &str, call: Call, rate: f32) -> Vec<f32> {
    let v = Voice::ALL.iter().copied().find(|v| v.name() == name).unwrap_or(Voice::Zombie);
    resample(&super::voices::render(v, call, rng), rate)
}

/// A conversion: the old voice sliding into the new one under a shimmer.
fn conversion(rng: &mut Rng, from: &str, to: &str) -> Vec<f32> {
    let a = voice(rng, from, Call::Hurt, 1.0);
    let b = voice(rng, to, Call::Ambient, 0.9);
    let mut out = vec![0.0; a.len().max(samples(0.35) + b.len())];
    mix_at(&mut out, &a, 0.8, 0.0);
    mix_at(&mut out, &b, 0.9, 0.35);
    let w = warp(rng, 1.0, 1800.0, 500.0, 0.0);
    mix_at(&mut out, &w, 0.35, 0.1);
    out
}

/// Bubbles over `secs` of `out`, kept inside the buffer.
fn bubbles(out: &mut [f32], rng: &mut Rng, secs: f32, count: u32, pitch: f32, amp: f32) {
    let room = (out.len() as f32 / dsp::RATE - 0.05).max(0.0);
    super::event_sounds::bubbles(out, rng, secs.min(room), count, pitch, amp);
}

/// A glint at `at` seconds, only where it starts inside the buffer.
fn glint(out: &mut [f32], at: f32, base: f32, amp: f32) {
    if samples(at) < out.len() {
        super::event_sounds::glint(out, at, base, amp);
    }
}

/// A ringing mode added only where it fits in `out`.
fn ring(out: &mut [f32], at: f32, freq: f32, amp: f32, tau: f32, glide: f32) {
    let start = samples(at).min(out.len());
    add_mode(out, start, Mode { freq, amp, tau, glide, glide_tau: tau.max(0.01) });
}

/// `src` mixed into `out` at `at` seconds, where it fits.
fn mix_at(out: &mut [f32], src: &[f32], gain: f32, at: f32) {
    let start = samples(at).min(out.len());
    mix_into(out, src, gain, start);
}

/// A switch's click: a hard tick over the body of its material. `body` is
/// the material's ring, `bright` its tick's band; off is lower and duller.
fn click(rng: &mut Rng, body: f32, bright: f32, on: bool) -> Vec<f32> {
    let (body, bright) = if on { (body, bright) } else { (body * 0.82, bright * 0.75) };
    let mut out = knock(rng, 0.09, body, bright, 0.18);
    let tick = knock(rng, 0.03, bright * 0.6, bright, 0.08);
    mix_at(&mut out, &tick, 0.8, 0.0);
    out
}

/// A pressure plate: a soft thump with its material's click under it.
fn plate(rng: &mut Rng, body: f32, bright: f32, on: bool) -> Vec<f32> {
    let mut out = knock(rng, 0.14, body * 0.55, bright * 0.5, 0.25);
    let c = click(rng, body, bright, on);
    mix_at(&mut out, &c, 0.5, 0.01);
    out
}

/// A material's ring and tick band for buttons and plates.
fn material(cue: Cue) -> Option<(f32, f32, bool)> {
    use Cue::*;
    Some(match cue {
        StoneButtonClickOn | StonePressurePlateClickOn => (1250.0, 4200.0, true),
        StoneButtonClickOff | StonePressurePlateClickOff => (1250.0, 4200.0, false),
        WoodenButtonClickOn | WoodenPressurePlateClickOn => (620.0, 2600.0, true),
        WoodenButtonClickOff | WoodenPressurePlateClickOff => (620.0, 2600.0, false),
        CherryWoodButtonClickOn | CherryWoodPressurePlateClickOn => (760.0, 3300.0, true),
        CherryWoodButtonClickOff | CherryWoodPressurePlateClickOff => (760.0, 3300.0, false),
        BambooWoodButtonClickOn | BambooWoodPressurePlateClickOn => (880.0, 2300.0, true),
        BambooWoodButtonClickOff | BambooWoodPressurePlateClickOff => (880.0, 2300.0, false),
        NetherWoodButtonClickOn | NetherWoodPressurePlateClickOn => (520.0, 2000.0, true),
        NetherWoodButtonClickOff | NetherWoodPressurePlateClickOff => (520.0, 2000.0, false),
        MetalPressurePlateClickOn => (1900.0, 5200.0, true),
        MetalPressurePlateClickOff => (1900.0, 5200.0, false),
        _ => return None,
    })
}

/// A hiss: high noise fading out (fizzes, steam, burning).
fn hiss(rng: &mut Rng, secs: f32, band: f32) -> Vec<f32> {
    let mut out = noise(rng, samples(secs), |t| dsp::ad(t, 0.01, secs * 0.35));
    Biquad::highpass(band, 0.7).run(&mut out);
    out
}

pub fn render(cue: Cue, rng: &mut Rng) -> Option<Vec<f32>> {
    use Cue::*;
    if let Some((body, bright, on)) = material(cue) {
        let plated = cue.event().contains("pressure_plate");
        let out = if plated { plate(rng, body, bright, on) } else { click(rng, body, bright, on) };
        return Some(dsp::finish(pad(out), 0.5));
    }
    let (out, peak) = match cue {
        LeverClick => {
            // A ratchet over a click: the lever's arm snapping over.
            let mut o = click(rng, 900.0, 3400.0, true);
            let r = knock(rng, 0.05, 1500.0, 3800.0, 0.1);
            mix_at(&mut o, &r, 0.6, 0.025);
            (o, 0.5)
        }
        ComparatorClick => (click(rng, 1450.0, 4600.0, true), 0.45),
        PistonExtend | PistonContract => {
            let out = cue == PistonExtend;
            let mut o = swish(rng, 0.22, if out { 900.0 } else { 700.0 }, 1.2);
            let thunk = knock(rng, 0.18, if out { 120.0 } else { 105.0 }, 900.0, 0.3);
            mix_at(&mut o, &thunk, 1.0, if out { 0.12 } else { 0.1 });
            let rattle = scrape(rng, 0.1, 1800.0, 2600.0, (0.3, 0.8));
            mix_at(&mut o, &rattle, 0.4, 0.02);
            (o, 0.6)
        }
        TripwireClickOn | TripwireClickOff => (click(rng, 1700.0, 5000.0, cue == TripwireClickOn), 0.45),
        TripwireAttach => {
            let mut o = click(rng, 1300.0, 4400.0, true);
            let twang = blip(rng, 0.12, 900.0, 860.0, 0.0);
            mix_at(&mut o, &twang, 0.3, 0.01);
            (o, 0.45)
        }
        TripwireDetach => {
            let mut o = blip(rng, 0.1, 900.0, 600.0, 0.2);
            let c = click(rng, 1300.0, 4400.0, false);
            mix_at(&mut o, &c, 0.7, 0.0);
            (o, 0.45)
        }
        DispenserDispense => {
            let mut o = knock(rng, 0.12, 300.0, 2400.0, 0.2);
            let c = click(rng, 1100.0, 3800.0, true);
            mix_at(&mut o, &c, 0.7, 0.0);
            (o, 0.55)
        }
        DispenserFail => (click(rng, 1600.0, 4800.0, true), 0.45),
        DispenserLaunch => {
            let mut o = knock(rng, 0.1, 330.0, 2600.0, 0.2);
            let w = swish(rng, 0.25, 1600.0, 1.3);
            mix_at(&mut o, &w, 0.8, 0.0);
            (o, 0.55)
        }
        RedstoneTorchBurnout => {
            let mut o = hiss(rng, 0.45, 2500.0);
            let c = crackle(rng, o.len(), (0.2, 0.5), |t| 900.0 * dsp::ad(t, 0.005, 0.1));
            mix_into(&mut o, &c, 0.3, 0);
            (o, 0.45)
        }
        // Mobs.
        EnderDragonAmbient => {
            let mut o = voice(rng, "ravager", Call::Ambient, 0.62);
            let g = voice(rng, "ghast", Call::Ambient, 0.7);
            mix_at(&mut o, &g, 0.4, 0.05);
            Biquad::lowpass(1800.0, 0.7).run(&mut o);
            (o, 0.6)
        }
        EnderDragonHurt => {
            let mut o = voice(rng, "ravager", Call::Hurt, 0.7);
            Biquad::lowpass(2200.0, 0.7).run(&mut o);
            (o, 0.6)
        }
        GenericDeath => {
            let mut o = voice(rng, "zombie", Call::Death, 0.8);
            Biquad::lowpass(1500.0, 0.7).run(&mut o);
            (o, 0.55)
        }
        EnderDragonShoot | GhastShoot => {
            // A fiery cough: a burst of roaring noise with a low thump.
            let dragon = cue == EnderDragonShoot;
            let mut o = noise(rng, samples(0.7), |t| dsp::ad(t, 0.01, 0.18));
            Biquad::lowpass(if dragon { 1200.0 } else { 1600.0 }, 0.7).run(&mut o);
            ring(&mut o, 0.0, if dragon { 70.0 } else { 95.0 }, 0.8, 0.12, 0.6);
            let c = crackle(rng, o.len(), (0.3, 0.9), |t| 1200.0 * dsp::ad(t, 0.02, 0.2));
            mix_into(&mut o, &c, 0.25, 0);
            (o, 0.6)
        }
        GhastWarn => {
            let mut o = voice(rng, "ghast", Call::Ambient, 1.15);
            Biquad::highpass(300.0, 0.7).run(&mut o);
            (o, 0.55)
        }
        IronGolemAttack => {
            let mut o = swish(rng, 0.2, 700.0, 1.0);
            let k = knock(rng, 0.25, 140.0, 1200.0, 0.3);
            mix_at(&mut o, &k, 0.9, 0.1);
            ring(&mut o, 0.1, 380.0, 0.3, 0.2, 1.0);
            (o, 0.6)
        }
        IronGolemDamage => {
            let mut o = knock(rng, 0.3, 260.0, 3000.0, 0.25);
            let c = crackle(rng, o.len(), (0.2, 0.6), |t| 2500.0 * dsp::ad(t, 0.002, 0.06));
            mix_into(&mut o, &c, 0.5, 0);
            ring(&mut o, 0.0, 620.0, 0.4, 0.3, 1.0);
            ring(&mut o, 0.0, 1330.0, 0.2, 0.2, 1.0);
            (o, 0.6)
        }
        ZombieInfect => {
            let mut o = voice(rng, "zombie", Call::Ambient, 0.85);
            let v = voice(rng, "villager", Call::Hurt, 0.9);
            mix_at(&mut o, &v, 0.7, 0.05);
            (o, 0.6)
        }
        ZombieVillagerConverted => (conversion(rng, "zombie_villager", "villager"), 0.6),
        ZombieVillagerCure => {
            let mut o = vec![0.0; samples(1.6)];
            for (i, f) in [523.0, 659.0, 784.0, 1046.0].into_iter().enumerate() {
                glint(&mut o, 0.12 * i as f32, f, 0.4);
            }
            let w = warp(rng, 1.5, 300.0, 1500.0, 0.0);
            mix_at(&mut o, &w, 0.4, 0.0);
            (o, 0.5)
        }
        ZombieConvertedToDrowned => {
            let mut o = conversion(rng, "zombie", "drowned");
            bubbles(&mut o, rng, 0.9, 12, 500.0, 0.4);
            (o, 0.6)
        }
        HuskConvertedToZombie => {
            let mut o = conversion(rng, "husk", "zombie");
            bubbles(&mut o, rng, 0.9, 8, 450.0, 0.3);
            (o, 0.6)
        }
        SkeletonConvertedToStray => {
            let mut o = conversion(rng, "skeleton", "stray");
            let frost = scrape(rng, 0.5, 3000.0, 4200.0, (0.2, 0.6));
            mix_at(&mut o, &frost, 0.4, 0.05);
            (o, 0.6)
        }
        // v1.9 Track 4: frost settling in (a cold scrape) or thawing away
        // (bubbles, as the drowning conversions have).
        ZombieConvertedToFrostbite => {
            let mut o = conversion(rng, "zombie", "frostbite");
            let frost = scrape(rng, 0.6, 2800.0, 4600.0, (0.2, 0.6));
            mix_at(&mut o, &frost, 0.45, 0.05);
            (o, 0.6)
        }
        FrostbiteConvertedToZombie => {
            let mut o = conversion(rng, "frostbite", "zombie");
            bubbles(&mut o, rng, 0.9, 10, 420.0, 0.35);
            (o, 0.6)
        }
        DrownedConvertedToZombie => {
            let mut o = conversion(rng, "drowned", "zombie");
            let frost = scrape(rng, 0.5, 2600.0, 4000.0, (0.2, 0.5));
            mix_at(&mut o, &frost, 0.4, 0.1);
            (o, 0.6)
        }
        PiglinConvertedToZombified => (conversion(rng, "piglin", "zombified_piglin"), 0.6),
        PiglinBruteConvertedToZombified => (conversion(rng, "piglin_brute", "zombified_piglin"), 0.6),
        HoglinConvertedToZombified => (conversion(rng, "hoglin", "zoglin"), 0.6),
        MooshroomConvert => {
            let mut o = warp(rng, 0.8, 600.0, 1800.0, 900.0);
            let m = voice(rng, "cow", Call::Ambient, 1.1);
            mix_at(&mut o, &m, 0.5, 0.1);
            (o, 0.55)
        }
        ThornsHit => {
            let mut o = scrape(rng, 0.18, 2600.0, 3800.0, (0.2, 0.5));
            let k = knock(rng, 0.1, 500.0, 3000.0, 0.15);
            mix_at(&mut o, &k, 0.7, 0.0);
            (o, 0.5)
        }
        TurtleEggBreak | TurtleEggCrack | TurtleEggHatch => {
            // Shell cracking: a sharp crack, more and bigger as it opens.
            let n = match cue {
                TurtleEggCrack => 2,
                TurtleEggHatch => 5,
                _ => 4,
            };
            let mut o = vec![0.0; samples(0.4)];
            for i in 0..n {
                let body = rng.range(1500.0, 2600.0);
                let k = knock(rng, 0.05, body, 5200.0, 0.1);
                let at = 0.035 * i as f32 + rng.range(0.0, 0.02);
                mix_at(&mut o, &k, 0.7, at);
            }
            if cue != TurtleEggCrack {
                let wet = pour(rng, 0.25, 900.0, 700.0, 3);
                mix_at(&mut o, &wet, 0.3, 0.05);
            }
            (o, 0.5)
        }
        TurtleLayEgg => {
            let mut o = scrape(rng, 0.5, 1400.0, 2200.0, (0.8, 2.0));
            let plop = knock(rng, 0.12, 180.0, 900.0, 0.3);
            mix_at(&mut o, &plop, 0.8, 0.35);
            (o, 0.45)
        }
        ZombieDestroyEgg => {
            let mut o = knock(rng, 0.12, 220.0, 1800.0, 0.25);
            let c = knock(rng, 0.05, 2200.0, 5000.0, 0.1);
            mix_at(&mut o, &c, 0.6, 0.02);
            (o, 0.5)
        }
        VillagerYes | WanderingTraderYes => {
            // A pleased two-note "hm-hm".
            let name = if cue == VillagerYes { "villager" } else { "wandering_trader" };
            let a = voice(rng, name, Call::Ambient, 1.12);
            let mut o = vec![0.0; a.len() + samples(0.12)];
            mix_at(&mut o, &a, 0.7, 0.0);
            let b = voice(rng, name, Call::Ambient, 1.25);
            mix_at(&mut o, &b, 0.6, 0.12);
            (o, 0.55)
        }
        WanderingTraderNo => {
            let mut o = voice(rng, "wandering_trader", Call::Hurt, 0.85);
            Biquad::lowpass(2200.0, 0.7).run(&mut o);
            (o, 0.55)
        }
        VillagerTrade | WanderingTraderTrade => {
            let name = if cue == VillagerTrade { "villager" } else { "wandering_trader" };
            (voice(rng, name, Call::Ambient, 0.95), 0.55)
        }
        WanderingTraderDrinkPotion | WanderingTraderDrinkMilk => {
            let milk = cue == WanderingTraderDrinkMilk;
            let mut o = pour(rng, 0.3, if milk { 800.0 } else { 1100.0 }, 500.0, 5);
            ring(&mut o, 0.0, 260.0, 0.4, 0.06, 1.3);
            (o, 0.45)
        }
        CreakingActivate | CreakingDeactivate | CreakingFreeze | CreakingUnfreeze | CreakingSway => {
            // Wood under strain: a creak bent up or down by the change.
            let (rate, crack) = match cue {
                CreakingActivate => (0.85, true),
                CreakingDeactivate => (1.2, false),
                CreakingFreeze => (1.0, true),
                CreakingUnfreeze => (0.9, false),
                _ => (1.1, false),
            };
            let mut o = voice(rng, "creaking", Call::Ambient, rate);
            if crack {
                let k = knock(rng, 0.08, 320.0, 2600.0, 0.15);
                mix_at(&mut o, &k, 0.6, 0.0);
            }
            if cue == CreakingSway {
                let sw = swish(rng, 0.4, 500.0, 0.8);
                mix_at(&mut o, &sw, 0.5, 0.0);
            }
            (o, 0.55)
        }
        CreakingAttack => {
            let mut o = swish(rng, 0.25, 600.0, 1.0);
            let c = voice(rng, "creaking", Call::Hurt, 0.8);
            mix_at(&mut o, &c, 0.8, 0.05);
            (o, 0.6)
        }
        PandaAggressiveAmbient => {
            let mut o = voice(rng, "panda", Call::Ambient, 0.85);
            let g = voice(rng, "polar_bear", Call::Ambient, 1.2);
            mix_at(&mut o, &g, 0.3, 0.0);
            (o, 0.55)
        }
        PandaWorriedAmbient => (voice(rng, "panda", Call::Ambient, 1.25), 0.55),
        PandaCantBreed => {
            let mut o = voice(rng, "panda", Call::Hurt, 1.15);
            Biquad::lowpass(2600.0, 0.7).run(&mut o);
            (o, 0.5)
        }
        PandaPreSneeze => {
            // A sharp in-breath.
            let mut o = noise(rng, samples(0.45), |t| (t / 0.4).min(1.0) * dsp::ad(t, 0.35, 0.05));
            Biquad::bandpass(1800.0, 1.2).run(&mut o);
            (o, 0.4)
        }
        PandaSneeze => {
            let mut o = noise(rng, samples(0.35), |t| dsp::ad(t, 0.005, 0.08));
            Biquad::bandpass(2400.0, 0.8).run(&mut o);
            let v = voice(rng, "panda", Call::Hurt, 1.4);
            mix_at(&mut o, &v, 0.4, 0.0);
            (o, 0.6)
        }
        PandaBite => {
            let mut o = knock(rng, 0.12, 240.0, 2000.0, 0.2);
            let c = knock(rng, 0.05, 900.0, 3800.0, 0.1);
            mix_at(&mut o, &c, 0.8, 0.03);
            (o, 0.55)
        }
        BeeLoopAggressive => {
            // The bee's buzz made harsher and higher, as a seamless loop
            // (R18: `BeeAggressiveSoundInstance` loops it).
            let (pre, looped, xfade) = (0.1, 1.0, 0.2);
            let n = samples(looped);
            let mut o = super::voices::bee_loop(rng, 1.18);
            let mut rasp = noise(rng, samples(pre + looped + xfade), |_| 1.0);
            Biquad::bandpass(1400.0, 3.0).run(&mut rasp);
            let rasp = dsp::finish_loop(rasp, samples(pre), n, samples(xfade), 0.3);
            for (i, (s, r)) in o.iter_mut().zip(&rasp).enumerate() {
                // A flutter of whole cycles in the loop.
                let flutter = (std::f32::consts::TAU * 14.0 * i as f32 / dsp::RATE).sin().abs();
                *s += r * flutter;
            }
            return Some(dsp::finish_loop(o, 0, n, 0, 0.5));
        }
        BeePollinate => {
            let mut o = voice(rng, "bee", Call::Ambient, 1.3);
            glint(&mut o, 0.05, 2200.0, 0.2);
            (o, 0.45)
        }
        BeeSting => {
            let mut o = swish(rng, 0.12, 3000.0, 2.0);
            let k = knock(rng, 0.06, 1400.0, 5000.0, 0.1);
            mix_at(&mut o, &k, 0.8, 0.04);
            (o, 0.5)
        }
        DolphinAttack => {
            let mut o = voice(rng, "dolphin", Call::Hurt, 1.1);
            let k = knock(rng, 0.1, 300.0, 2000.0, 0.2);
            mix_at(&mut o, &k, 0.6, 0.0);
            (o, 0.55)
        }
        DolphinEat => {
            let mut o = knock(rng, 0.1, 280.0, 1800.0, 0.2);
            let k = knock(rng, 0.1, 300.0, 1800.0, 0.2);
            mix_at(&mut o, &k, 0.8, 0.12);
            bubbles(&mut o, rng, 0.2, 4, 700.0, 0.3);
            (o, 0.5)
        }
        DolphinJump => {
            let mut o = pour(rng, 0.6, 1200.0, 700.0, 10);
            let w = swish(rng, 0.3, 1600.0, 1.0);
            mix_at(&mut o, &w, 0.6, 0.0);
            (o, 0.55)
        }
        DolphinPlay => {
            let a = voice(rng, "dolphin", Call::Ambient, 1.25);
            let mut o = vec![0.0; a.len() + samples(0.1)];
            mix_at(&mut o, &a, 0.8, 0.0);
            let b = voice(rng, "dolphin", Call::Ambient, 1.45);
            mix_at(&mut o, &b, 0.6, 0.1);
            (o, 0.55)
        }
        AxolotlAttack => {
            let mut o = knock(rng, 0.08, 500.0, 2600.0, 0.15);
            bubbles(&mut o, rng, 0.1, 3, 900.0, 0.4);
            (o, 0.5)
        }
        HoglinAttack | ZoglinAttack => {
            let name = if cue == HoglinAttack { "hoglin" } else { "zoglin" };
            let mut o = voice(rng, name, Call::Hurt, 0.8);
            let k = knock(rng, 0.15, 160.0, 1400.0, 0.25);
            mix_at(&mut o, &k, 0.7, 0.0);
            (o, 0.6)
        }
        PolarBearWarning => {
            let mut o = voice(rng, "polar_bear", Call::Hurt, 0.75);
            Biquad::lowpass(1600.0, 0.7).run(&mut o);
            (o, 0.6)
        }
        RavagerCelebrate => (voice(rng, "ravager", Call::Ambient, 1.2), 0.55),
        WitchCelebrate => {
            let a = voice(rng, "witch", Call::Ambient, 1.15);
            let mut o = vec![0.0; a.len() + samples(0.15)];
            mix_at(&mut o, &a, 0.8, 0.0);
            let b = voice(rng, "witch", Call::Ambient, 1.35);
            mix_at(&mut o, &b, 0.6, 0.15);
            (o, 0.55)
        }
        IllusionerCastSpell => {
            let mut o = warp(rng, 0.9, 2200.0, 700.0, 1300.0);
            let v = voice(rng, "illusioner", Call::Ambient, 1.1);
            mix_at(&mut o, &v, 0.4, 0.05);
            (o, 0.55)
        }
        WitchDrink => {
            let mut o = pour(rng, 0.5, 900.0, 450.0, 8);
            ring(&mut o, 0.0, 240.0, 0.4, 0.08, 1.4);
            (o, 0.5)
        }
        WitchThrow => {
            let mut o = swish(rng, 0.28, 1500.0, 1.1);
            let v = voice(rng, "witch", Call::Ambient, 1.4);
            mix_at(&mut o, &v, 0.25, 0.0);
            (o, 0.5)
        }
        LlamaSpit => {
            let mut o = noise(rng, samples(0.25), |t| dsp::ad(t, 0.005, 0.05));
            Biquad::bandpass(2600.0, 1.5).run(&mut o);
            let p = blip(rng, 0.08, 500.0, 260.0, 0.3);
            mix_at(&mut o, &p, 0.6, 0.0);
            (o, 0.5)
        }
        SquidSquirt | GlowSquidSquirt => {
            let mut o = pour(rng, 0.45, 600.0, 400.0, 6);
            let w = swish(rng, 0.3, 900.0, 1.4);
            mix_at(&mut o, &w, 0.6, 0.0);
            if cue == GlowSquidSquirt {
                glint(&mut o, 0.05, 1800.0, 0.2);
            }
            (o, 0.5)
        }
        StriderEat => {
            let mut o = crackle(rng, samples(0.5), (0.4, 1.2), |t| 900.0 * dsp::ad(t, 0.01, 0.15));
            Biquad::bandpass(1500.0, 0.8).run(&mut o);
            let v = voice(rng, "strider", Call::Ambient, 1.2);
            mix_at(&mut o, &v, 0.4, 0.1);
            (o, 0.5)
        }
        StriderHappy => (voice(rng, "strider", Call::Ambient, 1.3), 0.55),
        StriderRetreat => {
            let mut o = voice(rng, "strider", Call::Hurt, 1.15);
            Biquad::highpass(250.0, 0.7).run(&mut o);
            (o, 0.55)
        }
        GoatPrepareRam | GoatScreamingPrepareRam => {
            let screaming = cue == GoatScreamingPrepareRam;
            let mut o = voice(rng, "goat", Call::Ambient, if screaming { 1.25 } else { 0.9 });
            let st = scrape(rng, 0.3, 700.0, 1100.0, (0.6, 1.5));
            mix_at(&mut o, &st, 0.4, 0.0);
            (o, 0.55)
        }
        GoatRamImpact | GoatScreamingRamImpact => {
            let mut o = knock(rng, 0.3, 130.0, 1400.0, 0.3);
            let k = knock(rng, 0.12, 420.0, 2600.0, 0.2);
            mix_at(&mut o, &k, 0.7, 0.0);
            if cue == GoatScreamingRamImpact {
                let v = voice(rng, "goat", Call::Hurt, 1.3);
                mix_at(&mut o, &v, 0.3, 0.02);
            }
            (o, 0.6)
        }
        GoatHornBreak => {
            let mut o = knock(rng, 0.2, 700.0, 3800.0, 0.2);
            let c = crackle(rng, o.len(), (0.2, 0.5), |t| 3000.0 * dsp::ad(t, 0.002, 0.04));
            mix_into(&mut o, &c, 0.6, 0);
            ring(&mut o, 0.0, 1650.0, 0.3, 0.15, 1.0);
            (o, 0.55)
        }
        PhantomFlap => {
            let mut o = swish(rng, 0.35, 450.0, 0.9);
            let s2 = swish(rng, 0.2, 900.0, 1.2);
            mix_at(&mut o, &s2, 0.4, 0.08);
            (o, 0.45)
        }
        PhantomSwoop => {
            let mut o = swish(rng, 0.9, 1100.0, 0.7);
            let v = voice(rng, "phantom", Call::Ambient, 0.9);
            mix_at(&mut o, &v, 0.5, 0.1);
            (o, 0.6)
        }
        PhantomBite => {
            let mut o = knock(rng, 0.1, 380.0, 3200.0, 0.15);
            let c = knock(rng, 0.05, 1200.0, 4500.0, 0.1);
            mix_at(&mut o, &c, 0.7, 0.03);
            (o, 0.5)
        }
        HorseSaddle
        | CamelSaddle
        | CamelHuskSaddle
        | PigSaddle
        | NautilusSaddleEquip
        | NautilusSaddleUnderwaterEquip => {
            // Leather settling and a buckle.
            let mut o = scrape(rng, 0.3, 900.0, 1500.0, (1.0, 3.0));
            let thump = knock(rng, 0.15, 170.0, 900.0, 0.3);
            mix_at(&mut o, &thump, 0.7, 0.05);
            let buckle = knock(rng, 0.05, 2400.0, 5200.0, 0.1);
            mix_at(&mut o, &buckle, 0.4, 0.18);
            match cue {
                NautilusSaddleUnderwaterEquip => {
                    Biquad::lowpass(1400.0, 0.7).run(&mut o);
                    bubbles(&mut o, rng, 0.3, 6, 600.0, 0.4);
                }
                CamelHuskSaddle => Biquad::lowpass(2200.0, 0.7).run(&mut o),
                _ => {}
            }
            (o, 0.5)
        }
        LlamaSwag => {
            let mut o = swish(rng, 0.3, 1200.0, 0.8);
            let s2 = scrape(rng, 0.25, 1500.0, 2200.0, (1.5, 3.5));
            mix_at(&mut o, &s2, 0.5, 0.03);
            (o, 0.45)
        }
        SaddleUnequip | HappyGhastUnequip | HorseArmorUnequip | LlamaCarpetUnequip => {
            // Shears snipping a strap.
            let mut o = knock(rng, 0.06, 2800.0, 6000.0, 0.1);
            let k = knock(rng, 0.06, 3200.0, 6000.0, 0.1);
            mix_at(&mut o, &k, 0.8, 0.07);
            let fall = scrape(rng, 0.2, 900.0, 1400.0, (1.0, 2.5));
            mix_at(&mut o, &fall, 0.5, 0.12);
            (o, 0.5)
        }
        HappyGhastEquip => {
            let mut o = scrape(rng, 0.35, 800.0, 1300.0, (1.0, 3.0));
            let v = voice(rng, "happy_ghast", Call::Ambient, 1.2);
            mix_at(&mut o, &v, 0.3, 0.1);
            (o, 0.5)
        }
        HappyGhastHarnessGogglesDown | HappyGhastHarnessGogglesUp => {
            let down = cue == HappyGhastHarnessGogglesDown;
            let mut o = blip(rng, 0.18, if down { 900.0 } else { 600.0 }, if down { 600.0 } else { 900.0 }, 0.2);
            let k = knock(rng, 0.06, 1800.0, 4500.0, 0.1);
            mix_at(&mut o, &k, 0.6, if down { 0.12 } else { 0.0 });
            (o, 0.45)
        }
        NautilusDash | NautilusDashLand | ZombieNautilusDash | ZombieNautilusDashLand => {
            let zombie = matches!(cue, ZombieNautilusDash | ZombieNautilusDashLand);
            let land = matches!(cue, NautilusDashLand | ZombieNautilusDashLand);
            let mut o = if land { swish(rng, 0.4, 1300.0, 0.9) } else { pour(rng, 0.45, 800.0, 500.0, 10) };
            let w = swish(rng, 0.35, 600.0, 1.2);
            mix_at(&mut o, &w, 0.7, 0.0);
            if zombie {
                let v = voice(rng, "zombie_nautilus", Call::Ambient, 1.1);
                mix_at(&mut o, &v, 0.3, 0.05);
                Biquad::lowpass(2400.0, 0.7).run(&mut o);
            }
            (o, 0.55)
        }
        NautilusDashReady | NautilusDashReadyLand | ZombieNautilusDashReady | ZombieNautilusDashReadyLand => {
            let zombie = matches!(cue, ZombieNautilusDashReady | ZombieNautilusDashReadyLand);
            let mut o = vec![0.0; samples(0.5)];
            glint(&mut o, 0.0, if zombie { 700.0 } else { 900.0 }, 0.4);
            glint(&mut o, 0.08, if zombie { 1050.0 } else { 1350.0 }, 0.3);
            if matches!(cue, NautilusDashReady | ZombieNautilusDashReady) {
                bubbles(&mut o, rng, 0.3, 4, 700.0, 0.3);
            }
            (o, 0.45)
        }
        HappyGhastRiding | NautilusRiding => {
            // R18: wind (or water) rushing past as a seamless loop
            // (`RidingEntitySoundInstance` loops it).
            let ghast = cue == HappyGhastRiding;
            let (pre, looped, xfade) = (0.1, 1.2, 0.25);
            let mut o = noise(rng, samples(pre + looped + xfade), |_| 1.0);
            Biquad::bandpass(if ghast { 700.0 } else { 450.0 }, 0.6).run(&mut o);
            if !ghast {
                // Bubbles inside the loop, clear of the crossfade.
                let mut b = vec![0.0; samples(looped)];
                bubbles(&mut b, rng, looped - 0.4, 6, 500.0, 0.3);
                mix_into(&mut o, &b, 1.0, samples(pre + 0.3));
            }
            return Some(dsp::finish_loop(o, samples(pre), samples(looped), samples(xfade), 0.35));
        }
        SpongeAbsorb => {
            let mut o = pour(rng, 0.5, 700.0, 450.0, 9);
            let sq = scrape(rng, 0.3, 500.0, 900.0, (1.0, 2.5));
            mix_at(&mut o, &sq, 0.5, 0.1);
            (o, 0.5)
        }
        WetSpongeDries => {
            let mut o = hiss(rng, 0.7, 2000.0);
            let c = crackle(rng, o.len(), (0.2, 0.6), |t| 600.0 * dsp::ad(t, 0.05, 0.3));
            mix_into(&mut o, &c, 0.3, 0);
            (o, 0.45)
        }
        BigDripleafTiltDown | BigDripleafTiltUp => {
            let down = cue == BigDripleafTiltDown;
            let mut o = swish(rng, 0.25, if down { 800.0 } else { 1200.0 }, 1.0);
            let k = knock(rng, 0.1, if down { 180.0 } else { 260.0 }, 1200.0, 0.25);
            mix_at(&mut o, &k, 0.6, if down { 0.12 } else { 0.0 });
            let creak = blip(rng, 0.15, if down { 420.0 } else { 300.0 }, if down { 300.0 } else { 420.0 }, 0.5);
            mix_at(&mut o, &creak, 0.3, 0.02);
            (o, 0.45)
        }
        CandleAmbient => {
            let mut o = crackle(rng, samples(0.4), (0.2, 0.6), |t| 300.0 * dsp::ad(t, 0.01, 0.15));
            Biquad::bandpass(2800.0, 0.8).run(&mut o);
            (o, 0.3)
        }
        PointedDripstoneDripLavaIntoCauldron | PointedDripstoneDripWaterIntoCauldron => {
            let lava = cue == PointedDripstoneDripLavaIntoCauldron;
            let mut o = blip(rng, 0.12, if lava { 260.0 } else { 900.0 }, if lava { 520.0 } else { 1500.0 }, 0.1);
            ring(&mut o, 0.0, if lava { 180.0 } else { 420.0 }, 0.5, 0.15, 1.0);
            if lava {
                let s2 = hiss(rng, 0.12, 3000.0);
                mix_at(&mut o, &s2, 0.3, 0.0);
            }
            (o, 0.45)
        }
        LavaExtinguish => {
            let mut o = hiss(rng, 0.6, 1500.0);
            let c = crackle(rng, o.len(), (0.2, 0.5), |t| 1500.0 * dsp::ad(t, 0.005, 0.1));
            mix_into(&mut o, &c, 0.4, 0);
            (o, 0.5)
        }
        BatTakeoff => {
            let mut o = swish(rng, 0.2, 2000.0, 1.5);
            let s2 = swish(rng, 0.15, 2600.0, 1.8);
            mix_at(&mut o, &s2, 0.7, 0.07);
            (o, 0.45)
        }
        BlazeBurn => {
            let mut o = noise(rng, samples(0.9), |t| dsp::ad(t, 0.15, 0.35) * 0.7);
            Biquad::lowpass(900.0, 0.7).run(&mut o);
            let c = crackle(rng, o.len(), (0.3, 1.0), |t| 900.0 * dsp::ad(t, 0.05, 0.4));
            mix_into(&mut o, &c, 0.4, 0);
            (o, 0.45)
        }
        GenericBurn => {
            let mut o = hiss(rng, 0.35, 2500.0);
            let c = crackle(rng, o.len(), (0.2, 0.5), |t| 2000.0 * dsp::ad(t, 0.005, 0.08));
            mix_into(&mut o, &c, 0.5, 0);
            (o, 0.5)
        }
        GenericExtinguishFire => {
            let mut o = hiss(rng, 0.6, 1800.0);
            bubbles(&mut o, rng, 0.3, 4, 900.0, 0.2);
            (o, 0.5)
        }
        ArrowHitPlayer => {
            let mut o = vec![0.0; samples(0.5)];
            for (f, a) in [(1046.0, 0.8), (2093.0, 0.3), (3136.0, 0.15)] {
                ring(&mut o, 0.0, f, a, 0.18, 1.0);
            }
            (o, 0.45)
        }
        BoatPaddleWater => {
            let mut o = pour(rng, 0.35, 900.0, 500.0, 6);
            let w = swish(rng, 0.25, 700.0, 1.0);
            mix_at(&mut o, &w, 0.6, 0.0);
            (o, 0.45)
        }
        BoatPaddleLand => {
            let mut o = scrape(rng, 0.3, 600.0, 1000.0, (1.0, 2.5));
            let k = knock(rng, 0.1, 200.0, 1200.0, 0.25);
            mix_at(&mut o, &k, 0.6, 0.0);
            (o, 0.45)
        }
        DolphinSplash | AxolotlSplash => {
            let big = cue == DolphinSplash;
            let mut o = noise(rng, samples(0.5), |t| dsp::ad(t, 0.005, 0.12));
            Biquad::bandpass(if big { 1100.0 } else { 1600.0 }, 0.7).run(&mut o);
            bubbles(&mut o, rng, 0.4, if big { 10 } else { 6 }, if big { 600.0 } else { 900.0 }, 0.4);
            (o, 0.5)
        }
        HostileSplash => {
            // v1.2 Track 7: a heavy body dropping in: a low slap, a darker
            // splash and a few deep bubbles.
            let mut o = noise(rng, samples(0.6), |t| dsp::ad(t, 0.004, 0.15));
            Biquad::bandpass(800.0, 0.6).run(&mut o);
            let k = knock(rng, 0.08, 140.0, 900.0, 0.2);
            mix_at(&mut o, &k, 0.7, 0.0);
            bubbles(&mut o, rng, 0.45, 8, 420.0, 0.35);
            (o, 0.5)
        }
        BreezeSlide => {
            let mut o = swish(rng, 0.45, 1400.0, 0.8);
            let w = warp(rng, 0.4, 2200.0, 900.0, 0.0);
            mix_at(&mut o, &w, 0.4, 0.0);
            (o, 0.5)
        }
        BreezeWindBurst => {
            let mut o = noise(rng, samples(0.8), |t| dsp::ad(t, 0.004, 0.18));
            Biquad::lowpass(1600.0, 0.7).run(&mut o);
            ring(&mut o, 0.0, 90.0, 0.7, 0.15, 0.7);
            let w = swish(rng, 0.6, 2400.0, 0.9);
            mix_at(&mut o, &w, 0.5, 0.05);
            (o, 0.6)
        }
        ParrotFly => {
            let mut o = swish(rng, 0.18, 1800.0, 1.4);
            let s2 = swish(rng, 0.12, 2600.0, 1.6);
            mix_at(&mut o, &s2, 0.6, 0.05);
            (o, 0.4)
        }
        ArmorStandFall => {
            let mut o = knock(rng, 0.3, 140.0, 1100.0, 0.3);
            let k = knock(rng, 0.12, 380.0, 2400.0, 0.2);
            mix_at(&mut o, &k, 0.6, 0.04);
            (o, 0.55)
        }
        CrossbowLoadingStart
        | CrossbowLoadingMiddle
        | CrossbowQuickCharge1
        | CrossbowQuickCharge2
        | CrossbowQuickCharge3 => {
            // The string drawn back over the stock: a ratchet, quicker and
            // brighter the faster the enchantment charges it.
            let (secs, band) = match cue {
                CrossbowLoadingMiddle => (0.3, 2200.0),
                CrossbowQuickCharge1 => (0.3, 2600.0),
                CrossbowQuickCharge2 => (0.25, 2900.0),
                CrossbowQuickCharge3 => (0.2, 3200.0),
                _ => (0.35, 2000.0),
            };
            let mut o = scrape(rng, secs, band * 0.8, band * 1.2, (0.4, 1.0));
            let creak = blip(rng, secs * 0.8, 420.0, 520.0, 0.4);
            mix_at(&mut o, &creak, 0.4, 0.0);
            (o, 0.45)
        }
        GoldenDandelionUse | GoldenDandelionUnuse => {
            let up = cue == GoldenDandelionUse;
            let mut o = vec![0.0; samples(0.7)];
            let notes: [f32; 3] = if up { [784.0, 988.0, 1175.0] } else { [1175.0, 988.0, 784.0] };
            for (i, f) in notes.into_iter().enumerate() {
                glint(&mut o, 0.07 * i as f32, f, 0.35);
            }
            let r = scrape(rng, 0.2, 2400.0, 3200.0, (0.3, 0.8));
            mix_at(&mut o, &r, 0.2, 0.0);
            (o, 0.45)
        }
        BadOmenAdded | RaidOmenAdded => {
            // A low, ominous swell (the raid's darker).
            let raid = cue == RaidOmenAdded;
            let mut o = vec![0.0; samples(1.6)];
            for (f, a) in [(110.0, 1.0), (164.8, 0.5), (233.1, 0.35)] {
                let f = if raid { f * 0.84 } else { f };
                ring(&mut o, 0.0, f, a, 0.6, 1.0);
            }
            let w = warp(rng, 1.2, 300.0, 900.0, if raid { 0.0 } else { 600.0 });
            mix_at(&mut o, &w, 0.3, 0.1);
            (o, 0.55)
        }
        TrialOmenAdded => {
            // v1.10 Track 5 (original): a hollow, metallic omen: a low bell
            // tone beating against its neighbour, over a faint rising whirr.
            let mut o = vec![0.0; samples(1.5)];
            for (f, a) in [(146.8, 1.0), (149.6, 0.6), (220.0, 0.3), (311.1, 0.2)] {
                ring(&mut o, 0.0, f, a, 0.5, 0.995);
            }
            let w = warp(rng, 1.1, 500.0, 1300.0, 400.0);
            mix_at(&mut o, &w, 0.25, 0.15);
            (o, 0.55)
        }
        // Softer and rounder than the air bar's.
        BubbleColumnBubblePop => {
            let mut o = blip(rng, 0.09, 480.0, 980.0, 0.0);
            let n = noise(rng, samples(0.04), |t| dsp::ad(t, 0.001, 0.012));
            mix_at(&mut o, &n, 0.2, 0.0);
            Biquad::lowpass(2600.0, 0.7).run(&mut o);
            (o, 0.3)
        }
        HudBubblePop => {
            let mut o = blip(rng, 0.07, 700.0, 1400.0, 0.0);
            let n = noise(rng, samples(0.03), |t| dsp::ad(t, 0.001, 0.008));
            mix_at(&mut o, &n, 0.3, 0.0);
            (o, 0.4)
        }
        SmallSulfurCubeHurt | SmallSulfurCubeDeath => {
            let call = if cue == SmallSulfurCubeHurt { Call::Hurt } else { Call::Death };
            let mut o = voice(rng, "sulfur_cube", call, 1.35);
            Biquad::highpass(300.0, 0.7).run(&mut o);
            (o, 0.5)
        }
        SmallSulfurCubeJump => {
            let mut o = blip(rng, 0.12, 300.0, 520.0, 0.3);
            let sq = noise(rng, samples(0.1), |t| dsp::ad(t, 0.005, 0.03));
            mix_at(&mut o, &sq, 0.3, 0.0);
            (o, 0.45)
        }
        PiglinJealous => {
            let mut o = voice(rng, "piglin", Call::Ambient, 0.95);
            let g = voice(rng, "piglin", Call::Hurt, 1.1);
            mix_at(&mut o, &g, 0.4, 0.1);
            (o, 0.55)
        }
        BabyHorseBreathe => {
            let mut o = noise(rng, samples(0.5), |t| dsp::ad(t, 0.08, 0.15));
            Biquad::bandpass(1400.0, 1.0).run(&mut o);
            (o, 0.4)
        }
        DecoratedPotInsertFail => {
            let mut o = knock(rng, 0.15, 330.0, 2400.0, 0.25);
            let k = knock(rng, 0.1, 290.0, 2000.0, 0.2);
            mix_at(&mut o, &k, 0.6, 0.09);
            (o, 0.5)
        }
        ShelfMushroomBounce => {
            let mut o = blip(rng, 0.2, 220.0, 380.0, 0.3);
            let k = knock(rng, 0.15, 150.0, 900.0, 0.3);
            mix_at(&mut o, &k, 0.7, 0.0);
            (o, 0.5)
        }
        TrialSpawnerAboutToSpawnItem => {
            let mut o = warp(rng, 1.0, 500.0, 1600.0, 1200.0);
            let mut hum = vec![0.0; o.len()];
            ring(&mut hum, 0.0, 180.0, 0.6, 0.5, 1.6);
            mix_into(&mut o, &hum, 0.5, 0);
            (o, 0.5)
        }
        ArmorUnequipNautilus => {
            let mut o = knock(rng, 0.06, 2800.0, 6000.0, 0.1);
            let shell = knock(rng, 0.2, 520.0, 3000.0, 0.3);
            mix_at(&mut o, &shell, 0.7, 0.08);
            ring(&mut o, 0.08, 1240.0, 0.3, 0.15, 1.0);
            (o, 0.5)
        }
        GuardianAttack => {
            // R18: the beam's whine as a seamless loop
            // (`GuardianAttackSoundInstance` loops it): whole cycles of its
            // tones in the loop, and a crossfaded buzz.
            let (pre, looped, xfade) = (0.1, 1.0, 0.2);
            let n = samples(looped);
            let mut buzz = noise(rng, samples(pre + looped + xfade), |_| 1.0);
            Biquad::bandpass(1200.0, 4.0).run(&mut buzz);
            let mut o = dsp::finish_loop(buzz, samples(pre), n, samples(xfade), 0.3);
            for (i, s) in o.iter_mut().enumerate() {
                let t = i as f32 / dsp::RATE;
                for (f, a) in [(620.0, 0.6), (930.0, 0.35), (1240.0, 0.2)] {
                    *s += a * (std::f32::consts::TAU * f * t).sin();
                }
            }
            return Some(dsp::finish_loop(o, 0, n, 0, 0.4));
        }
        IllusionerMirrorMove => {
            let mut o = warp(rng, 0.6, 2600.0, 1100.0, 1800.0);
            let w = swish(rng, 0.4, 1800.0, 1.2);
            mix_at(&mut o, &w, 0.5, 0.05);
            (o, 0.5)
        }
        ChestLocked => {
            // A latch rattling against its catch: two dry clacks.
            let mut o = knock(rng, 0.08, 520.0, 3600.0, 0.15);
            let k = knock(rng, 0.07, 610.0, 4200.0, 0.12);
            mix_at(&mut o, &k, 0.8, 0.07);
            ring(&mut o, 0.0, 1900.0, 0.2, 0.03, 1.0);
            (o, 0.5)
        }
        WeatherEndFlash => {
            // A distant, hollow boom rolling away.
            let mut o = noise(rng, samples(2.4), |t| dsp::ad(t, 0.08, 0.7));
            Biquad::lowpass(420.0, 0.7).run(&mut o);
            ring(&mut o, 0.05, 55.0, 0.7, 0.9, 0.8);
            let w = warp(rng, 1.6, 900.0, 300.0, 0.0);
            mix_at(&mut o, &w, 0.25, 0.1);
            (o, 0.55)
        }
        CrossbowHit => {
            // v1.1 Track 3: a bolt's hit: the arrow's knock, tighter and
            // brighter, with a short metallic tick.
            let mut o = knock(rng, 0.12, 320.0, 2800.0, 0.15);
            add_mode(&mut o, 0, Mode { freq: 170.0, amp: 0.5, tau: 0.03, glide: 0.9, glide_tau: 0.02 });
            glint(&mut o, 0.004, 3400.0, 0.12);
            (o, 0.5)
        }
        // v1.1 Track 4: the killer bunny's bite, a fox vanishing on chorus
        // fruit, and shears nipping a plant's tip.
        RabbitAttack => {
            let mut o = voice(rng, "rabbit", Call::Hurt, 0.8);
            let snap = knock(rng, 0.05, 1900.0, 4200.0, 0.06);
            mix_at(&mut o, &snap, 0.9, 0.02);
            let snap2 = knock(rng, 0.05, 1700.0, 3800.0, 0.06);
            mix_at(&mut o, &snap2, 0.7, 0.13);
            (o, 0.55)
        }
        FoxTeleport => {
            let mut o = warp(rng, 0.7, 2200.0, 700.0, 1400.0);
            let v = voice(rng, "fox", Call::Ambient, 1.3);
            mix_at(&mut o, &v, 0.25, 0.0);
            (o, 0.5)
        }
        SnowGolemShoot => {
            // A snowball packed and flung: a crunch and a swish.
            let mut o = scrape(rng, 0.12, 900.0, 2200.0, (3.0, 6.0));
            let w = swish(rng, 0.25, 1400.0, 1.0);
            mix_at(&mut o, &w, 0.8, 0.06);
            (o, 0.45)
        }
        // v1.9 Track 3 (original): a hard, glassy ball flung (a swish with
        // a cold glint), shattering on its mark (a bright crack and tinkling
        // shards), and the frost of Freezing taking hold (a descending
        // shimmer over a crackle).
        IceBallThrow => {
            let mut o = swish(rng, 0.24, 1250.0, 1.1);
            glint(&mut o, 0.03, 2600.0, 0.12);
            (o, 0.5)
        }
        IceBallBreak => {
            let mut o = knock(rng, 0.08, 1800.0, 5200.0, 0.12);
            let mut shards = crackle(rng, samples(0.3), (0.3, 0.7), |t| 5200.0 * dsp::ad(t, 0.002, 0.08));
            Biquad::highpass(3000.0, 0.7).run(&mut shards);
            mix_into(&mut o, &shards, 0.6, 0);
            for (i, f) in [3100.0, 3900.0, 4700.0].into_iter().enumerate() {
                glint(&mut o, 0.03 + 0.04 * i as f32, f, 0.08);
            }
            (o, 0.5)
        }
        FreezingAdded => {
            let mut o = vec![0.0; samples(1.1)];
            for (i, f) in [1760.0, 1480.0, 1245.0, 1047.0].into_iter().enumerate() {
                ring(&mut o, 0.09 * i as f32, f, 0.4, 0.25, 0.97);
            }
            let frost = scrape(rng, 0.9, 5200.0, 2600.0, (0.4, 0.9));
            mix_at(&mut o, &frost, 0.25, 0.05);
            (o, 0.45)
        }
        FrostbiteThrow => {
            // v1.9 Track 4: an ice ball flung: a brittle crack, a grunt and
            // a high swish.
            let mut o = knock(rng, 0.04, 2600.0, 7000.0, 0.06);
            let v = voice(rng, "frostbite", Call::Ambient, 0.9);
            mix_at(&mut o, &v, 0.3, 0.0);
            let w = swish(rng, 0.22, 1800.0, 1.0);
            mix_at(&mut o, &w, 0.7, 0.05);
            (o, 0.5)
        }
        GrowingPlantCrop => {
            let mut o = knock(rng, 0.05, 3000.0, 6500.0, 0.08);
            let leaf = scrape(rng, 0.18, 700.0, 1500.0, (2.0, 4.0));
            mix_at(&mut o, &leaf, 0.45, 0.03);
            (o, 0.45)
        }
        // v1.9 Track 2: a fallen icicle shattering: a bright crack, a
        // spray of glassy shards and their chimes settling.
        IcicleLand => {
            let mut o = knock(rng, 0.09, 1400.0, 5200.0, 0.1);
            let shards = crackle(rng, samples(0.4), (3.0, 7.0), |t| 5200.0 * dsp::ad(t, 0.002, 0.12));
            mix_at(&mut o, &shards, 0.7, 0.01);
            for (at, f) in [(0.02, 2900.0), (0.07, 3700.0), (0.13, 2500.0), (0.2, 4300.0)] {
                glint(&mut o, at, f * rng.range(0.95, 1.05), 0.18);
            }
            (o, 0.55)
        }
        // A stalactite breaking on the floor: a heavy crack, a spray of
        // stone chips and the bigger pieces rattling to rest. A sulfur spike
        // is lighter and drier.
        PointedDripstoneLand | SulfurSpikeLand => {
            let up = if cue == SulfurSpikeLand { 1.35 } else { 1.0 };
            let mut o = knock(rng, 0.12, 260.0 * up, 2400.0 * up, 0.14 / up);
            let chips = crackle(rng, samples(0.45), (2.0, 5.0), |t| 2600.0 * dsp::ad(t, 0.002, 0.13 / up));
            mix_at(&mut o, &chips, 0.7, 0.012);
            for (at, f) in [(0.06, 620.0), (0.13, 480.0), (0.21, 720.0)] {
                let piece = knock(rng, 0.05, f * up, f * up * 4.0, 0.07);
                mix_at(&mut o, &piece, 0.35, at);
            }
            (o, 0.6)
        }
        // Brittle ice giving under a foot: a dry snap with a short,
        // splintering tail and a low groan of the sheet.
        BrittleIceCrack => {
            let mut o = knock(rng, 0.06, 900.0, 4200.0, 0.08);
            let split = crackle(rng, samples(0.3), (2.0, 5.0), |t| 3600.0 * dsp::ad(t, 0.004, 0.09));
            mix_at(&mut o, &split, 0.6, 0.015);
            ring(&mut o, 0.0, 180.0, 0.35, 0.12, 0.85);
            (o, 0.5)
        }
        // A frozen lake singing: a low twang that bends down, with a
        // springy ring and a faint, far-off echo.
        IceAmbient => {
            let mut o = vec![0.0; samples(2.2)];
            ring(&mut o, 0.0, 420.0, 0.8, 0.6, 0.55);
            ring(&mut o, 0.0, 1270.0, 0.35, 0.3, 0.6);
            ring(&mut o, 0.45, 300.0, 0.3, 0.7, 0.6);
            let tick = knock(rng, 0.05, 700.0, 3000.0, 0.1);
            mix_at(&mut o, &tick, 0.4, 0.0);
            (o, 0.45)
        }
        // An ice crystal humming: a soft cluster of high, slightly
        // detuned chimes.
        IceCrystalAmbient => {
            let mut o = vec![0.0; samples(1.6)];
            for (at, f, a) in [(0.0, 1568.0, 0.5), (0.08, 2093.0, 0.35), (0.19, 2637.0, 0.3), (0.33, 3136.0, 0.2)] {
                ring(&mut o, at, f * rng.range(0.99, 1.01), a, 0.5, 1.0);
            }
            (o, 0.35)
        }
        _ => return None,
    };
    Some(dsp::finish(pad(out), peak))
}

/// The volume Java plays `cue` at where it is above 1, which carries it
/// farther ([`super::sounds::Sound::java_loudness`]), for these events.
pub fn loudness(cue: Cue) -> Option<f32> {
    (cue.index() >= Cue::StoneButtonClickOn.index() && cue.volume() > 1.0).then(|| cue.volume())
}
