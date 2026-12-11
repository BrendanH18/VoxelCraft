//! Java 26.3's `ItemPredicate`, `EntityPredicate` and its sub-predicates,
//! `LocationPredicate`, `DamageSourcePredicate`, `DistancePredicate`,
//! `BlockPredicate`, `FluidPredicate` and `StatePropertiesPredicate`.

use glam::{DVec3, IVec3};
use serde_json::Value;

use super::number::Bounds;
use super::{BlockView, Ctx, DamageView, EQUIPMENT, EntityView, Ids, full_id, json_bool, short_id};
use crate::inventory::Stack;

fn opt_flag(v: &Value, key: &str) -> Result<Option<bool>, String> {
    v.get(key).map(|b| json_bool(b).ok_or_else(|| format!("Not a boolean: {b}"))).transpose()
}

fn object(v: &Value) -> Result<&serde_json::Map<String, Value>, String> {
    v.as_object().ok_or_else(|| format!("Not a map: {v}"))
}

/// `NbtPredicate`: an SNBT string or a compound the data must contain.
#[derive(Clone, Debug, PartialEq)]
pub struct NbtPred(pub crate::nbt::Tag);

impl NbtPred {
    pub fn parse(v: &Value) -> Result<Self, String> {
        match v {
            Value::String(s) => crate::nbt::parse(s).map(NbtPred).map_err(|e| format!("{e:?}")),
            Value::Object(_) => Ok(NbtPred(super::json_nbt(v))),
            _ => Err(format!("Not a compound: {v}")),
        }
    }

    pub fn matches(&self, data: Option<crate::nbt::Compound>) -> bool {
        data.is_some_and(|c| crate::nbt::matches(&self.0, Some(&crate::nbt::Tag::Compound(c))))
    }
}

/// `StatePropertiesPredicate`: each property exact, or within `{min, max}`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct StatePred(pub Vec<(String, Option<String>, Option<String>, bool)>);

impl StatePred {
    pub fn parse(v: &Value) -> Result<Self, String> {
        let mut out = Vec::new();
        for (k, m) in object(v)? {
            let text = |v: &Value| match v {
                Value::String(s) => Some(s.clone()),
                Value::Bool(b) => Some(b.to_string()),
                Value::Number(n) => Some(n.to_string()),
                _ => None,
            };
            if let Some(exact) = text(m) {
                out.push((k.clone(), Some(exact.clone()), Some(exact), true));
            } else {
                let end = |e: &str| m.get(e).and_then(text);
                out.push((k.clone(), end("min"), end("max"), false));
            }
        }
        Ok(StatePred(out))
    }

    /// A property's value compares as its type does: numbers numerically,
    /// others by name (Java compares enum values by declaration order).
    pub fn matches(&self, state: &BlockView) -> bool {
        self.0.iter().all(|(name, min, max, exact)| {
            let Some(value) = state.property(name) else { return false };
            let cmp = |want: &str| match (value.parse::<i64>(), want.parse::<i64>()) {
                (Ok(a), Ok(b)) => Some(a.cmp(&b)),
                (Ok(_), Err(_)) => None,
                _ => Some(value.cmp(want)),
            };
            if *exact {
                return cmp(min.as_deref().unwrap_or("")) == Some(std::cmp::Ordering::Equal);
            }
            min.as_deref().is_none_or(|m| cmp(m).is_some_and(|o| o != std::cmp::Ordering::Less))
                && max.as_deref().is_none_or(|m| cmp(m).is_some_and(|o| o != std::cmp::Ordering::Greater))
        })
    }
}

/// `BlockPredicate`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct BlockPred {
    pub blocks: Option<Ids>,
    pub state: Option<StatePred>,
    pub nbt: Option<NbtPred>,
}

impl BlockPred {
    pub fn parse(v: &Value) -> Result<Self, String> {
        Ok(Self {
            blocks: v.get("blocks").map(Ids::parse).transpose()?,
            state: v.get("state").map(StatePred::parse).transpose()?,
            nbt: v.get("nbt").map(NbtPred::parse).transpose()?,
        })
    }

