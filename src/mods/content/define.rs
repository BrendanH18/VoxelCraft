//! v1.13 Track 1: reads and checks block and item definitions
//! (`content/blocks/*.json`, `content/items/*.json`; docs/mods.md, "Custom
//! blocks and items").
//!
//! Everything here is a mod's data, so nothing may panic on it: a wrong
//! field becomes a [`Problem`] naming its file and field, and the mod is
//! refused with all of them. An unknown field is only a warning, so that a
//! definition written for a later version still loads.

use serde_json::{Map, Value};

use crate::item::{Tier, ToolKind};

/// A content file's size limit (docs/mods.md, "A mod package").
pub const MAX_FILE: usize = 64 * 1024;
/// States one block may have.
pub const MAX_STATES: usize = 64;
/// Named properties besides `facing` or `axis`.
pub const MAX_PROPERTIES: usize = 4;
/// Boxes in a `shape` list.
pub const MAX_BOXES: usize = 8;
/// Problems listed for one mod; more are left out.
pub const MAX_PROBLEMS: usize = 20;
const MAX_NAME: usize = 64;
const MAX_WORD: usize = 32;
const MAX_TEXT: usize = 128;
const MAX_LORE: usize = 16;

/// The creative tabs a definition may name (`CreativeModeTabs`' categories),
/// or `none`.
pub const TABS: [&str; 12] = [
    "building_blocks",
    "colored_blocks",
    "natural_blocks",
    "functional_blocks",
    "redstone_blocks",
    "tools_and_utilities",
    "combat",
    "food_and_drinks",
    "ingredients",
    "spawn_eggs",
    "op_blocks",
    "none",
];

