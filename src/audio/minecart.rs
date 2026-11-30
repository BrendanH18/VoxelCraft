//! Original procedural stand-ins for v0.17 Track D1's minecart sounds: the
//! rolling rumble heard from a moving cart (`entity.minecart.riding`) and
//! the rider's inside sound (`entity.minecart.inside`, also underwater).
//! Nothing is sampled. R18: each is a seamless loop, played as Java's
//! `MinecartSoundInstance` and `RidingMinecartSoundInstance` play theirs
//! (`super::instances`).

use super::dsp::{self, Biquad, Rng, crackle, noise, samples};
use crate::entity::minecart::Cue;

/// Length of the loop in seconds.
pub const LOOP: f32 = 1.0;
/// Filter settling before the loop, and its crossfade.
const PRE: f32 = 0.1;
const XFADE: f32 = 0.25;

pub(super) fn render(cue: Cue, rng: &mut Rng) -> Vec<f32> {
    let len = samples(PRE + LOOP + XFADE);
    // Wheels on steel: a low rumble with a faint grinding band and sparse
    // clicks of rail joints.
    let mut rumble = noise(rng, len, |_| 1.0);
    Biquad::lowpass(if cue == Cue::InsideUnderwater { 160.0 } else { 260.0 }, 0.9).run(&mut rumble);
    Biquad::highpass(45.0, 0.7).run(&mut rumble);
    let mut out = rumble;
    if cue != Cue::InsideUnderwater {
        let mut grind = noise(rng, len, |_| 0.25);
        Biquad::bandpass(if cue == Cue::Rolling { 1400.0 } else { 900.0 }, 2.5).run(&mut grind);
        dsp::mix_into(&mut out, &grind, 1.0, 0);
        let mut clicks = crackle(rng, len, (2.0, 6.0), |_| 10.0);
        Biquad::bandpass(2200.0, 1.5).run(&mut clicks);
        dsp::mix_into(&mut out, &clicks, if cue == Cue::Rolling { 0.4 } else { 0.2 }, 0);
    }
    let peak = if cue == Cue::Rolling { 0.6 } else { 0.5 };
    dsp::finish_loop(out, samples(PRE), samples(LOOP), samples(XFADE), peak)
}
