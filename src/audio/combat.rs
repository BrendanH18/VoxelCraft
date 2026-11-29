//! v1.0 second gap round R3: original procedural stand-ins for the combat
//! sound events of `voxelcraft::combat_cues` (`entity.player.attack.*`,
//! `item.shield.*`, `item.armor.equip_*`, `entity.horse.armor`). Nothing is
//! sampled: swings are band-passed noise sweeps, blows damped modes over
//! filtered noise, armor the rattle and ring of its material.

use super::dsp::{self, Biquad, Mode, Rng, add_mode, mix_into, noise, samples};
use voxelcraft::combat_cues::Cue;

/// A swept band of noise: a swing's whoosh from `f0` to `f1`.
fn whoosh(out: &mut [f32], rng: &mut Rng, at: f32, len: f32, f0: f32, f1: f32, gain: f32) {
    let n = samples(len);
    let raw = noise(rng, n, |t| dsp::ad(t, len * 0.25, len * 0.35));
    let mut swept = vec![0.0; n];
    let steps = 16;
    for k in 0..steps {
        let (a, b) = (k * n / steps, ((k + 1) * n / steps).min(n));
        let fc = f0 + (f1 - f0) * k as f32 / steps as f32;
        let mut part = raw[a..b].to_vec();
        Biquad::bandpass(fc, 1.2).run(&mut part);
        swept[a..b].copy_from_slice(&part);
    }
    mix_into(out, &swept, gain, samples(at));
}

/// A blow landing: a low thump under a short burst of muffled noise.
fn blow(out: &mut [f32], rng: &mut Rng, at: f32, freq: f32, tau: f32, body: f32, bright: f32) {
    add_mode(out, samples(at), Mode { freq: freq * rng.range(0.95, 1.05), amp: 0.9, tau, glide: 0.7, glide_tau: tau });
    let mut smack = noise(rng, samples(0.12), |t| dsp::ad(t, 0.002, 0.025));
    Biquad::lowpass(bright, 0.8).run(&mut smack);
    mix_into(out, &smack, body, samples(at));
}

/// A struck plate: a few inharmonic partials over a tick of noise.
fn ring(out: &mut [f32], rng: &mut Rng, at: f32, freq: f32, tau: f32, gain: f32) {
    let f = freq * rng.range(0.97, 1.03);
    for (ratio, amp) in [(1.0, 0.5), (2.32, 0.3), (4.25, 0.18), (6.1, 0.1)] {
        add_mode(out, samples(at), Mode { freq: f * ratio, amp: amp * gain, tau, glide: 1.0, glide_tau: 1.0 });
    }
}

/// A rattle of small pieces: `count` bright ticks spread over `len` seconds.
fn rattle(out: &mut [f32], rng: &mut Rng, count: usize, len: f32, freq: f32, gain: f32) {
    for _ in 0..count {
        let at = rng.range(0.0, len);
        let f = freq * rng.range(0.8, 1.25);
        ring(out, rng, at, f, 0.03, gain);
    }
}

/// A soft rustle of cloth or hide.
fn rustle(out: &mut [f32], rng: &mut Rng, len: f32, centre: f32, gain: f32) {
    let mut cloth = noise(rng, samples(len), |t| dsp::ad(t, len * 0.2, len * 0.3) * (1.0 + 0.6 * (t * 40.0).sin()));
    Biquad::bandpass(centre, 0.7).run(&mut cloth);
    mix_into(out, &cloth, gain, 0);
}

