//! v1.6 Track 3: Java 26.3's data-driven loot conditions (predicates), loot
//! functions (item modifiers), number providers, the entity, item, location
//! and damage predicates they test with, and slot sources.
//!
//! Everything is parsed from Java's JSON once, into typed values, and then
//! evaluated against a [`Ctx`]: Java's `LootContext`, its parameters taken
//! from the game by the caller. The structure-loot roller in
//! `world::loot` runs its conditions and the functions it has no
//! game-specific handling for through this module, so a data pack's
//! predicate or item modifier and a built-in loot table behave the same.
//!
//! Registries are built from `(namespaced id, JSON bytes)` pairs
//! ([`Registries::from_sources`]); this module never reads pack files.

pub mod builtin;
pub mod component_preds;
pub mod condition;
pub(crate) mod enchantments;
pub mod environment;
pub mod function;
pub mod lore;
pub mod number;
pub mod predicate;
mod sets;
pub mod slot;
pub mod table;
pub mod validate;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use glam::{DVec3, IVec3};
use serde_json::Value;

use crate::inventory::Stack;
pub use crate::world::loot::Random;

pub use condition::Condition;
pub use function::Function;
pub use sets::HolderSet;

/// A namespaced id: `minecraft:` when none is given.
pub fn full_id(id: &str) -> String {
    let id = id.strip_prefix('#').unwrap_or(id);
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

/// An id without Java's default namespace.
pub fn short_id(id: &str) -> &str {
    id.strip_prefix("minecraft:").unwrap_or(id)
}

/// The game's item for a Java item id: the built-in loot tables' mapping
/// first, so their rolls are unchanged, then the one `/give` uses.
pub fn item_of(id: &str) -> Option<crate::item::Item> {
    let id = short_id(id);
    crate::world::loot::java_item(id)
        .or_else(|| crate::item::Item::from_name(id))
        .or_else(|| crate::java_registry::item(id, ""))
}

/// A JSON boolean as Java's codecs read it: `true`/`false`, or a number
/// from NBT (`1b`).
pub(crate) fn json_bool(v: &Value) -> Option<bool> {
    v.as_bool().or_else(|| v.as_f64().map(|n| n != 0.0))
}

pub(crate) fn field<'a>(v: &'a Value, key: &str) -> Result<&'a Value, String> {
    v.get(key).ok_or_else(|| format!("No key {key} in MapLike[{v}]"))
}

pub(crate) fn opt_bool(v: &Value, key: &str, default: bool) -> Result<bool, String> {
    match v.get(key) {
        None => Ok(default),
        Some(b) => json_bool(b).ok_or_else(|| format!("Not a boolean: {b}")),
    }
}

pub(crate) fn string<'a>(v: &'a Value, key: &str) -> Result<&'a str, String> {
    field(v, key)?.as_str().ok_or_else(|| format!("Not a string: {}", v[key]))
}

/// A `HolderSet` of ids: one id, a list of them, or a `#tag`.
#[derive(Clone, Debug, PartialEq)]
pub enum Ids {
    List(Vec<String>),
    Tag(String),
}

impl Ids {
    pub fn parse(v: &Value) -> Result<Self, String> {
        match v {
            Value::String(s) if s.starts_with('#') => Ok(Ids::Tag(full_id(s))),
            Value::String(s) => Ok(Ids::List(vec![full_id(s)])),
            Value::Array(a) => a
                .iter()
                .map(|e| e.as_str().map(full_id).ok_or_else(|| format!("Not an id: {e}")))
                .collect::<Result<_, _>>()
                .map(Ids::List),
            _ => Err(format!("Not a holder set: {v}")),
        }
    }

    /// Whether `id` (namespaced or not) is in the set; `kind` names the
    /// tag registry (`item`, `block`, `entity_type`, …).
    pub fn has(&self, kind: &str, id: &str) -> bool {
        let id = full_id(id);
        match self {
            Ids::List(l) => l.contains(&id),
            Ids::Tag(t) => tagged(kind, t, &id),
        }
    }
}

