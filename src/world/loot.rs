//! LootTable.fill ordering and Java's persistent named random sequences.
use super::chest::Chest;
use super::terrain::Generator;
use crate::datapack::active::{self, Active};
use crate::loot_data::{Registries, enchantments};
use crate::{enchant::JavaRandom, inventory::Stack};
use glam::IVec3;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, LazyLock};

pub struct LootRandom(pub JavaRandom);
impl LootRandom {
    pub fn new(seed: u64) -> Self {
        Self(JavaRandom::new(seed as i64))
    }
    pub fn below(&mut self, n: u32) -> u32 {
        self.0.next_bounded(n as i32) as u32
    }
    pub fn boolean(&mut self) -> bool {
        self.0.next_boolean()
    }
}
pub trait Random {
    fn bounded(&mut self, n: u32) -> u32;
    fn boolean(&mut self) -> bool;
    fn float(&mut self) -> f32;
}
impl Random for LootRandom {
    fn bounded(&mut self, n: u32) -> u32 {
        self.below(n)
    }
    fn boolean(&mut self) -> bool {
        self.boolean()
    }
    fn float(&mut self) -> f32 {
        self.0.next_float()
    }
}
pub fn shuffle<T>(items: &mut [T], rng: &mut (impl Random + ?Sized)) {
    for n in (2..=items.len()).rev() {
        let i = rng.bounded(n as u32) as usize;
        items.swap(n - 1, i);
    }
}
/// Java shuffles available slots first, then splits stacks, then shuffles
/// the result; placement pops slots from the end. Existing slots survive.
pub fn fill(chest: &mut Chest, items: Vec<Stack>, rng: &mut impl Random, size: usize) {
    fill_dyn(chest, items, rng, size);
}

pub(crate) fn fill_dyn(chest: &mut Chest, mut items: Vec<Stack>, rng: &mut dyn Random, size: usize) {
    let mut slots: Vec<_> = (0..size.min(chest.slots.len())).filter(|&i| chest.slots[i].is_none()).collect();
    shuffle(&mut slots, rng);
    items.retain(|s| s.count > 0);
    let mut split = Vec::new();
    let mut singles = Vec::new();
    for s in items {
        if s.count > 1 {
            split.push(s);
        } else {
            singles.push(s);
        }
    }
    while slots.len() > singles.len() + split.len() && !split.is_empty() {
        // Mth.nextInt skips the draw when the inclusive bounds are equal.
        let i = if split.len() == 1 { 0 } else { rng.bounded(split.len() as u32) as usize };
        let mut s = split.remove(i);
        let half = s.count / 2;
        let count = if half == 1 { 1 } else { 1 + rng.bounded(half as u32) as u8 };
        s.count -= count;
        let copy = Stack { count, ..s };
        if s.count > 1 && rng.boolean() {
            split.push(s);
        } else {
            singles.push(s);
        }
        if copy.count > 1 && rng.boolean() {
            split.push(copy);
        } else {
            singles.push(copy);
        }
    }
    singles.extend(split);
    shuffle(&mut singles, rng);
    for stack in singles {
        let Some(i) = slots.pop() else { break };
        chest.slots[i] = Some(stack);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Xoroshiro {
    pub lo: u64,
    pub hi: u64,
}
/// `RandomSupport.mixStafford13`.
pub(crate) fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
    z ^ (z >> 31)
}
impl Xoroshiro {
    pub fn from_state(lo: u64, hi: u64) -> Self {
        if lo | hi == 0 { Self { lo: 0x9e3779b97f4a7c15, hi: 0x6a09e667f3bcc909 } } else { Self { lo, hi } }
    }
    pub fn sequence(seed: u64, key: &str) -> Self {
        Self::sequence_of(seed, Some(key))
    }
    /// `RandomSequence.createSequence`: the seed upgraded to 128 bits,
    /// xored with the id's MD5 when there is one, then mixed.
    pub fn sequence_of(seed: u64, key: Option<&str>) -> Self {
        let (a, b) = key.map_or((0, 0), |k| {
            let digest = md5(k.as_bytes());
            (u64::from_be_bytes(digest[..8].try_into().unwrap()), u64::from_be_bytes(digest[8..].try_into().unwrap()))
        });
        let lo = seed ^ 0x6a09e667f3bcc909;
        Self::from_state(mix(lo ^ a), mix(lo.wrapping_add(0x9e3779b97f4a7c15) ^ b))
    }
    /// `nextInt(bound)` for any positive Java int bound.
    pub fn next_int(&mut self, bound: u32) -> u32 {
        Random::bounded(self, bound)
    }
    pub fn next_long(&mut self) -> u64 {
        let a = self.lo;
        let mut b = self.hi;
        let result = a.wrapping_add(b).rotate_left(17).wrapping_add(a);
        b ^= a;
        self.lo = a.rotate_left(49) ^ b ^ (b << 21);
        self.hi = b.rotate_left(28);
        result
    }
    pub fn next_float(&mut self) -> f32 {
        (self.next_long() >> 40) as f32 / (1u32 << 24) as f32
    }
}
impl Random for Xoroshiro {
    fn bounded(&mut self, n: u32) -> u32 {
        assert!(n > 0);
        loop {
            let product = (self.next_long() as u32 as u64) * n as u64;
            let low = product as u32;
            if low >= n || low >= n.wrapping_neg() % n {
                return (product >> 32) as u32;
            }
        }
    }
    fn boolean(&mut self) -> bool {
        self.next_long() & 1 != 0
    }
    fn float(&mut self) -> f32 {
        self.next_float()
    }
}
/// Java's `RandomSequences`: the world's named random sequences, made from
/// the world seed, a salt and the sequence's id (v1.6 Track 3: `/random
/// reset` sets the salt and whether the seed and id are mixed in).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RandomSequences {
    pub sequences: BTreeMap<String, Xoroshiro>,
    pub salt: i32,
    pub include_world_seed: bool,
    pub include_sequence_id: bool,
}
impl Default for RandomSequences {
    fn default() -> Self {
        Self { sequences: BTreeMap::new(), salt: 0, include_world_seed: true, include_sequence_id: true }
    }
}
impl RandomSequences {
    pub fn get(&mut self, seed: u64, key: &str) -> &mut Xoroshiro {
        let (salt, world, id) = (self.salt, self.include_world_seed, self.include_sequence_id);
        self.sequences.entry(key.into()).or_insert_with(|| Self::create(seed, key, salt, world, id))
    }
    /// `createSequence`: `(world seed or 0) ^ salt`, then the id's MD5.
    pub fn create(seed: u64, key: &str, salt: i32, include_world_seed: bool, include_sequence_id: bool) -> Xoroshiro {
        let seed = (if include_world_seed { seed } else { 0 }) ^ (salt as i64 as u64);
        Xoroshiro::sequence_of(seed, include_sequence_id.then_some(key))
    }
    /// `reset(key)`: the sequence made again with the world's defaults.
    pub fn reset(&mut self, seed: u64, key: &str) {
        let made = Self::create(seed, key, self.salt, self.include_world_seed, self.include_sequence_id);
        self.sequences.insert(key.into(), made);
    }
    /// `reset(key, salt, includeWorldSeed, includeSequenceId)`.
    pub fn reset_with(&mut self, seed: u64, key: &str, salt: i32, include_world_seed: bool, include_sequence_id: bool) {
        self.sequences.insert(key.into(), Self::create(seed, key, salt, include_world_seed, include_sequence_id));
    }
    /// `clear()`: every sequence dropped; returns how many there were.
    pub fn clear(&mut self) -> usize {
        std::mem::take(&mut self.sequences).len()
    }
    /// `setSeedDefaults`.
    pub fn set_defaults(&mut self, salt: i32, include_world_seed: bool, include_sequence_id: bool) {
        (self.salt, self.include_world_seed, self.include_sequence_id) =
            (salt, include_world_seed, include_sequence_id);
    }
    /// The sequences as a JSON object of `[lo, hi]` states, as saves before
    /// v1.6 wrote them; with non-default seed settings, an object holding
    /// the settings and that map.
    pub fn serialize(&self) -> String {
        let map = serde_json::Value::Object(
            self.sequences.iter().map(|(k, s)| (k.clone(), serde_json::json!([s.lo, s.hi]))).collect(),
        );
        if self.salt == 0 && self.include_world_seed && self.include_sequence_id {
            return map.to_string();
        }
        serde_json::json!({
            "salt": self.salt,
            "include_world_seed": self.include_world_seed,
            "include_sequence_id": self.include_sequence_id,
            "sequences": map,
        })
        .to_string()
    }
    pub fn load(text: &str) -> Option<Self> {
        let v: serde_json::Value = serde_json::from_str(text).ok()?;
        let mut out = Self::default();
        let map = match v.get("sequences") {
            Some(map) if map.is_object() => {
                out.salt = v["salt"].as_i64().unwrap_or(0) as i32;
                out.include_world_seed = v["include_world_seed"].as_bool().unwrap_or(true);
                out.include_sequence_id = v["include_sequence_id"].as_bool().unwrap_or(true);
                map
            }
            _ => &v,
        };
        for (k, v) in map.as_object()? {
            out.sequences.insert(k.clone(), Xoroshiro::from_state(v[0].as_u64()?, v[1].as_u64()?));
        }
        Some(out)
    }
}
/// `RandomSupport.seedFromHashOf(name)`: the name's MD5 as two big-endian longs.
pub(crate) fn md5_longs(name: &str) -> (u64, u64) {
    let digest = md5(name.as_bytes());
    (u64::from_be_bytes(digest[..8].try_into().unwrap()), u64::from_be_bytes(digest[8..].try_into().unwrap()))
}

