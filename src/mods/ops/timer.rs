//! `timer`: events a mod sends itself later, counted in server ticks. They
//! come as `{"event": "timer", "id": n, "data": ...}`, need no subscription
//! and end with the session.

use std::collections::BTreeMap;

use super::prelude::*;
use crate::mods::limits;

pub static GROUP: Group =
    Group { name: "timer", ops: &[op("after", after).both(), op("every", every).both(), op("cancel", cancel).both()] };

/// A mod's running timers.
#[derive(Debug, Default)]
pub struct Timers {
    /// By the tick they are due and their number.
    due: BTreeMap<(u64, u64), Timer>,
    made: u64,
    bytes: usize,
}

#[derive(Debug)]
struct Timer {
    /// Its data as JSON, as [`crate::mods::storage`] keeps values.
    data: Box<str>,
    /// Ticks until it comes again.
    every: Option<u32>,
}

impl Timers {
    fn add(&mut self, tick: u64, ticks: u32, again: bool, data: &Value) -> Result<u64, String> {
        let data: Box<str> = data.to_string().into();
        if self.due.len() >= limits::TIMERS {
            return Err(format!("the mod has {} timers already", limits::TIMERS));
        }
        if self.bytes + data.len() > limits::TIMER_BYTES {
            return Err("the mod's timers carry too much data".into());
        }
        self.made += 1;
        self.bytes += data.len();
        let every = again.then_some(ticks);
        self.due.insert((tick.saturating_add(u64::from(ticks)), self.made), Timer { data, every });
        Ok(self.made)
    }

    fn cancel(&mut self, id: u64) -> bool {
        let Some(key) = self.due.keys().find(|(_, i)| *i == id).copied() else { return false };
        let Some(timer) = self.due.remove(&key) else { return false };
        self.bytes -= timer.data.len();
        true
    }

    /// When the next one is due.
    pub(in crate::mods) fn next(&self) -> Option<u64> {
        self.due.keys().next().map(|(tick, _)| *tick)
    }

    /// Takes out the next timer due by `tick`: its number and data. One that
    /// repeats goes back in for a later tick.
    pub(in crate::mods) fn take_due(&mut self, tick: u64) -> Option<(u64, Value)> {
        let (&key, _) = self.due.first_key_value().filter(|((due, _), _)| *due <= tick)?;
        let timer = self.due.remove(&key)?;
        let data = serde_json::from_str(&timer.data).unwrap_or_default();
        match timer.every {
            Some(ticks) => {
                self.due.insert((tick.saturating_add(u64::from(ticks.max(1))), key.1), timer);
            }
            None => self.bytes -= timer.data.len(),
        }
        Some((key.1, data))
    }
}

/// `timer.after {ticks, data?}`: once, after that many ticks; its number.
fn after(ctx: &mut Ctx, args: &Args) -> OpResult {
    add(ctx, args, false)
}

/// `timer.every {ticks, data?}`: again and again; its number.
fn every(ctx: &mut Ctx, args: &Args) -> OpResult {
    add(ctx, args, true)
}

fn add(ctx: &mut Ctx, args: &Args, again: bool) -> OpResult {
    let ticks = args.int_in("ticks", 1, i32::MAX)? as u32;
    let tick = ctx.tick();
    Ok(ctx.me.timers.add(tick, ticks, again, &args.value("data"))?.into())
}

/// `timer.cancel {id}`: whether it was still running.
fn cancel(ctx: &mut Ctx, args: &Args) -> OpResult {
    Ok(ctx.me.timers.cancel(args.int_in("id", 1, i32::MAX)? as u64).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timers_come_in_order_and_repeat_once_a_tick() {
        let mut t = Timers::default();
        let once = t.add(10, 2, false, &json!("once")).unwrap();
        let again = t.add(10, 1, true, &json!("again")).unwrap();
        let mut due = |tick| std::iter::from_fn(|| t.take_due(tick)).map(|(id, _)| id).collect::<Vec<_>>();
        assert_eq!(due(10), [0; 0]);
        assert_eq!(due(11), [again]);
        assert_eq!(due(12), [once, again]);
        // Ticks that were missed don't pile up.
        assert_eq!(due(50), [again]);
        assert!(t.cancel(again) && !t.cancel(again) && !t.cancel(once));
        assert_eq!((t.next(), t.bytes), (None, 0));
    }

    #[test]
    fn timers_are_bounded() {
        let mut t = Timers::default();
        assert!(t.add(0, 1, false, &json!("x".repeat(limits::TIMER_BYTES))).is_err());
        // What is kept is the text that is counted.
        let list = json!(vec![json!({"": 0}); 1_000]);
        let id = t.add(0, 1, false, &list).unwrap();
        assert_eq!((t.bytes, t.due[&(1, id)].data.len()), (7_001, 7_001));
        assert_eq!((t.take_due(1), t.bytes), (Some((id, list)), 0));
        for _ in 0..limits::TIMERS {
            t.add(u64::MAX, 1, true, &Value::Null).unwrap();
        }
        assert!(t.add(0, 1, false, &Value::Null).is_err());
    }
}
