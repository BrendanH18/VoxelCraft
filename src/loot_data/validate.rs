//! v1.10 Track 7: Java 26.4's loot data validation (`ValidationContext`,
//! `Validatable`, `ProblemReporter`), for a data pack's loot tables,
//! predicates and item modifiers and for the predicate or modifier a
//! command names.
//!
//! Each table is checked against the context its `type` names
//! (`LootContextParamSets`; `generic`, every parameter, when it names
//! none), predicates and item modifiers against `generic`
//! (`LootDataType`), `/execute if predicate` against `command_predicate`
//! and `/item modify` against `command_modifier`. As Java:
//!
//! - a condition that needs a parameter the context lacks is always false
//!   (`LootItemCondition.ContextUser`), which is a warning at the pool,
//!   entry or function holding it, and what it guards isn't checked
//!   further (`validateIfConditionCanPass`); one that always holds is a
//!   warning too;
//! - a function that needs such a parameter is an error
//!   (`ParametersNotProvidedProblem`);
//! - an element that refers back to itself is an error
//!   (`RecursiveElementReferenceProblem`), and so is a composite entry with
//!   no children's warning (`NO_CHILDREN_PROBLEM`).
//!
//! Paths are Java's (`{id@registry}`, `.field`, `.field[i]`,
//! `->{id@registry}`), and a problem prints as `ProblemReporter.getReport`
//! prints it. Number providers and slot sources are checked both when a
//! pack is loaded and in the context of each command or table using them.

mod providers;

use std::collections::BTreeMap;

use super::condition::Condition;
use super::function::{Function, Kind, NbtSource, Source};
use super::table::{Entry, EntryKind, Pool, Table, TableRef};
use super::{HolderSet, Registries, Who, builtin, sets::Member};

/// `LootContextParams`, in `ALL_PARAMS`' order.
const PARAMS: [&str; 16] = [
    "this_entity",
    "last_damage_player",
    "damage_source",
    "attacking_entity",
    "direct_attacking_entity",
    "origin",
    "block_state",
    "block_entity",
    "tool",
    "explosion_radius",
    "additional_cost_component_allowed",
    "container",
    "interacting_entity",
    "target_entity",
    "enchantment_active",
    "enchantment_level",
];

const THIS: u16 = 1 << 0;
const LAST_DAMAGE_PLAYER: u16 = 1 << 1;
const DAMAGE_SOURCE: u16 = 1 << 2;
const ATTACKING: u16 = 1 << 3;
const DIRECT_ATTACKING: u16 = 1 << 4;
const ORIGIN: u16 = 1 << 5;
const BLOCK_STATE: u16 = 1 << 6;
const BLOCK_ENTITY: u16 = 1 << 7;
const TOOL: u16 = 1 << 8;
const EXPLOSION_RADIUS: u16 = 1 << 9;
const ADDITIONAL_COST: u16 = 1 << 10;
const CONTAINER: u16 = 1 << 11;
const INTERACTING: u16 = 1 << 12;
const TARGET: u16 = 1 << 13;
const ENCHANTMENT_ACTIVE: u16 = 1 << 14;
const ENCHANTMENT_LEVEL: u16 = 1 << 15;

/// A `ContextKeySet`: its registered name and its parameters in the order
/// `LootContextParamSets` adds them, each required or optional.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamSet {
    pub name: &'static str,
    keys: &'static [(u16, bool)],
}

macro_rules! sets {
    ($($c:ident = $name:literal [$($p:ident $req:literal),*];)*) => {
        impl ParamSet {
            $(pub const $c: ParamSet = ParamSet { name: $name, keys: &[$(($p, $req)),*] };)*
            const ALL: &'static [ParamSet] = &[$(ParamSet::$c),*];
        }
    };
}

