//! Language files (`ClientLanguage.loadFrom`, `LanguageManager`): every
//! namespace's `lang/en_us.json` from the selected packs, bottom first,
//! each key over the ones below it. The game's own strings are the
//! built-in pack's, so a pack's text replaces them only for the keys the
//! game looks up here ([`text`]), and the built-in pack placed above a
//! pack masks that pack's text.
//!
//! v1.8 Track 4: other languages. The packs' `pack.mcmeta` `language`
//! sections name the languages there are ([`languages`], Java's
//! `LanguageManager.extractLanguages`); the selected one (the `lang`
//! option, [`selected`]) is read over `en_us` when it is one of them
//! (`LanguageManager.onResourceManagerReload`'s language stack). The game
//! ships only English: Java's built-in pack names and holds Mojang's
//! translations, which aren't part of this game, so a language exists
//! only when a selected pack supplies it. A pack holding
//! `lang/<code>.json` without naming `<code>` in a `language` section
//! (Java's built-in list would name it) is listed by its code.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, LazyLock, RwLock};

use serde_json::Value;

use super::stack::{Found, Stack};

/// Java's default and fallback language, the only one the game ships.
pub const CODE: &str = "en_us";

/// `LanguageInfo`: a language's region and name as its pack names them
/// (shown as "name (region)"), and whether its text runs right to left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LanguageInfo {
    pub region: String,
    pub name: String,
    pub bidirectional: bool,
}

impl LanguageInfo {
    /// `LanguageManager.DEFAULT_LANGUAGE`.
    pub fn english() -> LanguageInfo {
        LanguageInfo { region: "US".into(), name: "English".into(), bidirectional: false }
    }

    /// `LanguageInfo.toComponent`: "name (region)". A language known only
    /// by its file has no region and shows its name (the code) alone.
    pub fn title(&self) -> String {
        if self.region.is_empty() { self.name.clone() } else { format!("{} ({})", self.name, self.region) }
    }
}

/// A language code as a pack can name one and a file path can hold it:
/// `LanguageMetadataSection.LANGUAGE_CODE_CODEC`'s 1 to 16 characters,
/// each one an `Identifier` path allows (`lang/<code>.json`).
pub fn valid_code(code: &str) -> bool {
    (1..=16).contains(&code.len())
        && code.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-'))
        && code != "."
        && code != ".."
}

/// A language code small enough to copy, so the game's `Copy` settings
/// can hold the `lang` option. Anything that isn't a [`valid_code`] reads
/// as `en_us`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Code {
    len: u8,
    bytes: [u8; 16],
}

impl Code {
    pub fn new(code: &str) -> Code {
        let code = if valid_code(code) { code } else { CODE };
        let mut bytes = [0; 16];
        bytes[..code.len()].copy_from_slice(code.as_bytes());
        Code { len: code.len() as u8, bytes }
    }

    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.bytes[..usize::from(self.len)]).unwrap_or(CODE)
    }
}

impl Default for Code {
    fn default() -> Self {
        Code::new(CODE)
    }
}

impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

/// One `language` section (`LanguageMetadataSection.CODEC`): codes to
/// `LanguageInfo`s. Any entry that doesn't decode fails the section, as
/// the codec does.
fn section(v: &Value) -> Result<Vec<(String, LanguageInfo)>, String> {
    let obj = v.as_object().ok_or("the language section is an object")?;
    let mut out = Vec::with_capacity(obj.len());
    for (code, info) in obj {
        if !(1..=16).contains(&code.chars().count()) {
            return Err(format!("language code {code:?} is not 1 to 16 characters"));
        }
        let text = |field: &str| match info.get(field).and_then(Value::as_str) {
            Some(s) if !s.is_empty() => Ok(s.to_string()),
            _ => Err(format!("{code}: {field} is a non-empty string")),
        };
        let bidirectional = match info.get("bidirectional") {
            None => false,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err(format!("{code}: bidirectional is a boolean")),
        };
        out.push((code.clone(), LanguageInfo { region: text("region")?, name: text("name")?, bidirectional }));
    }
    Ok(out)
}

/// `LanguageManager.extractLanguages`: every pack's `language` section,
/// bottom first, a code keeping the first pack's entry (`putIfAbsent`);
/// the built-in pack's is English alone. Then the languages the packs
/// hold only as files, named by their codes. Sorted by code, as
/// `getLanguages`' `TreeMap` is.
pub fn languages(stack: &Stack) -> BTreeMap<String, LanguageInfo> {
    let mut out = BTreeMap::new();
    for (id, meta) in stack.metadata() {
        if id == super::repository::VANILLA {
            out.entry(CODE.to_string()).or_insert_with(LanguageInfo::english);
            continue;
        }
        let Some(v) = meta.as_ref().and_then(|m| m.get("language")) else { continue };
        match section(v) {
            Ok(entries) => {
                // A code no file path can hold could never be read.
                for (code, info) in entries.into_iter().filter(|(c, _)| valid_code(c)) {
                    out.entry(code).or_insert(info);
                }
            }
            Err(e) => log::warn!("Unable to parse language metadata section of resourcepack: {id}: {e}"),
        }
    }
    // The game always has its English, wherever the built-in pack is.
    out.entry(CODE.to_string()).or_insert_with(LanguageInfo::english);
    for code in stack.lang_codes() {
        out.entry(code.clone()).or_insert(LanguageInfo { region: String::new(), name: code, bidirectional: false });
    }
    out
}