/// Whether the game's copy of a Java tag holds `id`.
pub fn tagged(kind: &str, tag: &str, id: &str) -> bool {
    let (tag, id) = (short_id(tag.strip_prefix('#').unwrap_or(tag)), short_id(id));
    if crate::commands::tags::known(kind, tag) {
        crate::commands::tags::tagged(kind, tag, id)
    } else {
        crate::advancement::tagged(kind, tag, id)
    }
}

/// `LootContext.EntityTarget`: which entity parameter a field names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    This,
    Attacker,
    DirectAttacker,
    AttackingPlayer,
    TargetEntity,
    InteractingEntity,
}

impl Who {
    pub const NAMES: [(&'static str, Who); 6] = [
        ("this", Who::This),
        ("attacker", Who::Attacker),
        ("direct_attacker", Who::DirectAttacker),
        ("attacking_player", Who::AttackingPlayer),
        ("target_entity", Who::TargetEntity),
        ("interacting_entity", Who::InteractingEntity),
    ];

    pub fn parse(v: &Value) -> Result<Self, String> {
        let name = v.as_str().ok_or_else(|| format!("Not an entity target: {v}"))?;
        Self::NAMES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|e| e.1)
            .ok_or_else(|| format!("Unknown entity target: {name}"))
    }
}

/// The equipment slots, in `entity::equipment::Slot` order.
pub const EQUIPMENT: [&str; 8] = ["mainhand", "offhand", "feet", "legs", "chest", "head", "body", "saddle"];

/// `EntityFlagsPredicate`'s flags.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Flags {
    pub on_ground: bool,
    pub on_fire: bool,
    pub sneaking: bool,
    pub sprinting: bool,
    pub swimming: bool,
    pub flying: bool,
    pub baby: bool,
    pub in_water: bool,
    pub fall_flying: bool,
}

/// A status effect an entity has.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectView {
    pub id: String,
    pub amplifier: i32,
    pub duration: i32,
    pub ambient: bool,
    pub visible: bool,
}

/// What `type_specific/player` reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerView {
    pub level: i32,
    pub gamemode: String,
    pub food: i32,
    pub saturation: f32,
}

/// Mob NBT kept by gameplay tables, separate from the `flags` predicate.
/// The compound is only materialized when a predicate or function asks.
#[derive(Clone, Copy, Debug)]
pub struct MobFlagView {
    pub flags: crate::entity::flags::Flags,
    pub portal_cooldown: u16,
    pub can_pick_up_loot: bool,
    pub persistent: bool,
}

/// An entity as a predicate sees it, taken from the game by the caller.
/// `handle` is the caller's own reference, given back to [`Env`] for the
/// data that is costly to take (NBT, advancements, recipes).
#[derive(Clone, Debug, Default)]
pub struct EntityView {
    pub handle: u64,
    /// Java's id, namespaced.
    pub kind: String,
    /// The scoreboard holder: a player's name or an entity's UUID text.
    pub holder: Option<String>,
    /// The custom name, for `copy_name`.
    pub custom_name: Option<String>,
    /// Styled name and Java yaw/pitch for component resolution.
    pub styled_name: crate::inventory::StackName,
    pub dead: bool,
    pub rotation: [f64; 2],
    pub bounds: Option<(DVec3, DVec3)>,
    pub pos: DVec3,
    /// Blocks per second, as measured by movement predicates.
    pub velocity: DVec3,
    pub fall_distance: f64,
    /// Java's dimension id, namespaced.
    pub dimension: String,
    pub tags: Vec<String>,
    pub team: Option<String>,
    pub flags: Flags,
    pub mob_flags: Option<MobFlagView>,
    pub equipment: [Option<Stack>; 8],
    pub effects: Vec<EffectView>,
    pub player: Option<PlayerView>,
    pub vehicle: Option<Box<EntityView>>,
    pub passenger: Option<Box<EntityView>>,
    /// `type_specific/cube_mob`'s size, `sheep`'s `sheared`, `raider`'s flags.
    pub size: Option<i32>,
    pub sheared: Option<bool>,
    pub captain: Option<bool>,
    pub in_raid: Option<bool>,
    /// v1.7 Track 2: a fishing hook's `isOpenWaterFishing`, for
    /// `type_specific/fishing_hook`; `None` for anything else.
    pub fishing_hook: Option<bool>,
    /// v1.8 Track 1: the data components the entity gives
    /// (`Entity.get`), by short id, as Java writes them: a sheep's
    /// `sheep/color`, a mooshroom's `mooshroom/variant`. The `components`
    /// sub-predicate and `copy_components` read them.
    pub components: Vec<(String, Value)>,
}

