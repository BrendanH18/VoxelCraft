//! v1.0 gap track 6b: Java 26.3's advanced item tooltips (F3+H,
//! `Options.advancedItemTooltips`). `ItemStack.addDetailsToTooltip` ends a
//! tooltip with, when the flag is on: "Durability: left / max" for a damaged
//! stack (white), the item's registry id (dark grey) and
//! "N component(s)" (dark grey), N being the size of the stack's component
//! map: its item's default components
//! (`tests/fixtures/java/26.4/item_components.json`, from the data
//! generator's reports) plus each component the stack sets that the item
//! doesn't have by default.
//!
//! Java 26.3's lang file still has `item.minecraft.bundle.fullness`
//! ("%s/%s"), but no code uses it: a bundle's advanced tooltip shows no
//! fullness line, so this doesn't either.

use std::collections::HashMap;
use std::sync::OnceLock;

use serde_json::Value;

use crate::inventory::{Stack, own};
use crate::item::Item;

/// The colour of a line: Java's default white, or `ChatFormatting.DARK_GRAY`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colour {
    White,
    DarkGray,
}

impl Colour {
    /// sRGB, as the UI takes colours.
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Colour::White => [255, 255, 255],
            Colour::DarkGray => [0x55, 0x55, 0x55],
        }
    }
}

struct Tables {
    ids: HashMap<Item, &'static str>,
    defaults: HashMap<String, (usize, Vec<String>)>,
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| {
        let names = crate::java_registry::registry_names();
        let mut ids = HashMap::new();
        for (id, english) in names["items"].as_object().into_iter().flatten() {
            if let Some(item) = crate::java_registry::item(id, english.as_str().unwrap_or_default()) {
                ids.entry(item).or_insert(id.as_str());
            }
        }
        let fixture: Value = serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/item_components.min.json")))
            .unwrap_or_default();
        let defaults = fixture["items"]
            .as_object()
            .into_iter()
            .flatten()
            .filter_map(|(id, v)| {
                let count = v[0].as_u64()? as usize;
                let tracked = v[1].as_array()?.iter().filter_map(|c| c.as_str().map(str::to_string)).collect();
                Some((id.clone(), (count, tracked)))
            })
            .collect();
        Tables { ids, defaults }
    })
}

/// The Java registry id (without `minecraft:`) of a stack's item: the id
/// it resolves from, the potion families' shared ids, or its name with
/// underscores.
pub fn java_id(stack: &Stack) -> String {
    // v1.13 Track 1: what a missing mod's item stands for.
    if let Some(id) = stack.missing() {
        return id.to_string();
    }
    let item = stack.item;
    if let Some(id) = tables().ids.get(&item) {
        return (*id).to_string();
    }
    if item == Item::TIPPED_ARROW { "tipped_arrow".into() } else { item_java_id(item) }
}

/// [`java_id`] of an item alone, without what only a stack tells (a
/// tipped arrow reads as its arrow): the id the per-item tag tables of
/// `datapack::game_tags` are built by.
pub fn item_java_id(item: Item) -> String {
    if let Some(id) = tables().ids.get(&item) {
        return (*id).to_string();
    }
    if item.as_potion().is_some() {
        "potion".into()
    } else if item.as_splash_potion().is_some() {
        "splash_potion".into()
    } else if item == Item::LINGERING_POTION {
        "lingering_potion".into()
    } else if item == Item::CHARGED_CROSSBOW {
        // v1.14 Track 6: Java's crossbow with `charged_projectiles`, which
        // has a number of its own here.
        "crossbow".into()
    } else {
        item.name().replace(' ', "_")
    }
}

