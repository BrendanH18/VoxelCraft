//! v1.1 Track 5: the Java 26.3 item components a stack carries in its
//! interned [`StackExtra`] slot, which block entities and Adventure mode
//! read:
//!
//! - `lock` (`LockCode`, an `ItemPredicate`): a container or beacon placed
//!   from the item takes it (`BaseContainerBlockEntity`
//!   `applyImplicitComponents`), and only a player holding a matching item
//!   in the main hand (or a spectator) opens it (`LockCode.canUnlock`).
//! - `can_place_on` and `can_break` (`AdventureModePredicate`, a list of
//!   `BlockPredicate`s): what an Adventure player may use the item on
//!   (`ItemStack.useOn`) or break with it (`Player.blockActionRestricted`).
//! - `profile` (`ResolvableProfile`): a player head's owner. Offline only
//!   its name is kept (no id, skin or properties are fetched); it names the
//!   head (`PlayerHeadItem.getName`, "%s's Head").
//! - `note_block_sound`: the sound a player head above a note block plays
//!   (`NoteBlock.getCustomSoundId`).
//!
//! The parts of these predicates VoxelCraft can't evaluate are refused when
//! read (a `/give` reports it), never approximated. Block predicates take
//! `blocks` (an id, a list of ids or a block tag the game knows) and, since
//! v1.10 Track 6, `state` (`StatePropertiesPredicate`), `nbt` (tested
//! against the block entity's data) and `components`/`predicates`
//! (`DataComponentMatchers`, kept and saved, which Java's
//! `BlockPredicate.matches(BlockInWorld)` never tests in Adventure mode);
//! item predicates take `items` (ids or, since v1.10 Track 6, an item
//! tag), `count` and the exact `minecraft:custom_name` component.
//!
//! Like [`super::components::StackPayload`], the slot is interned: `Copy`,
//! pointer-sized, equal exactly when the components are. Saves store the
//! components' JSON (Java's component codecs, with Java ids), base64
//! encoded, as the stack string's last field.

use serde_json::{Map, Value, json};

use super::components::{dye_from_id, dye_id};
use crate::color::DyeColor;
use crate::content::fish_variant::{AXOLOTL_VARIANTS, Pattern, SalmonSize};
use crate::world::block::Block;

/// `MinMaxBounds.Ints`: `count` as a number or `{min, max}`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, Default)]
pub struct Ints {
    pub min: Option<i64>,
    pub max: Option<i64>,
}

impl Ints {
    pub fn matches(self, n: i64) -> bool {
        self.min.is_none_or(|m| n >= m) && self.max.is_none_or(|m| n <= m)
    }

    fn is_any(self) -> bool {
        self.min.is_none() && self.max.is_none()
    }

    fn from_json(v: &Value) -> Option<Self> {
        if let Some(n) = v.as_i64() {
            return Some(Self { min: Some(n), max: Some(n) });
        }
        let o = v.as_object()?;
        if o.keys().any(|k| k != "min" && k != "max") {
            return None;
        }
        let bound = |k: &str| match o.get(k) {
            None => Some(None),
            Some(v) => v.as_i64().map(Some),
        };
        Some(Self { min: bound("min")?, max: bound("max")? })
    }

    fn to_json(self) -> Value {
        match (self.min, self.max) {
            (Some(a), Some(b)) if a == b => json!(a),
            _ => {
                let mut o = Map::new();
                if let Some(a) = self.min {
                    o.insert("min".into(), json!(a));
                }
                if let Some(b) = self.max {
                    o.insert("max".into(), json!(b));
                }
                Value::Object(o)
            }
        }
    }
}

/// A Java id with its namespace (`minecraft:` when none is given).
fn full_id(id: &str) -> String {
    if id.contains(':') { id.to_owned() } else { format!("minecraft:{id}") }
}

/// A `HolderSet`'s JSON: one id, a `#tag` or a list of ids.
fn ids_from_json(v: &Value) -> Option<Vec<String>> {
    match v {
        Value::String(s) => Some(vec![s.clone()]),
        Value::Array(a) if !a.is_empty() => {
            a.iter().map(|v| v.as_str().filter(|s| !s.starts_with('#')).map(str::to_owned)).collect()
        }
        _ => None,
    }
}

fn ids_to_json(ids: &[String]) -> Value {
    match ids {
        [one] => json!(one),
        _ => json!(ids),
    }
}

/// `ItemPredicate`, as far as VoxelCraft can test it.
#[derive(Clone, PartialEq, Eq, Debug, Hash, Default)]
pub struct ItemPredicate {
    /// `items`: Java item ids (no tags).
    pub items: Option<Vec<String>>,
    pub count: Ints,
    /// `components`' exact `minecraft:custom_name`, as plain text.
    pub custom_name: Option<String>,
}

impl ItemPredicate {
    /// `ItemPredicate.test` on a stack, `None` being the empty stack (whose
    /// count is 0 and whose item is air).
    pub fn test(&self, stack: Option<&crate::inventory::Stack>) -> bool {
        if let Some(items) = &self.items {
            let Some(s) = stack else { return false };
            let pass = |id: &String| match id.strip_prefix('#') {
                // v1.10 Track 6: an item tag (a `HolderSet` named by `#`).
                Some(tag) => crate::loot_data::tagged("item", tag, &crate::content::advanced_tooltip::java_id(s)),
                None => crate::java_registry::item(id, "") == Some(s.item),
            };
            if !items.iter().any(pass) {
                return false;
            }
        }
        if !self.count.matches(stack.map_or(0, |s| i64::from(s.count))) {
            return false;
        }
        match &self.custom_name {
            Some(name) => stack.and_then(|s| s.name.as_str()) == Some(name.as_str()),
            None => true,
        }
    }