/// A block state: Java's id and its properties.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockView {
    pub id: String,
    pub properties: Vec<(String, String)>,
}

impl BlockView {
    pub fn property(&self, name: &str) -> Option<&str> {
        self.properties.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
    }
}

/// The damage that killed `this`: its type and its entities.
#[derive(Clone, Debug, Default)]
pub struct DamageView {
    /// Java's damage type, namespaced.
    pub kind: String,
    pub direct: Option<Box<EntityView>>,
    pub source: Option<Box<EntityView>>,
    pub position: Option<DVec3>,
}

/// What a loot context asks the world. Every method has a neutral answer,
/// so tests and callers without a world can leave them out.
pub trait Env {
    /// Players, scores and storage in a game roll without a command server.
    fn loot_text(&self) -> Option<&lore::GameText> {
        None
    }
    /// A block state at a position of the context's level.
    fn block(&self, _p: IVec3) -> Option<BlockView> {
        None
    }
    /// The fluid there, including `minecraft:empty` in a dry cell.
    /// `None` means the cell is unavailable.
    fn fluid(&self, _p: IVec3) -> Option<BlockView> {
        None
    }
    fn biome(&self, _p: IVec3) -> Option<String> {
        None
    }
    /// The structures whose pieces hold a position, namespaced.
    fn structures(&self, _p: IVec3) -> Vec<String> {
        Vec::new()
    }
    fn dimension(&self) -> String {
        "minecraft:overworld".into()
    }
    /// Live levels keep their immutable definition even if a later world
    /// reuses the same resource key. Lightweight contexts can give just an id.
    fn level(&self) -> Option<crate::world::terrain::Dimension> {
        crate::world::terrain::Dimension::from_id(&self.dimension())
    }
    /// Faded weather strengths for environment attributes. The thunder
    /// level is already scaled by rain.
    fn weather(&self) -> crate::atmosphere::Weather {
        crate::atmosphere::Weather { rain: f32::from(self.raining()), thunder: f32::from(self.thundering()) }
    }
    fn light(&self, _p: IVec3) -> i32 {
        15
    }
    fn can_see_sky(&self, _p: IVec3) -> bool {
        true
    }
    /// `CampfireBlock.isSmokeyPos`.
    fn smokey(&self, _p: IVec3) -> bool {
        false
    }
    fn raining(&self) -> bool {
        false
    }
    fn thundering(&self) -> bool {
        false
    }
    /// A world clock's time (`minecraft:overworld` is the day time).
    fn clock(&self, _clock: &str) -> Option<i64> {
        None
    }
    fn score(&self, _holder: &str, _objective: &str) -> Option<i32> {
        None
    }
    /// One numeric tag a path picks from a command storage.
    fn storage_number(&self, _storage: &str, _path: &str) -> Option<f64> {
        None
    }
    fn storage(&self, _storage: &str) -> Option<crate::nbt::Compound> {
        None
    }
    fn entity_slot(&self, entity: &EntityView, i: i32) -> Option<Option<Stack>> {
        Some(entity.equipment[slot::equipment_slot(i)? as usize])
    }
    fn block_slot(&self, _p: IVec3, _i: i32) -> Option<Option<Stack>> {
        None
    }
    fn entity_nbt(&self, entity: &EntityView) -> Option<crate::nbt::Compound> {
        entity.mob_flags.map(|_| entity.snapshot_data())
    }
    /// A command-backed context has the live server's selectors and
    /// styled scores. Gameplay tables can instead use their entity views.
    fn resolve_item_text(&self, _entity: &EntityView, _lines: &[Value]) -> Option<Vec<String>> {
        None
    }
    fn block_entity_nbt(&self, _p: IVec3) -> Option<crate::nbt::Compound> {
        None
    }
    /// Whether a player has an advancement done, or one criterion of it.
    fn advancement(&self, _player: &EntityView, _id: &str, _criterion: Option<&str>) -> Option<bool> {
        None
    }
    fn recipe(&self, _player: &EntityView, _id: &str) -> Option<bool> {
        None
    }
    fn stat(&self, _player: &EntityView, _kind: &str, _id: &str) -> Option<i32> {
        None
    }
    /// `exploration_map`: the map a stack becomes at `origin`, if any.
    fn exploration_map(&self, _stack: Stack, _function: &Value, _origin: DVec3) -> Option<Stack> {
        None
    }
    /// The entity a player looks at, for `type_specific/player`'s `looking_at`.
    fn looking_at(&self, _player: &EntityView) -> Option<EntityView> {
        None
    }
}

