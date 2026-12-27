//! Java 26.4.1 enchantment holder sets for both loot functions. Preserve
//! nested tags in the vanilla layer so replacing a child changes its parents.
use std::collections::BTreeMap;
use std::sync::LazyLock;

use super::{Ids, Registries, short_id};
use crate::commands::entity_nbt::enchantment_id;
use crate::enchant::{Enchantment, ExclusiveSet, NON_TREASURE, ON_RANDOM_LOOT, TOOLTIP_ORDER};

// RegistryDataLoader registers the built-in files in resource path order.
// MappedRegistry.listElements visits that order when options is absent.
static BY_ID: LazyLock<BTreeMap<String, Enchantment>> =
    LazyLock::new(|| Enchantment::ALL.into_iter().map(|e| (enchantment_id(e), e)).collect());

pub(crate) fn by_id(id: &str) -> Option<Enchantment> {
    BY_ID.get(short_id(id)).copied()
}

pub(crate) fn parse(modifier: &serde_json::Value) -> Result<Option<Ids>, String> {
    let Some(v) = modifier.get("options") else { return Ok(None) };
    // HolderSetCodec accepts a single tag, a single id or a list of ids.
    // A tag inside a direct list is not an enchantment id.
    if v.as_array().is_some_and(|a| a.iter().any(|id| id.as_str().is_some_and(|s| s.starts_with('#')))) {
        return Err("Expected enchantment ids in options list".into());
    }
    Ids::parse(v).map(Some)
}

/// The order and references in data/minecraft/tags/enchantment, 26.4.1.
pub(crate) fn builtin_tags(mut add: impl FnMut(&str, Vec<String>)) {
    let ids = |es: &[Enchantment]| es.iter().copied().map(enchantment_id).collect::<Vec<_>>();
    add("non_treasure", ids(&NON_TREASURE));
    add("tooltip_order", ids(&TOOLTIP_ORDER));
    for set in ExclusiveSet::ALL {
        add(set.tag(), ids(set.members()));
    }
    for name in ["in_enchanting_table", "on_mob_spawn_equipment", "on_traded_equipment"] {
        add(name, vec!["#non_treasure".into()]);
    }
    for name in ["on_random_loot", "tradeable"] {
        let mut entries = vec!["#non_treasure".into()];
        entries.extend(ids(&ON_RANDOM_LOOT[NON_TREASURE.len()..]));
        add(name, entries);
    }
    use Enchantment::*;
    add("curse", ids(&[BindingCurse, VanishingCurse]));
    add("treasure", ids(&[BindingCurse, VanishingCurse, SwiftSneak, SoulSpeed, FrostWalker, Mending, WindBurst]));
    add("double_trade_price", vec!["#treasure".into()]);
    add("smelts_loot", ids(&[FireAspect]));
    for name in [
        "prevents_bee_spawns_when_mining",
        "prevents_decorated_pot_shattering",
        "prevents_ice_melting",
        "prevents_infested_spawns",
    ] {
        add(name, ids(&[SilkTouch]));
    }
}

/// A registry made directly from sources has no pack stack. In a pack
/// snapshot a missing tag must stay missing, even if vanilla defined it.
pub(crate) fn tag<'a>(registries: Option<&'a Registries>, name: &str) -> Option<&'a [String]> {
    match registries.and_then(|r| r.enchantment_tags.as_ref()) {
        Some(tags) => tags.get(short_id(name)).map(Vec::as_slice),
        None => crate::datapack::active::builtin_tag("enchantment", name),
    }
}

/// Further picks consult each enchantment's exclusive set. These are
/// themselves named tags and must resolve in the same snapshot as options.
pub(crate) fn compatible(registries: Option<&Registries>, a: Enchantment, b: Enchantment) -> bool {
    let Some(tags) = registries.and_then(|r| r.enchantment_tags.as_ref()) else { return a.compatible(b) };
    let excludes = |x: Enchantment, y| {
        x.def()
            .exclusive_set
            .and_then(|set| tags.get(set.tag()))
            .is_some_and(|ids| ids.iter().any(|id| by_id(id) == Some(y)))
    };
    a != b && !excludes(a, b) && !excludes(b, a)
}

pub(crate) fn options<'a>(options: Option<&'a Ids>, registries: Option<&'a Registries>) -> Vec<&'a str> {
    let ids = match options {
        None => return BY_ID.keys().map(String::as_str).collect(),
        Some(Ids::List(ids)) => ids.as_slice(),
        Some(Ids::Tag(name)) => tag(registries, name).unwrap_or_default(),
    };
    // Keep custom holders in the tag, but only draw effects the game can
    // apply. The loot facts and saved enchantments only cover these ids.
    ids.iter().filter(|s| by_id(s).is_some()).map(|s| short_id(s)).collect()
}
