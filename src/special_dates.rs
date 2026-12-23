//! v1.14 Track 5: Java 26.4.1's `SpecialDates`: the days on which the game
//! changes, by the computer's own calendar (`ZonedDateTime.now()`).
//!
//! `VOXELCRAFT_DATE=10-31` (month and day) plays another day, so what a
//! special date does can be seen on any day; tests use [`set_today`].

use std::cell::Cell;
use std::sync::OnceLock;

thread_local! {
    static TODAY: Cell<Option<(u32, u32)>> = const { Cell::new(None) };
}

/// Makes this thread's today (month 1..=12, day), or the real one again:
/// the tests' clock.
pub fn set_today(date: Option<(u32, u32)>) {
    TODAY.with(|t| t.set(date));
}

/// Today's month (1..=12) and day where the computer is.
pub fn today() -> (u32, u32) {
    static CHOSEN: OnceLock<Option<(u32, u32)>> = OnceLock::new();
    TODAY
        .with(Cell::get)
        .or_else(|| *CHOSEN.get_or_init(|| std::env::var("VOXELCRAFT_DATE").ok().and_then(|v| parse(&v))))
        .or_else(local_date)
        .unwrap_or_else(|| crate::resource_pack::splash::utc_date(unix_seconds()))
}

/// `SpecialDates.isHalloween`.
pub fn is_halloween() -> bool {
    today() == (10, 31)
}

fn parse(date: &str) -> Option<(u32, u32)> {
    let (month, day) = date.trim().split_once('-')?;
    let (month, day) = (month.parse().ok()?, day.parse().ok()?);
    ((1..=12).contains(&month) && (1..=31).contains(&day)).then_some((month, day))
}

fn unix_seconds() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The C library's local calendar (every Unix target's standard library
/// links it, so no crate is needed).
#[cfg(unix)]
fn local_date() -> Option<(u32, u32)> {
    /// `struct tm`: nine ints, then fields that differ by system.
    #[repr(C)]
    struct Tm {
        /// Seconds, minutes, hours, day of the month, month from 0, year,
        /// day of the week, day of the year, summer time.
        fields: [i32; 9],
        rest: [u64; 8],
    }
    unsafe extern "C" {
        fn localtime_r(time: *const i64, out: *mut Tm) -> *mut Tm;
    }
    let now = i64::try_from(unix_seconds()).ok()?;
    let mut tm = Tm { fields: [0; 9], rest: [0; 8] };
    // SAFETY: both pointers are valid for the call, and `Tm` is larger than
    // any system's `struct tm`.
    let ok = unsafe { !localtime_r(&now, &mut tm).is_null() };
    ok.then(|| (tm.fields[4] as u32 + 1, tm.fields[3] as u32))
}

#[cfg(windows)]
fn local_date() -> Option<(u32, u32)> {
    /// `SYSTEMTIME`: year, month, day of the week, day, then the time.
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(out: *mut [u16; 8]);
    }
    let mut time = [0; 8];
    // SAFETY: `SYSTEMTIME` is eight 16-bit words.
    unsafe { GetLocalTime(&mut time) };
    Some((u32::from(time[1]), u32::from(time[3])))
}

#[cfg(not(any(unix, windows)))]
fn local_date() -> Option<(u32, u32)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halloween_is_october_31_by_the_clock() {
        set_today(Some((10, 31)));
        assert!(is_halloween());
        set_today(Some((10, 30)));
        assert!(!is_halloween());
        set_today(None);
        // The real date is one, whatever the time zone.
        let (month, day) = today();
        assert!((1..=12).contains(&month) && (1..=31).contains(&day), "{month}-{day}");
        let utc = unix_seconds() / 86_400;
        assert!((utc - 1..=utc + 1).any(|d| crate::resource_pack::splash::utc_date(d * 86_400) == (month, day)));
    }

    #[test]
    fn a_chosen_date_is_a_month_and_a_day() {
        assert_eq!(parse("10-31"), Some((10, 31)));
        assert_eq!(parse("13-1"), None);
        assert_eq!(parse("today"), None);
    }
}
