//! Which custom mobs spawn by themselves where. Java keeps a weighted list
//! for each biome and category; a custom mob's `spawn` joins the lists of the
//! biomes it names, in its base's category. The lists VoxelCraft has from
//! Java stay as they are, and with no custom mob registered nothing here runs
//! (`entity::monster_spawns` asks [`super::any`] first).

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::{BiomeRef, Definition};
use crate::entity::category::MobCategory;

/// The custom mobs of one biome and category.
pub type List = Rc<[&'static Definition]>;

/// The lists worked out so far, for one registry size and one install of
/// data packs (whose tags decide a `#tag`). A pack walk asks for the same few
/// biomes hundreds of times a tick, and testing up to 256 definitions'
/// tags each time would cost more than the walk.
#[derive(Default)]
struct Cache {
    version: (usize, u64),
    lists: HashMap<(MobCategory, &'static str), List>,
}

thread_local! {
    static CACHE: RefCell<Cache> = RefCell::default();
}

/// Whether `def` spawns in `biome` (an id without its namespace).
fn spawns_in(def: &Definition, biome: &str) -> bool {
    def.spawn.as_ref().is_some_and(|s| {
        s.biomes.iter().any(|b| match b {
            BiomeRef::Biome(id) => *id == biome,
            BiomeRef::Tag(tag) => crate::commands::tags::tagged("worldgen/biome", tag, biome),
        })
    })
}

/// The custom mobs of `category` that spawn in `biome` by themselves.
pub fn list(category: MobCategory, biome: &'static str) -> List {
    let version = (super::count(), crate::datapack::active::versioned().0);
    CACHE.with_borrow_mut(|c| {
        if c.version != version {
            *c = Cache { version, ..Cache::default() };
        }
        c.lists
            .entry((category, biome))
            .or_insert_with(|| {
                let mut here = super::all();
                here.retain(|d| d.base.category() == category && spawns_in(d, biome));
                here.into()
            })
            .clone()
    })
}

/// The weights of a list together.
pub fn total(list: &[&'static Definition]) -> u32 {
    list.iter().filter_map(|d| d.spawn.as_ref()).map(|s| s.weight).sum()
}

/// `WeightedList.getRandom` with the roll already made: the entry `roll`
/// (under [`total`]) falls on.
pub fn at(list: &[&'static Definition], mut roll: u32) -> Option<&'static Definition> {
    list.iter().copied().find(|d| {
        let weight = d.spawn.as_ref().map_or(0, |s| s.weight);
        let hit = roll < weight;
        roll = roll.wrapping_sub(weight);
        hit
    })
}
