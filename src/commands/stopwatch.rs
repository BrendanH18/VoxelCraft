//! v1.7 Track 6: `/stopwatch` (`StopwatchCommand`) and the world's
//! stopwatches (`net.minecraft.world.Stopwatches`), which `execute if
//! stopwatch` also reads.
//!
//! A stopwatch counts real milliseconds (`Util.getMillis`), not game
//! ticks: it runs while the game is paused and stops while the world is
//! closed. The save keeps each one's elapsed milliseconds, and loading
//! starts it again from there (`Stopwatches.pack` and `unpack`).

use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::time::Instant;

use super::function::read_id;
use super::reader::{Parse, Reader};
use super::{Server, Source};
use crate::nbt::java_double;

/// `Stopwatch`: when it was last (re)started on this run's clock, and what
/// it had counted before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stopwatch {
    pub creation_time: i64,
    pub accumulated: i64,
}

impl Stopwatch {
    pub fn new(now: i64) -> Self {
        Self { creation_time: now, accumulated: 0 }
    }

    pub fn elapsed_millis(&self, now: i64) -> i64 {
        self.accumulated + (now - self.creation_time)
    }

    pub fn elapsed_seconds(&self, now: i64) -> f64 {
        self.elapsed_millis(now) as f64 / 1000.0
    }
}

/// `Util.getMillis`: milliseconds on a monotonic clock.
pub fn current_time() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as i64
}

/// `Stopwatches`, by id (`namespace:path`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stopwatches {
    watches: BTreeMap<String, Stopwatch>,
}

impl Stopwatches {
    pub fn get(&self, id: &str) -> Option<Stopwatch> {
        self.watches.get(id).copied()
    }

    /// `add`: false when the id is taken.
    pub fn add(&mut self, id: &str, watch: Stopwatch) -> bool {
        if self.watches.contains_key(id) {
            return false;
        }
        self.watches.insert(id.to_string(), watch);
        true
    }

    /// `update` with a fresh stopwatch: false when there is none.
    pub fn restart(&mut self, id: &str, now: i64) -> bool {
        match self.watches.get_mut(id) {
            Some(w) => {
                *w = Stopwatch::new(now);
                true
            }
            None => false,
        }
    }

    pub fn remove(&mut self, id: &str) -> bool {
        self.watches.remove(id).is_some()
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        self.watches.keys().map(String::as_str)
    }

    pub fn is_empty(&self) -> bool {
        self.watches.is_empty()
    }

    /// `pack`: each id's elapsed milliseconds, as JSON.
    pub fn serialize_at(&self, now: i64) -> String {
        let all: serde_json::Map<String, serde_json::Value> =
            self.watches.iter().map(|(id, w)| (id.clone(), w.elapsed_millis(now).into())).collect();
        serde_json::Value::Object(all).to_string()
    }

    pub fn serialize(&self) -> String {
        self.serialize_at(current_time())
    }

    /// `unpack`: each starts again from what it had counted. Entries that
    /// aren't an id and a whole number are dropped, as the codec drops them.
    pub fn deserialize_at(text: &str, now: i64) -> Self {
        let Ok(serde_json::Value::Object(all)) = serde_json::from_str::<serde_json::Value>(text) else {
            return Self::default();
        };
        let watches = all
            .into_iter()
            .filter_map(|(id, ms)| {
                let id = super::function::identifier(&id)?;
                Some((id, Stopwatch { creation_time: now, accumulated: ms.as_i64()? }))
            })
            .collect();
        Self { watches }
    }

    pub fn deserialize(text: &str) -> Self {
        Self::deserialize_at(text, current_time())
    }
}

/// `/stopwatch`'s four forms.
#[derive(Clone, Debug, PartialEq)]
pub enum StopwatchCmd {
    Create(String),
    Query(String, f64),
    Restart(String),
    Remove(String),
}

/// `/stopwatch …`, after its word.
pub(super) fn parse(r: &mut Reader) -> Parse<StopwatchCmd> {
    r.space()?;
    let word = r.literal(&["create", "query", "remove", "restart"])?;
    r.space()?;
    let id = if word == "create" { read_id(r)? } else { read_known_id(r)? };
    Ok(match word {
        "create" => StopwatchCmd::Create(id),
        "query" => StopwatchCmd::Query(id, if r.more()? { r.double()? } else { 1.0 }),
        "restart" => StopwatchCmd::Restart(id),
        _ => StopwatchCmd::Remove(id),
    })
}