sets! {
    EMPTY = "empty" [];
    GENERIC = "generic" [THIS true, LAST_DAMAGE_PLAYER true, DAMAGE_SOURCE true, ATTACKING true,
        DIRECT_ATTACKING true, ORIGIN true, BLOCK_STATE true, BLOCK_ENTITY true, TOOL true,
        EXPLOSION_RADIUS true, ADDITIONAL_COST true, CONTAINER true, INTERACTING true, TARGET true,
        ENCHANTMENT_ACTIVE true, ENCHANTMENT_LEVEL true];
    CHEST = "chest" [ORIGIN true, THIS false];
    COMMAND_PREDICATE = "command_predicate" [ORIGIN true, THIS false];
    COMMAND_MODIFIER = "command_modifier" [ORIGIN true, THIS false];
    COMMAND_SLOT_SOURCE = "command_slot_source" [ORIGIN true, CONTAINER true, THIS false];
    COMMAND_COMPUTE_DEFAULT = "command_compute_default" [THIS false, ORIGIN true];
    COMMAND_COMPUTE_POSITION = "command_compute_position" [THIS false, ORIGIN true, BLOCK_STATE true,
        BLOCK_ENTITY false];
    COMMAND_COMPUTE_ENTITY = "command_compute_entity" [THIS false, ORIGIN true, TARGET true];
    SELECTOR = "selector" [ORIGIN true, THIS true];
    VILLAGER_TRADE = "villager_trade" [ORIGIN true, THIS true, ADDITIONAL_COST true];
    FISHING = "fishing" [ORIGIN true, TOOL true, THIS false];
    ENTITY = "entity" [THIS true, ORIGIN true, DAMAGE_SOURCE true, ATTACKING false,
        DIRECT_ATTACKING false, LAST_DAMAGE_PLAYER false];
    EQUIPMENT = "equipment" [ORIGIN true, THIS true];
    ARCHAEOLOGY = "archaeology" [ORIGIN true, THIS true, TOOL true];
    GIFT = "gift" [ORIGIN true, THIS true];
    BARTER = "barter" [THIS true];
    VAULT = "vault" [ORIGIN true, THIS false, TOOL false];
    ADVANCEMENT_REWARD = "advancement_reward" [THIS true, ORIGIN true];
    ADVANCEMENT_ENTITY = "advancement_entity" [THIS true, ORIGIN true];
    ADVANCEMENT_LOCATION = "advancement_location" [THIS true, ORIGIN true, TOOL true, BLOCK_STATE true,
        BLOCK_ENTITY false];
    BLOCK_USE = "block_use" [THIS true, ORIGIN true, BLOCK_STATE true];
    BLOCK = "block" [BLOCK_STATE true, ORIGIN true, TOOL true, THIS false, BLOCK_ENTITY false,
        EXPLOSION_RADIUS false];
    SHEARING = "shearing" [ORIGIN true, THIS true, TOOL true];
    ENTITY_INTERACT = "entity_interact" [TARGET true, INTERACTING false, TOOL true];
    BLOCK_INTERACT = "block_interact" [BLOCK_STATE true, ORIGIN true, BLOCK_ENTITY false, INTERACTING false,
        TOOL false];
    CONTAINER_PROCESS = "container_process" [BLOCK_ENTITY true, BLOCK_STATE true, CONTAINER true, ORIGIN true];
    ENCHANTED_DAMAGE = "enchanted_damage" [THIS true, ENCHANTMENT_LEVEL true, ORIGIN true, DAMAGE_SOURCE true,
        DIRECT_ATTACKING false, ATTACKING false];
    ENCHANTED_ITEM = "enchanted_item" [TOOL true, ENCHANTMENT_LEVEL true];
    ENCHANTED_LOCATION = "enchanted_location" [THIS true, ENCHANTMENT_LEVEL true, ORIGIN true,
        ENCHANTMENT_ACTIVE true];
    ENCHANTED_ENTITY = "enchanted_entity" [THIS true, ENCHANTMENT_LEVEL true, ORIGIN true];
    HIT_BLOCK = "hit_block" [THIS true, ENCHANTMENT_LEVEL true, ORIGIN true, BLOCK_STATE true];
}

impl ParamSet {
    /// The set a loot table's `type` names (`LootContextParamSets.CODEC`),
    /// with or without `minecraft:`.
    pub fn by_name(id: &str) -> Option<ParamSet> {
        let name = id.strip_prefix("minecraft:").unwrap_or(id);
        Self::ALL.iter().copied().find(|s| s.name == name)
    }

    fn allowed(&self) -> u16 {
        self.keys.iter().fold(0, |a, (p, _)| a | p)
    }
}