/// A world with nothing in it: every [`Env`] default.
pub struct NoEnv;
impl Env for NoEnv {}

/// Java's `LootContext`: the random it draws from, its parameters and the
/// registries references resolve in.
pub struct Ctx<'a> {
    pub env: &'a dyn Env,
    pub rng: &'a mut dyn Random,
    pub registries: Option<&'a Registries>,
    pub this: Option<&'a EntityView>,
    pub attacker: Option<&'a EntityView>,
    pub direct_attacker: Option<&'a EntityView>,
    pub attacking_player: Option<&'a EntityView>,
    pub target_entity: Option<&'a EntityView>,
    pub interacting_entity: Option<&'a EntityView>,
    pub origin: Option<DVec3>,
    /// `TOOL`: `Some(None)` is an empty hand.
    pub tool: Option<Option<Stack>>,
    pub block_state: Option<BlockView>,
    pub block_entity: Option<IVec3>,
    /// The optional CONTAINER parameter is independent of BLOCK_ENTITY.
    pub container: Option<&'a [Option<Stack>]>,
    /// v1.8 Track 1: the block entity's components
    /// (`BlockEntity.collectComponents`) as the item the game itself drops
    /// for it carries them, for `copy_components`.
    pub block_entity_item: Option<Stack>,
    pub explosion_radius: Option<f32>,
    pub damage: Option<DamageView>,
    pub enchantment_level: Option<i32>,
    pub enchantment_active: Option<bool>,
    pub luck: f32,
    /// References being evaluated, to stop a loop (`pushVisitedElement`).
    visiting: Vec<String>,
    /// Dynamic rolls and trials share one allowance across nested tables.
    /// A score or stored value can make a tiny table request billions.
    remaining_work: Option<usize>,
}

impl<'a> Ctx<'a> {
    pub fn new(env: &'a dyn Env, rng: &'a mut dyn Random) -> Self {
        Self {
            env,
            rng,
            registries: None,
            this: None,
            attacker: None,
            direct_attacker: None,
            attacking_player: None,
            target_entity: None,
            interacting_entity: None,
            origin: None,
            tool: None,
            block_state: None,
            block_entity: None,
            container: None,
            block_entity_item: None,
            explosion_radius: None,
            damage: None,
            enchantment_level: None,
            enchantment_active: None,
            luck: 0.0,
            visiting: Vec::new(),
            remaining_work: Some(1 << 20),
        }
    }