    /// `LockCode.NO_LOCK`: the empty predicate, which every hand passes.
    pub fn is_empty(&self) -> bool {
        self.items.is_none() && self.count.is_any() && self.custom_name.is_none()
    }

    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or("an item predicate is a compound")?;
        let mut p = Self::default();
        for (key, value) in o {
            match key.as_str() {
                "items" => {
                    if let Some(tag) = value.as_str().and_then(|s| s.strip_prefix('#')) {
                        // v1.10 Track 6: an item tag, kept as `#namespace:path`.
                        let tag = full_id(tag);
                        if !crate::commands::tags::known("item", crate::loot_data::short_id(&tag)) {
                            return Err(format!("the item tag #{tag} isn't known"));
                        }
                        p.items = Some(vec![format!("#{tag}")]);
                        continue;
                    }
                    let ids = ids_from_json(value).ok_or("items is an id, a #tag or a list of ids")?;
                    for id in &ids {
                        if crate::java_registry::item(id, "").is_none() {
                            return Err(format!("unknown item: {id}"));
                        }
                    }
                    p.items = Some(ids.iter().map(|id| full_id(id)).collect());
                }
                "count" => p.count = Ints::from_json(value).ok_or("count is a number or {min, max}")?,
                "components" => {
                    let c = value.as_object().ok_or("components is a compound")?;
                    for (k, v) in c {
                        match k.trim_start_matches("minecraft:") {
                            "custom_name" => {
                                p.custom_name = Some(plain_text(v).ok_or("custom_name must be plain text")?.to_owned());
                            }
                            other => return Err(format!("the {other} component can't be matched here")),
                        }
                    }
                }
                other => return Err(format!("item predicates' {other} isn't supported")),
            }
        }
        Ok(p)
    }

    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        if let Some(items) = &self.items {
            o.insert("items".into(), ids_to_json(items));
        }
        if !self.count.is_any() {
            o.insert("count".into(), self.count.to_json());
        }
        if let Some(name) = &self.custom_name {
            o.insert("components".into(), json!({"minecraft:custom_name": name}));
        }
        Value::Object(o)
    }
}

/// Plain text: a string, or a text component with only `text`.
fn plain_text(v: &Value) -> Option<&str> {
    match v {
        Value::String(s) => Some(s),
        Value::Object(o) if o.len() == 1 => o.get("text")?.as_str(),
        _ => None,
    }
}

/// The blocks one `BlockPredicate` names.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub enum BlockSet {
    /// Java block ids.
    Ids(Vec<String>),
    /// A block tag (`#minecraft:logs`).
    Tag(String),
}

/// `BlockPredicate`, as far as VoxelCraft can test it.
#[derive(Clone, PartialEq, Eq, Debug, Hash, Default)]
pub struct BlockPredicate {
    /// `blocks`; `None` matches every block.
    pub blocks: Option<BlockSet>,
    /// v1.10 Track 6: `state`, `StatePropertiesPredicate`'s JSON.
    pub state: Option<String>,
    /// v1.10 Track 6: `nbt`, the compound the block entity's data must
    /// contain, as SNBT.
    pub nbt: Option<String>,
    /// v1.10 Track 6: `components` and `predicates`
    /// (`DataComponentMatchers`), as JSON. Saved; Adventure mode's test
    /// (`matches(BlockInWorld)`) doesn't read them.
    pub components: Option<String>,
    pub predicates: Option<String>,
}

impl BlockPredicate {
    /// `matchesState`, and `nbt` against no block entity (which fails).
    pub fn matches(&self, b: Block) -> bool {
        self.matches_with(b, None)
    }

    /// `matches(BlockInWorld)`: the state, then `nbt` against the block
    /// entity's data (`saveWithFullMetadata`), if any.
    pub fn matches_with(&self, b: Block, data: Option<crate::nbt::Compound>) -> bool {
        self.matches_view(b, &|| crate::datapack::game_loot::block_view(b), data)
    }

    /// [`Self::matches_with`] for a block whose state `view` gives.
    fn matches_view(
        &self,
        b: Block,
        view: &dyn Fn() -> crate::loot_data::BlockView,
        data: Option<crate::nbt::Compound>,
    ) -> bool {
        use crate::world::java_feature as jf;
        let blocks = match &self.blocks {
            None => true,
            Some(BlockSet::Ids(ids)) => ids.iter().any(|id| jf::is_block(id, b)),
            Some(BlockSet::Tag(tag)) => crate::commands::tags::block_tagged(tag, b),
        };
        blocks
            && self.state.as_deref().is_none_or(|s| {
                serde_json::from_str::<Value>(s)
                    .ok()
                    .and_then(|v| crate::loot_data::predicate::StatePred::parse(&v).ok())
                    .is_some_and(|p| p.matches(&view()))
            })
            && self.nbt.as_deref().is_none_or(|n| {
                crate::nbt::parse(n).is_ok_and(|want| {
                    data.is_some_and(|d| crate::nbt::matches(&want, Some(&crate::nbt::Tag::Compound(d))))
                })
            })
    }

    /// Whether the test reads the block entity (`requiresNbt`).
    pub fn requires_nbt(&self) -> bool {
        self.nbt.is_some()
    }

    fn from_json(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or("a block predicate is a compound")?;
        let mut p = Self::default();
        for (key, value) in o {
            match key.as_str() {
                "blocks" => {
                    if let Some(tag) = value.as_str().and_then(|s| s.strip_prefix('#')) {
                        let tag = full_id(tag);
                        if !crate::world::java_feature::knows_tag(&tag) {
                            return Err(format!("the block tag #{tag} isn't known"));
                        }
                        p.blocks = Some(BlockSet::Tag(tag));
                    } else {
                        let ids = ids_from_json(value).ok_or("blocks is an id, a #tag or a list of ids")?;
                        for id in &ids {
                            if crate::java_registry::block(id, "").is_none() {
                                return Err(format!("unknown block: {id}"));
                            }
                        }
                        p.blocks = Some(BlockSet::Ids(ids.iter().map(|id| full_id(id)).collect()));
                    }
                }
                "state" => {
                    // `StatePropertiesPredicate.CODEC`: each property a
                    // string (numbers and booleans as written) or `{min, max}`.
                    let props = value.as_object().ok_or("state is a compound of properties")?;
                    let scalar = |v: &Value| matches!(v, Value::String(_) | Value::Number(_) | Value::Bool(_));
                    for (k, m) in props {
                        let range = m
                            .as_object()
                            .is_some_and(|r| r.keys().all(|k| k == "min" || k == "max") && r.values().all(scalar));
                        if !scalar(m) && !range {
                            return Err(format!("state: {k} is a value or {{min, max}}"));
                        }
                    }
                    crate::loot_data::predicate::StatePred::parse(value)?;
                    p.state = Some(value.to_string());
                }
                "nbt" => {
                    // `TagParser.LENIENT_CODEC`: an SNBT string or a compound.
                    let tag = match value {
                        Value::String(text) => crate::nbt::parse(text).map_err(|e| format!("nbt: {e:?}"))?,
                        Value::Object(_) => crate::loot_data::json_nbt(value),
                        _ => return Err("nbt is a compound".into()),
                    };
                    if !matches!(tag, crate::nbt::Tag::Compound(_)) {
                        return Err("nbt is a compound".into());
                    }
                    p.nbt = Some(tag.to_snbt());
                }
                "components" => {
                    let c = value.as_object().ok_or("components is a compound")?;
                    for k in c.keys() {
                        let short = k.strip_prefix("minecraft:").unwrap_or(k);
                        if !crate::commands::item_predicate::COMPONENTS.contains(&short) {
                            return Err(format!("unknown component: {k}"));
                        }
                    }
                    p.components = Some(value.to_string());
                }
                "predicates" => {
                    let c = value.as_object().ok_or("predicates is a compound")?;
                    for (k, v) in c {
                        let short = k.strip_prefix("minecraft:").unwrap_or(k);
                        if !crate::commands::item_predicate::PREDICATES.contains(&short) {
                            return Err(format!("unknown component predicate: {k}"));
                        }
                        crate::loot_data::predicate::ComponentPred::parse(k, v)?;
                    }
                    p.predicates = Some(value.to_string());
                }
                other => return Err(format!("block predicates' {other} isn't supported")),
            }
        }
        Ok(p)
    }

