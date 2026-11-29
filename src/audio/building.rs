//! v1.0 second gap round R4: the building blocks' own interaction sounds,
//! one per Java 26.3 sound event, where they played the nearest shared
//! material sound before: copper bulbs, doors and trapdoors, waxing and
//! scraping, signs refusing a waxed edit, dyes and inks, shelves and
//! chiseled bookshelves, candles, cushions, the straw bed and poplar
//! leaves. Nothing is sampled: each is a few damped modes and filtered
//! noise bursts, in the style of the other procedural block sounds.

use super::dsp::{self, Biquad, Mode, Rng, add_mode, crackle, mix_into, noise, samples};

/// A Java sound event of the building blocks (`SoundEvents`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Cue {
    CopperBulbTurnOn,
    CopperBulbTurnOff,
    CopperDoorOpen,
    CopperDoorClose,
    CopperTrapdoorOpen,
    CopperTrapdoorClose,
    AxeScrape,
    AxeWaxOff,
    HoneycombWaxOn,
    SignWaxedInteractFail,
    HangingSignWaxedInteractFail,
    DyeUse,
    InkSacUse,
    GlowInkSacUse,
    ShelfActivate,
    ShelfDeactivate,
    ShelfMultiSwap,
    ShelfPlaceItem,
    ShelfSingleSwap,
    ShelfTakeItem,
    BookshelfInsert,
    BookshelfInsertEnchanted,
    BookshelfPickup,
    BookshelfPickupEnchanted,
    CandleExtinguish,
    CakeAddCandle,
    FireExtinguish,
    CushionBreak,
    CushionGetUp,
    CushionPlace,
    CushionSit,
    StrawBedBreakLeave,
    PoplarLeavesAmbient,
}

impl Cue {
    pub const ALL: [Cue; 33] = [
        Cue::CopperBulbTurnOn,
        Cue::CopperBulbTurnOff,
        Cue::CopperDoorOpen,
        Cue::CopperDoorClose,
        Cue::CopperTrapdoorOpen,
        Cue::CopperTrapdoorClose,
        Cue::AxeScrape,
        Cue::AxeWaxOff,
        Cue::HoneycombWaxOn,
        Cue::SignWaxedInteractFail,
        Cue::HangingSignWaxedInteractFail,
        Cue::DyeUse,
        Cue::InkSacUse,
        Cue::GlowInkSacUse,
        Cue::ShelfActivate,
        Cue::ShelfDeactivate,
        Cue::ShelfMultiSwap,
        Cue::ShelfPlaceItem,
        Cue::ShelfSingleSwap,
        Cue::ShelfTakeItem,
        Cue::BookshelfInsert,
        Cue::BookshelfInsertEnchanted,
        Cue::BookshelfPickup,
        Cue::BookshelfPickupEnchanted,
        Cue::CandleExtinguish,
        Cue::CakeAddCandle,
        Cue::FireExtinguish,
        Cue::CushionBreak,
        Cue::CushionGetUp,
        Cue::CushionPlace,
        Cue::CushionSit,
        Cue::StrawBedBreakLeave,
        Cue::PoplarLeavesAmbient,
    ];

    /// The Java sound event.
    pub fn event(self) -> &'static str {
        match self {
            Cue::CopperBulbTurnOn => "block.copper_bulb.turn_on",
            Cue::CopperBulbTurnOff => "block.copper_bulb.turn_off",
            Cue::CopperDoorOpen => "block.copper_door.open",
            Cue::CopperDoorClose => "block.copper_door.close",
            Cue::CopperTrapdoorOpen => "block.copper_trapdoor.open",
            Cue::CopperTrapdoorClose => "block.copper_trapdoor.close",
            Cue::AxeScrape => "item.axe.scrape",
            Cue::AxeWaxOff => "item.axe.wax_off",
            Cue::HoneycombWaxOn => "item.honeycomb.wax_on",
            Cue::SignWaxedInteractFail => "block.sign.waxed_interact_fail",
            Cue::HangingSignWaxedInteractFail => "block.hanging_sign.waxed_interact_fail",
            Cue::DyeUse => "item.dye.use",
            Cue::InkSacUse => "item.ink_sac.use",
            Cue::GlowInkSacUse => "item.glow_ink_sac.use",
            Cue::ShelfActivate => "block.shelf.activate",
            Cue::ShelfDeactivate => "block.shelf.deactivate",
            Cue::ShelfMultiSwap => "block.shelf.multi_swap",
            Cue::ShelfPlaceItem => "block.shelf.place_item",
            Cue::ShelfSingleSwap => "block.shelf.single_swap",
            Cue::ShelfTakeItem => "block.shelf.take_item",
            Cue::BookshelfInsert => "block.chiseled_bookshelf.insert",
            Cue::BookshelfInsertEnchanted => "block.chiseled_bookshelf.insert.enchanted",
            Cue::BookshelfPickup => "block.chiseled_bookshelf.pickup",
            Cue::BookshelfPickupEnchanted => "block.chiseled_bookshelf.pickup.enchanted",
            Cue::CandleExtinguish => "block.candle.extinguish",
            Cue::CakeAddCandle => "block.cake.add_candle",
            Cue::FireExtinguish => "block.fire.extinguish",
            Cue::CushionBreak => "entity.cushion.break",
            Cue::CushionGetUp => "entity.cushion.get_up",
            Cue::CushionPlace => "entity.cushion.place",
            Cue::CushionSit => "entity.cushion.sit",
            Cue::StrawBedBreakLeave => "block.straw_bed.break_leave",
            Cue::PoplarLeavesAmbient => "block.poplar_leaves.ambient",
        }
    }

    /// The copper door or trapdoor's sound for opening (`true`) or closing,
    /// `BlockSetType.COPPER`'s events.
    pub fn copper_door(trapdoor: bool, open: bool) -> Cue {
        match (trapdoor, open) {
            (false, true) => Cue::CopperDoorOpen,
            (false, false) => Cue::CopperDoorClose,
            (true, true) => Cue::CopperTrapdoorOpen,
            (true, false) => Cue::CopperTrapdoorClose,
        }
    }
}