/// `ContextKeySet.toString`: each allowed parameter, a required one
/// marked `!` (in the order the set adds them; Java's identity-hashed set
/// has no fixed order).
impl std::fmt::Display for ParamSet {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let keys: Vec<String> = self
            .keys
            .iter()
            .map(|&(p, required)| format!("{}minecraft:{}", if required { "!" } else { "" }, name_of(p)))
            .collect();
        write!(f, "[{}]", keys.join(", "))
    }
}

fn name_of(bit: u16) -> &'static str {
    PARAMS[bit.trailing_zeros() as usize]
}

/// One problem a validation found (`ProblemReporter.Problem`) at its path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub path: String,
    pub error: bool,
    pub text: String,
}

impl std::fmt::Display for Problem {
    /// As `ProblemReporter.Collector.getReport` prints a path's problem.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let level = if self.error { "[Error]" } else { "[Warning]" };
        write!(f, "{}: {level} {}", self.path, self.text)
    }
}

/// `ProblemReporter.Collector.getReport`: the problems, errors first, one
/// path a line.
pub fn report(problems: &[Problem]) -> String {
    let mut sorted: Vec<&Problem> = problems.iter().collect();
    sorted.sort_by_key(|p| !p.error);
    sorted.iter().map(|p| format!(" at {p}")).collect::<Vec<_>>().join("\n")
}

/// Whether any problem is an error (`hasErrors`).
pub fn has_errors(problems: &[Problem]) -> bool {
    problems.iter().any(|p| p.error)
}

/// The parameters an entity target reads (`EntityTarget.contextParam`).
fn who_param(w: Who) -> u16 {
    match w {
        Who::This => THIS,
        Who::Attacker => ATTACKING,
        Who::DirectAttacker => DIRECT_ATTACKING,
        Who::AttackingPlayer => LAST_DAMAGE_PLAYER,
        Who::TargetEntity => TARGET,
        Who::InteractingEntity => INTERACTING,
    }
}

fn source_param(s: Source) -> u16 {
    match s {
        Source::BlockEntity => BLOCK_ENTITY,
        Source::Entity(w) => who_param(w),
        Source::Tool => TOOL,
    }
}

/// `LootItemCondition.ContextUser.requiredContextParams` of a condition
/// that is one.
fn condition_params(c: &Condition) -> Option<u16> {
    Some(match c {
        Condition::KilledByPlayer => LAST_DAMAGE_PLAYER,
        Condition::EntityProperties(w, _) | Condition::EntityScores(w, _) => who_param(*w),
        Condition::MatchBlock(pred) => BLOCK_STATE | if pred.nbt.is_some() { BLOCK_ENTITY } else { 0 },
        Condition::MatchTool(_) => TOOL,
        Condition::DamageSourceProperties(_) => ORIGIN | DAMAGE_SOURCE,
        Condition::LocationCheck(..) => ORIGIN,
        Condition::EnchantmentActiveCheck(_) => ENCHANTMENT_ACTIVE,
        Condition::EnvironmentAttributeCheck(check) => {
            if check.positional() {
                ORIGIN
            } else {
                0
            }
        }
        _ => return None,
    })
}

/// `LootContextUser.getRequiredParams` of a function.
fn function_params(k: &Kind) -> u16 {
    match k {
        Kind::CopyComponents(s, ..) => source_param(*s),
        Kind::CopyName(Some(w)) | Kind::SetName(_, Some(w), _) => who_param(*w),
        Kind::SetLore(lore) => lore.entity.map_or(0, who_param),
        Kind::CopyCustomData(NbtSource::Context(s), _) => source_param(*s),
        Kind::ApplyBonus(..) => TOOL,
        Kind::CopyState(..) => BLOCK_STATE,
        Kind::EnchantedCountIncrease(..) => ATTACKING,
        Kind::ExplorationMap(_) => ORIGIN,
        _ => 0,
    }
}

/// Account for every use of a referenced subtree without traversing it
/// again. Acyclic groups can still double the runtime work at every level.
#[derive(Clone, Copy, Default)]
struct Expansion {
    references: usize,
    depth: usize,
}

const MAX_REFERENCES: usize = 65_536;
const MAX_DEPTH: usize = 64;

/// A validation in one context (`ValidationContext`).
pub struct Validator<'a> {
    set: ParamSet,
    registries: Option<&'a Registries>,
    /// The elements being validated, to catch a loop (`visitedObjects`).
    visited: Vec<String>,
    /// A diamond of references must not multiply the work at every level.
    checked: BTreeMap<String, Expansion>,
    expansion: Expansion,
    constants: BTreeMap<String, Option<bool>>,
    /// Unreachable code still has to bind all named registry elements.
    bindings_only: bool,
    pub problems: Vec<Problem>,
}

