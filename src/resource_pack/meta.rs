//! `pack.mcmeta`: Java 26.3's `PackMetadataSection`, `PackFormat`,
//! `PackCompatibility` and `OverlayMetadataSection` for resource packs
//! (`PackType.CLIENT_RESOURCES`).

use serde_json::{Map, Value};

use crate::commands::reader::{Position, Reader};

/// `PackFormat`: a major and minor version; `minor` [`PackFormat::ANY`]
/// stands for every minor of its major (`"104.*"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackFormat {
    pub major: i64,
    pub minor: i64,
}

impl PackFormat {
    pub const ANY: i64 = i32::MAX as i64;

    pub const fn of(major: i64, minor: i64) -> Self {
        PackFormat { major, minor }
    }
}

impl std::fmt::Display for PackFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.minor == Self::ANY { write!(f, "{}.*", self.major) } else { write!(f, "{}.{}", self.major, self.minor) }
    }
}

/// Java 26.4's resource pack format (`SharedConstants`'s
/// `RESOURCE_PACK_FORMAT_MAJOR` 104 and `_MINOR` 0; 26.3's was 97.1).
pub const FORMAT: PackFormat = PackFormat::of(104, 0);
/// `PackFormat.lastPreMinorVersion(CLIENT_RESOURCES)`: the last format
/// before minor versions, up to which `pack_format` and
/// `supported_formats` are still read.
pub const LAST_PRE_MINOR: i64 = 64;

/// `PackCompatibility`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compatibility {
    TooOld,
    TooNew,
    Unknown,
    Compatible,
}

impl Compatibility {
    /// `PackCompatibility.forVersion`.
    pub fn for_version((min, max): (PackFormat, PackFormat), game: PackFormat) -> Self {
        if min.major == PackFormat::ANY {
            Compatibility::Unknown
        } else if max < game {
            Compatibility::TooOld
        } else if game < min {
            Compatibility::TooNew
        } else {
            Compatibility::Compatible
        }
    }

    pub fn is_compatible(self) -> bool {
        self == Compatibility::Compatible
    }

    /// The suffix of its `pack.incompatible.*` keys.
    pub fn key(self) -> &'static str {
        match self {
            Compatibility::TooOld => "old",
            Compatibility::TooNew => "new",
            Compatibility::Unknown => "unknown",
            Compatibility::Compatible => "compatible",
        }
    }
}

/// What a pack's `pack.mcmeta` says.
#[derive(Clone, Debug, PartialEq)]
pub struct Metadata {
    /// The description as plain text (formatting codes removed).
    pub description: String,
    pub compatibility: Compatibility,
    /// The overlay directories that apply to [`FORMAT`], in file order.
    pub overlays: Vec<String>,
}

/// `PackFormat.BOTTOM_CODEC` (`default_minor` 0) and `TOP_CODEC`
/// (`ANY`): a non-negative major alone, or a list of one to 256
/// non-negative numbers whose first two are the major and minor.
fn format(v: &Value, default_minor: i64) -> Result<PackFormat, String> {
    let n = |v: &Value| v.as_i64().filter(|n| (0..=i32::MAX as i64).contains(n)).ok_or("not a non-negative number");
    match v {
        Value::Array(a) if (1..=256).contains(&a.len()) => {
            let major = n(&a[0])?;
            let minor = a.get(1).map(n).transpose()?.unwrap_or(default_minor);
            Ok(PackFormat::of(major, minor))
        }
        Value::Array(_) => Err("format lists have 1 to 256 numbers".into()),
        v => Ok(PackFormat::of(n(v)?, default_minor)),
    }
}

/// `InclusiveRange.codec(Codec.INT)`: a number, a `[min, max]` list or a
/// `{min_inclusive, max_inclusive}` object, with min not above max.
fn int_range(v: &Value) -> Result<(i64, i64), String> {
    let int = |v: &Value| v.as_i64().filter(|n| (i32::MIN as i64..=i32::MAX as i64).contains(n)).ok_or("not an int");
    let (a, b) = match v {
        Value::Array(a) if a.len() == 2 => (int(&a[0])?, int(&a[1])?),
        Value::Object(o) => (
            int(o.get("min_inclusive").ok_or("missing min_inclusive")?)?,
            int(o.get("max_inclusive").ok_or("missing max_inclusive")?)?,
        ),
        v => {
            let n = int(v)?;
            (n, n)
        }
    };
    if a > b { Err(format!("Range: min {a} is greater than max {b}")) } else { Ok((a, b)) }
}