/// A short burst of noise through a band-pass at `freq`, `secs` long.
fn swish(rng: &mut Rng, secs: f32, freq: f32, q: f32, attack: f32) -> Vec<f32> {
    let mut burst = noise(rng, samples(secs), |t| dsp::ad(t, attack, secs * 0.35));
    Biquad::bandpass(freq, q).run(&mut burst);
    burst
}

/// A struck metal part: a fundamental with two inharmonic overtones.
fn ring(out: &mut [f32], at: f32, freq: f32, tau: f32, amp: f32) {
    let start = samples(at);
    add_mode(out, start, Mode { freq, amp, tau, glide: 1.0, glide_tau: 0.02 });
    add_mode(out, start, Mode { freq: freq * 2.76, amp: amp * 0.4, tau: tau * 0.5, glide: 1.0, glide_tau: 0.02 });
    add_mode(out, start, Mode { freq: freq * 5.4, amp: amp * 0.2, tau: tau * 0.3, glide: 1.0, glide_tau: 0.02 });
}

/// A dull wooden knock with a tick on top.
fn knock(rng: &mut Rng, out: &mut [f32], at: f32, freq: f32, tau: f32) {
    let start = samples(at);
    add_mode(out, start, Mode { freq, amp: 0.7, tau, glide: 0.92, glide_tau: 0.02 });
    add_mode(out, start, Mode { freq: freq * 2.3, amp: 0.25, tau: tau * 0.6, glide: 1.0, glide_tau: 0.02 });
    let mut tick = noise(rng, samples(0.012), |t| (1.0 - t / 0.012).max(0.0));
    Biquad::highpass(2500.0, 0.7).run(&mut tick);
    mix_into(out, &tick, 0.3, start);
}

/// Soft cloth: a low, breathy band of noise.
fn cloth(rng: &mut Rng, out: &mut [f32], at: f32, secs: f32, freq: f32, gain: f32) {
    let puff = swish(rng, secs, freq, 0.7, secs * 0.25);
    mix_into(out, &puff, gain, samples(at));
}

/// Scraping: dense crackle through a resonant band that slides.
fn scrape(rng: &mut Rng, out: &mut [f32], secs: f32, from: f32, to: f32) {
    let mut grit = crackle(rng, samples(secs), (0.3, 1.2), |t| 2500.0 * (1.0 - t / secs).max(0.0));
    let steps = 8;
    let chunk = grit.len() / steps + 1;
    for (i, part) in grit.chunks_mut(chunk).enumerate() {
        let f = from + (to - from) * i as f32 / steps as f32;
        Biquad::bandpass(f, 3.0).run(part);
    }
    mix_into(out, &grit, 0.9, 0);
}

