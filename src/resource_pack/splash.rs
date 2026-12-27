//! Splash texts (`SplashManager`, `SplashRenderer`): the top-most pack's
//! `minecraft:texts/splashes.txt`, one per line, trimmed. The game ships no
//! splash list of its own (Java's are Mojang's text), so with only the
//! built-in pack, or the built-in pack above every pack with splashes, the
//! title screen shows none, except on Java's three special dates.

use std::sync::{LazyLock, RwLock};

use super::stack::{Found, Stack};

/// Java's yellow, `-256` (`0xFFFFFF00`).
pub const COLOUR: [f32; 4] = [1.0, 1.0, 0.0, 1.0];
/// `SplashRenderer`: drawn about `(width / 2 + 123, 69)`, turned by
/// `-PI / 9`.
pub const OFFSET: (f32, f32) = (123.0, 69.0);
pub const ANGLE: f32 = -std::f32::consts::PI / 9.0;

static ACTIVE: LazyLock<RwLock<Vec<String>>> = LazyLock::new(Default::default);

/// Java's `String.hashCode`.
pub fn java_hash(s: &str) -> i32 {
    s.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

/// `SplashManager.prepare`: the lines, trimmed (`String.trim`), without the one whose
/// hash is 125780783 ("This message will never appear on the splash
/// screen, isn't that weird?"). Empty lines stay, as in Java.
pub fn read(text: &str) -> Vec<String> {
    text.lines()
        .map(|l| l.trim_matches(|c: char| c <= ' '))
        .filter(|l| java_hash(l) != 125_780_783)
        .map(str::to_string)
        .collect()
}

/// The splashes the selected packs give.
pub fn load(stack: &Stack) -> Vec<String> {
    match stack.get("minecraft", "texts/splashes.txt") {
        Some(Found::Pack { bytes, .. }) => read(&String::from_utf8_lossy(&bytes)),
        _ => Vec::new(),
    }
}

pub fn set(splashes: Vec<String>) {
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = splashes;
}

/// `SplashManager.getSplash` for a title screen opened on `(month, day)`:
/// Christmas (24 December), New Year (1 January) and Halloween (31
/// October) first, else one of the packs' lines picked with `roll`
/// (`nextInt(size)`), whose 42 shows `player`'s name in capitals with
/// " IS YOU" instead.
pub fn pick(month: u32, day: u32, player: Option<&str>, mut roll: impl FnMut(usize) -> usize) -> Option<String> {
    match (month, day) {
        (12, 24) => return Some("Merry X-mas!".into()),
        (1, 1) => return Some("Happy new year!".into()),
        (10, 31) => return Some("OOoooOOOoooo! Spooky!".into()),
        _ => {}
    }
    let splashes = ACTIVE.read().unwrap_or_else(|e| e.into_inner());
    if splashes.is_empty() {
        return None;
    }
    if let Some(name) = player
        && roll(splashes.len()) == 42
    {
        return Some(format!("{} IS YOU", name.to_uppercase()));
    }
    Some(splashes[roll(splashes.len()) % splashes.len()].clone())
}

/// UTC fallback for [`crate::special_dates::today`] when the system's
/// local calendar is unavailable. Returns the month (1..=12) and day.
pub fn utc_date(unix_seconds: u64) -> (u32, u32) {
    // Howard Hinnant's `civil_from_days`.
    let z = (unix_seconds / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (month, day)
}

/// `SplashRenderer`'s scale at `millis`: it pulses about 1.8, sized to
/// the text's width.
pub fn scale(millis: u64, text_width: f32) -> f32 {
    let phase = 1.8 - ((millis % 1000) as f32 / 1000.0 * std::f32::consts::TAU).sin().abs() * 0.1;
    phase * 100.0 / (text_width + 32.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splashes_read_and_pick_as_java_does() {
        assert_eq!(java_hash("This message will never appear on the splash screen, isn't that weird?"), 125_780_783);
        assert_eq!(java_hash("hello"), 99_162_322);
        // 2026-12-24, 2027-01-01 and 2024-02-29 (a leap day), at noon UTC.
        assert_eq!(utc_date(1_798_113_600), (12, 24));
        assert_eq!(utc_date(1_798_804_800), (1, 1));
        assert_eq!(utc_date(1_709_208_000), (2, 29));
        let lines = read(" One \n\nThis message will never appear on the splash screen, isn't that weird?\nTwo");
        assert_eq!(lines, ["One", "", "Two"]);
        assert_eq!(pick(12, 24, None, |_| 0).as_deref(), Some("Merry X-mas!"));
        assert_eq!(pick(10, 31, None, |_| 0).as_deref(), Some("OOoooOOOoooo! Spooky!"));
        assert!((scale(0, 68.0) - 1.8).abs() < 1e-6);
    }
}