    pub fn matches_state(&self, state: &BlockView) -> bool {
        self.blocks.as_ref().is_none_or(|b| b.has("block", &state.id))
            && self.state.as_ref().is_none_or(|s| s.matches(state))
    }

    pub fn matches(&self, ctx: &Ctx, p: IVec3) -> bool {
        let Some(state) = ctx.env.block(p) else { return false };
        self.matches_state(&state) && self.nbt.as_ref().is_none_or(|n| n.matches(ctx.env.block_entity_nbt(p)))
    }
}

/// `FluidPredicate`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct FluidPred {
    pub fluids: Option<Ids>,
    pub state: Option<StatePred>,
}

impl FluidPred {
    pub fn parse(v: &Value) -> Result<Self, String> {
        Ok(Self {
            fluids: v.get("fluids").map(Ids::parse).transpose()?,
            state: v.get("state").map(StatePred::parse).transpose()?,
        })
    }

    pub fn matches(&self, ctx: &Ctx, p: IVec3) -> bool {
        let fluid = ctx.env.fluid(p).unwrap_or(BlockView { id: "minecraft:empty".into(), properties: Vec::new() });
        self.fluids.as_ref().is_none_or(|f| f.has("fluid", &fluid.id))
            && self.state.as_ref().is_none_or(|s| s.matches(&fluid))
    }
}

/// `LocationPredicate`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct LocationPred {
    pub position: [Option<Bounds>; 3],
    pub biomes: Option<Ids>,
    pub structures: Option<Ids>,
    pub dimension: Option<String>,
    pub smokey: Option<bool>,
    pub light: Option<Bounds>,
    pub block: Option<BlockPred>,
    pub fluid: Option<FluidPred>,
    pub can_see_sky: Option<bool>,
}

impl LocationPred {
    pub fn parse(v: &Value) -> Result<Self, String> {
        let pos = v.get("position");
        let axis = |k: &str| pos.map(|p| Bounds::opt(p, k)).transpose().map(Option::flatten);
        Ok(Self {
            position: [axis("x")?, axis("y")?, axis("z")?],
            biomes: v.get("biomes").map(Ids::parse).transpose()?,
            structures: v.get("structures").map(Ids::parse).transpose()?,
            dimension: v.get("dimension").and_then(Value::as_str).map(full_id),
            smokey: opt_flag(v, "smokey")?,
            light: v.get("light").map(|l| Bounds::opt(l, "light")).transpose()?.flatten(),
            block: v.get("block").map(BlockPred::parse).transpose()?,
            fluid: v.get("fluid").map(FluidPred::parse).transpose()?,
            can_see_sky: opt_flag(v, "can_see_sky")?,
        })
    }

    pub fn matches(&self, ctx: &Ctx, at: DVec3) -> bool {
        if !self.position.iter().zip(at.to_array()).all(|(b, v)| b.is_none_or(|b| b.matches(v))) {
            return false;
        }
        if self.dimension.as_ref().is_some_and(|d| *d != ctx.env.dimension()) {
            return false;
        }
        let p = at.floor().as_ivec3();
        if let Some(biomes) = &self.biomes
            && !ctx.env.biome(p).is_some_and(|b| biomes.has("worldgen/biome", &b))
        {
            return false;
        }
        if let Some(structures) = &self.structures
            && !ctx.env.structures(p).iter().any(|s| structures.has("worldgen/structure", s))
        {
            return false;
        }
        if self.smokey.is_some_and(|s| s != ctx.env.smokey(p)) {
            return false;
        }
        if self.light.is_some_and(|l| !l.matches(ctx.env.light(p) as f64)) {
            return false;
        }
        if self.block.as_ref().is_some_and(|b| !b.matches(ctx, p)) {
            return false;
        }
        if self.fluid.as_ref().is_some_and(|f| !f.matches(ctx, p)) {
            return false;
        }
        self.can_see_sky.is_none_or(|s| s == ctx.env.can_see_sky(p))
    }
}

/// `DistancePredicate`, computed in floats as Java does.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct DistancePred {
    pub x: Option<Bounds>,
    pub y: Option<Bounds>,
    pub z: Option<Bounds>,
    pub horizontal: Option<Bounds>,
    pub absolute: Option<Bounds>,
}