    fn to_json(&self) -> Value {
        let mut o = Map::new();
        match &self.blocks {
            None => {}
            Some(BlockSet::Ids(ids)) => {
                o.insert("blocks".into(), ids_to_json(ids));
            }
            Some(BlockSet::Tag(tag)) => {
                o.insert("blocks".into(), json!(format!("#{tag}")));
            }
        }
        let parsed = |s: &Option<String>| s.as_deref().and_then(|s| serde_json::from_str::<Value>(s).ok());
        if let Some(v) = parsed(&self.state) {
            o.insert("state".into(), v);
        }
        if let Some(n) = &self.nbt {
            o.insert("nbt".into(), json!(n));
        }
        if let Some(v) = parsed(&self.components) {
            o.insert("components".into(), v);
        }
        if let Some(v) = parsed(&self.predicates) {
            o.insert("predicates".into(), v);
        }
        Value::Object(o)
    }
}

/// `AdventureModePredicate`: any of its block predicates.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub struct AdventurePredicate(pub Vec<BlockPredicate>);

impl AdventurePredicate {
    /// `test(BlockInWorld)` for a block with no block entity.
    pub fn test(&self, b: Block) -> bool {
        self.0.iter().any(|p| p.matches(b))
    }

    /// v1.10 Track 6: `test(BlockInWorld)` at `pos`, the block entity's
    /// data read only when a predicate's `nbt` needs it.
    pub fn test_at(&self, world: &crate::world::World, pos: glam::IVec3) -> bool {
        use crate::datapack::game_loot::{block_view, block_view_at};
        use crate::loot_data::Env;
        let Some(b) = world.get_block(pos) else { return false };
        // v1.13 Track 14: with what the blocks beside it decide.
        let view = || block_view_at(world, pos).unwrap_or_else(|| block_view(b));
        let mut data: Option<Option<crate::nbt::Compound>> = None;
        self.0.iter().any(|p| {
            if p.requires_nbt() && data.is_none() {
                data = Some(crate::datapack::game_loot::WorldEnv(world).block_entity_nbt(pos));
            }
            p.matches_view(b, &view, data.clone().flatten())
        })
    }

    /// The `compactListCodec`: one predicate or a non-empty list.
    pub fn from_json(v: &Value) -> Result<Self, String> {
        match v {
            Value::Array(a) if a.is_empty() => Err("the list of block predicates is empty".into()),
            Value::Array(a) => Ok(Self(a.iter().map(BlockPredicate::from_json).collect::<Result<_, _>>()?)),
            v => Ok(Self(vec![BlockPredicate::from_json(v)?])),
        }
    }

    fn to_json(&self) -> Value {
        match self.0.as_slice() {
            [one] => one.to_json(),
            all => Value::Array(all.iter().map(BlockPredicate::to_json).collect()),
        }
    }

    /// `computeTooltip`: each distinct block the predicates name, or
    /// "Can't be used" (`item.canUse.unknown`) when one names none. A tag's
    /// blocks are listed as Java's `HolderSet` streams them.
    pub fn tooltip(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for p in &self.0 {
            let blocks: Vec<Block> = match &p.blocks {
                None => return vec!["Unknown".into()],
                Some(BlockSet::Ids(ids)) => ids.iter().filter_map(|id| crate::java_registry::block(id, "")).collect(),
                Some(BlockSet::Tag(tag)) => crate::world::java_feature::tag_blocks(tag),
            };
            for b in blocks {
                let name = b.canonical().base().name().to_owned();
                if !out.contains(&name) {
                    out.push(name);
                }
            }
        }
        out
    }
}

/// `ResolvableProfile`: offline, only the owner's name.
#[derive(Clone, PartialEq, Eq, Debug, Hash)]
pub struct Profile {
    pub name: String,
}

/// The components of a [`StackExtra`].
#[derive(Clone, PartialEq, Eq, Debug, Hash, Default)]
pub struct Extra {
    pub lock: Option<ItemPredicate>,
    pub can_place_on: Option<AdventurePredicate>,
    pub can_break: Option<AdventurePredicate>,
    pub profile: Option<Profile>,
    pub note_block_sound: Option<String>,
    /// v1.8 Track 1: `custom_data` (`CustomData`), the compound as SNBT
    /// with its keys in order, so equal data is one interned value. Never
    /// an empty compound. The game's own data (`voxelcraft`) isn't here.
    pub custom_data: Option<String>,
    /// `bucket_entity_data` is a separate CustomData component. Keep the
    /// SNBT so float health and byte flags survive stack and command saves.
    pub bucket_entity_data: Option<String>,
    /// `sulfur_cube_content` is the swallowed stack's template as SNBT.
    pub sulfur_cube_content: Option<String>,
    /// Appearance components are independent of `bucket_entity_data`.
    pub axolotl_variant: Option<u8>,
    pub salmon_size: Option<SalmonSize>,
    pub tropical_fish_pattern: Option<Pattern>,
    pub tropical_fish_base_color: Option<DyeColor>,
    pub tropical_fish_pattern_color: Option<DyeColor>,
    /// v1.8 Track 3: `custom_model_data`, which a resource pack's item
    /// definitions read.
    pub custom_model_data: Option<CustomModelData>,
    /// v1.8 Track 3: `item_model`, the item definition the stack is drawn
    /// from (`namespace:path`).
    pub item_model: Option<String>,
    /// v1.10 Track 7: `container_loot` (`SeededContainerLoot`): the loot
    /// table a container placed from this item rolls when first opened.
    pub container_loot: Option<ContainerLoot>,
    /// v1.10 Track 7: `tooltip_display` (`TooltipDisplay`), when it isn't
    /// the default (shown, nothing hidden).
    pub tooltip_display: Option<TooltipDisplay>,
    /// v1.12 Track 6: `lore` (`ItemLore`): up to [`MAX_LORE`] lines, each a
    /// text component as JSON, even when it still contains a selector.
    pub lore: Vec<String>,
    /// v1.13 Track 1: the id (`gems:ruby`) of the item a
    /// [`MISSING_ITEM`](crate::mods::content::MISSING_ITEM) stands for. Not
    /// a component: the stack's text has it in a field of its own.
    pub missing: Option<String>,
    /// v1.14 Track 6: the components with a rule behind them that the stack
    /// sets or takes away itself ([`super::own`]).
    pub own: super::own::Patch,
}