/// `PackFormat.IntermediaryFormat`.
struct Intermediary {
    min: Option<PackFormat>,
    max: Option<PackFormat>,
    format: Option<i64>,
    supported: Option<(i64, i64)>,
}

impl Intermediary {
    fn read(o: &serde_json::Map<String, Value>, supported_key: &str, overlay: bool) -> Result<Self, String> {
        let min = o.get("min_format").map(|v| format(v, 0)).transpose()?;
        let max = o.get("max_format").map(|v| format(v, PackFormat::ANY)).transpose()?;
        let format = if overlay {
            min.map(|m| m.major)
        } else {
            o.get("pack_format")
                .map(|v| {
                    v.as_i64().filter(|n| (i32::MIN as i64..=i32::MAX as i64).contains(n)).ok_or("bad pack_format")
                })
                .transpose()?
        };
        let supported = o.get(supported_key).map(int_range).transpose()?;
        Ok(Intermediary { min, max, format, supported })
    }

    fn pack_format_error(&self, min: i64, max: i64) -> Option<String> {
        let main = self.format?;
        if main < min || main > max {
            Some(format!("Pack declared support for versions {min} to {max} but declared main format is {main}"))
        } else if main < 15 {
            Some("Multi-version packs cannot support minimum version of less than 15".into())
        } else {
            None
        }
    }

    /// `IntermediaryFormat.validate`.
    fn validate(
        &self,
        has_pack_format: bool,
        require_old: bool,
        old_key: &str,
    ) -> Result<(PackFormat, PackFormat), String> {
        let last = LAST_PRE_MINOR;
        if self.min.is_some() != self.max.is_some() {
            return Err("missing field, must declare both min_format and max_format".into());
        }
        if require_old && self.supported.is_none() {
            return Err(format!("missing required field {old_key}"));
        }
        if let (Some(min), Some(max)) = (self.min, self.max) {
            if min > max {
                return Err(format!("min_format ({min}) is greater than max_format ({max})"));
            }
            if min.major > last && !require_old {
                if self.supported.is_some() {
                    return Err(format!("key {old_key} is deprecated starting from pack format {}", last + 1));
                }
                if has_pack_format
                    && self.format.is_some()
                    && let Some(e) = self.pack_format_error(min.major, max.major)
                {
                    return Err(e);
                }
            } else {
                let Some((smin, smax)) = self.supported else {
                    return Err(format!("declares support for format {}, but requires a {old_key} field", min.major));
                };
                if smin != min.major {
                    return Err(format!("version declaration mismatch between {old_key} and min_format"));
                }
                if smax != max.major && smax != last {
                    return Err(format!("version declaration mismatch between {old_key} and max_format"));
                }
                if has_pack_format {
                    if self.format.is_none() {
                        return Err("requires a pack_format field".into());
                    }
                    if let Some(e) = self.pack_format_error(min.major, max.major) {
                        return Err(e);
                    }
                }
            }
            Ok((min, max))
        } else if let Some((min, max)) = self.supported {
            if max > last {
                return Err(format!(
                    "declares support for version newer than {last}, but is missing min_format and max_format"
                ));
            }
            if has_pack_format {
                if self.format.is_none() {
                    return Err("requires a pack_format field".into());
                }
                if let Some(e) = self.pack_format_error(min, max) {
                    return Err(e);
                }
            }
            Ok((PackFormat::of(min, 0), PackFormat::of(max, 0)))
        } else if has_pack_format && let Some(main) = self.format {
            if main > last {
                Err(format!("declares support for version newer than {last}, but is missing min_format and max_format"))
            } else {
                Ok((PackFormat::of(main, 0), PackFormat::of(main, 0)))
            }
        } else {
            Err("could not be parsed, missing format version information".into())
        }
    }
}

/// `ComponentSerialization.createLegacyComponentMatcher`: an explicit
/// discriminator selects one codec. Without it, take the first form that
/// decodes successfully, even if an earlier one has a malformed field.
fn component_kind<T>(
    o: &Map<String, Value>,
    field: &str,
    kinds: &[&str],
    mut parse: impl FnMut(&str) -> Option<T>,
) -> Option<T> {
    match o.get(field) {
        Some(kind) => parse(kind.as_str()?),
        None => kinds.iter().copied().find_map(parse),
    }
}