// RFC 1321 digest; Java RandomSupport uses MD5 bytes in big-endian longs.
pub(crate) fn md5(bytes: &[u8]) -> [u8; 16] {
    const SHIFTS: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14,
        20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6,
        10, 15, 21,
    ];
    let mut data = bytes.to_vec();
    data.push(0x80);
    while data.len() % 64 != 56 {
        data.push(0);
    }
    data.extend_from_slice(&((bytes.len() as u64) * 8).to_le_bytes());
    let mut state = [0x67452301u32, 0xefcdab89, 0x98badcfe, 0x10325476];
    for chunk in data.as_chunks::<64>().0 {
        let words: [u32; 16] = std::array::from_fn(|i| u32::from_le_bytes(chunk[i * 4..i * 4 + 4].try_into().unwrap()));
        let [mut a, mut b, mut c, mut d] = state;
        for (i, &shift) in SHIFTS.iter().enumerate() {
            let (f, g) = match i {
                0..=15 => ((b & c) | (!b & d), i),
                16..=31 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let k = (((i + 1) as f64).sin().abs() * 4294967296.0).floor() as u32;
            let next = b.wrapping_add(a.wrapping_add(f).wrapping_add(k).wrapping_add(words[g]).rotate_left(shift));
            a = d;
            d = c;
            c = b;
            b = next;
        }
        for (s, v) in state.iter_mut().zip([a, b, c, d]) {
            *s = s.wrapping_add(v);
        }
    }
    let mut out = [0; 16];
    for (c, s) in out.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        c.copy_from_slice(&s.to_le_bytes());
    }
    out
}

/// Placeholder map ids for a [`RolledChest`]'s maps until the world numbers them.
const UNNUMBERED_MAP: u32 = u32::MAX - 1024;

const MAX_TABLE_DEPTH: u32 = 4;

/// The names a built-in roll can resolve, including children of inline
/// tables. Index only the fixed corpus, never traverse pack JSON on workers.
#[derive(Default)]
struct TableInputs {
    keys: BTreeSet<String>,
    enchantment_tags: BTreeSet<&'static str>,
}

impl TableInputs {
    fn builtin(name: &str) -> Option<&'static Self> {
        static INPUTS: LazyLock<BTreeMap<&str, TableInputs>> = LazyLock::new(|| {
            let tables = facts()["tables"].as_object().expect("built-in loot tables");
            tables
                .iter()
                .map(|(name, table)| {
                    let mut inputs = TableInputs::default();
                    inputs.keys.insert(name.clone());
                    inputs.visit(table, 0);
                    (name.as_str(), inputs)
                })
                .collect()
        });
        INPUTS.get(name)
    }

    fn visit(&mut self, value: &'static serde_json::Value, depth: u32) {
        use serde_json::Value;
        match value {
            Value::Object(fields) => match value["type"].as_str().map(crate::loot_data::short_id) {
                Some("loot_table") => {
                    if depth < MAX_TABLE_DEPTH {
                        if let Some(id) = value["value"].as_str() {
                            let key = active::loot_key(id);
                            if let Some(child) = builtin_json(&key) {
                                self.visit(child, depth + 1);
                            }
                            self.keys.insert(key);
                        } else {
                            self.visit(&value["value"], depth + 1);
                        }
                    }
                }
                Some(kind @ ("enchant_randomly" | "enchant_with_levels")) => {
                    if let Some(tag) = value["options"].as_str().and_then(|s| s.strip_prefix('#')) {
                        self.enchantment_tags.insert(tag);
                    }
                    if kind == "enchant_with_levels" {
                        self.enchantment_tags.extend(crate::enchant::ExclusiveSet::ALL.map(|set| set.tag()));
                    }
                }
                _ => fields.values().for_each(|v| self.visit(v, depth)),
            },
            Value::Array(entries) => entries.iter().for_each(|v| self.visit(v, depth)),
            _ => {}
        }
    }

    fn overridden(&self, packs: Option<&Active>) -> bool {
        // Includes files which shadow a built-in table but failed to load.
        packs.is_some_and(|p| self.keys.iter().any(|key| p.loot_table(key).is_some()))
    }
}

struct WorkerRoll {
    version: u64,
    inputs: &'static TableInputs,
    registries: Option<Arc<Registries>>,
}

/// A seeded structure chest rolled away from the world, as
/// [`World::structure_loot`] rolls it, with its explorer maps drawn but not
/// yet numbered. An explorer map's biome preview took 100–190 ms on the M5
/// (2026-11-14), so workers roll fresh chunks' chests and the main thread
/// only numbers the maps ([`World::number_maps`]).
pub struct RolledChest {
    chest: Chest,
    maps: Vec<(crate::item::Item, super::maps::MapData)>,
    origin: IVec3,
    worker: Option<WorkerRoll>,
}

impl RolledChest {
    /// A zero seed needs the world's persistent sequence. A pack table,
    /// even a nested one, may need its clock, weather or edited biomes.
    pub(super) fn for_worker(g: &Generator, name: &str, seed: u64, origin: IVec3) -> Option<Self> {
        if seed == 0 {
            return None;
        }
        let inputs = TableInputs::builtin(name)?;
        let (version, packs) = active::versioned();
        if inputs.overridden(packs.as_deref()) {
            return None;
        }
        // Use the same snapshot for the check and the roll, including tags
        // supplied by packs without any loot tables.
        let mut rolled = Self::roll_in(g, name, seed, origin, packs.as_deref());
        let registries = packs.filter(|_| !inputs.enchantment_tags.is_empty()).map(|p| p.game_loot.registries.clone());
        rolled.worker = Some(WorkerRoll { version, inputs, registries });
        Some(rolled)
    }

    pub(super) fn is_current(&self) -> bool {
        let Some(WorkerRoll { version, inputs, registries }) = &self.worker else { return true };
        if !active::changed_since(*version) {
            return true;
        }
        let packs = active::active();
        let old = registries.as_deref();
        let current = packs.as_ref().map(|p| &*p.game_loot.registries);
        !inputs.overridden(packs.as_deref())
            && inputs.enchantment_tags.iter().all(|tag| enchantments::tag(old, tag) == enchantments::tag(current, tag))
    }

    pub fn roll(g: &Generator, name: &str, seed: u64, origin: IVec3) -> Self {
        Self::roll_in(g, name, seed, origin, active::active().as_deref())
    }