    pub fn entity(&self, who: Who) -> Option<&'a EntityView> {
        match who {
            Who::This => self.this,
            Who::Attacker => self.attacker,
            Who::DirectAttacker => self.direct_attacker,
            Who::AttackingPlayer => self.attacking_player,
            Who::TargetEntity => self.target_entity,
            Who::InteractingEntity => self.interacting_entity,
        }
    }

    pub(crate) fn spend(&mut self, cost: usize) -> bool {
        let Some(remaining) = self.remaining_work else { return false };
        self.remaining_work = remaining.checked_sub(cost);
        if self.remaining_work.is_none() {
            log::warn!("Loot evaluation exceeded its work limit");
            return false;
        }
        true
    }

    pub(crate) fn exhausted(&self) -> bool {
        self.remaining_work.is_none()
    }

    /// Apply the same output limit to structure and data-driven tables.
    /// All nested tables append to the caller's list.
    pub(crate) fn push_reward(&mut self, out: &mut Vec<Stack>, mut stack: Stack) {
        const MAX_STACKS: usize = 65_536;
        let max = stack.max().max(1);
        if out.len() + stack.count.div_ceil(max) as usize > MAX_STACKS {
            log::warn!("Loot table produced more than {MAX_STACKS} stacks");
            self.remaining_work = None;
            return;
        }
        while stack.count > max {
            out.push(Stack { count: max, ..stack });
            stack.count -= max;
        }
        out.push(stack);
    }

    /// `pushVisitedElement`: false when the reference is already being
    /// evaluated.
    pub(crate) fn enter(&mut self, key: &str) -> bool {
        if !self.spend(1) || self.visiting.len() >= 64 || self.visiting.iter().any(|k| k == key) {
            return false;
        }
        self.visiting.push(key.to_string());
        true
    }

    pub(crate) fn leave(&mut self) {
        self.visiting.pop();
    }

    /// `Mth.nextInt` takes a positive signed bound. Reject a range that
    /// cannot fit before handing the generator a zero or negative bound.
    fn checked_next_int(&mut self, min: i32, max: i32) -> Option<i32> {
        if min >= max {
            return Some(min);
        }
        let width = max.checked_sub(min)?.checked_add(1)?;
        Some(min + self.rng.bounded(width as u32) as i32)
    }

    pub fn next_int(&mut self, min: i32, max: i32) -> i32 {
        self.checked_next_int(min, max).unwrap_or(0)
    }

    /// `Mth.nextFloat`.
    pub fn next_float(&mut self, min: f32, max: f32) -> f32 {
        if min >= max { min } else { self.rng.float() * (max - min) + min }
    }
}

/// The predicates and item modifiers of the enabled data packs, by
/// namespaced id, with the loot tables they may name.
#[derive(Default, Debug)]
pub struct Registries {
    pub predicates: BTreeMap<String, Condition>,
    /// Composite conditions and random potion functions resolve these in
    /// their own snapshot, including during reload validation.
    sets: sets::Sets,
    potion_tags: BTreeMap<String, Vec<crate::potion::Potion>>,
    enchantment_tags: Option<BTreeMap<String, Vec<String>>>,
    /// Direct holder lists can refer to a pack definition without ever
    /// using a tag. Validate them against the same candidate snapshot.
    pack_enchantments: BTreeSet<String>,
    pub item_modifiers: BTreeMap<String, Function>,
    pub loot_tables: BTreeMap<String, Arc<table::Table>>,
    /// A broken pack file shadows the built-in table for this install.
    pub(crate) removed_tables: BTreeSet<String>,
    pub slot_sources: BTreeMap<String, slot::SlotSource>,
    /// v1.8 Track 6: `context_float_provider` and `context_int_provider`.
    pub float_providers: BTreeMap<String, number::Float>,
    pub int_providers: BTreeMap<String, number::Int>,
    /// Elements that failed to load, as Java logs them.
    pub errors: Vec<String>,
}