pub(super) fn render(cue: Cue, rng: &mut Rng) -> Vec<f32> {
    match cue {
        Cue::AttackWeak => {
            // A light, half-hearted swing that barely connects.
            let mut out = vec![0.0; samples(0.3)];
            whoosh(&mut out, rng, 0.0, 0.16, 900.0, 600.0, 0.35);
            blow(&mut out, rng, 0.1, 220.0, 0.03, 0.4, 1500.0);
            dsp::finish(out, 0.4)
        }
        Cue::AttackStrong => {
            // A full swing and a solid hit.
            let mut out = vec![0.0; samples(0.4)];
            whoosh(&mut out, rng, 0.0, 0.18, 1300.0, 500.0, 0.55);
            blow(&mut out, rng, 0.12, 120.0, 0.07, 0.8, 1800.0);
            dsp::finish(out, 0.6)
        }
        Cue::AttackCrit => {
            // A heavier hit with a sharp crack on top.
            let mut out = vec![0.0; samples(0.45)];
            whoosh(&mut out, rng, 0.0, 0.16, 1600.0, 600.0, 0.5);
            blow(&mut out, rng, 0.11, 100.0, 0.09, 0.9, 2600.0);
            let mut crack = noise(rng, samples(0.05), |t| dsp::ad(t, 0.001, 0.012));
            Biquad::highpass(2500.0, 0.8).run(&mut crack);
            mix_into(&mut out, &crack, 0.8, samples(0.11));
            dsp::finish(out, 0.65)
        }
        Cue::AttackKnockback => {
            // A shove: a low, pushing whump.
            let mut out = vec![0.0; samples(0.45)];
            whoosh(&mut out, rng, 0.0, 0.25, 500.0, 250.0, 0.6);
            add_mode(&mut out, samples(0.12), Mode { freq: 70.0, amp: 0.8, tau: 0.1, glide: 0.6, glide_tau: 0.08 });
            dsp::finish(out, 0.6)
        }
        Cue::AttackSweep => {
            // A wide, airy arc of the blade.
            let mut out = vec![0.0; samples(0.5)];
            whoosh(&mut out, rng, 0.0, 0.4, 600.0, 3200.0, 0.7);
            dsp::finish(out, 0.5)
        }
        Cue::AttackNoDamage => {
            // A swing glancing off: a dull tap and nothing behind it.
            let mut out = vec![0.0; samples(0.25)];
            whoosh(&mut out, rng, 0.0, 0.12, 800.0, 700.0, 0.25);
            blow(&mut out, rng, 0.08, 330.0, 0.02, 0.25, 900.0);
            dsp::finish(out, 0.3)
        }
        Cue::ShieldBlock => {
            // A blow taken on planks bound with iron: a woody knock and a ring.
            let mut out = vec![0.0; samples(0.5)];
            blow(&mut out, rng, 0.0, 180.0, 0.06, 0.9, 1400.0);
            ring(&mut out, rng, 0.0, 640.0, 0.12, 0.5);
            dsp::finish(out, 0.65)
        }
        Cue::ShieldBreak => {
            // Splintering wood and a loose iron rim.
            let mut out = vec![0.0; samples(0.7)];
            let mut splinter = noise(rng, samples(0.4), |t| dsp::ad(t, 0.003, 0.09) * (1.0 + (t * 90.0).sin()));
            Biquad::bandpass(1100.0, 0.8).run(&mut splinter);
            mix_into(&mut out, &splinter, 0.9, 0);
            blow(&mut out, rng, 0.0, 150.0, 0.05, 0.6, 1200.0);
            ring(&mut out, rng, 0.05, 520.0, 0.2, 0.4);
            dsp::finish(out, 0.7)
        }
        Cue::EquipGeneric => {
            let mut out = vec![0.0; samples(0.35)];
            rustle(&mut out, rng, 0.25, 1200.0, 0.5);
            blow(&mut out, rng, 0.15, 260.0, 0.03, 0.3, 1000.0);
            dsp::finish(out, 0.45)
        }
        Cue::EquipLeather => {
            let mut out = vec![0.0; samples(0.45)];
            rustle(&mut out, rng, 0.35, 700.0, 0.7);
            dsp::finish(out, 0.45)
        }
        Cue::EquipChain => {
            let mut out = vec![0.0; samples(0.55)];
            rattle(&mut out, rng, 14, 0.35, 2600.0, 0.25);
            dsp::finish(out, 0.45)
        }
        Cue::EquipIron => {
            let mut out = vec![0.0; samples(0.6)];
            ring(&mut out, rng, 0.0, 820.0, 0.12, 0.7);
            ring(&mut out, rng, 0.12, 760.0, 0.1, 0.5);
            dsp::finish(out, 0.5)
        }
        Cue::EquipGold => {
            let mut out = vec![0.0; samples(0.6)];
            ring(&mut out, rng, 0.0, 1500.0, 0.14, 0.6);
            ring(&mut out, rng, 0.1, 1680.0, 0.12, 0.45);
            dsp::finish(out, 0.45)
        }
        Cue::EquipDiamond => {
            let mut out = vec![0.0; samples(0.7)];
            ring(&mut out, rng, 0.0, 1100.0, 0.2, 0.7);
            ring(&mut out, rng, 0.1, 1320.0, 0.18, 0.5);
            dsp::finish(out, 0.5)
        }
        Cue::EquipNetherite => {
            let mut out = vec![0.0; samples(0.7)];
            blow(&mut out, rng, 0.0, 110.0, 0.08, 0.5, 900.0);
            ring(&mut out, rng, 0.0, 520.0, 0.16, 0.6);
            ring(&mut out, rng, 0.13, 480.0, 0.14, 0.45);
            dsp::finish(out, 0.55)
        }
        Cue::EquipCopper => {
            let mut out = vec![0.0; samples(0.55)];
            blow(&mut out, rng, 0.0, 170.0, 0.05, 0.4, 1100.0);
            ring(&mut out, rng, 0.0, 640.0, 0.08, 0.55);
            dsp::finish(out, 0.5)
        }
        Cue::EquipTurtle => {
            // A hollow shell settling: a low, woody thunk.
            let mut out = vec![0.0; samples(0.4)];
            blow(&mut out, rng, 0.0, 140.0, 0.09, 0.6, 700.0);
            add_mode(&mut out, 0, Mode { freq: 380.0, amp: 0.3, tau: 0.05, glide: 1.0, glide_tau: 1.0 });
            dsp::finish(out, 0.5)
        }
        Cue::EquipWolf => {
            // Scutes clicking into place and a strap pulled tight.
            let mut out = vec![0.0; samples(0.5)];
            rattle(&mut out, rng, 5, 0.2, 1800.0, 0.3);
            rustle(&mut out, rng, 0.3, 900.0, 0.4);
            dsp::finish(out, 0.45)
        }
        Cue::EquipNautilus => {
            let mut out = vec![0.0; samples(0.55)];
            blow(&mut out, rng, 0.0, 200.0, 0.06, 0.4, 900.0);
            ring(&mut out, rng, 0.05, 900.0, 0.15, 0.45);
            dsp::finish(out, 0.5)
        }
        Cue::HorseArmor => {
            let mut out = vec![0.0; samples(0.7)];
            ring(&mut out, rng, 0.0, 700.0, 0.15, 0.6);
            rattle(&mut out, rng, 6, 0.3, 2000.0, 0.2);
            dsp::finish(out, 0.5)
        }
    }
}