impl DistancePred {
    pub fn parse(v: &Value) -> Result<Self, String> {
        Ok(Self {
            x: Bounds::opt(v, "x")?,
            y: Bounds::opt(v, "y")?,
            z: Bounds::opt(v, "z")?,
            horizontal: Bounds::opt(v, "horizontal")?,
            absolute: Bounds::opt(v, "absolute")?,
        })
    }

    pub fn matches(&self, a: DVec3, b: DVec3) -> bool {
        let (xd, yd, zd) = ((a.x - b.x) as f32, (a.y - b.y) as f32, (a.z - b.z) as f32);
        let ok = |b: Option<Bounds>, v: f32| b.is_none_or(|b| b.matches(v as f64));
        let sqr = |b: Option<Bounds>, v: f32| b.is_none_or(|b| b.matches_sqr(v as f64));
        ok(self.x, xd.abs())
            && ok(self.y, yd.abs())
            && ok(self.z, zd.abs())
            && sqr(self.horizontal, xd * xd + zd * zd)
            && sqr(self.absolute, xd * xd + yd * yd + zd * zd)
    }
}

/// `EnchantmentPredicate`.
#[derive(Clone, Debug, PartialEq)]
pub struct EnchantmentPred {
    pub enchantments: Option<Ids>,
    pub levels: Option<Bounds>,
}

impl EnchantmentPred {
    fn parse(v: &Value) -> Result<Self, String> {
        Ok(Self { enchantments: v.get("enchantments").map(Ids::parse).transpose()?, levels: Bounds::opt(v, "levels")? })
    }

    fn matches(&self, enchants: &[(String, i32)]) -> bool {
        match &self.enchantments {
            Some(ids) => enchants
                .iter()
                .any(|(e, l)| ids.has("enchantment", e) && *l > 0 && self.levels.is_none_or(|b| b.matches(*l as f64))),
            None if self.levels.is_some() => enchants.iter().any(|(_, l)| self.levels.unwrap().matches(*l as f64)),
            None => !enchants.is_empty(),
        }
    }
}

/// One of `DataComponentMatchers.predicates`.
#[derive(Clone, Debug, PartialEq)]
pub enum ComponentPred {
    Damage(Option<Bounds>, Option<Bounds>),
    Enchantments(Vec<EnchantmentPred>),
    StoredEnchantments(Vec<EnchantmentPred>),
    CustomData(NbtPred),
    /// v1.10 Track 6: the other eleven types.
    More(super::component_preds::More),
    /// A component predicate the game's items can't answer: never matches.
    Unsupported(String),
}

/// `ItemPredicate`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ItemPred {
    pub items: Option<Ids>,
    pub count: Option<Bounds>,
    /// `components`: exact values, compared with the item's own.
    pub components: Vec<(String, Value)>,
    pub predicates: Vec<ComponentPred>,
}

/// An item's components as Java writes them, from `stack_tag`.
pub fn components(stack: &Stack) -> serde_json::Map<String, Value> {
    let tag = crate::commands::entity_nbt::stack_tag(stack);
    match tag.compound("components") {
        Some(c) => c.iter().map(|(k, v)| (k.to_string(), super::nbt_json(v))).collect(),
        None => Default::default(),
    }
}

/// An item's enchantments as Java ids and levels.
pub fn enchantments(stack: &Stack) -> Vec<(String, i32)> {
    stack
        .enchants
        .iter()
        .map(|(e, l)| (full_id(&crate::commands::entity_nbt::enchantment_id(e)), i32::from(l)))
        .collect()
}

impl ItemPred {
    pub fn parse(v: &Value) -> Result<Self, String> {
        let mut predicates = Vec::new();
        if let Some(p) = v.get("predicates") {
            for (k, p) in object(p)? {
                predicates.push(ComponentPred::parse(k, p)?);
            }
        }
        let components = match v.get("components") {
            Some(c) => object(c)?.iter().map(|(k, v)| (full_id(k), v.clone())).collect(),
            None => Vec::new(),
        };
        Ok(Self {
            items: v.get("items").map(Ids::parse).transpose()?,
            count: Bounds::opt(v, "count")?,
            components,
            predicates,
        })
    }

