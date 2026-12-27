//! v1.5 Track 3: Java 26.3's NBT values (`net.minecraft.nbt`) with its SNBT
//! reader (`SnbtGrammar`, `SnbtOperations`, `TagParser`) and printers
//! (`StringTagVisitor`, `TextComponentTagVisitor`).
//!
//! Lists hold any mix of tags, as 26.3's `ListTag` does. A compound keeps
//! its keys in the order they were put; equality ignores that order, as
//! `HashMap` equality does. [`Tag::to_snbt`] sorts keys as
//! `CompoundTag.toString` does, and [`Tag::pretty`] lists them in the order
//! a Java `HashMap` of the same keys iterates, which is what `/data get`
//! prints.
//!
//! The reader follows the 26.3 packrat grammar rule by rule, and reports
//! the first error recorded at the furthest position, as
//! `ErrorCollector.LongestOnly` does. `\N{name}` escapes are refused: the
//! game has no table of Unicode character names. Surrogate escapes must
//! form pairs because a Rust string cannot hold an isolated surrogate.

/// v1.8 Track 6: binary NBT (`NbtIo`).
pub mod binary;

use std::fmt;

/// Deepest nesting `NbtPath.isTooDeep` and the reader accept.
pub const MAX_DEPTH: usize = 512;

#[derive(Clone, Debug)]
pub enum Tag {
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    String(String),
    List(Vec<Tag>),
    Compound(Compound),
    ByteArray(Vec<i8>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl PartialEq for Tag {
    /// Java's `equals`: the same type and value (floats by their bits, as
    /// the records compare them).
    fn eq(&self, other: &Self) -> bool {
        use Tag::*;
        match (self, other) {
            (Byte(a), Byte(b)) => a == b,
            (Short(a), Short(b)) => a == b,
            (Int(a), Int(b)) => a == b,
            (Long(a), Long(b)) => a == b,
            (Float(a), Float(b)) => a.to_bits() == b.to_bits(),
            (Double(a), Double(b)) => a.to_bits() == b.to_bits(),
            (String(a), String(b)) => a == b,
            (List(a), List(b)) => a == b,
            (Compound(a), Compound(b)) => a == b,
            (ByteArray(a), ByteArray(b)) => a == b,
            (IntArray(a), IntArray(b)) => a == b,
            (LongArray(a), LongArray(b)) => a == b,
            _ => false,
        }
    }
}

/// `CompoundTag`: named tags, in the order they were put.
#[derive(Clone, Debug, Default)]
pub struct Compound {
    entries: Vec<(String, Tag)>,
}

impl PartialEq for Compound {
    fn eq(&self, other: &Self) -> bool {
        self.len() == other.len() && self.entries.iter().all(|(k, v)| other.get(k) == Some(v))
    }
}

impl Compound {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, key: &str) -> Option<&Tag> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn get_mut(&mut self, key: &str) -> Option<&mut Tag> {
        self.entries.iter_mut().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn contains(&self, key: &str) -> bool {
        self.get(key).is_some()
    }

    /// `put`: the old value, if there was one. A replaced key keeps its place.
    pub fn put(&mut self, key: impl Into<String>, value: Tag) -> Option<Tag> {
        let key = key.into();
        match self.get_mut(&key) {
            Some(old) => Some(std::mem::replace(old, value)),
            None => {
                self.entries.push((key, value));
                None
            }
        }
    }

    pub fn remove(&mut self, key: &str) -> Option<Tag> {
        let i = self.entries.iter().position(|(k, _)| k == key)?;
        Some(self.entries.remove(i).1)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &Tag)> {
        self.entries.iter().map(|(k, v)| (k.as_str(), v))
    }

    pub(crate) fn iter_mut(&mut self) -> impl Iterator<Item = (&str, &mut Tag)> {
        self.entries.iter_mut().map(|(k, v)| (k.as_str(), v))
    }

    pub fn keys(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(k, _)| k.as_str())
    }

    /// `CompoundTag.merge`: compounds merge into compounds, anything else
    /// replaces.
    pub fn merge(&mut self, other: &Compound) {
        for (key, value) in &other.entries {
            match (self.get_mut(key), value) {
                (Some(Tag::Compound(mine)), Tag::Compound(theirs)) => mine.merge(theirs),
                _ => {
                    self.put(key.clone(), value.clone());
                }
            }
        }
    }

    /// [`Tag::weight`] of the compound.
    pub fn weight(&self) -> u64 {
        1 + self.entries.iter().map(|(k, v)| k.len() as u64 / 16 + v.weight()).sum::<u64>()
    }

    // Typed reads (`getIntOr` and the like): a numeric tag of any type
    // reads as a number, as `ValueInput` reads one.

    pub fn number(&self, key: &str) -> Option<f64> {
        self.get(key).and_then(Tag::as_f64)
    }

    pub fn int(&self, key: &str) -> Option<i32> {
        self.get(key).and_then(Tag::as_i32)
    }

    /// `CompoundTag.getBoolean`: `byteValue() != 0`.
    pub fn boolean(&self, key: &str) -> Option<bool> {
        self.get(key).and_then(Tag::as_i8).map(|n| n != 0)
    }

    pub fn string(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Tag::String(s)) => Some(s),
            _ => None,
        }
    }

    pub fn list(&self, key: &str) -> Option<&[Tag]> {
        match self.get(key) {
            Some(Tag::List(l)) => Some(l),
            _ => None,
        }
    }

    pub fn compound(&self, key: &str) -> Option<&Compound> {
        match self.get(key) {
            Some(Tag::Compound(c)) => Some(c),
            _ => None,
        }
    }

    /// Three doubles (`Vec3.CODEC`).
    pub fn vec3(&self, key: &str) -> Option<[f64; 3]> {
        let l = self.list(key)?;
        if l.len() != 3 {
            return None;
        }
        Some([l[0].as_f64()?, l[1].as_f64()?, l[2].as_f64()?])
    }

    /// Two floats (`Vec2.CODEC`).
    pub fn vec2(&self, key: &str) -> Option<[f32; 2]> {
        let l = self.list(key)?;
        if l.len() != 2 {
            return None;
        }
        Some([l[0].as_f64()? as f32, l[1].as_f64()? as f32])
    }

    /// The text of a text component (`CustomName`, a boss bar's `Name`):
    /// a string, or a compound's `text`.
    pub fn text(&self, key: &str) -> Option<String> {
        match self.get(key)? {
            Tag::String(s) => Some(s.clone()),
            Tag::Compound(c) => c.string("text").map(str::to_string),
            _ => None,
        }
    }
}

impl FromIterator<(String, Tag)> for Compound {
    fn from_iter<I: IntoIterator<Item = (String, Tag)>>(iter: I) -> Self {
        let mut out = Compound::new();
        // v1.13 Track 6: looking through the keys for each new one takes
        // seconds once a mod's or a pack's text has tens of thousands.
        const FEW: usize = 64;
        let mut places = rustc_hash::FxHashMap::default();
        for (k, v) in iter {
            if out.len() < FEW {
                out.put(k, v);
                continue;
            }
            if places.is_empty() {
                places.extend(out.keys().enumerate().map(|(i, k)| (k.to_owned(), i)));
            }
            match places.get(&k) {
                Some(&i) => out.entries[i].1 = v,
                None => {
                    places.insert(k.clone(), out.entries.len());
                    out.entries.push((k, v));
                }
            }
        }
        out
    }
}

impl Tag {
    pub fn bool(b: bool) -> Tag {
        Tag::Byte(i8::from(b))
    }

    pub fn string(s: impl Into<String>) -> Tag {
        Tag::String(s.into())
    }

    pub fn doubles(v: [f64; 3]) -> Tag {
        // Vec3.CODEC writes through NbtOps and DoubleTag.valueOf.
        Tag::List(v.into_iter().map(|d| Tag::Double(if d == 0.0 { 0.0 } else { d })).collect())
    }

    pub fn floats(v: &[f32]) -> Tag {
        // FloatTag.valueOf also interns either zero as +0. A mob looking
        // level has -0 pitch after the axis change. Its Rotation must
        // compare equal when a mod writes the same SNBT back.
        Tag::List(v.iter().map(|&f| Tag::Float(if f == 0.0 { 0.0 } else { f })).collect())
    }

