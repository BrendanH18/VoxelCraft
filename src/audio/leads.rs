//! v1.0 second gap round R11: original procedural stand-ins for Java 26.3's
//! lead sounds (`item.lead.tied`, `item.lead.untied`, `item.lead.break`)
//! and the shears snipping leads off (`item.shears.snip`). Nothing is
//! sampled: a rope's creak is band-passed noise with a woody knock, its
//! snap a sharp crack, and the shears two short bright clicks of metal.

use super::dsp::{self, Biquad, Mode, Rng, add_mode, mix_into, noise, samples};
use crate::entity::leash::Cue;

/// A taut rope creaking: a short band of noise swept in pitch.
fn creak(out: &mut [f32], rng: &mut Rng, at: f32, secs: f32, centre: f32, gain: f32) {
    let mut band = noise(rng, samples(secs), |t| dsp::ad(t, 0.015, secs * 0.35) * gain);
    Biquad::bandpass(centre, 6.0).run(&mut band);
    mix_into(out, &band, 1.0, samples(at));
}

/// A woody knock: a low damped mode.
fn knock(out: &mut [f32], at: f32, freq: f32, gain: f32) {
    add_mode(out, samples(at), Mode { freq, amp: gain, tau: 0.03, glide: 0.85, glide_tau: 0.02 });
}

/// The lead tied: a pull of the rope and a knock as the knot tightens.
fn tied(rng: &mut Rng) -> Vec<f32> {
    let mut out = vec![0.0; samples(0.4)];
    creak(&mut out, rng, 0.0, 0.18, 900.0, 0.8);
    creak(&mut out, rng, 0.09, 0.14, 1300.0, 0.5);
    knock(&mut out, 0.2, 240.0, 0.7);
    dsp::finish(out, 0.5)
}

/// The lead untied: a looser, falling creak.
fn untied(rng: &mut Rng) -> Vec<f32> {
    let mut out = vec![0.0; samples(0.35)];
    creak(&mut out, rng, 0.0, 0.16, 1200.0, 0.7);
    creak(&mut out, rng, 0.08, 0.2, 750.0, 0.5);
    knock(&mut out, 0.04, 300.0, 0.3);
    dsp::finish(out, 0.45)
}

/// The lead breaking: a sharp crack and the whip of the loose end.
fn snap(rng: &mut Rng) -> Vec<f32> {
    let mut out = vec![0.0; samples(0.5)];
    let mut crack = noise(rng, samples(0.05), |t| (-(t / 0.008)).exp());
    Biquad::highpass(1800.0, 0.7).run(&mut crack);
    // v1.0 second gap round R16: 3 ms in, so the crack never clicks at the
    // buffer's start whatever the seed (the sound keys moved).
    mix_into(&mut out, &crack, 1.0, samples(0.003));
    let mut whip = noise(rng, samples(0.3), |t| dsp::ad(t, 0.02, 0.07) * 0.6);
    Biquad::bandpass(2400.0, 2.0).run(&mut whip);
    mix_into(&mut out, &whip, 1.0, samples(0.03));
    knock(&mut out, 0.0, 180.0, 0.5);
    dsp::finish(out, 0.6)
}

/// Shears closing twice on the rope: bright metal clicks over a cut.
fn snip(rng: &mut Rng) -> Vec<f32> {
    let mut out = vec![0.0; samples(0.3)];
    for (at, f) in [(0.0, 3400.0), (0.07, 3900.0)] {
        add_mode(&mut out, samples(at), Mode { freq: f, amp: 0.6, tau: 0.012, glide: 1.0, glide_tau: 0.01 });
        let mut cut = noise(rng, samples(0.03), |t| (-(t / 0.006)).exp() * 0.7);
        Biquad::highpass(3000.0, 0.7).run(&mut cut);
        mix_into(&mut out, &cut, 1.0, samples(at));
    }
    dsp::finish(out, 0.5)
}

pub(super) fn render(cue: Cue, rng: &mut Rng) -> Vec<f32> {
    match cue {
        Cue::Tied => tied(rng),
        Cue::Untied => untied(rng),
        Cue::Break => snap(rng),
        Cue::ShearsSnip => snip(rng),
    }
}
