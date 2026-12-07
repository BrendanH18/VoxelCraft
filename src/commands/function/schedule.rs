//! `/schedule`'s queue (Java 26.3 `TimerQueue` with `FunctionCallback` and
//! `FunctionTagCallback`), saved with the world in the shape of Java's
//! `scheduled_events` saved data.

use std::collections::BTreeSet;

use crate::nbt::{self, Compound, Tag};

/// What an event runs when its time comes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Callback {
    /// `minecraft:function`.
    Function(String),
    /// `minecraft:function_tag`.
    Tag(String),
}

/// `TimerQueue.Event`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub trigger_time: i64,
    sequence: u64,
    /// The schedule's id: the function's, or `#` and the tag's.
    pub id: String,
    pub callback: Callback,
}

/// `TimerQueue`: events in order of time, then of scheduling.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Schedule {
    queue: Vec<Event>,
    sequence: u64,
    /// The `events` table: one event per id and time. Java removes a fired
    /// event's row at the current tick, so a late event's row stays.
    rows: BTreeSet<(String, i64)>,
}

impl Schedule {
    /// `TimerQueue.schedule`: nothing when the id already has an event at
    /// that time.
    pub fn schedule(&mut self, id: &str, time: i64, callback: Callback) {
        if !self.rows.insert((id.to_string(), time)) {
            return;
        }
        self.sequence += 1;
        let event = Event { trigger_time: time, sequence: self.sequence, id: id.to_string(), callback };
        let at = self.queue.partition_point(|e| (e.trigger_time, e.sequence) < (time, event.sequence));
        self.queue.insert(at, event);
    }

    /// `TimerQueue.remove`: how many of the id's events there were.
    pub fn remove(&mut self, id: &str) -> usize {
        let rows: Vec<(String, i64)> = self.rows.iter().filter(|(i, _)| i == id).cloned().collect();
        for row in &rows {
            self.rows.remove(row);
            self.queue.retain(|e| !(e.id == row.0 && e.trigger_time == row.1));
        }
        rows.len()
    }

    /// `getEventsIds`.
    pub fn ids(&self) -> impl Iterator<Item = &str> {
        let mut ids: Vec<&str> = self.rows.iter().map(|(id, _)| id.as_str()).collect();
        ids.dedup();
        ids.into_iter()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    pub fn events(&self) -> &[Event] {
        &self.queue
    }

    /// The next event due by `now` (`TimerQueue.tick`'s loop), taken out.
    pub fn pop_due(&mut self, now: i64) -> Option<Event> {
        if self.queue.first().is_none_or(|e| e.trigger_time > now) {
            return None;
        }
        let event = self.queue.remove(0);
        self.rows.remove(&(event.id.clone(), now));
        Some(event)
    }

    /// `TimerQueue.Packed`'s codec, as SNBT:
    /// `{events:[{trigger_time:…L,id:"…",callback:{type:"minecraft:function",id:"…"}}]}`.
    pub fn serialize(&self) -> String {
        let events = self
            .queue
            .iter()
            .map(|e| {
                let (kind, id) = match &e.callback {
                    Callback::Function(id) => ("minecraft:function", id),
                    Callback::Tag(id) => ("minecraft:function_tag", id),
                };
                let mut callback = Compound::new();
                callback.put("type", Tag::string(kind));
                callback.put("id", Tag::string(id.clone()));
                let mut event = Compound::new();
                event.put("trigger_time", Tag::Long(e.trigger_time));
                event.put("id", Tag::string(e.id.clone()));
                event.put("callback", Tag::Compound(callback));
                Tag::Compound(event)
            })
            .collect();
        let mut root = Compound::new();
        root.put("events", Tag::List(events));
        Tag::Compound(root).to_snbt()
    }

    /// Reads [`Schedule::serialize`]: the events scheduled again in their
    /// saved order (`new TimerQueue(packed)`); unreadable events are
    /// dropped.
    pub fn deserialize(text: &str) -> Self {
        let mut out = Self::default();
        let Ok(Tag::Compound(root)) = nbt::parse(text) else { return out };
        for e in root.list("events").unwrap_or_default() {
            let Some(e) = e.as_compound() else { continue };
            let (Some(time), Some(id), Some(cb)) =
                (e.get("trigger_time").and_then(Tag::as_i64), e.string("id"), e.compound("callback"))
            else {
                continue;
            };
            let Some(target) = cb.string("id").map(str::to_string) else { continue };
            let callback = match cb.string("type") {
                Some("minecraft:function" | "function") => Callback::Function(target),
                Some("minecraft:function_tag" | "function_tag") => Callback::Tag(target),
                _ => continue,
            };
            out.schedule(id, time, callback);
        }
        out
    }
}
