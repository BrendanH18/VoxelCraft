//! NBT as mods read and write it (`world.block_data`, `entity.data` and
//! their setters): JSON, or SNBT text where the tag types matter.
//!
//! JSON has no tag types, so what a mod writes takes the type of what is
//! there already: `{"Health": 5}` stays a float. What isn't there yet gets
//! the type `/data`'s JSON gives it (a whole number is an int, true and false
//! are bytes), which the game reads like any other number. So writing back
//! what was read changes nothing.

use serde_json::{Map, Value};

use super::limits::{DATA_DEPTH, DATA_KEYS};
use crate::commands::stack_nbt::{json_tag, tag_json};
use crate::nbt::{self, Compound, Tag};

/// The data as JSON, or as SNBT text.
pub fn show(data: Compound, snbt: bool) -> Value {
    let tag = Tag::Compound(data);
    if snbt { tag.to_snbt().into() } else { tag_json(&tag) }
}

/// `old` with a mod's change merged in, as `/data merge` does: an object in
/// an object is merged too, and anything else replaces what was there. In
/// JSON null takes the key away.
pub fn merged(old: &Compound, change: &Value) -> Result<Compound, String> {
    match change {
        Value::Object(map) => {
            check(map)?;
            let mut new = old.clone();
            merge(&mut new, map);
            Ok(new)
        }
        _ => {
            let mut new = old.clone();
            new.merge(&read_text(change)?);
            Ok(new)
        }
    }
}

/// Data for something new.
pub fn read(v: &Value) -> Result<Compound, String> {
    match v {
        Value::Object(map) => {
            check(map)?;
            Ok(compound(None, map))
        }
        _ => read_text(v),
    }
}

fn read_text(v: &Value) -> Result<Compound, String> {
    let text = v.as_str().ok_or("must be an object or SNBT text")?;
    match nbt::parse(text) {
        Ok(Tag::Compound(c)) => {
            check_tag(&c, 1)?;
            Ok(c)
        }
        Ok(_) => Err("must be an SNBT compound, {…}".into()),
        Err(e) => Err(format!("isn't valid SNBT: {} (at {})", e.message, e.at)),
    }
}

const TOO_WIDE: &str = "has too many keys in one object";
const TOO_DEEP: &str = "is nested too deeply";

/// JSON's own depth is bounded by its reader.
fn check(map: &Map<String, Value>) -> Result<(), String> {
    fn value(v: &Value, depth: usize) -> Result<(), String> {
        if depth > DATA_DEPTH {
            return Err(TOO_DEEP.into());
        }
        match v {
            Value::Object(o) if o.len() > DATA_KEYS => Err(TOO_WIDE.into()),
            Value::Object(o) => o.values().try_for_each(|v| value(v, depth + 1)),
            Value::Array(a) => a.iter().try_for_each(|v| value(v, depth + 1)),
            _ => Ok(()),
        }
    }
    if map.len() > DATA_KEYS {
        return Err(TOO_WIDE.into());
    }
    map.values().try_for_each(|v| value(v, 1))
}

/// The same for SNBT, which can also write what is no number.
fn check_tag(c: &Compound, depth: usize) -> Result<(), String> {
    fn tag(t: &Tag, depth: usize) -> Result<(), String> {
        match t {
            Tag::Compound(c) => check_tag(c, depth + 1),
            Tag::List(_) if depth > DATA_DEPTH => Err(TOO_DEEP.into()),
            Tag::List(l) => l.iter().try_for_each(|t| tag(t, depth + 1)),
            Tag::Float(n) if !n.is_finite() => Err("has a number that isn't finite".into()),
            Tag::Double(n) if !n.is_finite() => Err("has a number that isn't finite".into()),
            _ => Ok(()),
        }
    }
    if depth > DATA_DEPTH {
        return Err(TOO_DEEP.into());
    }
    if c.len() > DATA_KEYS {
        return Err(TOO_WIDE.into());
    }
    c.iter().try_for_each(|(_, t)| tag(t, depth))
}

/// What JSON shows as null: a number that isn't finite.
fn reads_as_null(t: Option<&Tag>) -> bool {
    match t {
        Some(Tag::Float(n)) => !n.is_finite(),
        Some(Tag::Double(n)) => !n.is_finite(),
        _ => false,
    }
}