impl Registries {
    /// Builds the registries from each folder's `(id, JSON bytes)` pairs, as
    /// Track 1's `files("predicate")`, `files("item_modifier")`,
    /// `files("loot_table")` and `files("slot_source")` give them.
    pub fn from_sources(
        predicates: &[(String, Vec<u8>)],
        item_modifiers: &[(String, Vec<u8>)],
        loot_tables: &[(String, Vec<u8>)],
        slot_sources: &[(String, Vec<u8>)],
    ) -> Self {
        let mut out = Self::default();
        fn load<T>(
            folder: &str,
            files: &[(String, Vec<u8>)],
            errors: &mut Vec<String>,
            parse: impl Fn(&Value) -> Result<T, String>,
        ) -> BTreeMap<String, T> {
            let mut map = BTreeMap::new();
            for (id, bytes) in files {
                let id = full_id(id);
                match serde_json::from_slice::<Value>(bytes).map_err(|e| e.to_string()).and_then(|v| parse(&v)) {
                    Ok(t) => {
                        map.insert(id, t);
                    }
                    Err(e) => errors.push(format!("Couldn't parse element {folder}/{id}: {e}")),
                }
            }
            map
        }
        out.predicates = load("predicate", predicates, &mut out.errors, Condition::parse);
        out.item_modifiers = load("item_modifier", item_modifiers, &mut out.errors, Function::parse_file);
        out.loot_tables = load("loot_table", loot_tables, &mut out.errors, |v| table::Table::parse(v).map(Arc::new));
        out.removed_tables =
            loot_tables.iter().map(|(id, _)| full_id(id)).filter(|id| !out.loot_tables.contains_key(id)).collect();
        out.slot_sources = load("slot_source", slot_sources, &mut out.errors, slot::SlotSource::parse);
        out
    }

    /// v1.8 Track 6: the number provider registries from each folder's
    /// `(id, JSON bytes)` pairs.
    pub fn add_providers(&mut self, floats: &[(String, Vec<u8>)], ints: &[(String, Vec<u8>)]) {
        for (id, bytes) in floats {
            match serde_json::from_slice::<Value>(bytes)
                .map_err(|e| e.to_string())
                .and_then(|v| number::Float::parse(&v))
            {
                Ok(p) => {
                    self.float_providers.insert(full_id(id), p);
                }
                Err(e) => {
                    self.errors.push(format!("Couldn't parse element context_float_provider/{}: {e}", full_id(id)))
                }
            }
        }
        for (id, bytes) in ints {
            match serde_json::from_slice::<Value>(bytes).map_err(|e| e.to_string()).and_then(|v| number::Int::parse(&v))
            {
                Ok(p) => {
                    self.int_providers.insert(full_id(id), p);
                }
                Err(e) => self.errors.push(format!("Couldn't parse element context_int_provider/{}: {e}", full_id(id))),
            }
        }
    }

    /// v1.6 integration: the registries of the enabled data packs, top pack
    /// winning, each element that fails to load logged as Java does.
    pub fn from_packs(packs: &crate::datapack::DataPacks) -> Self {
        Self::with_tables(packs, &packs.files("loot_table"))
    }

    /// Game drops and commands differ only in which loot tables can
    /// override a built-in. Both need the same providers and tags.
    pub(crate) fn with_tables(packs: &crate::datapack::DataPacks, tables: &[(String, Vec<u8>)]) -> Self {
        use crate::datapack::files::resolve_tags;
        use crate::potion::Potion;

        let mut out = Self::from_sources(
            &packs.files("predicate"),
            &packs.files("item_modifier"),
            tables,
            &packs.files("slot_source"),
        );
        out.add_providers(&packs.files("context_float_provider"), &packs.files("context_int_provider"));
        out.sets = sets::Sets::load(packs, &out);
        out.enchantment_tags = Some(crate::datapack::active::resolve_kind(packs, "enchantment"));
        out.pack_enchantments = packs.ids("enchantment").into_iter().collect();
        out.potion_tags = resolve_tags(&packs.tags("tags/potion"), |id| Potion::from_id(id).is_some())
            .into_iter()
            .map(|(tag, ids)| (tag, ids.iter().filter_map(|id| Potion::from_id(id)).collect()))
            .collect();
        for e in &out.errors {
            log::error!("{e}");
        }
        out
    }
}