    /// Tests a stack; an empty slot is Java's empty stack (`minecraft:air`,
    /// count 0).
    pub fn test(&self, stack: Option<&Stack>) -> bool {
        let id = stack.map_or("minecraft:air".to_string(), |s| full_id(&crate::content::advanced_tooltip::java_id(s)));
        if self.items.as_ref().is_some_and(|i| !i.has("item", &id)) {
            return false;
        }
        if self.count.is_some_and(|c| !c.matches(stack.map_or(0.0, |s| s.count as f64))) {
            return false;
        }
        if self.components.is_empty() && self.predicates.is_empty() {
            return true;
        }
        let Some(stack) = stack else { return false };
        let own = components(stack);
        let exact = self.components.iter().all(|(k, want)| match own.get(k) {
            Some(have) => json_equal(have, want),
            // A component the game never sets, absent on both sides.
            None => false,
        });
        exact && self.predicates.iter().all(|p| p.test(stack))
    }
}

impl ComponentPred {
    /// One of `DataComponentPredicates` by its id (with or without
    /// `minecraft:`) and its value; one the game's items can't answer is
    /// [`ComponentPred::Unsupported`].
    pub fn parse(id: &str, p: &Value) -> Result<Self, String> {
        let enchants = |p: &Value| -> Result<Vec<EnchantmentPred>, String> {
            p.as_array().ok_or("Not a list")?.iter().map(EnchantmentPred::parse).collect()
        };
        Ok(match short_id(id) {
            "damage" => ComponentPred::Damage(Bounds::opt(p, "durability")?, Bounds::opt(p, "damage")?),
            "enchantments" => ComponentPred::Enchantments(enchants(p)?),
            "stored_enchantments" => ComponentPred::StoredEnchantments(enchants(p)?),
            "custom_data" => ComponentPred::CustomData(NbtPred::parse(p)?),
            other => match super::component_preds::More::parse(other, p) {
                Some(more) => ComponentPred::More(more?),
                None => ComponentPred::Unsupported(full_id(other)),
            },
        })
    }

    /// `DataComponentPredicate.test` on a stack.
    pub fn test(&self, stack: &Stack) -> bool {
        match self {
            ComponentPred::Damage(durability, damage) => stack.item.durability().is_some_and(|max| {
                durability.is_none_or(|b| b.matches((max as i32 - stack.damage as i32) as f64))
                    && damage.is_none_or(|b| b.matches(stack.damage as f64))
            }),
            ComponentPred::Enchantments(list) => {
                stack.item != crate::item::Item::ENCHANTED_BOOK && list.iter().all(|e| e.matches(&enchantments(stack)))
            }
            ComponentPred::StoredEnchantments(list) => {
                stack.item == crate::item::Item::ENCHANTED_BOOK && list.iter().all(|e| e.matches(&enchantments(stack)))
            }
            // v1.8 Tracks 1 and 6: `CustomDataPredicate`, the stack's own
            // `custom_data` containing the predicate's compound.
            ComponentPred::CustomData(nbt) => nbt.matches(stack.extra.and_then(|e| e.get().custom_data())),
            ComponentPred::More(m) => m.test(stack),
            ComponentPred::Unsupported(_) => false,
        }
    }
}

/// JSON values equal as NBT would be: numbers by value.
pub fn json_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Number(x), Value::Bool(y)) | (Value::Bool(y), Value::Number(x)) => {
            x.as_f64() == Some(f64::from(u8::from(*y)))
        }
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(a, b)| json_equal(a, b)),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| json_equal(v, w)))
        }
        _ => a == b,
    }
}

/// One `MobEffectsPredicate` entry.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectPred {
    pub id: String,
    pub amplifier: Option<Bounds>,
    pub duration: Option<Bounds>,
    pub ambient: Option<bool>,
    pub visible: Option<bool>,
}

