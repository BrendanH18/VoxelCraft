//! v1.9 Track 4: Java 26.4's frostbite (`Frostbite` on `RangedZombie` on
//! `Zombie`) and 26.4's other zombie-family changes: the freezing
//! conversions in powder snow and the leather armor that blocks them.
//!
//! The frostbite is a frozen-biome zombie: 24 health, movement speed 0.21,
//! the zombies' 2 armor, 3 attack, 35 follow range and reinforcement roll.
//! A quarter of them spawn holding an ice ball (`nextFloat() > 0.75`; it
//! gets no armor roll). Holding one, it throws ice balls at a target 5 to 16
//! blocks away (`RangedZombieRangedAttackGoal`, priority 1, kept until the
//! target is within 3); otherwise it chases and hits every 30 ticks
//! (`RangedZombieMeleeAttackGoal`, priority 2), each hit adding Freezing for
//! 60 ticks. It walks on powder snow without sinking or slowing (its
//! pathfinding malus there is 0), never breaks brittle ice, burns in
//! daylight and drops 0-2 rotten flesh and 0-3 ice balls.
//!
//! Conversions (26.4's `Zombie.freezingTracker`, a `ConversionTracker`
//! like the drowning one: 140 ticks in powder snow, then a 300-tick shake):
//! a zombie becomes a frostbite (level event 1056), a husk and a drowned a
//! zombie (1041, 1058). Any leather armor piece stops the clock
//! (`isWearingFreezeImmuneWearables`), as it now does a skeleton's turn
//! into a stray. A frostbite with its eyes in water for 600 ticks becomes a
//! zombie after its own 300-tick shake (1057). Zombie villagers, zombified
//! piglins and frostbites never freeze-convert.
//!
//! Sources: the 26.4 server's `Frostbite`, `RangedZombie`, `Zombie`,
//! `Husk`, `Drowned`, `ConversionTracker`, `Skeleton`, `LivingEntity`,
//! `Monster.checkColdVariantSpawnRules`, `EntityTypes.FROSTBITE` and the
//! data in `tests/fixtures/java/26.4/frostbite.json`
//! (`tools/extract_java_frostbite_fixtures.py`).
use super::equipment::Slot;
use super::{Mob, MobKind, Rng};
use crate::item::{ArmorMaterial, Item};
use crate::simulation::difficulty::Difficulty;
use crate::world::terrain::Biome;

/// `Frostbite.createAttributes`: `MAX_HEALTH` 24.
pub const MAX_HEALTH: f32 = 24.0;
/// `Frostbite.createAttributes`: `MOVEMENT_SPEED` 0.21F, widened.
pub const MOVEMENT_SPEED: f64 = 0.21_f32 as f64;
/// `Frostbite.MELEE_ATTACK_TICKS`: `RangedZombieMeleeAttackGoal`'s interval.
pub const MELEE_ATTACK_TICKS: i32 = 30;
/// `Frostbite.FREEZING_TICKS_ON_MELEE`: the Freezing a hit adds.
pub const FREEZING_TICKS_ON_MELEE: u32 = 60;
/// `Frostbite.MAX_RANGED_ATTACK_DISTANCE`: the ranged goal's radius and the
/// farthest it throws from.
pub const MAX_RANGED_ATTACK_DISTANCE: f64 = 16.0;
/// `RangedZombie.RANGED_MODE_DISTANCE_SQR`: a target this far (squared) or
/// farther starts the ranged goal.
pub const RANGED_MODE_DISTANCE_SQR: f64 = 25.0;
/// `RangedZombie.MELEE_MODE_DISTANCE_SQR`: a running ranged goal keeps on
/// until the target is nearer than this (squared).
pub const MELEE_MODE_DISTANCE_SQR: f64 = 9.0;
/// `Frostbite.populateDefaultEquipmentSlots`: an ice ball when
/// `nextFloat() > 0.75`.
pub const ICE_BALL_CHANCE: f32 = 0.75;
/// `RangedZombie.performRangedAttack`: `shoot(…, 1.6F, uncertainty)`.
pub const THROW_POWER: f32 = 1.6;
/// `Projectile.getTrajectoryCorrectionFactor`: the ice ball's gravity
/// (`ThrowableProjectile.getDefaultGravity`, 0.03) times 4.
pub const TRAJECTORY_CORRECTION: f64 = 0.03 * 4.0;
/// The projectile a frostbite throws. MERGE-TRACK-3: Track 3's
/// `thrown::Kind::IceBall` replaces the snowball stand-in once its branch
/// lands (the snowball has the ice ball's gravity, size and speed, but not
/// its damage or break sound).
pub const ICE_BALL_PROJECTILE: super::thrown::Kind = super::thrown::Kind::Snowball;
/// `Zombie.freezingTracker`: `FreezingTime` reaches 140, then the
/// `FrostbiteConversionTime` countdown of 300.
pub const FREEZING_TIME: i32 = 140;
pub const FREEZING_CONVERSION_TIME: i32 = 300;

/// The ice ball, v1.9 Track 3's item (`Items.ICE_BALL`), resolved by its
/// registry name so this track builds before and after that one lands.
pub fn ice_ball() -> Option<Item> {
    static ICE_BALL: std::sync::OnceLock<Option<Item>> = std::sync::OnceLock::new();
    *ICE_BALL.get_or_init(|| crate::java_registry::item("ice_ball", "Ice Ball"))
}

/// Whether `item` is the frostbite's ranged weapon (`getRangedWeaponType`,
/// `#frostbite_preferred_weapons`).
pub fn is_ice_ball(item: Item) -> bool {
    ice_ball() == Some(item)
}