/// v1.12 Track 6: `ItemLore.MAX_LINES`.
pub const MAX_LORE: usize = 256;

/// v1.10 Track 7: Java's `SeededContainerLoot`: a loot table id
/// (namespaced) and its seed, 0 for the table's own random sequence.
#[derive(Clone, PartialEq, Eq, Debug, Hash, Default)]
pub struct ContainerLoot {
    pub loot_table: String,
    pub seed: i64,
}

impl ContainerLoot {
    /// `SeededContainerLoot.CODEC`: `loot_table`, and `seed` (a long, 0
    /// when absent).
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or("container_loot is a compound")?;
        let id = o.get("loot_table").and_then(Value::as_str).ok_or("container_loot needs a loot_table")?;
        let loot_table = valid_id(id).ok_or_else(|| format!("invalid loot table id: {id}"))?;
        let seed = match o.get("seed") {
            None => 0,
            Some(n) => n.as_i64().ok_or("container_loot: seed is a long")?,
        };
        Ok(Self { loot_table, seed })
    }

    pub fn to_json(&self) -> Value {
        if self.seed == 0 {
            json!({"loot_table": self.loot_table})
        } else {
            json!({"loot_table": self.loot_table, "seed": self.seed})
        }
    }
}

/// v1.10 Track 7: Java's `TooltipDisplay`: whether the whole tooltip is
/// hidden, and the components whose lines are (namespaced ids, in order,
/// once each).
#[derive(Clone, PartialEq, Eq, Debug, Hash, Default)]
pub struct TooltipDisplay {
    pub hide_tooltip: bool,
    pub hidden_components: Vec<String>,
    /// v1.14 Track 6: `split_lines` off: long lines aren't wrapped.
    pub whole_lines: bool,
}

impl TooltipDisplay {
    /// `TooltipDisplay.CODEC`: `hide_tooltip` (false when absent),
    /// `split_lines` (true when absent) and `hidden_components`, a list of
    /// data component type ids.
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or("tooltip_display is a compound")?;
        let flag = |key: &str, default: bool| match o.get(key) {
            None => Ok(default),
            Some(Value::Bool(b)) => Ok(*b),
            Some(Value::Number(n)) => Ok(n.as_f64() != Some(0.0)),
            Some(_) => Err(format!("tooltip_display: {key} is a boolean")),
        };
        let hide_tooltip = flag("hide_tooltip", false)?;
        let whole_lines = !flag("split_lines", true)?;
        let mut hidden_components = Vec::new();
        for c in o.get("hidden_components").and_then(Value::as_array).into_iter().flatten() {
            let id = c.as_str().ok_or("tooltip_display: hidden_components are component ids")?;
            let id = valid_id(id).ok_or_else(|| format!("invalid component id: {id}"))?;
            if !hidden_components.contains(&id) {
                hidden_components.push(id);
            }
        }
        Ok(Self { hide_tooltip, hidden_components, whole_lines })
    }

    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        if self.hide_tooltip {
            o.insert("hide_tooltip".into(), json!(true));
        }
        if !self.hidden_components.is_empty() {
            o.insert("hidden_components".into(), json!(self.hidden_components));
        }
        if self.whole_lines {
            o.insert("split_lines".into(), json!(false));
        }
        Value::Object(o)
    }

    /// `TooltipDisplay.shows`: whether the lines of `component` (with or
    /// without `minecraft:`) show.
    pub fn shows(&self, component: &str) -> bool {
        let short = component.trim_start_matches("minecraft:");
        !self.hide_tooltip && !self.hidden_components.iter().any(|c| c.trim_start_matches("minecraft:") == short)
    }
}

/// A namespaced resource location, or `None` when `id` isn't one.
fn valid_id(id: &str) -> Option<String> {
    let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
    crate::resource_pack::stack::valid_location(ns, path).then(|| format!("{ns}:{path}"))
}

/// v1.10 Track 7: whether `stack`'s `tooltip_display` hides its whole
/// tooltip (`ItemStack.getTooltipLines` outside the creative screen).
pub fn hides_tooltip(stack: &crate::inventory::Stack) -> bool {
    stack.extra.is_some_and(|e| e.tooltip_display.as_ref().is_some_and(|t| t.hide_tooltip))
}

/// v1.10 Track 7: whether the tooltip lines of `component` show for
/// `stack` (`TooltipDisplay.shows`).
pub fn shows(stack: &crate::inventory::Stack, component: &str) -> bool {
    stack.extra.is_none_or(|e| e.tooltip_display.as_ref().is_none_or(|t| t.shows(component)))
}

/// `SeededContainerLoot.addToTooltip` is independent of the item's type
/// and of its `container` (already known contents) component.
pub fn container_loot_line(stack: &crate::inventory::Stack) -> Option<String> {
    (stack.extra.is_some_and(|e| e.container_loot.is_some()) && shows(stack, "container_loot"))
        .then(|| crate::resource_pack::lang::text("item.container.loot_table.unknown", "???????").into_owned())
}

/// v1.8 Track 3: Java's `CustomModelData`: the lists a resource pack's
/// item definitions index (`floats` kept as bits, so stacks compare and
/// hash; `colors` as `0xRRGGBB`).
#[derive(Clone, PartialEq, Eq, Debug, Hash, Default)]
pub struct CustomModelData {
    pub floats: Vec<u32>,
    pub flags: Vec<bool>,
    pub strings: Vec<String>,
    pub colors: Vec<u32>,
}

