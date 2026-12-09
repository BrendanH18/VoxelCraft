//! `pack.mcmeta`: its `pack`, `overlays` and `features` sections
//! (`PackMetadataSection`, `OverlayMetadataSection`,
//! `FeatureFlagsMetadataSection`), Java 26.4's data pack format
//! (`SharedConstants.DATA_PACK_FORMAT_MAJOR`/`_MINOR`, `PackFormat`) and
//! what a pack's declared formats make of it (`PackCompatibility`).

use std::fmt;

use serde_json::Value;

/// `PackFormat`: a major and a minor version. `i32::MAX` is Java's
/// "unknown" (a fallback pack) and the top of a `major.*` range.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PackFormat {
    pub major: i32,
    pub minor: i32,
}

impl PackFormat {
    pub const fn new(major: i32, minor: i32) -> Self {
        Self { major, minor }
    }

    /// `PackFormat.minorRange`: this version up to every minor of its major.
    pub const fn minor_range(self) -> (Self, Self) {
        (self, Self::new(self.major, i32::MAX))
    }
}

impl fmt::Display for PackFormat {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.minor == i32::MAX { write!(f, "{}.*", self.major) } else { write!(f, "{}.{}", self.major, self.minor) }
    }
}

/// Java 26.4's data pack format (`DetectedVersion.BUILT_IN`'s
/// `PackFormat.of(129, 0)`; 26.3's was 121.0).
pub const DATA_PACK_FORMAT: PackFormat = PackFormat::new(129, 0);
/// `PackFormat.lastPreMinorVersion(SERVER_DATA)`: the last format before
/// minor versions, up to which `pack_format` and `supported_formats` are
/// still read.
pub const LAST_PRE_MINOR_VERSION: i32 = 81;
/// `FeatureFlags`' names, in registry order. VoxelCraft worlds enable only
/// `minecraft:vanilla` (no Experiments screen).
pub const FEATURE_FLAGS: [&str; 4] = [
    "minecraft:vanilla",
    "minecraft:trade_rebalance",
    "minecraft:redstone_experiments",
    "minecraft:minecart_improvements",
];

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
    pub fn for_version((min, max): (PackFormat, PackFormat), current: PackFormat) -> Self {
        if min.major == i32::MAX {
            Self::Unknown
        } else if max < current {
            Self::TooOld
        } else if current < min {
            Self::TooNew
        } else {
            Self::Compatible
        }
    }

    pub fn is_compatible(self) -> bool {
        self == Self::Compatible
    }

    /// `pack.incompatible.*`, under the pack's name on the Data Packs screen.
    pub fn description(self) -> &'static str {
        match self {
            Self::TooOld => "(Made for an older version of Minecraft)",
            Self::TooNew => "(Made for a newer version of Minecraft)",
            Self::Unknown => "(Broken or incompatible)",
            Self::Compatible => "",
        }
    }

    /// `pack.incompatible.confirm.*`, asked before selecting such a pack.
    pub fn confirmation(self) -> &'static str {
        match self {
            Self::TooOld => "This pack was made for an older version of Minecraft and may no longer work correctly.",
            Self::TooNew => "This pack was made for a newer version of Minecraft and may not work correctly.",
            Self::Unknown => {
                "This pack is broken or made for an unknown version of Minecraft and may not work correctly."
            }
            Self::Compatible => "",
        }
    }
}

/// What `Pack.readPackMetadata` keeps of a `pack.mcmeta`.
#[derive(Clone, Debug, PartialEq)]
pub struct Metadata {
    /// The description component's text.
    pub description: String,
    /// The declared formats, `[MAX, MAX]` for the fallback (description
    /// only) reading.
    pub formats: (PackFormat, PackFormat),
    pub compatibility: Compatibility,
    /// `features.enabled`: the feature flags the pack needs.
    pub features: Vec<String>,
    /// The overlay folders that apply to [`DATA_PACK_FORMAT`], in the
    /// file's order (later ones win).
    pub overlays: Vec<String>,
    /// What `LOGGER.warn` would have said while reading it.
    pub warnings: Vec<String>,
}