/// Something wrong with one field of one file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Problem {
    /// `content/blocks/ruby_ore.json`, or empty for the whole mod.
    pub file: String,
    /// `tool.speed`, or empty for the whole file.
    pub field: String,
    pub text: String,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for part in [&self.file, &self.field] {
            if !part.is_empty() {
                write!(f, "{part}: ")?;
            }
        }
        f.write_str(&self.text)
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Shape {
    Cube,
    Cross,
    None,
    /// `[x0, y0, z0, x1, y1, z1]` in sixteenths, for the block facing north.
    Boxes(Vec<[u8; 6]>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Render {
    Opaque,
    Cutout,
    Translucent,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FacingMode {
    None,
    Axis,
    Horizontal,
    All,
}

impl FacingMode {
    /// The property it adds, with its values. The first is the default.
    pub fn property(self) -> Option<(&'static str, &'static [&'static str])> {
        match self {
            Self::None => None,
            Self::Axis => Some(("axis", &["y", "x", "z"])),
            Self::Horizontal => Some(("facing", &["north", "south", "west", "east"])),
            Self::All => Some(("facing", &["north", "south", "west", "east", "up", "down"])),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Drops {
    Itself,
    Nothing,
    /// `<mod>:blocks/<name>` from the mod's data pack.
    Loot,
}

#[derive(Clone, PartialEq, Debug)]
pub struct BlockDef {
    /// The English name shown to players.
    pub title: String,
    /// Texture ids for the block facing north: +X, -X, +Y, -Y, +Z, -Z.
    /// Empty where the definition gives none.
    pub textures: [String; 6],
    pub shape: Shape,
    pub render: Render,
    /// Infinite for a block that can't be broken (`-1`).
    pub hardness: f32,
    pub resistance: f32,
    pub tool: Option<ToolKind>,
    /// The harvest level needed for drops, when it needs the right tool.
    pub level: Option<u8>,
    /// A Java `SoundType`, such as `STONE`.
    pub sound: &'static str,
    pub light: u8,
    pub opacity: u8,
    pub facing: FacingMode,
    /// The named properties, sorted by name; each first value is the default.
    pub properties: Vec<(String, Vec<String>)>,
    pub drops: Drops,
    pub flammable: bool,
    pub gravity: bool,
    pub random_ticks: bool,
    pub max_stack: u8,
    /// A creative tab of [`TABS`]; `None` leaves the block out of them.
    pub tab: Option<&'static str>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ToolDef {
    pub kind: ToolKind,
    pub tier: Tier,
    /// Mining speed on the blocks it suits.
    pub speed: f32,
    /// Attack damage and attacks a second, as the tooltip shows them.
    pub damage: f32,
    pub attack_speed: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct FoodDef {
    pub nutrition: u8,
    pub saturation: f32,
    pub can_always_eat: bool,
}

#[derive(Clone, PartialEq, Debug)]
pub struct ItemDef {
    pub title: String,
    /// The texture id of its icon; empty when the definition gives none.
    pub texture: String,
    pub max_stack: u8,
    /// Uses before it breaks; 0 for an item that doesn't wear.
    pub durability: u16,
    pub rarity: Rarity,
    pub tool: Option<ToolDef>,
    pub food: Option<FoodDef>,
    pub fuel_ticks: u32,
    pub glint: bool,
    pub lore: Vec<String>,
    pub tab: Option<&'static str>,
}

/// `[a-z][a-z0-9_]{1,31}` and not a reserved word (docs/mods.md).
pub fn valid_mod_id(id: &str) -> bool {
    (2..=32).contains(&id.len())
        && id.starts_with(|c: char| c.is_ascii_lowercase())
        && word(id)
        && !matches!(id, "minecraft" | "voxelcraft" | "mod")
}

/// A block's or item's own name: `[a-z0-9_]{1,64}`.
pub fn valid_name(name: &str) -> bool {
    (1..=MAX_NAME).contains(&name.len()) && word(name)
}

/// A property's name or value: `[a-z0-9_]{1,32}`.
pub fn valid_word(text: &str) -> bool {
    (1..=MAX_WORD).contains(&text.len()) && word(text)
}

fn word(text: &str) -> bool {
    text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

/// `ruby_ore` as `Ruby Ore`, for a definition without a `name`.
fn title_of(name: &str) -> String {
    let words = name.split('_').filter(|w| !w.is_empty()).map(|w| {
        let (first, rest) = w.split_at(1);
        first.to_ascii_uppercase() + rest
    });
    words.collect::<Vec<_>>().join(" ")
}

/// Reads the fields of one JSON object, noting what is wrong as it goes.
struct Fields<'a> {
    map: &'a Map<String, Value>,
    file: &'a str,
    /// `tool.` inside the `tool` object.
    prefix: &'static str,
    problems: &'a mut Vec<Problem>,
}

impl<'a> Fields<'a> {
    fn problem(&mut self, field: &str, text: impl Into<String>) {
        if self.problems.len() < MAX_PROBLEMS {
            let field = format!("{}{field}", self.prefix);
            self.problems.push(Problem { file: self.file.to_owned(), field, text: text.into() });
        }
    }

    /// The field, or `None` when it is missing or null.
    fn get(&self, field: &str) -> Option<&'a Value> {
        self.map.get(field).filter(|v| !v.is_null())
    }

    fn bool(&mut self, field: &str, default: bool) -> bool {
        match self.get(field) {
            None => default,
            Some(Value::Bool(b)) => *b,
            Some(_) => {
                self.problem(field, "must be true or false");
                default
            }
        }
    }

    fn number(&mut self, field: &str, min: f32, max: f32) -> Option<f32> {
        let n = self.get(field)?.as_f64().map(|n| n as f32).filter(|n| (min..=max).contains(n));
        if n.is_none() {
            self.problem(field, format!("must be a number from {min} to {max}"));
        }
        n
    }

    fn whole(&mut self, field: &str, min: u32, max: u32) -> Option<u32> {
        let n = self.get(field)?.as_u64().and_then(|n| u32::try_from(n).ok()).filter(|n| (min..=max).contains(n));
        if n.is_none() {
            self.problem(field, format!("must be a whole number from {min} to {max}"));
        }
        n
    }

    /// One of `choices`, by name.
    fn choice<T: Copy>(&mut self, field: &str, choices: &[(&str, T)]) -> Option<T> {
        let found = self.get(field)?.as_str().and_then(|s| choices.iter().find(|(name, _)| *name == s));
        match found {
            Some(&(_, value)) => Some(value),
            None => {
                let names: Vec<&str> = choices.iter().map(|(name, _)| *name).collect();
                self.problem(field, format!("must be one of {}", names.join(", ")));
                None
            }
        }
    }

    /// A line of text for players: no control characters, not too long.
    fn text(&mut self, field: &str) -> Option<String> {
        let value = self.get(field)?;
        let line = line_of(value);
        if line.is_none() {
            self.problem(field, format!("must be 1 to {MAX_TEXT} characters of text without line breaks"));
        }
        line
    }

    fn title(&mut self, name: &str) -> String {
        self.text("name").unwrap_or_else(|| title_of(name))
    }

    fn tab(&mut self, default: &'static str) -> Option<&'static str> {
        let choices = TABS.map(|t| (t, t));
        Some(self.choice("tab", &choices).unwrap_or(default)).filter(|t| *t != "none")
    }

    fn unknown(&mut self, known: &[&str], warnings: &mut Vec<Problem>) {
        for key in self.map.keys().filter(|k| !known.contains(&k.as_str())) {
            if warnings.len() < MAX_PROBLEMS {
                let shown: String = key.chars().filter(|c| !c.is_control()).take(MAX_WORD).collect();
                warnings.push(Problem {
                    file: self.file.to_owned(),
                    field: format!("{}{shown}", self.prefix),
                    text: "is not a field this version knows, so it is ignored".into(),
                });
            }
        }
    }
}

fn line_of(value: &Value) -> Option<String> {
    let s = value.as_str()?;
    let fits = !s.trim().is_empty() && s.chars().count() <= MAX_TEXT && !s.chars().any(char::is_control);
    fits.then(|| s.to_owned())
}

/// A texture id, with Java's rule that one without a namespace is
/// `minecraft`'s.
fn texture_id(value: &Value) -> Option<String> {
    let s = value.as_str()?;
    let (space, path) = s.split_once(':').unwrap_or(("minecraft", s));
    let plain = |t: &str, slash: bool| {
        !t.is_empty()
            && t.bytes().all(|b| {
                b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.') || slash && b == b'/'
            })
    };
    let fits = s.len() <= MAX_TEXT
        && plain(space, false)
        && plain(path, true)
        && path.split('/').all(|part| !matches!(part, "" | "." | ".."));
    fits.then(|| format!("{space}:{path}"))
}

const TEXTURE_RULE: &str = "must be a texture id such as \"gems:block/ruby_ore\"";

const TOOLS: [(&str, ToolKind); 5] = [
    ("pickaxe", ToolKind::Pickaxe),
    ("shovel", ToolKind::Shovel),
    ("axe", ToolKind::Axe),
    ("hoe", ToolKind::Hoe),
    ("sword", ToolKind::Sword),
];

const TIERS: [(&str, Tier); 7] = [
    ("wood", Tier::Wood),
    ("stone", Tier::Stone),
    ("iron", Tier::Iron),
    ("gold", Tier::Gold),
    ("diamond", Tier::Diamond),
    ("netherite", Tier::Netherite),
    ("copper", Tier::Copper),
];

/// Which texture key each face takes, first match wins: +X, -X, +Y, -Y,
/// +Z, -Z of the block facing north.
const FACE_KEYS: [&[&str]; 6] = [
    &["east", "side", "all"],
    &["west", "side", "all"],
    &["up", "top", "end", "all"],
    &["down", "bottom", "end", "all"],
    &["south", "back", "side", "all"],
    &["north", "front", "side", "all"],
];
const FACE_NAMES: [&str; 6] = ["east", "west", "up", "down", "south", "north"];
const TEXTURE_KEYS: [&str; 14] =
    ["all", "side", "end", "top", "bottom", "front", "back", "north", "south", "east", "west", "up", "down", "cross"];

/// The parsed JSON object of a file, with its size and syntax checked.
fn object(file: &str, json: &str, problems: &mut Vec<Problem>) -> Option<Map<String, Value>> {
    let mut problem = |text: String| {
        problems.push(Problem { file: file.to_owned(), field: String::new(), text });
        None
    };
    if json.len() > MAX_FILE {
        return problem(format!("is larger than {} KiB", MAX_FILE / 1024));
    }
    match serde_json::from_str(json) {
        Ok(Value::Object(map)) => Some(map),
        Ok(_) => problem("must be a JSON object".into()),
        Err(e) => problem(format!("is not valid JSON: {e}")),
    }
}

/// Reads `content/blocks/<name>.json`. `None` when anything is wrong, with
/// the reasons in `problems`.
pub fn block(name: &str, json: &str, problems: &mut Vec<Problem>, warnings: &mut Vec<Problem>) -> Option<BlockDef> {
    let file = format!("content/blocks/{name}.json");
    let before = problems.len();
    let map = object(&file, json, problems)?;
    let mut f = Fields { map: &map, file: &file, prefix: "", problems };
    f.unknown(
        &[
            "name",
            "textures",
            "shape",
            "render",
            "hardness",
            "resistance",
            "tool",
            "level",
            "requires_tool",
            "sound",
            "light",
            "opacity",
            "facing",
            "properties",
            "drops",
            "flammable",
            "gravity",
            "random_ticks",
            "item",
        ],
        warnings,
    );
    let title = f.title(name);
    let shape = shape(&mut f);
    let textures = textures(&mut f, &shape);
    let renders = [("opaque", Render::Opaque), ("cutout", Render::Cutout), ("translucent", Render::Translucent)];
    let render = f.choice("render", &renders).unwrap_or(Render::Opaque);
    let hardness = match f.get("hardness").and_then(Value::as_f64) {
        Some(-1.0) => f32::INFINITY,
        _ => f.number("hardness", 0.0, 1.0e6).unwrap_or(1.0),
    };
    let resistance = f.number("resistance", 0.0, 3.6e6).unwrap_or(if hardness.is_finite() { hardness } else { 3.6e6 });
    let tool = f.choice("tool", &TOOLS);
    let level = f.choice("level", &TIERS).map_or(0, Tier::level);
    let requires_tool = f.bool("requires_tool", false);
    if requires_tool && tool.is_none() {
        f.problem("requires_tool", "needs a \"tool\", or nothing could harvest the block");
    }
    let sounds = super::sounds::NAMES;
    let sound = match f.get("sound") {
        None => "STONE",
        Some(v) => {
            let known = v.as_str().and_then(|s| sounds.iter().find(|n| n.eq_ignore_ascii_case(s)));
            if known.is_none() {
                f.problem("sound", "must be one of Java's block sound types in lower case, such as stone or wood");
            }
            known.copied().unwrap_or("STONE")
        }
    };
    let light = f.whole("light", 0, 15).unwrap_or(0) as u8;
    let solid_cube = shape == Shape::Cube && render == Render::Opaque;
    let opacity = f.whole("opacity", 0, 15).map_or(if solid_cube { 15 } else { 0 }, |n| n as u8);
    let facings = [
        ("none", FacingMode::None),
        ("axis", FacingMode::Axis),
        ("horizontal", FacingMode::Horizontal),
        ("all", FacingMode::All),
    ];
    let facing = f.choice("facing", &facings).unwrap_or(FacingMode::None);
    let properties = properties(&mut f, facing);
    let drops = f
        .choice("drops", &[("self", Drops::Itself), ("none", Drops::Nothing), ("loot", Drops::Loot)])
        .unwrap_or(Drops::Itself);
    let flammable = f.bool("flammable", false);
    let gravity = f.bool("gravity", false);
    let random_ticks = f.bool("random_ticks", false);
    let (mut max_stack, mut tab) = (64, Some("building_blocks"));
    match f.get("item") {
        None => {}
        Some(Value::Object(item)) => {
            let mut f = Fields { map: item, file: &file, prefix: "item.", problems: f.problems };
            f.unknown(&["max_stack", "tab"], warnings);
            max_stack = f.whole("max_stack", 1, 64).unwrap_or(64) as u8;
            tab = f.tab("building_blocks");
        }
        Some(_) => f.problem("item", "must be an object such as {\"max_stack\": 64}"),
    }
    (problems.len() == before).then_some(BlockDef {
        title,
        textures,
        shape,
        render,
        hardness,
        resistance,
        tool,
        level: requires_tool.then_some(level),
        sound,
        light,
        opacity,
        facing,
        properties,
        drops,
        flammable,
        gravity,
        random_ticks,
        max_stack,
        tab,
    })
}

fn shape(f: &mut Fields) -> Shape {
    let list = match f.get("shape") {
        None => return Shape::Cube,
        Some(Value::Array(list)) => list.clone(),
        Some(_) => {
            let named = [("cube", 0), ("cross", 1), ("none", 2)];
            return match f.choice("shape", &named) {
                Some(1) => Shape::Cross,
                Some(2) => Shape::None,
                _ => Shape::Cube,
            };
        }
    };
    let numbers = |v: &Value| -> Option<[u8; 6]> {
        let list = v.as_array().filter(|l| l.len() == 6)?;
        let mut out = [0; 6];
        for (to, n) in out.iter_mut().zip(list) {
            *to = n.as_u64().filter(|n| *n <= 16)? as u8;
        }
        (0..3).all(|i| out[i] < out[i + 3]).then_some(out)
    };
    let boxes: Option<Vec<[u8; 6]>> = list.iter().take(MAX_BOXES).map(numbers).collect();
    match boxes {
        Some(boxes) if !boxes.is_empty() && list.len() <= MAX_BOXES => Shape::Boxes(boxes),
        _ => {
            f.problem(
                "shape",
                format!(
                    "must be cube, cross, none or 1 to {MAX_BOXES} boxes [x0, y0, z0, x1, y1, z1] in whole sixteenths \
                     from 0 to 16, each start below its end"
                ),
            );
            Shape::Cube
        }
    }
}

fn textures(f: &mut Fields, shape: &Shape) -> [String; 6] {
    let mut out: [String; 6] = Default::default();
    let map = match f.get("textures") {
        None => return out,
        Some(Value::Object(map)) => map.clone(),
        Some(_) => {
            f.problem("textures", "must be an object such as {\"all\": \"gems:block/ruby_ore\"}");
            return out;
        }
    };
    let mut ids = std::collections::BTreeMap::new();
    let before = f.problems.len();
    for (key, value) in &map {
        let Some(key) = TEXTURE_KEYS.into_iter().find(|k| k == key) else {
            f.problem("textures", format!("the keys are {}", TEXTURE_KEYS.join(", ")));
            continue;
        };
        match texture_id(value) {
            Some(id) => {
                ids.insert(key, id);
            }
            None => f.problem(&format!("textures.{key}"), TEXTURE_RULE),
        }
    }
    // A face is only missing when no id of the file was wrong.
    if f.problems.len() > before {
        return out;
    }
    if *shape == Shape::Cross {
        match ids.get("cross").or_else(|| ids.get("all")) {
            Some(id) => out.fill(id.clone()),
            None => f.problem("textures", "a cross needs \"cross\" or \"all\""),
        }
        return out;
    }
    for (face, keys) in FACE_KEYS.iter().enumerate() {
        match keys.iter().find_map(|k| ids.get(k)) {
            Some(id) => out[face] = id.clone(),
            None => {
                f.problem("textures", format!("nothing covers the {} face; add \"all\"", FACE_NAMES[face]));
                break;
            }
        }
    }
    out
}

fn properties(f: &mut Fields, facing: FacingMode) -> Vec<(String, Vec<String>)> {
    let map = match f.get("properties") {
        None => return Vec::new(),
        Some(Value::Object(map)) => map.clone(),
        Some(_) => {
            f.problem("properties", "must be an object such as {\"lit\": [\"false\", \"true\"]}");
            return Vec::new();
        }
    };
    if map.len() > MAX_PROPERTIES {
        f.problem("properties", format!("a block may have {MAX_PROPERTIES} of them"));
        return Vec::new();
    }
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for (name, values) in &map {
        // The engine gives these a meaning of its own.
        let taken = matches!(name.as_str(), "facing" | "axis" | "waterlogged");
        if !valid_word(name) || taken {
            f.problem(
                "properties",
                "a name is 1 to 32 of a-z, 0-9 and _, and not facing, axis or waterlogged (use the \"facing\" field)",
            );
            continue;
        }
        let list: Option<Vec<String>> = values
            .as_array()
            .filter(|l| (1..=MAX_STATES).contains(&l.len()))
            .and_then(|l| l.iter().map(|v| v.as_str().filter(|v| valid_word(v)).map(str::to_owned)).collect());
        let distinct = |l: &Vec<String>| l.iter().enumerate().all(|(i, v)| !l[..i].contains(v));
        match list.filter(distinct) {
            Some(list) => out.push((name.clone(), list)),
            None => f.problem(
                &format!("properties.{name}"),
                "must be a list of different values, each a string of a-z, 0-9 and _ of 1 to 32 characters",
            ),
        }
    }
    let states = facing.property().map_or(1, |(_, v)| v.len()) * out.iter().map(|(_, v)| v.len()).product::<usize>();
    if states > MAX_STATES {
        f.problem("properties", format!("make {states} states with \"facing\"; a block may have {MAX_STATES}"));
    }
    out.sort();
    out
}

/// Reads `content/items/<name>.json`, like [`block`].
pub fn item(name: &str, json: &str, problems: &mut Vec<Problem>, warnings: &mut Vec<Problem>) -> Option<ItemDef> {
    let file = format!("content/items/{name}.json");
    let before = problems.len();
    let map = object(&file, json, problems)?;
    let mut f = Fields { map: &map, file: &file, prefix: "", problems };
    f.unknown(
        &["name", "texture", "max_stack", "durability", "rarity", "tool", "food", "fuel_ticks", "glint", "lore", "tab"],
        warnings,
    );
    let title = f.title(name);
    let texture = match f.get("texture") {
        None => String::new(),
        Some(v) => {
            let id = texture_id(v);
            if id.is_none() {
                f.problem("texture", TEXTURE_RULE);
            }
            id.unwrap_or_default()
        }
    };
    let tool = match f.get("tool") {
        None => None,
        Some(Value::Object(map)) => {
            let mut f = Fields { map, file: &file, prefix: "tool.", problems: f.problems };
            f.unknown(&["kind", "level", "speed", "damage", "attack_speed"], warnings);
            tool(&mut f)
        }
        Some(_) => {
            f.problem("tool", "must be an object with \"kind\" and \"level\"");
            None
        }
    };
    let food = match f.get("food") {
        None => None,
        Some(Value::Object(map)) => {
            let mut f = Fields { map, file: &file, prefix: "food.", problems: f.problems };
            f.unknown(&["nutrition", "saturation", "can_always_eat"], warnings);
            let nutrition = f.whole("nutrition", 0, 20);
            if nutrition.is_none() && f.get("nutrition").is_none() {
                f.problem("nutrition", "is needed");
            }
            Some(FoodDef {
                nutrition: nutrition.unwrap_or(0) as u8,
                saturation: f.number("saturation", 0.0, 20.0).unwrap_or(0.0),
                can_always_eat: f.bool("can_always_eat", false),
            })
        }
        Some(_) => {
            f.problem("food", "must be an object with \"nutrition\"");
            None
        }
    };
    if tool.is_some() && food.is_some() {
        f.problem("food", "can't be on an item that is also a tool");
    }
    let durability = f.whole("durability", 0, u32::from(u16::MAX) / 2).map(|n| n as u16);
    let durability = durability.unwrap_or_else(|| tool.map_or(0, |t| t.tier.durability()));
    let max_stack = f.whole("max_stack", 1, 64).map(|n| n as u8);
    if durability > 0 && max_stack.is_some_and(|n| n > 1) {
        f.problem("max_stack", "must be 1 for an item with durability, which every tool has");
    }
    let rarities =
        [("common", Rarity::Common), ("uncommon", Rarity::Uncommon), ("rare", Rarity::Rare), ("epic", Rarity::Epic)];
    let rarity = f.choice("rarity", &rarities).unwrap_or(Rarity::Common);
    let fuel_ticks = f.whole("fuel_ticks", 0, 1_000_000).unwrap_or(0);
    let glint = f.bool("glint", false);
    let lore: Option<Vec<String>> = match f.get("lore") {
        None => Some(Vec::new()),
        Some(v) => v.as_array().filter(|l| l.len() <= MAX_LORE).and_then(|l| l.iter().map(line_of).collect()),
    };
    if lore.is_none() {
        f.problem("lore", format!("must be up to {MAX_LORE} lines, each 1 to {MAX_TEXT} characters of text"));
    }
    let tab = f.tab(match (&tool, &food) {
        (Some(t), _) if t.kind == ToolKind::Sword => "combat",
        (Some(_), _) => "tools_and_utilities",
        (_, Some(_)) => "food_and_drinks",
        _ => "ingredients",
    });
    (problems.len() == before).then_some(ItemDef {
        title,
        texture,
        max_stack: max_stack.unwrap_or(if durability > 0 { 1 } else { 64 }),
        durability,
        rarity,
        tool,
        food,
        fuel_ticks,
        glint,
        lore: lore.unwrap_or_default(),
        tab,
    })
}

fn tool(f: &mut Fields) -> Option<ToolDef> {
    for field in ["kind", "level"] {
        if f.get(field).is_none() {
            f.problem(field, "is needed");
        }
    }
    let kind = f.choice("kind", &TOOLS);
    let tier = f.choice("level", &TIERS);
    let speed = f.number("speed", 0.0, 1000.0);
    let damage = f.number("damage", 0.0, 1000.0);
    let attack_speed = f.number("attack_speed", 0.1, 20.0);
    let (kind, tier) = (kind?, tier?);
    // Without them, the numbers of the vanilla tool of that kind and level.
    Some(ToolDef {
        kind,
        tier,
        speed: speed.unwrap_or_else(|| tier.speed()),
        damage: damage.unwrap_or_else(|| crate::mining::tool_attack_damage(kind, tier)),
        attack_speed: attack_speed.unwrap_or_else(|| crate::mining::tool_attack_speed(kind, tier) as f32),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read<T>(
        read: fn(&str, &str, &mut Vec<Problem>, &mut Vec<Problem>) -> Option<T>,
        json: &str,
    ) -> (Option<T>, Vec<String>, Vec<String>) {
        let (mut problems, mut warnings) = (Vec::new(), Vec::new());
        let def = read("ruby_ore", json, &mut problems, &mut warnings);
        let text = |list: &[Problem]| list.iter().map(Problem::to_string).collect();
        assert_eq!(def.is_none(), !problems.is_empty(), "{json}");
        (def, text(&problems), text(&warnings))
    }

    #[test]
    fn an_empty_definition_is_a_plain_block_or_item() {
        let (def, _, warnings) = read(block, "{}");
        let def = def.unwrap();
        assert!(warnings.is_empty());
        assert_eq!((def.title.as_str(), &def.shape, def.render), ("Ruby Ore", &Shape::Cube, Render::Opaque));
        assert_eq!((def.hardness, def.resistance, def.opacity, def.light), (1.0, 1.0, 15, 0));
        assert_eq!(
            (def.sound, def.drops, def.tab, def.max_stack),
            ("STONE", Drops::Itself, Some("building_blocks"), 64)
        );
        let (def, ..) = read(item, "{}");
        let def = def.unwrap();
        assert_eq!((def.title.as_str(), def.max_stack, def.durability), ("Ruby Ore", 64, 0));
        assert_eq!((def.rarity, def.tab), (Rarity::Common, Some("ingredients")));
        // A tool brings the numbers of the game's own of that kind and level.
        let (def, ..) = read(item, r#"{"tool": {"kind": "sword", "level": "iron"}}"#);
        let def = def.unwrap();
        assert_eq!((def.max_stack, def.durability, def.tab), (1, 250, Some("combat")));
        let tool = def.tool.unwrap();
        assert_eq!(tool.damage, 6.0);
        assert!((tool.attack_speed - 1.6).abs() < 1e-5);
    }

    #[test]
    fn the_examples_of_the_docs_are_accepted() {
        let docs = include_str!("../../../docs/mods.md");
        let part = docs.split("## Custom blocks and items").nth(1).unwrap().split("\n## ").next().unwrap();
        let examples: Vec<&str> = part.split("```json").skip(1).map(|t| t.split("```").next().unwrap()).collect();
        assert_eq!(examples.len(), 2);
        let (def, problems, warnings) = read(block, examples[0]);
        assert_eq!((problems, warnings), (vec![], vec![]));
        assert_eq!(def.unwrap().title, "Lucky Block");
        let (def, problems, warnings) = read(item, examples[1]);
        assert_eq!((problems, warnings), (vec![], vec![]));
        assert_eq!(def.unwrap().tool.unwrap().speed, 9.0);
    }

    #[test]
    fn a_wrong_field_is_named_with_its_file() {
        for (json, field) in [
            ("", ""),
            ("[]", ""),
            ("{\"light\": 1", ""),
            (r#"{"light": 16}"#, "light"),
            (r#"{"light": -1}"#, "light"),
            (r#"{"light": 1.5}"#, "light"),
            (r#"{"light": "7"}"#, "light"),
            (r#"{"opacity": 99999999999999999999}"#, "opacity"),
            (r#"{"hardness": -2}"#, "hardness"),
            (r#"{"hardness": 1e300}"#, "hardness"),
            (r#"{"resistance": [1]}"#, "resistance"),
            (r#"{"tool": "spoon"}"#, "tool"),
            (r#"{"level": 3}"#, "level"),
            (r#"{"requires_tool": true}"#, "requires_tool"),
            (r#"{"sound": "loud"}"#, "sound"),
            (r#"{"sound": {}}"#, "sound"),
            (r#"{"shape": "ball"}"#, "shape"),
            (r#"{"shape": []}"#, "shape"),
            (r#"{"shape": [[0, 0, 0, 16, 17, 16]]}"#, "shape"),
            (r#"{"shape": [[8, 0, 0, 8, 16, 16]]}"#, "shape"),
            (r#"{"shape": [[0, 0, 0, 16, 16]]}"#, "shape"),
            (r#"{"shape": [[0, 0, 0, 16, 16, 1.5]]}"#, "shape"),
            (r#"{"shape": "cross", "textures": {"side": "a:b"}}"#, "textures"),
            (r#"{"textures": {"side": "gems:block/ore"}}"#, "textures"),
            (r#"{"textures": {"all": "gems:../../secret"}}"#, "textures.all"),
            (r#"{"textures": {"all": "gems:/etc/passwd"}}"#, "textures.all"),
            (r#"{"textures": {"all": "Gems:Ore"}}"#, "textures.all"),
            (r#"{"textures": {"inside": "gems:ore"}}"#, "textures"),
            (r#"{"facing": "up"}"#, "facing"),
            (r#"{"properties": []}"#, "properties"),
            (r#"{"properties": {"facing": ["a"]}}"#, "properties"),
            (r#"{"properties": {"lit": []}}"#, "properties.lit"),
            (r#"{"properties": {"lit": ["a", "a"]}}"#, "properties.lit"),
            (r#"{"properties": {"lit": [true]}}"#, "properties.lit"),
            (r#"{"properties": {"lit": ["a,b=c]"]}}"#, "properties.lit"),
            (r#"{"properties": {"a": ["0"], "b": ["0"], "c": ["0"], "d": ["0"], "e": ["0"]}}"#, "properties"),
            (r#"{"facing": "all", "properties": {"n": ["0","1","2","3","4","5","6","7","8","9","a"]}}"#, "properties"),
            (r#"{"drops": "everything"}"#, "drops"),
            (r#"{"gravity": 1}"#, "gravity"),
            (r#"{"item": {"max_stack": 0}}"#, "item.max_stack"),
            (r#"{"item": {"max_stack": 65}}"#, "item.max_stack"),
            (r#"{"item": {"tab": "secret"}}"#, "item.tab"),
            (r#"{"name": "two\nlines"}"#, "name"),
            (r#"{"name": ""}"#, "name"),
        ] {
            let (_, problems, _) = read(block, json);
            let start = format!("content/blocks/ruby_ore.json: {field}{}", if field.is_empty() { "" } else { ": " });
            assert!(!problems.is_empty() && problems.iter().all(|p| p.starts_with(&start)), "{json}: {problems:?}");
        }
        for (json, field) in [
            (r#"{"max_stack": 100}"#, "max_stack"),
            (r#"{"max_stack": 2, "durability": 5}"#, "max_stack"),
            (r#"{"durability": 40000}"#, "durability"),
            (r#"{"rarity": "legendary"}"#, "rarity"),
            (r#"{"tool": "pickaxe"}"#, "tool"),
            (r#"{"tool": {"kind": "pickaxe"}}"#, "tool.level"),
            (r#"{"tool": {"kind": "pickaxe", "level": "iron", "speed": -1}}"#, "tool.speed"),
            (r#"{"tool": {"kind": "pickaxe", "level": "iron", "attack_speed": 0}}"#, "tool.attack_speed"),
            (r#"{"food": {"saturation": 1}}"#, "food.nutrition"),
            (r#"{"food": {"nutrition": 21}}"#, "food.nutrition"),
            (r#"{"tool": {"kind": "axe", "level": "iron"}, "food": {"nutrition": 2}}"#, "food"),
            (r#"{"fuel_ticks": 4294967296}"#, "fuel_ticks"),
            (r#"{"lore": "one line"}"#, "lore"),
            (r#"{"lore": ["\u0000"]}"#, "lore"),
            (r#"{"texture": 5}"#, "texture"),
        ] {
            let (_, problems, _) = read(item, json);
            let start = format!("content/items/ruby_ore.json: {field}: ");
            assert!(!problems.is_empty() && problems.iter().all(|p| p.starts_with(&start)), "{json}: {problems:?}");
        }
    }

    #[test]
    fn huge_and_nested_files_are_refused_and_problems_are_counted() {
        let (_, problems, _) = read(block, &" ".repeat(MAX_FILE + 1));
        assert_eq!(problems, ["content/blocks/ruby_ore.json: is larger than 64 KiB"]);
        let (_, problems, _) = read(block, &"[".repeat(MAX_FILE));
        assert!(problems[0].contains("is not valid JSON"), "{problems:?}");
        let many: Vec<String> = (0..2000).map(|i| format!("\"p{i}\": 1")).collect();
        let (def, _, warnings) = read(item, &format!("{{{}}}", many.join(",")));
        assert_eq!((def.is_some(), warnings.len()), (true, MAX_PROBLEMS));
        let (_, problems, _) = read(block, &format!("{{\"textures\": {{{}}}}}", many.join(",")));
        assert_eq!(problems.len(), MAX_PROBLEMS);
        // A field's name is shown without what could break a log line.
        let (_, _, warnings) = read(item, &format!("{{\"a\\n\\u0007{}\": 1}}", "b".repeat(500)));
        assert!(warnings[0].len() < 150 && !warnings[0].contains(char::is_control), "{warnings:?}");
    }
}