    fn roll_in(g: &Generator, name: &str, seed: u64, origin: IVec3, packs: Option<&Active>) -> Self {
        let mut maps = Vec::new();
        let mut rng = LootRandom::new(seed);
        let items = roll_items_dyn(name, &mut rng, &BiomeEnv::Generated(g), Some(origin), packs, &mut |s| {
            let data = super::maps::explorer_map_stack(g, origin, s, 50)?;
            let id = UNNUMBERED_MAP + maps.len() as u32;
            maps.push((s.item, data));
            Some(Stack { map_id: Some(id), ..Stack::new(s.item, 1) })
        });
        Self { chest: filled(name, items, &mut rng), maps, origin, worker: None }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn worker_conditions_use_the_seeded_chests_level_and_block() {
        use crate::loot_data::{Ctx, Env};
        use crate::world::terrain::{Dimension, Generator};

        let root = Generator::new(42);
        let nether = root.sibling(Dimension::Nether);
        let p = glam::IVec3::new(-23, 64, -87);
        let env = BiomeEnv::Generated(&nether);
        let mut rng = LootRandom::new(5);
        let mut ctx = Ctx::new(&env, &mut rng);
        assert_eq!(env.biome(p), Some(format!("minecraft:{}", nether.nether_biome_at(p).unwrap().name())));
        let hot =
            serde_json::json!({"type":"environment_attribute_check","attribute":"gameplay/fast_lava","value":true});
        let dry = serde_json::json!({"type":"environment_attribute_check","attribute":"gameplay/water_evaporates","value":true});
        assert!(condition_holds(&hot, &mut ctx));
        assert!(!condition_holds(&dry, &mut ctx));
        ctx.origin = Some(p.as_dvec3() + 0.5);
        assert!(condition_holds(&dry, &mut ctx));
        let home = BiomeEnv::Generated(&root);
        ctx.env = &home;
        assert!(!condition_holds(&hot, &mut ctx) && !condition_holds(&dry, &mut ctx));
    }

    #[test]
    fn structure_loot_skips_unrepresentable_weights_without_consuming_randomness() {
        let table = serde_json::json!({"pools": [
            {"rolls": 1, "entries": [
                {"name": "minecraft:diamond", "weight": 2147483647},
                {"name": "minecraft:emerald", "weight": 1}
            ]},
            {"rolls": 1, "entries": [{"name": "minecraft:stick"}]}
        ]});
        let mut rng = LootRandom::new(7);
        let mut ctx = crate::loot_data::Ctx::new(&crate::loot_data::NoEnv, &mut rng);
        let mut out = Vec::new();
        roll_table(&table, &mut ctx, &mut Some, &mut out, 0, None);
        assert_eq!(out, [Stack::new(crate::item::Item::STICK, 1)]);
        assert_eq!(rng.below(100_000), LootRandom::new(7).below(100_000));
    }

    #[test]
    fn structure_loot_rejects_excessive_rolls_before_spending_them() {
        let table = serde_json::json!({"pools": [
            {"rolls": 2147483647, "entries": [{"name": "minecraft:stick"}]}
        ]});
        let mut rng = LootRandom::new(7);
        let mut ctx = crate::loot_data::Ctx::new(&crate::loot_data::NoEnv, &mut rng);
        let mut out = Vec::new();
        roll_table(&table, &mut ctx, &mut Some, &mut out, 0, None);
        assert!(ctx.exhausted());
        assert!(out.is_empty());
        assert_eq!(amount(&serde_json::json!({"min":0, "max": 4294967295u32}), &mut ctx), 0);
        assert_eq!(amount(&serde_json::json!(4294967297u64), &mut ctx), 0);
    }

    #[test]
    fn md5_matches_rfc1321() {
        assert_eq!(
            md5(b"abc"),
            [0x90, 0x01, 0x50, 0x98, 0x3c, 0xd2, 0x4f, 0xb0, 0xd6, 0x96, 0x3f, 0x7d, 0x28, 0xe1, 0x7f, 0x72]
        );
        assert_eq!(
            md5(b""),
            [0xd4, 0x1d, 0x8c, 0xd9, 0x8f, 0x00, 0xb2, 0x04, 0xe9, 0x80, 0x09, 0x98, 0xec, 0xf8, 0x42, 0x7e]
        );
    }
    #[test]
    fn xoroshiro_first_step_is_derived_from_one_and_two() {
        let mut r = Xoroshiro::from_state(1, 2);
        // rotateLeft(1+2,17)+1 = 393217; xor state = 3.
        assert_eq!(r.next_long(), 393217);
        assert_eq!(r.lo, (1u64 << 49) ^ 3 ^ (3u64 << 21));
        assert_eq!(r.hi, 3u64 << 28);
    }
    #[test]
    fn java_lcg_seed_zero_matches_known_java_random_values() {
        let mut r = LootRandom::new(0);
        assert_eq!(r.0.next_int(), -1155484576);
        assert_eq!(r.0.next_int(), -723955400);
        let mut r = LootRandom::new(0);
        assert_eq!(r.below(100), 60);
        assert_eq!(r.below(100), 48);
    }
    #[test]
    fn persistent_sequences_resume_the_exact_next_draw_and_are_independent() {
        let mut s = RandomSequences::default();
        let key = "minecraft:chests/shipwreck_map";
        let first = s.get(42, key).next_long();
        let saved = s.serialize();
        let next = s.get(42, key).next_long();
        let mut loaded = RandomSequences::load(&saved).unwrap();
        assert_eq!(loaded.get(42, key).next_long(), next);
        assert_ne!(first, next);
        assert_eq!(
            s.get(42, "minecraft:chests/igloo_chest").next_long(),
            Xoroshiro::sequence(42, "minecraft:chests/igloo_chest").next_long()
        );
    }
    #[test]
    fn fill_conserves_items_keeps_occupied_slots_and_fills_visible_slots_only() {
        let mut c = Chest::default();
        c.slots[0] = Some(Stack::new(crate::item::Item::DIAMOND, 1));
        fill(&mut c, vec![Stack::new(crate::item::Item::ARROW, 14)], &mut LootRandom::new(42), 9);
        assert_eq!(c.slots[0], Some(Stack::new(crate::item::Item::DIAMOND, 1)));
        assert!(c.slots[9..].iter().all(Option::is_none));
        assert_eq!(
            c.slots
                .iter()
                .flatten()
                .filter(|s| s.item == crate::item::Item::ARROW)
                .map(|s| s.count as u32)
                .sum::<u32>(),
            14
        );
        assert!(c.slots[..9].iter().flatten().count() > 2);
    }
}

/// Resolve Java registry names without changing established player-facing names.
/// The cache keeps item/block name scans out of chunk registration.
pub fn java_item(name: &str) -> Option<crate::item::Item> {
    use super::block::Block;
    use crate::item::{ArmorMaterial, ArmorPiece, Item};
    static ITEMS: std::sync::OnceLock<BTreeMap<String, Option<Item>>> = std::sync::OnceLock::new();
    let items = ITEMS.get_or_init(|| {
        let mut out = BTreeMap::new();
        // Every entry name, including those of inline nested tables.
        fn names<'a>(v: &'a serde_json::Value, found: &mut Vec<&'a str>) {
            match v {
                serde_json::Value::Object(o) => {
                    if let Some(entries) = o.get("entries").and_then(|e| e.as_array()) {
                        found.extend(entries.iter().filter_map(|e| e["name"].as_str()));
                    }
                    o.values().for_each(|v| names(v, found));
                }
                serde_json::Value::Array(a) => a.iter().for_each(|v| names(v, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        names(&facts()["tables"], &mut found);
        {
            for name in found.into_iter().map(|s| s.trim_start_matches("minecraft:")) {
                {
                    out.entry(name.into()).or_insert_with(|| {
                        if let Some(item) = super::trial::java_item(name) {
                            return Some(item);
                        }
                        let block = match name {
                            "gold_block" => Some(Block::GOLD_BLOCK),
                            "iron_block" => Some(Block::IRON_BLOCK),
                            "diamond_block" => Some(super::stone_blocks::DIAMOND_BLOCK),
                            "emerald_block" => Some(Block::EMERALD_BLOCK),
                            "lapis_block" => Some(Block::LAPIS_BLOCK),
                            "coal_block" => Some(super::stone_blocks::COAL_BLOCK),
                            "iron_chain" => Some(Block::CHAIN),
                            "bone_block" => Some(super::gadgets::BONE_BLOCK),
                            "short_grass" => Some(Block::TALL_GRASS),
                            "snow_block" => Some(Block::SNOW),
                            "tnt" => Some(Block::TNT),
                            "pumpkin" => Some(Block::PUMPKIN),
                            _ => None,
                        };
                        block
                            .map(Item::from_block)
                            .or_else(|| match name {
                                "goat_horn" => Some(Item::GOAT_HORN),
                                "potion" => Some(Item::potion(crate::potion::Potion::WATER)),
                                "porkchop" => Some(Item::RAW_PORKCHOP),
                                "beef" => Some(Item::RAW_BEEF),
                                "chicken" => Some(Item::RAW_CHICKEN),
                                "mutton" => Item::from_name("raw mutton"),
                                "leather_helmet" => Some(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Leather)),
                                "leather_chestplate" => {
                                    Some(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Leather))
                                }
                                "leather_leggings" => Some(Item::armor(ArmorPiece::Leggings, ArmorMaterial::Leather)),
                                "splash_potion" => Some(Item::splash_potion(crate::potion::Potion::WATER)),
                                "lingering_potion" => Some(Item::LINGERING_POTION),
                                "tipped_arrow" => Some(Item::TIPPED_ARROW),
                                _ => Item::from_name(name),
                            })
                            // Last, so a name the chain above already resolves keeps its item.
                            .or_else(|| crate::java_registry::item(name, ""))
                    });
                }
            }
        }
        out
    });
    items.get(name).copied().flatten()
}

pub fn prepare() {
    let _ = java_item("map");
}

fn facts() -> &'static serde_json::Value {
    static DATA: std::sync::OnceLock<serde_json::Value> = std::sync::OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(include_str!("loot_tables.json")).expect("structure loot facts"))
}
/// A pack may use a conditional or convert an environment float to an
/// integer here. Keep the checked literal and legacy min/max forms.
fn amount(v: &serde_json::Value, ctx: &mut crate::loot_data::Ctx) -> u32 {
    if v.is_string() || v.get("type").is_some() {
        return crate::loot_data::number::Int::parse(v).map_or(0, |n| n.get(ctx).max(0) as u32);
    }
    if let Some(n) = v.as_u64() {
        u32::try_from(n).unwrap_or(0)
    } else {
        let lo = v["min"].as_f64().unwrap_or(0.0).floor() as u32;
        let hi = v["max"].as_f64().unwrap_or(lo as f64).floor() as u32;
        if lo >= hi {
            lo
        } else if hi - lo >= i32::MAX as u32 {
            0
        } else {
            lo + ctx.rng.bounded(hi - lo + 1)
        }
    }
}
fn contains(v: &serde_json::Value, name: &str) -> bool {
    v.as_array().is_some_and(|a| a.iter().any(|s| s.as_str() == Some(name)))
}
/// An enchantment the game lacked would leave the item as it was, so a book
/// stays a plain book rather than an empty enchanted one (none is missing
/// since v1.0 Track 5 registered Soul Speed).
fn apply_enchantment(stack: &mut Stack, name: &str, level: u8) {
    if let Some(e) = crate::enchant::Enchantment::from_name(name) {
        if stack.item == crate::item::Item::BOOK {
            stack.item = crate::item::Item::ENCHANTED_BOOK;
        }
        stack.enchants.set(e, level);
    }
}
/// `enchant_randomly` (shared with `loot_data`'s item modifiers).
pub(crate) fn enchant_random(
    stack: &mut Stack,
    name: &str,
    only_compatible: bool,
    ids: Option<&crate::loot_data::Ids>,
    ctx: &mut crate::loot_data::Ctx,
) {
    let mut options = enchantments::options(ids, ctx.registries);
    if only_compatible && name != "book" {
        options.retain(|e| contains(&facts()["enchantments"][e]["supported"], name));
    }
    if options.is_empty() {
        return;
    }
    let e = options[ctx.rng.bounded(options.len() as u32) as usize];
    let max = facts()["enchantments"][e]["max_level"].as_u64().unwrap() as u32;
    let level = if max <= 1 { 1 } else { 1 + ctx.rng.bounded(max) };
    apply_enchantment(stack, e, level as u8);
}