/// `Pack.readPackMetadata` for a data pack. `Err` is a pack Java leaves out
/// of the list ("Missing metadata in pack", "Failed to read pack metadata").
pub fn read(bytes: &[u8]) -> Result<Metadata, String> {
    let root: Value = serde_json::from_slice(bytes).map_err(|e| format!("Failed to read pack metadata: {e}"))?;
    let Some(pack) = root.get("pack") else { return Err("Missing metadata".into()) };
    let mut warnings = Vec::new();
    let (description, formats) = match server_section(pack) {
        Ok(read) => read,
        Err(e) => {
            warnings.push(format!("Error reading pack metadata, attempting fallback type: {e}"));
            let description = pack
                .get("description")
                .ok_or_else(|| format!("Failed to read pack metadata: No key description in {pack}"))
                .and_then(|d| component_text(d, 0).map_err(|e| format!("Failed to read pack metadata: {e}")))?;
            let unknown = PackFormat::new(i32::MAX, 0);
            (description, (unknown, unknown))
        }
    };
    let features = match root.get("features") {
        None => Vec::new(),
        Some(section) => features(section).map_err(|e| format!("Failed to read pack metadata: {e}"))?,
    };
    let overlays = match root.get("overlays") {
        None => Vec::new(),
        Some(section) => overlays(section, &mut warnings).map_err(|e| format!("Failed to read pack metadata: {e}"))?,
    };
    Ok(Metadata {
        description,
        formats,
        compatibility: Compatibility::for_version(formats, DATA_PACK_FORMAT),
        features,
        overlays,
        warnings,
    })
}

/// The `pack` section with `PackMetadataSection.SERVER_TYPE`'s codec.
fn server_section(pack: &Value) -> Result<(String, (PackFormat, PackFormat)), String> {
    let o = pack.as_object().ok_or_else(|| format!("Not a JSON object: {pack}"))?;
    let description = component_text(o.get("description").ok_or("No key description in MapLike")?, 0)?;
    let format = Intermediary {
        min: o.get("min_format").map(|v| pack_format(v, 0)).transpose()?,
        max: o.get("max_format").map(|v| pack_format(v, i32::MAX)).transpose()?,
        format: o.get("pack_format").map(int).transpose()?,
        supported: o.get("supported_formats").map(int_range).transpose()?,
    };
    let range = format.validate(true, false, "Pack", "supported_formats")?;
    Ok((description, range))
}

/// `FeatureFlags.CODEC` under `features.enabled`.
fn features(section: &Value) -> Result<Vec<String>, String> {
    let list = section.get("enabled").and_then(Value::as_array).ok_or("No key enabled in MapLike")?;
    let mut out = Vec::new();
    let mut unknown = Vec::new();
    for v in list {
        let id = v.as_str().ok_or_else(|| format!("Not a string: {v}"))?;
        let full = if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") };
        if FEATURE_FLAGS.contains(&full.as_str()) {
            if !out.contains(&full) {
                out.push(full);
            }
        } else {
            unknown.push(full);
        }
    }
    if unknown.is_empty() { Ok(out) } else { Err(format!("Unknown feature ids: {}", unknown.join(", "))) }
}

/// `OverlayMetadataSection.SERVER_TYPE`: the overlay folders that apply now.
fn overlays(section: &Value, warnings: &mut Vec<String>) -> Result<Vec<String>, String> {
    let entries = section.get("entries").and_then(Value::as_array).ok_or("No key entries in MapLike")?;
    let mut read = Vec::new();
    for e in entries {
        let o = e.as_object().ok_or_else(|| format!("Not a JSON object: {e}"))?;
        let directory = o.get("directory").and_then(Value::as_str).ok_or("No key directory in MapLike")?;
        let valid = !directory.is_empty()
            && directory.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'));
        if !valid {
            return Err(format!("{directory} is not accepted directory name"));
        }
        let min = o.get("min_format").map(|v| pack_format(v, 0)).transpose()?;
        // `OVERLAY_CODEC` takes `min_format`'s major as the main format.
        let format = Intermediary {
            min,
            max: o.get("max_format").map(|v| pack_format(v, i32::MAX)).transpose()?,
            format: min.map(|m| m.major),
            supported: o.get("formats").map(int_range).transpose()?,
        };
        read.push((directory.to_string(), format));
    }
    // `PackFormat.validateHolderList`.
    let oldest = read.iter().map(|(_, f)| f.effective_min_major()).min().unwrap_or(i32::MAX);
    let mut out = Vec::new();
    for (directory, format) in read {
        if format.min.is_none() && format.max.is_none() && format.supported.is_none() {
            warnings.push(format!("Unknown or broken overlay entry {directory}"));
            continue;
        }
        let context = format!("Overlay \"{directory}\"");
        let (min, max) = format.validate(false, oldest <= LAST_PRE_MINOR_VERSION, &context, "formats")?;
        if min <= DATA_PACK_FORMAT && DATA_PACK_FORMAT <= max {
            out.push(directory);
        }
    }
    Ok(out)
}