impl CustomModelData {
    /// `CustomModelData.CODEC`: each list is optional.
    pub fn from_json(v: &Value) -> Result<Self, String> {
        let o = v.as_object().ok_or("custom_model_data is a compound")?;
        let list = |k: &str| match o.get(k) {
            None => Ok(&[][..]),
            Some(Value::Array(a)) => Ok(a.as_slice()),
            Some(_) => Err(format!("custom_model_data: {k} is a list")),
        };
        let mut out = Self::default();
        for f in list("floats")? {
            // One past `f32`'s range would be infinite, which JSON can't
            // save.
            let f = f.as_f64().ok_or("custom_model_data: floats are numbers")? as f32;
            if !f.is_finite() {
                return Err("custom_model_data: floats are finite".into());
            }
            out.floats.push(f.to_bits());
        }
        for f in list("flags")? {
            out.flags.push(match f {
                Value::Bool(b) => *b,
                Value::Number(n) => n.as_f64() != Some(0.0),
                _ => return Err("custom_model_data: flags are booleans".into()),
            });
        }
        for s in list("strings")? {
            out.strings.push(s.as_str().ok_or("custom_model_data: strings are strings")?.to_owned());
        }
        for c in list("colors")? {
            // `ExtraCodecs.RGB_COLOR_CODEC`: an int, or three floats.
            out.colors.push(match c {
                Value::Number(n) => n.as_i64().ok_or("custom_model_data: colors are RGB")? as u32 & 0xFF_FFFF,
                Value::Array(a) if a.len() == 3 => {
                    let mut rgb = 0;
                    for part in a {
                        let f = part.as_f64().ok_or("custom_model_data: colors are RGB")?;
                        rgb = rgb << 8 | (f.clamp(0.0, 1.0) * 255.0).floor() as u32;
                    }
                    rgb
                }
                _ => return Err("custom_model_data: colors are RGB".into()),
            });
        }
        Ok(out)
    }

    pub fn to_json(&self) -> Value {
        let mut o = Map::new();
        if !self.floats.is_empty() {
            o.insert("floats".into(), self.floats.iter().map(|b| json!(f32::from_bits(*b))).collect());
        }
        if !self.flags.is_empty() {
            o.insert("flags".into(), json!(self.flags));
        }
        if !self.strings.is_empty() {
            o.insert("strings".into(), json!(self.strings));
        }
        if !self.colors.is_empty() {
            o.insert("colors".into(), json!(self.colors));
        }
        Value::Object(o)
    }
}

/// The Java component ids [`Extra`] models.
pub const MODELLED: [&str; 18] = [
    "axolotl/variant",
    "bucket_entity_data",
    "can_break",
    "can_place_on",
    "container_loot",
    "custom_data",
    "custom_model_data",
    "item_model",
    "lock",
    "note_block_sound",
    "profile",
    "salmon/size",
    "sulfur_cube_content",
    "tooltip_display",
    "tropical_fish/base_color",
    "tropical_fish/pattern",
    "tropical_fish/pattern_color",
    // v1.12 Track 6.
    "lore",
];

impl Extra {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// v1.8 Track 1: the `custom_data` compound, if any.
    pub fn custom_data(&self) -> Option<crate::nbt::Compound> {
        match crate::nbt::parse(self.custom_data.as_deref()?) {
            Ok(crate::nbt::Tag::Compound(c)) => Some(c),
            _ => None,
        }
    }

    /// v1.8 Track 1: sets `custom_data`; an empty compound removes it
    /// (`CustomData.set`). The game's own `voxelcraft` entry is left out.
    pub fn set_custom_data(&mut self, mut data: crate::nbt::Compound) {
        data.remove("voxelcraft");
        self.custom_data = (!data.is_empty()).then(|| crate::nbt::Tag::Compound(data).to_snbt());
    }

