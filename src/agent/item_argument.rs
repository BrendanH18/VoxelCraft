//! v1.1 Track 5: Java's `ItemArgument` for `/give`: an item id with an
//! optional component list, `stone[can_place_on={blocks:"dirt"}]`, whose
//! values are SNBT (`ItemParser`, `SnbtGrammar`), `!component` taking one
//! of the item's own away. Every component the game's stacks keep is read:
//! `inventory::extra`'s (`lock`, `can_place_on`, `custom_data`, …),
//! `inventory::own`'s (v1.14 Track 6: `attribute_modifiers`,
//! `potion_contents`, `food`, …), `custom_name` and those of [`KEPT`]. Any
//! other component is refused with an error rather than ignored.

use serde_json::{Map, Number, Value};

use crate::commands::stack_nbt;
use crate::inventory::{Stack, StackName};
use crate::item::Item;
use crate::nbt::{self, Tag};

/// Where an item argument ends in `text` (from its start): at the first
/// whitespace outside brackets, braces and quotes.
pub fn token_end(text: &str) -> usize {
    let (mut depth, mut quote, mut escaped) = (0i32, None::<char>, false);
    for (i, c) in text.char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' => quote = Some(c),
            '[' | '{' => depth += 1,
            ']' | '}' => depth -= 1,
            c if c.is_whitespace() && depth <= 0 => return i,
            _ => {}
        }
    }
    text.len()
}

/// Parses `id[components]` into a one-item stack.
pub fn parse(arg: &str) -> Result<Stack, String> {
    let (id, components) = match arg.find('[') {
        Some(i) => {
            let body = arg[i + 1..].strip_suffix(']').ok_or("expected ] after the components")?;
            (&arg[..i], Some(body))
        }
        None => (arg, None),
    };
    // The game's own names first, then Java's ids for what has another one
    // here (`potion`, a potion of water; `leather_helmet`, a leather cap).
    let item = Item::from_name(id)
        .or_else(|| {
            let id = id.trim_start_matches("minecraft:");
            let english = crate::java_registry::registry_names()["items"][id].as_str()?;
            crate::java_registry::item(id, english)
        })
        .ok_or_else(|| format!("unknown item: {id}"))?;
    let stack = Stack::new(item, 1);
    let Some(body) = components else { return Ok(stack) };
    let mut p = Snbt { s: body.as_bytes(), i: 0, depth: 0 };
    let mut patch = Patch::default();
    p.ws();
    while p.i < p.s.len() {
        if p.peek() == Some(b'!') {
            p.i += 1;
            let key = p.key(true)?;
            patch.remove(&key)?;
        } else {
            let key = p.key(true)?;
            p.ws();
            p.expect(b'=')?;
            // ItemParser.readComponent uses TagParser over NbtOps. A JSON
            // intermediate would lose numeric widths and turn arrays into lists.
            let (tag, used) = nbt::parse_prefix(&body[p.i..]).map_err(|e| format!("{key}: {}", e.message))?;
            p.i += used;
            patch.set(&key, Component::Nbt(tag))?;
        }
        p.ws();
        match p.peek() {
            Some(b',') => {
                p.i += 1;
                p.ws();
            }
            None => break,
            _ => return Err("expected , or ] between components".into()),
        }
    }
    patch.apply(stack)
}

/// Dialogs and show_item hovers supply JSON, including whole numbers
/// outside the SNBT int range. Let the caller decide how to show errors.
pub fn display_item(id: &str, components: Option<&Map<String, Value>>) -> Result<Stack, String> {
    let plain = parse(id)?;
    let Some(components) = components else { return Ok(plain) };
    let mut patch = Patch::default();
    for (key, value) in components {
        if let Some(removed) = key.strip_prefix('!') {
            if !value.as_object().is_some_and(Map::is_empty) {
                return Err(format!("Expected an empty object for {key}"));
            }
            patch.remove(&crate::dialog::identifier(removed)?)?;
        } else {
            patch.set(&crate::dialog::identifier(key)?, Component::Json(value))?;
        }
    }
    patch.apply(plain)
}

enum Component<'a> {
    Nbt(Tag),
    Json(&'a Value),
}