fn merge(old: &mut Compound, change: &Map<String, Value>) {
    for (key, v) in change {
        match (old.get_mut(key), v) {
            (Some(Tag::Compound(mine)), Value::Object(theirs)) => merge(mine, theirs),
            (there, Value::Null) => {
                if !reads_as_null(there.as_deref()) {
                    old.remove(key);
                }
            }
            (there, v) => {
                let tag = typed(there.as_deref(), v);
                old.put(key.as_str(), tag);
            }
        }
    }
}

/// A new compound, its types taken from `like`.
fn compound(like: Option<&Compound>, map: &Map<String, Value>) -> Compound {
    let entry = |(key, v): (&String, &Value)| {
        let there = like.and_then(|c| c.get(key));
        match v {
            Value::Null => there.filter(|t| reads_as_null(Some(t))).map(|t| (key.clone(), t.clone())),
            _ => Some((key.clone(), typed(there, v))),
        }
    };
    map.iter().filter_map(entry).collect()
}

/// `v` as a tag of `like`'s type, where it is one.
fn typed(like: Option<&Tag>, v: &Value) -> Tag {
    let whole = || match v {
        Value::Bool(b) => Some(i64::from(*b)),
        _ => v.as_i64(),
    };
    let tag = match (like, v) {
        (Some(Tag::Byte(_)), _) => whole().and_then(|n| n.try_into().ok()).map(Tag::Byte),
        (Some(Tag::Short(_)), _) => whole().and_then(|n| n.try_into().ok()).map(Tag::Short),
        (Some(Tag::Int(_)), _) => whole().and_then(|n| n.try_into().ok()).map(Tag::Int),
        (Some(Tag::Long(_)), _) => whole().map(Tag::Long),
        (Some(Tag::Float(old)), Value::Null) => (!old.is_finite()).then_some(Tag::Float(*old)),
        (Some(Tag::Double(old)), Value::Null) => (!old.is_finite()).then_some(Tag::Double(*old)),
        (Some(Tag::Float(_)), _) => v.as_f64().map(|n| n as f32).filter(|n| n.is_finite()).map(Tag::Float),
        (Some(Tag::Double(_)), _) => v.as_f64().map(Tag::Double),
        (Some(Tag::Compound(c)), Value::Object(map)) => Some(Tag::Compound(compound(Some(c), map))),
        (None, Value::Object(map)) => Some(Tag::Compound(compound(None, map))),
        (Some(Tag::List(l)), Value::Array(a)) => {
            // Lists hold one kind of thing: a new entry is like the first.
            Some(Tag::List(a.iter().enumerate().map(|(i, v)| typed(l.get(i).or(l.first()), v)).collect()))
        }
        (None, Value::Array(a)) => Some(Tag::List(a.iter().map(|v| typed(None, v)).collect())),
        (Some(Tag::ByteArray(_)), Value::Array(a)) => array(a).map(Tag::ByteArray),
        (Some(Tag::IntArray(_)), Value::Array(a)) => array(a).map(Tag::IntArray),
        (Some(Tag::LongArray(_)), Value::Array(a)) => array(a).map(Tag::LongArray),
        _ => None,
    };
    tag.unwrap_or_else(|| match (like, v) {
        // It is another kind of thing than what was there.
        (Some(_), Value::Object(_) | Value::Array(_)) => typed(None, v),
        _ => json_tag(v),
    })
}