static SELECTED: LazyLock<RwLock<String>> = LazyLock::new(|| RwLock::new(CODE.to_string()));
static LANGUAGES: LazyLock<RwLock<Arc<BTreeMap<String, LanguageInfo>>>> = LazyLock::new(Default::default);

/// `LanguageManager.setSelected`: the language the next [`load`] reads
/// over English (the `lang` option).
pub fn set_selected(code: &str) {
    *SELECTED.write().unwrap_or_else(|e| e.into_inner()) = Code::new(code).as_str().to_string();
}

/// `LanguageManager.getSelected`.
pub fn selected() -> String {
    SELECTED.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// The languages of the packs last applied (`LanguageManager.getLanguages`).
pub fn available() -> Arc<BTreeMap<String, LanguageInfo>> {
    let known = LANGUAGES.read().unwrap_or_else(|e| e.into_inner()).clone();
    if known.is_empty() {
        return Arc::new(BTreeMap::from([(CODE.to_string(), LanguageInfo::english())]));
    }
    known
}

/// Makes `languages` the ones [`available`] lists.
pub fn set_available(languages: BTreeMap<String, LanguageInfo>) {
    *LANGUAGES.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(languages);
}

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

/// What [`load`] read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    /// The packs' text, the selected language's over English's.
    pub table: HashMap<String, String>,
    /// The languages read, `en_us` first (Java's language stack).
    pub stack: Vec<String>,
    /// `EmptyTranslationsException`: the selected language is one of the
    /// packs' languages but no pack holds a file for it.
    pub empty: Option<String>,
}

/// `LanguageManager.onResourceManagerReload` and `ClientLanguage.loadFrom`:
/// English, then `selected` when it is one of `languages`, each read from
/// every namespace's `lang/<code>.json`, bottom first. The built-in pack
/// holds every key the game knows in English, so it drops the English
/// text the packs below it give the `minecraft` namespace; it has no
/// other language's file, so it masks none of theirs. A selected language without any file reads as
/// English alone and is named in [`Loaded::empty`] (Java shows its
/// "Loading translations failed" screen and keeps the text it had).
pub fn load_selected(stack: &Stack, languages: &BTreeMap<String, LanguageInfo>, selected: &str) -> Loaded {
    let mut out = Loaded { stack: vec![CODE.to_string()], ..Default::default() };
    if selected != CODE && languages.contains_key(selected) {
        out.stack.push(selected.to_string());
    }
    for code in out.stack.clone() {
        let path = format!("lang/{code}.json");
        let mut any = code == CODE;
        for ns in stack.namespaces() {
            for found in stack.stack(&ns, &path) {
                match found {
                    // The game's own text is the `minecraft` namespace's:
                    // another namespace's files are no part of it.
                    Found::Vanilla if code == CODE && ns == "minecraft" => out.table.clear(),
                    Found::Vanilla => {}
                    Found::Pack { id, bytes } => {
                        any = true;
                        if let Err(e) = read_json(&bytes, &mut out.table) {
                            log::warn!("Failed to load translations for {code} from pack {id}: {e}");
                        }
                    }
                }
            }
        }
        if !any {
            log::warn!("Skipped unable to find any translations for {code}");
            out.stack.retain(|c| *c != code);
            out.empty = Some(code);
        }
    }
    out
}

/// The packs' text in the selected language ([`selected`]) over English.
pub fn load(stack: &Stack) -> HashMap<String, String> {
    load_selected(stack, &languages(stack), &selected()).table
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
/// otherwise, from the registry fixture's Java ids. An item that two
/// blocks share (the torches, signs, banners, heads and coral fans) has its
/// own id's key, never the wall block's.
pub fn item_key(item: crate::item::Item) -> Option<&'static str> {
    static KEYS: LazyLock<HashMap<crate::item::Item, String>> = LazyLock::new(|| {
        let names = crate::java_registry::registry_names();
        let mut out = HashMap::new();
        // The items first: what only a block is called names the items this
        // game has and Java doesn't.
        for section in ["items", "blocks"] {
            for (id, english) in names[section].as_object().into_iter().flatten() {
                let Some(english) = english.as_str() else { continue };
                let Some(item) = crate::java_registry::item(id, english) else { continue };
                // `useItemDescriptionPrefix`.
                let own = matches!(id.as_str(), "nether_wart" | "resin_clump" | "wheat");
                let prefix = if own || names["blocks"].get(id).is_none() { "item" } else { "block" };
                out.entry(item).or_insert_with(|| format!("{prefix}.minecraft.{id}"));
            }
        }
        out
    });
    KEYS.get(&item).map(String::as_str)
}