    /// One component from its Java JSON (`id` with or without
    /// `minecraft:`). `Ok(false)` when `id` isn't one of [`MODELLED`].
    pub fn set_json(&mut self, id: &str, v: &Value) -> Result<bool, String> {
        match id.trim_start_matches("minecraft:") {
            "lock" => self.lock = Some(ItemPredicate::from_json(v)?),
            "can_place_on" => self.can_place_on = Some(AdventurePredicate::from_json(v)?),
            "can_break" => self.can_break = Some(AdventurePredicate::from_json(v)?),
            "profile" => {
                let name = match v {
                    Value::String(s) => s.clone(),
                    Value::Object(o) if o.keys().all(|k| k == "name") => {
                        o.get("name").and_then(Value::as_str).ok_or("profile needs a name")?.to_owned()
                    }
                    _ => return Err("profile: only a player name is supported (offline)".into()),
                };
                // `ExtraCodecs.PLAYER_NAME`: 1 to 16 characters, no spaces
                // or control characters.
                if name.is_empty() || name.chars().count() > 16 || name.chars().any(|c| c <= ' ' || c == '\u{7f}') {
                    return Err(format!("invalid player name: {name}"));
                }
                self.profile = Some(Profile { name });
            }
            "note_block_sound" => {
                let id = v.as_str().ok_or("note_block_sound is a sound id")?;
                if id.is_empty() || id.contains(char::is_whitespace) {
                    return Err(format!("invalid sound id: {id}"));
                }
                self.note_block_sound = Some(full_id(id));
            }
            "axolotl/variant" => {
                let index = AXOLOTL_VARIANTS.iter().position(|&name| Some(name) == v.as_str());
                self.axolotl_variant = Some(index.ok_or("invalid axolotl variant")? as u8);
            }
            "salmon/size" => {
                self.salmon_size = Some(v.as_str().and_then(SalmonSize::from_name).ok_or("invalid salmon size")?);
            }
            "tropical_fish/pattern" => {
                self.tropical_fish_pattern =
                    Some(v.as_str().and_then(Pattern::from_name).ok_or("invalid tropical fish pattern")?);
            }
            "tropical_fish/base_color" => {
                self.tropical_fish_base_color = Some(v.as_str().and_then(dye_from_id).ok_or("invalid base color")?);
            }
            "tropical_fish/pattern_color" => {
                self.tropical_fish_pattern_color =
                    Some(v.as_str().and_then(dye_from_id).ok_or("invalid pattern color")?);
            }
            // `CustomData.CODEC`: a compound, or its SNBT text.
            key @ ("custom_data" | "bucket_entity_data" | "sulfur_cube_content") => {
                let tag = match v {
                    Value::String(id) if key == "sulfur_cube_content" && !id.starts_with('{') => {
                        let mut item = crate::nbt::Compound::new();
                        item.put("id", crate::nbt::Tag::string(id));
                        crate::nbt::Tag::Compound(item)
                    }
                    Value::String(text) => crate::nbt::parse(text).map_err(|e| format!("{key}: {e:?}"))?,
                    Value::Object(_) => crate::loot_data::json_nbt(v),
                    _ => return Err(format!("{key} is a compound")),
                };
                let crate::nbt::Tag::Compound(c) = tag else { return Err(format!("{key} is a compound")) };
                match key {
                    "custom_data" => self.set_custom_data(c),
                    "sulfur_cube_content" => self.sulfur_cube_content = Some(crate::nbt::Tag::Compound(c).to_snbt()),
                    _ => self.bucket_entity_data = Some(crate::nbt::Tag::Compound(c).to_snbt()),
                }
            }
            "custom_model_data" => self.custom_model_data = Some(CustomModelData::from_json(v)?),
            "item_model" => {
                let id = v.as_str().ok_or("item_model is an item model id")?;
                let (ns, path) = id.split_once(':').unwrap_or(("minecraft", id));
                if !crate::resource_pack::stack::valid_location(ns, path) {
                    return Err(format!("invalid item model id: {id}"));
                }
                self.item_model = Some(format!("{ns}:{path}"));
            }
            "container_loot" => self.container_loot = Some(ContainerLoot::from_json(v)?),
            "tooltip_display" => {
                let t = TooltipDisplay::from_json(v)?;
                self.tooltip_display = (t != TooltipDisplay::default()).then_some(t);
            }
            // v1.12 Track 6: `ItemLore.CODEC`, components in a list of at
            // most 256 (`sizeLimitedListOf`).
            "lore" => {
                let lines = v.as_array().ok_or("lore is a list of text components")?;
                if lines.len() > MAX_LORE {
                    return Err(format!("lore: list too long: {} > {MAX_LORE}", lines.len()));
                }
                self.lore = lines
                    .iter()
                    .map(|line| crate::commands::text::item::component(line.clone()).map(|v| v.to_string()))
                    .collect::<Result<_, _>>()
                    .map_err(|e| format!("lore: not a text component: {e}"))?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub(crate) fn to_json(&self) -> Value {
        let mut o = Map::new();
        if let Some(l) = &self.lock {
            o.insert("lock".into(), l.to_json());
        }
        if let Some(p) = &self.can_place_on {
            o.insert("can_place_on".into(), p.to_json());
        }
        if let Some(p) = &self.can_break {
            o.insert("can_break".into(), p.to_json());
        }
        if let Some(p) = &self.profile {
            o.insert("profile".into(), json!({"name": p.name}));
        }
        if let Some(s) = &self.note_block_sound {
            o.insert("note_block_sound".into(), json!(s));
        }
        if let Some(s) = &self.custom_data {
            o.insert("custom_data".into(), json!(s));
        }
        if let Some(s) = &self.bucket_entity_data {
            o.insert("bucket_entity_data".into(), json!(s));
        }
        if let Some(s) = &self.sulfur_cube_content {
            o.insert("sulfur_cube_content".into(), json!(s));
        }
        if let Some(name) = self.axolotl_variant.and_then(|i| AXOLOTL_VARIANTS.get(usize::from(i))) {
            o.insert("axolotl/variant".into(), json!(name));
        }
        if let Some(size) = self.salmon_size {
            o.insert("salmon/size".into(), json!(size.name()));
        }
        if let Some(pattern) = self.tropical_fish_pattern {
            o.insert("tropical_fish/pattern".into(), json!(pattern.name()));
        }
        if let Some(color) = self.tropical_fish_base_color {
            o.insert("tropical_fish/base_color".into(), json!(dye_id(color)));
        }
        if let Some(color) = self.tropical_fish_pattern_color {
            o.insert("tropical_fish/pattern_color".into(), json!(dye_id(color)));
        }
        if let Some(c) = &self.custom_model_data {
            o.insert("custom_model_data".into(), c.to_json());
        }
        if let Some(s) = &self.item_model {
            o.insert("item_model".into(), json!(s));
        }
        if let Some(c) = &self.container_loot {
            o.insert("container_loot".into(), c.to_json());
        }
        if let Some(t) = &self.tooltip_display {
            o.insert("tooltip_display".into(), t.to_json());
        }
        if !self.lore.is_empty() {
            let lines: Vec<Value> =
                self.lore.iter().map(|l| serde_json::from_str(l).unwrap_or_else(|_| json!(l))).collect();
            o.insert("lore".into(), Value::Array(lines));
        }
        // v1.14 Track 6: `DataComponentPatch`'s keys, `!name` for one taken
        // away.
        o.append(&mut self.own_json());
        Value::Object(o)
    }

    /// v1.14 Track 6: [`Self::own`] as a component patch's JSON.
    fn own_json(&self) -> Map<String, Value> {
        let entry = |(id, value): (&&'static str, &Option<String>)| match value {
            Some(v) => (id.to_string(), serde_json::from_str(v).unwrap_or_default()),
            None => (format!("!{id}"), json!({})),
        };
        self.own.iter().map(entry).collect()
    }

    /// The JSON of the saved field. Versions before 1.14 refuse a field with
    /// a component they don't know, and the inventory it is in with it, so
    /// [`Self::own`] rides in the game's own part of `custom_data`, which
    /// they leave out: there the stack loads without those components.
    fn saved_json(&self) -> Value {
        if self.own.is_empty() {
            return self.to_json();
        }
        let mut saved = Self { own: Default::default(), ..self.clone() }.to_json();
        let mut data = self.custom_data().unwrap_or_default();
        let mut ours = crate::nbt::Compound::new();
        ours.put("components", crate::nbt::Tag::String(Value::Object(self.own_json()).to_string()));
        data.put("voxelcraft", crate::nbt::Tag::Compound(ours));
        saved["custom_data"] = json!(crate::nbt::Tag::Compound(data).to_snbt());
        saved
    }

    /// Reads [`Self::saved_json`]. v1.14 Track 6: a component of a newer
    /// version is left out, and the stack keeps the rest.
    fn from_json(v: &Value) -> Option<Self> {
        let mut e = Self::default();
        for (k, v) in v.as_object()? {
            e.set_json(k, v).ok()?;
        }
        if let Some(own) = saved_own(&v["custom_data"]) {
            for (k, v) in &own {
                let (name, value) = match k.strip_prefix('!') {
                    Some(name) => (name, None),
                    None => (k.as_str(), Some(v)),
                };
                let Some(id) = super::own::kind(name) else { continue };
                match value.map(|v| super::own::read(id, v)).transpose() {
                    Ok(value) => _ = e.own.insert(id, value),
                    // Something it names (an effect, an item of a mod) is
                    // gone.
                    Err(_) => continue,
                }
            }
        }
        Some(e)
    }

    /// v1.14: leaves what the stack is drawn by, for those who see it in
    /// another player's hand or on them, with those of its own components
    /// that take no room.
    pub fn keep_looks(&mut self) {
        const DRAWN: [&str; 4] = ["charged_projectiles", "enchantment_glint_override", "equippable", "potion_contents"];
        let all = std::mem::take(self);
        let small = |json: &Option<String>| json.as_ref().is_none_or(|j| j.len() <= 32);
        *self = Self {
            profile: all.profile,
            axolotl_variant: all.axolotl_variant,
            salmon_size: all.salmon_size,
            tropical_fish_pattern: all.tropical_fish_pattern,
            tropical_fish_base_color: all.tropical_fish_base_color,
            tropical_fish_pattern_color: all.tropical_fish_pattern_color,
            custom_model_data: all.custom_model_data,
            item_model: all.item_model,
            missing: all.missing,
            own: all.own.into_iter().filter(|(id, json)| DRAWN.contains(id) || small(json)).collect(),
            ..Self::default()
        };
    }

    /// Interns these components; `None` when there are none.
    pub fn intern(self) -> Option<StackExtra> {
        self.intern_with_limit(usize::MAX).ok().flatten()
    }

    /// Distinguish clearing the last component from exceeding a saved
    /// field limit, without interning an unusable expanded value.
    pub(crate) fn intern_with_limit(self, limit: usize) -> Result<Option<StackExtra>, ()> {
        use std::collections::HashMap;
        use std::sync::{Mutex, OnceLock};
        if self.is_default() {
            return Ok(None);
        }
        type Key = (Option<&'static str>, &'static str);
        static TABLE: OnceLock<Mutex<HashMap<Key, &'static Interned>>> = OnceLock::new();
        let field = super::components::encode64(&serde_json::to_vec(&self.saved_json()).expect("extra JSON"));
        if field.len() > limit {
            return Err(());
        }
        let table = || TABLE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
        if let Some(&found) = table().get(&(self.missing.as_deref(), field.as_str())) {
            return Ok(Some(StackExtra(found)));
        }
        let head_name = self.profile.as_ref().map(|p| format!("{}'s head", p.name));
        // Without the lock: the stacks among its components (a crossbow's
        // projectiles, a remainder) are interned here too.
        let own = (!self.own.is_empty()).then(|| super::own::Own::of(&self.own));
        let mut table = table();
        if let Some(&found) = table.get(&(self.missing.as_deref(), field.as_str())) {
            return Ok(Some(StackExtra(found)));
        }
        crate::interned::keep(3 * field.len());
        let interned: &'static Interned = Box::leak(Box::new(Interned { extra: self, field, head_name, own }));
        table.insert((interned.extra.missing.as_deref(), interned.field.as_str()), interned);
        Ok(Some(StackExtra(interned)))
    }
}

struct Interned {
    extra: Extra,
    /// The saved field, encoded once.
    field: String,
    /// `PlayerHeadItem.getName` with the profile's name.
    head_name: Option<String>,
    /// v1.14 Track 6: [`Extra::own`], parsed.
    own: Option<super::own::Own>,
}

/// A stack's interned [`Extra`].
#[derive(Clone, Copy)]
pub struct StackExtra(&'static Interned);

impl PartialEq for StackExtra {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

impl Eq for StackExtra {}

impl std::fmt::Debug for StackExtra {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.extra.fmt(f)
    }
}

impl std::ops::Deref for StackExtra {
    type Target = Extra;
    fn deref(&self) -> &Extra {
        &self.0.extra
    }
}

impl StackExtra {
    pub fn get(self) -> &'static Extra {
        &self.0.extra
    }

    /// The saved field (unpadded base64 of the components' JSON).
    pub fn field(self) -> &'static str {
        &self.0.field
    }

    /// [`Self::field`] for a stack's text: `None` when there is only
    /// [`Extra::missing`], which that has elsewhere.
    pub fn stack_field(self) -> Option<&'static str> {
        let e = self.get();
        let bare = e.missing.is_some() && Extra { missing: None, ..e.clone() }.is_default();
        (!bare).then_some(self.0.field.as_str())
    }

    /// Reads a saved field.
    pub fn from_field(text: &str) -> Option<Option<StackExtra>> {
        if text.len() > super::components::MAX_FIELD {
            return None;
        }
        let bytes = super::components::decode64(text)?;
        Some(Extra::from_json(&serde_json::from_slice(&bytes).ok()?)?.intern())
    }

    /// v1.14 Track 6: the stack's own components, parsed once.
    pub fn own(self) -> Option<&'static super::own::Own> {
        self.0.own.as_ref()
    }