/// `EnchantmentHelper.enchantItem` at a drawn `cost` (`enchant_with_levels`,
/// shared with `loot_data`'s item modifiers).
pub(crate) fn enchant_with_cost(
    stack: &mut Stack,
    name: &str,
    cost: i32,
    ids: Option<&crate::loot_data::Ids>,
    ctx: &mut crate::loot_data::Ctx,
) {
    let rng = &mut *ctx.rng;
    let mut enchantability = stack.enchantability();
    if enchantability == 0 && (name.ends_with("_spear") || name.ends_with("_sword")) {
        enchantability = match name.split('_').next().unwrap_or("") {
            "wooden" => 15,
            "stone" => 5,
            "iron" => 14,
            "golden" => 22,
            "diamond" => 10,
            "netherite" => 15,
            "copper" => 13,
            _ => 0,
        };
    }
    if enchantability == 0 {
        return;
    }
    let extra = 1 + rng.bounded(enchantability / 4 + 1) + rng.bounded(enchantability / 4 + 1);
    let cost = cost.wrapping_add(extra as i32);
    let span = (rng.float() + rng.float() - 1.0) * 0.15;
    let mut cost = ((cost as f32 + cost as f32 * span).round() as i32).max(1) as u32;
    let mut available = Vec::new();
    for e in enchantments::options(ids, ctx.registries) {
        let data = &facts()["enchantments"][e];
        if name != "book" && !contains(&data["primary"], name) {
            continue;
        }
        for level in (1..=data["max_level"].as_u64().unwrap() as u8).rev() {
            let at = |key: &str| {
                data[key]["base"].as_u64().unwrap() as u32
                    + (level as u32 - 1) * data[key]["per_level_above_first"].as_u64().unwrap() as u32
            };
            if (at("min_cost")..=at("max_cost")).contains(&cost) {
                if let Some(enchantment) = enchantments::by_id(e) {
                    available.push((enchantment, level, data["weight"].as_u64().unwrap() as u32));
                }
                break;
            }
        }
    }
    let mut last = None;
    while !available.is_empty() {
        let total = available.iter().map(|e| e.2).sum();
        let mut roll = rng.bounded(total);
        for &(e, l, w) in &available {
            if roll < w {
                stack.enchants.set(e, l);
                last = Some(e);
                break;
            }
            roll -= w;
        }
        if rng.bounded(50) > cost {
            break;
        }
        if let Some(last) = last {
            available.retain(|(e, _, _)| enchantments::compatible(ctx.registries, last, *e));
        }
        cost /= 2;
    }
    if stack.item == crate::item::Item::BOOK {
        stack.item = crate::item::Item::ENCHANTED_BOOK;
    }
}
/// Roll the normalized Java pools in declaration order. The resolver runs
/// exploration modifiers before the fill shuffles, so discarded maps do not
/// consume a slot or a stack-splitting draw.
pub fn table_with_random(name: &str, rng: &mut impl Random, resolve: impl FnMut(Stack) -> Option<Stack>) -> Chest {
    table_with_random_at(name, rng, None, resolve)
}

/// [`table_with_random`] for a container in `biome` (Java's `ORIGIN`), which
/// `location_check` conditions test.
pub fn table_with_random_at(
    name: &str,
    rng: &mut impl Random,
    biome: Option<&str>,
    resolve: impl FnMut(Stack) -> Option<Stack>,
) -> Chest {
    let items = roll_items_at(name, rng, biome, resolve);
    filled(name, items, rng)
}

fn filled(name: &str, items: Vec<Stack>, rng: &mut dyn Random) -> Chest {
    let mut chest = Chest::default();
    let size = if name == "jungle_temple_dispenser" || name.starts_with("dispensers/") { 9 } else { 27 };
    fill_dyn(&mut chest, items, rng, size);
    chest
}

/// `LootTable.getRandomItems`: every stack a named table yields, in roll
/// order, before any container fill. Unknown tables yield nothing.
pub fn roll_items(name: &str, rng: &mut impl Random, resolve: impl FnMut(Stack) -> Option<Stack>) -> Vec<Stack> {
    roll_items_at(name, rng, None, resolve)
}

/// [`roll_items`] at a position in `biome`: entries with a `location_check`
/// condition are kept when it holds there (and dropped without a biome).
pub fn roll_items_at(
    name: &str,
    rng: &mut impl Random,
    biome: Option<&str>,
    mut resolve: impl FnMut(Stack) -> Option<Stack>,
) -> Vec<Stack> {
    let packs = active::active();
    roll_items_dyn(name, rng, &BiomeEnv::Known(biome), biome.map(|_| glam::IVec3::ZERO), packs.as_deref(), &mut resolve)
}

fn roll_items_dyn(
    name: &str,
    rng: &mut dyn Random,
    env: &dyn crate::loot_data::Env,
    origin: Option<glam::IVec3>,
    active: Option<&Active>,
    resolve: &mut dyn FnMut(Stack) -> Option<Stack>,
) -> Vec<Stack> {
    let mut ctx = crate::loot_data::Ctx::new(env, rng);
    ctx.origin = origin.map(|p| p.as_dvec3() + glam::DVec3::splat(0.5));
    ctx.registries = active.map(|a| &*a.game_loot.registries);
    roll_items_in(name, &mut ctx, active, resolve)
}

/// The structure table's map and item handling with the caller's actual
/// loot context, including the opener and the container's position.
pub(crate) fn roll_items_in(
    name: &str,
    ctx: &mut crate::loot_data::Ctx,
    active: Option<&crate::datapack::active::Active>,
    resolve: &mut dyn FnMut(Stack) -> Option<Stack>,
) -> Vec<Stack> {
    let mut items = Vec::new();
    if let Some(table) = loot_table(name, active) {
        roll_table(table, ctx, resolve, &mut items, 0, active);
    }
    if ctx.exhausted() {
        items.clear();
    }
    items
}

/// v1.8 Track 1: a built-in table's JSON by the game's name for it, never
/// a pack's.
pub fn builtin_json(name: &str) -> Option<&'static serde_json::Value> {
    let table = &facts()["tables"][name];
    table.is_object().then_some(table)
}

/// Whether the game has a built-in loot table of this name.
pub fn builtin_table(name: &str) -> bool {
    facts()["tables"][name].is_object()
}

/// A loot table by the game's name for it (`chests/` left off): a data
/// pack's (v1.6 Track 1) or the built-in one.
fn loot_table<'a>(name: &str, active: Option<&'a crate::datapack::active::Active>) -> Option<&'a serde_json::Value> {
    active.and_then(|a| a.loot_table(name)).unwrap_or_else(|| builtin_json(name))
}

/// The finite set of built-in ids the data-driven roller can reference.
pub(crate) fn builtin_ids() -> impl Iterator<Item = String> {
    facts()["tables"].as_object().expect("built-in loot tables").keys().map(|key| sequence_key(key))
}

/// Standalone rolls and generation workers. Once a world is available
/// rolls use WorldEnv for the clock, weather and block-level biome edits.
enum BiomeEnv<'a> {
    Known(Option<&'a str>),
    Generated(&'a super::terrain::Generator),
}
impl crate::loot_data::Env for BiomeEnv<'_> {
    fn dimension(&self) -> String {
        self.level().unwrap_or_default().id().into()
    }

    fn level(&self) -> Option<super::terrain::Dimension> {
        Some(match self {
            Self::Known(_) => super::terrain::Dimension::Overworld,
            Self::Generated(g) => g.dimension,
        })
    }

    fn biome(&self, p: glam::IVec3) -> Option<String> {
        match self {
            Self::Known(b) => b.map(crate::loot_data::full_id),
            Self::Generated(g) => Some(crate::loot_data::full_id(g.biome_name_at(p))),
        }
    }
}