/// Synthesizes one variant of `cue`.
pub(super) fn render(cue: Cue, rng: &mut Rng) -> Vec<f32> {
    let mut out = vec![0.0; samples(1.2)];
    let peak = match cue {
        Cue::CopperBulbTurnOn | Cue::CopperBulbTurnOff => {
            // A metal click and a glassy ping, rising on, falling off.
            let on = cue == Cue::CopperBulbTurnOn;
            let f = rng.range(1180.0, 1260.0);
            ring(&mut out, 0.0, f * 0.5, 0.03, 0.5);
            add_mode(
                &mut out,
                samples(0.01),
                Mode { freq: f, amp: 0.5, tau: 0.12, glide: if on { 1.25 } else { 0.8 }, glide_tau: 0.05 },
            );
            0.45
        }
        Cue::CopperDoorOpen | Cue::CopperDoorClose | Cue::CopperTrapdoorOpen | Cue::CopperTrapdoorClose => {
            let open = matches!(cue, Cue::CopperDoorOpen | Cue::CopperTrapdoorOpen);
            let door = matches!(cue, Cue::CopperDoorOpen | Cue::CopperDoorClose);
            let base = if door { 240.0 } else { 330.0 } * rng.range(0.95, 1.05);
            if open {
                // A metallic hinge squeal, then the panel's ring.
                let squeal = swish(rng, 0.25, base * 6.0, 6.0, 0.05);
                mix_into(&mut out, &squeal, 0.4, 0);
                ring(&mut out, 0.18, base, 0.18, 0.6);
            } else {
                // The latch, then the panel striking the frame.
                ring(&mut out, 0.0, base * 3.0, 0.02, 0.35);
                ring(&mut out, 0.03, base, 0.22, 0.8);
            }
            0.55
        }
        Cue::AxeScrape | Cue::AxeWaxOff => {
            // Metal on copper: a falling scrape; wax off is softer and higher.
            let (from, to) = if cue == Cue::AxeScrape { (3200.0, 1800.0) } else { (4200.0, 3000.0) };
            scrape(rng, &mut out, 0.35, from, to);
            if cue == Cue::AxeScrape {
                ring(&mut out, 0.0, rng.range(900.0, 1000.0), 0.08, 0.25);
            }
            0.5
        }
        Cue::HoneycombWaxOn => {
            // A sticky smear: a soft rising swish with a squelch.
            let f = rng.range(900.0, 1100.0);
            let smear = swish(rng, 0.3, f, 1.5, 0.08);
            mix_into(&mut out, &smear, 0.8, 0);
            add_mode(&mut out, samples(0.05), Mode { freq: 260.0, amp: 0.3, tau: 0.06, glide: 1.4, glide_tau: 0.04 });
            0.45
        }
        Cue::SignWaxedInteractFail | Cue::HangingSignWaxedInteractFail => {
            // A dull double knock on a sealed board.
            let f = if cue == Cue::SignWaxedInteractFail { 210.0 } else { 260.0 } * rng.range(0.97, 1.03);
            knock(rng, &mut out, 0.0, f, 0.05);
            knock(rng, &mut out, 0.09, f * 0.94, 0.05);
            0.5
        }
        Cue::DyeUse | Cue::InkSacUse | Cue::GlowInkSacUse => {
            // A wet dab; glow ink adds a faint shimmer.
            let f = match cue {
                Cue::DyeUse => 700.0,
                Cue::InkSacUse => 480.0,
                _ => 560.0,
            } * rng.range(0.95, 1.05);
            let dab = swish(rng, 0.18, f, 2.0, 0.01);
            mix_into(&mut out, &dab, 0.9, 0);
            add_mode(&mut out, samples(0.01), Mode { freq: f * 0.4, amp: 0.3, tau: 0.04, glide: 0.7, glide_tau: 0.03 });
            if cue == Cue::GlowInkSacUse {
                for (i, k) in [2.0, 2.5, 3.0].into_iter().enumerate() {
                    let start = samples(0.04 + i as f32 * 0.05);
                    add_mode(
                        &mut out,
                        start,
                        Mode { freq: f * k * 2.0, amp: 0.12, tau: 0.15, glide: 1.0, glide_tau: 0.02 },
                    );
                }
            }
            0.4
        }
        Cue::ShelfActivate | Cue::ShelfDeactivate => {
            // A wooden clack with a rising (or falling) tone.
            let up = cue == Cue::ShelfActivate;
            let f = rng.range(300.0, 330.0);
            knock(rng, &mut out, 0.0, f, 0.06);
            add_mode(
                &mut out,
                samples(0.02),
                Mode { freq: 520.0, amp: 0.3, tau: 0.1, glide: if up { 1.3 } else { 0.75 }, glide_tau: 0.06 },
            );
            0.5
        }
        Cue::ShelfMultiSwap => {
            // Three quick slides along the planks.
            for i in 0..3 {
                let slide = swish(rng, 0.1, 1200.0 + i as f32 * 150.0, 1.2, 0.02);
                mix_into(&mut out, &slide, 0.6, samples(i as f32 * 0.06));
            }
            knock(rng, &mut out, 0.2, 340.0, 0.05);
            0.5
        }
        Cue::ShelfPlaceItem | Cue::ShelfSingleSwap | Cue::ShelfTakeItem => {
            let f = match cue {
                Cue::ShelfPlaceItem => 360.0,
                Cue::ShelfSingleSwap => 420.0,
                _ => 480.0,
            } * rng.range(0.96, 1.04);
            let slide = swish(rng, 0.08, f * 3.0, 1.0, 0.01);
            mix_into(&mut out, &slide, 0.5, 0);
            knock(rng, &mut out, 0.04, f, 0.05);
            0.45
        }
        Cue::BookshelfInsert | Cue::BookshelfInsertEnchanted | Cue::BookshelfPickup | Cue::BookshelfPickupEnchanted => {
            // A book sliding in or out of its slot; enchanted ones chime.
            let insert = matches!(cue, Cue::BookshelfInsert | Cue::BookshelfInsertEnchanted);
            let slide = swish(rng, 0.14, if insert { 900.0 } else { 1300.0 }, 1.0, 0.03);
            mix_into(&mut out, &slide, 0.7, 0);
            let f = rng.range(190.0, 210.0);
            knock(rng, &mut out, if insert { 0.12 } else { 0.0 }, f, 0.05);
            if matches!(cue, Cue::BookshelfInsertEnchanted | Cue::BookshelfPickupEnchanted) {
                for (i, f) in [1320.0, 1660.0, 1980.0].into_iter().enumerate() {
                    let start = samples(0.05 + i as f32 * 0.06);
                    add_mode(&mut out, start, Mode { freq: f, amp: 0.2, tau: 0.25, glide: 1.0, glide_tau: 0.02 });
                }
            }
            0.45
        }
        Cue::CandleExtinguish | Cue::FireExtinguish => {
            // A puff and hiss; the fire's is longer and lower.
            let fire = cue == Cue::FireExtinguish;
            let secs = if fire { 0.6 } else { 0.2 };
            let mut hiss = noise(rng, samples(secs), |t| dsp::ad(t, 0.01, secs * 0.3));
            Biquad::highpass(if fire { 1800.0 } else { 3500.0 }, 0.7).run(&mut hiss);
            mix_into(&mut out, &hiss, 0.7, 0);
            cloth(rng, &mut out, 0.0, 0.08, if fire { 300.0 } else { 600.0 }, 0.5);
            if fire { 0.5 } else { 0.3 }
        }
        Cue::CakeAddCandle => {
            // A soft push into frosting.
            cloth(rng, &mut out, 0.0, 0.12, 700.0, 0.8);
            add_mode(&mut out, samples(0.03), Mode { freq: 380.0, amp: 0.3, tau: 0.04, glide: 0.8, glide_tau: 0.03 });
            0.4
        }
        Cue::CushionBreak | Cue::CushionGetUp | Cue::CushionPlace | Cue::CushionSit => {
            // Plump cloth: a deep puff, longer when it bursts.
            let (secs, f, gain) = match cue {
                Cue::CushionBreak => (0.35, 260.0, 1.0),
                Cue::CushionSit => (0.22, 200.0, 0.9),
                Cue::CushionGetUp => (0.18, 320.0, 0.7),
                _ => (0.15, 280.0, 0.8),
            };
            let f = f * rng.range(0.95, 1.05);
            cloth(rng, &mut out, 0.0, secs, f, gain);
            if cue == Cue::CushionBreak {
                let mut tear = crackle(rng, samples(0.2), (0.5, 1.5), |t| 900.0 * (1.0 - t / 0.2).max(0.0));
                Biquad::bandpass(2400.0, 1.2).run(&mut tear);
                mix_into(&mut out, &tear, 0.4, samples(0.02));
            }
            0.45
        }
        Cue::StrawBedBreakLeave => {
            // Straw coming loose: a dry rustle.
            let mut rustle = crackle(rng, samples(0.5), (0.4, 1.6), |t| 1500.0 * (1.0 - t / 0.5).max(0.0));
            Biquad::bandpass(3000.0, 0.9).run(&mut rustle);
            mix_into(&mut out, &rustle, 0.9, 0);
            0.4
        }
        Cue::PoplarLeavesAmbient => {
            // Leaves stirring in the wind: a slow, airy rustle.
            let mut rustle = crackle(rng, samples(1.1), (0.6, 2.0), |t| 400.0 * (t * 3.0).sin().abs() + 50.0);
            Biquad::bandpass(2600.0, 0.6).run(&mut rustle);
            let air = swish(rng, 1.1, 800.0, 0.5, 0.4);
            mix_into(&mut out, &rustle, 0.6, 0);
            mix_into(&mut out, &air, 0.3, 0);
            0.25
        }
    };
    dsp::finish(out, peak)
}