/// Parse selectors without evaluating them against a world.
fn selector(text: &str) -> Option<&str> {
    use crate::commands::selector::{ENTITIES, Selector};

    let mut reader = Reader::quiet(text);
    Selector::parse(&mut reader, ENTITIES).ok()?;
    reader.done().then_some(text)
}

/// `NbtContents` needs both a path and a data source, even when nothing
/// resolves the component. Its two display modes are mutually exclusive.
fn nbt_component(o: &Map<String, Value>) -> Option<()> {
    let mut path = Reader::quiet(o.get("nbt")?.as_str()?);
    crate::commands::nbt_path::NbtPath::parse(&mut path).ok()?;
    let flag = |key: &str| o.get(key).and_then(Value::as_bool).unwrap_or(false);
    if !path.done() || flag("interpret") && flag("plain") {
        return None;
    }
    component_kind(o, "source", &["entity", "block", "storage"], |source| {
        let target = o.get(source)?.as_str()?;
        match source {
            "entity" => selector(target).map(|_| ()),
            "storage" => crate::commands::function::identifier(target).map(|_| ()),
            "block" => {
                let mut pos = Reader::quiet(target);
                Position::parse(&mut pos, false, true).ok()?;
                pos.done().then_some(())
            }
            _ => None,
        }
    })
}

/// `ResolvableProfile` can omit the name. Check its other fields before
/// treating it as an unnamed head, without fetching a profile or skin.
fn check_profile(profile: &Map<String, Value>) -> Option<()> {
    if let Some(id) = profile.get("id") {
        let words = id.as_array()?;
        if words.len() != 4 || !words.iter().all(Value::is_number) {
            return None;
        }
    }
    if let Some(properties) = profile.get("properties") {
        // ExtraCodecs.PROPERTY_MAP accepts either the old multimap or
        // up to 16 property records. String limits count UTF-16 units.
        match properties {
            Value::Object(map) if map.len() <= 16 => {
                for values in map.values() {
                    if !values.as_array()?.iter().all(Value::is_string) {
                        return None;
                    }
                }
            }
            Value::Array(list) if list.len() <= 16 => {
                for entry in list {
                    let name = entry.get("name")?.as_str()?;
                    let value = entry.get("value")?.as_str()?;
                    if name.encode_utf16().count() > 64 || value.encode_utf16().count() > 32_767 {
                        return None;
                    }
                    if let Some(signature) = entry.get("signature")
                        && signature.as_str()?.encode_utf16().count() > 1024
                    {
                        return None;
                    }
                }
            }
            _ => return None,
        }
    }
    for field in ["texture", "cape", "elytra"] {
        if let Some(id) = profile.get(field) {
            crate::commands::function::identifier(id.as_str()?)?;
        }
    }
    if let Some(model) = profile.get("model")
        && !matches!(model.as_str()?, "wide" | "slim")
    {
        return None;
    }
    Some(())
}

/// Java 26.4.1 `AtlasSprite` and `PlayerSprite` default plain-text
/// fallbacks. The `object` discriminator may be omitted.
fn object_label(o: &Map<String, Value>) -> Option<String> {
    fn short(id: &str) -> Option<&str> {
        crate::commands::function::identifier(id)?;
        Some(id.strip_prefix("minecraft:").or_else(|| id.strip_prefix(':')).unwrap_or(id))
    }
    component_kind(o, "object", &["atlas", "player"], |kind| match kind {
        "atlas" => {
            let sprite = short(o.get("sprite")?.as_str()?)?;
            let atlas = match o.get("atlas") {
                Some(a) => short(a.as_str()?)?,
                None => "blocks",
            };
            Some(if atlas == "blocks" { format!("[{sprite}]") } else { format!("[{sprite}@{atlas}]") })
        }
        "player" => {
            if let Some(hat) = o.get("hat") {
                hat.as_bool()?;
            }
            let name = match o.get("player")? {
                Value::String(name) => name,
                Value::Object(profile) => {
                    check_profile(profile)?;
                    let Some(name) = profile.get("name") else { return Some("[unknown player head]".into()) };
                    name.as_str()?
                }
                _ => return None,
            };
            (name.len() <= 16 && name.bytes().all(|c| c.is_ascii_graphic())).then(|| format!("[{name} head]"))
        }
        _ => None,
    })
}

