//! v1.0 second gap round R16c: original procedural sounds for the Java
//! events R16b listed as never played (redstone parts, blocks, mobs'
//! actions, players and combat). Nothing is sampled: each is built from
//! the game's own voices ([`super::voices`]) made over, or from the small
//! generators R16 wrote ([`super::event_sounds`]) and a few of its own.

use super::dsp::{self, Biquad, Mode, Rng, add_mode, crackle, mix_into, noise, samples};
use super::event_sounds::{blip, bubbles, glint, knock, pour, scrape, swish, warp};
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
        _ => return None,
    };
    Some(dsp::finish(pad(out), peak))
}

/// The volume Java plays `cue` at where it is above 1, which carries it
/// farther ([`super::sounds::Sound::java_loudness`]), for these events.
pub fn loudness(cue: Cue) -> Option<f32> {
    (cue.index() >= Cue::StoneButtonClickOn.index() && cue.volume() > 1.0).then(|| cue.volume())
}

#[allow(dead_code)]
fn unused(rng: &mut Rng) {
    // Keeps the shared generators in reach for the events below.
    let mut v = pour(rng, 0.1, 500.0, 400.0, 1);
    bubbles(&mut v, rng, 0.05, 1, 400.0, 0.1);
    glint(&mut v, 0.0, 1000.0, 0.1);
    let _ = (warp(rng, 0.1, 400.0, 300.0, 0.0), resample(&v, 1.0));
    ring(&mut v, 0.0, 100.0, 0.1, 0.01, 1.0);
}