/// NBT as the JSON Java's `NbtOps` would give a codec: numbers stay
/// numbers (a byte read as a boolean is non-zero), lists and arrays become
/// arrays.
pub fn nbt_json(tag: &crate::nbt::Tag) -> Value {
    use crate::nbt::Tag;
    match tag {
        Tag::Byte(b) => Value::from(*b),
        Tag::Short(s) => Value::from(*s),
        Tag::Int(i) => Value::from(*i),
        Tag::Long(l) => Value::from(*l),
        Tag::Float(f) => serde_json::Number::from_f64(*f as f64).map_or(Value::Null, Value::Number),
        Tag::Double(d) => serde_json::Number::from_f64(*d).map_or(Value::Null, Value::Number),
        Tag::String(s) => Value::String(s.clone()),
        Tag::List(l) => Value::Array(l.iter().map(nbt_json).collect()),
        Tag::Compound(c) => Value::Object(c.iter().map(|(k, v)| (k.to_string(), nbt_json(v))).collect()),
        Tag::ByteArray(a) => Value::Array(a.iter().map(|&b| Value::from(b)).collect()),
        Tag::IntArray(a) => Value::Array(a.iter().map(|&b| Value::from(b)).collect()),
        Tag::LongArray(a) => Value::Array(a.iter().map(|&b| Value::from(b)).collect()),
    }
}

/// JSON as NBT (`JsonOps` to `NbtOps`): whole numbers become ints (longs
/// when they don't fit), others doubles, booleans bytes.
pub fn json_nbt(v: &Value) -> crate::nbt::Tag {
    use crate::nbt::Tag;
    match v {
        Value::Null => Tag::Compound(Default::default()),
        Value::Bool(b) => Tag::Byte(i8::from(*b)),
        Value::Number(n) => match n.as_i64() {
            Some(i) if i32::try_from(i).is_ok() => Tag::Int(i as i32),
            Some(i) => Tag::Long(i),
            None => Tag::Double(n.as_f64().unwrap_or(0.0)),
        },
        Value::String(s) => Tag::String(s.clone()),
        Value::Array(a) => Tag::List(a.iter().map(json_nbt).collect()),
        Value::Object(o) => Tag::Compound(o.iter().map(|(k, v)| (k.clone(), json_nbt(v))).collect()),
    }
}

/// `ResourceOrIdArgument`'s inline form: an SNBT value read as the JSON a
/// codec takes; a bare id is a reference.
pub enum ResourceOrId {
    Id(String),
    Inline(Value),
}

/// `serde_json` refuses what is in this many lists and objects.
const JSON_DEPTH: usize = 128;

impl ResourceOrId {
    /// Reads one from the start of `text`, returning how much it took.
    pub fn read(text: &str) -> Result<(Self, usize), String> {
        let first = text.chars().next().ok_or("Expected value")?;
        if first == '{' || first == '[' || first == '"' || first == '\'' || first.is_ascii_digit() || first == '-' {
            let (tag, used) = crate::nbt::parse_prefix(text).map_err(|e| format!("{e:?}"))?;
            // v1.13: as deep as a file's JSON can be. A loot table takes
            // much of the stack for each level.
            if tag.too_deep(crate::nbt::MAX_DEPTH - JSON_DEPTH) {
                return Err("Resulting NBT too deeply nested".into());
            }
            return Ok((ResourceOrId::Inline(nbt_json(&tag)), used));
        }
        let end = text.find(|c: char| !(c.is_ascii_alphanumeric() || "_-.:/".contains(c))).unwrap_or(text.len());
        if end == 0 {
            return Err("Invalid ID".into());
        }
        Ok((ResourceOrId::Id(full_id(&text[..end])), end))
    }
}
