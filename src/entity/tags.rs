//! v1.4 Track 5: an entity's command tags (Java's `Entity.tags`, the saved
//! `Tags` list `/tag` edits and the `tag=` selector reads).
//!
//! Most entities have none and several entity types are plain `Copy` data,
//! so a set is one interned handle: the sorted words live for the session,
//! as stack names do, and equal sets are equal handles.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

/// `Entity.MAX_ENTITY_TAG_COUNT`.
pub const MAX: usize = 1024;

/// The length lives with the interned set. A single pointer on each
/// entity leaves room for its map flags and name in the same space.
#[derive(Debug, PartialEq)]
struct Set(Box<[&'static str]>);

/// A set of tags, in order.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Tags(Option<&'static Set>);

/// `StringArgumentType.word`'s characters, which keep a tag apart from the
/// separators of the saved lists.
pub fn valid(word: &str) -> bool {
    !word.is_empty() && word.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'+'))
}

#[derive(Default)]
struct Interned {
    words: HashSet<&'static str>,
    /// By the words with commas between.
    sets: HashMap<String, &'static Set>,
}

impl Tags {
    fn intern(mut words: Vec<&str>) -> Self {
        words.sort_unstable();
        words.dedup();
        if words.is_empty() {
            return Self(None);
        }
        static INTERNED: OnceLock<Mutex<Interned>> = OnceLock::new();
        let mut table = INTERNED.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        let key = words.join(",");
        if let Some(&set) = table.sets.get(&key) {
            return Self(Some(set));
        }
        // Each word's place in the set, and at worst the word itself.
        crate::interned::keep(2 * key.len() + 16 * words.len() + size_of::<Set>());
        let set: Vec<&'static str> = words
            .into_iter()
            .map(|w| match table.words.get(w) {
                Some(&known) => known,
                None => {
                    let word: &'static str = Box::leak(w.to_owned().into_boxed_str());
                    table.words.insert(word);
                    word
                }
            })
            .collect();
        let set: &'static Set = Box::leak(Box::new(Set(set.into_boxed_slice())));
        table.sets.insert(key, set);
        Self(Some(set))
    }

    fn words(self) -> &'static [&'static str] {
        self.0.map_or(&[], |set| &set.0)
    }

    pub fn iter(self) -> impl Iterator<Item = &'static str> {
        self.words().iter().copied()
    }

    pub fn len(self) -> usize {
        self.words().len()
    }

    pub fn is_empty(self) -> bool {
        self.0.is_none()
    }

    pub fn has(self, tag: &str) -> bool {
        self.words().binary_search_by(|t| (*t).cmp(tag)).is_ok()
    }

    /// `Entity.addTag`: whether the tag was new and there was room.
    pub fn add(&mut self, tag: &str) -> bool {
        if !valid(tag) || self.len() >= MAX || self.has(tag) {
            return false;
        }
        let mut words: Vec<&str> = self.iter().collect();
        words.push(tag);
        *self = Self::intern(words);
        true
    }

    /// What [`Tags::add`] of each word in turn makes, without keeping every
    /// set on the way.
    pub fn of<'a>(words: impl Iterator<Item = &'a str>) -> Self {
        let mut seen = HashSet::new();
        Self::intern(words.filter(|w| valid(w) && seen.insert(*w)).take(MAX).collect())
    }

    /// `Entity.removeTag`: whether it was there.
    pub fn remove(&mut self, tag: &str) -> bool {
        if !self.has(tag) {
            return false;
        }
        *self = Self::intern(self.iter().filter(|t| *t != tag).collect());
        true
    }

    /// The saved form: the words with commas between.
    pub fn serialize(self) -> String {
        self.words().join(",")
    }

    /// Reads [`Tags::serialize`], dropping malformed words.
    pub fn deserialize(text: &str) -> Self {
        Self::intern(text.split(',').filter(|w| valid(w)).take(MAX).collect())
    }
}

/// v1.12 Track 6: an entity's tags in its own JSON record (an arrow's,
/// trident's or primed TNT's), as Java's `Entity.saveWithoutId` writes
/// `Tags`; null while it has none.
pub(super) fn save(tags: Tags) -> serde_json::Value {
    if tags.is_empty() { serde_json::Value::Null } else { tags.serialize().into() }
}

/// v1.12 Track 6: reads [`save`]; older records have none.
pub(super) fn saved(v: &serde_json::Value) -> Tags {
    v["tags"].as_str().map(Tags::deserialize).unwrap_or_default()
}

/// Writes the tags of one entity list, an entry per entity in the list's
/// saved order; no key while no entity has any.
pub(super) fn put(props: &mut BTreeMap<String, String>, key: &str, tags: impl Iterator<Item = Tags>) {
    let entries: Vec<String> = tags.map(Tags::serialize).collect();
    if entries.iter().any(|e| !e.is_empty()) {
        props.insert(key.to_string(), entries.join(";"));
    }
}

/// Reads [`put`]'s list: the tags of the entity at each place.
pub(super) fn read(props: &BTreeMap<String, String>, key: &str) -> Vec<Tags> {
    props.get(key).map(|t| t.split(';').map(Tags::deserialize).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tags_are_an_ordered_set_with_javas_limit() {
        let mut t = Tags::default();
        assert!(t.add("b") && t.add("a") && !t.add("a") && !t.add("not valid") && !t.add(""));
        assert_eq!(t.iter().collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(Tags::deserialize(&t.serialize()), t);
        assert!(t.remove("a") && !t.remove("a") && t.remove("b") && t.is_empty());
        let many: Vec<String> = (0..MAX).map(|i| format!("t{i}")).collect();
        let mut full = Tags::deserialize(&many.join(","));
        assert_eq!(full.len(), MAX);
        assert!(!full.add("one_more"));
        // Those that don't count take no place.
        let odd = ["t1", "no good", "", "t1"].into_iter().chain(many.iter().map(String::as_str)).chain(["late"]);
        assert_eq!(Tags::of(odd), full);
        assert!(Tags::of([""].into_iter()).is_empty());
    }
}