/// One of `EntitySubPredicates`, keyed as Java's dispatched map is.
#[derive(Clone, Debug, PartialEq)]
pub enum Sub {
    Type(Ids),
    Location(LocationPred),
    SteppingOn(LocationPred),
    MovementAffectedBy(LocationPred),
    Distance(DistancePred),
    Movement([Option<Bounds>; 7]),
    Effects(Vec<EffectPred>),
    Nbt(NbtPred),
    Flags([Option<bool>; 9]),
    Equipment(Vec<(usize, ItemPred)>),
    PeriodicTick(u32),
    Vehicle(Box<EntityPred>),
    Passenger(Box<EntityPred>),
    TargetedEntity(Box<EntityPred>),
    Team(String),
    Slots(Vec<(String, ItemPred)>),
    Components(ItemPred),
    Predicates(ItemPred),
    Tags(Option<Vec<String>>, Option<Vec<String>>, Option<Vec<String>>),
    Lightning,
    /// `in_open_water`, when given (v1.7 Track 2).
    FishingHook(Option<bool>),
    Player(Box<PlayerPred>),
    CubeMob(Option<Bounds>),
    Raider(bool, bool),
    Sheep(Option<bool>),
}

/// An advancement done (or not), or each criterion's state.
pub type AdvancementTest = Result<bool, Vec<(String, bool)>>;

/// `type_specific/player`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct PlayerPred {
    pub level: Option<Bounds>,
    pub food: Option<(Option<Bounds>, Option<Bounds>)>,
    pub gamemode: Option<Vec<String>>,
    pub stats: Vec<(String, String, Option<Bounds>)>,
    pub recipes: Vec<(String, bool)>,
    pub advancements: Vec<(String, AdvancementTest)>,
    pub looking_at: Option<EntityPred>,
    /// `input`: the game keeps no last client input, so this never matches.
    pub input: bool,
}

/// `EntityPredicate`: every sub-predicate holds of a present entity.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct EntityPred(pub Vec<Sub>);

const FLAGS: [&str; 9] = [
    "is_on_ground",
    "is_on_fire",
    "is_sneaking",
    "is_sprinting",
    "is_swimming",
    "is_flying",
    "is_baby",
    "is_in_water",
    "is_fall_flying",
];
const MOVEMENT: [&str; 7] = ["x", "y", "z", "speed", "horizontal_speed", "vertical_speed", "fall_distance"];