/// v1.13 Track 8: what the language files call a mod's block or item
/// (`block.gems.ruby_ore`, `item.gems.ruby`), where they have a name for it.
pub fn mod_title(item: crate::item::Item) -> Option<String> {
    use crate::mods::content::{block_item_type, item_type};
    let named = |kind: &str, id: &str| get(&format!("{kind}.{}", id.replace([':', '/'], ".")));
    match block_item_type(item) {
        Some(block) => named("block", block.id),
        None => named("item", item_type(item)?.id),
    }
}

/// A stack's name as the tooltip and hotbar show it: a pack's text for
/// the item's own name, else `capitalized` (the game's English, or the
/// stack's custom name).
pub fn stack_title(stack: &crate::inventory::Stack, capitalized: String) -> String {
    // v1.13 Track 8: a mod's item, unless the stack has a name of its own.
    if let Some(title) = crate::mods::content::title(stack.item) {
        let own = stack.display_name() == title;
        return own.then(|| mod_title(stack.item)).flatten().unwrap_or(capitalized);
    }
    // v1.14 Track 6: a loaded crossbow is Java's crossbow.
    let item = stack.item.unloaded();
    if !any() || stack.display_name() != item.name() {
        return capitalized;
    }
    item_key(item).and_then(get).unwrap_or(capitalized)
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

    /// v1.8 Track 4: `LanguageMetadataSection`'s codec and the codes the
    /// `lang` option keeps.
    #[test]
    fn language_sections_and_codes_read_as_java_reads_them() {
        let v = serde_json::json!({
            "xx_yy": {"region": "Testland", "name": "Testish"},
            "rl_rl": {"region": "R", "name": "Right", "bidirectional": true}
        });
        let got = section(&v).unwrap();
        assert_eq!(got.len(), 2);
        let info = &got.iter().find(|(c, _)| c == "xx_yy").unwrap().1;
        assert_eq!(info.title(), "Testish (Testland)");
        assert!(!info.bidirectional && got.iter().any(|(c, i)| c == "rl_rl" && i.bidirectional));
        // An empty name, a missing region or a long code fails the section.
        assert!(section(&serde_json::json!({"a": {"region": "R", "name": ""}})).is_err());
        assert!(section(&serde_json::json!({"a": {"name": "N"}})).is_err());
        assert!(section(&serde_json::json!({"a_code_of_17_char": {"region": "R", "name": "N"}})).is_err());
        assert!(section(&serde_json::json!({"a": {"region": "R", "name": "N", "bidirectional": 1}})).is_err());
        assert_eq!(LanguageInfo::english().title(), "English (US)");
        assert_eq!(LanguageInfo { region: String::new(), name: "fr_fr".into(), bidirectional: false }.title(), "fr_fr");

        assert!(valid_code("en_us") && valid_code("tok") && valid_code("a-b.c_1"));
        assert!(!valid_code("") && !valid_code("EN_US") && !valid_code("a/b") && !valid_code(".."));
        assert!(!valid_code("seventeen_letters"));
        assert_eq!(Code::default().as_str(), "en_us");
        assert_eq!(Code::new("xx_yy").as_str(), "xx_yy");
        assert_eq!(Code::new("../etc").as_str(), "en_us");
        assert_eq!(format!("{:?}", Code::new("xx_yy")), "\"xx_yy\"");
    }

    /// Every item's key is Java 26.4.1's
    /// (`tests/fixtures/java/26.4.1/item_name_keys.json`), those that two
    /// blocks share with the rest. The redstone torch had its wall block's,
    /// and wheat, nether wart, resin clumps and the powder snow bucket had
    /// their block's.
    #[test]
    fn every_item_has_javas_name_key() {
        let keys: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.4.1/item_name_keys.json")).unwrap();
        let names = crate::java_registry::registry_names();
        let (mut checked, mut wrong) = (0, Vec::new());
        for prefix in ["block", "item"] {
            for id in keys[prefix].as_array().unwrap().iter().filter_map(Value::as_str) {
                let english = names["items"][id].as_str().unwrap_or_default();
                let Some(item) = crate::java_registry::item(id, english) else { continue };
                checked += 1;
                let want = format!("{prefix}.minecraft.{id}");
                if item_key(item) != Some(&want) {
                    wrong.push(format!("{want}: {:?}", item_key(item)));
                }
            }
        }
        assert!(wrong.is_empty(), "{} of {checked}: {wrong:#?}", wrong.len());
        assert!(checked > 1500, "{checked}");
        for (name, key) in [
            ("torch", "block.minecraft.torch"),
            ("redstone torch", "block.minecraft.redstone_torch"),
            ("nether wart", "item.minecraft.nether_wart"),
        ] {
            assert_eq!(item_key(crate::item::Item::from_name(name).unwrap()), Some(key));
        }
    }
}
