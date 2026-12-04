//! v1.0 second gap round R15: original procedural stand-ins for the
//! environment, workstation and lectern sound events
//! ([`voxelcraft::env_cues::Cue`]). None copies Mojang's recordings: each is
//! built from the synthesizer's bubbles, noise bands and struck modes.

use super::dsp::{self, Biquad, Mode, Rng, add_mode, mix_into, noise, samples};
use voxelcraft::env_cues::Cue;

/// A struck metal block: inharmonic partials over a click of noise.
fn strike(out: &mut [f32], rng: &mut Rng, at: f32, freq: f32, tau: f32, gain: f32) {
    let f = freq * rng.range(0.97, 1.03);
    for (ratio, amp) in [(1.0, 0.55), (2.76, 0.3), (5.4, 0.16), (8.9, 0.08)] {
        add_mode(out, samples(at), Mode { freq: f * ratio, amp: amp * gain, tau, glide: 1.0, glide_tau: 1.0 });
    }
    let mut click = noise(rng, samples(0.03), |t| dsp::ad(t, 0.0005, 0.006));
    Biquad::highpass(2000.0, 0.7).run(&mut click);
    mix_into(out, &click, gain * 0.6, samples(at));
}

/// A run of rising (or, for a whirlpool, sinking) bubbles.
fn bubbles(out: &mut [f32], rng: &mut Rng, count: usize, len: f32, lo: f32, hi: f32, gain: f32) {
    for _ in 0..count {
        let t = rng.range(0.0, len);
        let f = rng.range(lo, hi);
        super::sounds::bubble(out, t, f, rng.range(0.4, 1.0) * gain);
    }
}

/// A band of noise that swells and fades.
fn swell(out: &mut [f32], rng: &mut Rng, len: f32, centre: f32, q: f32, gain: f32) {
    let mut band = noise(rng, samples(len), |t| dsp::ad(t, len * 0.3, len * 0.25));
    Biquad::bandpass(centre, q).run(&mut band);
    mix_into(out, &band, gain, 0);
}

/// A sheet of paper: a soft, bright flick.
fn flick(out: &mut [f32], rng: &mut Rng, at: f32, len: f32, gain: f32) {
    let mut paper = noise(rng, samples(len), |t| dsp::ad(t, len * 0.15, len * 0.25) * (1.0 + 0.5 * (t * 70.0).sin()));
    Biquad::bandpass(3200.0, 0.6).run(&mut paper);
    mix_into(out, &paper, gain, samples(at));
}

/// A grinding rasp of stone on stone or metal.
fn rasp(out: &mut [f32], rng: &mut Rng, len: f32, centre: f32, gain: f32) {
    let mut grit = dsp::crackle(rng, samples(len), (0.3, 1.2), |t| 900.0 * dsp::ad(t, len * 0.1, len * 0.5));
    Biquad::bandpass(centre, 0.9).run(&mut grit);
    mix_into(out, &grit, gain, 0);
}

