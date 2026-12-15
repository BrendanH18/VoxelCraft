//! v1.7 Track 5 (DEF-03): `/tick` (`TickCommand`, `LEVEL_ADMINS`): the
//! game's tick rate, freezing, stepping and sprinting
//! ([`crate::simulation::tick_rate`]).

use super::Server;
use super::reader::{Parse, Reader};

#[derive(Clone, Debug, PartialEq)]
pub enum TickCmd {
    Query,
    Rate(f32),
    Step(i32),
    StepStop,
    Sprint(i32),
    SprintStop,
    Freeze(bool),
}

pub fn parse(r: &mut Reader) -> Parse<TickCmd> {
    r.space()?;
    match r.literal(&["freeze", "query", "rate", "sprint", "step", "unfreeze"])? {
        "query" => Ok(TickCmd::Query),
        "freeze" => Ok(TickCmd::Freeze(true)),
        "unfreeze" => Ok(TickCmd::Freeze(false)),
        "rate" => {
            r.space()?;
            r.suggest(r.at, ["20"]);
            Ok(TickCmd::Rate(r.float(1.0, 10_000.0)?))
        }
        word => {
            let step = word == "step";
            if step {
                // `/tick step` alone steps one tick.
                if !r.more()? {
                    return Ok(TickCmd::Step(1));
                }
            } else {
                r.space()?;
            }
            r.suggest(r.at, if step { ["stop", "1t", "1s"] } else { ["stop", "60s", "1d"] });
            if r.rest().starts_with("stop") {
                r.literal(&["stop"])?;
                return Ok(if step { TickCmd::StepStop } else { TickCmd::SprintStop });
            }
            let ticks = r.time(1)?;
            Ok(if step { TickCmd::Step(ticks) } else { TickCmd::Sprint(ticks) })
        }
    }
}

/// `nanosToMilisString`.
fn millis(nanos: u64) -> String {
    format!("{:.1}", nanos as f32 / 1.0e6)
}

impl Server<'_> {
    pub(super) fn tick(&mut self, cmd: &TickCmd) -> Result<i32, String> {
        let Some(t) = self.tick_rate.as_deref_mut() else {
            return Err("The tick rate can't be changed here".into());
        };
        let mut lines = Vec::new();
        let result = match *cmd {
            TickCmd::Rate(rate) => {
                t.set_rate(rate);
                lines.push(format!("Set the target tick rate to {rate:.1} per second"));
                rate as i32
            }
            TickCmd::Query => {
                let busy = millis(t.average_nanos());
                let rate = format!("{:.1}", t.rate());
                if t.sprinting() {
                    lines.push("The game is sprinting".into());
                    lines.push(format!("Target tick rate: {rate} per second (ignored, reference only)."));
                    lines.push(format!("Average time per tick: {busy}ms"));
                } else {
                    lines.push(
                        if t.frozen() {
                            "The game is frozen"
                        } else if t.nanos_per_tick() < t.average_nanos() {
                            "The game is running, but can't keep up with the target tick rate"
                        } else {
                            "The game is running normally"
                        }
                        .into(),
                    );
                    lines.push(format!("Target tick rate: {rate} per second."));
                    lines.push(format!("Average time per tick: {busy}ms (Target: {}ms)", millis(t.nanos_per_tick())));
                }
                let mut samples = *t.samples();
                samples.sort_unstable();
                let n = samples.len();
                lines.push(format!(
                    "Percentiles: P50: {}ms P95: {}ms P99: {}ms. Sample: {n}",
                    millis(samples[n / 2]),
                    millis(samples[(n as f64 * 0.95) as usize]),
                    millis(samples[(n as f64 * 0.99) as usize]),
                ));
                t.rate() as i32
            }
            TickCmd::Sprint(ticks) => {
                if t.sprint(ticks) {
                    lines.push("Interrupted the current tick sprint".into());
                }
                lines.push("The game is sprinting".into());
                1
            }
            TickCmd::SprintStop => {
                if !t.stop_sprinting() {
                    return Err("No tick sprint in progress".into());
                }
                lines.push("Interrupted the current tick sprint".into());
                1
            }
            TickCmd::Step(ticks) => {
                if !t.step(ticks) {
                    return Err("Unable to step the game - the game must be frozen first".into());
                }
                lines.push(format!("Stepping {ticks} tick(s)"));
                1
            }
            TickCmd::StepStop => {
                if !t.stop_stepping() {
                    return Err("No tick step in progress".into());
                }
                lines.push("Interrupted the current tick step".into());
                1
            }
            TickCmd::Freeze(freeze) => {
                if freeze {
                    if t.sprinting() {
                        t.stop_sprinting();
                    }
                    if t.stepping() {
                        t.stop_stepping();
                    }
                }
                t.set_frozen(freeze);
                lines.push(if freeze { "The game is frozen" } else { "The game is running normally" }.into());
                i32::from(freeze)
            }
        };
        // v1.12 Track 6: `/tick query`'s answer is the caller's alone.
        let query = matches!(*cmd, TickCmd::Query);
        for line in lines {
            if query { self.answer(line) } else { self.say(line) }
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<TickCmd, String> {
        let mut r = Reader::new(line, &[]);
        r.literal(&["tick"]).map_err(|e| e.message.clone())?;
        let out = parse(&mut r).map_err(|e| e.message.clone())?;
        if !r.done() {
            return Err("trailing".into());
        }
        Ok(out)
    }

    #[test]
    fn the_tree_reads_javas_arguments() {
        assert_eq!(parsed("tick step"), Ok(TickCmd::Step(1)));
        assert_eq!(parsed("tick step 2s"), Ok(TickCmd::Step(40)));
        assert_eq!(parsed("tick step stop"), Ok(TickCmd::StepStop));
        assert_eq!(parsed("tick sprint 1d"), Ok(TickCmd::Sprint(24_000)));
        assert_eq!(parsed("tick sprint stop"), Ok(TickCmd::SprintStop));
        assert_eq!(parsed("tick rate 40"), Ok(TickCmd::Rate(40.0)));
        assert!(parsed("tick rate 0.5").unwrap_err().contains("Float must not be less than 1.0: found 0.5"));
        assert!(parsed("tick step 0").unwrap_err().contains("The tick count must not be less than 1"));
        assert_eq!(parsed("tick freeze"), Ok(TickCmd::Freeze(true)));
    }
}