    /// A player head's name from its profile ("Steve's head").
    pub fn head_name(self) -> Option<&'static str> {
        self.0.head_name.as_deref()
    }
}

/// v1.14 Track 6: the component patch [`Extra::saved_json`] put in the saved
/// `custom_data`.
fn saved_own(custom_data: &Value) -> Option<Map<String, Value>> {
    let crate::nbt::Tag::Compound(data) = crate::nbt::parse(custom_data.as_str()?).ok()? else { return None };
    let own = data.compound("voxelcraft")?.string("components")?;
    serde_json::from_str(own).ok()
}

/// `Extra` with `f` applied, interned; the stack's other components kept.
pub fn with_extra(mut stack: crate::inventory::Stack, f: impl FnOnce(&mut Extra)) -> crate::inventory::Stack {
    // The edit may remove a mixed bucket's identifying components, or
    // add the first such component to a packed-only bucket.
    stack.upgrade_bucket();
    let mut e = stack.extra.map(|e| e.get().clone()).unwrap_or_default();
    f(&mut e);
    stack.extra = e.intern();
    stack.upgrade_bucket();
    stack
}

/// The tooltip lines Java adds for `can_break` and then `can_place_on`
/// (`ItemStack.addDetailsToTooltip`): a blank line, the grey header, then
/// each block in dark grey. `(text, dark)` per line.
/// v1.12 Track 6: `ItemLore.addToTooltip`: each line with
/// `ComponentUtils.mergeStyles(line, LORE_STYLE)`, dark purple and italic
/// wherever the line sets neither; nothing when `tooltip_display` hides
/// `lore`.
pub fn lore_lines(stack: &crate::inventory::Stack) -> Vec<crate::text::Text> {
    use crate::text::{DARK_PURPLE, Style};
    if !shows(stack, "lore") {
        return Vec::new();
    }
    let style = Style::color(DARK_PURPLE).with_italic(true);
    // v1.13 Track 1: a mod item's own lore is its default component.
    let own = |list: &[String]| list.iter().map(|l| crate::text::Text::from(l.as_str()).under(&style)).collect();
    if stack.missing().is_some() {
        return own(&["From a mod that isn't installed".to_owned()]);
    }
    match stack.extra.filter(|e| !e.lore.is_empty()) {
        Some(e) => e.lore.iter().map(|l| crate::text::decode(l).under(&style)).collect(),
        None => crate::mods::content::item_type(stack.item).map_or_else(Vec::new, |t| own(&t.def.lore)),
    }
}