#[derive(Default)]
struct Patch {
    name: StackName,
    extra: crate::inventory::extra::Extra,
    kept: Vec<(String, Tag)>,
    // v1.14 Track 6: `inventory::own`'s, `None` for one taken away.
    own: Vec<(&'static str, Option<Value>)>,
}

impl Patch {
    fn remove(&mut self, key: &str) -> Result<(), String> {
        let id = key.trim_start_matches("minecraft:");
        match crate::inventory::own::kind(id) {
            Some(id) => self.own.push((id, None)),
            // The item has none of its own to lose.
            None if crate::inventory::extra::MODELLED.contains(&id) || KEPT.contains(&id) => {}
            None => return Err(format!("removing the {id} component isn't supported here")),
        }
        Ok(())
    }

    fn set(&mut self, key: &str, value: Component<'_>) -> Result<(), String> {
        let id = key.trim_start_matches("minecraft:");
        if id == "custom_name" {
            let text = match value {
                Component::Nbt(t) => crate::text::from_tag(&t),
                Component::Json(v) => crate::text::from_json(v),
            }
            .ok_or("custom_name isn't a text component")?;
            self.name = StackName::styled(&text).ok_or("custom_name is too long")?;
        } else if KEPT.contains(&id) {
            let tag = match value {
                Component::Nbt(t) => t,
                Component::Json(v) => stack_nbt::json_tag(v),
            };
            self.kept.push((id.to_string(), tag));
        } else if let Some(id) = crate::inventory::own::kind(id) {
            let json = match value {
                Component::Nbt(t) => stack_nbt::own_json(id, &t),
                Component::Json(v) => v.clone(),
            };
            self.own.push((id, Some(json)));
        } else {
            let handled = match value {
                Component::Nbt(t) => stack_nbt::read_extra(&mut self.extra, id, &t)?,
                Component::Json(v) => self.extra.set_json(id, v)?,
            };
            if !handled {
                return Err(format!("the {id} component isn't supported here"));
            }
        }
        Ok(())
    }

    fn apply(self, mut stack: Stack) -> Result<Stack, String> {
        stack.name = self.name;
        stack.extra = self.extra.intern();
        if !self.kept.is_empty() {
            stack = with_kept(stack, self.kept)?;
        }
        for (id, value) in self.own {
            stack = stack.with_own(id, value.as_ref())?;
        }
        // `ItemInput.createItemStack`.
        stack.check_size().map_err(|e| format!("Malformed item: {e}"))?;
        Ok(stack)
    }
}

/// v1.10 Track 6: the components besides [`crate::inventory::extra`]'s and
/// [`crate::inventory::own`]'s that `/give` takes, read as `/data` reads
/// them ([`crate::commands::stack_nbt`]).
const KEPT: [&str; 20] = [
    "damage",
    "enchantments",
    "stored_enchantments",
    "repair_cost",
    "dyed_color",
    "lodestone_tracker",
    "map_id",
    "bundle_contents",
    "container",
    "writable_book_content",
    "written_book_content",
    "fireworks",
    "firework_explosion",
    "trim",
    "banner_patterns",
    "base_color",
    "pot_decorations",
    "rabbit/variant",
    "wolf/variant",
    "villager/variant",
];

/// `stack` with `kept`'s components, each of which must come back from the
/// stack's tag (one the game can't hold, or a second payload, is refused).
fn with_kept(stack: Stack, kept: Vec<(String, Tag)>) -> Result<Stack, String> {
    let mut tag = crate::commands::entity_nbt::stack_tag(&stack);
    let mut components = tag.compound("components").cloned().unwrap_or_default();
    let mut required = Vec::new();
    for (k, v) in kept {
        // A component set to its default isn't in the tag.
        let plain = match k.as_str() {
            "damage" | "repair_cost" => v.as_f64() == Some(0.0),
            "enchantments" | "stored_enchantments" => v.as_compound().is_some_and(nbt::Compound::is_empty),
            _ => false,
        };
        components.put(format!("minecraft:{k}"), v);
        if !plain {
            required.push(k);
        }
    }
    tag.put("components", Tag::Compound(components));
    let out = crate::commands::entity_nbt::stack_from_tag(&tag).ok_or("the components aren't valid")?;
    let back = crate::commands::entity_nbt::stack_tag(&out);
    let have = back.compound("components");
    for k in required {
        if !have.is_some_and(|c| c.get(&format!("minecraft:{k}")).is_some()) {
            return Err(format!("the {k} component isn't valid here"));
        }
    }
    Ok(Stack { name: stack.name, extra: stack.extra, ..out })
}

/// v1.4 Track 5: one SNBT value at the start of `text` as JSON, and where it
/// ends (`SnbtGrammar`, which text components are read with).
pub fn snbt(text: &str) -> Result<(Value, usize), String> {
    let mut p = Snbt { s: text.as_bytes(), i: 0, depth: 0 };
    let value = p.value()?;
    Ok((value, p.i))
}

/// A small reader for JSON-based command arguments. Item components use
/// only its keys and separators, with [`nbt::parse_prefix`] for values.
struct Snbt<'a> {
    s: &'a [u8],
    i: usize,
    /// v1.13: the compounds and lists it is in. Each takes some of the
    /// thread's stack, here and wherever the value goes, so a value in
    /// [`crate::nbt::MAX_DEPTH`] of them is refused, as in NBT.
    depth: usize,
}