impl<'a> Validator<'a> {
    pub fn new(set: ParamSet, registries: Option<&'a Registries>) -> Self {
        Self {
            set,
            registries,
            visited: Vec::new(),
            checked: BTreeMap::new(),
            expansion: Expansion::default(),
            constants: BTreeMap::new(),
            bindings_only: false,
            problems: Vec::new(),
        }
    }

    fn report(&mut self, path: &str, error: bool, text: String) {
        if error || !self.bindings_only {
            self.problems.push(Problem { path: path.to_string(), error, text });
        }
    }

    /// `ValidationContext.enterElement` for a root element
    /// (`RootElementPathElement`).
    pub fn root(registry: &str, id: &str) -> String {
        format!("{{{id}@minecraft:{registry}}}")
    }

    fn reference<T>(
        &mut self,
        path: &str,
        registry: &str,
        id: &str,
        found: Option<&T>,
        check: impl FnOnce(&mut Self, &str, &T),
    ) {
        let Some(value) = found else {
            self.report(path, true, format!("Unknown {registry}: {id}"));
            return;
        };
        if self.bindings_only {
            return;
        }
        let key = format!("{registry}:{id}");
        if self.visited.contains(&key) {
            self.report(path, true, format!("{id} of type minecraft:{registry} is recursively called"));
            return;
        }
        if self.visited.len() >= MAX_DEPTH {
            self.report(path, true, "Registry reference nesting is too deep".into());
            return;
        }
        let subtree = if let Some(&cached) = self.checked.get(&key) {
            if self.visited.len() + cached.depth > MAX_DEPTH {
                self.report(path, true, "Registry reference nesting is too deep".into());
                return;
            }
            cached
        } else {
            let parent = std::mem::take(&mut self.expansion);
            self.visited.push(key.clone());
            check(self, &format!("{path}->{{{id}@minecraft:{registry}}}"), value);
            self.visited.pop();
            let nested = std::mem::replace(&mut self.expansion, parent);
            let subtree = Expansion { references: nested.references.saturating_add(1), depth: nested.depth + 1 };
            self.checked.insert(key, subtree);
            subtree
        };
        let previous = self.expansion.references;
        self.expansion.references = previous.saturating_add(subtree.references);
        self.expansion.depth = self.expansion.depth.max(subtree.depth);
        if previous <= MAX_REFERENCES && self.expansion.references > MAX_REFERENCES {
            self.report(path, true, format!("Registry expansion exceeds {MAX_REFERENCES} references"));
        }
    }