/// `ComponentSerialization.CODEC` as plain text, with translations from
/// the active language. As in `Component.getString`, a selector shows its
/// source, unresolved scores and NBT contribute nothing, and an object
/// shows its fallback. All of them keep their `extra` siblings.
pub fn component_text(v: &Value) -> Option<String> {
    // The separator and fallback codecs require components, even though
    // older pack descriptions here also accept bare numbers and booleans.
    fn nested(v: &Value, out: &mut String) -> Option<()> {
        match v {
            Value::Number(_) | Value::Bool(_) => None,
            _ => walk(v, out),
        }
    }

    fn contents(kind: &str, o: &Map<String, Value>, out: &mut String) -> Option<()> {
        match kind {
            "text" => out.push_str(o.get("text")?.as_str()?),
            "translatable" => {
                let key = o.get("translate")?.as_str()?;
                let fallback = o.get("fallback").and_then(Value::as_str).unwrap_or(key);
                out.push_str(&super::lang::text(key, fallback));
            }
            "keybind" => out.push_str(o.get("keybind")?.as_str()?),
            "selector" => {
                let source = selector(o.get("selector")?.as_str()?)?;
                if let Some(separator) = o.get("separator") {
                    nested(separator, &mut String::new())?;
                }
                out.push_str(source);
            }
            "score" => {
                let score = o.get("score")?;
                score.get("name")?.as_str()?;
                score.get("objective")?.as_str()?;
            }
            "nbt" => nbt_component(o)?,
            "object" => {
                let label = object_label(o)?;
                match o.get("fallback") {
                    Some(fallback) => nested(fallback, out)?,
                    None => out.push_str(&label),
                }
            }
            _ => return None,
        }
        Some(())
    }

    fn walk(v: &Value, out: &mut String) -> Option<()> {
        match v {
            Value::String(s) => out.push_str(s),
            Value::Number(n) => out.push_str(&n.to_string()),
            Value::Bool(b) => out.push_str(&b.to_string()),
            Value::Array(a) if !a.is_empty() => {
                for c in a {
                    walk(c, out)?;
                }
            }
            Value::Object(o) => {
                const KINDS: &[&str] = &["text", "translatable", "keybind", "score", "selector", "nbt", "object"];
                component_kind(o, "type", KINDS, |kind| contents(kind, o, out))?;
                if let Some(extra) = o.get("extra") {
                    walk(extra, out)?;
                }
            }
            _ => return None,
        }
        Some(())
    }
    let mut out = String::new();
    walk(v, &mut out)?;
    Some(strip_formatting(&out))
}