/// `Frostbite.populateDefaultEquipmentSlots` (which doesn't call the
/// zombies' armor and weapon rolls): an ice ball in the main hand a quarter
/// of the time.
pub fn roll_ice_ball(rng: &mut Rng) -> Option<Item> {
    (rng.next_f32() > ICE_BALL_CHANCE).then(ice_ball).flatten()
}

/// `entities/frostbite`'s second pool: `set_count` uniform 0-3, then
/// Looting's `enchanted_count_increase` (uniform 0-1 per level, rounded).
pub fn ice_ball_drop(rng: &mut Rng, looting: u8) -> Option<(Item, u8)> {
    let item = ice_ball()?;
    let base = rng.next_int(4);
    let extra = if looting > 0 { (f32::from(looting) * rng.next_f32()).round() as u32 } else { 0 };
    let count = (base + extra).min(u32::from(u8::MAX)) as u8;
    (count > 0).then_some((item, count))
}

/// The biomes whose 26.4 monster lists hold the frostbite
/// (`monster_spawns::monster_list`); v1.9 Track 5's ice caves by name.
pub fn spawn_biome(b: Biome) -> bool {
    matches!(
        b,
        Biome::SnowyPlains
            | Biome::IceSpikes
            | Biome::FrozenOcean
            | Biome::DeepFrozenOcean
            | Biome::FrozenRiver
            | Biome::FrozenPeaks
            | Biome::SnowySlopes
            | Biome::JaggedPeaks
    ) || b.name() == "ice_caves"
}

/// `Frostbite.getRangedAttackIntervalMin` and `Max` in ticks:
/// `(int)(20 × seconds)` of 1 and 2 (Peaceful and Normal), 3 and 3 (Easy)
/// and 0.75 and 1.5 (Hard).
pub fn ranged_interval(difficulty: Difficulty) -> (i32, i32) {
    match difficulty {
        Difficulty::Easy => (60, 60),
        Difficulty::Hard => (15, 30),
        Difficulty::Peaceful | Difficulty::Normal => (20, 40),
    }
}

/// `RangedAttackMob.rangedAttackUncertainty`: `14 - difficulty id × 4`.
pub fn throw_uncertainty(difficulty: Difficulty) -> f32 {
    let id = match difficulty {
        Difficulty::Peaceful => 0.0,
        Difficulty::Easy => 1.0,
        Difficulty::Normal => 2.0,
        Difficulty::Hard => 3.0,
    };
    14.0 - id * 4.0
}

/// `LivingEntity.isWearingFreezeImmuneWearables`: any armor slot holds a
/// `#freeze_immune_wearables` item (the leather armor pieces; leather horse
/// armor never sits in one of a zombie's or skeleton's armor slots).
pub fn wears_freeze_immune(m: &Mob) -> bool {
    [Slot::Head, Slot::Chest, Slot::Legs, Slot::Feet].into_iter().any(|slot| {
        m.equipment.get(slot).is_some_and(|s| s.item.as_armor().is_some_and(|(_, mat)| mat == ArmorMaterial::Leather))
    })
}

/// 26.4's freezing conversions: what a mob of `kind` becomes after
/// [`FREEZING_TIME`] and [`FREEZING_CONVERSION_TIME`] in powder snow, and
/// its level event (`convertsWhenFreezing`, `convertsToWhenFreezing`,
/// `getFreezingConversionSound`; the skeleton's is `Skeleton`'s own
/// tracker with the same clocks).
pub fn freezing_conversion(kind: MobKind) -> Option<(MobKind, crate::event_cues::Cue)> {
    use crate::event_cues::Cue;
    match kind {
        MobKind::Skeleton => Some((MobKind::Stray, Cue::SkeletonConvertedToStray)),
        MobKind::Zombie => Some((MobKind::Frostbite, Cue::ZombieConvertedToFrostbite)),
        MobKind::Husk => Some((MobKind::Zombie, Cue::HuskConvertedToZombie)),
        MobKind::Drowned => Some((MobKind::Zombie, Cue::DrownedConvertedToZombie)),
        _ => None,
    }
}

/// `Zombie.drowningTracker` for the kinds that convert in water
/// (`convertsInWater`, `convertsToWhenDrowning`, `getConversionSound`): a
/// zombie becomes a drowned (1040), a husk (1041) and a frostbite (1057) a
/// zombie.
pub fn water_conversion(kind: MobKind) -> Option<(MobKind, crate::event_cues::Cue)> {
    use crate::event_cues::Cue;
    match kind {
        MobKind::Zombie => Some((MobKind::Drowned, Cue::ZombieConvertedToDrowned)),
        MobKind::Husk => Some((MobKind::Zombie, Cue::HuskConvertedToZombie)),
        MobKind::Frostbite => Some((MobKind::Zombie, Cue::FrostbiteConvertedToZombie)),
        _ => None,
    }
}

/// `PowderSnowBlock.canEntityWalkOnPowderSnow`'s 26.4 tag
/// (`#powder_snow_walkable_mobs`, without a pack's change).
pub fn walks_on_powder_snow(kind: MobKind) -> bool {
    matches!(kind, MobKind::Rabbit | MobKind::Endermite | MobKind::Silverfish | MobKind::Fox | MobKind::Frostbite)
}

/// 26.4's `#does_not_break_brittle_ice` (v1.9 Track 2's block reads it).
pub fn does_not_break_brittle_ice(kind: MobKind) -> bool {
    matches!(kind, MobKind::Frostbite | MobKind::Stray)
}

#[cfg(test)]
mod tests;
