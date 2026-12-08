//! v1.7 Track 2: the tags blocks and mobs behave by, from the data packs.
//!
//! Java reads its block and entity type tags wherever a block or mob
//! decides something: the tool rules (`mineable/*`, `incorrect_for_*`),
//! which blocks burn forever (`infiniburn_*`), which mobs Smite hurts,
//! which mobs a frog eats. VoxelCraft answers these from compact built-in
//! tables. When a pack changes one of the tags, [`rebuild`] resolves it
//! once per install into a per-state or per-mob table, and the game's
//! check reads that table instead; tags the packs leave alone keep the
//! built-in answer, so the vanilla pack alone changes nothing.
//!
//! Each install that changes a tag leaks its tables (a few tens of KiB),
//! as the pack data itself does, so a lookup needs no lock but a read.

use std::sync::RwLock;
use std::sync::atomic::{AtomicBool, Ordering};

use super::active::Active;
use crate::entity::MobKind;
use crate::world::block::{Block, STATE_CAPACITY};

/// The entity type tags the game's own code reads, where a pack's change
/// takes effect (Java's `EntityTypeTags` uses).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum EntityTag {
    /// `Entity.causeFallDamage` / `LivingEntity.calculateFallDamage`.
    FallDamageImmune,
    /// The `smite` enchantment's damage effect.
    SensitiveToSmite,
    /// The `bane_of_arthropods` enchantment's damage and Slowness.
    SensitiveToBaneOfArthropods,
    /// The `impaling` enchantment's damage.
    SensitiveToImpaling,
    /// `LivingEntity.isInvertedHealAndHarm` (Instant Health harms).
    InvertedHealingAndHarm,
    /// `LivingEntity.canBeAffected`: Poison and Regeneration.
    IgnoresPoisonAndRegen,
    /// `WitherBoss`: mobs it never targets or is hurt by.
    WitherFriends,
    /// `Pufferfish`: mobs that don't make it puff up.
    NotScaryForPufferfish,
    /// `Mob.isSunBurnTick` callers: burning in daylight.
    BurnInDaylight,
    /// `Armadillo`: the undead that scare it.
    Undead,
    /// `entities/creeper`'s disc pool: killers of `#skeletons`.
    Skeletons,
    /// `Frog`: what its tongue takes.
    FrogFood,
    /// `PowderSnowBlock.canEntityWalkOnPowderSnow`.
    PowderSnowWalkableMobs,
}

impl EntityTag {
    pub const ALL: [EntityTag; 13] = [
        EntityTag::FallDamageImmune,
        EntityTag::SensitiveToSmite,
        EntityTag::SensitiveToBaneOfArthropods,
        EntityTag::SensitiveToImpaling,
        EntityTag::InvertedHealingAndHarm,
        EntityTag::IgnoresPoisonAndRegen,
        EntityTag::WitherFriends,
        EntityTag::NotScaryForPufferfish,
        EntityTag::BurnInDaylight,
        EntityTag::Undead,
        EntityTag::Skeletons,
        EntityTag::FrogFood,
        EntityTag::PowderSnowWalkableMobs,
    ];

    /// Java's tag name.
    pub fn name(self) -> &'static str {
        match self {
            EntityTag::FallDamageImmune => "fall_damage_immune",
            EntityTag::SensitiveToSmite => "sensitive_to_smite",
            EntityTag::SensitiveToBaneOfArthropods => "sensitive_to_bane_of_arthropods",
            EntityTag::SensitiveToImpaling => "sensitive_to_impaling",
            EntityTag::InvertedHealingAndHarm => "inverted_healing_and_harm",
            EntityTag::IgnoresPoisonAndRegen => "ignores_poison_and_regen",
            EntityTag::WitherFriends => "wither_friends",
            EntityTag::NotScaryForPufferfish => "not_scary_for_pufferfish",
            EntityTag::BurnInDaylight => "burn_in_daylight",
            EntityTag::Undead => "undead",
            EntityTag::Skeletons => "skeletons",
            EntityTag::FrogFood => "frog_food",
            EntityTag::PowderSnowWalkableMobs => "powder_snow_walkable_mobs",
        }
    }
}