/// A stopwatch's id, offering the world's (`SUGGEST_STOPWATCHES`).
pub(super) fn read_known_id(r: &mut Reader) -> Parse<String> {
    let ids: Vec<String> = r.known.map(|k| k.stopwatches.iter().map(|id| short(id)).collect()).unwrap_or_default();
    r.suggest(r.at, ids);
    read_id(r)
}

/// A suggestion for an id: the path alone in `minecraft:`.
pub(super) fn short(id: &str) -> String {
    id.strip_prefix("minecraft:").unwrap_or(id).to_string()
}

impl Server<'_> {
    /// Now, on the stopwatches' clock.
    pub(super) fn stopwatch_now(&self) -> i64 {
        self.stopwatch_clock.unwrap_or_else(current_time)
    }

    pub(super) fn stopwatches_mut(&mut self) -> &mut Stopwatches {
        match self.stopwatches.as_deref_mut() {
            Some(s) => s,
            None => &mut self.own_stopwatches,
        }
    }

    pub(super) fn stopwatches_ref(&self) -> &Stopwatches {
        self.stopwatches.as_deref().unwrap_or(&self.own_stopwatches)
    }

    /// `checkStopwatch`'s lookup: the elapsed seconds, or Java's error.
    pub(super) fn stopwatch_seconds(&self, id: &str) -> Result<f64, String> {
        let now = self.stopwatch_now();
        let watch = self.stopwatches_ref().get(id).ok_or_else(|| format!("Stopwatch '{id}' does not exist"))?;
        Ok(watch.elapsed_seconds(now))
    }

    pub(super) fn stopwatch(&mut self, _source: &Source, cmd: &StopwatchCmd) -> Result<i32, String> {
        let now = self.stopwatch_now();
        match cmd {
            StopwatchCmd::Create(id) => {
                if !self.stopwatches_mut().add(id, Stopwatch::new(now)) {
                    return Err(format!("Stopwatch '{id}' already exists"));
                }
                self.say(format!("Created stopwatch '{id}'"));
                Ok(1)
            }
            StopwatchCmd::Query(id, scale) => {
                let seconds = self.stopwatch_seconds(id)?;
                self.say(format!("Stopwatch '{id}' has run for {}s", java_double(seconds)));
                Ok((seconds * scale) as i32)
            }
            StopwatchCmd::Restart(id) => {
                if !self.stopwatches_mut().restart(id, now) {
                    return Err(format!("Stopwatch '{id}' does not exist"));
                }
                self.say(format!("Restarted stopwatch '{id}'"));
                Ok(1)
            }
            StopwatchCmd::Remove(id) => {
                if !self.stopwatches_mut().remove(id) {
                    return Err(format!("Stopwatch '{id}' does not exist"));
                }
                self.say(format!("Removed stopwatch '{id}'"));
                Ok(1)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopwatch_counts_from_its_start_and_its_save() {
        let mut s = Stopwatches::default();
        assert!(s.add("minecraft:race", Stopwatch::new(1_000)));
        assert!(!s.add("minecraft:race", Stopwatch::new(2_000)), "Java's putIfAbsent");
        assert_eq!(s.get("minecraft:race").unwrap().elapsed_seconds(3_500), 2.5);
        // Saved at 3.5 s: loading starts it again from 2.5 s.
        let text = s.serialize_at(3_500);
        assert_eq!(text, r#"{"minecraft:race":2500}"#);
        let back = Stopwatches::deserialize_at(&text, 100);
        assert_eq!(back.get("minecraft:race").unwrap().elapsed_millis(1_100), 3_500);
        assert!(s.restart("minecraft:race", 9_000));
        assert_eq!(s.get("minecraft:race").unwrap().elapsed_millis(9_250), 250);
        assert!(!s.restart("minecraft:lap", 0));
        assert!(s.remove("minecraft:race") && !s.remove("minecraft:race"));
        assert!(Stopwatches::deserialize_at(r#"{"Bad Id":1,"a:b":"x","ok":5}"#, 0).ids().eq(["minecraft:ok"]));
    }
}
