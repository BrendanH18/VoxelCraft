//! Where a launch spends its time, from the start of `main` to the first
//! frame on screen. Each step marks its end; the first frame writes one log
//! line with them all, so a slow start in a player's log names its cause.

use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

static START: OnceLock<Instant> = OnceLock::new();
static STEPS: Mutex<Vec<(&str, Duration)>> = Mutex::new(Vec::new());

/// The start of `main`.
pub fn begin() {
    START.get_or_init(Instant::now);
}

/// `step` has just finished.
pub fn mark(step: &'static str) {
    if let Some(start) = START.get()
        && let Ok(mut steps) = STEPS.lock()
    {
        steps.push((step, start.elapsed()));
    }
}

/// The first frame was handed to the window: logs the steps, once.
pub fn first_frame() {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        mark("first frame");
        if let Ok(steps) = STEPS.lock() {
            log::info!("Launch: {}", describe(&steps));
        }
    });
}

/// "120 ms: window 20, graphics 90, first frame 10": the whole launch, then
/// how long each step took.
fn describe(steps: &[(&str, Duration)]) -> String {
    let ms = |d: Duration| format!("{:.0}", d.as_secs_f64() * 1000.0);
    let mut before = Duration::ZERO;
    let parts: Vec<String> = steps
        .iter()
        .map(|&(name, at)| {
            let took = at.saturating_sub(before);
            before = at;
            format!("{name} {}", ms(took))
        })
        .collect();
    format!("{} ms: {}", ms(before), parts.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_launch_is_described_by_the_time_each_step_took() {
        let at = Duration::from_millis;
        assert_eq!(
            describe(&[("window", at(20)), ("graphics", at(110)), ("first frame", at(120))]),
            "120 ms: window 20, graphics 90, first frame 10"
        );
        assert_eq!(describe(&[]), "0 ms: ");
    }
}