impl Snbt<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn ws(&mut self) {
        while self.peek().is_some_and(|c| c.is_ascii_whitespace()) {
            self.i += 1;
        }
    }

    fn expect(&mut self, c: u8) -> Result<(), String> {
        if self.peek() == Some(c) {
            self.i += 1;
            Ok(())
        } else {
            Err(format!("expected {}", c as char))
        }
    }

    /// A name: a component id (`colon`: `minecraft:lock`) or a compound
    /// key, which ends at its `:`.
    fn key(&mut self, colon: bool) -> Result<String, String> {
        self.ws();
        match self.peek() {
            Some(b'"' | b'\'') => self.quoted(),
            _ => self.word(colon).ok_or_else(|| "expected a name".to_string()),
        }
    }

    /// An unquoted value; ids may carry their namespace (`minecraft:dirt`).
    fn bare(&mut self) -> Option<String> {
        self.word(true)
    }

    fn word(&mut self, colon: bool) -> Option<String> {
        let start = self.i;
        while self.peek().is_some_and(|c| {
            c.is_ascii_alphanumeric()
                || matches!(c, b'_' | b'-' | b'.' | b'+' | b'#')
                || (colon && matches!(c, b':' | b'/'))
        }) {
            self.i += 1;
        }
        (self.i > start).then(|| String::from_utf8_lossy(&self.s[start..self.i]).into_owned())
    }

    fn quoted(&mut self) -> Result<String, String> {
        let q = self.peek().ok_or("expected a string")?;
        self.i += 1;
        let mut out = Vec::new();
        loop {
            let c = self.peek().ok_or("unterminated string")?;
            self.i += 1;
            match c {
                b'\\' => {
                    let e = self.peek().ok_or("unterminated string")?;
                    self.i += 1;
                    out.push(match e {
                        b'n' => b'\n',
                        b't' => b'\t',
                        e => e,
                    });
                }
                c if c == q => break,
                c => out.push(c),
            }
        }
        String::from_utf8(out).map_err(|_| "invalid text".to_string())
    }

    fn value(&mut self) -> Result<Value, String> {
        self.ws();
        if self.depth >= crate::nbt::MAX_DEPTH {
            return Err("Resulting NBT too deeply nested".into());
        }
        if !matches!(self.peek(), Some(b'{' | b'[')) {
            return self.scalar();
        }
        self.depth += 1;
        let value = self.nested();
        self.depth -= 1;
        value
    }

    /// A compound or a list.
    fn nested(&mut self) -> Result<Value, String> {
        match self.peek() {
            Some(b'{') => {
                self.i += 1;
                let mut map = Map::new();
                self.ws();
                if self.peek() == Some(b'}') {
                    self.i += 1;
                    return Ok(Value::Object(map));
                }
                loop {
                    let k = self.key(false)?;
                    self.ws();
                    self.expect(b':')?;
                    let v = self.value()?;
                    map.insert(k, v);
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b'}') => {
                            self.i += 1;
                            return Ok(Value::Object(map));
                        }
                        _ => return Err("expected , or } in a compound".into()),
                    }
                }
            }
            _ => {
                self.i += 1;
                let mut list = Vec::new();
                self.ws();
                if self.peek() == Some(b']') {
                    self.i += 1;
                    return Ok(Value::Array(list));
                }
                loop {
                    list.push(self.value()?);
                    self.ws();
                    match self.peek() {
                        Some(b',') => self.i += 1,
                        Some(b']') => {
                            self.i += 1;
                            return Ok(Value::Array(list));
                        }
                        _ => return Err("expected , or ] in a list".into()),
                    }
                }
            }
        }
    }

    fn scalar(&mut self) -> Result<Value, String> {
        if let Some(b'"' | b'\'') = self.peek() {
            return self.quoted().map(Value::String);
        }
        let word = self.bare().ok_or("expected a value")?;
        Ok(match word.as_str() {
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            w => number(w).unwrap_or(Value::String(word)),
        })
    }
}