/// A pool or entry condition, through `loot_data`.
fn condition_holds(c: &serde_json::Value, ctx: &mut crate::loot_data::Ctx) -> bool {
    crate::loot_data::Condition::parse(c).is_ok_and(|condition| condition.test(ctx))
}

/// One function, through `loot_data`: `None` when it empties the stack.
fn shared_function(m: &serde_json::Value, stack: Stack, ctx: &mut crate::loot_data::Ctx) -> Option<Stack> {
    let Ok(function) = crate::loot_data::Function::parse(m) else { return Some(stack) };
    function.apply(Some(stack), ctx)
}

/// One table's pools; `loot_table` entries recurse with the same random,
/// as a nested `NestedLootTable` shares its parent's context.
fn roll_table(
    table: &serde_json::Value,
    ctx: &mut crate::loot_data::Ctx,
    resolve: &mut dyn FnMut(Stack) -> Option<Stack>,
    items: &mut Vec<Stack>,
    depth: u32,
    active: Option<&crate::datapack::active::Active>,
) {
    for pool in table["pools"].as_array().into_iter().flatten() {
        // Pool conditions this corpus uses: `random_chance` draws a float.
        if let Some(c) = pool.get("condition")
            && !condition_holds(c, ctx)
        {
            continue;
        }
        // Java drops entries whose conditions fail before summing weights.
        let Some(entries) = pool["entries"].as_array() else { continue };
        if !ctx.spend(entries.len() + 1) {
            return;
        }
        let entries: Vec<_> = entries
            .iter()
            .filter(|e| e.get("condition").is_none_or(|c| condition_holds(c, ctx)))
            // These built-in entries have no quality adjustment.
            // Only positive weights participate, including in the test
            // for a single possible entry that needs no random draw.
            .filter_map(|e| {
                let weight = e["weight"].as_i64().unwrap_or(1);
                let weight = i32::try_from(weight).ok()?;
                (weight > 0).then_some((e, weight as u32))
            })
            .collect();
        if entries.is_empty() {
            continue;
        }
        let Some(weight) =
            entries.iter().try_fold(0u32, |n, (_, w)| n.checked_add(*w).filter(|&sum| sum <= i32::MAX as u32))
        else {
            log::warn!("Loot pool weight exceeds the random source's range");
            continue;
        };
        let rolls = amount(&pool["rolls"], ctx) as usize;
        if !ctx.spend(rolls.saturating_mul(entries.len())) {
            return;
        }
        for _ in 0..rolls {
            if ctx.exhausted() {
                return;
            }
            let mut roll = if entries.len() == 1 { 0 } else { ctx.rng.bounded(weight) };
            let Some(entry) = entries.iter().find_map(|&(e, w)| {
                if roll < w {
                    Some(e)
                } else {
                    roll -= w;
                    None
                }
            }) else {
                continue;
            };
            if entry["type"].as_str().map(crate::loot_data::short_id) == Some("loot_table") {
                if depth < MAX_TABLE_DEPTH {
                    match &entry["value"] {
                        serde_json::Value::String(n) => {
                            // A pack can replace a child of a built-in
                            // chest table. It inherits this same opener,
                            // luck and random, including for bonus rolls.
                            let id = crate::loot_data::full_id(n);
                            if ctx.registries.is_some_and(|r| r.removed_tables.contains(&id)) {
                                continue;
                            }
                            if let Some(t) = ctx.registries.and_then(|r| r.loot_tables.get(&id)) {
                                t.roll_raw(ctx, &[], depth + 1, items);
                            } else if let Some(nested) = loot_table(&crate::datapack::active::loot_key(n), active) {
                                roll_table(nested, ctx, resolve, items, depth + 1, active);
                            }
                        }
                        inline @ serde_json::Value::Object(_) => {
                            roll_table(inline, ctx, resolve, items, depth + 1, active)
                        }
                        _ => {}
                    }
                }
                continue;
            }
            let Some(name) = entry["name"].as_str().map(|s| s.trim_start_matches("minecraft:")) else { continue };
            // Unsupported entries execute their modifiers and retain RNG draws,
            // then discard their result. Names supply compatibility even when
            // no inventory item exists.
            let item = java_item(name);
            let mut stack = Stack::new(item.unwrap_or(crate::item::Item::STICK), 1);
            let mut mods = Vec::new();
            for list in [&entry["modifier"], &pool["modifier"], &table["modifier"]] {
                match list {
                    serde_json::Value::Array(a) => mods.extend(a.iter()),
                    serde_json::Value::Object(_) | serde_json::Value::String(_) => mods.push(list),
                    _ => {}
                }
            }
            let mut discard = false;
            for m in mods {
                if let Some(c) = m.get("condition")
                    && !condition_holds(c, ctx)
                {
                    continue;
                }
                match m["type"].as_str().unwrap_or("").trim_start_matches("minecraft:") {
                    // v1.6 Track 3: through `loot_data`, as a data pack's are.
                    "set_count" | "set_damage" => match shared_function(m, stack, ctx) {
                        Some(changed) => stack = changed,
                        None => discard = true,
                    },
                    kind @ ("enchant_randomly" | "enchant_with_levels") => {
                        let Ok(ids) = enchantments::parse(m) else { continue };
                        if kind == "enchant_randomly" {
                            let compatible = crate::loot_data::json_bool(&m["only_compatible"]).unwrap_or(true);
                            enchant_random(&mut stack, name, compatible, ids.as_ref(), ctx);
                        } else {
                            let Ok(provider) = crate::loot_data::number::Int::parse(&m["levels"]) else { continue };
                            let cost = provider.get(ctx);
                            enchant_with_cost(&mut stack, name, cost, ids.as_ref(), ctx);
                        }
                    }
                    // Fixed levels; an enchantment another track has not
                    // added yet leaves this entry blank (integration hook).
                    "set_enchantments" => {
                        for (e, level) in m["enchantments"].as_object().into_iter().flatten() {
                            let e = e.trim_start_matches("minecraft:");
                            if crate::enchant::Enchantment::from_name(e).is_none() {
                                discard = true;
                            }
                            apply_enchantment(&mut stack, e, level.as_u64().unwrap_or(1).min(255) as u8);
                        }
                    }
                    "set_potion" => {
                        if let Some(potion) = m["id"].as_str().and_then(crate::potion::Potion::from_id) {
                            match name {
                                "lingering_potion" | "tipped_arrow" => stack.entity_data = u32::from(potion.0) + 1,
                                "splash_potion" => stack.item = crate::item::Item::splash_potion(potion),
                                _ => stack.item = crate::item::Item::potion(potion),
                            }
                        } else if matches!(name, "potion" | "splash_potion" | "lingering_potion" | "tipped_arrow") {
                            // A potion this build lacks (wind charged, oozing,
                            // weaving, infested) stays blank.
                            discard = true;
                        }
                    }
                    "set_ominous_bottle_amplifier" => {
                        let amplifier = amount(&m["amplifier"], ctx).min(4) as u8;
                        stack.item = super::trial::ominous_bottle(amplifier);
                    }
                    "set_instrument" => {
                        stack.item = crate::item::Item(crate::item::Item::GOAT_HORN.0 + ctx.rng.bounded(4) as u16);
                    }
                    // v0.16 Track D: an abandoned camp map's `filled_map.*` name,
                    // R7c: as Java's `item_name` where the function targets it.
                    "set_name" if m["target"].as_str() == Some("item_name") => {
                        if let Some(key) = m["name"]["translate"].as_str() {
                            stack.item_name = crate::inventory::ItemName::new(key);
                        }
                    }
                    "set_name" => {
                        if let Some(key) = m["name"]["translate"].as_str().and_then(|k| k.strip_prefix("filled_map.")) {
                            let words: Vec<String> = key
                                .split('_')
                                .filter(|w| !w.is_empty())
                                .map(|w| w[..1].to_uppercase() + &w[1..])
                                .collect();
                            stack.name = crate::inventory::StackName::new(&words.join(" ")).unwrap_or_default();
                        }
                    }
                    "exploration_map" => {
                        // An abandoned camp map carries its destination to the resolver.
                        if name == "abandoned_camp_map"
                            && let Some(i) = m["destination"].as_str().and_then(super::camp_maps::destination_of_tag)
                        {
                            stack.entity_data = i as u32 + 1;
                        }
                        if let Some(mapped) = resolve(stack) {
                            stack = crate::inventory::Stack { name: stack.name, item_name: stack.item_name, ..mapped };
                        } else {
                            discard = true;
                        }
                    }
                    "filtered"
                        if m["item_filter"]["predicates"].get("minecraft:map_id").is_some()
                            && stack.map_id.is_none() =>
                    {
                        discard = true
                    }
                    // A map filter on a map that has its number keeps it.
                    "filtered" => {}
                    "set_stew_effect" => {
                        if let Some(effects) = m["effects"].as_array().filter(|e| !e.is_empty()) {
                            let e = &effects[ctx.rng.bounded(effects.len() as u32) as usize];
                            let duration = amount(&e["duration"], ctx);
                            // v1.4 Track 4: the stew keeps the effect drawn.
                            if stack.item == crate::item::Item::SUSPICIOUS_STEW
                                && let Some(code) = e["type"]
                                    .as_str()
                                    .and_then(|id| crate::entity::mooshroom::loot_stew_code(id, duration))
                            {
                                stack.entity_data = code;
                            }
                        }
                    }
                    _ => match shared_function(m, stack, ctx) {
                        Some(changed) => stack = changed,
                        None => discard = true,
                    },
                }
            }
            if item.is_some() && !discard && stack.count > 0 {
                ctx.push_reward(items, stack);
            }
        }
    }
}
pub fn table(seed: u64, name: &str) -> Chest {
    table_with_random(name, &mut LootRandom::new(seed), |_| None)
}