    fn members<'s, T: Member>(&mut self, path: &str, set: &'s HolderSet<T>) -> &'s [T]
    where
        'a: 's,
    {
        if let Some(values) = set.resolve(self.registries) {
            return values;
        }
        if let HolderSet::Tag(tag) = set {
            self.report(path, true, format!("Unknown {} tag: #{tag}", T::REGISTRY));
        }
        &[]
    }

    fn guarded(&mut self, reachable: bool, check: impl FnOnce(&mut Self)) {
        let before = self.bindings_only;
        self.bindings_only |= !reachable;
        check(self);
        self.bindings_only = before;
    }

    /// `LootTable.validate`.
    pub fn table(&mut self, path: &str, t: &Table) {
        for (i, pool) in t.pools.iter().enumerate() {
            self.pool(&format!("{path}.pools[{i}]"), pool);
        }
        if let Some(f) = &t.modifier {
            self.function(&format!("{path}.modifier"), f);
        }
    }

    /// A table validated as a registry element: `{id@minecraft:loot_table}`.
    pub fn root_table(&mut self, id: &str, t: &Table) {
        self.visited.push(format!("loot_table:{id}"));
        self.table(&Self::root("loot_table", id), t);
        self.visited.pop();
    }

    fn pool(&mut self, path: &str, p: &Pool) {
        let possible = self.condition_can_pass(path, p.condition.as_ref());
        self.guarded(possible, |v| {
            v.int(&format!("{path}.rolls"), &p.rolls);
            v.float(&format!("{path}.bonus_rolls"), &p.bonus_rolls);
            if let Some(f) = &p.modifier {
                v.function(&format!("{path}.modifier"), f);
            }
            for (i, e) in p.entries.iter().enumerate() {
                v.entry(&format!("{path}.entries[{i}]"), e);
            }
        });
    }

    /// `LootPoolEntryContainer.validate` (its modifier only when its
    /// condition can pass), then a composite's children or a nested
    /// table's `value`, which are checked either way.
    fn entry(&mut self, path: &str, e: &Entry) {
        let possible = self.condition_can_pass(path, e.condition.as_ref());
        if let Some(f) = &e.modifier {
            self.guarded(possible, |v| v.function(&format!("{path}.modifier"), f));
        }
        match &e.kind {
            EntryKind::Alternatives(c) | EntryKind::Sequence(c) | EntryKind::Group(c) => {
                if c.is_empty() {
                    self.report(path, false, "Empty children list".into());
                }
                for (i, child) in c.iter().enumerate() {
                    self.entry(&format!("{path}.children[{i}]"), child);
                }
            }
            EntryKind::Slots(source) => self.slots(&format!("{path}.slot_source"), source),
            EntryKind::Table(refs, _) => {
                for (i, r) in self.members(&format!("{path}.value"), refs).iter().enumerate() {
                    let at = format!("{path}.value[{i}]");
                    match r {
                        TableRef::Inline(t) => self.table(&at, t),
                        TableRef::Id(id) => {
                            let t = self
                                .registries
                                .and_then(|r| r.loot_tables.get(id))
                                .map(AsRef::as_ref)
                                .or_else(|| builtin::table(id));
                            self.reference(&at, "loot_table", id, t, Self::table);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// `validateIfConditionCanPass`: the condition (at `.condition`) is
    /// validated, and a constant value is reported at `path`.
    fn condition_can_pass(&mut self, path: &str, c: Option<&Condition>) -> bool {
        let Some(c) = c else { return true };
        self.condition(&format!("{path}.condition"), c);
        self.constant_warning(path, c) != Some(false)
    }

    /// `validateConstantConditions` at `path`; None means either branch is possible.
    fn constant_warning(&mut self, path: &str, c: &Condition) -> Option<bool> {
        if self.bindings_only {
            return None;
        }
        let result = self.constant(c, &mut Vec::new());
        if let Some(value) = result {
            self.report(path, false, format!("Condition is always {value} in context {}", self.set));
        }
        result
    }

    /// `LootItemCondition.constantValue`.
    fn constant(&mut self, c: &Condition, seen: &mut Vec<String>) -> Option<bool> {
        if let Some(required) = condition_params(c) {
            return (required & !self.set.allowed() != 0).then_some(false);
        }
        match c {
            Condition::Inverted(t) => self.constant(t, seen).map(|v| !v),
            Condition::AllOf(terms) => {
                let terms = terms.resolve(self.registries)?;
                let values: Vec<_> = terms.iter().map(|t| self.constant(t, seen)).collect();
                if values.contains(&Some(false)) {
                    Some(false)
                } else if !values.is_empty() && values.iter().all(|v| *v == Some(true)) {
                    Some(true)
                } else {
                    None
                }
            }
            Condition::AnyOf(terms) => {
                let terms = terms.resolve(self.registries)?;
                let values: Vec<_> = terms.iter().map(|t| self.constant(t, seen)).collect();
                if values.contains(&Some(true)) {
                    Some(true)
                } else if !values.is_empty() && values.iter().all(|v| *v == Some(false)) {
                    Some(false)
                } else {
                    None
                }
            }
            Condition::Reference(id) => {
                if seen.len() >= 64 || seen.contains(id) {
                    return None;
                }
                if let Some(value) = self.constants.get(id) {
                    return *value;
                }
                let c = self.registries.and_then(|r| r.predicates.get(id)).or_else(|| builtin::predicate(id))?;
                seen.push(id.clone());
                let v = self.constant(c, seen);
                seen.pop();
                self.constants.insert(id.clone(), v);
                v
            }
            _ => None,
        }
    }

    /// A condition's own `validate`: its terms and references.
    pub fn condition(&mut self, path: &str, c: &Condition) {
        match c {
            Condition::Inverted(t) => self.condition(&format!("{path}.term"), t),
            Condition::AllOf(terms) | Condition::AnyOf(terms) => {
                for (i, t) in self.members(&format!("{path}.terms"), terms).iter().enumerate() {
                    self.condition(&format!("{path}.terms[{i}]"), t);
                }
            }
            Condition::Reference(id) => {
                let inner = self.registries.and_then(|r| r.predicates.get(id)).or_else(|| builtin::predicate(id));
                self.reference(path, "predicate", id, inner, Self::condition);
            }
            _ => self.condition_values(path, c),
        }
    }

    /// A function's `validate`: its condition first
    /// (`LootItemConditionalFunction`), then its parameters
    /// (`validateContextUsage`) and the functions inside it.
    pub fn function(&mut self, path: &str, f: &Function) {
        let possible = self.condition_can_pass(path, f.condition.as_ref());
        self.guarded(possible, |v| v.function_body(path, &f.kind));
    }

    fn require(&mut self, path: &str, params: u16) {
        let missing = params & !self.set.allowed();
        if missing != 0 && !self.bindings_only {
            let names: Vec<String> = (0..16)
                .map(|i| 1u16 << i)
                .filter(|b| missing & b != 0)
                .map(|b| format!("<parameter minecraft:{}>", name_of(b)))
                .collect();
            self.report(path, true, format!("Parameters [{}] are not provided in this context", names.join(", ")));
        }
    }

    fn function_body(&mut self, path: &str, kind: &Kind) {
        self.require(path, function_params(kind));
        if let Kind::EnchantWithLevels(_, Some(options)) | Kind::EnchantRandomly(Some(options), _) = kind {
            match options {
                super::Ids::Tag(tag) if super::enchantments::tag(self.registries, tag).is_none() => {
                    self.report(path, true, format!("Unknown enchantment tag: #{tag}"));
                }
                super::Ids::List(ids) => {
                    if let Some(id) = ids.iter().find(|id| {
                        super::enchantments::by_id(id).is_none()
                            && !self.registries.is_some_and(|r| r.pack_enchantments.contains(*id))
                    }) {
                        self.report(path, true, format!("Unknown enchantment: {id}"));
                    }
                }
                _ => {}
            }
        }
        match kind {
            Kind::SetRandomPotion(Some(super::Ids::Tag(tag))) => {
                if !self.registries.is_some_and(|r| r.potion_tags.contains_key(tag)) {
                    self.report(path, true, format!("Unknown potion tag: #{tag}"));
                }
            }
            Kind::Sequence(fs) => {
                for (i, g) in self.members(&format!("{path}.functions"), fs).iter().enumerate() {
                    self.function(&format!("{path}.functions[{i}]"), g);
                }
            }
            Kind::Filtered(_, pass, fail) => {
                if let Some(g) = pass {
                    self.function(&format!("{path}.on_pass"), g);
                }
                if let Some(g) = fail {
                    self.function(&format!("{path}.on_fail"), g);
                }
            }
            Kind::Reference(id) => {
                let inner = self.registries.and_then(|r| r.item_modifiers.get(id));
                self.reference(path, "item_modifier", id, inner, Self::function);
            }
            _ => self.function_values(path, kind),
        }
    }
}

/// `VanillaRegistries.validateLootData` for a pack's loot data: each
/// table in the context its `type` names (`types`, by namespaced id),
/// each predicate and item modifier in `generic`.
pub fn loot_data(registries: &Registries, types: &BTreeMap<String, String>) -> Vec<Problem> {
    let mut out = Vec::new();
    for (id, t) in &registries.loot_tables {
        let set = types.get(id).and_then(|n| ParamSet::by_name(n)).unwrap_or(ParamSet::GENERIC);
        let mut v = Validator::new(set, Some(registries));
        v.root_table(id, t);
        out.append(&mut v.problems);
    }
    fn roots<'a, T: Member>(
        out: &mut Vec<Problem>,
        r: &'a Registries,
        entries: &BTreeMap<String, T>,
        check: fn(&mut Validator<'a>, &str, &T),
    ) {
        for (id, data) in entries {
            let mut v = Validator::new(ParamSet::GENERIC, Some(r));
            v.visited.push(format!("{}:{id}", T::REGISTRY));
            check(&mut v, &Validator::root(T::REGISTRY, id), data);
            out.append(&mut v.problems);
        }
    }
    roots(&mut out, registries, &registries.predicates, Validator::condition);
    roots(&mut out, registries, &registries.item_modifiers, Validator::function);
    roots(&mut out, registries, &registries.int_providers, Validator::int);
    roots(&mut out, registries, &registries.float_providers, Validator::float);
    roots(&mut out, registries, &registries.slot_sources, Validator::slots);
    out
}

/// `ValidationWrapper.validateStandAlone` for a command's predicate or
/// modifier (`name`, an id or none for an inline one): `Err` with Java's
/// message, after logging the report, when it has errors.
pub fn command_element(
    set: ParamSet,
    registries: Option<&Registries>,
    name: Option<&str>,
    check: impl FnOnce(&mut Validator, &str),
) -> Result<(), String> {
    let registry = if set == ParamSet::COMMAND_PREDICATE { "predicate" } else { "item_modifier" };
    command_entry(registry, set, registries, name, check)
}

pub(crate) fn command_entry(
    registry: &str,
    set: ParamSet,
    registries: Option<&Registries>,
    name: Option<&str>,
    check: impl FnOnce(&mut Validator, &str),
) -> Result<(), String> {
    let mut v = Validator::new(set, registries);
    let path = match name {
        Some(id) => {
            v.visited.push(format!("{registry}:{id}"));
            Validator::root(registry, id)
        }
        None => String::new(),
    };
    check(&mut v, &path);
    if has_errors(&v.problems) {
        log::warn!("Failed to validate {}: {}", name.unwrap_or("[unregistered]"), report(&v.problems));
        return Err("Argument validation failed, see log file for details".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn table(v: serde_json::Value) -> Table {
        Table::parse(&v).unwrap()
    }

    #[test]
    fn a_function_missing_a_parameter_is_an_error_and_a_condition_a_warning() {
        let t = table(json!({
            "type": "minecraft:chest",
            "pools": [{
                "rolls": 1,
                "entries": [{"type": "minecraft:item", "name": "minecraft:stone",
                    "modifier": {"type": "minecraft:apply_bonus", "enchantment": "minecraft:fortune",
                        "formula": "minecraft:ore_drops"}}]
            }, {
                "rolls": 1,
                "condition": {"type": "minecraft:killed_by_player"},
                "entries": [{"type": "minecraft:item", "name": "minecraft:stone",
                    "modifier": {"type": "minecraft:copy_state", "block": "minecraft:stone", "properties": []}}]
            }]
        }));
        let mut v = Validator::new(ParamSet::CHEST, None);
        v.root_table("test:t", &t);
        assert_eq!(
            v.problems.iter().map(ToString::to_string).collect::<Vec<_>>(),
            [
                "{test:t@minecraft:loot_table}.pools[0].entries[0].modifier: [Error] Parameters \
                 [<parameter minecraft:tool>] are not provided in this context",
                "{test:t@minecraft:loot_table}.pools[1]: [Warning] Condition is always false in context \
                 [!minecraft:origin, minecraft:this_entity]",
            ]
        );
        // The second pool's copy_state isn't reached: its condition never holds.
        assert!(has_errors(&v.problems));
        let mut generic = Validator::new(ParamSet::GENERIC, None);
        generic.root_table("test:t", &t);
        assert!(generic.problems.is_empty(), "{:?}", generic.problems);
    }

    #[test]
    fn a_table_that_names_itself_is_recursively_called() {
        let t =
            table(json!({"pools": [{"rolls": 1, "entries": [{"type": "minecraft:loot_table", "value": "test:t"}]}]}));
        let mut r = Registries::default();
        r.loot_tables.insert("test:t".into(), t.into());
        let problems = loot_data(&r, &BTreeMap::new());
        assert_eq!(
            problems.iter().map(ToString::to_string).collect::<Vec<_>>(),
            ["{test:t@minecraft:loot_table}.pools[0].entries[0].value[0]: [Error] test:t of type \
              minecraft:loot_table is recursively called"]
        );
    }

    #[test]
    fn every_table_type_names_a_set() {
        for name in ["block", "entity", "chest", "fishing", "gift", "barter", "archaeology", "vault", "shearing"] {
            assert_eq!(ParamSet::by_name(&format!("minecraft:{name}")).map(|s| s.name), Some(name));
        }
        assert_eq!(ParamSet::COMMAND_MODIFIER.to_string(), "[!minecraft:origin, minecraft:this_entity]");
    }
}