/// `Codec.INT` on a JSON value.
fn int(v: &Value) -> Result<i32, String> {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64)).map(|n| n as i32).ok_or_else(|| format!("Not a number: {v}"))
}

fn non_negative(v: &Value) -> Result<i32, String> {
    let n = int(v)?;
    if n < 0 { Err(format!("Value must be non-negative: {n}")) } else { Ok(n) }
}

/// `PackFormat.BOTTOM_CODEC`/`TOP_CODEC`: `major` or `[major, minor]`,
/// a missing minor being `default_minor`.
fn pack_format(v: &Value, default_minor: i32) -> Result<PackFormat, String> {
    match v {
        Value::Array(list) => {
            if list.is_empty() || list.len() > 256 {
                return Err(format!("List must have between 1 and 256 elements: {v}"));
            }
            let major = non_negative(&list[0])?;
            let minor = match list.get(1) {
                Some(m) => non_negative(m)?,
                None => default_minor,
            };
            list.iter().skip(2).try_for_each(|n| non_negative(n).map(|_| ()))?;
            Ok(PackFormat::new(major, minor))
        }
        _ => Ok(PackFormat::new(non_negative(v)?, default_minor)),
    }
}

/// `InclusiveRange.codec(Codec.INT)`: `n`, `[min, max]` or
/// `{"min_inclusive": min, "max_inclusive": max}`.
fn int_range(v: &Value) -> Result<(i32, i32), String> {
    let (min, max) = match v {
        Value::Array(list) if list.len() == 2 => (int(&list[0])?, int(&list[1])?),
        Value::Array(_) => return Err(format!("Input is not a list of 2 elements: {v}")),
        Value::Object(o) => (
            int(o.get("min_inclusive").ok_or("No key min_inclusive in MapLike")?)?,
            int(o.get("max_inclusive").ok_or("No key max_inclusive in MapLike")?)?,
        ),
        _ => {
            let n = int(v)?;
            (n, n)
        }
    };
    if min > max {
        return Err(format!("min_inclusive must be less than or equal to max_inclusive: {min} > {max}"));
    }
    Ok((min, max))
}

/// `PackFormat.IntermediaryFormat`.
struct Intermediary {
    min: Option<PackFormat>,
    max: Option<PackFormat>,
    format: Option<i32>,
    supported: Option<(i32, i32)>,
}

impl Intermediary {
    fn effective_min_major(&self) -> i32 {
        match (self.min, self.supported) {
            (Some(min), Some((s, _))) => min.major.min(s),
            (Some(min), None) => min.major,
            (None, Some((s, _))) => s,
            (None, None) => i32::MAX,
        }
    }