/// A table rolled into a one-slot container (a decorated pot's
/// `unpackLootTable`): `fill` places the first stack whole and drops the rest.
pub fn single_slot(seed: u64, name: &str) -> Option<Stack> {
    let mut rng = LootRandom::new(seed);
    let items = roll_items(name, &mut rng, |_| None);
    fill_slot(items, &mut rng)
}

fn fill_slot(items: Vec<Stack>, rng: &mut LootRandom) -> Option<Stack> {
    let mut chest = Chest::default();
    fill(&mut chest, items, rng, 1);
    chest.slots[0]
}

impl super::World {
    pub(super) fn pot_loot(&mut self, seed: u64, name: &str, p: glam::IVec3) -> Option<Stack> {
        let mut rng = LootRandom::new(seed);
        let items = self.roll_level_items(name, &mut rng, Some(p));
        fill_slot(items, &mut rng)
    }

    /// The level owns the maps to number, but all other context state is
    /// read-only during the roll, as in fill_container_loot.
    pub(crate) fn roll_level_items(
        &mut self,
        name: &str,
        rng: &mut dyn Random,
        origin: Option<glam::IVec3>,
    ) -> Vec<Stack> {
        let mut maps = std::mem::take(&mut self.maps);
        let env = crate::datapack::game_loot::WorldEnv(self);
        let packs = active::active();
        let items = roll_items_dyn(name, rng, &env, origin, packs.as_deref(), &mut |s| {
            maps.explorer_stack(&self.generator, origin?, s, 50)
        });
        self.maps = maps;
        items
    }

    /// A zero/absent loot seed follows the table's persistent world sequence,
    /// as LootParams.Builder.withOptionalRandomSeed does in Java.
    pub fn structure_loot(&mut self, name: &str, seed: Option<u64>, origin: glam::IVec3) -> Chest {
        if let Some(seed) = seed.filter(|&s| s != 0) {
            let mut rng = LootRandom::new(seed);
            let items = self.roll_level_items(name, &mut rng, Some(origin));
            filled(name, items, &mut rng)
        } else {
            let key = sequence_key(name);
            let mut sequence = *self.loot_sequences.get(self.generator.seed, &key);
            let items = self.roll_level_items(name, &mut sequence, Some(origin));
            let chest = filled(name, items, &mut sequence);
            *self.loot_sequences.get(self.generator.seed, &key) = sequence;
            chest
        }
    }

    /// `rolled`'s chest with its explorer maps numbered, in roll order, as
    /// [`World::structure_loot`] would have numbered them.
    pub(super) fn number_maps(&mut self, rolled: RolledChest) -> Chest {
        let RolledChest { mut chest, maps, origin, .. } = rolled;
        for (i, (item, data)) in maps.into_iter().enumerate() {
            let unnumbered = Some(UNNUMBERED_MAP + i as u32);
            // R7c: an abandoned camp map's destination, from its name.
            let camp = (item == super::camp_maps::CAMP_MAP)
                .then(|| chest.slots.iter().flatten().find(|s| s.map_id == unnumbered).and_then(|s| s.item_name))
                .flatten()
                .and_then(|n| super::camp_maps::DESTINATIONS.iter().position(|d| d.1 == n.text()));
            let stack = Stack { entity_data: camp.map_or(0, |d| d as u32 + 1), ..Stack::new(item, 1) };
            // A map whose target an earlier map referenced searches again
            // here, where the references are (`skip_existing_chunks`).
            let id = if self.maps.claim_target(&self.generator, origin, &stack, &data) {
                self.maps.create(data, item).map_id
            } else {
                self.maps.explorer_stack(&self.generator, origin, stack, 50).and_then(|s| s.map_id)
            };
            if let Some(slot) = chest.slots.iter_mut().find(|s| s.is_some_and(|s| s.map_id == unnumbered)) {
                match id {
                    Some(id) => slot.as_mut().unwrap().map_id = Some(id),
                    None => *slot = None,
                }
            }
        }
        chest
    }

    /// `LootTable.getRandomItems` with the table's persistent named random
    /// sequence (vault rewards, trial spawner ejections).
    pub fn loot_stacks(&mut self, name: &str, origin: glam::IVec3) -> Vec<Stack> {
        self.loot_stacks_at(name, Some(origin))
    }

    pub(crate) fn loot_stacks_at(&mut self, name: &str, origin: Option<glam::IVec3>) -> Vec<Stack> {
        let key = sequence_key(name);
        let mut sequence = *self.loot_sequences.get(self.generator.seed, &key);
        let items = self.roll_level_items(name, &mut sequence, origin);
        *self.loot_sequences.get(self.generator.seed, &key) = sequence;
        items
    }
}

/// v1.6 Track 3: the built-in table a Java loot table id names (its key
/// for [`World::loot_stacks`]), if the game has it.
pub fn builtin_table_key(id: &str) -> Option<String> {
    let path = id.strip_prefix("minecraft:").unwrap_or(id);
    let key = path.strip_prefix("chests/").unwrap_or(path);
    (facts()["tables"][key].is_object() && sequence_key(key) == format!("minecraft:{path}")).then(|| key.to_string())
}

/// A table's `random_sequence`: chest tables are named without their
/// `chests/` folder here; spawner, dispenser, equipment and entity tables
/// keep theirs.
pub fn sequence_key(name: &str) -> String {
    if ["spawners/", "dispensers/", "equipment/", "entities/", "pots/", "barrels/", "archaeology/"]
        .iter()
        .any(|f| name.starts_with(f))
    {
        format!("minecraft:{name}")
    } else {
        format!("minecraft:chests/{name}")
    }
}

#[cfg(test)]
mod reference_tests {
    use super::*;
    use crate::item::Item;
    #[test]
    fn named_sequence_matches_the_independent_jdk_md5_oracle() {
        let mut r = Xoroshiro::sequence(42, "minecraft:chests/shipwreck_map");
        assert_eq!((r.lo, r.hi), (14474646034769971954, 11881435880415453716));
        for expected in [187261483733214841, 6670933311659465707, 11535633699340623698, 9528855927551693442] {
            assert_eq!(r.next_long(), expected);
        }
    }
    #[test]
    fn cartographer_pool_and_slot_order_match_jdk_random_and_collections() {
        // Reproduce: java tools/JavaLootVectors.java. This independent oracle
        // uses JDK Random, exact set_count ranges and Collections.shuffle.
        for (seed, expected) in [
            (0, vec![(26, Item::STICK, 1)]),
            (42, vec![(9, Item::PAPER, 2), (17, Item::PAPER, 2)]),
            (12345, vec![(2, Item::BREAD, 1), (13, Item::BREAD, 1), (25, Item::BREAD, 2), (26, Item::COMPASS, 1)]),
            // The second pool's bundle (weight 1 against an empty weight 2).
            (1, vec![(8, crate::content::bundle::BUNDLE, 1), (9, Item::BREAD, 1), (24, Item::BREAD, 1)]),
        ] {
            let c = table(seed, "village/village_cartographer");
            let observed: Vec<_> =
                c.slots.iter().enumerate().filter_map(|(i, s)| s.map(|s| (i, s.item, s.count))).collect();
            assert_eq!(observed, expected);
        }
    }
    #[test]
    fn stack_splitting_matches_independent_jdk_random_oracle() {
        let mut chest = Chest::default();
        fill(
            &mut chest,
            vec![Stack::new(Item::ARROW, 14), Stack::new(Item::PAPER, 3), Stack::new(Item::DIAMOND, 1)],
            &mut LootRandom::new(42),
            9,
        );
        let expected = [
            Some(Stack::new(Item::DIAMOND, 1)),
            None,
            Some(Stack::new(Item::PAPER, 2)),
            None,
            None,
            None,
            Some(Stack::new(Item::ARROW, 4)),
            Some(Stack::new(Item::PAPER, 1)),
            Some(Stack::new(Item::ARROW, 10)),
        ];
        assert_eq!(&chest.slots[..9], &expected);
        assert!(chest.slots[9..].iter().all(Option::is_none));
    }
    #[test]
    fn java_registry_aliases_keep_existing_loot_items() {
        assert_eq!(java_item("gold_block"), Some(Item::from_block(super::super::block::Block::GOLD_BLOCK)));
        assert_eq!(java_item("porkchop"), Some(Item::RAW_PORKCHOP));
        assert_eq!(java_item("iron_chain"), Some(Item::from_block(super::super::block::Block::CHAIN)));
        // Java's `wheat` is both the crop block and the item; loot means the item.
        assert_eq!(java_item("wheat"), Some(Item::WHEAT));
        assert_eq!(crate::java_registry::item("wheat", ""), Some(Item::WHEAT));
    }
    #[test]
    fn unseeded_tables_resume_after_world_save() {
        let g = std::sync::Arc::new(super::super::terrain::Generator::new(42));
        let mut w = super::super::World::new_headless(g.clone(), Default::default(), 1);
        let _ = w.structure_loot("village/village_cartographer", None, glam::IVec3::ZERO);
        let saved = w.loot_sequences.serialize();
        let expected = w.structure_loot("village/village_cartographer", None, glam::IVec3::ZERO);
        let mut reloaded = super::super::World::new_headless(g, Default::default(), 1);
        reloaded.loot_sequences = RandomSequences::load(&saved).unwrap();
        assert_eq!(reloaded.structure_loot("village/village_cartographer", None, glam::IVec3::ZERO), expected);
        assert_eq!(reloaded.loot_sequences, w.loot_sequences);
    }
    #[test]
    fn data_tables_have_supported_modifiers_and_ordered_pools() {
        for (name, t) in facts()["tables"].as_object().unwrap() {
            assert_eq!(t["random_sequence"], sequence_key(name));
            for p in t["pools"].as_array().unwrap() {
                for e in p["entries"].as_array().unwrap() {
                    let mut modifiers = Vec::new();
                    for list in [&e["modifier"], &p["modifier"], &t["modifier"]] {
                        match list {
                            serde_json::Value::Array(a) => modifiers.extend(a.iter()),
                            serde_json::Value::Object(_) => modifiers.push(list),
                            _ => {}
                        }
                    }
                    for m in modifiers {
                        assert!(matches!(
                            m["type"].as_str().unwrap(),
                            "minecraft:set_count"
                                | "minecraft:set_damage"
                                | "minecraft:enchant_randomly"
                                | "minecraft:enchant_with_levels"
                                | "minecraft:exploration_map"
                                | "minecraft:filtered"
                                | "minecraft:set_instrument"
                                | "minecraft:set_potion"
                                | "minecraft:set_stew_effect"
                                | "minecraft:set_ominous_bottle_amplifier"
                                | "minecraft:set_enchantments"
                                | "minecraft:set_name"
                        ));
                    }
                }
            }
            let chest = table(17, name);
            assert!(
                chest.slots.iter().flatten().all(|s| s.item.is_valid() && s.count > 0 && s.count <= s.item.max_stack()),
                "{name}"
            );
        }
    }
}

