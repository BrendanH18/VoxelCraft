//! Custom mobs in natural spawning. A definition's `spawn` is one more entry
//! in the lists Java keeps for each biome and category, so the caps, the pack
//! walk, the distance from players and the herds of new chunks are Java's
//! own (`monster_spawns`, `spawning`). A structure's own list (a fortress's,
//! an outpost's) replaces the biome's, these entries included, as in Java.
//!
//! What differs is the spot. Java ties each species to its own ground and
//! places (wolves on grass and snow, slimes in slime chunks), which a file
//! that names its biomes replaces. A custom mob needs what its base's
//! category needs: a floor that takes spawns, room, no danger, and light.

use super::super::monster_spawns::{self, MonsterSpawn, SpawnRules};
use super::super::{Entities, MobKind, MobWorld, Rng, category::MobCategory, spawn_rules};
use crate::mods::mobs::{self, Definition, spawning};
use crate::world::terrain::Dimension;
use glam::IVec3;

/// What a pack is made of: an entry of Java's lists or a custom mob's.
#[derive(Clone, Copy, PartialEq)]
pub(in crate::entity) enum Entry {
    Java(&'static MonsterSpawn),
    Custom(&'static Definition),
}

impl Entry {
    pub fn kind(self) -> Option<MobKind> {
        match self {
            Entry::Java(e) => e.mob.kind(),
            Entry::Custom(d) => Some(d.base),
        }
    }

    pub fn custom(self) -> Option<&'static Definition> {
        match self {
            Entry::Java(_) => None,
            Entry::Custom(d) => Some(d),
        }
    }

    /// The least and most members of a pack.
    pub fn group(self) -> (u32, u32) {
        match self {
            Entry::Java(e) => (e.min, e.max),
            Entry::Custom(d) => d.spawn.as_ref().map_or((1, 1), |s| (s.min, s.max)),
        }
    }

    /// Whether the lists of a cell still hold it.
    pub fn is_in(self, java: &'static [MonsterSpawn], own: Option<&spawning::List>) -> bool {
        match self {
            Entry::Java(e) => java.contains(e),
            Entry::Custom(d) => own.is_some_and(|l| l.iter().any(|o| std::ptr::eq(*o, d))),
        }
    }
}

/// The custom mobs of a biome's list, or `None` when there are none, which
/// is all this asks while no custom mob is registered.
pub(in crate::entity) fn list(category: MobCategory, biome: impl FnOnce() -> &'static str) -> Option<spawning::List> {
    if !mobs::any() {
        return None;
    }
    Some(spawning::list(category, biome())).filter(|l| !l.is_empty())
}

/// [`list`] at `cell`: nothing where a structure's list stands in for the
/// biome's.
pub(in crate::entity) fn list_at<W: MobWorld + ?Sized>(
    world: &W,
    category: MobCategory,
    dimension: Dimension,
    cell: IVec3,
    structures: &[std::sync::Arc<crate::world::temples::Built>],
) -> Option<spawning::List> {
    if !mobs::any() || super::super::spawning::structure_list(world, category, dimension, cell, structures).is_some() {
        return None;
    }
    list(category, || world.biome_id(cell))
}

/// `WeightedList.getRandom` over Java's entries and the custom ones
/// together. With no custom ones it is Java's roll.
pub(in crate::entity) fn pick(
    java: &'static [MonsterSpawn],
    own: Option<&spawning::List>,
    rng: &mut Rng,
) -> Option<Entry> {
    if own.is_none() {
        return monster_spawns::pick(java, rng).map(Entry::Java);
    }
    pick_with(java, own, |bound| rng.next_int(bound))
}

/// World generation has a separate random stream for choosing the herd.
pub(in crate::entity) fn pick_with(
    java: &'static [MonsterSpawn],
    own: Option<&spawning::List>,
    draw: impl FnOnce(u32) -> u32,
) -> Option<Entry> {
    let ours = own.map_or(0, |list| spawning::total(list));
    let theirs: u32 = java.iter().map(|e| e.weight).sum();
    if ours + theirs == 0 {
        return None;
    }
    let mut roll = draw(ours + theirs);
    if roll >= theirs {
        return spawning::at(own?, roll - theirs).map(Entry::Custom);
    }
    java.iter()
        .find(|e| {
            let hit = roll < e.weight;
            roll = roll.wrapping_sub(e.weight);
            hit
        })
        .map(Entry::Java)
}

/// Whether the custom mob `def` may spawn at `cell`.
pub(in crate::entity) fn spot_ok<W: MobWorld + ?Sized>(
    world: &W,
    def: &Definition,
    cell: IVec3,
    rules: SpawnRules,
    rng: &mut Rng,
) -> bool {
    let kind = def.base;
    // Swimmers, striders, bats and ghasts spawn in places only they fit.
    if kind.is_aquatic() && kind != MobKind::Turtle
        || matches!(kind, MobKind::Nautilus | MobKind::Strider | MobKind::Bat | MobKind::Ghast)
    {
        return spawn_rules::spot_ok(world, kind, cell, rules, rng);
    }
    if !world.loaded(cell) {
        return false;
    }
    let light = |rng: &mut Rng| match (kind.category(), rules.dimension) {
        // `Monster.isDarkEnoughToSpawn` by the dimension's numbers.
        (MobCategory::Monster, dimension) => {
            monster_spawns::dark_enough(world, cell, dimension, rules.light.monster_darken, rng)
        }
        // `Animal.isBrightEnoughToSpawn`. The Nether and the End have no
        // daylight, and Java spawns no animal there that asks for it.
        (_, Dimension::Overworld | Dimension::Custom(_)) => {
            world.sky_light_level(cell).is_some_and(|sky| sky.max(world.block_light(cell)) > 8)
        }
        _ => true,
    };
    spawn_rules::ground_ok(world, kind, cell) && light(rng)
}

impl Entities {
    /// Makes the first mob of `def`'s base spawned since there were `before`
    /// mobs the custom mob; the riders that may have come with it stay.
    pub(in crate::entity) fn dress_natural(&mut self, before: usize, def: &'static Definition) {
        if let Some(m) = self.mobs.iter_mut().skip(before).find(|m| m.kind == def.base) {
            m.custom = Some(Box::new(mobs::Custom::new(def)));
            m.health = m.max_health();
        }
    }
}