/// An SNBT number (`12`, `3b`, `1.5f`), as JSON.
fn number(w: &str) -> Option<Value> {
    let digits = w.trim_end_matches(['b', 'B', 's', 'S', 'l', 'L', 'f', 'F', 'd', 'D']);
    if let Ok(n) = digits.parse::<i64>() {
        return Some(Value::Number(n.into()));
    }
    digits.parse::<f64>().ok().filter(|f| f.is_finite()).and_then(Number::from_f64).map(Value::Number)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::Block;

    /// v1.8 Track 5: a `custom_name` component keeps its styles through a
    /// save (`stack_to_string`) and a load.
    #[test]
    fn styled_custom_names_keep_their_styles_through_a_save() {
        use crate::text::{GOLD, RED};
        let s = parse(r#"stick[custom_name={text:"Gilded ",color:"gold",bold:true,extra:[{text:"Rod",color:"red"}]}]"#)
            .unwrap();
        assert_eq!(s.name.as_str(), Some("Gilded Rod"));
        let name = s.name.text().unwrap();
        assert_eq!((name.style_at(0).color, name.style_at(0).bold), (Some(GOLD), Some(true)));
        assert_eq!((name.style_at(7).color, name.style_at(7).bold), (Some(RED), Some(true)));
        let saved = crate::inventory::stack_to_string(Some(s));
        let loaded = crate::inventory::stack_from_str(&saved).unwrap().unwrap();
        assert_eq!(loaded.name, s.name);
        assert_eq!(loaded.name.text(), Some(name.clone()));
        assert!(loaded.stacks_with(&s));
        // A plain name saves as before, and differs from the styled one.
        let plain = parse(r#"stick[custom_name="Gilded Rod"]"#).unwrap();
        assert_ne!(plain.name, s.name);
        assert!(!plain.name.text().unwrap().is_styled());
    }

    /// v1.13: what is nested too deeply is an error, for an item, a text
    /// and a dialog alike, and not the end of the thread's stack. The
    /// deepest value there can be goes all the way into an item and its save.
    #[test]
    fn values_nested_too_deeply_are_refused() {
        const MOST: usize = crate::nbt::MAX_DEPTH - 1;
        let lists = |n: usize| format!("{}1{}", "[".repeat(n), "]".repeat(n));
        let compounds = |n: usize| format!("{}1{}", "{a:".repeat(n), "}".repeat(n));
        let run = move || {
            for nested in [&lists as &dyn Fn(usize) -> String, &compounds] {
                assert!(snbt(&nested(MOST)).is_ok());
                for n in [MOST + 1, 30_000, 1_000_000] {
                    assert_eq!(snbt(&nested(n)).unwrap_err(), "Resulting NBT too deeply nested");
                }
            }
            let item = |n: usize| parse(&format!("stone[custom_data={{a:{}}}]", lists(n)));
            let deep = item(MOST - 1).unwrap();
            let saved = crate::inventory::stack_to_string(Some(deep));
            assert_eq!(crate::inventory::stack_from_str(&saved).unwrap(), Some(deep));
            assert!(item(MOST).is_err());
            let text = snbt(&lists(MOST).replace('1', "words")).unwrap().0;
            assert_eq!(crate::text::from_json(&text).unwrap().as_str(), "words");
        };
        // Half of what the main thread has.
        std::thread::Builder::new().stack_size(4 << 20).spawn(run).unwrap().join().unwrap();
    }

    #[test]
    fn items_take_java_components() {
        let s = parse(r#"minecraft:chest[custom_name="Loot",lock={items:"minecraft:stick",components:{"minecraft:custom_name":"Key"}}]"#)
            .unwrap();
        assert_eq!(s.item, Item::from_block(Block::CHEST));
        assert_eq!(s.name.as_str(), Some("Loot"));
        let lock = s.extra.unwrap().lock.clone().unwrap();
        assert_eq!(lock.items.as_deref(), Some(&["minecraft:stick".to_owned()][..]));
        assert_eq!(lock.custom_name.as_deref(), Some("Key"));
        let s = parse(r#"stone[can_place_on=[{blocks:"dirt"},{blocks:["stone","grass_block"]}], can_break={blocks:'#minecraft:logs'}]"#).unwrap();
        let e = s.extra.unwrap();
        assert!(e.can_place_on.as_ref().unwrap().test(Block::DIRT));
        assert!(e.can_break.as_ref().unwrap().test(Block::LOG));
        let head = parse(r#"player_head[profile={name:"Alex"},note_block_sound="entity.pig.ambient"]"#).unwrap();
        assert_eq!(head.display_name(), "Alex's head");
        assert_eq!(head.extra.unwrap().note_block_sound.as_deref(), Some("minecraft:entity.pig.ambient"));
        assert_eq!(parse("dirt").unwrap(), Stack::new(Block::DIRT, 1));
    }

    #[test]
    fn unknown_or_unsupported_components_are_errors() {
        assert!(parse("stone[kinetic_weapon={}]").is_err());
        assert!(parse("stone[!kinetic_weapon]").is_err());
        assert!(parse("stone[!can_break]").is_ok());
        // v1.10 Track 6: `state`, `nbt` and the component matchers are read.
        assert!(parse(r#"stone[can_place_on={blocks:"dirt",state:{snowy:"true"}}]"#).is_ok());
        assert!(parse(r#"stone[can_place_on={blocks:"dirt",flavour:"sweet"}]"#).is_err());
        assert!(parse(r#"stone[can_place_on={blocks:"dirt",state:{snowy:[1]}}]"#).is_err());
        assert!(parse(r#"stone[can_place_on={predicates:{"minecraft:moon":{}}}]"#).is_err());
        assert!(parse("stone[can_place_on={blocks:\"dirt\"}").is_err());
        assert!(parse("nonsense[custom_name=\"x\"]").is_err());
    }

    /// v1.10 Track 6 (ENV-01b): a block predicate's `state` and `nbt`
    /// test the block and its block entity; `components` and `predicates`
    /// are kept and saved but, as in Java's Adventure test, not read.
    #[test]
    fn block_predicates_take_state_nbt_and_components() {
        let s = parse(
            r#"stone[can_break={blocks:"oak_log",state:{axis:"y"}},can_place_on=[{blocks:"chest",nbt:"{CustomName:\"Vault\"}"},{blocks:"dirt",components:{"minecraft:custom_name":"x"},predicates:{"minecraft:damage":{}}}]]"#,
        )
        .unwrap();
        let e = s.extra.unwrap();
        let brk = e.can_break.clone().unwrap();
        let place = e.can_place_on.clone().unwrap();
        let log_axis = |axis: &str| {
            (0..=u16::MAX)
                .map(Block)
                .find(|&b| {
                    crate::commands::blocks::state_java_id(b) == Some("oak_log")
                        && crate::commands::blocks::properties(b).iter().any(|(k, v)| *k == "axis" && *v == axis)
                })
                .unwrap()
        };
        assert!(brk.test(log_axis("y")));
        assert!(!brk.test(log_axis("x")));
        // `nbt` needs the block entity's data.
        let crate::nbt::Tag::Compound(named) = crate::nbt::parse(r#"{CustomName:"Vault",x:0}"#).unwrap() else {
            unreachable!()
        };
        assert!(place.0[0].matches_with(Block::CHEST, Some(named.clone())));
        assert!(!place.0[0].matches_with(Block::CHEST, None));
        assert!(!place.0[0].matches_with(Block::DIRT, Some(named)));
        // Component matchers aren't part of the Adventure test.
        assert!(place.test(Block::DIRT));
        // Saved and read back the same.
        let saved = crate::inventory::stack_to_string(Some(s));
        let loaded = crate::inventory::stack_from_str(&saved).unwrap().unwrap();
        assert_eq!(loaded.extra, s.extra);
    }

    /// v1.10 Track 6: a lock's item predicate takes an item tag.
    #[test]
    fn locks_take_item_tags() {
        let s = parse(r##"chest[lock={items:"#minecraft:logs"}]"##).unwrap();
        let lock = s.extra.unwrap().lock.clone().unwrap();
        assert!(lock.test(Some(&Stack::new(Block::LOG, 1))));
        assert!(!lock.test(Some(&Stack::new(Block::DIRT, 1))));
        assert!(parse(r##"chest[lock={items:"#minecraft:no_such_tag"}]"##).is_err());
    }

    #[test]
    fn the_argument_ends_at_whitespace_outside_brackets() {
        let text = r#"chest[custom_name="My chest", lock={}] 4"#;
        let end = token_end(text);
        assert_eq!(&text[end..], " 4");
    }
}