/// The installed tables: for each changed entity tag a bit per mob kind,
/// and the `infiniburn_*` tags per block state when one changed.
#[derive(Default)]
struct Tables {
    entity: [Option<Box<[bool]>>; EntityTag::ALL.len()],
    /// Bit 0 overworld, 1 nether, 2 end.
    infiniburn: Option<Box<[u8]>>,
}

static ON: AtomicBool = AtomicBool::new(false);
static TABLES: RwLock<Option<&'static Tables>> = RwLock::new(None);

fn tables() -> Option<&'static Tables> {
    if !ON.load(Ordering::Acquire) {
        return None;
    }
    *TABLES.read().unwrap_or_else(|e| e.into_inner())
}

/// A pack's answer for whether `kind` is in `tag`, or `None` while the
/// packs leave the tag as built in (the caller's own table stands).
pub fn entity(tag: EntityTag, kind: MobKind) -> Option<bool> {
    let table = tables()?.entity[tag as usize].as_ref()?;
    Some(table.get(kind as usize).copied().unwrap_or(false))
}

/// A pack's answer for whether fire on `below` burns forever in
/// `dimension` (`DimensionType.infiniburn`), or `None` while the
/// `infiniburn_*` tags are as built in.
pub fn infiniburn(below: Block, dimension: crate::world::terrain::Dimension) -> Option<bool> {
    let table = tables()?.infiniburn.as_ref()?;
    let bit = match dimension {
        crate::world::terrain::Dimension::Overworld => 1,
        crate::world::terrain::Dimension::Nether => 2,
        crate::world::terrain::Dimension::End => 4,
    };
    Some(table.get(usize::from(below.0)).is_some_and(|b| b & bit != 0))
}

const INFINIBURN: [&str; 3] = ["infiniburn_overworld", "infiniburn_nether", "infiniburn_end"];

/// Builds the tables an install's tags need (called by every install;
/// `None` is the built-in data alone).
pub fn rebuild(active: Option<&Active>) {
    let changed = |kind: &str, tag: &str| active.is_some_and(|a| !a.tag_unchanged(kind, tag));
    // The tool rules.
    let tool_tags = crate::content::mining::TOOL_TAGS
        .iter()
        .copied()
        .chain(crate::content::mining::TIER_TAGS.iter().map(|(_, t)| *t));
    let tools = match active {
        Some(a) if tool_tags.clone().any(|t| changed("block", t)) => {
            Some(crate::content::mining::PackTools::build(|t| a.tag("block", t)))
        }
        _ => None,
    };
    crate::content::mining::install_pack_tools(tools);

    let mut out = Tables::default();
    let mut any = false;
    if let Some(a) = active {
        for tag in EntityTag::ALL {
            if !changed("entity_type", tag.name()) {
                continue;
            }
            let ids = a.tag("entity_type", tag.name()).unwrap_or(&[]);
            let mut bits = vec![false; MobKind::ALL.len().max(256)];
            for kind in MobKind::ALL {
                let id = crate::entity::draw_distance::java_name(kind);
                bits[kind as usize] = ids.contains(&id);
            }
            out.entity[tag as usize] = Some(bits.into_boxed_slice());
            any = true;
        }
        if INFINIBURN.iter().any(|t| changed("block", t)) {
            let sets: Vec<&[String]> = INFINIBURN.iter().map(|t| a.tag("block", t).unwrap_or(&[])).collect();
            let table: Vec<u8> = (0..STATE_CAPACITY)
                .map(|id| {
                    let name = crate::commands::blocks::java_id(Block(id as u16));
                    sets.iter()
                        .enumerate()
                        .fold(0u8, |acc, (i, set)| if set.iter().any(|s| s == name) { acc | (1 << i) } else { acc })
                })
                .collect();
            out.infiniburn = Some(table.into_boxed_slice());
            any = true;
        }
    }
    let leaked = any.then(|| &*Box::leak(Box::new(out)));
    *TABLES.write().unwrap_or_else(|e| e.into_inner()) = leaked;
    ON.store(leaked.is_some(), Ordering::Release);
}
