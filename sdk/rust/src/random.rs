//! The mod's random numbers. They come from the game, since a mod has no
//! other source: in server code from the world's seed and the mod's id, from
//! the start each time the world opens.

use crate::raw;

/// Any whole number.
///
/// ```no_run
/// let coin = voxelcraft_mod::random() % 2 == 0;
/// ```
pub fn random() -> u64 {
    raw::random()
}

/// A whole number from 0 up to, but not, `end`. 0 when `end` is 0.
///
/// ```no_run
/// let die = 1 + voxelcraft_mod::random_below(6);
/// ```
pub fn random_below(end: u32) -> u32 {
    (((random() >> 32) * u64::from(end)) >> 32) as u32
}

/// A number from 0 up to, but not, 1.
///
/// ```no_run
/// let angle = voxelcraft_mod::random_float() * std::f64::consts::TAU;
/// ```
pub fn random_float() -> f64 {
    // An f64 holds 53 bits of a fraction.
    (random() >> 11) as f64 / (1u64 << 53) as f64
}

/// True with this probability: never at 0, always at 1.
///
/// ```no_run
/// if voxelcraft_mod::chance(0.1) {
///     voxelcraft_mod::info!("one in ten");
/// }
/// ```
pub fn chance(probability: f64) -> bool {
    random_float() < probability
}