/// `components.size()`: the item's defaults, with what the stack adds to
/// them and without what it takes away. `None` for an item the fixture
/// doesn't list.
pub fn component_count(stack: &Stack) -> Option<usize> {
    let (count, tracked) = tables().defaults.get(&java_id(stack))?;
    // `DataComponents.COMMON_ITEM_COMPONENTS`' that a stack can set here.
    let common =
        ["max_stack_size", "lore", "attribute_modifiers", "rarity", "tooltip_display", "item_name", "item_model"];
    let has = |id: &str| {
        common.contains(&id)
            || tracked.iter().any(|t| t == id)
            || (id == "suspicious_stew_effects" && stack.item == Item::SUSPICIOUS_STEW)
            || (id == "block_state" && stack.hive.is_some())
            || own::kind(id).is_some_and(|k| own::default_json(stack, k).is_some())
            || crate::loot_data::component_preds::has_default_component(stack, id)
    };
    // The game's own data is in `custom_data` where commands see it, and is
    // Java's default `bees` of a beehive.
    let plain_data = stack.extra.is_none_or(|e| e.custom_data.is_none());
    let (mut added, mut gone) = (0, 0);
    for key in crate::loot_data::predicate::components(stack).keys() {
        let short = |k: &str| k.strip_prefix("minecraft:").unwrap_or(k).to_owned();
        match key.strip_prefix('!') {
            Some(id) => gone += usize::from(has(&short(id))),
            None if plain_data && key == "minecraft:custom_data" => {}
            None => added += usize::from(!has(&short(key))),
        }
    }
    Some((count + added).saturating_sub(gone))
}

/// The advanced lines Java adds at the end of a stack's tooltip.
pub fn lines(stack: &Stack) -> Vec<(String, Colour)> {
    let mut out = Vec::new();
    if let Some(max) = stack.durability().filter(|_| stack.damage > 0) {
        out.push((format!("Durability: {} / {max}", max.saturating_sub(stack.damage)), Colour::White));
    }
    let id = crate::loot_data::full_id(&java_id(stack));
    // v1.13 Track 8: whose item it is, for a mod's.
    let of = id.split_once(':').and_then(|(space, _)| crate::mods::packs::title_of(space));
    out.push((id, Colour::DarkGray));
    out.extend(of.map(|name| (name.to_owned(), Colour::DarkGray)));
    if let Some(n) = component_count(stack).filter(|&n| n > 0) {
        out.push((format!("{n} component(s)"), Colour::DarkGray));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::components::Payload;

    #[test]
    fn plain_and_patched_stacks_count_javas_components() {
        // Stone's 14 defaults (`minecraft/components/item/stone.json`; 26.4
        // gave every item `dispense_behavior`, so 26.3's 13 became 14).
        let stone = Stack::new(Item::from_block(crate::world::block::Block::STONE), 1);
        assert_eq!(
            lines(&stone),
            [("minecraft:stone".to_string(), Colour::DarkGray), ("14 component(s)".to_string(), Colour::DarkGray)]
        );
        // A diamond sword has `damage` by default, so wear doesn't add one,
        // but its durability line shows.
        let mut sword = Stack::new(Item::tool(crate::item::ToolKind::Sword, crate::item::Tier::Diamond), 1);
        let plain = component_count(&sword).unwrap();
        sword.damage = 61;
        assert_eq!(component_count(&sword), Some(plain));
        let max = sword.item.durability().unwrap();
        assert_eq!(lines(&sword)[0], (format!("Durability: {} / {max}", max - 61), Colour::White));
        // A custom name is a component no item has by default.
        let named = Stack { name: crate::inventory::StackName::new("Pick").unwrap(), ..stone };
        assert_eq!(component_count(&named), Some(15));
        // A bundle's contents replace its default (empty) contents.
        let bundle = Stack::new(crate::content::bundle::BUNDLE, 1);
        let filled = bundle.with_payload(Payload::Bundle(vec![stone]));
        assert_eq!(component_count(&filled), component_count(&bundle));
        assert!(lines(&filled).iter().all(|(l, _)| !l.contains('/')), "no fullness line");
    }

    #[test]
    fn every_resolved_item_has_its_java_id_and_count() {
        let mut checked = 0;
        for (item, id) in &tables().ids {
            assert_eq!(java_id(&Stack::new(*item, 1)), *id);
            assert!(component_count(&Stack::new(*item, 1)).is_some(), "{id}");
            checked += 1;
        }
        assert!(checked > 1600, "{checked}");
    }
}