    /// The type's name for messages (`TagType.getName`).
    pub fn type_name(&self) -> &'static str {
        match self {
            Tag::Byte(_) => "BYTE",
            Tag::Short(_) => "SHORT",
            Tag::Int(_) => "INT",
            Tag::Long(_) => "LONG",
            Tag::Float(_) => "FLOAT",
            Tag::Double(_) => "DOUBLE",
            Tag::String(_) => "STRING",
            Tag::List(_) => "LIST",
            Tag::Compound(_) => "COMPOUND",
            Tag::ByteArray(_) => "BYTE[]",
            Tag::IntArray(_) => "INT[]",
            Tag::LongArray(_) => "LONG[]",
        }
    }

    /// `NumericTag`.
    pub fn is_numeric(&self) -> bool {
        matches!(self, Tag::Byte(_) | Tag::Short(_) | Tag::Int(_) | Tag::Long(_) | Tag::Float(_) | Tag::Double(_))
    }

    /// `NumericTag.doubleValue`.
    pub fn as_f64(&self) -> Option<f64> {
        Some(match *self {
            Tag::Byte(n) => f64::from(n),
            Tag::Short(n) => f64::from(n),
            Tag::Int(n) => f64::from(n),
            Tag::Long(n) => n as f64,
            Tag::Float(n) => f64::from(n),
            Tag::Double(n) => n,
            _ => return None,
        })
    }

    /// `NumericTag.longValue`. v1.9 Track 7: Java 26.4's `FloatTag` and
    /// `DoubleTag` round down (`(long) Math.floor`); 26.3's float
    /// truncated toward zero.
    pub fn as_i64(&self) -> Option<i64> {
        Some(match *self {
            Tag::Byte(n) => i64::from(n),
            Tag::Short(n) => i64::from(n),
            Tag::Int(n) => i64::from(n),
            Tag::Long(n) => n,
            Tag::Float(n) => f64::from(n).floor() as i64,
            Tag::Double(n) => n.floor() as i64,
            _ => return None,
        })
    }

    /// `NumericTag.intValue`: a long wraps; a float or double rounds down
    /// and saturates (`(int) Math.floor`).
    pub fn as_i32(&self) -> Option<i32> {
        Some(match *self {
            Tag::Long(n) => n as i32,
            Tag::Float(n) => f64::from(n).floor() as i32,
            Tag::Double(n) => n.floor() as i32,
            _ => self.as_i64()? as i32,
        })
    }

    /// `NumericTag.shortValue`: an int or long wraps; v1.9 Track 7: a
    /// float or double rounds down and saturates (`Shorts.saturatedCast`;
    /// 26.3 wrapped those too).
    pub fn as_i16(&self) -> Option<i16> {
        Some(match *self {
            Tag::Float(_) | Tag::Double(_) => self.as_i64()?.clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16,
            _ => self.as_i64()? as i16,
        })
    }

    /// `NumericTag.byteValue`, as [`Tag::as_i16`] (`SignedBytes.saturatedCast`).
    pub fn as_i8(&self) -> Option<i8> {
        Some(match *self {
            Tag::Float(_) | Tag::Double(_) => self.as_i64()?.clamp(i64::from(i8::MIN), i64::from(i8::MAX)) as i8,
            _ => self.as_i64()? as i8,
        })
    }

    pub fn as_compound(&self) -> Option<&Compound> {
        match self {
            Tag::Compound(c) => Some(c),
            _ => None,
        }
    }

    /// `CollectionTag.size` for lists and arrays.
    pub fn collection_len(&self) -> Option<usize> {
        Some(match self {
            Tag::List(l) => l.len(),
            Tag::ByteArray(a) => a.len(),
            Tag::IntArray(a) => a.len(),
            Tag::LongArray(a) => a.len(),
            _ => return None,
        })
    }

    /// `CollectionTag.get`: an array's element is a new tag.
    pub fn collection_get(&self, i: usize) -> Option<Tag> {
        Some(match self {
            Tag::List(l) => l.get(i)?.clone(),
            Tag::ByteArray(a) => Tag::Byte(*a.get(i)?),
            Tag::IntArray(a) => Tag::Int(*a.get(i)?),
            Tag::LongArray(a) => Tag::Long(*a.get(i)?),
            _ => return None,
        })
    }

    /// `CollectionTag.setTag`: arrays take numbers only.
    pub fn collection_set(&mut self, i: usize, tag: Tag) -> bool {
        match self {
            Tag::List(l) => {
                l[i] = tag;
                true
            }
            Tag::ByteArray(a) => tag.as_i8().map(|n| a[i] = n).is_some(),
            Tag::IntArray(a) => tag.as_i32().map(|n| a[i] = n).is_some(),
            Tag::LongArray(a) => tag.as_i64().map(|n| a[i] = n).is_some(),
            _ => false,
        }
    }

    /// `CollectionTag.addTag`. `None` for an index outside the collection
    /// (`IndexOutOfBoundsException`); `Some(false)` when an array refuses a
    /// value that isn't a number, which it checks first.
    pub fn collection_insert(&mut self, i: i64, tag: Tag) -> Option<bool> {
        let len = self.collection_len()?;
        if !matches!(self, Tag::List(_)) && !tag.is_numeric() {
            return Some(false);
        }
        if i < 0 || i as usize > len {
            return None;
        }
        let i = i as usize;
        Some(match self {
            Tag::List(l) => {
                l.insert(i, tag);
                true
            }
            Tag::ByteArray(a) => tag.as_i8().map(|n| a.insert(i, n)).is_some(),
            Tag::IntArray(a) => tag.as_i32().map(|n| a.insert(i, n)).is_some(),
            Tag::LongArray(a) => tag.as_i64().map(|n| a.insert(i, n)).is_some(),
            _ => false,
        })
    }

    pub fn collection_remove(&mut self, i: usize) {
        match self {
            Tag::List(l) => drop(l.remove(i)),
            Tag::ByteArray(a) => drop(a.remove(i)),
            Tag::IntArray(a) => drop(a.remove(i)),
            Tag::LongArray(a) => drop(a.remove(i)),
            _ => {}
        }
    }

    pub fn collection_clear(&mut self) {
        match self {
            Tag::List(l) => l.clear(),
            Tag::ByteArray(a) => a.clear(),
            Tag::IntArray(a) => a.clear(),
            Tag::LongArray(a) => a.clear(),
            _ => {}
        }
    }

    /// `NbtPath.isTooDeep`.
    pub fn too_deep(&self, depth: usize) -> bool {
        if depth >= MAX_DEPTH {
            return true;
        }
        match self {
            Tag::Compound(c) => c.entries.iter().any(|(_, v)| v.too_deep(depth + 1)),
            Tag::List(l) => l.iter().any(|v| v.too_deep(depth + 1)),
            _ => false,
        }
    }

    /// How many tags this one holds, itself included: what a command
    /// counts as work.
    pub fn weight(&self) -> u64 {
        1 + match self {
            Tag::Compound(c) => c.weight() - 1,
            Tag::List(l) => l.iter().map(Tag::weight).sum(),
            Tag::String(s) => s.len() as u64 / 16,
            Tag::ByteArray(a) => a.len() as u64 / 16,
            Tag::IntArray(a) => a.len() as u64 / 4,
            Tag::LongArray(a) => a.len() as u64 / 2,
            _ => 0,
        }
    }

    /// `StringTagVisitor`: Java's `Tag.toString`, keys sorted.
    pub fn to_snbt(&self) -> String {
        let mut out = String::new();
        write_snbt(self, &mut out);
        out
    }

    /// `NbtUtils.toPrettyComponent`'s text: `TextComponentTagVisitor` with
    /// no indentation, keys in `HashMap` order.
    pub fn pretty(&self) -> String {
        let mut out = String::new();
        write_pretty(self, &mut out, 0);
        out
    }

    /// v1.12 Track 6: [`Tag::pretty`] in `TextComponentTagVisitor`'s
    /// colours: keys aqua, the insides of strings green, numbers gold
    /// with their type letters red, folds grey.
    pub fn pretty_text(&self) -> crate::text::Text {
        let mut out = crate::text::Text::new();
        write_pretty(self, &mut out, 0);
        out
    }
}

impl fmt::Display for Tag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_snbt())
    }
}

impl From<Compound> for Tag {
    fn from(c: Compound) -> Tag {
        Tag::Compound(c)
    }
}

/// `NbtUtils.compareNbt(expected, actual, true)`: everything `expected`
/// has, `actual` has; a list in `expected` needs each of its elements
/// somewhere in `actual`'s.
pub fn matches(expected: &Tag, actual: Option<&Tag>) -> bool {
    let Some(actual) = actual else { return false };
    match (expected, actual) {
        (Tag::Compound(e), Tag::Compound(a)) => {
            a.len() >= e.len() && e.entries.iter().all(|(k, v)| matches(v, a.get(k)))
        }
        (Tag::List(e), Tag::List(a)) => {
            if e.is_empty() {
                return a.is_empty();
            }
            a.len() >= e.len() && e.iter().all(|want| a.iter().any(|have| matches(want, Some(have))))
        }
        _ => expected == actual,
    }
}