#[cfg(test)]
mod pool_modifier_tests {
    use super::*;
    #[test]
    fn buried_treasure_pool_modifier_makes_water_breathing_potions() {
        let potion = crate::potion::Potion::from_id("water_breathing").unwrap();
        let chest = table(42, "buried_treasure");
        assert!(chest.slots.iter().flatten().any(|s| s.item == crate::item::Item::potion(potion)));
    }
    /// A pack may name an enchantment the game doesn't have.
    #[test]
    fn an_unknown_enchantment_is_never_rolled() {
        for id in ["mypack:foo", "minecraft:sharpnes"] {
            for options in [serde_json::json!([id]), serde_json::json!(id)] {
                // `EnchantmentHelper.enchantItem` swaps the book before it knows
                // what was drawn; `enchant_randomly` returns the stack as it was.
                for (name, by_cost) in [("book", "enchanted_book"), ("diamond_sword", "diamond_sword")] {
                    let plain = |name| Stack::new(crate::item::Item::from_name(name).unwrap(), 1);
                    let mut stack = plain(name);
                    let ids = crate::loot_data::Ids::parse(&options).unwrap();
                    let mut random = LootRandom::new(1);
                    let mut ctx = crate::loot_data::Ctx::new(&crate::loot_data::NoEnv, &mut random);
                    enchant_random(&mut stack, name, false, Some(&ids), &mut ctx);
                    assert_eq!(stack, plain(name), "{options} on {name}");
                    enchant_with_cost(&mut stack, name, 30, Some(&ids), &mut ctx);
                    assert_eq!(stack, plain(by_cost), "{options} on {name}");
                }
            }
        }
        let known = serde_json::json!(["mypack:foo", "minecraft:sharpness"]);
        let mut book = Stack::new(crate::item::Item::BOOK, 1);
        let ids = crate::loot_data::Ids::parse(&known).unwrap();
        let mut random = LootRandom::new(1);
        let mut ctx = crate::loot_data::Ctx::new(&crate::loot_data::NoEnv, &mut random);
        enchant_random(&mut book, "book", true, Some(&ids), &mut ctx);
        assert!(book.enchants.level(crate::enchant::Enchantment::Sharpness) > 0);
    }
    #[test]
    fn direct_enchantment_options_tags_and_all_registered_holders() {
        let options = |id: &str| {
            let ids = crate::loot_data::Ids::parse(&serde_json::json!(id)).unwrap();
            enchantments::options(Some(&ids), None).into_iter().map(String::from).collect::<Vec<_>>()
        };
        assert_eq!(options("minecraft:soul_speed"), ["soul_speed"]);
        assert_eq!(options("#minecraft:smelts_loot"), ["fire_aspect"]);
        assert_eq!(options("#exclusive_set/mining"), ["fortune", "silk_touch"]);
        assert_eq!(options("#curse"), ["binding_curse", "vanishing_curse"]);
        assert_eq!(options("#treasure"), options("#double_trade_price"));
        assert_eq!(options("#non_treasure"), options("#in_enchanting_table"));
        assert_eq!(options("#on_random_loot"), *facts()["enchantment_order"].as_array().unwrap());
        assert!(options("#demo:missing").is_empty());
        let all = enchantments::options(None, None);
        assert_eq!(all.len(), crate::enchant::Enchantment::COUNT);
        assert!(all.is_sorted() && all.contains(&"soul_speed"));
        assert!(all.iter().all(|id| facts()["enchantments"].get(id).is_some()));
        let mut book = Stack::new(crate::item::Item::BOOK, 1);
        apply_enchantment(&mut book, "unknown_enchantment", 1);
        assert_eq!(book.item, crate::item::Item::BOOK);
        // v1.0 Track 5: Soul Speed is registered, so `bastion_other`'s
        // books and boots carry it.
        apply_enchantment(&mut book, "soul_speed", 2);
        assert_eq!(book.item, crate::item::Item::ENCHANTED_BOOK);
        assert_eq!(book.enchants.level(crate::enchant::Enchantment::SoulSpeed), 2);
    }
}

#[cfg(test)]
mod rolled_chest_tests {
    use super::*;
    use crate::item::Item;
    use crate::world::World;
    use crate::world::maps::MapData;
    use crate::world::terrain::{Dimension, Generator};
    use glam::IVec3;
    use std::sync::Arc;