pub(super) fn render(cue: Cue, rng: &mut Rng) -> Vec<f32> {
    match cue {
        Cue::BubbleUpwardsAmbient => {
            let mut out = vec![0.0; samples(1.6)];
            bubbles(&mut out, rng, 40, 1.3, 500.0, 1500.0, 0.12);
            swell(&mut out, rng, 1.4, 500.0, 0.8, 0.15);
            dsp::finish(out, 0.4)
        }
        Cue::BubbleUpwardsInside => {
            let mut out = vec![0.0; samples(1.2)];
            bubbles(&mut out, rng, 60, 0.9, 400.0, 1800.0, 0.16);
            swell(&mut out, rng, 1.0, 700.0, 0.7, 0.25);
            dsp::finish(out, 0.55)
        }
        Cue::WhirlpoolAmbient => {
            let mut out = vec![0.0; samples(1.8)];
            swell(&mut out, rng, 1.6, 260.0, 1.2, 0.5);
            bubbles(&mut out, rng, 18, 1.4, 250.0, 700.0, 0.12);
            dsp::finish(out, 0.4)
        }
        Cue::WhirlpoolInside => {
            let mut out = vec![0.0; samples(1.4)];
            swell(&mut out, rng, 1.2, 200.0, 1.0, 0.7);
            bubbles(&mut out, rng, 30, 1.0, 200.0, 650.0, 0.15);
            dsp::finish(out, 0.55)
        }
        Cue::AnvilUse => {
            // A hammer on the anvil's face, twice.
            let mut out = vec![0.0; samples(0.9)];
            strike(&mut out, rng, 0.0, 980.0, 0.25, 0.8);
            strike(&mut out, rng, 0.22, 1010.0, 0.2, 0.55);
            dsp::finish(out, 0.6)
        }
        Cue::AnvilLand => {
            // A heavy iron block dropped on stone.
            let mut out = vec![0.0; samples(1.0)];
            add_mode(&mut out, 0, Mode { freq: 70.0, amp: 1.0, tau: 0.12, glide: 0.8, glide_tau: 0.08 });
            strike(&mut out, rng, 0.0, 620.0, 0.35, 0.7);
            dsp::finish(out, 0.7)
        }
        Cue::AnvilDestroy => {
            // Iron cracking apart and falling in pieces.
            let mut out = vec![0.0; samples(1.1)];
            strike(&mut out, rng, 0.0, 540.0, 0.3, 0.8);
            for i in 0..6 {
                let at = 0.08 + i as f32 * 0.09 + rng.range(0.0, 0.04);
                let f = rng.range(900.0, 1700.0);
                strike(&mut out, rng, at, f, 0.08, 0.3);
            }
            dsp::finish(out, 0.65)
        }
        Cue::EnchantmentTableUse => {
            // A shimmer of soft bells rising over a breath of air.
            let mut out = vec![0.0; samples(1.6)];
            swell(&mut out, rng, 1.4, 1800.0, 0.6, 0.2);
            for (i, f) in [880.0, 1108.7, 1318.5, 1760.0].into_iter().enumerate() {
                let at = 0.05 + i as f32 * 0.12;
                add_mode(&mut out, samples(at), Mode { freq: f, amp: 0.25, tau: 0.5, glide: 1.0, glide_tau: 1.0 });
            }
            dsp::finish(out, 0.5)
        }
        Cue::GrindstoneUse => {
            let mut out = vec![0.0; samples(0.9)];
            rasp(&mut out, rng, 0.8, 1300.0, 0.8);
            add_mode(&mut out, 0, Mode { freq: 95.0, amp: 0.3, tau: 0.4, glide: 1.0, glide_tau: 1.0 });
            dsp::finish(out, 0.55)
        }
        Cue::SmithingTableUse => {
            // A hammer on a small iron fitting, then wood under it.
            let mut out = vec![0.0; samples(0.7)];
            strike(&mut out, rng, 0.0, 1400.0, 0.12, 0.7);
            add_mode(&mut out, 0, Mode { freq: 180.0, amp: 0.6, tau: 0.06, glide: 0.8, glide_tau: 0.05 });
            dsp::finish(out, 0.55)
        }
        Cue::StonecutterSelectRecipe | Cue::LoomSelectPattern => {
            // A soft tick of the choice.
            let mut out = vec![0.0; samples(0.15)];
            let f = if cue == Cue::LoomSelectPattern { 1700.0 } else { 1200.0 };
            add_mode(&mut out, 0, Mode { freq: f, amp: 0.6, tau: 0.02, glide: 1.0, glide_tau: 1.0 });
            dsp::finish(out, 0.35)
        }
        Cue::StonecutterTakeResult => {
            // The saw's whine biting into stone.
            let mut out = vec![0.0; samples(0.7)];
            rasp(&mut out, rng, 0.55, 2600.0, 0.7);
            add_mode(&mut out, 0, Mode { freq: 1900.0, amp: 0.25, tau: 0.25, glide: 0.92, glide_tau: 0.2 });
            dsp::finish(out, 0.55)
        }
        Cue::LoomTakeResult => {
            // The shuttle clacking through the warp.
            let mut out = vec![0.0; samples(0.6)];
            for i in 0..3 {
                let at = i as f32 * 0.11;
                add_mode(&mut out, samples(at), Mode { freq: 420.0, amp: 0.5, tau: 0.03, glide: 0.9, glide_tau: 0.02 });
            }
            flick(&mut out, rng, 0.1, 0.3, 0.3);
            dsp::finish(out, 0.5)
        }
        Cue::CartographyTakeResult => {
            // A pen scratching across paper.
            let mut out = vec![0.0; samples(0.7)];
            let mut scratch = dsp::crackle(rng, samples(0.55), (0.2, 0.6), |t| 1400.0 * dsp::ad(t, 0.05, 0.3));
            Biquad::bandpass(4200.0, 1.0).run(&mut scratch);
            mix_into(&mut out, &scratch, 0.6, 0);
            flick(&mut out, rng, 0.45, 0.2, 0.3);
            dsp::finish(out, 0.45)
        }
        Cue::BookPut => {
            // A book set down on wood.
            let mut out = vec![0.0; samples(0.4)];
            add_mode(&mut out, 0, Mode { freq: 210.0, amp: 0.8, tau: 0.05, glide: 0.85, glide_tau: 0.04 });
            flick(&mut out, rng, 0.0, 0.15, 0.25);
            dsp::finish(out, 0.5)
        }
        Cue::BookPageTurn => {
            let mut out = vec![0.0; samples(0.45)];
            flick(&mut out, rng, 0.0, 0.35, 0.8);
            dsp::finish(out, 0.4)
        }
        Cue::RedstoneTorchBurnout => {
            // A short, high fizz of a flame snuffed out.
            let mut out = vec![0.0; samples(0.5)];
            let mut hiss = noise(rng, samples(0.45), |t| dsp::ad(t, 0.004, 0.12));
            Biquad::highpass(3000.0, 0.7).run(&mut hiss);
            mix_into(&mut out, &hiss, 0.8, 0);
            let mut sizzle = dsp::crackle(rng, samples(0.35), (0.3, 0.8), |t| 1800.0 * dsp::ad(t, 0.01, 0.15));
            Biquad::bandpass(5200.0, 1.2).run(&mut sizzle);
            mix_into(&mut out, &sizzle, 0.4, 0);
            dsp::finish(out, 0.45)
        }
        Cue::ToastIn | Cue::ToastOut => {
            // A breath of air, rising in and falling out.
            let mut out = vec![0.0; samples(0.4)];
            let (lo, hi) = if cue == Cue::ToastIn { (700.0, 1500.0) } else { (1500.0, 700.0) };
            for (i, f) in [lo, (lo + hi) / 2.0, hi].into_iter().enumerate() {
                let mut air = noise(rng, samples(0.2), |t| dsp::ad(t, 0.05, 0.05));
                Biquad::bandpass(f, 1.2).run(&mut air);
                mix_into(&mut out, &air, 0.6, samples(i as f32 * 0.05));
            }
            dsp::finish(out, 0.25)
        }
        Cue::ChallengeComplete => {
            // Bells climbing a major chord to a held one, over a low swell.
            let mut out = vec![0.0; samples(3.2)];
            for (i, f) in [392.0, 493.88, 587.33, 783.99].into_iter().enumerate() {
                for (f, at, tau) in [(f, i as f32 * 0.14, 0.35), (f, 0.75, 0.9)] {
                    for (ratio, amp) in [(1.0, 0.5), (2.0, 0.22), (3.01, 0.1), (4.2, 0.04)] {
                        let mode = Mode { freq: f * ratio, amp, tau: tau / ratio, glide: 1.0, glide_tau: 1.0 };
                        add_mode(&mut out, samples(at), mode);
                    }
                }
            }
            for freq in [98.0, 196.0] {
                add_mode(&mut out, samples(0.75), Mode { freq, amp: 0.45, tau: 0.8, glide: 1.0, glide_tau: 1.0 });
            }
            dsp::finish(out, 0.6)
        }
        Cue::LightningImpact => {
            // The bolt's crack where it lands, under the far thunder.
            let mut out = vec![0.0; samples(1.4)];
            let mut crack = noise(rng, samples(0.4), |t| dsp::ad(t, 0.001, 0.05));
            Biquad::highpass(1500.0, 0.7).run(&mut crack);
            mix_into(&mut out, &crack, 1.0, 0);
            let mut boom = noise(rng, samples(1.3), |t| dsp::ad(t, 0.01, 0.35));
            Biquad::lowpass(220.0, 0.8).run(&mut boom);
            mix_into(&mut out, &boom, 0.9, 0);
            dsp::finish(out, 0.8)
        }
    }
}