// ---- Printing ----------------------------------------------------------------

/// Java's `Double.toString`: the shortest digits that read back, in
/// scientific notation outside 10⁻³ to 10⁷.
pub fn java_double(v: f64) -> String {
    java_number(
        v.is_nan(),
        v.is_infinite() && v > 0.0,
        v.is_infinite(),
        v == 0.0,
        v.is_sign_negative(),
        &format!("{v:e}"),
    )
}

/// Java's `Float.toString`.
pub fn java_float(v: f32) -> String {
    let mut exp = format!("{v:e}");
    // Float.toString considers at least two significant digits. For the
    // smallest subnormals e.g. 1e-45 and 1.4e-45 both read back as 1 bit,
    // but 1.4e-45 is closer. On a tie Java picks the even last digit.
    if let Some((m, _)) = exp.split_once('e') {
        if let Some((_, fraction)) = m.split_once('.') {
            if fraction.as_bytes().last().is_some_and(|n| n % 2 == 1) {
                let rounded = format!("{v:.p$e}", p = fraction.len());
                if rounded != exp && rounded.parse::<f32>() == Ok(v) {
                    exp = rounded;
                }
            }
        } else if v.is_subnormal() {
            exp = format!("{v:.1e}");
        }
    }
    java_number(v.is_nan(), v.is_infinite() && v > 0.0, v.is_infinite(), v == 0.0, v.is_sign_negative(), &exp)
}

fn java_number(nan: bool, positive_infinity: bool, infinite: bool, zero: bool, negative: bool, exp: &str) -> String {
    if nan {
        return "NaN".into();
    }
    if infinite {
        return if positive_infinity { "Infinity" } else { "-Infinity" }.into();
    }
    if zero {
        return if negative { "-0.0" } else { "0.0" }.into();
    }
    // Rust's `{:e}` is the shortest round trip too: `d.ddde±x`.
    let (mantissa, e) = exp.split_once('e').unwrap_or((exp, "0"));
    let e: i32 = e.parse().unwrap_or(0);
    let (sign, mantissa) = match mantissa.strip_prefix('-') {
        Some(m) => ("-", m),
        None => ("", mantissa),
    };
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    if (-3..7).contains(&e) {
        // Plain: the point after digit `e + 1`.
        let point = e + 1;
        let (whole, fraction) = if point <= 0 {
            ("0".to_string(), format!("{}{digits}", "0".repeat((-point) as usize)))
        } else if point as usize >= digits.len() {
            (format!("{digits}{}", "0".repeat(point as usize - digits.len())), String::new())
        } else {
            (digits[..point as usize].to_string(), digits[point as usize..].to_string())
        };
        let fraction = if fraction.is_empty() { "0".to_string() } else { fraction };
        format!("{sign}{whole}.{fraction}")
    } else {
        let rest = if digits.len() > 1 { &digits[1..] } else { "0" };
        format!("{sign}{}.{rest}E{e}", &digits[..1])
    }
}

/// `StringTag.quoteAndEscape`: double quotes unless the text holds one
/// and no single quote comes first.
pub fn quote(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    let mut quote_char = None;
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' | '\'' => {
                let q = *quote_char.get_or_insert(if c == '"' { '\'' } else { '"' });
                if q == c {
                    out.push('\\');
                }
                out.push(c);
            }
            c => match control_escape(c) {
                Some(e) => {
                    out.push('\\');
                    out.push_str(&e);
                }
                None => out.push(c),
            },
        }
    }
    let q = quote_char.unwrap_or('"');
    format!("{q}{out}{q}")
}

/// `SnbtGrammar.escapeControlCharacters`.
fn control_escape(c: char) -> Option<String> {
    Some(match c {
        '\u{8}' => "b".into(),
        '\t' => "t".into(),
        '\n' => "n".into(),
        '\u{c}' => "f".into(),
        '\r' => "r".into(),
        c if (c as u32) < 0x20 => format!("x{:02X}", c as u32),
        _ => return None,
    })
}

/// `StringTagVisitor.UNQUOTED_KEY_MATCH`.
fn plain_key(key: &str) -> bool {
    let mut chars = key.chars();
    let starts = chars.next().is_some_and(|c| c.is_ascii_alphabetic() || matches!(c, '.' | '_'));
    starts
        && key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
        && !key.eq_ignore_ascii_case("true")
        && !key.eq_ignore_ascii_case("false")
}

fn write_snbt(tag: &Tag, out: &mut String) {
    use std::fmt::Write;
    let list = |out: &mut String, items: &mut dyn Iterator<Item = String>| {
        let mut first = true;
        for item in items {
            if !first {
                out.push(',');
            }
            first = false;
            out.push_str(&item);
        }
    };
    match tag {
        Tag::Byte(n) => _ = write!(out, "{n}b"),
        Tag::Short(n) => _ = write!(out, "{n}s"),
        Tag::Int(n) => _ = write!(out, "{n}"),
        Tag::Long(n) => _ = write!(out, "{n}L"),
        Tag::Float(n) => _ = write!(out, "{}f", java_float(*n)),
        Tag::Double(n) => _ = write!(out, "{}d", java_double(*n)),
        Tag::String(s) => out.push_str(&quote(s)),
        Tag::ByteArray(a) => {
            out.push_str("[B;");
            list(out, &mut a.iter().map(|n| format!("{n}B")));
            out.push(']');
        }
        Tag::IntArray(a) => {
            out.push_str("[I;");
            list(out, &mut a.iter().map(|n| n.to_string()));
            out.push(']');
        }
        Tag::LongArray(a) => {
            out.push_str("[L;");
            list(out, &mut a.iter().map(|n| format!("{n}L")));
            out.push(']');
        }
        Tag::List(l) => {
            out.push('[');
            list(out, &mut l.iter().map(Tag::to_snbt));
            out.push(']');
        }
        Tag::Compound(c) => {
            let mut entries: Vec<&(String, Tag)> = c.entries.iter().collect();
            // `Entry.comparingByKey`: UTF-16 order.
            entries.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
            out.push('{');
            for (i, (k, v)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                if plain_key(k) {
                    out.push_str(k);
                } else {
                    out.push_str(&quote(k));
                }
                out.push(':');
                write_snbt(v, out);
            }
            out.push('}');
        }
    }
}

/// Java's `String.hashCode`.
pub fn java_hash(text: &str) -> i32 {
    text.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

/// The order a Java `HashMap` that had `hashes` put into it, in this
/// order, iterates them: by bucket (`hash ^ hash >>> 16` in a table that
/// grew at three quarters full), then in the order they were put.
pub fn hash_map_order(hashes: &[i32]) -> Vec<usize> {
    let mut capacity = 16usize;
    while hashes.len() > capacity * 3 / 4 {
        capacity *= 2;
    }
    let bucket = |h: i32| ((h ^ ((h as u32) >> 16) as i32) as u32 as usize) & (capacity - 1);
    let mut order: Vec<usize> = (0..hashes.len()).collect();
    order.sort_by_key(|&i| (bucket(hashes[i]), i));
    order
}

/// `TextComponentTagVisitor.SIMPLE_VALUE`.
fn simple_value(key: &str) -> bool {
    !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '+' | '-'))
}

/// v1.12 Track 6: what a piece of [`Tag::pretty`]'s text is, for the
/// colours of `TextComponentTagVisitor` ([`Tag::pretty_text`]).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Piece {
    Plain,
    /// `SYNTAX_HIGHLIGHTING_KEY`: aqua.
    Key,
    /// `SYNTAX_HIGHLIGHTING_STRING`: green.
    String,
    /// `SYNTAX_HIGHLIGHTING_NUMBER`: gold.
    Number,
    /// `SYNTAX_HIGHLIGHTING_NUMBER_TYPE`: red.
    NumberType,
    /// `FOLDED` (`<...>`): grey.
    Folded,
}

trait PrettyOut {
    fn put(&mut self, s: &str, piece: Piece);
}

impl PrettyOut for String {
    fn put(&mut self, s: &str, _: Piece) {
        self.push_str(s);
    }
}

impl PrettyOut for crate::text::Text {
    fn put(&mut self, s: &str, piece: Piece) {
        use crate::text::{AQUA, GOLD, GRAY, GREEN, RED, Style};
        let style = match piece {
            Piece::Plain => Style::default(),
            Piece::Key => Style::color(AQUA),
            Piece::String => Style::color(GREEN),
            Piece::Number => Style::color(GOLD),
            Piece::NumberType => Style::color(RED),
            Piece::Folded => Style::color(GRAY),
        };
        self.push(s, &style);
    }
}