impl EntityPred {
    pub fn parse(v: &Value) -> Result<Self, String> {
        let mut subs = Vec::new();
        for (k, p) in object(v)? {
            let entity = |p: &Value| EntityPred::parse(p).map(Box::new);
            let strings = |key: &str| -> Result<Option<Vec<String>>, String> {
                p.get(key)
                    .map(|l| {
                        l.as_array()
                            .ok_or("Not a list")?
                            .iter()
                            .map(|s| s.as_str().map(String::from).ok_or_else(|| "Not a string".to_string()))
                            .collect()
                    })
                    .transpose()
            };
            subs.push(match short_id(k) {
                "entity_type" => Sub::Type(Ids::parse(p)?),
                "location" => Sub::Location(LocationPred::parse(p)?),
                "stepping_on" => Sub::SteppingOn(LocationPred::parse(p)?),
                "movement_affected_by" => Sub::MovementAffectedBy(LocationPred::parse(p)?),
                "distance" => Sub::Distance(DistancePred::parse(p)?),
                "movement" => {
                    let mut m = [None; 7];
                    for (slot, key) in m.iter_mut().zip(MOVEMENT) {
                        *slot = Bounds::opt(p, key)?;
                    }
                    Sub::Movement(m)
                }
                "effects" => Sub::Effects(
                    object(p)?
                        .iter()
                        .map(|(id, e)| {
                            Ok(EffectPred {
                                id: full_id(id),
                                amplifier: Bounds::opt(e, "amplifier")?,
                                duration: Bounds::opt(e, "duration")?,
                                ambient: opt_flag(e, "ambient")?,
                                visible: opt_flag(e, "visible")?,
                            })
                        })
                        .collect::<Result<_, String>>()?,
                ),
                "nbt" => Sub::Nbt(NbtPred::parse(p)?),
                "flags" => {
                    let mut f = [None; 9];
                    for (slot, key) in f.iter_mut().zip(FLAGS) {
                        *slot = opt_flag(p, key)?;
                    }
                    Sub::Flags(f)
                }
                "equipment" => Sub::Equipment(
                    ["head", "chest", "legs", "feet", "body", "mainhand", "offhand"]
                        .into_iter()
                        .filter_map(|slot| p.get(slot).map(|i| (slot, i)))
                        .map(|(slot, i)| Ok((EQUIPMENT.iter().position(|s| *s == slot).unwrap(), ItemPred::parse(i)?)))
                        .collect::<Result<_, String>>()?,
                ),
                "periodic_tick" => {
                    Sub::PeriodicTick(p.as_u64().filter(|&n| n > 0).ok_or("Value must be positive")? as u32)
                }
                "vehicle" => Sub::Vehicle(entity(p)?),
                "passenger" => Sub::Passenger(entity(p)?),
                "targeted_entity" => Sub::TargetedEntity(entity(p)?),
                "team" => Sub::Team(p.as_str().ok_or("Not a string")?.to_string()),
                "slots" => Sub::Slots(
                    object(p)?
                        .iter()
                        .map(|(k, i)| Ok((k.clone(), ItemPred::parse(i)?)))
                        .collect::<Result<_, String>>()?,
                ),
                "components" => Sub::Components(ItemPred::parse(&serde_json::json!({ "components": p }))?),
                "predicates" => Sub::Predicates(ItemPred::parse(&serde_json::json!({ "predicates": p }))?),
                "entity_tags" => Sub::Tags(strings("any_of")?, strings("all_of")?, strings("none_of")?),
                "type_specific/lightning" => Sub::Lightning,
                "type_specific/fishing_hook" => Sub::FishingHook(opt_flag(p, "in_open_water")?),
                "type_specific/player" => Sub::Player(Box::new(PlayerPred::parse(p)?)),
                "type_specific/cube_mob" => Sub::CubeMob(Bounds::opt(p, "size")?),
                "type_specific/raider" => {
                    Sub::Raider(super::opt_bool(p, "has_raid", false)?, super::opt_bool(p, "is_captain", false)?)
                }
                "type_specific/sheep" => Sub::Sheep(opt_flag(p, "sheared")?),
                other => return Err(format!("Unknown entity sub-predicate: {other}")),
            });
        }
        // Java's PREDICATE_TYPE_ORDER: type first; entity links and the
        // player later; NBT last.
        subs.sort_by_key(|s| match s {
            Sub::Type(_) => -1,
            Sub::Vehicle(_) | Sub::Passenger(_) | Sub::TargetedEntity(_) | Sub::Lightning | Sub::Player(_) => 1,
            Sub::Nbt(_) => 2,
            _ => 0,
        });
        Ok(EntityPred(subs))
    }

    /// `EntityPredicate.matches(level, position, entity)`: `position` is the
    /// context's origin.
    pub fn matches(&self, ctx: &Ctx, position: Option<DVec3>, entity: Option<&EntityView>) -> bool {
        let Some(e) = entity else { return false };
        self.0.iter().all(|s| s.matches(ctx, position, e))
    }
}

impl PlayerPred {
    fn parse(v: &Value) -> Result<Self, String> {
        let mut out = PlayerPred { level: Bounds::opt(v, "level")?, ..Default::default() };
        if let Some(f) = v.get("food") {
            out.food = Some((Bounds::opt(f, "level")?, Bounds::opt(f, "saturation")?));
        }
        if let Some(g) = v.get("gamemode") {
            out.gamemode = Some(match g {
                Value::String(s) => vec![s.clone()],
                Value::Array(a) => a.iter().filter_map(Value::as_str).map(String::from).collect(),
                _ => return Err("Not a game mode list".into()),
            });
        }
        for s in v.get("stats").and_then(Value::as_array).into_iter().flatten() {
            out.stats.push((
                full_id(super::string(s, "type")?),
                full_id(super::string(s, "stat")?),
                Bounds::opt(s, "value")?,
            ));
        }
        if let Some(r) = v.get("recipes") {
            for (k, b) in object(r)? {
                out.recipes.push((full_id(k), json_bool(b).ok_or("Not a boolean")?));
            }
        }
        if let Some(a) = v.get("advancements") {
            for (k, p) in object(a)? {
                let test = match json_bool(p) {
                    Some(done) => Ok(done),
                    None => Err(object(p)?
                        .iter()
                        .map(|(c, b)| Ok((c.clone(), json_bool(b).ok_or("Not a boolean")?)))
                        .collect::<Result<_, String>>()?),
                };
                out.advancements.push((full_id(k), test));
            }
        }
        out.looking_at = v.get("looking_at").map(EntityPred::parse).transpose()?;
        out.input = v.get("input").is_some();
        Ok(out)
    }