    /// A pack install is process-wide. Keep it out of other unit tests.
    fn isolated_pack_test() -> bool {
        let test = std::thread::current();
        let name = test.name().unwrap();
        if std::env::var("VC_TEST_PACK_CHILD").as_deref() == Ok(name) {
            return true;
        }
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .env("VC_TEST_PACK_CHILD", name)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&child.stdout);
        assert!(
            child.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{}",
            String::from_utf8_lossy(&child.stderr)
        );
        false
    }

    fn install(files: &[(&str, &str)]) {
        use crate::datapack::{DataPacks, LoadedPack};
        let files = files.iter().map(|&(path, data)| (path.to_owned(), data.as_bytes().to_vec()));
        active::install(Arc::new(DataPacks::from_packs(vec![LoadedPack::from_files("test", files)])));
    }

    #[test]
    fn worker_draws_maps_despite_unrelated_container_overrides() {
        use crate::world::{GeneratedChunk, block::Block, chunk::ChunkData, fortress::Feature};
        if !isolated_pack_test() {
            return;
        }
        let g = Generator::new(12345);
        let at = IVec3::new(1944, 35, -241);
        let roll = |name| RolledChest::for_worker(&g, name, 7, at);
        assert!(RolledChest::for_worker(&g, "simple_dungeon", 0, at).is_none());
        install(&[
            ("minecraft/loot_table/chests/simple_dungeon.json", "{}"),
            ("minecraft/loot_table/barrels/abandoned_camp_barrel.json", "{}"),
            ("minecraft/loot_table/dispensers/trial_chambers/water.json", "invalid"),
        ]);
        let features = [
            (at + IVec3::X, Feature::DungeonChest(7)),
            (at + IVec3::X, Feature::StructureLoot(8, "shipwreck_treasure")),
            (at, Feature::StructureLoot(7, "shipwreck_map")),
        ];
        let mut rolled = GeneratedChunk::roll_chests(&g, &ChunkData::Uniform(Block::CHEST), &features);
        assert_eq!(rolled.len(), 1, "a later feature cannot fill the deferred dungeon chest");
        let (p, ship) = rolled.pop().unwrap();
        assert_eq!(p, at);
        assert!(!ship.maps.is_empty(), "the worker drew the shipwreck map");
        assert!(roll("barrels/abandoned_camp_barrel").is_none());
        assert!(roll("dispensers/trial_chambers/water").is_none());
        assert!(roll("abandoned_camp_common_chest").is_some());
        assert!(roll("abandoned_camp_secret_chest").is_some());
        let ruin = roll("underwater_ruin_small").unwrap();
        install(&[("demo/loot_table/chests/shipwreck_map.json", "{}")]);
        assert!(ship.is_current(), "a different namespace leaves the drawn map alone");
        assert!(ruin.is_current(), "the ruin's enchantment choices are unchanged");
        assert!(roll("simple_dungeon").is_some(), "the old override is gone");
    }

    #[test]
    fn worker_defers_builtin_parents_and_rechecks_them_when_the_level_installs_the_chunk() {
        use crate::world::block::Block;
        use crate::world::chunk::{ChunkData, chunk_of, local_of};
        use crate::world::fortress::Feature;
        use crate::world::{GeneratedChunk, InstallLight};
        if !isolated_pack_test() {
            return;
        }

        const PARENT: &str = "trial_chambers/reward";
        let g = Arc::new(Generator::new(12345));
        let at = IVec3::new(1944, 35, -241);
        let roll = |name| RolledChest::for_worker(&g, name, 7, at);
        let before = roll(PARENT).unwrap();
        install(&[(
            "minecraft/loot_table/chests/trial_chambers/reward_common.json",
            r#"{"pools":[{"rolls":1,"condition":{"type":"all_of","terms":[
                {"type":"time_check","clock":"minecraft:overworld","value":30111},
                {"type":"weather_check","thundering":true},
                {"type":"location_check","predicate":{"biomes":"minecraft:desert"}}
            ]},"entries":[{"type":"item","name":"minecraft:stick"}]}]}"#,
        )]);
        assert!(!before.is_current());
        assert!(roll(PARENT).is_none());
        assert!(roll("trial_chambers/reward_ominous").is_some());

        // The reload landed between generation and installation. The stale
        // parent must be rolled anew using this level's context.
        let mut w = World::new_headless(g.clone(), Default::default(), 1);
        w.loot_day_time = Some(30111);
        w.thunder_level = 1.0;
        w.biome_edits.set_block(at, "desert");
        let mut data = ChunkData::Uniform(Block::AIR);
        let l = local_of(at);
        data.set(l.x as usize, l.y as usize, l.z as usize, Block::CHEST);
        let chunk = GeneratedChunk {
            data: Arc::new(data),
            features: vec![(at, Feature::StructureLoot(7, PARENT))],
            rolled: vec![(at, before)],
            fluid_ticks: Vec::new(),
            bubble_seeds: Vec::new(),
            block_ticks: Vec::new(),
        };
        w.insert_generated(chunk_of(at), chunk, None, InstallLight::Now);
        let expected = w.structure_loot(PARENT, Some(7), at);
        assert!(expected.slots.iter().flatten().any(|s| s.item == Item::STICK));
        assert_eq!(w.chest(at), Some(&expected));
        assert!(w.loot_sequences.sequences.is_empty());

        install(&[
            ("minecraft/loot_table/chests/trial_chambers/reward_unique.json", "invalid"),
            ("minecraft/loot_table/equipment/trial_chamber.json", "{}"),
        ]);
        assert!(roll(PARENT).is_none(), "a broken child still shadows the built-in");
        assert!(roll("equipment/trial_chamber_melee").is_none());
    }

    #[test]
    fn worker_rolls_with_the_current_enchantment_tags_even_without_pack_tables() {
        if !isolated_pack_test() {
            return;
        }
        let g = Generator::new(12345);
        let at = IVec3::new(1944, 35, -241);
        let ruin = RolledChest::for_worker(&g, "underwater_ruin_small", 7, at).unwrap();
        install(&[("minecraft/tags/enchantment/on_random_loot.json", r#"{"replace":true,"values":["mending"]}"#)]);
        assert!(!ruin.is_current(), "a new enchantment tag invalidates the ruin roll");
        let book = (1..200)
            .map(|seed| RolledChest::for_worker(&g, "simple_dungeon", seed, at).unwrap())
            .find(|r| r.chest.slots.iter().flatten().any(|s| s.item == Item::ENCHANTED_BOOK))
            .unwrap();
        assert!(book.chest.slots.iter().flatten().any(|s| s.enchants.level(crate::enchant::Enchantment::Mending) > 0));
        active::reset();
        assert!(!book.is_current());
        assert!(ruin.is_current(), "the built-in tags are back");
    }

    /// v0.15 integration review: a decorated pot's one slot keeps the whole
    /// rolled stack, as `LootTable.fill` into a one-slot container does.
    #[test]
    fn a_pot_keeps_its_whole_rolled_stack() {
        let name = "pots/trial_chambers/corridor";
        let mut multi = 0;
        for seed in 0..200u64 {
            let rolled = roll_items(name, &mut LootRandom::new(seed), |_| None);
            let [only] = rolled.as_slice() else { continue };
            multi += usize::from(only.count > 1);
            assert_eq!(single_slot(seed, name), Some(*only), "seed {seed}");
        }
        assert!(multi > 0, "some rolls give more than one item");
    }

    /// A shipwreck map chest rolled on a worker and numbered by the world
    /// equals the same chest rolled on the main thread, map numbers and the
    /// drawn map included.
    #[test]
    fn worker_rolled_chests_match_main_thread_rolls() {
        let g = Arc::new(Generator::new(12345));
        // A shipwreck chest on the benchmark route that stalled the main thread.
        let origin = IVec3::new(1944, 35, -241);
        let rolled = RolledChest::roll(&g, "shipwreck_map", 7, origin);
        assert!(!rolled.maps.is_empty(), "the shipwreck map chest holds an explorer map");
        let mut worker = World::new_headless(g.clone(), Default::default(), 1);
        let mut main = World::new_headless(g, Default::default(), 1);
        for w in [&mut worker, &mut main] {
            w.maps.create(MapData::fresh(0, 0, 0, Dimension::Overworld, true, false), Item::FILLED_MAP);
        }
        let chest = worker.number_maps(rolled);
        assert!(chest.slots.iter().flatten().any(|s| s.map_id == Some(1)));
        assert_eq!(chest, main.structure_loot("shipwreck_map", Some(7), origin));
        assert_eq!(worker.maps.serialize(), main.maps.serialize());
    }

    /// A table rolled for `/loot` has the camp maps its chests have.
    #[test]
    fn rolled_stacks_keep_where_a_camp_map_leads() {
        let mut world = World::new_headless(Arc::new(Generator::new(12345)), Default::default(), 1);
        let origin = IVec3::new(0, 70, 0);
        let map = (0..200)
            .flat_map(|_| world.loot_stacks("abandoned_camp_common_chest", origin))
            .find(|s| s.item == crate::world::camp_maps::CAMP_MAP)
            .expect("a camp map");
        let data = &world.maps.maps[&map.map_id.expect("numbered")];
        assert!(data.decorations.iter().any(|d| d.kind == crate::world::camp_maps::DECORATION));
        assert!(map.item_name.is_some());
    }

    /// R7c (GEN-06): an abandoned camp map rolled on a worker whose camp an
    /// earlier map already points at searches again when it is numbered
    /// (`skip_existing_chunks`), as the main thread's roll does, or is
    /// dropped, and keeps its `item_name`.
    #[test]
    fn worker_rolled_camp_maps_skip_camps_earlier_maps_found() {
        use crate::world::camp_maps::CAMP_MAP;
        let g = Arc::new(Generator::new(12345));
        let name = "abandoned_camp_common_chest";
        let origin = IVec3::new(0, 70, 0);
        let seed = (0..400)
            .find(|&s| {
                let biome = Some(g.biome_at(origin).name());
                table_with_random_at(name, &mut LootRandom::new(s), biome, |s| Some(Stack { map_id: Some(1), ..s }))
                    .slots
                    .iter()
                    .flatten()
                    .any(|s| s.item == CAMP_MAP)
            })
            .expect("a camp chest with a camp map");
        let mut worker = World::new_headless(g.clone(), Default::default(), 1);
        // The same chest rolled twice: the second camp map can't point at
        // the camp the first one does.
        let mut camps = Vec::new();
        for _ in 0..2 {
            let chest = worker.number_maps(RolledChest::roll(&g, name, seed, origin));
            for s in chest.slots.iter().flatten().filter(|s| s.item == CAMP_MAP) {
                assert!(s.item_name.is_some() && s.name.as_str().is_none(), "Java's item_name");
                let data = &worker.maps.maps[&s.map_id.expect("numbered")];
                let d = data.decorations.iter().find(|d| d.kind == crate::world::camp_maps::DECORATION).expect("camp");
                camps.push(((d.x as i32).div_euclid(16), (d.z as i32).div_euclid(16)));
            }
        }
        assert!(!camps.is_empty());
        let mut unique = camps.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), camps.len(), "every camp map points at its own camp: {camps:?}");
    }
}