pub fn tooltip_lines(stack: &crate::inventory::Stack) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let Some(e) = stack.extra else { return out };
    for (pred, header, id) in
        [(&e.can_break, "Can break:", "can_break"), (&e.can_place_on, "Can be placed on:", "can_place_on")]
    {
        // v1.10 Track 7: unless `tooltip_display` hides the component.
        if let Some(p) = pred.as_ref().filter(|_| shows(stack, id)) {
            out.push((String::new(), false));
            out.push((header.to_owned(), false));
            out.extend(p.tooltip().into_iter().map(|line| (capitalize(&line), true)));
        }
    }
    out
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::{Stack, StackName, stack_from_str, stack_to_string};
    use crate::item::Item;

    /// A float past `f32`'s range would be infinite, which the saved JSON
    /// can't hold: the stack would not load again.
    #[test]
    fn custom_model_data_takes_only_finite_floats() {
        assert!(CustomModelData::from_json(&serde_json::json!({"floats": [1e40]})).is_err());
        let data = CustomModelData::from_json(&serde_json::json!({"floats": [1.5]})).unwrap();
        assert_eq!(CustomModelData::from_json(&data.to_json()).unwrap(), data);
    }

    #[test]
    fn components_round_trip_through_the_stack_string() {
        let mut e = Extra::default();
        e.set_json(
            "minecraft:lock",
            &json!({"items": "minecraft:stick", "components": {"minecraft:custom_name": "Key"}}),
        )
        .unwrap();
        e.set_json("can_place_on", &json!([{"blocks": "stone"}, {"blocks": ["dirt", "minecraft:grass_block"]}]))
            .unwrap();
        e.set_json("can_break", &json!({"blocks": "#minecraft:logs"})).unwrap();
        e.set_json("profile", &json!("Alex")).unwrap();
        e.set_json("note_block_sound", &json!("entity.pig.ambient")).unwrap();
        let stack = Stack { extra: e.clone().intern(), ..Stack::new(crate::item::Item::STICK, 3) };
        let text = stack_to_string(Some(stack));
        let back = stack_from_str(&text).unwrap().unwrap();
        assert_eq!(back, stack);
        assert_eq!(*back.extra.unwrap(), e);
        assert!(back.stacks_with(&stack));
        assert!(!back.stacks_with(&Stack::new(Item::STICK, 3)));
        // Old strings without the field still read.
        assert_eq!(stack_from_str("5:3").unwrap().unwrap().extra, None);
    }

    #[test]
    fn locks_test_the_main_hand() {
        let lock = ItemPredicate::from_json(&json!({"items": "stick", "components": {"custom_name": "Key"}})).unwrap();
        let named = Stack { name: StackName::new("Key").unwrap(), ..Stack::new(Item::STICK, 1) };
        assert!(lock.test(Some(&named)));
        assert!(!lock.test(Some(&Stack::new(Item::STICK, 1))));
        assert!(!lock.test(None));
        let any = ItemPredicate::from_json(&json!({})).unwrap();
        assert!(any.is_empty() && any.test(None));
        let counted = ItemPredicate::from_json(&json!({"count": {"min": 2}})).unwrap();
        assert!(!counted.test(Some(&Stack::new(Item::STICK, 1))) && counted.test(Some(&Stack::new(Item::STICK, 2))));
    }

    #[test]
    fn unsupported_parts_are_refused_not_approximated() {
        // v1.10 Track 6: `state`, `nbt` and item tags are tested now; a
        // malformed one, an unknown tag or block, and the parts still
        // unmodelled are refused.
        assert!(BlockPredicate::from_json(&json!({"blocks": "stone", "state": {"lit": "true"}})).is_ok());
        assert!(BlockPredicate::from_json(&json!({"blocks": "stone", "state": {"lit": [1]}})).is_err());
        assert!(BlockPredicate::from_json(&json!({"nbt": "{}"})).is_ok());
        assert!(BlockPredicate::from_json(&json!({"nbt": "{unclosed"})).is_err());
        assert!(BlockPredicate::from_json(&json!({"blocks": "no_such_block"})).is_err());
        assert!(ItemPredicate::from_json(&json!({"items": "#minecraft:planks"})).is_ok());
        assert!(ItemPredicate::from_json(&json!({"items": "#minecraft:no_such_tag"})).is_err());
        assert!(ItemPredicate::from_json(&json!({"predicates": {}})).is_err());
        assert!(AdventurePredicate::from_json(&json!([])).is_err());
        assert!(Extra::default().set_json("profile", &json!({"id": [1, 2, 3, 4]})).is_err());
    }

    #[test]
    fn adventure_predicates_match_blocks_and_list_them() {
        let p = AdventurePredicate::from_json(&json!([{"blocks": "stone"}, {"blocks": ["dirt", "stone"]}])).unwrap();
        assert!(p.test(Block::STONE) && p.test(Block::DIRT) && !p.test(Block::COBBLESTONE));
        assert_eq!(p.tooltip(), ["stone", "dirt"]);
        let logs = AdventurePredicate::from_json(&json!({"blocks": "#logs"})).unwrap();
        assert!(logs.test(Block::LOG) && !logs.test(Block::STONE));
        let any = AdventurePredicate::from_json(&json!({})).unwrap();
        assert!(any.test(Block::STONE));
        assert_eq!(any.tooltip(), ["Unknown"]);
    }
}