fn array<T: TryFrom<i64>>(a: &[Value]) -> Option<Vec<T>> {
    a.iter().map(|v| v.as_i64().and_then(|n| n.try_into().ok())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn snbt(text: &str) -> Compound {
        match nbt::parse(text) {
            Ok(Tag::Compound(c)) => c,
            other => panic!("{text}: {other:?}"),
        }
    }

    const EVERYTHING: &str = "{b:1b,s:2s,i:3,l:4L,f:0.1f,d:0.5d,t:'text',n:{x:1b,y:[1.5f,2.0f]},e:[],\
        list:[{Slot:0b,count:1},{Slot:1b,count:2}],ba:[B;1b,-1b],ia:[I;1,2],la:[L;1L,9007199254740993L],\
        big:9007199254740993L,whole:5.0d,none:{}}";

    /// Writing back what was read gives the same tags, whichever way.
    #[test]
    fn what_was_read_writes_back_the_same() {
        let data = snbt(EVERYTHING);
        let read = show(data.clone(), false);
        assert_eq!(merged(&data, &read), Ok(data.clone()));
        // Many languages write 5.0 as 5.
        let mut plain = read.clone();
        plain["whole"] = json!(5);
        assert_eq!(merged(&data, &plain), Ok(data.clone()));
        assert_eq!(merged(&data, &show(data.clone(), true)), Ok(data));
        // Even a number JSON hasn't got.
        let mut odd = Compound::new();
        odd.put("f", Tag::Float(f32::NAN));
        odd.put("in", Tag::List(vec![Tag::Double(f64::INFINITY)]));
        let shown = show(odd.clone(), false);
        assert_eq!(shown, json!({"f": null, "in": [null]}));
        assert_eq!(merged(&odd, &shown), Ok(odd));
    }

    #[test]
    fn a_change_keeps_the_types_and_merges_objects() {
        let data = snbt(EVERYTHING);
        let change = json!({"b": true, "s": 7, "f": 2, "n": {"x": 0}, "ia": [5], "t": "new", "new": {"a": [1, true]}});
        let new = merged(&data, &change).unwrap();
        assert_eq!(new.get("b"), Some(&Tag::Byte(1)));
        assert_eq!(new.get("s"), Some(&Tag::Short(7)));
        assert_eq!(new.get("f"), Some(&Tag::Float(2.0)));
        assert_eq!(new.get("ia"), Some(&Tag::IntArray(vec![5])));
        assert_eq!(new.get("n"), Some(&Tag::Compound(snbt("{x:0b,y:[1.5f,2.0f]}"))));
        assert_eq!(new.get("new"), Some(&Tag::Compound(snbt("{a:[1,1b]}"))));
        // A list is replaced, and its new entries are like the old ones.
        let longer = json!({"list": [{"Slot": 5, "count": 1}, {"Slot": 6}, {"Slot": 7}]});
        let new = merged(&data, &longer).unwrap();
        assert_eq!(new.get("list"), snbt("{l:[{Slot:5b,count:1},{Slot:6b},{Slot:7b}]}").get("l"));
        // What doesn't fit the type gets its own.
        let new = merged(&data, &json!({"b": 300, "f": "text", "ia": ["a"], "n": 4, "list": {"a": 1}})).unwrap();
        assert_eq!(new.get("b"), Some(&Tag::Int(300)));
        assert_eq!(new.get("f"), Some(&Tag::string("text")));
        assert_eq!(new.get("ia"), Some(&Tag::List(vec![Tag::string("a")])));
        assert_eq!(new.get("n"), Some(&Tag::Int(4)));
        assert_eq!(new.get("list"), Some(&Tag::Compound(snbt("{a:1}"))));
    }

    #[test]
    fn null_takes_a_key_away() {
        let data = snbt("{a:1,n:{x:1b,y:2b}}");
        assert_eq!(merged(&data, &json!({"a": null, "n": {"x": null}, "gone": null})), Ok(snbt("{n:{y:2b}}")));
        assert_eq!(read(&json!({"a": null, "b": {"c": null}})), Ok(snbt("{b:{}}")));
    }

    #[test]
    fn hostile_data_is_refused() {
        let empty = Compound::new();
        let wide = |n: usize| (0..n).map(|i| (format!("k{i}"), json!(1))).collect::<Map<_, _>>();
        let wide_text = |n: usize| format!("{{{}}}", (0..n).map(|i| format!("k{i}:1")).collect::<Vec<_>>().join(","));
        let deep = |n: usize| format!("{}1{}", "{a:".repeat(n), "}".repeat(n));
        let lists = |n: usize| format!("{{a:{}{}}}", "[".repeat(n), "]".repeat(n));
        for (bad, says) in [
            (json!(5), "an object or SNBT"),
            (json!([]), "an object or SNBT"),
            (json!("5"), "compound"),
            (json!("{a:"), "isn't valid SNBT"),
            (json!(""), "isn't valid SNBT"),
            (Value::Object(wide(DATA_KEYS + 1)), "too many keys"),
            (json!({"a": [wide(DATA_KEYS + 1)]}), "too many keys"),
            (json!(wide_text(DATA_KEYS + 1)), "too many keys"),
            (json!(wide_text(100_000)), "too many keys"),
            (json!(deep(DATA_DEPTH + 1)), "nested too deeply"),
            (json!(deep(100_000)), ""),
            (json!(lists(DATA_DEPTH + 2)), ""),
            (json!(lists(100_000)), ""),
        ] {
            let error = merged(&empty, &bad).unwrap_err();
            assert!(error.contains(says), "{says}: {error}");
            assert!(read(&bad).is_err());
        }
        assert!(read(&Value::Object(wide(DATA_KEYS))).is_ok());
        assert!(read(&json!(wide_text(DATA_KEYS))).is_ok());
        assert!(read(&json!(deep(DATA_DEPTH))).is_ok());
    }
}