/// A number, gold, then its type letter, red.
fn put_number(out: &mut impl PrettyOut, digits: &str, suffix: &str) {
    out.put(digits, Piece::Number);
    if !suffix.is_empty() {
        out.put(suffix, Piece::NumberType);
    }
}

/// A quoted string or key: the quotes plain, the inside in `piece`'s colour.
fn put_quoted(out: &mut impl PrettyOut, quoted: &str, piece: Piece) {
    let inner = quoted.get(1..quoted.len().saturating_sub(1)).unwrap_or("");
    out.put(&quoted[..quoted.len().min(1)], Piece::Plain);
    out.put(inner, piece);
    out.put(&quoted[quoted.len().saturating_sub(1).max(1).min(quoted.len())..], Piece::Plain);
}

fn write_pretty(tag: &Tag, out: &mut impl PrettyOut, depth: usize) {
    const FOLD: usize = 128;
    fn array<T>(out: &mut impl PrettyOut, prefix: &str, items: &[T], each: impl Fn(&mut dyn FnMut(&str, &str), &T)) {
        out.put("[", Piece::Plain);
        out.put(prefix, Piece::NumberType);
        out.put(";", Piece::Plain);
        let n = items.len();
        for (i, item) in items.iter().take(FOLD).enumerate() {
            out.put(" ", Piece::Plain);
            each(&mut |digits, suffix| put_number(out, digits, suffix), item);
            if i != n - 1 {
                out.put(",", Piece::Plain);
            }
        }
        if n > FOLD {
            out.put("<...>", Piece::Folded);
        }
        out.put("]", Piece::Plain);
    }
    match tag {
        Tag::ByteArray(a) => array(out, "B", a, |put, n| put(&n.to_string(), "b")),
        Tag::IntArray(a) => array(out, "I", a, |put, n| put(&n.to_string(), "")),
        Tag::LongArray(a) => array(out, "L", a, |put, n| put(&n.to_string(), "L")),
        Tag::List(l) if l.is_empty() => out.put("[]", Piece::Plain),
        Tag::List(_) if depth >= 64 => {
            out.put("[", Piece::Plain);
            out.put("<...>", Piece::Folded);
            out.put("]", Piece::Plain);
        }
        Tag::List(l) => {
            // Short lists of numbers stay on one line, with a space after
            // each comma; others too, with no indentation.
            let numbers = l.len() >= 8 || l.iter().all(Tag::is_numeric);
            out.put("[", Piece::Plain);
            let n = l.len();
            for (i, item) in l.iter().enumerate().take(if numbers { usize::MAX } else { FOLD }) {
                write_pretty(item, out, depth + 1);
                if i != n - 1 {
                    out.put(", ", Piece::Plain);
                }
            }
            if !numbers && n > FOLD {
                out.put("<...>", Piece::Folded);
            }
            out.put("]", Piece::Plain);
        }
        Tag::Compound(c) if c.is_empty() => out.put("{}", Piece::Plain),
        Tag::Compound(_) if depth >= 64 => {
            out.put("{", Piece::Plain);
            out.put("<...>", Piece::Folded);
            out.put("}", Piece::Plain);
        }
        Tag::Compound(c) => {
            out.put("{", Piece::Plain);
            let hashes: Vec<i32> = c.entries.iter().map(|(k, _)| java_hash(k)).collect();
            let order = hash_map_order(&hashes);
            for (n, i) in order.iter().enumerate() {
                let (k, v) = &c.entries[*i];
                if simple_value(k) {
                    out.put(k, Piece::Key);
                } else {
                    put_quoted(out, &quote(k), Piece::Key);
                }
                out.put(": ", Piece::Plain);
                write_pretty(v, out, depth + 1);
                if n + 1 != order.len() {
                    out.put(", ", Piece::Plain);
                }
            }
            out.put("}", Piece::Plain);
        }
        Tag::String(s) => put_quoted(out, &quote(s), Piece::String),
        Tag::Byte(n) => put_number(out, &n.to_string(), "b"),
        Tag::Short(n) => put_number(out, &n.to_string(), "s"),
        Tag::Int(n) => put_number(out, &n.to_string(), ""),
        Tag::Long(n) => put_number(out, &n.to_string(), "L"),
        Tag::Float(n) => put_number(out, &java_float(*n), "f"),
        Tag::Double(n) => put_number(out, &java_double(*n), "d"),
    }
}

// ---- Reading -------------------------------------------------------------------

/// A syntax error: the message and where it is, in bytes from the start
/// of the text given.
#[derive(Clone, Debug, PartialEq)]
pub struct SnbtError {
    pub message: String,
    pub at: usize,
}

/// `TagParser.parseFully`: one value and nothing after it.
pub fn parse(text: &str) -> Result<Tag, SnbtError> {
    let (tag, end) = parse_prefix(text)?;
    let rest = &text[end..];
    let skipped = rest.len() - rest.trim_start().len();
    if end + skipped < text.len() {
        return Err(SnbtError { message: "Unexpected trailing data".into(), at: end + skipped });
    }
    Ok(tag)
}

/// `TagParser.parseAsArgument`: one value at the start of `text`, and
/// where it ends.
pub fn parse_prefix(text: &str) -> Result<(Tag, usize), SnbtError> {
    let mut p = Parser { s: text, i: 0, error: None, silent: 0, depth: 0, saved: None };
    match p.literal() {
        Some(tag) => Ok((tag, p.i)),
        None => Err(p.error.map_or_else(
            || SnbtError { message: "Expected value".into(), at: 0 },
            |(at, fault)| SnbtError { message: fault.message(), at },
        )),
    }
}

/// v1.6 Track 5: reads back what [`Tag::to_snbt`] wrote to a save, as
/// Java's binary NBT reader (`NbtAccounter`) would read the tag it saved:
/// at most `max_depth` compounds and lists nested (values inside the
/// deepest don't count), and the non-finite floats and doubles `to_snbt`
/// writes (`NaNf`, `Infinityd`, `-Infinityf`…), which no SNBT command
/// reads, back as numbers. Saves always quote strings, so an unquoted
/// `NaNf` was a float.
pub fn parse_saved(text: &str, max_depth: usize) -> Result<Tag, SnbtError> {
    let mut p = Parser { s: text, i: 0, error: None, silent: 0, depth: 0, saved: Some(max_depth) };
    let tag = p.literal().ok_or_else(|| {
        p.error.take().map_or_else(
            || SnbtError { message: "Expected value".into(), at: 0 },
            |(at, fault)| SnbtError { message: fault.message(), at },
        )
    })?;
    if !text[p.i..].trim().is_empty() {
        return Err(SnbtError { message: "Unexpected trailing data".into(), at: p.i });
    }
    Ok(tag)
}

/// The non-finite numbers [`write_snbt`] writes.
const NON_FINITE: [(&str, Tag); 6] = [
    ("-Infinityf", Tag::Float(f32::NEG_INFINITY)),
    ("-Infinityd", Tag::Double(f64::NEG_INFINITY)),
    ("Infinityf", Tag::Float(f32::INFINITY)),
    ("Infinityd", Tag::Double(f64::INFINITY)),
    ("NaNf", Tag::Float(f32::NAN)),
    ("NaNd", Tag::Double(f64::NAN)),
];