    fn matches(&self, ctx: &Ctx, position: Option<DVec3>, e: &EntityView) -> bool {
        let Some(p) = &e.player else { return false };
        if self.level.is_some_and(|b| !b.matches(p.level as f64)) {
            return false;
        }
        if let Some((level, saturation)) = self.food
            && (level.is_some_and(|b| !b.matches(p.food as f64))
                || saturation.is_some_and(|b| !b.matches(p.saturation as f64)))
        {
            return false;
        }
        if self.gamemode.as_ref().is_some_and(|g| !g.contains(&p.gamemode)) {
            return false;
        }
        for (kind, stat, range) in &self.stats {
            let value = ctx.env.stat(e, kind, stat).unwrap_or(0);
            if range.is_some_and(|r| !r.matches(value as f64)) {
                return false;
            }
        }
        if self.recipes.iter().any(|(r, want)| ctx.env.recipe(e, r).unwrap_or(false) != *want) {
            return false;
        }
        for (id, test) in &self.advancements {
            let ok = match test {
                Ok(done) => ctx.env.advancement(e, id, None) == Some(*done),
                Err(criteria) => criteria.iter().all(|(c, want)| ctx.env.advancement(e, id, Some(c)) == Some(*want)),
            };
            if !ok {
                return false;
            }
        }
        if let Some(looking) = &self.looking_at
            && !looking.matches(ctx, position, ctx.env.looking_at(e).as_ref())
        {
            return false;
        }
        !self.input
    }
}

impl Sub {
    fn matches(&self, ctx: &Ctx, position: Option<DVec3>, e: &EntityView) -> bool {
        match self {
            Sub::Type(ids) => ids.has("entity_type", &e.kind),
            Sub::Location(l) => l.matches(ctx, e.pos),
            // `getOnPos`: the block under the feet, for an entity on the ground.
            Sub::SteppingOn(l) => {
                e.flags.on_ground && l.matches(ctx, (e.pos - DVec3::new(0.0, 0.2, 0.0)).floor() + 0.5)
            }
            Sub::MovementAffectedBy(l) => l.matches(ctx, (e.pos - DVec3::new(0.0, 0.5, 0.0)).floor() + 0.5),
            Sub::Distance(d) => position.is_some_and(|p| d.matches(p, e.pos)),
            Sub::Movement(m) => {
                let v = e.velocity * 20.0;
                let (h2, s2) = (v.x * v.x + v.z * v.z, v.length_squared());
                let ok = |b: Option<Bounds>, x: f64| b.is_none_or(|b| b.matches(x));
                let sqr = |b: Option<Bounds>, x: f64| b.is_none_or(|b| b.matches_sqr(x));
                ok(m[0], v.x)
                    && ok(m[1], v.y)
                    && ok(m[2], v.z)
                    && sqr(m[3], s2)
                    && sqr(m[4], h2)
                    && ok(m[5], v.y.abs())
                    && ok(m[6], e.fall_distance)
            }
            Sub::Effects(list) => list.iter().all(|p| {
                e.effects.iter().find(|x| full_id(&x.id) == p.id).is_some_and(|x| {
                    p.amplifier.is_none_or(|b| b.matches(x.amplifier as f64))
                        && p.duration.is_none_or(|b| b.matches(x.duration as f64))
                        && p.ambient.is_none_or(|a| a == x.ambient)
                        && p.visible.is_none_or(|v| v == x.visible)
                })
            }),
            Sub::Nbt(n) => n.matches(ctx.env.entity_nbt(e)),
            Sub::Flags(f) => {
                let fl = e.flags;
                let living = e.kind != "minecraft:item" && !e.kind.contains("arrow");
                let flying = fl.fall_flying || fl.flying;
                let have = [
                    fl.on_ground,
                    fl.on_fire,
                    fl.sneaking,
                    fl.sprinting,
                    fl.swimming,
                    flying,
                    fl.baby,
                    fl.in_water,
                    fl.fall_flying,
                ];
                f.iter().zip(have).enumerate().all(|(i, (want, has))| match want {
                    None => true,
                    // `is_baby` and `is_fall_flying` hold only of living entities.
                    Some(_) if (i == 6 || i == 8) && !living => true,
                    Some(w) => *w == has,
                })
            }
            Sub::Equipment(list) => list.iter().all(|(slot, p)| p.test(e.equipment[*slot].as_ref())),
            Sub::PeriodicTick(_) => false,
            Sub::Vehicle(p) => p.matches(ctx, position, e.vehicle.as_deref()),
            Sub::Passenger(p) => p.matches(ctx, position, e.passenger.as_deref()),
            Sub::TargetedEntity(_) => false,
            Sub::Team(t) => e.team.as_deref() == Some(t.as_str()),
            Sub::Slots(_) => false,
            // v1.8 Track 1: `DataComponentExactPredicate` against the
            // components the view carries; one it lacks doesn't match.
            Sub::Components(p) => p.components.iter().all(|(k, want)| {
                e.components.iter().any(|(id, have)| full_id(id) == *k && json_equal(have, want))
                    || (k == "minecraft:custom_name"
                        && e.custom_name.as_deref().is_some_and(|n| want.as_str() == Some(n)))
            }),
            Sub::Predicates(p) => p.predicates.is_empty(),
            Sub::Tags(any, all, none) => {
                let has = |t: &String| e.tags.contains(t);
                any.as_ref().is_none_or(|a| a.iter().any(has))
                    && !none.as_ref().is_some_and(|n| n.iter().any(has))
                    && all.as_ref().is_none_or(|a| a.iter().all(has))
            }
            Sub::Lightning => false,
            // `FishingHookPredicate`: a hook, fishing in open water if asked.
            Sub::FishingHook(open) => e.fishing_hook.is_some_and(|o| open.is_none_or(|want| want == o)),
            Sub::Player(p) => p.matches(ctx, position, e),
            Sub::CubeMob(b) => e.size.is_some_and(|s| b.is_none_or(|b| b.matches(s as f64))),
            Sub::Raider(raid, captain) => {
                e.in_raid.is_some() && e.in_raid == Some(*raid) && e.captain == Some(*captain)
            }
            Sub::Sheep(sheared) => e.sheared.is_some() && sheared.is_none_or(|s| e.sheared == Some(s)),
        }
    }
}