    /// `IntermediaryFormat.validate`, with Java's error messages.
    fn validate(
        &self,
        has_pack_format: bool,
        require_old: bool,
        context: &str,
        old_field: &str,
    ) -> Result<(PackFormat, PackFormat), String> {
        let last = LAST_PRE_MINOR_VERSION;
        if self.min.is_some() != self.max.is_some() {
            return Err(format!("{context} missing field, must declare both min_format and max_format"));
        }
        if require_old && self.supported.is_none() {
            return Err(format!(
                "{context} missing required field {old_field}, must be present in all overlays for any overlays to work \
                 across game versions"
            ));
        }
        if let (Some(min), Some(max)) = (self.min, self.max) {
            let (major_min, major_max) = (min.major, max.major);
            if min > max {
                return Err(format!("{context} min_format ({min}) is greater than max_format ({max})"));
            }
            if major_min > last && !require_old {
                if self.supported.is_some() {
                    return Err(format!(
                        "{context} key {old_field} is deprecated starting from pack format {}. Remove {old_field} from \
                         your pack.mcmeta.",
                        last + 1
                    ));
                }
                if has_pack_format && self.format.is_some() {
                    self.check_main_format(major_min, major_max)?;
                }
            } else {
                let Some((old_min, old_max)) = self.supported else {
                    return Err(format!(
                        "{context} declares support for format {major_min}, but game versions supporting formats 15 to \
                         {last} require a {old_field} field. Add \"{old_field}\": [{major_min}, {last}] or require a \
                         version greater or equal to {}.0.",
                        last + 1
                    ));
                };
                if old_min != major_min {
                    return Err(format!(
                        "{context} version declaration mismatch between {old_field} (from {old_min}) and min_format \
                         ({min})"
                    ));
                }
                if old_max != major_max && old_max != last {
                    return Err(format!(
                        "{context} version declaration mismatch between {old_field} (up to {old_max}) and max_format \
                         ({max})"
                    ));
                }
                if has_pack_format {
                    if self.format.is_none() {
                        return Err(Self::missing_pack_format(context, major_min));
                    }
                    self.check_main_format(major_min, major_max)?;
                }
            }
            return Ok((min, max));
        }
        if let Some((min, max)) = self.supported {
            if max > last {
                return Err(format!(
                    "{context} declares support for version newer than {last}, but is missing mandatory fields \
                     min_format and max_format"
                ));
            }
            if has_pack_format {
                if self.format.is_none() {
                    return Err(Self::missing_pack_format(context, min));
                }
                self.check_main_format(min, max)?;
            }
            return Ok((PackFormat::new(min, 0), PackFormat::new(max, 0)));
        }
        match self.format {
            Some(main) if has_pack_format => {
                if main > last {
                    Err(format!(
                        "{context} declares support for version newer than {last}, but is missing mandatory fields \
                         min_format and max_format"
                    ))
                } else {
                    let f = PackFormat::new(main, 0);
                    Ok((f, f))
                }
            }
            _ => Err(format!("{context} could not be parsed, missing format version information")),
        }
    }

    fn missing_pack_format(context: &str, min: i32) -> String {
        let last = LAST_PRE_MINOR_VERSION;
        format!(
            "{context} declares support for formats up to {last}, but game versions supporting formats 15 to {last} \
             require a pack_format field. Add \"pack_format\": {min} or require a version greater or equal to {}.0.",
            last + 1
        )
    }

    /// `validatePackFormatForRange`.
    fn check_main_format(&self, min: i32, max: i32) -> Result<(), String> {
        let main = self.format.unwrap_or(min);
        if main < min || main > max {
            Err(format!("Pack declared support for versions {min} to {max} but declared main format is {main}"))
        } else if main < 15 {
            Err("Multi-version packs cannot support minimum version of less than 15, since this will leave versions \
                 in range unable to load pack."
                .into())
        } else {
            Ok(())
        }
    }
}

/// A text component's plain text (`ComponentSerialization.CODEC`): a
/// string, a list, or an object's `text` (or a `translate` key's
/// `fallback`, else the key) and its `extra`. Styles are dropped.
pub fn component_text(v: &Value, depth: usize) -> Result<String, String> {
    if depth > 16 {
        return Err("Too many nested components".into());
    }
    match v {
        Value::String(s) => Ok(s.clone()),
        Value::Number(n) => Ok(n.to_string()),
        Value::Bool(b) => Ok(b.to_string()),
        Value::Array(parts) if !parts.is_empty() => parts.iter().map(|p| component_text(p, depth + 1)).collect(),
        Value::Object(o) => {
            let own = if let Some(text) = o.get("text") {
                component_text(text, depth + 1)?
            } else if let Some(key) = o.get("translate").and_then(Value::as_str) {
                o.get("fallback").and_then(Value::as_str).map_or_else(|| translate(key), str::to_string)
            } else if let Some(key) = o.get("keybind").and_then(Value::as_str) {
                key.to_string()
            } else if ["selector", "score", "nbt", "object"].iter().any(|k| o.contains_key(*k)) {
                String::new()
            } else {
                return Err(format!("No key text in {v}"));
            };
            match o.get("extra") {
                Some(extra) => Ok(own + &component_text(extra, depth + 1)?),
                None => Ok(own),
            }
        }
        _ => Err(format!("Not a text component: {v}")),
    }
}

/// The few `en_us` strings a pack description is likely to name.
fn translate(key: &str) -> String {
    match key {
        "dataPack.vanilla.description" => "The default data for Minecraft",
        "dataPack.vanilla.name" => "Default",
        _ => key,
    }
    .to_string()
}