/// `TagParser.parseCompoundAsArgument`: as [`parse_prefix`], but only a
/// compound will do.
pub fn parse_compound_prefix(text: &str) -> Result<(Compound, usize), SnbtError> {
    match parse_prefix(text)? {
        (Tag::Compound(c), end) => Ok((c, end)),
        (_, end) => Err(SnbtError { message: "Expected compound tag".into(), at: end }),
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Byte,
    Short,
    Int,
    Long,
}

#[derive(Clone, Copy, PartialEq)]
enum Base {
    Binary,
    Decimal,
    Hex,
}

struct IntegerLiteral {
    negative: bool,
    base: Base,
    digits: String,
    signed: Option<bool>,
    kind: Option<Kind>,
}

/// What was wrong at one place. A value that parses met several, so the
/// words are only put together for the one that is told.
enum Fault {
    /// None of these characters was there.
    Literal(&'static [char]),
    /// No digits of a number of this kind.
    Number(&'static str),
    Text(String),
}

impl Fault {
    fn message(self) -> String {
        match self {
            Fault::Literal(chars) => {
                let joined: Vec<String> = chars.iter().map(char::to_string).collect();
                format!("Expected literal {}", joined.join("|"))
            }
            Fault::Number(name) => format!("Expected a {name} number"),
            Fault::Text(message) => message,
        }
    }
}

struct Parser<'a> {
    s: &'a str,
    i: usize,
    /// `ErrorCollector.LongestOnly`: the first error at the furthest place.
    error: Option<(usize, Fault)>,
    /// Inside a lookahead, which records nothing.
    silent: u32,
    depth: usize,
    /// v1.6 Track 5: reading a save ([`parse_saved`]), with its depth limit.
    saved: Option<usize>,
}

fn starts_number(c: char) -> bool {
    matches!(c, '+' | '-' | '.' | '0'..='9')
}

/// Brigadier's `isAllowedInUnquotedString`.
fn unquoted_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '+')
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.s[self.i..].chars().next()
    }

    fn skip_ws(&mut self) {
        while let Some(c) = self.peek().filter(|c| c.is_whitespace()) {
            self.i += c.len_utf8();
        }
    }

    fn store(&mut self, at: usize, message: impl Into<String>) {
        self.fault(at, Fault::Text(message.into()));
    }

    fn fault(&mut self, at: usize, fault: Fault) {
        if self.silent > 0 {
            return;
        }
        match &self.error {
            Some((best, _)) if *best >= at => {}
            _ => self.error = Some((at, fault)),
        }
    }

    /// `StringReaderTerms.character(s)`: skips whitespace, then one of
    /// `chars`.
    fn terminal(&mut self, chars: &'static [char]) -> Option<char> {
        self.skip_ws();
        let at = self.i;
        match self.peek() {
            Some(c) if chars.contains(&c) => {
                self.i += c.len_utf8();
                Some(c)
            }
            _ => {
                self.fault(at, Fault::Literal(chars));
                None
            }
        }
    }

    /// A terminal that may be missing: on a miss, back where it was.
    fn maybe(&mut self, chars: &'static [char]) -> Option<char> {
        let mark = self.i;
        let out = self.terminal(chars);
        if out.is_none() {
            self.i = mark;
        }
        out
    }

    /// `Term.positiveLookahead` of a character test, recording nothing.
    fn looking_at(&mut self, test: impl Fn(char) -> bool) -> bool {
        let mark = self.i;
        self.skip_ws();
        let out = self.peek().is_some_and(test);
        self.i = mark;
        out
    }

    /// `NumberRunParseRule`: a run of digits (and inner underscores).
    fn numeral(&mut self, accepts: impl Fn(char) -> bool, name: &'static str) -> Option<String> {
        self.skip_ws();
        let start = self.i;
        let len = self.s[start..].find(|c: char| !(accepts(c) || c == '_')).unwrap_or(self.s.len() - start);
        let run = &self.s[start..start + len];
        if run.is_empty() {
            self.fault(start, Fault::Number(name));
            return None;
        }
        if run.starts_with('_') || run.ends_with('_') {
            self.store(start, "Underscore characters are not allowed at the start or end of a number");
            return None;
        }
        self.i = start + len;
        Some(run.to_string())
    }

    fn decimal(&mut self) -> Option<String> {
        self.numeral(|c| c.is_ascii_digit(), "decimal")
    }

    fn sign(&mut self) -> bool {
        self.maybe(&['+', '-']) == Some('-')
    }

    fn literal(&mut self) -> Option<Tag> {
        if let Some(limit) = self.saved {
            let rest = self.s[self.i..].trim_start();
            let skipped = self.s.len() - self.i - rest.len();
            for (text, tag) in &NON_FINITE {
                if rest.starts_with(text) && !rest[text.len()..].starts_with(unquoted_char) {
                    self.i += skipped + text.len();
                    return Some(tag.clone());
                }
            }
            // `NbtAccounter.pushDepth`: only compounds and lists count.
            if self.depth >= limit && self.looking_at(|c| matches!(c, '{' | '[')) {
                self.store(self.i, "Tried to read NBT tag with too high complexity");
                return None;
            }
        } else if self.depth >= MAX_DEPTH {
            self.store(self.i, "Resulting NBT too deeply nested");
            return None;
        }
        let mark = self.i;
        if self.looking_at(starts_number) {
            if let Some(tag) = self.float_literal() {
                return Some(tag);
            }
            self.i = mark;
            if let Some(literal) = self.integer_literal() {
                let kind = literal.kind.unwrap_or(Kind::Int);
                if let Some(tag) = self.integer(&literal, kind) {
                    return Some(tag);
                }
            }
            self.i = mark;
        }
        if self.looking_at(|c| matches!(c, '"' | '\'')) {
            return self.quoted().map(Tag::String);
        }
        if self.looking_at(|c| c == '{') {
            self.depth += 1;
            let out = self.compound().map(Tag::Compound);
            self.depth -= 1;
            return out;
        }
        if self.looking_at(|c| c == '[') {
            self.depth += 1;
            let out = self.list();
            self.depth -= 1;
            return out;
        }
        self.unquoted_or_builtin()
    }

    fn float_literal(&mut self) -> Option<Tag> {
        let start = self.i;
        let negative = self.sign();
        let after_sign = self.i;
        let suffix = |p: &mut Self| p.maybe(&['f', 'F', 'd', 'D']);
        let exponent = |p: &mut Self| -> Option<(bool, String)> {
            p.terminal(&['e', 'E'])?;
            let negative = p.sign();
            Some((negative, p.decimal()?))
        };
        let maybe_exponent = |p: &mut Self| {
            let mark = p.i;
            let out = exponent(p);
            if out.is_none() {
                p.i = mark;
            }
            out
        };
        // `1.`, `1.5`, `1.5e3`, `1.5f`.
        let parts = 'parts: {
            if let Some(whole) = self.decimal()
                && self.terminal(&['.']).is_some()
            {
                let mark = self.i;
                let fraction = self.decimal();
                if fraction.is_none() {
                    self.i = mark;
                }
                let e = maybe_exponent(self);
                break 'parts Some((Some(whole), fraction, e, suffix(self)));
            }
            self.i = after_sign;
            // `.5`.
            if self.terminal(&['.']).is_some() {
                let fraction = self.decimal()?;
                let e = maybe_exponent(self);
                break 'parts Some((None, Some(fraction), e, suffix(self)));
            }
            self.i = after_sign;
            // `1e3`.
            if let Some(whole) = self.decimal()
                && let Some(e) = exponent(self)
            {
                break 'parts Some((Some(whole), None, Some(e), suffix(self)));
            }
            self.i = after_sign;
            // `1f`, `1e3d`.
            let whole = self.decimal()?;
            let e = maybe_exponent(self);
            let s = self.terminal(&['f', 'F', 'd', 'D'])?;
            Some((Some(whole), None, e, Some(s)))
        };
        let Some((whole, fraction, e, suffix)) = parts else {
            self.i = start;
            return None;
        };
        let clean = |s: &str| s.replace('_', "");
        let mut text = String::new();
        if negative {
            text.push('-');
        }
        if let Some(w) = whole {
            text.push_str(&clean(&w));
        }
        if let Some(f) = fraction {
            text.push('.');
            text.push_str(&clean(&f));
        }
        if let Some((negative, e)) = e {
            text.push('e');
            if negative {
                text.push('-');
            }
            text.push_str(&clean(&e));
        }
        let at = self.i;
        let tag = if matches!(suffix, Some('f' | 'F')) {
            text.parse::<f32>().ok().filter(|v| v.is_finite()).map(Tag::Float)
        } else {
            text.parse::<f64>().ok().filter(|v| v.is_finite()).map(Tag::Double)
        };
        match tag {
            // FloatTag.valueOf and DoubleTag.valueOf return their shared
            // positive zero even for -0 or a negative value that underflows.
            // Keep the exact bits when reading an existing save.
            Some(Tag::Float(0.0)) if self.saved.is_none() => Some(Tag::Float(0.0)),
            Some(Tag::Double(0.0)) if self.saved.is_none() => Some(Tag::Double(0.0)),
            None => {
                self.store(at, "Non-finite numbers are not allowed");
                None
            }
            value => value,
        }
    }

    fn integer_literal(&mut self) -> Option<IntegerLiteral> {
        let negative = self.sign();
        let (base, digits) = if self.terminal(&['0']).is_some() {
            // `0x…`, `0b…`, `0` alone; `0` before digits is refused.
            let mark = self.i;
            if self.terminal(&['x', 'X']).is_some() {
                (Base::Hex, self.numeral(|c| c.is_ascii_hexdigit(), "hexadecimal")?)
            } else {
                self.i = mark;
                let binary =
                    self.terminal(&['b', 'B']).is_some().then(|| self.numeral(|c| matches!(c, '0' | '1'), "binary"));
                match binary {
                    Some(Some(digits)) => (Base::Binary, digits),
                    _ => {
                        self.i = mark;
                        if self.decimal().is_some() {
                            self.store(self.i, "Decimal numbers can't start with 0");
                            return None;
                        }
                        self.i = mark;
                        (Base::Decimal, "0".to_string())
                    }
                }
            }
        } else {
            (Base::Decimal, self.decimal()?)
        };
        let mark = self.i;
        let suffix = self.integer_suffix();
        if suffix.is_none() {
            self.i = mark;
        }
        let (signed, kind) = suffix.unwrap_or((None, None));
        Some(IntegerLiteral { negative, base, digits, signed, kind })
    }

    /// `integer_suffix`: `u`/`s` (unsigned, signed) and a type letter, or
    /// the letter alone.
    fn integer_suffix(&mut self) -> Option<(Option<bool>, Option<Kind>)> {
        const KINDS: &[char] = &['b', 'B', 's', 'S', 'i', 'I', 'l', 'L'];
        let kind = |c: char| match c.to_ascii_lowercase() {
            'b' => Kind::Byte,
            's' => Kind::Short,
            'i' => Kind::Int,
            _ => Kind::Long,
        };
        let mark = self.i;
        if self.terminal(&['u', 'U']).is_some()
            && let Some(c) = self.terminal(KINDS)
        {
            return Some((Some(false), Some(kind(c))));
        }
        self.i = mark;
        if self.terminal(&['s', 'S']).is_some()
            && let Some(c) = self.terminal(KINDS)
        {
            return Some((Some(true), Some(kind(c))));
        }
        self.i = mark;
        for pair in KINDS.chunks(2) {
            if let Some(c) = self.terminal(pair) {
                return Some((None, Some(kind(c))));
            }
            self.i = mark;
        }
        None
    }

    /// `IntegerLiteral.create`.
    fn integer(&mut self, lit: &IntegerLiteral, kind: Kind) -> Option<Tag> {
        let signed = lit.signed.unwrap_or(lit.base == Base::Decimal);
        let at = self.i;
        if !signed && lit.negative {
            self.store(at, "Expected a non-negative number");
            return None;
        }
        let digits = format!("{}{}", if lit.negative { "-" } else { "" }, lit.digits.replace('_', ""));
        let radix = match lit.base {
            Base::Binary => 2,
            Base::Decimal => 10,
            Base::Hex => 16,
        };
        let input = |s: &str| {
            let under = if radix == 10 { String::new() } else { format!(" under radix {radix}") };
            format!("For input string: \"{s}\"{under}")
        };
        let parsed: Result<Tag, String> = if signed {
            match kind {
                Kind::Byte => i32::from_str_radix(&digits, radix)
                    .map_err(|_| input(&digits))
                    .and_then(|n| {
                        i8::try_from(n).map_err(|_| format!("Value out of range. Value:\"{digits}\" Radix:{radix}"))
                    })
                    .map(Tag::Byte),
                Kind::Short => i32::from_str_radix(&digits, radix)
                    .map_err(|_| input(&digits))
                    .and_then(|n| {
                        i16::try_from(n).map_err(|_| format!("Value out of range. Value:\"{digits}\" Radix:{radix}"))
                    })
                    .map(Tag::Short),
                Kind::Int => i32::from_str_radix(&digits, radix).map(Tag::Int).map_err(|_| input(&digits)),
                Kind::Long => i64::from_str_radix(&digits, radix).map(Tag::Long).map_err(|_| input(&digits)),
            }
        } else {
            let wide = u64::from_str_radix(&digits, radix);
            match kind {
                Kind::Byte => match wide {
                    Ok(n) if n <= 0xFF => Ok(Tag::Byte(n as u8 as i8)),
                    Ok(n) => Err(format!("out of range: {n}")),
                    Err(_) => Err(input(&digits)),
                },
                Kind::Short => match wide {
                    Ok(n) if n <= 0xFFFF => Ok(Tag::Short(n as u16 as i16)),
                    Ok(n) => Err(format!("out of range: {n}")),
                    Err(_) => Err(input(&digits)),
                },
                Kind::Int => match wide {
                    Ok(n) if n <= u64::from(u32::MAX) => Ok(Tag::Int(n as u32 as i32)),
                    _ => Err(format!("String value {digits} exceeds range of unsigned int.")),
                },
                Kind::Long => match wide {
                    Ok(n) => Ok(Tag::Long(n as i64)),
                    Err(_) => Err(format!("String value {digits} exceeds range of unsigned long.")),
                },
            }
        };
        match parsed {
            Ok(tag) => Some(tag),
            Err(e) => {
                self.store(at, format!("Failed to parse number: {e}"));
                None
            }
        }
    }

    fn quoted(&mut self) -> Option<String> {
        let quote = self.terminal(&['"', '\''])?;
        let mut out = String::new();
        loop {
            let start = self.i;
            let plain = self.s[start..].find(['"', '\'', '\\']).unwrap_or(self.s.len() - start);
            if plain > 0 {
                out.push_str(&self.s[start..start + plain]);
                self.i += plain;
                continue;
            }
            match self.peek() {
                Some('\\') => {
                    self.i += 1;
                    let mark = self.i;
                    match self.escape() {
                        Some(c) => out.push(c),
                        None => {
                            self.i = mark - 1;
                            break;
                        }
                    }
                }
                Some(c) if c != quote => {
                    out.push(c);
                    self.i += 1;
                }
                _ => break,
            }
        }
        if quote == '"' {
            self.terminal(&['"'])?;
        } else {
            self.terminal(&['\''])?;
        }
        Some(out)
    }

    /// `string_escape_sequence`, after its backslash.
    fn escape(&mut self) -> Option<char> {
        let simple = match self.peek() {
            Some('b') => Some('\u{8}'),
            Some('s') => Some(' '),
            Some('t') => Some('\t'),
            Some('n') => Some('\n'),
            Some('f') => Some('\u{c}'),
            Some('r') => Some('\r'),
            Some(c @ ('\\' | '\'' | '"')) => Some(c),
            _ => None,
        };
        if simple.is_some() {
            self.i += 1;
            return simple;
        }
        let code = self.hex_escape()?;
        if let Some(c) = char::from_u32(code) {
            return Some(c);
        }
        // Java joins UTF-16 chunks. A high surrogate can pair with just
        // the next escape, including an eight-digit escape for a low unit.
        let end = self.i;
        let rest = &self.s[end..];
        if (0xD800..=0xDBFF).contains(&code) && (rest.starts_with("\\u") || rest.starts_with("\\U")) {
            self.i += 1;
            let low = self.hex_escape()?;
            if (0xDC00..=0xDFFF).contains(&low) {
                return char::decode_utf16([code as u16, low as u16]).next()?.ok();
            }
        }
        self.store(end, format!("Invalid Unicode character value: U+{code:08X}"));
        None
    }

    fn hex_escape(&mut self) -> Option<u32> {
        let at = self.i;
        let size = match self.peek() {
            Some('x') => 2,
            Some('u') => 4,
            Some('U') => 8,
            Some('N') => {
                self.store(at + 1, "Invalid Unicode character name");
                return None;
            }
            _ => {
                self.store(at, "Expected literal b");
                return None;
            }
        };
        let start = at + 1;
        let Some(hex) = self.s.get(start..start + size).filter(|s| s.bytes().all(|b| b.is_ascii_hexdigit())) else {
            self.store(start, format!("Expected a character literal of length {size}"));
            return None;
        };
        self.i = start + size;
        u32::from_str_radix(hex, 16).ok()
    }

    /// `Term.repeatedWithTrailingSeparator` over `element`.
    fn separated<T>(&mut self, mut element: impl FnMut(&mut Self) -> Option<T>) -> Vec<T> {
        let mut out = Vec::new();
        loop {
            let before = self.i;
            if !out.is_empty() && self.terminal(&[',']).is_none() {
                self.i = before;
                break;
            }
            let after = self.i;
            match element(self) {
                Some(v) => out.push(v),
                None => {
                    self.i = after;
                    break;
                }
            }
        }
        out
    }

    fn compound(&mut self) -> Option<Compound> {
        self.terminal(&['{'])?;
        let entries = self.separated(|p| {
            let key = if p.looking_at(|c| matches!(c, '"' | '\'')) {
                let mark = p.i;
                let key = p.quoted();
                if key.is_none() {
                    p.i = mark;
                }
                key
            } else {
                None
            };
            let key = match key {
                Some(k) => k,
                None => p.unquoted()?,
            };
            p.terminal(&[':'])?;
            let value = p.literal()?;
            if key.is_empty() {
                p.store(p.i, "Key cannot be empty");
                return None;
            }
            Some((key, value))
        });
        self.terminal(&['}'])?;
        Some(entries.into_iter().collect())
    }

    fn list(&mut self) -> Option<Tag> {
        self.terminal(&['['])?;
        let mark = self.i;
        if let Some(prefix) = self.terminal(&['B', 'L', 'I'])
            && self.terminal(&[';']).is_some()
        {
            let entries = self.separated(|p| p.integer_literal());
            self.terminal(&[']'])?;
            return self.array(prefix, entries);
        }
        self.i = mark;
        let entries = self.separated(|p| p.literal());
        self.terminal(&[']'])?;
        Some(Tag::List(entries))
    }

    /// `ArrayPrefix.create`.
    fn array(&mut self, prefix: char, entries: Vec<IntegerLiteral>) -> Option<Tag> {
        let (default, allowed): (Kind, &[Kind]) = match prefix {
            'B' => (Kind::Byte, &[Kind::Byte]),
            'I' => (Kind::Int, &[Kind::Int, Kind::Byte, Kind::Short]),
            _ => (Kind::Long, &[Kind::Long, Kind::Byte, Kind::Short, Kind::Int]),
        };
        let mut values = Vec::with_capacity(entries.len());
        for entry in &entries {
            let kind = entry.kind.unwrap_or(default);
            if !allowed.contains(&kind) {
                self.store(self.i, "Invalid array element type");
                return None;
            }
            values.push(self.integer(entry, kind)?.as_i64()?);
        }
        Some(match prefix {
            'B' => Tag::ByteArray(values.iter().map(|&n| n as i8).collect()),
            'I' => Tag::IntArray(values.iter().map(|&n| n as i32).collect()),
            _ => Tag::LongArray(values),
        })
    }

    /// Brigadier's `readUnquotedString`, at least one character.
    fn unquoted(&mut self) -> Option<String> {
        self.skip_ws();
        let start = self.i;
        let len = self.s[start..].find(|c: char| !unquoted_char(c)).unwrap_or(self.s.len() - start);
        if len == 0 {
            self.store(start, "Expected a valid unquoted string");
            return None;
        }
        self.i += len;
        Some(self.s[start..start + len].to_string())
    }

    fn unquoted_or_builtin(&mut self) -> Option<Tag> {
        let word = self.unquoted()?;
        let mark = self.i;
        let arguments = 'args: {
            if self.terminal(&['(']).is_none() {
                break 'args None;
            }
            // Nested calls count against the depth limit too, so they
            // can't run the parser out of stack.
            self.depth += 1;
            let args = self.separated(|p| p.literal());
            self.depth -= 1;
            if self.terminal(&[')']).is_none() {
                break 'args None;
            }
            Some(args)
        };
        if arguments.is_none() {
            self.i = mark;
        }
        if word.chars().next().is_none_or(starts_number) {
            self.store(self.i, "Unquoted strings can't start with digits 0-9, + or -");
            return None;
        }
        match arguments {
            Some(args) => match (word.as_str(), &args[..]) {
                ("bool", [v]) => match v.as_f64().map(|n| n != 0.0) {
                    Some(b) => Some(Tag::bool(b)),
                    None => {
                        self.store(self.i, "Expected a number or a boolean");
                        None
                    }
                },
                ("uuid", [v]) => match v {
                    Tag::String(s) => match uuid_ints(s) {
                        Some(ints) => Some(Tag::IntArray(ints.to_vec())),
                        None => {
                            self.store(self.i, "Expected a string representing a valid UUID");
                            None
                        }
                    },
                    _ => {
                        self.store(self.i, "Expected a string representing a valid UUID");
                        None
                    }
                },
                _ => {
                    self.store(self.i, format!("No such operation: {word}/{}", args.len()));
                    None
                }
            },
            None if word.eq_ignore_ascii_case("true") => Some(Tag::Byte(1)),
            None if word.eq_ignore_ascii_case("false") => Some(Tag::Byte(0)),
            None => Some(Tag::String(word)),
        }
    }
}

