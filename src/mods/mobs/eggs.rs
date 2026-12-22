//! Custom mobs' spawn eggs. The item table is another module's: it asks
//! [`wanted`] which eggs to make, registers an item for each and tells
//! [`connect`] which item it became. From then on the game's own spawn egg
//! code (a player's use, a dispenser, a baby from an egg) knows the item,
//! through `content::spawn_egg`.

use super::{Definition, all, any, find};
use crate::content::spawn_egg;
use crate::item::Item;

/// An egg to register: everything the item table needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EggItem {
    /// The mob it makes, and its mod's.
    pub mob: &'static Definition,
    /// `mod_id:<mob>_spawn_egg`.
    pub id: String,
    /// "Ember Wolf Spawn Egg".
    pub name: String,
    /// The creative tab, one of `definition::TABS`.
    pub tab: &'static str,
    /// Shell and spots: the file's, else the base mob's egg's.
    pub colors: [[u8; 3]; 2],
    pub max_stack: u8,
}

/// The eggs of every registered custom mob that has one, in the order the
/// mobs were registered.
pub fn wanted() -> Vec<EggItem> {
    all()
        .into_iter()
        .filter_map(|mob| {
            let egg = mob.egg.as_ref()?;
            let base = spawn_egg::egg(mob.base).and_then(spawn_egg::egg_of);
            // The illusioner is the one base with no egg in Java.
            let own = base.map_or([[0x13, 0x5b, 0x97], [0x95, 0x9b, 0x9b]], |e| [e.base, e.spots]);
            Some(EggItem {
                mob,
                id: format!("{}_spawn_egg", mob.id),
                name: format!("{} Spawn Egg", mob.name),
                tab: egg.tab,
                colors: egg.colors.unwrap_or(own),
                max_stack: spawn_egg::MAX_STACK,
            })
        })
        .collect()
}

/// Tells the game that `item` is the egg of the custom mob `mob_id`. False
/// when there is no such mob, it has no egg, it has an item already, or the
/// item is another egg.
pub fn connect(mob_id: &str, item: Item) -> bool {
    let Some(mob) = find(mob_id).filter(|m| m.egg.is_some()) else { return false };
    if spawn_egg::is_spawn_egg(item) {
        return false;
    }
    mob.links.egg.set(item).is_ok()
}

/// The custom mob whose egg `item` is.
pub fn of(item: Item) -> Option<&'static Definition> {
    if !any() {
        return None;
    }
    super::read(|all| all.iter().find(|d| d.links.egg.get() == Some(&item)).copied())
}

/// The item [`connect`] gave a custom mob's egg.
pub fn item(mob: &Definition) -> Option<Item> {
    mob.links.egg.get().copied()
}