/// `TagPredicate<DamageType>`.
#[derive(Clone, Debug, PartialEq)]
pub struct DamageTag {
    pub id: String,
    pub expected: bool,
}

/// `DamageSourcePredicate`.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct DamagePred {
    pub tags: Vec<DamageTag>,
    pub direct_entity: Option<EntityPred>,
    pub source_entity: Option<EntityPred>,
    pub is_direct: Option<bool>,
}

impl DamagePred {
    pub fn parse(v: &Value) -> Result<Self, String> {
        let mut tags = Vec::new();
        for t in v.get("tags").and_then(Value::as_array).into_iter().flatten() {
            tags.push(DamageTag {
                id: full_id(super::string(t, "id")?),
                expected: super::opt_bool(t, "expected", true)?,
            });
        }
        Ok(Self {
            tags,
            direct_entity: v.get("direct_entity").map(EntityPred::parse).transpose()?,
            source_entity: v.get("source_entity").map(EntityPred::parse).transpose()?,
            is_direct: opt_flag(v, "is_direct")?,
        })
    }

    pub fn matches(&self, ctx: &Ctx, position: Option<DVec3>, d: &DamageView) -> bool {
        self.tags.iter().all(|t| super::tagged("damage_type", &t.id, &d.kind) == t.expected)
            && self.direct_entity.as_ref().is_none_or(|p| p.matches(ctx, position, d.direct.as_deref()))
            && self.source_entity.as_ref().is_none_or(|p| p.matches(ctx, position, d.source.as_deref()))
            && self.is_direct.is_none_or(|want| {
                let direct = match (&d.direct, &d.source) {
                    (Some(a), Some(b)) => a.handle == b.handle,
                    (None, None) => true,
                    _ => false,
                };
                want == direct
            })
    }
}
