//! v1.1 Track 5: Java's `ItemArgument` for `/give`: an item id with an
//! optional component list, `stone[can_place_on={blocks:"dirt"}]`, whose
//! values are SNBT (`ItemParser`, `SnbtGrammar`). Commands are the only way
//! Java's items get `lock`, `can_place_on`, `can_break`, `profile` or
//! `note_block_sound`; `custom_name` is also read. Any other component is
//! refused with an error rather than ignored.

use serde_json::{Map, Number, Value};

use crate::inventory::{Stack, StackName};
use crate::item::Item;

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
    let item = Item::from_name(id).ok_or_else(|| format!("unknown item: {id}"))?;
    let mut stack = Stack::new(item, 1);
    let Some(body) = components else { return Ok(stack) };
    let mut p = Snbt { s: body.as_bytes(), i: 0 };
    let mut extra = crate::inventory::extra::Extra::default();
    p.ws();
    while p.i < p.s.len() {
        if p.peek() == Some(b'!') {
            return Err("removing components isn't supported".into());
        }
        let key = p.key(true)?;
        p.ws();
        p.expect(b'=')?;
        let value = p.value()?;
        match key.trim_start_matches("minecraft:") {
            // v1.8 Track 5: any text component, styles kept.
            "custom_name" => {
                let text = crate::text::from_json(&value).ok_or("custom_name isn't a text component")?;
                stack.name = StackName::styled(&text).ok_or("custom_name is too long")?;
            }
            other => {
                if !extra.set_json(other, &value)? {
                    return Err(format!("the {other} component isn't supported here"));
                }
            }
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
    stack.extra = extra.intern();
    Ok(stack)
}

/// v1.4 Track 5: one SNBT value at the start of `text` as JSON, and where it
/// ends (`SnbtGrammar`, which text components are read with).
pub fn snbt(text: &str) -> Result<(Value, usize), String> {
    let mut p = Snbt { s: text.as_bytes(), i: 0 };
    let value = p.value()?;
    Ok((value, p.i))
}

/// A small SNBT reader: compounds, lists, quoted and unquoted strings,
/// numbers (suffixes dropped) and booleans, as JSON.
struct Snbt<'a> {
    s: &'a [u8],
    i: usize,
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
            c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.' | b'+' | b'#') || (colon && c == b':')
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
            Some(b'[') => {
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
            Some(b'"' | b'\'') => self.quoted().map(Value::String),
            _ => {
                let word = self.bare().ok_or("expected a value")?;
                Ok(match word.as_str() {
                    "true" => Value::Bool(true),
                    "false" => Value::Bool(false),
                    w => number(w).unwrap_or(Value::String(word)),
                })
            }
        }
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
        assert!(parse("stone[damage=3]").is_err());
        assert!(parse("stone[!can_break]").is_err());
        assert!(parse(r#"stone[can_place_on={blocks:"dirt",state:{snowy:"true"}}]"#).is_err());
        assert!(parse("stone[can_place_on={blocks:\"dirt\"}").is_err());
        assert!(parse("nonsense[custom_name=\"x\"]").is_err());
    }

    #[test]
    fn the_argument_ends_at_whitespace_outside_brackets() {
        let text = r#"chest[custom_name="My chest", lock={}] 4"#;
        let end = token_end(text);
        assert_eq!(&text[end..], " 4");
    }
}
