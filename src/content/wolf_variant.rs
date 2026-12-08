//! v1.5 Track 1: Java 26.3's wolf coats (`WolfVariant`, `WolfVariants` and
//! `data/minecraft/wolf_variant/*.json`).
//!
//! A wolf picks its coat in `Wolf.finalizeSpawn`, which natural spawns,
//! spawn eggs and `/summon` all run: `VariantUtils.selectVariantToSpawn`
//! takes the highest priority variant whose `spawn_conditions` pass at the
//! wolf's position (`PriorityProvider.pick`). Eight variants have one
//! priority-1 `minecraft:biome` condition each, and no biome is in two of
//! them; pale is the priority-0 fallback (`SpawnPrioritySelectors.fallback`).
//! The rest of a pack copies its first wolf's coat (`Wolf.WolfPackData`).
//! A pup takes either parent's at random (`Wolf.getBreedOffspring`'s
//! `random.nextBoolean()`). `Wolf.getTexture` draws the variant's `tame`
//! texture for a tame wolf, its `angry` one for an angry wild wolf and its
//! `wild` one otherwise, from `baby_assets` for a pup.
//!
//! The coat is `animals::State::variant`, by the index below. The indices
//! were the game's own coat numbers before this track (saved as `variant`
//! since v0.18), so older saves keep their coats; a save without one is
//! pale (`WolfVariants.DEFAULT`).

/// Java's nine wolf variants, by the game's saved index.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum WolfVariant {
    #[default]
    Pale = 0,
    Woods = 1,
    Snowy = 2,
    Ashen = 3,
    Black = 4,
    Chestnut = 5,
    Rusty = 6,
    Spotted = 7,
    Striped = 8,
}

impl WolfVariant {
    /// Every variant, by index.
    pub const ALL: [WolfVariant; 9] = [
        WolfVariant::Pale,
        WolfVariant::Woods,
        WolfVariant::Snowy,
        WolfVariant::Ashen,
        WolfVariant::Black,
        WolfVariant::Chestnut,
        WolfVariant::Rusty,
        WolfVariant::Spotted,
        WolfVariant::Striped,
    ];

    /// The registry name, without `minecraft:`.
    pub fn name(self) -> &'static str {
        match self {
            WolfVariant::Pale => "pale",
            WolfVariant::Woods => "woods",
            WolfVariant::Snowy => "snowy",
            WolfVariant::Ashen => "ashen",
            WolfVariant::Black => "black",
            WolfVariant::Chestnut => "chestnut",
            WolfVariant::Rusty => "rusty",
            WolfVariant::Spotted => "spotted",
            WolfVariant::Striped => "striped",
        }
    }

    /// The variant a registry name (with or without `minecraft:`) names.
    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        Self::ALL.into_iter().find(|v| v.name() == name)
    }

    /// The variant stored as `index` (pale for anything else).
    pub fn from_index(index: u8) -> Self {
        Self::ALL.get(usize::from(index)).copied().unwrap_or_default()
    }

    /// The `assets` texture name (`wolf_variant/<name>.json`'s `wild`; pale
    /// is plain `wolf`): `entity/wolf/<this>`, then `_tame` or `_angry`, then
    /// `_baby` for `baby_assets`.
    pub fn texture_stem(self) -> &'static str {
        match self {
            WolfVariant::Pale => "wolf",
            WolfVariant::Woods => "wolf_woods",
            WolfVariant::Snowy => "wolf_snowy",
            WolfVariant::Ashen => "wolf_ashen",
            WolfVariant::Black => "wolf_black",
            WolfVariant::Chestnut => "wolf_chestnut",
            WolfVariant::Rusty => "wolf_rusty",
            WolfVariant::Spotted => "wolf_spotted",
            WolfVariant::Striped => "wolf_striped",
        }
    }

    /// The variant's one `minecraft:biome` spawn condition: a biome id or a
    /// `#` tag (pale has none, only its priority-0 fallback).
    pub fn spawn_biomes(self) -> Option<&'static str> {
        match self {
            WolfVariant::Pale => None,
            WolfVariant::Woods => Some("forest"),
            WolfVariant::Snowy => Some("grove"),
            WolfVariant::Ashen => Some("snowy_taiga"),
            WolfVariant::Black => Some("old_growth_pine_taiga"),
            WolfVariant::Chestnut => Some("old_growth_spruce_taiga"),
            WolfVariant::Rusty => Some("#is_jungle"),
            WolfVariant::Spotted => Some("#is_savanna"),
            WolfVariant::Striped => Some("#is_badlands"),
        }
    }
}

/// `#minecraft:is_jungle`, `#minecraft:is_savanna` and `#minecraft:is_badlands`.
pub const IS_JUNGLE: [&str; 3] = ["bamboo_jungle", "jungle", "sparse_jungle"];
pub const IS_SAVANNA: [&str; 3] = ["savanna", "savanna_plateau", "windswept_savanna"];
pub const IS_BADLANDS: [&str; 3] = ["badlands", "eroded_badlands", "wooded_badlands"];

/// Whether a biome id is in a variant's spawn condition.
fn in_condition(condition: &str, biome: &str) -> bool {
    match condition {
        "#is_jungle" => crate::datapack::game_tags::biome_named(crate::datapack::game_tags::BiomeTag::IsJungle, biome)
            .unwrap_or(IS_JUNGLE.contains(&biome)),
        "#is_savanna" => {
            crate::datapack::game_tags::biome_named(crate::datapack::game_tags::BiomeTag::IsSavanna, biome)
                .unwrap_or(IS_SAVANNA.contains(&biome))
        }
        "#is_badlands" => {
            crate::datapack::game_tags::biome_named(crate::datapack::game_tags::BiomeTag::IsBadlands, biome)
                .unwrap_or(IS_BADLANDS.contains(&biome))
        }
        id => id == biome,
    }
}

/// `VariantUtils.selectVariantToSpawn` for a biome's Java id: the priority-1
/// variant whose biome check passes, else the pale fallback. (Each biome
/// passes at most one check, so `PriorityProvider.pick` never draws.)
pub fn for_biome(biome: &str) -> WolfVariant {
    let biome = biome.strip_prefix("minecraft:").unwrap_or(biome);
    WolfVariant::ALL.into_iter().find(|v| v.spawn_biomes().is_some_and(|c| in_condition(c, biome))).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_indices_and_biomes_round_trip() {
        for (i, v) in WolfVariant::ALL.into_iter().enumerate() {
            assert_eq!(v as usize, i);
            assert_eq!(WolfVariant::from_index(i as u8), v);
            assert_eq!(WolfVariant::from_name(v.name()), Some(v));
            assert_eq!(WolfVariant::from_name(&format!("minecraft:{}", v.name())), Some(v));
        }
        assert_eq!(WolfVariant::from_index(9), WolfVariant::Pale, "an unknown index is pale");
        assert_eq!(for_biome("minecraft:forest"), WolfVariant::Woods);
        assert_eq!(for_biome("bamboo_jungle"), WolfVariant::Rusty);
        assert_eq!(for_biome("windswept_savanna"), WolfVariant::Spotted);
        assert_eq!(for_biome("eroded_badlands"), WolfVariant::Striped);
        assert_eq!(for_biome("taiga"), WolfVariant::Pale);
        assert_eq!(for_biome("old_growth_birch_forest"), WolfVariant::Pale);
    }
}