/// Removes `§` formatting codes, which the game's font doesn't draw.
pub fn strip_formatting(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

/// `OverlayMetadataSection`'s directory names.
fn valid_overlay_dir(d: &str) -> bool {
    !d.is_empty() && d.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// `Pack.readPackMetadata` for a resource pack: `None` when the pack isn't
/// listed (no `pack` section, a description that isn't a component, an
/// unreadable file or overlays section). A `pack` section whose formats
/// don't validate falls back to its description alone, which makes the
/// pack [`Compatibility::Unknown`] (`PackMetadataSection.FALLBACK_TYPE`).
pub fn read(bytes: &[u8]) -> Result<Metadata, String> {
    let json: Value = serde_json::from_slice(bytes).map_err(|e| format!("pack.mcmeta: {e}"))?;
    let pack = json.get("pack").and_then(Value::as_object).ok_or("pack.mcmeta has no pack section")?;
    let description = component_text(pack.get("description").ok_or("pack.mcmeta has no description")?)
        .ok_or("pack.mcmeta's description isn't text")?;
    let range = Intermediary::read(pack, "supported_formats", false)
        .and_then(|f| f.validate(true, false, "supported_formats"))
        .map_err(|e| log::warn!("Pack {e}; reading its description alone"))
        .unwrap_or((PackFormat::of(PackFormat::ANY, 0), PackFormat::of(PackFormat::ANY, 0)));
    let compatibility = Compatibility::for_version(range, FORMAT);
    let overlays = match json.get("overlays") {
        None => Vec::new(),
        Some(section) => overlays(section)?,
    };
    Ok(Metadata { description, compatibility, overlays })
}

/// `OverlayMetadataSection.overlaysForVersion(FORMAT)`, validated as
/// `PackFormat.validateHolderList` does.
fn overlays(section: &Value) -> Result<Vec<String>, String> {
    let entries = section.get("entries").and_then(Value::as_array).ok_or("overlays have no entries")?;
    let mut read = Vec::new();
    for e in entries {
        let o = e.as_object().ok_or("an overlay entry isn't an object")?;
        let dir = o.get("directory").and_then(Value::as_str).ok_or("an overlay has no directory")?;
        if !valid_overlay_dir(dir) {
            return Err(format!("{dir} is not accepted directory name"));
        }
        read.push((Intermediary::read(o, "formats", true)?, dir.to_string()));
    }
    let lowest = read
        .iter()
        .map(|(f, _)| match (f.min, f.supported) {
            (Some(m), Some(s)) => m.major.min(s.0),
            (Some(m), None) => m.major,
            (None, Some(s)) => s.0,
            (None, None) => i64::MAX,
        })
        .min()
        .unwrap_or(i64::MAX);
    let mut out = Vec::new();
    for (f, dir) in read {
        if f.min.is_none() && f.max.is_none() && f.supported.is_none() {
            log::warn!("Unknown or broken overlay entry {dir}");
            continue;
        }
        let (min, max) =
            f.validate(false, lowest <= LAST_PRE_MINOR, "formats").map_err(|e| format!("Overlay \"{dir}\" {e}"))?;
        if min <= FORMAT && FORMAT <= max {
            out.push(dir);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn compat(json: &str) -> Compatibility {
        read(json.as_bytes()).unwrap().compatibility
    }

    #[test]
    fn formats_check_as_java_26_4_does() {
        // 26.4's own: 104.0, and ranges reaching it.
        assert_eq!(
            compat(r#"{"pack":{"description":"x","min_format":104,"max_format":104}}"#),
            Compatibility::Compatible
        );
        assert_eq!(
            compat(r#"{"pack":{"description":"x","min_format":[104,0],"max_format":[104,0]}}"#),
            Compatibility::Compatible
        );
        assert_eq!(
            compat(r#"{"pack":{"description":"x","min_format":[104,1],"max_format":105}}"#),
            Compatibility::TooNew
        );
        assert_eq!(
            compat(r#"{"pack":{"description":"x","min_format":90,"max_format":[103,5]}}"#),
            Compatibility::TooOld
        );
        assert_eq!(
            compat(r#"{"pack":{"description":"x","min_format":90,"max_format":110}}"#),
            Compatibility::Compatible
        );
        // Old packs: pack_format up to 64 alone, or with supported_formats.
        assert_eq!(compat(r#"{"pack":{"description":"x","pack_format":34}}"#), Compatibility::TooOld);
        assert_eq!(
            compat(r#"{"pack":{"description":"x","pack_format":34,"supported_formats":[34,64]}}"#),
            Compatibility::TooOld
        );
        // A format past 64 without min_format/max_format, and broken
        // declarations, fall back to the description: unknown.
        assert_eq!(compat(r#"{"pack":{"description":"x","pack_format":104}}"#), Compatibility::Unknown);
        assert_eq!(compat(r#"{"pack":{"description":"x"}}"#), Compatibility::Unknown);
        assert_eq!(compat(r#"{"pack":{"description":"x","min_format":104}}"#), Compatibility::Unknown);
        assert_eq!(compat(r#"{"pack":{"description":"x","min_format":105,"max_format":104}}"#), Compatibility::Unknown);
        assert_eq!(
            compat(r#"{"pack":{"description":"x","min_format":104,"max_format":104,"supported_formats":[104,104]}}"#),
            Compatibility::Unknown
        );
        // Spanning the switch: supported_formats must agree.
        assert_eq!(
            compat(
                r#"{"pack":{"description":"x","pack_format":60,"supported_formats":[60,64],"min_format":60,"max_format":104}}"#
            ),
            Compatibility::Compatible
        );
        assert_eq!(
            compat(r#"{"pack":{"description":"x","pack_format":60,"min_format":60,"max_format":104}}"#),
            Compatibility::Unknown
        );
    }

    #[test]
    fn unlisted_packs_and_descriptions() {
        assert!(read(b"{").is_err());
        assert!(read(br#"{"other":{}}"#).is_err());
        assert!(read(br#"{"pack":{"min_format":104,"max_format":104}}"#).is_err());
        let m = read(
            "{\"pack\":{\"description\":[{\"text\":\"\u{a7}6Gold \"},{\"text\":\"pack\",\"extra\":[\"!\"]}],\"min_format\":104,\"max_format\":104}}"
                .as_bytes(),
        )
        .unwrap();
        assert_eq!(m.description, "Gold pack!");
    }

    #[test]
    fn rich_descriptions_read_as_unresolved_plain_text() {
        use serde_json::json;

        // Java 26.4.1 ComponentSerialization.CODEC and Component.getString().
        for (component, expected) in [
            (json!({"selector":"@p"}), "@p"),
            (json!({"type":"selector","text":"ignored","selector":"@a"}), "@a"),
            (json!({"score":{},"selector":"@a"}), "@a"),
            (json!({"score":{"name":"*","objective":"points"}}), ""),
            (json!({"nbt":"Name","storage":"demo:pack"}), ""),
            (json!({"nbt":"Health","entity":"@s","extra":["HP"]}), "HP"),
            (json!({"nbt":"Name","entity":false,"storage":"demo:pack"}), ""),
            (json!({"object":"atlas","sprite":"minecraft:block/stone"}), "[block/stone]"),
            (json!({"sprite":"demo:logo","atlas":"minecraft:gui"}), "[demo:logo@gui]"),
            (json!({"type":"object","player":"Mira"}), "[Mira head]"),
            (json!({"sprite":false,"player":"Mira"}), "[Mira head]"),
            (json!({"object":"player","player":{}}), "[unknown player head]"),
            (json!({"player":{"id":[0,1,2,3],"properties":{"textures":["a"]}}}), "[unknown player head]"),
            (json!({"player":{"name":"Mira","properties":[{"name":"textures","value":"a"}]}}), "[Mira head]"),
            (json!({"player":{"name":"Mira"},"fallback":{"text":"M","extra":["!"]}}), "M!"),
            (json!({"player":"Mira","fallback":{"selector":"@e[type=pig]"}}), "@e[type=pig]"),
        ] {
            assert_eq!(component_text(&component).as_deref(), Some(expected), "{component}");
        }
    }

    #[test]
    fn malformed_rich_descriptions_are_still_rejected() {
        use serde_json::json;

        for component in [
            json!({}),
            json!({"type":"unknown","text":"ignored"}),
            json!({"selector":"@bad"}),
            json!({"selector":"@p","separator":{}}),
            json!({"selector":"@p","separator":false}),
            json!({"score":{"name":"*"}}),
            json!({"score":{"name":1,"objective":"x"}}),
            json!({"type":"score","score":{},"selector":"@p"}),
            json!({"nbt":"Name"}),
            json!({"nbt":"Name","source":"entity","block":"~ ~ ~"}),
            json!({"nbt":"Health","entity":"@s","plain":true,"interpret":true}),
            json!({"object":"atlas","fallback":"no sprite"}),
            json!({"sprite":"demo:badge","fallback":0}),
            json!({"object":"atlas","sprite":false,"player":"Mira"}),
            json!({"object":"player","player":false}),
            json!({"player":{"id":"bad"}}),
            json!({"player":{"name":"Mira","properties":[{"name":"textures"}]}}),
            json!({"player":{"name":"Mira","model":"default"}}),
            json!({"player":{"name":"Mira","texture":"Invalid!"}}),
            json!({"object":"unknown","sprite":"demo:badge"}),
            json!({"text":"pack","extra":[{"player":"Mira","fallback":{}}]}),
        ] {
            let value = json!({"pack":{"description":component,"min_format":104,"max_format":104}});
            assert!(read(value.to_string().as_bytes()).is_err(), "{value}");
        }
    }

    #[test]
    fn overlays_apply_by_format() {
        let m = read(
            br#"{"pack":{"description":"x","min_format":90,"max_format":110},
                "overlays":{"entries":[{"min_format":104,"max_format":104,"directory":"now"},
                {"min_format":105,"max_format":106,"directory":"later"}]}}"#,
        )
        .unwrap();
        assert_eq!(m.overlays, ["now"]);
        assert!(read(br#"{"pack":{"description":"x"},"overlays":{"entries":[{"min_format":104,"max_format":104,"directory":"a/b"}]}}"#).is_err());
    }
}
