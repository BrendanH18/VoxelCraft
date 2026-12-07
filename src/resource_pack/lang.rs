//! Language files (`ClientLanguage.loadFrom`, `LanguageManager`): every
//! namespace's `lang/en_us.json` from the selected packs, bottom first,
//! each key over the ones below it. The game's own strings are the
//! built-in pack's, so a pack's text replaces them only for the keys the
//! game looks up here ([`text`]), and the built-in pack placed above a
//! pack masks that pack's text.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::{Arc, LazyLock, RwLock};

use serde_json::Value;

use super::stack::{Found, Stack};

/// The language every pack is read in. The game has no Language screen,
/// so English (US), Java's default and fallback, is the only one.
pub const CODE: &str = "en_us";

static ACTIVE: LazyLock<RwLock<Arc<HashMap<String, String>>>> = LazyLock::new(Default::default);

/// `Language.loadFromJson`: an object of keys to text (numbers and
/// booleans read as their text). `%d` and `%f` placeholders become `%s`
/// (`UNSUPPORTED_FORMAT_PATTERN`). A value that is an object or a list
/// makes Gson's `convertToString` throw; Java keeps the keys read before
/// it, and as the JSON reader here doesn't keep the file's order, the
/// whole file is left out instead.
pub fn read_json(bytes: &[u8], into: &mut HashMap<String, String>) -> Result<(), String> {
    let json: Value = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    let obj = json.as_object().ok_or("a language file is an object")?;
    let mut read = Vec::with_capacity(obj.len());
    for (key, v) in obj {
        let text = match v {
            Value::String(s) => s.clone(),
            Value::Number(n) => n.to_string(),
            Value::Bool(b) => b.to_string(),
            _ => return Err(format!("Expected {key} to be a string")),
        };
        read.push((key.clone(), unsupported_formats(&text)));
    }
    into.extend(read);
    Ok(())
}

/// `%(\d+\$)?[\d.]*[df]` replaced with `%$1s`.
fn unsupported_formats(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let mut j = i + 1;
            let digits = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let arg = if j > digits && j < b.len() && b[j] == b'$' {
                j += 1;
                Some(&s[i + 1..j])
            } else {
                j = digits;
                None
            };
            let mut k = j;
            while k < b.len() && (b[k].is_ascii_digit() || b[k] == b'.') {
                k += 1;
            }
            if k < b.len() && (b[k] == b'd' || b[k] == b'f') {
                out.push('%');
                out.push_str(arg.unwrap_or(""));
                out.push('s');
                i = k + 1;
                continue;
            }
        }
        let c = s[i..].chars().next().unwrap();
        out.push(c);
        i += c.len_utf8();
    }
    out
}

/// The packs' text for [`CODE`], merged bottom first. The built-in pack
/// holds every key the game knows, so it drops the text of the packs
/// below it.
pub fn load(stack: &Stack) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let path = format!("lang/{CODE}.json");
    for ns in stack.namespaces() {
        for found in stack.stack(&ns, &path) {
            match found {
                Found::Vanilla => out.clear(),
                Found::Pack { id, bytes } => {
                    if let Err(e) = read_json(&bytes, &mut out) {
                        log::warn!("Failed to load translations for {CODE} from pack {id}: {e}");
                    }
                }
            }
        }
    }
    out
}

/// Makes `table` the text the game shows.
pub fn set(table: HashMap<String, String>) {
    *ACTIVE.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(table);
}

/// The packs' text for `key`, if any pack has it.
pub fn get(key: &str) -> Option<String> {
    let table = ACTIVE.read().unwrap_or_else(|e| e.into_inner());
    table.get(key).cloned()
}

/// Whether any pack supplies text.
pub fn any() -> bool {
    !ACTIVE.read().unwrap_or_else(|e| e.into_inner()).is_empty()
}

/// `key`'s text: a pack's, or the game's own `english`.
pub fn text<'a>(key: &str, english: &'a str) -> Cow<'a, str> {
    match get(key) {
        Some(t) => Cow::Owned(t),
        None => Cow::Borrowed(english),
    }
}

/// The translation key of an item's name (`Item.getDescriptionId`):
/// `block.minecraft.<id>` for a block's item, `item.minecraft.<id>`
/// otherwise, from the registry fixture's Java ids.
pub fn item_key(item: crate::item::Item) -> Option<&'static str> {
    static KEYS: LazyLock<HashMap<crate::item::Item, String>> = LazyLock::new(|| {
        let names = crate::java_registry::registry_names();
        let mut out = HashMap::new();
        for (section, prefix) in [("items", "item"), ("blocks", "block")] {
            for (id, english) in names[section].as_object().into_iter().flatten() {
                let Some(english) = english.as_str() else { continue };
                if let Some(item) = crate::java_registry::item(id, english) {
                    out.insert(item, format!("{prefix}.minecraft.{id}"));
                }
            }
        }
        out
    });
    KEYS.get(&item).map(String::as_str)
}

/// A stack's name as the tooltip and hotbar show it: a pack's text for
/// the item's own name, else `capitalized` (the game's English, or the
/// stack's custom name).
pub fn stack_title(stack: &crate::inventory::Stack, capitalized: String) -> String {
    if !any() || stack.display_name() != stack.item.name() {
        return capitalized;
    }
    item_key(stack.item).and_then(get).unwrap_or(capitalized)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_files_read_as_java_reads_them() {
        let mut m = HashMap::new();
        read_json(br#"{"a":"Hello %d and %2$.1f%%","b":3,"c":true}"#, &mut m).unwrap();
        assert_eq!(m["a"], "Hello %s and %2$s%%");
        assert_eq!((m["b"].as_str(), m["c"].as_str()), ("3", "true"));
        assert!(read_json(br#"{"x":"never","y":{"z":1}}"#, &mut m).is_err());
        assert!(!m.contains_key("x"));
        assert!(read_json(b"[1]", &mut m).is_err());
    }
}