/// `UUID.fromString` and `UUIDUtil.uuidToIntArray`.
pub(crate) fn uuid_ints(text: &str) -> Option<[i32; 4]> {
    let parts: Vec<&str> = text.split('-').collect();
    if parts.len() != 5 || parts.iter().any(|p| p.is_empty() || p.len() > 16) {
        return None;
    }
    let n = |s: &str| i64::from_str_radix(s, 16).ok();
    let (a, b, c, d, e) = (n(parts[0])?, n(parts[1])?, n(parts[2])?, n(parts[3])?, n(parts[4])?);
    let most = (a << 32) | ((b & 0xFFFF) << 16) | (c & 0xFFFF);
    let least = ((d & 0xFFFF) << 48) | (e & 0xFFFF_FFFF_FFFF);
    Some([(most >> 32) as i32, most as i32, (least >> 32) as i32, least as i32])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.9 Track 7: Java 26.4's `FloatTag` and `DoubleTag` round down to
    /// every integer size, and saturate a short or byte.
    #[test]
    fn floats_round_down_and_saturate_as_java_26_4() {
        assert_eq!(Tag::Float(-1.5).as_i64(), Some(-2), "26.3 truncated to -1");
        assert_eq!(Tag::Double(-0.5).as_i64(), Some(-1));
        assert_eq!(Tag::Float(2.9).as_i32(), Some(2));
        assert_eq!(Tag::Double(3.0e10).as_i32(), Some(i32::MAX));
        assert_eq!(Tag::Float(f32::NAN).as_i32(), Some(0));
        assert_eq!(Tag::Float(40000.0).as_i16(), Some(i16::MAX), "26.3 wrapped");
        assert_eq!(Tag::Double(-300.5).as_i8(), Some(i8::MIN));
        assert_eq!(Tag::Float(256.0).as_i8(), Some(127));
        assert_eq!(Tag::Int(300).as_i8(), Some(44), "an int still wraps");
        assert_eq!(Tag::Long(1 << 32).as_i32(), Some(0), "a long still wraps");
        let mut c = Compound::default();
        c.put("b", Tag::Float(256.0));
        assert_eq!(c.boolean("b"), Some(true), "byteValue 127");
    }

    fn round(text: &str) -> String {
        parse(text).unwrap_or_else(|e| panic!("{text}: {e:?}")).to_snbt()
    }

    #[test]
    fn numbers_print_as_java_prints_them() {
        for (v, s) in [
            (1.0, "1.0"),
            (0.1, "0.1"),
            (-2.5, "-2.5"),
            (1.0e7, "1.0E7"),
            (1.234e-4, "1.234E-4"),
            (0.001, "0.001"),
            (123456.0, "123456.0"),
            (9999999.0, "9999999.0"),
            (1.0e21, "1.0E21"),
        ] {
            assert_eq!(java_double(v), s, "{v}");
        }
        assert_eq!(java_float(0.1), "0.1");
        assert_eq!(java_float(20.0), "20.0");
        assert_eq!(java_float(3.4028235e38), "3.4028235E38");
        assert_eq!(java_float(f32::from_bits(1)), "1.4E-45");
        assert_eq!(java_float(f32::from_bits(7)), "9.8E-45");
        let halfway = f32::from_bits(0x4800_0008); // 131072.125
        assert_eq!(java_float(halfway), "131072.12");
        assert_eq!(java_float(-halfway), "-131072.12");
    }

    #[test]
    fn command_numbers_use_javas_zero_but_saved_numbers_keep_their_sign() {
        assert_eq!(parse("-1e-1000f"), Ok(Tag::Float(0.0)));
        assert_eq!(parse("-0.0d"), Ok(Tag::Double(0.0)));
        assert_eq!(parse_saved("-0.0f", MAX_DEPTH), Ok(Tag::Float(-0.0)));
        assert_eq!(parse_saved("-0.0d", MAX_DEPTH), Ok(Tag::Double(-0.0)));
    }

    #[test]
    fn emitted_position_motion_and_rotation_round_trip_even_at_negative_zero() {
        let rotation = Tag::floats(&[90.0, -0.0]);
        let motion = Tag::doubles([-0.0, 0.125, -0.25]);
        assert_eq!(rotation, Tag::List(vec![Tag::Float(90.0), Tag::Float(0.0)]));
        assert_eq!(motion, Tag::List(vec![Tag::Double(0.0), Tag::Double(0.125), Tag::Double(-0.25)]));
        for tag in [motion, rotation] {
            assert_eq!(parse(&tag.to_snbt()), Ok(tag));
        }
    }

    #[test]
    fn snbt_reads_java_26_3_syntax() {
        for (text, out) in [
            ("1", "1"),
            ("1b", "1b"),
            ("-1s", "-1s"),
            ("3L", "3L"),
            ("1.5", "1.5d"),
            ("1.5f", "1.5f"),
            (".5", "0.5d"),
            ("1.", "1.0d"),
            ("1e3", "1000.0d"),
            ("2f", "2.0f"),
            ("1_000", "1000"),
            ("0x1F", "31"),
            ("0xFFub", "-1b"),
            ("0b101", "5"),
            ("255ub", "-1b"),
            ("-128sb", "-128b"),
            ("true", "1b"),
            ("FALSE", "0b"),
            ("bool(5)", "1b"),
            ("bool(0.0)", "0b"),
            ("abc", "\"abc\""),
            ("'it\"s'", "'it\"s'"),
            ("\"a\\nb\"", "\"a\\nb\""),
            ("\"\\x41\\u00e9\"", "\"Aé\""),
            ("[1,2,3,]", "[1,2,3]"),
            ("[1,a,{}]", "[1,\"a\",{}]"),
            ("[B;1b,2b]", "[B;1B,2B]"),
            ("[I;1,2b]", "[I;1,2]"),
            ("[L;1,2]", "[L;1L,2L]"),
            ("[B]", "[\"B\"]"),
            ("{b:1,a:{c:[]},\"x y\":2}", "{a:{c:[]},b:1,\"x y\":2}"),
            ("{ a : 1 , }", "{a:1}"),
            ("{a:1,a:2}", "{a:2}"),
            ("uuid(\"f81d4fae-7dec-11d0-a765-00a0c91e6bf6\")", "[I;-132296786,2112623056,-1486552928,-920753162]"),
        ] {
            assert_eq!(round(text), out, "{text}");
        }
    }

    #[test]
    fn snbt_joins_adjacent_surrogate_escapes_in_strings_and_keys() {
        // Java 26.4.1 SnbtGrammar joins the UTF-16 strings for adjacent escapes.
        for (text, expected) in [
            (r#""\uD83D\uDE00""#, "😀"),
            (r"'\ud800\uDC00\uDBFF\udfff'", "\u{10000}\u{10FFFF}"),
            (r"'\uD83D\U0000DE00\U0000D83D\uDE00'", "😀😀"),
            (r"'\x41\u00e9\U0001F600\\uD83D\\uDE00'", "Aé😀\\uD83D\\uDE00"),
        ] {
            let tag = parse(text).unwrap();
            assert_eq!(tag, Tag::string(expected));
            assert_eq!(parse(&tag.to_snbt()).unwrap(), tag);
        }
        let text = r#"{'\uD83D\uDE00':"a\uD83D\uDE00b"} rest"#;
        let (root, end) = parse_compound_prefix(text).unwrap();
        assert_eq!(root.string("😀"), Some("a😀b"));
        assert_eq!(&text[end..], " rest");
        assert_eq!(parse_saved(&text[..end], 1).unwrap(), Tag::Compound(root));
    }

    #[test]
    fn snbt_rejects_unpaired_surrogates_and_malformed_hex_escapes() {
        for text in [
            r"'\uD800'",
            r"'\uDC00'",
            r"'\uDC00\uD800'",
            r"'\uD800\uD800'",
            r"'\uD800\u0041'",
            r"'\uD800\U0001DC00'",
            r"'\uD800x\uDC00'",
            r"'\uD800\\uDC00'",
            r"'\uD800\uDC00\uDFFF'",
            r"'\U00110000'",
            r"'\u+012'",
        ] {
            assert!(parse(text).is_err(), "{text}");
        }
        let err = parse(r"'é\uD800x'").unwrap_err();
        assert_eq!(err.at, r"'é\uD800".len());
        assert_eq!(err.message, "Invalid Unicode character value: U+0000D800");
        for text in [r"'\uD800\u123'", r"'\uD800\u123é'", r"'\uD800\u"] {
            let err = parse(text).unwrap_err();
            assert_eq!(err.at, r"'\uD800\u".len());
            assert_eq!(err.message, "Expected a character literal of length 4");
        }
    }

    #[test]
    fn snbt_refuses_what_java_refuses() {
        let wrong = [
            ("{a:}", "Expected a valid unquoted string"),
            ("{a:1", "Expected literal ."),
            ("{:1}", "Expected a valid unquoted string"),
            ("{\"\":\"a\"}", "Key cannot be empty"),
            // The float rule's `.` was stored at that place first.
            ("{\"\":1}", "Expected literal ."),
            ("012", "Expected literal ."),
            // Array elements are integers only, so no float rule gets there first.
            ("[I;012]", "Decimal numbers can't start with 0"),
            ("300b", "Failed to parse number: Value out of range. Value:\"300\" Radix:10"),
            ("-1ub", "Expected a non-negative number"),
            // The integer `1` is read after the float fails, then `e400` is left over.
            ("1e400", "Unexpected trailing data"),
            // With the suffix read, nothing else is stored where the number ends.
            ("{a:1e400}", "Expected literal f|F|d|D"),
            ("{a:1e400f}", "Non-finite numbers are not allowed"),
            // Read as an unquoted string, whose optional `(` is stored first.
            ("1_", "Expected literal ("),
            // Where digits start, a missing sign or `0` is stored first; a
            // fraction's digits are the first thing tried after the `.`.
            ("[I;1_]", "Expected literal +|-"),
            ("[I;-1_]", "Expected literal 0"),
            ("{a:1._}", "Underscore characters are not allowed at the start or end of a number"),
            ("[B;1s]", "Invalid array element type"),
            ("foo(1)", "No such operation: foo/1"),
            ("\"abc", "Expected literal \""),
            ("\"\\q\"", "Expected literal b"),
        ]
        .into_iter()
        .map(|(text, message)| (text, message, parse(text).expect_err(text).message))
        .filter(|(_, message, got)| got != message)
        .collect::<Vec<_>>();
        assert!(wrong.is_empty(), "{wrong:#?}");
        assert_eq!(parse("1 2").unwrap_err().message, "Unexpected trailing data");
        assert_eq!(parse_compound_prefix("[1]").unwrap_err().message, "Expected compound tag");
        let (tag, end) = parse_prefix("{a:1} rest").unwrap();
        assert_eq!((tag.to_snbt().as_str(), end), ("{a:1}", 5));
    }

    #[test]
    fn printed_tags_read_back() {
        let text = "{name:\"Steve's \\\"hat\\\"\",list:[1.5f,-2d,3L],arr:[I;1,2],'with space':{x:1b}}";
        let tag = parse(text).unwrap();
        assert_eq!(parse(&tag.to_snbt()).unwrap(), tag);
        assert_eq!(parse(&tag.pretty()).unwrap(), tag);
    }

    #[test]
    fn pretty_lists_keys_in_hash_map_order() {
        // `"b"` hashes to 98 and `"a"` to 97, so a 16-bucket table lists
        // `a` first whatever order they came in.
        let tag = parse("{b:1,a:[1,2],c:\"x\"}").unwrap();
        assert_eq!(tag.pretty(), "{a: [1, 2], b: 1, c: \"x\"}");
        let order = hash_map_order(&[java_hash("Pos"), java_hash("Health")]);
        assert_eq!(order.len(), 2);
    }

    #[test]
    fn partial_matching_follows_compare_nbt() {
        let actual = parse("{a:1,list:[{x:1},{y:2}],c:{d:1b,e:2}}").unwrap();
        for (pattern, want) in [
            ("{a:1}", true),
            ("{a:1b}", false),
            ("{list:[{y:2}]}", true),
            ("{list:[]}", false),
            ("{c:{d:1b}}", true),
            ("{c:{d:1b,f:1}}", false),
        ] {
            assert_eq!(matches(&parse(pattern).unwrap(), Some(&actual)), want, "{pattern}");
        }
    }

    #[test]
    fn merge_and_equality_ignore_key_order() {
        let mut a = parse("{x:{y:1,z:2},w:1}").unwrap().as_compound().cloned().unwrap();
        a.merge(parse("{x:{y:5},v:[]}").unwrap().as_compound().unwrap());
        assert_eq!(Tag::Compound(a), parse("{v:[],w:1,x:{z:2,y:5}}").unwrap());
    }
}
