//! v1.0 second gap round R12c: the skeletons', creepers', spiders' and
//! silverfish's whole 26.3 goal and target tables on the shared
//! [`selector`](super::selector),
//! replacing Track 2's split scheduling for them (the shared chase's
//! `chase_schedule`, `skeleton_tactics`, `creeper_fuse`, `chase_melee` with
//! the spider's leap, the one-at-a-time movement goals of
//! [`super::goals`] and the look goals the head code inferred).
//!
//! **Goal selectors**, in registration order with Java's priorities and
//! flags (`registerGoals`, then `AbstractSkeleton.reassessWeaponGoal`, which
//! removes and adds its weapon goal at 4, so it comes last):
//!
//! | Skeletons | Creeper | Spiders | Goal | Flags |
//! | --- | --- | --- | --- | --- |
//! | – | 1 | 1 | `FloatGoal` (every tick) | `JUMP` |
//! | 2 | – | – | `RestrictSunGoal` | – |
//! | 3 | – | – | `FleeSunGoal(1.0)` | `MOVE` |
//! | 3 | 3 | 2 | `AvoidEntityGoal` (wolves; ocelots and cats; armadillos not scared) | `MOVE` |
//! | – | 2 | – | `SwellGoal` (every tick) | `MOVE` |
//! | – | – | 3 | `LeapAtTargetGoal(0.4)` | `JUMP`, `MOVE` |
//! | – | 4 | 4 | `MeleeAttackGoal(1.0, false)`; `SpiderAttackGoal` (`(1.0, true)`) (every tick) | `MOVE`, `LOOK` |
//! | 5 | 5 | 5 | `WaterAvoidingRandomStrollGoal` (1.0; 0.8; 0.8) | `MOVE` |
//! | 6 | 6 | 6 | `LookAtPlayerGoal(Player, 8)` | `LOOK` |
//! | 6 | 6 | 6 | `RandomLookAroundGoal` (every tick) | `MOVE`, `LOOK` |
//! | 4 | – | – | `RangedBowAttackGoal(1.0, interval, 15)` holding a bow, else `MeleeAttackGoal(1.2, false)` (every tick) | `MOVE`, `LOOK` |
//!
//! Silverfish (`Silverfish.registerGoals`): `FloatGoal` and
//! `ClimbOnTopOfPowderSnowGoal` (1, `JUMP`, every tick),
//! `SilverfishWakeUpFriendsGoal` (3, no flags), `MeleeAttackGoal(1.0,
//! false)` (4) and `SilverfishMergeWithStoneGoal` (5, `MOVE`; failing the
//! merge, a `RandomStrollGoal(1.0, 10)`); the wake-up scan and the merge
//! roll stay in the entity pass ([`crate::entity::silverfish`]), which
//! changes blocks and discards the silverfish.
//!
//! **Target selectors** (`TARGET`), in order:
//!
//! - skeletons: `HurtByTargetGoal` (1), `NearestAttackableTargetGoal`
//!   `<Player>` (2), `<IronGolem>` (3) and `<Turtle>` (3, babies on land);
//!   the wither skeleton first registers `<AbstractPiglin>` (3);
//! - creepers: `<Player>` (1), `HurtByTargetGoal` (2);
//! - spiders: `HurtByTargetGoal` (1), `SpiderTargetGoal<Player>` (2) and
//!   `<IronGolem>` (3), which don't start while the spider's light level is
//!   bright (`getLightLevelDependentMagicValue() >= 0.5`);
//! - silverfish: `HurtByTargetGoal().setAlertOthers()` (1), `<Player>` (2).
//!
//! `NearestAttackableTargetGoal.canUse` rolls one in `reducedTickDelay(10)`
//! and takes the nearest match to the mob's eyes it can see within its
//! follow range (`forCombat`); `TargetGoal.canContinueToUse` keeps a target
//! it can still attack within the follow range, seen within
//! `reducedTickDelay(60)` full updates (300 for a hurt-by target).
//! `HurtByTargetGoal` takes the mob's `getLastHurtByMob` (a player or a mob,
//! within 100 ticks of the hurt, once per hurt). The entity pass runs the
//! target selector before the mobs think ([`Entities::hostile_upkeep`]), as
//! `Mob.serverAiStep` runs it before the goal selector, with the mobs each
//! kind may target sensed around it.
use glam::DVec3;

use super::goals::{self, Foe, Goal as GoalKind};
use super::selector::{self, Host, JUMP, LOOK, MOVE, Selector, Spec, TARGET, every_tick, reduced, spec};
use super::{Ai, JavaGoals, Mob, MobWorld, Rng, head, line_of_sight};
use crate::entity::{Ctx, Entities, EntityEvent, MobKind, MobSound, Target};
use crate::physics::Shape;
use crate::simulation::damage::Cause;

mod cube;
mod drowned;
mod enderman;
mod fiery;
mod frostbite;
mod golem;
mod guardian;
mod sulfur;
mod vex;
mod witch;
pub(crate) use cube::CubeGoals;
pub(crate) use drowned::DrownedGoals;
pub(crate) use enderman::{EndermanGoals, holdable_blocks};
pub(crate) use fiery::FieryGoals;
pub(crate) use frostbite::FrostbiteGoals;
pub(crate) use golem::GolemGoals;
pub(crate) use witch::WitchGoals;

/// The goals these tables register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum G {
    /// `FloatGoal`.
    Float,
    /// `RestrictSunGoal`.
    RestrictSun,
    /// Entry `i` of [`goals::table`] (`FleeSunGoal`, `AvoidEntityGoal`).
    Table(u8),
    /// `SwellGoal`.
    Swell,
    /// `LeapAtTargetGoal(0.4)`.
    Leap,
    /// `MeleeAttackGoal` (the spider's `SpiderAttackGoal`, the skeleton's
    /// melee goal while it holds no bow).
    Melee,
    /// `WaterAvoidingRandomStrollGoal`.
    Stroll,
    /// `LookAtPlayerGoal(Player, 8)`.
    Look,
    /// `RandomLookAroundGoal`.
    RandomLook,
    /// `RangedBowAttackGoal`.
    Bow,
    /// `ClimbOnTopOfPowderSnowGoal` (R12b's, [`super::climb_snow`]).
    Climb,
    /// `SilverfishWakeUpFriendsGoal`: its countdown and scan run in the
    /// entity pass ([`crate::entity::silverfish`]), which can break blocks.
    Wake,
    /// `SilverfishMergeWithStoneGoal`: the merge roll runs in the entity
    /// pass (it discards the silverfish); failing it, the goal is a
    /// `RandomStrollGoal(1.0, 10)`.
    Merge,
    /// R12d: `EndermanFreezeWhenLookedAt`.
    Freeze,
    /// R12d: `EndermanLeaveBlockGoal`.
    LeaveBlock,
    /// R12d: `EndermanTakeBlockGoal`.
    TakeBlock,
    /// R12d: `AbstractCubeMob.CubeMobFloatGoal`.
    CubeFloat,
    /// R12d: `CubeMobRandomDirectionGoal`.
    CubeDirection,
    /// R12d: `CubeMobKeepOnJumpingGoal`.
    CubeJumping,
    /// R12d: `CubeMobAttackGoal`.
    CubeAttack,
    /// R12d: `Blaze.BlazeAttackGoal`.
    BlazeAttack,
    /// R12d: `MoveTowardsRestrictionGoal(1.0)`.
    TowardsHome,
    /// R12d: `Ghast.RandomFloatAroundGoal`.
    GhastFloat,
    /// R12d: `Ghast.GhastLookGoal`.
    GhastLook,
    /// R12d: `Ghast.GhastShootFireballGoal`.
    GhastShoot,
    /// R12e: `Zombie.ZombieAttackTurtleEggGoal(1.0, 3)` (the drowned's).
    Egg,
    /// R12e: `Drowned.DrownedGoToWaterGoal(1.0)`.
    GoToWater,
    /// R12e: `Drowned.DrownedTridentAttackGoal(1.0, 40, 10)`.
    Trident,
    /// R12e: `Drowned.DrownedGoToBeachGoal(1.0)`.
    GoToBeach,
    /// R12e: `Drowned.DrownedSwimUpGoal(1.0, seaLevel)`.
    SwimUp,
    /// R12e: `RandomStrollGoal(1.0)` (not water-avoiding).
    RandomStroll,
    /// R12e: `PatrollingMonster.LongDistancePatrolGoal(0.7, 0.595)`.
    Patrol,
    /// R12e: `Raider.ObtainRaidLeaderBannerGoal`.
    RaidBanner,
    /// R12e: `PathfindToRaidGoal`.
    RaidPathfind,
    /// R12e: `Raider.RaiderMoveThroughVillageGoal(1.05, 1)`.
    RaidVillage,
    /// R12e: `Raider.RaiderCelebration`.
    Celebrate,
    /// R12e: the witch's `RangedAttackGoal(1.0, 60, 10)`.
    WitchRanged,
    /// v1.2 Track 1: `LookAtPlayerGoal(Mob, range)`, the illagers' and
    /// ravager's second look goal ([`head`]'s look slot 1).
    LookMob,
    /// v1.2 Track 1: `Vindicator.VindicatorBreakDoorGoal`.
    BreakDoor,
    /// v1.2 Track 1: `AbstractIllager.RaiderOpenDoorGoal`.
    OpenDoor,
    /// v1.2 Track 1: `Raider.HoldGroundAttackGoal(10)`.
    HoldGround,
    /// v1.2 Track 1: the pillager's `RangedCrossbowAttackGoal(1.0, 8)`.
    Crossbow,
    /// v1.2 Track 1: `SpellcasterCastingSpellGoal` (the evoker's
    /// `EvokerCastingSpellGoal`).
    CastSpell,
    /// v1.2 Track 1: spell goal `i` of
    /// [`spell_goals`](crate::entity::illager::spell_goals), a
    /// `SpellcasterUseSpellGoal`.
    UseSpell(u8),
    /// v1.2 Track 2: the iron golem's own goal `i` ([`golem`]).
    Golem(u8),
    /// v1.2 Track 2c: the sulfur cube's own goal `i` ([`sulfur`]).
    Sulfur(u8),
    /// v1.2 Track 2b: look goal `i` of the kind's look table ([`head`]),
    /// for a kind with more than two (the guardian's).
    LookSlot(u8),
    /// v1.2 Track 2b: the guardian's own goal `i` ([`guardian`]).
    Guardian(u8),
    /// v1.2 Track 2b: the vex's own goal `i` ([`vex`]).
    Vex(u8),
    /// v1.2 Track 2b: the shulker's own goal `i`
    /// ([`crate::entity::shulker`]).
    Shulker(u8),
    /// v1.2 Track 2b: the wither's own goal `i` ([`crate::entity::wither`]).
    Wither(u8),
    /// v1.9 Track 4: the frostbite's `RangedZombieRangedAttackGoal(1.0,
    /// min, max, 16, false, false)` ([`frostbite`]).
    IceBall,
}

/// The target goals these tables register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum T {
    /// `HurtByTargetGoal`.
    HurtBy,
    /// `NearestAttackableTargetGoal<Player>` (`SpiderTargetGoal` for spiders).
    Players,
    /// `NearestAttackableTargetGoal<IronGolem>`.
    Golems,
    /// `NearestAttackableTargetGoal<Turtle>(10, true, false,
    /// BABY_ON_LAND_SELECTOR)`.
    BabyTurtles,
    /// `NearestAttackableTargetGoal<AbstractPiglin>`.
    Piglins,
    /// R12d: `EndermanLookForPlayerGoal`.
    EndermanLook,
    /// R12d: `NearestAttackableTargetGoal<Endermite>(mustSee)`.
    Endermites,
    /// R12d: `ResetUniversalAngerTargetGoal(false)`.
    ResetAnger,
    /// R12e: `NearestAttackableTargetGoal<AbstractVillager>(mustSee false)`.
    Villagers,
    /// R12e: `NearestAttackableTargetGoal<Axolotl>(mustSee)`.
    Axolotls,
    /// R12e: `NearestHealableRaiderTargetGoal<Raider>` (a witch's).
    HealRaider,
    /// R12e: `NearestAttackableWitchTargetGoal<Player>(10, mustSee)`.
    WitchPlayers,
    /// v1.2 Track 1: `Vindicator.VindicatorJohnnyAttackGoal`
    /// (`NearestAttackableTargetGoal<LivingEntity>(0, mustSee, mustReach,
    /// attackable)`; only a Johnny's starts).
    Johnny,
    /// v1.2 Track 2: `DefendVillageTargetGoal`.
    DefendVillage,
    /// v1.2 Track 2: `NearestAttackableTargetGoal<Player>(10, mustSee,
    /// isAngryAt)` (the iron golem's).
    AngryPlayers,
    /// v1.2 Track 2: `NearestAttackableTargetGoal<Mob>(5, mustSee false,
    /// Enemy and not a creeper)` (the iron golem's).
    GolemEnemies,
    /// v1.2 Track 2b: `NearestAttackableTargetGoal<LivingEntity>(10,
    /// mustSee, mustReach false, GuardianAttackSelector)`: players, squid
    /// and axolotls more than 3 blocks away.
    GuardianPrey,
    /// v1.2 Track 2b: `Vex.VexCopyOwnerTargetGoal` (mustSee false).
    VexOwner,
    /// v1.2 Track 2b: `Shulker.ShulkerDefenseAttackGoal`
    /// (`<LivingEntity>(10, mustSee, false, Enemy)`), which starts only for
    /// a shulker on a scoreboard team; the game has no teams.
    ShulkerDefense,
    /// v1.2 Track 2b: the wither's `NearestAttackableTargetGoal
    /// <LivingEntity>(0, mustSee false, mustReach false,
    /// LIVING_ENTITY_SELECTOR)`.
    WitherLiving,
}

const SKELETON: [G; 8] =
    [G::RestrictSun, G::Table(0), G::Table(1), G::Stroll, G::Look, G::RandomLook, G::Bow, G::Melee];
const SKELETON_SPECS: [Spec; 8] = [
    spec(2, 0),
    spec(3, MOVE),
    spec(3, MOVE),
    spec(5, MOVE),
    spec(6, LOOK),
    every_tick(6, MOVE | LOOK),
    every_tick(4, MOVE | LOOK),
    every_tick(4, MOVE | LOOK),
];
const CREEPER: [G; 7] = [G::Float, G::Swell, G::Table(0), G::Melee, G::Stroll, G::Look, G::RandomLook];
const CREEPER_SPECS: [Spec; 7] = [
    every_tick(1, JUMP),
    every_tick(2, MOVE),
    spec(3, MOVE),
    every_tick(4, MOVE | LOOK),
    spec(5, MOVE),
    spec(6, LOOK),
    every_tick(6, MOVE | LOOK),
];
const SPIDER: [G; 7] = [G::Float, G::Table(0), G::Leap, G::Melee, G::Stroll, G::Look, G::RandomLook];
const SPIDER_SPECS: [Spec; 7] = [
    every_tick(1, JUMP),
    spec(2, MOVE),
    spec(3, JUMP | MOVE),
    every_tick(4, MOVE | LOOK),
    spec(5, MOVE),
    spec(6, LOOK),
    every_tick(6, MOVE | LOOK),
];

// `Silverfish.registerGoals`.
const SILVERFISH: [G; 5] = [G::Float, G::Climb, G::Wake, G::Melee, G::Merge];
const SILVERFISH_SPECS: [Spec; 5] =
    [every_tick(1, JUMP), every_tick(1, JUMP), spec(3, 0), every_tick(4, MOVE | LOOK), spec(5, MOVE)];

// R12d: `Enderman.registerGoals`.
const ENDERMAN: [G; 8] =
    [G::Float, G::Freeze, G::Melee, G::Stroll, G::Look, G::RandomLook, G::LeaveBlock, G::TakeBlock];
const ENDERMAN_SPECS: [Spec; 8] = [
    every_tick(0, JUMP),
    spec(1, JUMP | MOVE),
    every_tick(2, MOVE | LOOK),
    spec(7, MOVE),
    spec(8, LOOK),
    every_tick(8, MOVE | LOOK),
    spec(10, 0),
    spec(11, 0),
];
const ENDERMAN_T: [T; 4] = [T::EndermanLook, T::HurtBy, T::Endermites, T::ResetAnger];
const ENDERMAN_T_SPECS: [Spec; 4] = [spec(1, TARGET), spec(2, TARGET), spec(3, TARGET), spec(4, TARGET)];

// R12d: `Endermite.registerGoals`.
const ENDERMITE: [G; 6] = [G::Float, G::Climb, G::Melee, G::Stroll, G::Look, G::RandomLook];
const ENDERMITE_SPECS: [Spec; 6] = [
    every_tick(1, JUMP),
    every_tick(1, JUMP),
    every_tick(2, MOVE | LOOK),
    spec(3, MOVE),
    spec(7, LOOK),
    every_tick(8, MOVE | LOOK),
];
// `HurtByTargetGoal(this).setAlertOthers()`, then the players.
const ENDERMITE_T: [T; 2] = [T::HurtBy, T::Players];
const ENDERMITE_T_SPECS: [Spec; 2] = [spec(1, TARGET), spec(2, TARGET)];

// R12d: `AbstractCubeMob.registerGoals`, then `addBehaviourGoals`.
const CUBE: [G; 4] = [G::CubeFloat, G::CubeDirection, G::CubeJumping, G::CubeAttack];
const CUBE_SPECS: [Spec; 4] = [every_tick(1, JUMP | MOVE), spec(4, LOOK), spec(5, JUMP | MOVE), every_tick(2, LOOK)];
// `addTargetingGoals`: players within 4 blocks up or down, iron golems.
const CUBE_T: [T; 2] = [T::Players, T::Golems];
const CUBE_T_SPECS: [Spec; 2] = [spec(1, TARGET), spec(3, TARGET)];

// R12d: `Blaze.registerGoals`.
const BLAZE: [G; 5] = [G::BlazeAttack, G::TowardsHome, G::Stroll, G::Look, G::RandomLook];
const BLAZE_SPECS: [Spec; 5] =
    [every_tick(4, MOVE | LOOK), spec(5, MOVE), spec(7, MOVE), spec(8, LOOK), every_tick(8, MOVE | LOOK)];
const BLAZE_T: [T; 2] = [T::HurtBy, T::Players];
const BLAZE_T_SPECS: [Spec; 2] = [spec(1, TARGET), spec(2, TARGET)];
// R12d: `Ghast.registerGoals`.
const GHAST: [G; 3] = [G::GhastFloat, G::GhastLook, G::GhastShoot];
const GHAST_SPECS: [Spec; 3] = [spec(5, MOVE), every_tick(7, LOOK), every_tick(7, 0)];
const GHAST_T: [T; 1] = [T::Players];
const GHAST_T_SPECS: [Spec; 1] = [spec(1, TARGET)];

// R12e: `Zombie.registerGoals`, then `Drowned.addBehaviourGoals`.
const DROWNED: [G; 9] =
    [G::Egg, G::Look, G::RandomLook, G::GoToWater, G::Trident, G::Melee, G::GoToBeach, G::SwimUp, G::RandomStroll];
const DROWNED_SPECS: [Spec; 9] = [
    every_tick(4, MOVE | JUMP),
    spec(8, LOOK),
    every_tick(8, MOVE | LOOK),
    spec(1, MOVE),
    every_tick(2, MOVE | LOOK),
    every_tick(2, MOVE | LOOK),
    every_tick(5, MOVE | JUMP),
    spec(6, 0),
    spec(7, MOVE),
];
const DROWNED_T: [T; 6] = [T::HurtBy, T::Players, T::Villagers, T::Golems, T::Axolotls, T::BabyTurtles];
const DROWNED_T_SPECS: [Spec; 6] =
    [spec(1, TARGET), spec(2, TARGET), spec(3, TARGET), spec(3, TARGET), spec(3, TARGET), spec(5, TARGET)];

// v1.9 Track 4: `Zombie.registerGoals`, then `Frostbite.addBehaviourGoals`.
const FROSTBITE: [G; 6] = [G::Egg, G::Look, G::RandomLook, G::IceBall, G::Melee, G::RandomStroll];
const FROSTBITE_SPECS: [Spec; 6] = [
    every_tick(4, MOVE | JUMP),
    spec(8, LOOK),
    every_tick(8, MOVE | LOOK),
    every_tick(1, MOVE | LOOK),
    every_tick(2, MOVE | LOOK),
    spec(3, MOVE),
];
const FROSTBITE_T: [T; 5] = [T::HurtBy, T::Players, T::Villagers, T::Golems, T::BabyTurtles];
const FROSTBITE_T_SPECS: [Spec; 5] =
    [spec(1, TARGET), spec(2, TARGET), spec(3, TARGET), spec(3, TARGET), spec(5, TARGET)];

// R12e: `PatrollingMonster.registerGoals`, `Raider.registerGoals`, then
// `Witch.registerGoals`. The raider goals call R13b's shared raider code
// (`mob::raider`), which plans its walks on the selector's full updates
// and steers every tick, so their slots tick every tick.
const WITCH: [G; 10] = [
    G::Patrol,
    G::RaidBanner,
    G::RaidPathfind,
    G::RaidVillage,
    G::Celebrate,
    G::Float,
    G::WitchRanged,
    G::Stroll,
    G::Look,
    G::RandomLook,
];
const WITCH_SPECS: [Spec; 10] = [
    spec(4, MOVE),
    spec(1, MOVE),
    spec(3, MOVE),
    spec(4, MOVE),
    spec(5, MOVE),
    every_tick(1, JUMP),
    every_tick(2, MOVE | LOOK),
    spec(2, MOVE),
    spec(3, LOOK),
    every_tick(3, MOVE | LOOK),
];
const WITCH_T: [T; 3] = [T::HurtBy, T::HealRaider, T::WitchPlayers];
const WITCH_T_SPECS: [Spec; 3] = [spec(1, TARGET), spec(2, TARGET), spec(3, TARGET)];

// v1.2 Track 1: `PatrollingMonster.registerGoals`'s patrol, then
// `Raider.registerGoals`' banner, raid, village and celebration goals (the
// witch's, R12e), then each kind's own `registerGoals` (Java 26.3), in
// registration order. `G::Table` entries are the kinds' `AvoidEntityGoal`s
// in `goals::table` (creakings; the evoker's players first).
const VINDICATOR: [G; 14] = [
    G::Patrol,
    G::RaidBanner,
    G::RaidPathfind,
    G::RaidVillage,
    G::Celebrate,
    G::Float,
    G::Table(0),
    G::BreakDoor,
    G::OpenDoor,
    G::HoldGround,
    G::Melee,
    G::Stroll,
    G::Look,
    G::LookMob,
];
const VINDICATOR_SPECS: [Spec; 14] = [
    spec(4, MOVE),
    spec(1, MOVE),
    spec(3, MOVE),
    spec(4, MOVE),
    spec(5, MOVE),
    every_tick(0, JUMP),
    spec(1, MOVE),
    every_tick(2, MOVE),
    every_tick(3, 0),
    every_tick(4, MOVE | LOOK),
    every_tick(5, MOVE | LOOK),
    spec(8, MOVE),
    spec(9, LOOK),
    spec(10, LOOK),
];
const VINDICATOR_T: [T; 5] = [T::HurtBy, T::Players, T::Villagers, T::Golems, T::Johnny];
const VINDICATOR_T_SPECS: [Spec; 5] =
    [spec(1, TARGET), spec(2, TARGET), spec(3, TARGET), spec(3, TARGET), spec(4, TARGET)];
const PILLAGER: [G; 12] = [
    G::Patrol,
    G::RaidBanner,
    G::RaidPathfind,
    G::RaidVillage,
    G::Celebrate,
    G::Float,
    G::Table(0),
    G::HoldGround,
    G::Crossbow,
    G::Stroll,
    G::Look,
    G::LookMob,
];
const PILLAGER_SPECS: [Spec; 12] = [
    spec(4, MOVE),
    spec(1, MOVE),
    spec(3, MOVE),
    spec(4, MOVE),
    spec(5, MOVE),
    every_tick(0, JUMP),
    spec(1, MOVE),
    every_tick(2, MOVE | LOOK),
    every_tick(3, MOVE | LOOK),
    spec(8, MOVE),
    spec(9, LOOK),
    spec(10, LOOK),
];
// The pillager's, evoker's and illusioner's target goals (their `mustSee`
// and unseen memories differ: [`must_see`], [`unseen_memory`]).
const ILLAGER_T: [T; 4] = [T::HurtBy, T::Players, T::Villagers, T::Golems];
const ILLAGER_T_SPECS: [Spec; 4] = [spec(1, TARGET), spec(2, TARGET), spec(3, TARGET), spec(3, TARGET)];
// The use-spell goals have no flags and tick on full updates only.
const EVOKER: [G; 15] = [
    G::Patrol,
    G::RaidBanner,
    G::RaidPathfind,
    G::RaidVillage,
    G::Celebrate,
    G::Float,
    G::CastSpell,
    G::Table(0),
    G::Table(1),
    G::UseSpell(0),
    G::UseSpell(1),
    G::UseSpell(2),
    G::Stroll,
    G::Look,
    G::LookMob,
];
const EVOKER_SPECS: [Spec; 15] = [
    spec(4, MOVE),
    spec(1, MOVE),
    spec(3, MOVE),
    spec(4, MOVE),
    spec(5, MOVE),
    every_tick(0, JUMP),
    spec(1, MOVE | LOOK),
    spec(2, MOVE),
    spec(3, MOVE),
    spec(4, 0),
    spec(5, 0),
    spec(6, 0),
    spec(8, MOVE),
    spec(9, LOOK),
    spec(10, LOOK),
];
const ILLUSIONER: [G; 14] = [
    G::Patrol,
    G::RaidBanner,
    G::RaidPathfind,
    G::RaidVillage,
    G::Celebrate,
    G::Float,
    G::CastSpell,
    G::Table(0),
    G::UseSpell(0),
    G::UseSpell(1),
    G::Bow,
    G::Stroll,
    G::Look,
    G::LookMob,
];
const ILLUSIONER_SPECS: [Spec; 14] = [
    spec(4, MOVE),
    spec(1, MOVE),
    spec(3, MOVE),
    spec(4, MOVE),
    spec(5, MOVE),
    every_tick(0, JUMP),
    spec(1, MOVE | LOOK),
    spec(3, MOVE),
    spec(4, 0),
    spec(5, 0),
    every_tick(6, MOVE | LOOK),
    spec(8, MOVE),
    spec(9, LOOK),
    spec(10, LOOK),
];
// The ravager's stroll is a `WaterAvoidingRandomStrollGoal(0.4)`.
const RAVAGER: [G; 10] = [
    G::Patrol,
    G::RaidBanner,
    G::RaidPathfind,
    G::RaidVillage,
    G::Celebrate,
    G::Float,
    G::Melee,
    G::Stroll,
    G::Look,
    G::LookMob,
];
const RAVAGER_SPECS: [Spec; 10] = [
    spec(4, MOVE),
    spec(1, MOVE),
    spec(3, MOVE),
    spec(4, MOVE),
    spec(5, MOVE),
    every_tick(0, JUMP),
    every_tick(4, MOVE | LOOK),
    spec(5, MOVE),
    spec(6, LOOK),
    spec(10, LOOK),
];
const RAVAGER_T: [T; 4] = [T::HurtBy, T::Players, T::Villagers, T::Golems];
const RAVAGER_T_SPECS: [Spec; 4] = [spec(2, TARGET), spec(3, TARGET), spec(4, TARGET), spec(4, TARGET)];
// v1.2 Track 2: `IronGolem.registerGoals`.
const IRON_GOLEM: [G; 7] = [
    G::Melee,
    G::Golem(golem::TOWARDS_TARGET),
    G::Golem(golem::BACK_TO_VILLAGE),
    G::Golem(golem::VILLAGE_STROLL),
    G::Golem(golem::OFFER_FLOWER),
    G::Look,
    G::RandomLook,
];
const IRON_GOLEM_SPECS: [Spec; 7] = [
    every_tick(1, MOVE | LOOK),
    spec(2, MOVE),
    spec(2, MOVE),
    spec(4, MOVE),
    spec(5, MOVE | LOOK),
    spec(7, LOOK),
    every_tick(8, MOVE | LOOK),
];
const IRON_GOLEM_T: [T; 5] = [T::DefendVillage, T::HurtBy, T::AngryPlayers, T::GolemEnemies, T::ResetAnger];
const IRON_GOLEM_T_SPECS: [Spec; 5] =
    [spec(1, TARGET), spec(2, TARGET), spec(3, TARGET), spec(3, TARGET), spec(4, TARGET)];
// v1.2 Track 2c: `AbstractCubeMob.registerGoals`, then
// `SulfurCube.addBehaviourGoals` (its tempt goal's flags are `LOOK` only);
// `addTargetingGoals` registers nothing.
const SULFUR_CUBE: [G; 5] =
    [G::CubeFloat, G::CubeDirection, G::CubeJumping, G::Sulfur(sulfur::TEMPT), G::Sulfur(sulfur::SEARCH)];
const SULFUR_CUBE_SPECS: [Spec; 5] =
    [every_tick(1, JUMP | MOVE), spec(4, LOOK), spec(5, JUMP | MOVE), spec(2, LOOK), spec(3, LOOK)];
const SULFUR_CUBE_T: [T; 0] = [];
const SULFUR_CUBE_T_SPECS: [Spec; 0] = [];

// v1.2 Track 2b: `Guardian.registerGoals` (the elder guardian's too); it
// gives its `MoveTowardsRestrictionGoal` and `RandomStrollGoal` `MOVE` and
// `LOOK`. The looks are the guardian's look table's three entries.
const GUARDIAN: [G; 6] = [
    G::Guardian(guardian::ATTACK),
    G::TowardsHome,
    G::Guardian(guardian::STROLL),
    G::LookSlot(0),
    G::LookSlot(1),
    G::LookSlot(2),
];
const GUARDIAN_SPECS: [Spec; 6] = [
    every_tick(4, MOVE | LOOK),
    spec(5, MOVE | LOOK),
    spec(7, MOVE | LOOK),
    spec(8, LOOK),
    spec(8, LOOK),
    every_tick(9, MOVE | LOOK),
];
const GUARDIAN_T: [T; 1] = [T::GuardianPrey];
const GUARDIAN_T_SPECS: [Spec; 1] = [spec(1, TARGET)];
// v1.2 Track 2b: `Vex.registerGoals` (`Monster`'s adds nothing).
const VEX: [G; 5] = [G::Float, G::Vex(vex::CHARGE), G::Vex(vex::RANDOM_MOVE), G::Look, G::LookMob];
const VEX_SPECS: [Spec; 5] = [every_tick(0, JUMP), every_tick(4, MOVE), spec(8, MOVE), spec(9, LOOK), spec(10, LOOK)];
// `HurtByTargetGoal(this, Raider.class).setAlertOthers()`,
// `VexCopyOwnerTargetGoal`, then the players.
const VEX_T: [T; 3] = [T::HurtBy, T::VexOwner, T::Players];
const VEX_T_SPECS: [Spec; 3] = [spec(1, TARGET), spec(2, TARGET), spec(3, TARGET)];
// v1.2 Track 2b: `Shulker.registerGoals`. Its looks are the shulker's look
// table (`LookAtPlayerGoal(Player, 8, 0.02, true)`, `RandomLookAroundGoal`).
const SHULKER: [G; 4] = [
    G::Look,
    G::Shulker(crate::entity::shulker::ATTACK_GOAL),
    G::Shulker(crate::entity::shulker::PEEK_GOAL),
    G::RandomLook,
];
const SHULKER_SPECS: [Spec; 4] = [spec(1, LOOK), every_tick(4, MOVE | LOOK), spec(7, 0), every_tick(8, MOVE | LOOK)];
// `HurtByTargetGoal(this, getClass()).setAlertOthers()`,
// `ShulkerNearestAttackGoal` (`<Player>(mustSee)`, whose search box Java's
// `getNearestPlayer` never reads), `ShulkerDefenseAttackGoal`.
const SHULKER_T: [T; 3] = [T::HurtBy, T::Players, T::ShulkerDefense];
const SHULKER_T_SPECS: [Spec; 3] = [spec(1, TARGET), spec(2, TARGET), spec(3, TARGET)];
// v1.2 Track 2b: `WitherBoss.registerGoals`.
const WITHER_BOSS: [G; 5] = [
    G::Wither(crate::entity::wither::DO_NOTHING_GOAL),
    G::Wither(crate::entity::wither::RANGED_GOAL),
    G::Wither(crate::entity::wither::FLY_GOAL),
    G::Look,
    G::RandomLook,
];
const WITHER_BOSS_SPECS: [Spec; 5] =
    [spec(0, MOVE | JUMP | LOOK), every_tick(2, MOVE | LOOK), spec(5, MOVE), spec(6, LOOK), every_tick(7, MOVE | LOOK)];
const WITHER_BOSS_T: [T; 2] = [T::HurtBy, T::WitherLiving];
const WITHER_BOSS_T_SPECS: [Spec; 2] = [spec(1, TARGET), spec(2, TARGET)];

const SKELETON_T: [T; 4] = [T::HurtBy, T::Players, T::Golems, T::BabyTurtles];
const SKELETON_T_SPECS: [Spec; 4] = [spec(1, TARGET), spec(2, TARGET), spec(3, TARGET), spec(3, TARGET)];
const WITHER_T: [T; 5] = [T::Piglins, T::HurtBy, T::Players, T::Golems, T::BabyTurtles];
const WITHER_T_SPECS: [Spec; 5] = [spec(3, TARGET), spec(1, TARGET), spec(2, TARGET), spec(3, TARGET), spec(3, TARGET)];
const CREEPER_T: [T; 2] = [T::Players, T::HurtBy];
const CREEPER_T_SPECS: [Spec; 2] = [spec(1, TARGET), spec(2, TARGET)];
const SPIDER_T: [T; 3] = [T::HurtBy, T::Players, T::Golems];
const SPIDER_T_SPECS: [Spec; 3] = [spec(1, TARGET), spec(2, TARGET), spec(3, TARGET)];
// `HurtByTargetGoal(this).setAlertOthers()`, then the players.
const SILVERFISH_T: [T; 2] = [T::HurtBy, T::Players];
const SILVERFISH_T_SPECS: [Spec; 2] = [spec(1, TARGET), spec(2, TARGET)];

/// Kinds whose goals run on these tables.
pub(crate) fn registered(kind: MobKind) -> bool {
    table(kind).is_some()
}

fn table(kind: MobKind) -> Option<(&'static [G], &'static [Spec])> {
    use MobKind as K;
    Some(match kind {
        K::Skeleton | K::Stray | K::Bogged | K::Parched | K::WitherSkeleton => (&SKELETON, &SKELETON_SPECS),
        K::Creeper => (&CREEPER, &CREEPER_SPECS),
        K::Spider | K::CaveSpider => (&SPIDER, &SPIDER_SPECS),
        K::Silverfish => (&SILVERFISH, &SILVERFISH_SPECS),
        K::Enderman => (&ENDERMAN, &ENDERMAN_SPECS),
        K::Endermite => (&ENDERMITE, &ENDERMITE_SPECS),
        K::Slime | K::MagmaCube => (&CUBE, &CUBE_SPECS),
        K::Blaze => (&BLAZE, &BLAZE_SPECS),
        K::Ghast => (&GHAST, &GHAST_SPECS),
        K::Drowned => (&DROWNED, &DROWNED_SPECS),
        K::Frostbite => (&FROSTBITE, &FROSTBITE_SPECS),
        K::Witch => (&WITCH, &WITCH_SPECS),
        // v1.2 Track 1.
        K::Vindicator => (&VINDICATOR, &VINDICATOR_SPECS),
        K::Pillager => (&PILLAGER, &PILLAGER_SPECS),
        K::Evoker => (&EVOKER, &EVOKER_SPECS),
        K::Illusioner => (&ILLUSIONER, &ILLUSIONER_SPECS),
        K::Ravager => (&RAVAGER, &RAVAGER_SPECS),
        K::IronGolem => (&IRON_GOLEM, &IRON_GOLEM_SPECS),
        K::SulfurCube => (&SULFUR_CUBE, &SULFUR_CUBE_SPECS),
        // v1.2 Track 2b.
        K::Guardian | K::ElderGuardian => (&GUARDIAN, &GUARDIAN_SPECS),
        K::Vex => (&VEX, &VEX_SPECS),
        K::Shulker => (&SHULKER, &SHULKER_SPECS),
        K::Wither => (&WITHER_BOSS, &WITHER_BOSS_SPECS),
        _ => return None,
    })
}

fn targets(kind: MobKind) -> (&'static [T], &'static [Spec]) {
    use MobKind as K;
    match kind {
        K::WitherSkeleton => (&WITHER_T, &WITHER_T_SPECS),
        K::Creeper => (&CREEPER_T, &CREEPER_T_SPECS),
        K::Spider | K::CaveSpider => (&SPIDER_T, &SPIDER_T_SPECS),
        K::Silverfish => (&SILVERFISH_T, &SILVERFISH_T_SPECS),
        K::Enderman => (&ENDERMAN_T, &ENDERMAN_T_SPECS),
        K::Endermite => (&ENDERMITE_T, &ENDERMITE_T_SPECS),
        K::Slime | K::MagmaCube => (&CUBE_T, &CUBE_T_SPECS),
        K::Blaze => (&BLAZE_T, &BLAZE_T_SPECS),
        K::Ghast => (&GHAST_T, &GHAST_T_SPECS),
        K::Drowned => (&DROWNED_T, &DROWNED_T_SPECS),
        K::Frostbite => (&FROSTBITE_T, &FROSTBITE_T_SPECS),
        K::Witch => (&WITCH_T, &WITCH_T_SPECS),
        K::Vindicator => (&VINDICATOR_T, &VINDICATOR_T_SPECS),
        K::Pillager | K::Evoker | K::Illusioner => (&ILLAGER_T, &ILLAGER_T_SPECS),
        K::Ravager => (&RAVAGER_T, &RAVAGER_T_SPECS),
        K::IronGolem => (&IRON_GOLEM_T, &IRON_GOLEM_T_SPECS),
        K::SulfurCube => (&SULFUR_CUBE_T, &SULFUR_CUBE_T_SPECS),
        K::Guardian | K::ElderGuardian => (&GUARDIAN_T, &GUARDIAN_T_SPECS),
        K::Vex => (&VEX_T, &VEX_T_SPECS),
        K::Shulker => (&SHULKER_T, &SHULKER_T_SPECS),
        K::Wither => (&WITHER_BOSS_T, &WITHER_BOSS_T_SPECS),
        _ => (&SKELETON_T, &SKELETON_T_SPECS),
    }
}

#[cfg(test)]
type Tables = (&'static [G], &'static [Spec], &'static [T], &'static [Spec]);

/// The registered goal and target tables of `kind`, for tests.
#[cfg(test)]
pub(crate) fn tables(kind: MobKind) -> Option<Tables> {
    let (g, gs) = table(kind)?;
    let (t, ts) = targets(kind);
    Some((g, gs, t, ts))
}

/// `AbstractSkeleton`'s kinds.
fn skeleton(kind: MobKind) -> bool {
    kind.is_bow_skeleton() || kind == MobKind::WitherSkeleton
}

/// `WaterAvoidingRandomStrollGoal`'s speed modifier.
fn stroll_modifier(kind: MobKind) -> f64 {
    match kind {
        MobKind::Creeper | MobKind::Spider | MobKind::CaveSpider => 0.8,
        // v1.2 Track 1: the illagers' `RandomStrollGoal(0.6)` and the
        // ravager's `WaterAvoidingRandomStrollGoal(0.4)`.
        MobKind::Vindicator | MobKind::Pillager | MobKind::Evoker | MobKind::Illusioner => 0.6,
        MobKind::Ravager => 0.4,
        _ => 1.0,
    }
}

/// `MeleeAttackGoal`'s speed modifier and `followingTargetEvenIfNotSeen`.
fn melee_traits(kind: MobKind) -> (f64, bool) {
    match kind {
        // `AbstractSkeleton.meleeGoal`: `MeleeAttackGoal(this, 1.2, false)`.
        k if skeleton(k) => (1.2, false),
        // `SpiderAttackGoal`: `super(mob, 1.0, true)`; v1.2 Track 1: the
        // ravager's `MeleeAttackGoal(this, 1.0, true)`.
        MobKind::Spider | MobKind::CaveSpider | MobKind::Ravager => (1.0, true),
        // v1.2 Track 2: `IronGolem`'s `MeleeAttackGoal(this, 1.0, true)`.
        MobKind::IronGolem => (1.0, true),
        _ => (1.0, false),
    }
}

/// v1.9 Track 4: the frostbite's `RangedAttackGoal` attack times after a
/// throw at `dist` and first at `d2`, for tests.
#[cfg(test)]
pub(crate) fn frostbite_attack_times(dist: f32, d2: f64, interval: (i32, i32)) -> (i32, i32) {
    (frostbite::next_attack_time(dist, interval), frostbite::first_attack_time(d2, interval))
}

/// `MeleeAttackGoal.attackInterval`: 20, the frostbite's
/// `RangedZombieMeleeAttackGoal` 30 (`adjustedTickDelay` keeps it, as the
/// goal updates every tick).
fn melee_interval(kind: MobKind) -> i32 {
    match kind {
        MobKind::Frostbite => crate::entity::frostbite::MELEE_ATTACK_TICKS,
        _ => 20,
    }
}

/// `AbstractSkeleton.reassessWeaponGoal`'s `RangedBowAttackGoal` interval:
/// `getHardAttackInterval` on Hard (20; the bogged's and parched's 50),
/// else `getAttackInterval` (40; 70).
pub(crate) fn bow_interval(kind: MobKind, hard: bool) -> i32 {
    match (kind, hard) {
        (MobKind::Bogged | MobKind::Parched, true) => 50,
        (MobKind::Bogged | MobKind::Parched, false) => 70,
        (_, true) => 20,
        (_, false) => 40,
    }
}

/// `RangedBowAttackGoal`'s `attackRadius` (15 for every skeleton).
const BOW_RADIUS_SQR: f64 = 15.0 * 15.0;
/// Kinds whose `HurtByTargetGoal` alerts the others of their kind
/// (`setAlertOthers()`).
fn alerts_others(kind: MobKind) -> bool {
    matches!(
        kind,
        MobKind::Silverfish
            | MobKind::Endermite
            | MobKind::Blaze
            | MobKind::Drowned
            | MobKind::Frostbite
            | MobKind::Vex
            | MobKind::Shulker
    ) || raider_kind(kind)
}

/// v1.2 Track 2b: kinds whose selectors run in their own per-tick entity
/// pass rather than [`Entities::hostile_upkeep`] and the mob update: the
/// shulker's (`Entities::shulker_upkeep`) and the wither's
/// (`Entities::wither_tick`), which shoot, change blocks and post game
/// events.
pub(crate) fn own_pass(kind: MobKind) -> bool {
    matches!(kind, MobKind::Shulker | MobKind::Wither)
}

/// v1.2 Track 1: the kinds whose whole tables are `Raider`'s (the witch's
/// tables are its own): illagers and ravagers.
pub(crate) fn raider_kind(kind: MobKind) -> bool {
    matches!(kind, MobKind::Vindicator | MobKind::Pillager | MobKind::Evoker | MobKind::Illusioner | MobKind::Ravager)
}

/// R12e: `HurtByTargetGoal`'s `toIgnoreDamage`: the drowned's ignores
/// other drowned, the witch's raiders.
fn ignores_hurt_by(kind: MobKind, attacker: MobKind) -> bool {
    match kind {
        MobKind::Drowned => attacker == MobKind::Drowned,
        // v1.2 Track 1: `HurtByTargetGoal(this, Raider.class)`; v1.2
        // Track 2b: the vex's too.
        k if k == MobKind::Witch || k == MobKind::Vex || raider_kind(k) => crate::entity::illager::is_raider(attacker),
        // v1.2 Track 2b: `HurtByTargetGoal(this, getClass())`.
        MobKind::Shulker => attacker == MobKind::Shulker,
        _ => false,
    }
}

/// `TargetGoal.unseenMemoryTicks`' default.
const UNSEEN_MEMORY: i32 = 60;
/// `LivingEntity.baseTick` forgets `lastHurtByMob` 100 ticks after the hurt.
const HURT_BY_MEMORY: u32 = 100;

/// What a mob knows of a mob it may target, refreshed by the entity pass.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct View {
    pub pos: DVec3,
    pub eye: f64,
    pub shape: Shape,
    pub alive: bool,
}

/// A mob the target goals may pick.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cand {
    uid: u32,
    kind: MobKind,
    view: View,
    baby: bool,
    in_water: bool,
    /// v1.10 Track 3: its scoreboard team (`getTeam`).
    team: Option<u16>,
}

/// R12e: what the goals read of a mob target beyond its [`View`]: whether
/// it is in water (the drowned's `okTarget` and `wantsToSwim`), and for
/// the witch's throw its motion (blocks a tick), health, effects and
/// whether it is a raider.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Extra {
    pub in_water: bool,
    pub vel: DVec3,
    pub health: f32,
    pub slowed: bool,
    pub poisoned: bool,
    pub weak: bool,
    pub raider: bool,
}

/// `RangedBowAttackGoal`'s state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Bow {
    attack_time: i32,
    see_time: i32,
    clockwise: bool,
    backwards: bool,
    strafe_time: i32,
    /// `startUsingItem`: ticks the bow has been drawn.
    drawn: Option<u32>,
}

impl Default for Bow {
    fn default() -> Self {
        Self { attack_time: -1, see_time: 0, clockwise: false, backwards: false, strafe_time: -1, drawn: None }
    }
}

/// The tables' state (never saved, as Java's goals aren't).
#[derive(Clone, Debug, Default)]
pub(crate) struct HostileGoals {
    /// `Mob.target`.
    pub(crate) target: Option<Foe>,
    /// The target's latest view when it is a mob.
    view: Option<View>,
    /// The target selector.
    tsel: Selector,
    /// `NearestAttackableTargetGoal.target` found by `canUse`.
    found: Option<Foe>,
    /// The running target goal's own target (`HurtByTargetGoal.targetMob`).
    goal_target: Option<Foe>,
    /// `HurtByTargetGoal.timestamp`.
    hurt_by_stamp: u32,
    /// `TargetGoal.unseenTicks` and `unseenMemoryTicks`.
    unseen: i32,
    unseen_memory: i32,
    /// `MeleeAttackGoal.lastCanUseCheck` and `ticksUntilNextAttack`.
    melee_check: Option<u32>,
    next_attack: i32,
    bow: Bow,
    /// `SwellGoal.target`.
    swell_target: Option<Foe>,
    /// `HurtByTargetGoal.start` asks the entity pass to alert the others
    /// of the kind (`alertOthers`).
    alert: Option<Foe>,
    /// R12d: the enderman's goal state.
    pub(crate) enderman: EndermanGoals,
    /// R12d: a slime's or magma cube's move control and goal state.
    pub(crate) cube: CubeGoals,
    /// R12d: a blaze's or ghast's goal state.
    pub(crate) fiery: FieryGoals,
    /// R12d: a witch's `RangedAttackGoal` state.
    pub(crate) witch: WitchGoals,
    /// R12e: the drowned's goal and move-control state.
    pub(crate) drowned: DrownedGoals,
    /// v1.9 Track 4: the frostbite's ranged goal state.
    pub(crate) frostbite: FrostbiteGoals,
    /// R12e: the mob target's extra state.
    pub(crate) extra: Extra,
    /// R12d: the boxes of the entities near a block-carrying enderman,
    /// which `EndermanLeaveBlockGoal` won't place a block into.
    nearby_boxes: Vec<(DVec3, DVec3)>,
    /// R12e: the iron golems near a slime or magma cube, which its `push`
    /// hurts when they touch.
    pub(crate) nearby_golems: Vec<(u32, View)>,
    /// v1.2 Track 2: the iron golem's goal state and what it senses.
    pub(crate) golem: GolemGoals,
}

/// A target's view: where it is, its eyes and box, whether it lives.
fn player_view(t: &Target) -> View {
    View { pos: t.pos, eye: t.eye_height(), shape: t.shape, alive: t.alive && !t.spectator }
}

impl Mob {
    pub(crate) fn hostile_goals(&self) -> Option<&HostileGoals> {
        match self.java_goals.as_deref() {
            Some(JavaGoals::Hostile(h)) => Some(h),
            _ => None,
        }
    }

    pub(crate) fn hostile_goals_mut(&mut self) -> &mut HostileGoals {
        let goals = self.java_goals.get_or_insert_with(|| Box::new(JavaGoals::Hostile(HostileGoals::default())));
        if !matches!(goals.as_ref(), JavaGoals::Hostile(_)) {
            **goals = JavaGoals::Hostile(HostileGoals::default());
        }
        match goals.as_mut() {
            JavaGoals::Hostile(h) => h,
            _ => unreachable!(),
        }
    }

    /// `Mob.getTarget` of a mob on these tables.
    pub(crate) fn hostile_target(&self) -> Option<Foe> {
        self.hostile_goals().and_then(|h| h.target)
    }

    /// `Mob.setTarget` (a creeper refuses goats, which it never picks here).
    /// The player target is mirrored in `chase_target` for code reading it
    /// (a skeleton horseman's mount).
    pub(crate) fn set_hostile_target(&mut self, target: Option<Foe>) {
        let h = self.hostile_goals_mut();
        if h.target != target {
            h.view = None;
        }
        h.target = target;
        // R12d: `Enderman.setTarget`'s `targetChangeTime`, refreshed by
        // every `setTarget` (`TargetGoal.canContinueToUse` sets it again
        // each update).
        if self.kind == MobKind::Enderman {
            self.enderman_target_changed(target);
        }
        self.chase_target = match target {
            Some(Foe::Player(id)) => Some(id),
            _ => None,
        };
    }

    /// The target's view this tick.
    pub(crate) fn hostile_view(&self, ctx: &Ctx) -> Option<(Foe, View)> {
        let h = self.hostile_goals()?;
        match h.target? {
            Foe::Player(id) => ctx.players.iter().find(|t| t.id == id).map(|t| (Foe::Player(id), player_view(t))),
            Foe::Mob(uid) => h.view.map(|v| (Foe::Mob(uid), v)),
        }
    }

    /// `Sensing.hasLineOfSight` from the mob's eyes to the target's.
    pub(crate) fn sees_view<W: MobWorld + ?Sized>(&self, world: &W, v: &View) -> bool {
        // v1.2 Track 1: `Ravager.hasLineOfSight`: nothing while stunned or
        // roaring.
        if self.illager.as_ref().is_some_and(|s| s.stun_tick > 0 || s.roar_tick > 0) {
            return false;
        }
        line_of_sight(world, self.look_eye(), v.pos + DVec3::Y * v.eye)
    }

    /// `getLastHurtByMob` within its 100 ticks, with its timestamp.
    fn last_hurt_by(&self) -> Option<(Foe, u32)> {
        self.hurt_by.filter(|_| self.hurt_by_mob_ticks <= HURT_BY_MEMORY)
    }

    /// R12c: `setLastHurtByMob(by)`: a fresh timestamp for the hurt-by goals.
    pub(crate) fn set_last_hurt_by(&mut self, by: Foe) {
        // v1.2 Track 2b: `WitherBoss.hurtServer` refuses every hit while it
        // charges up, before `setLastHurtByMob`.
        if self.wither.as_ref().is_some_and(|s| s.invul > 0) {
            return;
        }
        let stamp = self.hurt_by.map_or(1, |(_, s)| s.wrapping_add(1));
        self.hurt_by = Some((by, stamp));
        self.hurt_by_mob_ticks = 0;
    }

    /// `Mob.isHolding(Items.BOW)` (either hand; this game's mobs hold it in
    /// the main hand).
    fn holds_bow(&self) -> bool {
        self.equipment.main_hand().is_some_and(|s| s.item == crate::item::Item::BOW)
    }

    /// `AbstractSkeleton.reassessWeaponGoal`'s bow interval for this mob's
    /// difficulty.
    fn bow_interval_ticks(&self) -> i32 {
        bow_interval(self.kind, self.difficulty == crate::simulation::difficulty::Difficulty::Hard)
    }

    /// `Mob.updateControlFlags`: a mob passenger steering disables `MOVE`,
    /// `LOOK` and `JUMP`; riding a boat disables `JUMP`.
    fn hostile_control_flags(&mut self) {
        // v1.2 Track 1: `Ravager.updateControlFlags`: a raider passenger (its
        // only kind of rider) doesn't take the flags.
        // v1.8 Track 2: unless a pack took the passenger out of `#raiders`.
        let controlled =
            self.head.carrying_mob && (self.kind != MobKind::Ravager || self.head.carrying_raider == Some(false));
        let sel = &mut self.goals.sel;
        sel.set_control_flags(MOVE | LOOK, !controlled);
        sel.set_control_flags(JUMP, !controlled && !self.head.in_boat);
    }

    /// `Creeper.tick`: the swell follows `swellDir` each tick (the primed
    /// hiss as it starts), and the creeper explodes once it reaches
    /// `maxSwell` (30 ticks). `fuse` keeps the swell in seconds, as saved.
    pub(super) fn creeper_swell(&mut self, events: &mut Vec<EntityEvent>) {
        const MAX_SWELL: f32 = super::FUSE_TIME;
        // `isIgnited`: `setSwellDir(1)` every tick, over what its
        // `SwellGoal` set after the last.
        self.swelling |= self.ignited;
        if self.swelling && self.fuse == 0.0 {
            events.push(EntityEvent::Sound { sound: MobSound::Fuse, pos: self.pos });
            events.push(EntityEvent::Vibration {
                pos: self.pos,
                event: crate::world::vibration::GameEvent::PrimeFuse,
                source: crate::world::vibration::EventSource::mob(self.uid),
            });
        }
        self.fuse = (self.fuse + if self.swelling { 0.05 } else { -0.05 }).max(0.0);
        if self.fuse >= MAX_SWELL - 1e-4 {
            self.fuse = MAX_SWELL;
            self.creeper_explode(events);
        }
    }

    /// `Creeper.explodeCreeper`.
    fn creeper_explode(&mut self, events: &mut Vec<EntityEvent>) {
        let center = self.pos + DVec3::Y * (self.shape().height * 0.5);
        if self.lightning_charged {
            events.push(EntityEvent::ChargedBlast { center });
        }
        events.push(EntityEvent::Explosion {
            center,
            silent: self.silent(),
            power: super::CREEPER_POWER * if self.lightning_charged { 2. } else { 1. },
            // `explosion(creeper, creeper)`: TNT it sets off is the
            // creeper's, who is gone by the time that goes off.
            cause: Cause::CREEPER.by(Some(crate::entity::trident::Owner::Mob(self.uid))),
            credit_player: false,
        });
        // Gone in the blast: no death animation, no loot.
        self.health = 0.0;
        self.dying = Some(super::DEATH_TIME);
    }

    /// The tables for one tick, after the target selector ran in the entity
    /// pass. Returns this tick's movement.
    pub(crate) fn hostile_think<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        let Some((slots, specs)) = table(self.kind) else { return (None, 0.0) };
        // v1.2 Track 2c: a sulfur cube holding a block has no goals
        // (`removeAllGoals`), and its move control does nothing.
        if self.kind == MobKind::SulfurCube && self.sulfur_has_block() {
            return (None, 0.0);
        }
        if self.kind == MobKind::Creeper {
            self.creeper_swell(events);
            if self.dying.is_some() {
                return (None, 0.0);
            }
        }
        // `getTarget() != null` for the goals that read it (`FleeSunGoal`).
        let targeted = self.hostile_target().is_some();
        if targeted && self.ai != Ai::Chase {
            self.ai = Ai::Chase;
        } else if !targeted && self.ai == Ai::Chase {
            self.ai = Ai::Idle;
            self.ai_timer = 0.0;
        }
        let full = selector::full_update(self.goals.ticks, self.uid);
        self.goals.ticks = self.goals.ticks.wrapping_add(1);
        self.hostile_control_flags();
        // v1.2 Track 1: `Raider.aiStep` before the goals; an immobile ravager
        // (attacking, stunned or roaring) skips `serverAiStep`, but its own
        // `aiStep` still runs.
        let raider = raider_kind(self.kind);
        if raider && self.raider_pre_goals(self.illager.as_ref().is_some_and(|s| s.foe_golem)) {
            self.raider_after_goals(world, events);
            self.stop_navigation();
            return (None, 0.0);
        }
        // R12e: the drowned's `wantsToSwim` and `updateSwimming`; its
        // `BreakDoorGoal` (1, no flags) beside the table, as a zombie's.
        // v1.9 Track 4: the frostbite's too (`Zombie.setCanBreakDoors`).
        if matches!(self.kind, MobKind::Drowned | MobKind::Frostbite) {
            if self.kind == MobKind::Drowned {
                self.drowned_pre_goals(world, ctx);
            }
            if self.has_door_goal() {
                self.door_goal(world, full, rng, events);
            } else {
                self.door_break = None;
            }
        }
        let enderman = self.kind == MobKind::Enderman;
        if enderman {
            self.enderman_pre_goals(world, rng, events);
        }
        let mut sel = self.goals.sel;
        let mut host = Table { m: self, world, ctx, rng, events, slots, wish: None };
        sel.tick(specs, full, &mut host);
        let wish = host.wish;
        self.goals.sel = sel;
        // v1.2 Track 2b: `ElderGuardian.customServerAiStep` after the
        // goals, and `VexMoveControl`'s facing.
        if matches!(self.kind, MobKind::Guardian | MobKind::ElderGuardian) {
            self.guardian_after_goals(ctx, events);
        }
        if self.kind == MobKind::Vex {
            self.vex_move_control(ctx);
        }
        // v1.2 Track 1: `customServerAiStep`'s spell timer and the ravager's
        // `aiStep` after the goals.
        if raider {
            self.raider_after_goals(world, events);
        }
        // `Enderman.customServerAiStep` after the goals.
        if enderman {
            self.enderman_custom_ai(world, ctx, rng, events);
        }
        // `Blaze.customServerAiStep` after the goals.
        if self.kind == MobKind::Blaze {
            self.blaze_custom_ai(ctx, rng);
            self.blaze_burn_sound(events);
        }
        // R12d: a cube's contact damage (`playerTouch`, `push`); its move
        // control moves it in `cube_tick` (R12e: in liquids too).
        if self.kind.is_cube() {
            self.cube_contact(world, ctx, rng, events);
            return (Some(super::yaw_dir(self.yaw)), 0.0);
        }
        if super::climb_snow::climbs(self.kind) {
            self.was_in_powder_snow = self.in_powder_snow(world);
        }
        // R12e: a drinking witch's speed is gone (`SPEED_MODIFIER_DRINKING`).
        if self.kind == MobKind::Witch && self.drinking_potion() {
            return (None, 0.0);
        }
        if let Some(wish) = wish {
            return wish;
        }
        let running = |g: G| slots.iter().position(|&s| s == g).is_some_and(|i| sel.running(i));
        // R12e: the drowned's walking goals between their full updates.
        if running(G::GoToWater) || running(G::RandomStroll) || running(G::SwimUp) && !self.nav.is_done() {
            let speed = self.zombie_goal_speed();
            return (self.follow_path(world, speed, false), speed);
        }
        // A running table goal (fleeing the sun, avoiding) walks its path.
        if let Some(t) = self.goals.running {
            let e = goals::table(self.kind)[t as usize];
            let speed = match e.goal {
                GoalKind::Avoid(a) => self.goal_speed(
                    if self.goals.avoiding.is_some_and(|(_, at)| at.distance_squared(self.pos) < 49.0) {
                        a.sprint
                    } else {
                        a.walk
                    },
                ),
                _ => self.goal_speed(e.speed),
            };
            return (self.follow_path(world, speed, false), speed);
        }
        // v1.2 Track 2: the iron golem's walking goals.
        if self.kind == MobKind::IronGolem
            && let Some(i) = sel.holder(MOVE)
            && let G::Golem(g) = slots[i]
        {
            return self.golem_walk(world, g);
        }
        // v1.3 Track 2 (MOB-05d): raider movement goals tick on full updates
        // only and follow their active navigation path on intermediate ticks.
        if let Some(i) = sel.holder(MOVE)
            && matches!(slots[i], G::Patrol | G::RaidBanner | G::RaidPathfind | G::RaidVillage)
        {
            return self.raider_move_walk(world, slots[i]);
        }
        // v1.2 Track 2b: the guardian's stroll walks its path as the others.
        if running(G::Stroll) || running(G::Merge) || running(G::TowardsHome) || running(G::Guardian(guardian::STROLL))
        {
            let speed = self.goal_speed(stroll_modifier(self.kind));
            return (self.follow_path(world, speed, false), speed);
        }
        // `MeleeAttackGoal` between its moves keeps walking the path it set.
        (None, 0.0)
    }

    // ------------------------------------------------------------ melee

    /// `MeleeAttackGoal.canUse` (at most every 20 ticks): a living target
    /// with a path to it, or within reach; the spider's also with no
    /// passenger (`!isVehicle()`).
    fn hostile_melee_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) -> bool {
        if matches!(self.kind, MobKind::Spider | MobKind::CaveSpider) && self.head.carrying_mob {
            return false;
        }
        let now = self.goals.ticks;
        if self.hostile_goals().and_then(|h| h.melee_check).is_some_and(|t| now.wrapping_sub(t) < 20) {
            return false;
        }
        self.hostile_goals_mut().melee_check = Some(now);
        let Some((_, v)) = self.hostile_view(ctx) else { return false };
        if !v.alive {
            return false;
        }
        let speed = self.goal_speed(melee_traits(self.kind).0);
        self.walk_to(world, v.pos.floor().as_ivec3(), 0, speed, true)
            || crate::entity::endermite::within_melee(self.pos, self.shape(), v.pos, v.shape)
    }

    /// `MeleeAttackGoal.canContinueToUse`; the spider's `SpiderAttackGoal`
    /// first lets go one time in 100 in bright light, dropping its target.
    fn hostile_melee_can_continue<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        if matches!(self.kind, MobKind::Spider | MobKind::CaveSpider)
            && spider_bright(self, world, ctx)
            && rng.next_int(100) == 0
        {
            self.set_hostile_target(None);
            return false;
        }
        let Some((foe, v)) = self.hostile_view(ctx) else { return false };
        if !v.alive {
            return false;
        }
        if !melee_traits(self.kind).1 {
            return !self.nav.is_done();
        }
        match foe {
            Foe::Player(id) => ctx.players.iter().any(|t| t.id == id && t.targetable),
            Foe::Mob(_) => true,
        }
    }

    /// `MeleeAttackGoal.start`.
    fn hostile_melee_start(&mut self) {
        self.hostile_goals_mut().next_attack = 0;
        self.repath_in = 0;
        self.pathed = None;
    }

    /// `MeleeAttackGoal.stop`: a creative or spectating player target is
    /// dropped; the navigation stops.
    fn hostile_melee_stop(&mut self, ctx: &Ctx) {
        if let Some(Foe::Player(id)) = self.hostile_target()
            && !ctx.players.iter().any(|t| t.id == id && t.targetable)
        {
            self.set_hostile_target(None);
        }
        self.stop_navigation();
    }

    /// `MeleeAttackGoal.tick`, every tick: look at the target, follow it,
    /// and hit when the 20-tick wait is over, within reach and in sight.
    fn hostile_melee_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        let Some((foe, v)) = self.hostile_view(ctx) else { return (None, 0.0) };
        self.set_look_at(v.pos + DVec3::Y * v.eye, head::ATTACK_LOOK, head::ATTACK_LOOK);
        let (modifier, unseen) = melee_traits(self.kind);
        let speed = self.goal_speed(modifier);
        let sees = self.sees_view(world, &v);
        let wish = self.pursue(world, v.pos, speed, sees || unseen, true, rng);
        let h = self.hostile_goals_mut();
        h.next_attack = (h.next_attack - 1).max(0);
        if h.next_attack <= 0 && crate::entity::endermite::within_melee(self.pos, self.shape(), v.pos, v.shape) && sees
        {
            self.hostile_goals_mut().next_attack = melee_interval(self.kind);
            self.attack_cooldown = 1.0;
            // v1.2 Track 2: `IronGolem.doHurtTarget`.
            if self.kind == MobKind::IronGolem {
                self.golem_hit(foe, ctx, rng, events);
                return (wish, speed);
            }
            let dir = (v.pos - self.pos).with_y(0.0).normalize_or(DVec3::X);
            match foe {
                Foe::Player(id) => {
                    if let Some(t) = ctx.players.iter().find(|t| t.id == id) {
                        self.hostile_melee_hit(t, dir, rng, events);
                    }
                }
                Foe::Mob(target) => {
                    self.attack_anim = 0.35;
                    let (damage, _) = self.melee_attack();
                    events.push(EntityEvent::MobHit {
                        target,
                        attacker: self.uid,
                        damage,
                        knockback: dir * 4.0 + DVec3::Y * 2.0,
                        melee: true,
                    });
                }
            }
        }
        (wish, speed)
    }

    // ------------------------------------------------------------ bow

    /// `RangedBowAttackGoal.tick`, every tick: approach until within 15
    /// blocks and seen for 20 ticks, then strafe (changing direction now
    /// and then, backing off inside a quarter of the radius and closing in
    /// past three quarters); draw the bow once the interval is over and
    /// loose it after 20 ticks of drawing while the target is in sight.
    fn bow_tick<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        // v1.2 Track 1: the illusioner's `RangedBowAttackGoal(0.5, 20, 15)`.
        let illusioner = self.kind == MobKind::Illusioner;
        let (interval, modifier) = if illusioner { (20, 0.5) } else { (self.bow_interval_ticks(), 1.0) };
        let Some((foe, v)) = self.hostile_view(ctx) else {
            // The goal does nothing without a target, but the navigation
            // walks on to the path's end, which ends the goal.
            let speed = self.goal_speed(modifier);
            return (self.follow_path(world, speed, true), speed);
        };
        let d2 = self.pos.distance_squared(v.pos);
        let sees = self.sees_view(world, &v);
        let target_eye = v.pos + DVec3::Y * v.eye;
        let mut b = self.hostile_goals().map(|h| h.bow).unwrap_or_default();
        // `LivingEntity.updatingUsingItem` counts the draw before the goals.
        if let Some(d) = &mut b.drawn {
            *d += 1;
        }
        if sees != (b.see_time > 0) {
            b.see_time = 0;
        }
        b.see_time += if sees { 1 } else { -1 };
        let mut wish = (None, 0.0);
        if d2 <= BOW_RADIUS_SQR && b.see_time >= 20 {
            self.stop_navigation();
            b.strafe_time += 1;
        } else {
            // `navigation.moveTo(target, speedModifier)`.
            let speed = self.goal_speed(modifier);
            wish = (self.pursue(world, v.pos, speed, true, true, rng), speed);
            b.strafe_time = -1;
        }
        if b.strafe_time >= 20 {
            if rng.next_f32() < 0.3 {
                b.clockwise = !b.clockwise;
            }
            if rng.next_f32() < 0.3 {
                b.backwards = !b.backwards;
            }
            b.strafe_time = 0;
        }
        if b.strafe_time > -1 {
            if d2 > BOW_RADIUS_SQR * 0.75 {
                b.backwards = false;
            } else if d2 < BOW_RADIUS_SQR * 0.25 {
                b.backwards = true;
            }
            // `MoveControl.strafe(±0.5, ±0.5)` at a quarter of the movement
            // speed, relative to the body, which `lookAt(target, 30, 30)`
            // turns toward the target.
            let to = (v.pos - self.pos).with_y(0.0).normalize_or(DVec3::X);
            let target_yaw = (to.z as f32).atan2(to.x as f32);
            self.yaw = super::turn_toward(self.yaw, target_yaw, 30f32.to_radians());
            let fwd = super::yaw_dir(self.yaw);
            let left = DVec3::new(fwd.z, 0.0, -fwd.x);
            let forward = if b.backwards { -0.5 } else { 0.5 };
            let side = if b.clockwise { 0.5 } else { -0.5 };
            let input = fwd * forward + left * side;
            let speed = crate::entity::path::ground_speed(0.25 * goals::movement_speed(self.kind)) * input.length();
            self.face = Some(self.yaw);
            self.set_ground_strafe(forward as f32, side as f32);
            wish = (Some(input.normalize_or(fwd)), speed);
        }
        self.set_look_at(target_eye, head::ATTACK_LOOK, head::ATTACK_LOOK);
        match b.drawn {
            Some(_) if !sees && b.see_time < -60 => b.drawn = None,
            Some(pull) if sees && pull >= 20 => {
                b.drawn = None;
                if illusioner {
                    self.illusioner_shoot(ctx, rng, events);
                } else {
                    self.loose_arrow(foe, &v, rng, events);
                }
                b.attack_time = interval;
            }
            Some(_) => {}
            None => {
                b.attack_time -= 1;
                if b.attack_time <= 0 && b.see_time >= -60 {
                    b.drawn = Some(0);
                }
            }
        }
        self.hostile_goals_mut().bow = b;
        wish
    }

    /// `AbstractSkeleton.performRangedAttack`, the bow sound. At a player
    /// the shared arrow aims and spreads it (at the aim point the game's
    /// arrows were tuned to). At a mob (R12d) the arrow is Java's whole:
    /// `ProjectileUtil.getMobArrow` puts it at the skeleton's x and z and
    /// its eyes less 0.1; it flies toward the target's x and z and
    /// `getY(1/3)`, lifted by a fifth of the horizontal distance, at 1.6
    /// blocks a tick with `Projectile.shoot`'s spread of the difficulty's
    /// `14 - 4 * id` uncertainty.
    fn loose_arrow(&mut self, foe: Foe, v: &View, rng: &mut Rng, events: &mut Vec<EntityEvent>) {
        let eye = self.look_eye();
        let cause = match self.kind {
            MobKind::Stray => Cause::STRAY_ARROW,
            MobKind::Bogged => Cause::BOGGED_ARROW,
            MobKind::Parched => Cause::PARCHED_ARROW,
            _ => Cause::SKELETON_ARROW,
        };
        self.attack_anim = 0.35;
        match foe {
            Foe::Player(_) => {
                let dir = (v.pos - self.pos).with_y(0.0).normalize_or(DVec3::X);
                events.push(EntityEvent::Shoot {
                    from: eye + dir * 0.5,
                    target: v.pos + DVec3::Y * 1.2,
                    cause,
                    shooter: self.uid,
                });
            }
            Foe::Mob(_) => {
                let (from, vel) = java_mob_arrow(self.pos, eye.y, v, self.difficulty, rng);
                let enchants = self
                    .equipment
                    .main_hand()
                    .filter(|s| s.item == crate::item::Item::BOW)
                    .map_or(Default::default(), |s| s.active_enchants());
                events.push(EntityEvent::MobArrow { from, vel, cause, shooter: self.uid, enchants });
            }
        }
        events.push(EntityEvent::Sound { sound: MobSound::Bow, pos: eye });
    }

    /// Visual use time for the item in the mob's hand.
    pub(crate) fn bow_draw_ticks(&self) -> Option<u32> {
        self.hostile_goals()?.bow.drawn
    }

    /// v1.14: a guest's skeleton draws its bow with the host's.
    pub(crate) fn show_bow_draw(&mut self, ticks: Option<u32>) {
        if self.bow_draw_ticks() != ticks {
            self.hostile_goals_mut().bow.drawn = ticks;
        }
    }

    /// Whether the skeleton is drawing its bow (`isUsingItem`).
    #[cfg(test)]
    pub(crate) fn drawing_bow(&self) -> bool {
        self.bow_draw_ticks().is_some()
    }

    // ------------------------------------------------------------ swell, leap

    /// `SwellGoal.tick`: swell toward a living target within 7 blocks in
    /// sight, else shrink.
    fn swell_tick<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) {
        let held = self.hostile_goals().and_then(|h| h.swell_target);
        let view = held.and_then(|foe| match foe {
            Foe::Player(id) => ctx.players.iter().find(|t| t.id == id).map(player_view),
            Foe::Mob(_) => self.hostile_view(ctx).filter(|(f, _)| *f == foe).map(|(_, v)| v),
        });
        self.swelling = match view {
            Some(v) if v.alive => self.pos.distance_squared(v.pos) <= 49.0 && self.sees_view(world, &v),
            _ => false,
        };
    }

    /// `LeapAtTargetGoal.canUse`.
    fn leap_can_use(&self, ctx: &Ctx, rng: &mut Rng) -> bool {
        if self.head.carrying_mob {
            return false;
        }
        let Some((_, v)) = self.hostile_view(ctx) else { return false };
        let d = self.pos.distance_squared(v.pos);
        (4.0..=16.0).contains(&d) && self.on_ground && rng.next_int(reduced(5) as u32) == 0
    }

    /// `LeapAtTargetGoal.start`: 0.4 a tick toward the target plus a fifth
    /// of the motion, and 0.4 up.
    fn leap_start(&mut self, ctx: &Ctx) {
        let Some((_, v)) = self.hostile_view(ctx) else { return };
        let tick = crate::knockback::TICK_RATE;
        let mut d = DVec3::new(v.pos.x - self.pos.x, 0.0, v.pos.z - self.pos.z);
        if d.length_squared() > 1.0e-7 {
            d = d.normalize() * 0.4 + self.vel / tick * 0.2;
        }
        self.vel = DVec3::new(d.x, f64::from(super::chase::LEAP_Y), d.z) * tick;
        self.on_ground = false;
    }

    /// `RestrictSunGoal.canUse`: `isBrightOutside`, nothing on its head, a
    /// ground navigation.
    fn restrict_sun_can_use(&self, ctx: &Ctx) -> bool {
        ctx.bright_for_goals()
            && self.equipment.get(crate::entity::equipment::Slot::Head).is_none()
            && self.kind.walks_paths()
    }

    /// `WaterAvoidingRandomStrollGoal.canUse` on these tables.
    fn hostile_stroll_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        self.ai == Ai::Idle
            && !self.head.carrying_mob
            && self.idle < 5.0
            && rng.next_int(reduced(self.kind.stroll_interval() as i32) as u32) == 0
            && self.try_stroll(world, ctx, rng)
    }
}

impl Mob {
    /// `SilverfishMergeWithStoneGoal.canUse` once the entity pass's merge
    /// roll didn't merge: no target, its path done, then
    /// `RandomStrollGoal(1.0, 10).canUse` (one in `reducedTickDelay(10)`).
    fn merge_stroll_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        self.hostile_target().is_none()
            && self.nav.is_done()
            && self.ai == Ai::Idle
            && self.idle < 5.0
            && rng.next_int(reduced(10) as u32) == 0
            && self.try_stroll(world, ctx, rng)
    }
}

/// R12d: `Level.isBrightOutside` checks fixed time independently of clocks.
pub(crate) fn bright_outside(ctx: &Ctx) -> bool {
    ctx.dimension.is_bright_outside(ctx.spawn_light.sky_darken)
}

/// `SpiderTargetGoal` and `SpiderAttackGoal`: the spider's
/// `getLightLevelDependentMagicValue() >= 0.5` (R12d: the light at its
/// eyes' block, not the daylight).
fn spider_bright<W: MobWorld + ?Sized>(m: &Mob, world: &W, ctx: &Ctx) -> bool {
    m.light_magic_value(world, ctx) >= 0.5
}

impl Mob {
    /// v1.0 second gap round R12d: `Entity.getLightLevelDependentMagicValue`:
    /// `LevelReader.getLightLevelDependentMagicValue` at the block holding
    /// `(x, eyeY, z)`, 0 where its chunk isn't loaded: the raw brightness
    /// (sky light less `skyDarken`, or block light, whichever is higher)
    /// over 15, curved by `v / (4 - 3v)` and lifted by the dimension's
    /// `ambient_light`.
    pub(crate) fn light_magic_value<W: MobWorld + ?Sized>(&self, world: &W, ctx: &Ctx) -> f32 {
        let at = DVec3::new(self.pos.x, self.look_eye().y, self.pos.z).floor().as_ivec3();
        if !world.loaded(at) {
            return 0.0;
        }
        let sky = world.sky_light_level(at).unwrap_or(0).saturating_sub(ctx.spawn_light.sky_darken);
        let raw = sky.max(world.block_light(at));
        crate::entity::shadow::brightness(raw, ctx.dimension.ambient_light())
    }
}

/// The goal table as the selector's host.
struct Table<'a, W: MobWorld + ?Sized> {
    m: &'a mut Mob,
    world: &'a W,
    ctx: &'a Ctx,
    rng: &'a mut Rng,
    events: &'a mut Vec<EntityEvent>,
    slots: &'static [G],
    wish: Option<(Option<DVec3>, f64)>,
}

impl<W: MobWorld + ?Sized> Table<'_, W> {
    fn entry(&self, t: u8) -> goals::Entry {
        goals::table(self.m.kind)[t as usize]
    }
}

impl<W: MobWorld + ?Sized> Host for Table<'_, W> {
    fn can_use(&mut self, goal: usize) -> bool {
        let (world, ctx) = (self.world, self.ctx);
        match self.slots[goal] {
            G::Float => self.m.float_can_use(world),
            G::RestrictSun => self.m.restrict_sun_can_use(ctx),
            G::Table(t) => {
                let e = self.entry(t);
                self.m.goal_can_use(world, ctx, self.rng, e)
            }
            // `SwellGoal.canUse`: swelling, or a living target within 3 blocks.
            G::Swell => {
                self.m.swelling
                    || self
                        .m
                        .hostile_view(ctx)
                        .is_some_and(|(_, v)| v.alive && self.m.pos.distance_squared(v.pos) < 9.0)
            }
            G::Leap => self.m.leap_can_use(ctx, self.rng),
            G::Melee => {
                // `reassessWeaponGoal` registers the skeleton's melee goal
                // only without a bow (the wither skeleton's too).
                if skeleton(self.m.kind) && self.m.holds_bow() {
                    return false;
                }
                // R12e: `DrownedAttackGoal`: `okTarget` too.
                if self.m.kind == MobKind::Drowned && !self.m.drowned_ok_target(ctx) {
                    return false;
                }
                self.m.hostile_melee_can_use(world, ctx)
            }
            G::Stroll => self.m.hostile_stroll_can_use(world, ctx, self.rng),
            G::Look => self.m.look_slot_can_use(world, ctx, self.rng, 0),
            G::RandomLook => self.m.look_slot_can_use(world, ctx, self.rng, 1),
            // `RangedBowAttackGoal.canUse`: a target, holding a bow.
            G::Bow => self.m.hostile_target().is_some() && self.m.holds_bow(),
            G::Climb => self.m.climb_snow_can_use(world),
            G::Wake => self.m.silverfish.as_ref().is_some_and(|s| s.look_for_friends > 0),
            G::Merge => self.m.merge_stroll_can_use(world, ctx, self.rng),
            G::Freeze => self.m.freeze_can_use(world, ctx),
            G::LeaveBlock => self.m.carry_goal_can_use(self.rng, true),
            G::TakeBlock => self.m.carry_goal_can_use(self.rng, false),
            G::CubeFloat => self.m.cube_float_can_use(world),
            G::CubeDirection => self.m.cube_random_direction_can_use(world),
            // `CubeMobKeepOnJumpingGoal.canUse`: not riding.
            G::CubeJumping => self.m.riding.is_none(),
            G::CubeAttack => self.m.cube_attack_can_use(ctx),
            G::BlazeAttack => self.m.blaze_attack_can_use(ctx),
            G::TowardsHome => self.m.towards_home_can_use(world, ctx, self.rng),
            G::GhastFloat => self.m.ghast_float_can_use(),
            // `GhastLookGoal.canUse`: always.
            G::GhastLook => true,
            // `GhastShootFireballGoal.canUse`: a target.
            G::GhastShoot => self.m.hostile_target().is_some(),
            G::Egg => self.m.egg_can_use(world, self.rng),
            G::GoToWater => self.m.drowned_water_can_use(world, ctx, self.rng),
            G::Trident => self.m.trident_can_use(ctx),
            G::IceBall => self.m.ice_ball_can_use(world, ctx),
            G::GoToBeach => self.m.beach_can_use(world, ctx, self.rng),
            G::SwimUp => self.m.swim_up_can_use(world, ctx),
            G::RandomStroll => self.m.drowned_stroll_can_use(world, ctx, self.rng),
            G::Patrol => self.m.patrol_can_use(),
            G::RaidBanner => self.m.raid_banner_can_use(),
            G::RaidPathfind => self.m.raid_pathfind_can_use(),
            G::RaidVillage => self.m.raid_village_can_use(),
            G::Celebrate => self.m.celebrate_can_use(),
            G::WitchRanged => self.m.witch_ranged_can_use(ctx),
            G::LookMob => self.m.look_slot_can_use(world, ctx, self.rng, 1),
            G::BreakDoor => self.m.break_door_can_use(world, self.rng),
            G::OpenDoor => self.m.open_door_can_use(world),
            G::HoldGround => self.m.hold_ground_can_use(),
            G::Crossbow => self.m.crossbow_can_use(ctx),
            G::CastSpell => self.m.casting_can_use(),
            G::UseSpell(k) => self.m.spell_can_use(k, ctx, self.rng),
            G::Golem(g) => self.m.golem_can_use(world, ctx, self.rng, g),
            G::Sulfur(g) => self.m.sulfur_goal_can_use(g, ctx),
            G::LookSlot(i) => self.m.look_slot_can_use(world, ctx, self.rng, i),
            G::Guardian(g) => self.m.guardian_can_use(world, ctx, self.rng, g),
            G::Vex(g) => self.m.vex_can_use(ctx, self.rng, g),
            G::Shulker(g) => self.m.shulker_goal_can_use(world, ctx, self.rng, g),
            G::Wither(g) => self.m.wither_goal_can_use(world, ctx, self.rng, g),
        }
    }

    fn can_continue(&mut self, goal: usize) -> bool {
        let (world, ctx) = (self.world, self.ctx);
        match self.slots[goal] {
            G::Float => self.m.float_can_use(world),
            G::RestrictSun => self.m.restrict_sun_can_use(ctx),
            G::Table(t) => {
                let e = self.entry(t);
                self.m.goal_can_continue(world, ctx, e)
            }
            G::Swell => self.can_use(goal),
            // `LeapAtTargetGoal.canContinueToUse`: until it lands.
            G::Leap => !self.m.on_ground,
            G::Melee => {
                if skeleton(self.m.kind) && self.m.holds_bow() {
                    return false;
                }
                if self.m.kind == MobKind::Drowned && !self.m.drowned_ok_target(ctx) {
                    return false;
                }
                self.m.hostile_melee_can_continue(world, ctx, self.rng)
            }
            // `RandomStrollGoal.canContinueToUse`: the path runs.
            G::Stroll => self.m.ai == Ai::Wander && self.m.path_move,
            G::Look => self.m.look_slot_can_continue(ctx, 0),
            G::RandomLook => self.m.look_slot_can_continue(ctx, 1),
            // `(canUse() || !navigation.isDone()) && isHoldingBow()`.
            G::Bow => (self.m.hostile_target().is_some() || !self.m.nav.is_done()) && self.m.holds_bow(),
            G::Climb => self.m.climb_snow_can_use(world),
            G::Wake => self.m.silverfish.as_ref().is_some_and(|s| s.look_for_friends > 0),
            // The stroll's `canContinueToUse`: the path runs.
            G::Merge => self.m.ai == Ai::Wander && self.m.path_move,
            // `Goal.canContinueToUse`: `canUse()` again (the carry goals
            // roll again, so they run about one update).
            G::Freeze | G::LeaveBlock | G::TakeBlock => self.can_use(goal),
            G::CubeFloat | G::CubeDirection | G::CubeJumping => self.can_use(goal),
            G::CubeAttack => self.m.cube_attack_can_continue(ctx),
            G::BlazeAttack | G::GhastLook | G::GhastShoot => self.can_use(goal),
            // `MoveTowardsRestrictionGoal.canContinueToUse`: the path runs.
            G::TowardsHome => !self.m.nav.is_done(),
            // `RandomFloatAroundGoal.canContinueToUse`: false.
            G::GhastFloat => false,
            G::Egg => self.m.egg_can_continue(world),
            // `DrownedGoToWaterGoal.canContinueToUse`: the path runs.
            G::GoToWater => !self.m.nav.is_done(),
            G::Trident => self.m.trident_can_continue(ctx),
            G::IceBall => self.m.ice_ball_can_continue(world, ctx),
            G::GoToBeach => self.m.beach_can_continue(world),
            G::SwimUp => self.m.swim_up_can_continue(world, ctx),
            G::RandomStroll => self.m.ai == Ai::Wander && self.m.path_move,
            G::Patrol | G::RaidBanner | G::RaidPathfind | G::RaidVillage | G::Celebrate => self.can_use(goal),
            G::WitchRanged => self.m.witch_ranged_can_continue(ctx),
            G::LookMob => self.m.look_slot_can_continue(ctx, 1),
            G::BreakDoor => self.m.break_door_can_continue(world),
            // `OpenDoorGoal(raider, false).canContinueToUse`: `closeDoor` is
            // false.
            G::OpenDoor => false,
            G::HoldGround => self.m.hold_ground_can_use(),
            G::Crossbow => self.m.crossbow_can_use(ctx),
            G::CastSpell => self.m.casting_can_use(),
            G::UseSpell(k) => self.m.spell_can_continue(k, ctx),
            G::Golem(g) => self.m.golem_can_continue(ctx, g),
            G::Sulfur(g) => self.m.sulfur_goal_can_use(g, ctx),
            G::LookSlot(i) => self.m.look_slot_can_continue(ctx, i),
            G::Guardian(g) => self.m.guardian_can_continue(ctx, g),
            G::Vex(g) => self.m.vex_can_continue(ctx, g),
            G::Shulker(g) => self.m.shulker_goal_can_continue(ctx, g),
            G::Wither(g) => self.m.wither_goal_can_continue(ctx, g),
        }
    }

    fn start(&mut self, goal: usize) {
        match self.slots[goal] {
            G::Float | G::Look | G::RandomLook => {}
            // `RestrictSunGoal.start`: `setAvoidSun(true)`.
            G::RestrictSun => self.m.nav.avoid_sun = true,
            G::Table(t) => {
                let e = self.entry(t);
                self.m.goals.running = Some(t);
                self.m.goal_start(self.world, self.rng, e);
            }
            G::Swell => {
                self.m.stop_navigation();
                let target = self.m.hostile_target();
                self.m.hostile_goals_mut().swell_target = target;
            }
            G::Leap => self.m.leap_start(self.ctx),
            G::Melee => self.m.hostile_melee_start(),
            G::Stroll | G::Merge => self.m.path_move = true,
            G::Bow | G::Climb | G::Wake | G::LeaveBlock | G::TakeBlock => {}
            // `EndermanFreezeWhenLookedAt.start`: the navigation stops.
            G::Freeze => self.m.stop_navigation(),
            G::CubeAttack => self.m.cube_attack_start(),
            G::CubeFloat | G::CubeDirection | G::CubeJumping => {}
            G::BlazeAttack => self.m.blaze_attack_start(),
            G::TowardsHome => self.m.path_move = true,
            G::GhastFloat => self.m.ghast_float(self.rng),
            G::GhastLook => {}
            G::GhastShoot => self.m.ghast_shoot_start(),
            G::Egg => self.m.egg_start(self.world, self.rng),
            G::GoToWater => self.m.drowned_water_start(self.world),
            G::Trident => self.m.trident_start(),
            G::IceBall => self.m.ice_ball_start(),
            G::GoToBeach => self.m.beach_start(self.world, self.rng),
            G::SwimUp => self.m.swim_up_start(),
            G::RandomStroll => self.m.path_move = true,
            G::Patrol | G::RaidBanner | G::RaidPathfind | G::RaidVillage | G::WitchRanged => {}
            G::Celebrate => {
                if let Some(s) = self.m.illager.as_mut() {
                    s.raider.celebrating = true;
                }
            }
            G::LookMob | G::Crossbow => {}
            G::BreakDoor => self.m.break_door_start(),
            G::OpenDoor => self.m.open_door_start(self.world, self.events),
            G::HoldGround => self.m.hold_ground_start(),
            // `SpellcasterCastingSpellGoal.start`: the navigation stops.
            G::CastSpell => self.m.stop_navigation(),
            G::UseSpell(k) => self.m.spell_start(k, self.ctx, self.events),
            G::Golem(g) => self.m.golem_start(self.world, g),
            G::Sulfur(_) => {}
            G::LookSlot(_) => {}
            G::Guardian(g) => self.m.guardian_start(self.world, self.ctx, g),
            G::Vex(g) => self.m.vex_start(self.ctx, g, self.events),
            G::Shulker(g) => self.m.shulker_goal_start(self.rng, g, self.events),
            G::Wither(g) => self.m.wither_goal_start(self.world, g),
        }
        // v1.2 Track 1: `MeleeAttackGoal.start` and
        // `RangedBowAttackGoal.start`: `setAggressive(true)`.
        if matches!(self.slots[goal], G::Melee | G::Bow) {
            self.m.set_raider_aggressive(true);
        }
    }

    fn stop(&mut self, goal: usize) {
        match self.slots[goal] {
            G::Float | G::Leap | G::Climb | G::Wake | G::Freeze | G::LeaveBlock | G::TakeBlock => {}
            G::CubeFloat | G::CubeDirection | G::CubeJumping | G::CubeAttack => {}
            G::GhastFloat | G::GhastLook => {}
            G::GoToWater | G::GoToBeach | G::Patrol | G::RaidBanner | G::RaidPathfind => {}
            G::Celebrate => {
                if let Some(s) = self.m.illager.as_mut() {
                    s.raider.celebrating = false;
                }
            }
            G::Egg => {
                self.m.egg_stop();
                self.m.stop_navigation();
            }
            G::Trident => self.m.trident_stop(),
            G::IceBall => self.m.ice_ball_stop(),
            G::SwimUp => self.m.swim_up_stop(),
            G::RaidVillage => self.m.stop_village_walk(),
            G::WitchRanged => self.m.witch_ranged_stop(),
            G::Golem(g) => self.m.golem_stop(g),
            G::Sulfur(g) => self.m.sulfur_goal_stop(g),
            G::LookSlot(i) => self.m.look_slot_stop(i),
            G::Guardian(g) => self.m.guardian_stop(g),
            G::Vex(g) => self.m.vex_stop(g),
            G::Shulker(g) => self.m.shulker_goal_stop(g, self.events),
            G::Wither(g) => self.m.wither_goal_stop(g),
            G::RandomStroll => {
                self.m.path_move = false;
                if self.m.ai == Ai::Wander {
                    self.m.ai = Ai::Idle;
                    self.m.ai_timer = 0.0;
                }
                self.m.nav.stop();
            }
            G::BlazeAttack => self.m.blaze_attack_stop(),
            G::GhastShoot => self.m.ghast_shoot_stop(),
            G::TowardsHome => {
                self.m.path_move = false;
                self.m.nav.stop();
            }
            G::RestrictSun => self.m.nav.avoid_sun = false,
            G::Table(t) => {
                let e = self.entry(t);
                if self.m.goals.running == Some(t) {
                    self.m.goals.running = None;
                }
                self.m.stop_table_goal(e.goal);
            }
            G::Swell => self.m.hostile_goals_mut().swell_target = None,
            G::Melee => self.m.hostile_melee_stop(self.ctx),
            G::Stroll | G::Merge => {
                self.m.path_move = false;
                if self.m.ai == Ai::Wander {
                    self.m.ai = Ai::Idle;
                    self.m.ai_timer = 0.0;
                }
                self.m.nav.stop();
            }
            G::Look => self.m.look_slot_stop(0),
            G::RandomLook => self.m.look_slot_stop(1),
            // `RangedBowAttackGoal.stop`: `seeTime = 0`, `attackTime = -1`,
            // `stopUsingItem`.
            G::Bow => {
                let b = &mut self.m.hostile_goals_mut().bow;
                b.see_time = 0;
                b.attack_time = -1;
                b.drawn = None;
            }
            G::LookMob => self.m.look_slot_stop(1),
            G::BreakDoor => self.m.break_door_stop(),
            G::OpenDoor => self.m.open_door_stop(self.world, self.events),
            G::HoldGround => self.m.hold_ground_stop(),
            G::Crossbow => self.m.crossbow_stop(),
            G::CastSpell => self.m.casting_stop(),
            G::UseSpell(k) => self.m.spell_stop(k),
        }
        // v1.2 Track 1: `MeleeAttackGoal.stop` and `RangedBowAttackGoal.stop`:
        // `setAggressive(false)`.
        if matches!(self.slots[goal], G::Melee | G::Bow) {
            self.m.set_raider_aggressive(false);
        }
    }

    fn tick(&mut self, goal: usize) {
        let (world, ctx) = (self.world, self.ctx);
        match self.slots[goal] {
            G::Float => {
                // `FloatGoal.tick`: jump 4 ticks in 5 (`getRandom().nextFloat() < 0.8F`).
                if self.rng.next_f32() < 0.8 {
                    self.m.jump = true;
                }
            }
            G::RestrictSun | G::Leap | G::Stroll | G::Wake | G::Merge => {}
            // `ClimbOnTopOfPowderSnowGoal.tick`: jump.
            G::Climb => self.m.jump = true,
            G::Table(t) => {
                let e = self.entry(t);
                self.m.goal_tick(world, ctx, self.rng, e);
            }
            G::Swell => self.m.swell_tick(world, ctx),
            // v1.2 Track 1: the vindicator's and ravager's attack lands
            // their weapon's hit (`illager::melee_hit`).
            G::Melee if raider_kind(self.m.kind) => {
                let mut next = self.m.hostile_goals().map_or(0, |h| h.next_attack);
                self.wish = Some(self.m.raider_melee_tick(world, ctx, &mut next, self.rng, self.events));
                self.m.hostile_goals_mut().next_attack = next;
            }
            G::Melee => self.wish = Some(self.m.hostile_melee_tick(world, ctx, self.rng, self.events)),
            G::Look => self.m.look_slot_tick(ctx, 0),
            G::RandomLook => self.m.look_slot_tick(ctx, 1),
            G::Bow => self.wish = Some(self.m.bow_tick(world, ctx, self.rng, self.events)),
            G::Freeze => self.m.freeze_tick(ctx),
            G::LeaveBlock => {
                // `level.getEntities(enderman, unitCube(pos)).isEmpty()`:
                // players and the entities the entity pass found near it.
                let boxes = self.m.hostile_goals().map(|h| h.nearby_boxes.clone()).unwrap_or_default();
                let occupied = |cell: glam::IVec3| {
                    let (lo, hi) = (cell.as_dvec3(), cell.as_dvec3() + DVec3::ONE);
                    let overlaps = |a: DVec3, b: DVec3| a.cmplt(hi).all() && b.cmpgt(lo).all();
                    ctx.players.iter().filter(|t| t.alive).any(|t| {
                        let half = DVec3::new(t.shape.half_width, 0.0, t.shape.half_width);
                        overlaps(t.pos - half, t.pos + half + DVec3::Y * t.shape.height)
                    }) || boxes.iter().any(|&(a, b)| overlaps(a, b))
                };
                self.m.leave_block_tick(world, self.rng, &occupied, self.events);
            }
            G::TakeBlock => self.m.take_block_tick(world, self.rng, self.events),
            G::CubeFloat => self.m.cube_float_tick(self.rng),
            G::CubeDirection => self.m.cube_random_direction_tick(self.rng),
            G::CubeJumping => self.m.cube_keep_jumping_tick(),
            G::CubeAttack => self.m.cube_attack_tick(ctx),
            G::BlazeAttack => self.wish = Some(self.m.blaze_attack_tick(world, ctx, self.rng, self.events)),
            G::TowardsHome | G::GhastFloat => {}
            G::GhastLook => self.m.ghast_look_tick(ctx),
            G::GhastShoot => self.m.ghast_shoot_tick(world, ctx, self.events),
            G::Egg => self.wish = Some(self.m.egg_tick(world, self.rng, self.events)),
            G::Trident => self.wish = Some(self.m.trident_tick(world, ctx, self.rng, self.events)),
            G::IceBall => self.wish = Some(self.m.ice_ball_tick(world, ctx, self.rng, self.events)),
            G::GoToBeach => self.wish = Some(self.m.beach_tick(world)),
            G::SwimUp => self.m.swim_up_tick(world, ctx, self.rng),
            G::GoToWater | G::RandomStroll => {}
            G::Patrol => self.wish = Some(self.m.patrol_tick(world, self.rng)),
            G::RaidBanner => self.wish = Some(self.m.raid_banner_tick(world, self.rng)),
            G::RaidPathfind => self.wish = Some(self.m.raid_pathfind_tick(world, ctx, self.rng)),
            G::RaidVillage => self.wish = Some(self.m.raid_village_tick(world, ctx, self.rng)),
            G::Celebrate => self.m.celebrate_tick(self.rng, self.events),
            G::WitchRanged => self.wish = Some(self.m.witch_ranged_tick(world, ctx, self.rng, self.events)),
            G::LookMob => self.m.look_slot_tick(ctx, 1),
            G::BreakDoor => {
                self.m.break_door_tick(self.rng, self.events);
                self.wish = Some((None, 0.0));
            }
            G::OpenDoor => {}
            G::HoldGround => {
                self.m.hold_ground_tick(ctx, self.rng, self.events);
                self.wish = Some((None, 0.0));
            }
            G::Crossbow => self.wish = Some(self.m.crossbow_tick(world, ctx, self.rng, self.events)),
            G::CastSpell => self.m.casting_tick(ctx),
            G::UseSpell(k) => self.m.spell_tick(k, world, ctx, self.events),
            G::Golem(g) => self.m.golem_tick(g),
            G::Sulfur(g) => self.m.sulfur_goal_tick(g, ctx),
            G::LookSlot(i) => self.m.look_slot_tick(ctx, i),
            G::Guardian(g) => {
                if let Some(wish) = self.m.guardian_goal_tick(world, ctx, g, self.events) {
                    self.wish = Some(wish);
                }
            }
            G::Vex(g) => self.m.vex_tick(world, ctx, self.rng, g, self.events),
            G::Shulker(g) => self.m.shulker_goal_tick(ctx, self.rng, g),
            G::Wither(g) => self.m.wither_goal_tick(world, ctx, self.rng, g),
        }
    }
}

// ------------------------------------------------------------------ targets

/// The target selector's goals for one mob.
struct Targets<'a, W: MobWorld + ?Sized> {
    m: &'a mut Mob,
    world: &'a W,
    ctx: &'a Ctx,
    rng: &'a mut Rng,
    cands: &'a [Cand],
    slots: &'static [T],
    universal_anger: bool,
    /// v1.2 Track 2b: a vex's owner's `getTarget` (`VexCopyOwnerTargetGoal`).
    owner_target: Option<Foe>,
    /// v1.10 Track 3: the mob's own scoreboard team (`getTeam`).
    team: Option<u16>,
}

impl<W: MobWorld + ?Sized> Targets<'_, W> {
    fn view_of(&self, foe: Foe) -> Option<View> {
        match foe {
            Foe::Player(id) => self.ctx.players.iter().find(|t| t.id == id).map(player_view),
            Foe::Mob(uid) => self.cands.iter().find(|c| c.uid == uid).map(|c| c.view),
        }
    }

    /// `Mob.canAttack`: a living target, never a creative or spectating
    /// player (`EntitySelector.ATTACK_ALLOWED`).
    fn can_attack(&self, foe: Foe) -> bool {
        // v1.2 Track 2: `IronGolem.canAttack`: no creeper, and no player for
        // a golem a player built.
        let golem = self.m.kind == MobKind::IronGolem;
        match foe {
            Foe::Player(id) => {
                self.m.golem_may_attack_players()
                    && self.ctx.players.iter().any(|t| t.id == id && t.alive && t.targetable)
            }
            Foe::Mob(uid) => {
                uid != self.m.uid
                    && self.cands.iter().any(|c| {
                        c.uid == uid
                            && c.view.alive
                            // v1.2 Track 1: `AbstractIllager.canAttack` refuses
                            // baby villagers; `Mob.canAttack` refuses ghasts.
                            && !(crate::entity::illager::is_illager(self.m.kind) && c.baby && drowned::villager(c.kind))
                            && !(raider_kind(self.m.kind) && c.kind == MobKind::Ghast)
                            // v1.2 Track 2: `IronGolem.canAttack`: no creeper.
                            && !(golem && c.kind == MobKind::Creeper)
                            // v1.2 Track 2b: `Mob.canAttack` refuses ghasts.
                            && !(track_2b(self.m.kind) && c.kind == MobKind::Ghast)
                    })
            }
        }
    }

    /// v1.10 Track 3: the target's scoreboard team (`getTeam`).
    fn team_of(&self, foe: Foe) -> Option<u16> {
        match foe {
            Foe::Player(id) => self.ctx.players.iter().find(|t| t.id == id).and_then(|t| t.team).map(|(i, _)| i),
            Foe::Mob(uid) => self.cands.iter().find(|c| c.uid == uid).and_then(|c| c.team),
        }
    }

    /// v1.10 Track 3: `Entity.isAlliedTo`: the mob and the target on the
    /// same scoreboard team (`TargetingConditions.test`'s `forCombat`
    /// check, and `TargetGoal.canContinueToUse`'s).
    fn allied(&self, foe: Foe) -> bool {
        self.team.is_some() && self.team_of(foe) == self.team
    }

    /// `TargetingConditions.forCombat` with `range` (a player's scaled by
    /// its visibility) and line of sight unless ignored.
    fn conditions(&self, foe: Foe, range: Option<f64>, sight: bool) -> bool {
        if !self.can_attack(foe) || self.allied(foe) {
            return false;
        }
        let Some(v) = self.view_of(foe) else { return false };
        if let Some(r) = range {
            let r = match foe {
                Foe::Player(id) => {
                    self.ctx.players.iter().find(|t| t.id == id).map_or(r, |t| t.detection_range_for(r, self.m.kind))
                }
                Foe::Mob(_) => r,
            };
            if self.m.pos.distance_squared(v.pos) > r * r {
                return false;
            }
        }
        !sight || self.m.sees_view(self.world, &v)
    }

    /// The nearest match to the mob's eyes (`getNearestEntity` /
    /// `getNearestPlayer`) under `forCombat().range(followRange)`.
    fn nearest(&self, slot: T) -> Option<Foe> {
        let eye = self.m.look_eye();
        let range = self.m.follow_range();
        // v1.2 Track 1: the Johnny goal searches `LivingEntity`, players and
        // mobs together: the nearest of each, then the nearer.
        if slot == T::Johnny {
            let player = self.nearest(T::Players);
            let mob = self
                .cands
                .iter()
                .filter(|c| johnny_attackable(c.kind))
                .filter(|c| {
                    (c.view.pos - self.m.pos).abs().max_element() <= range
                        && self.conditions(Foe::Mob(c.uid), Some(range), true)
                })
                .min_by(|a, b| a.view.pos.distance_squared(eye).total_cmp(&b.view.pos.distance_squared(eye)));
            let player_d = player.and_then(|f| self.view_of(f)).map(|v| v.pos.distance_squared(eye));
            return match (player, mob) {
                (Some(p), Some(m)) if player_d.is_some_and(|d| d <= m.view.pos.distance_squared(eye)) => Some(p),
                (_, Some(m)) => Some(Foe::Mob(m.uid)),
                (p, None) => p,
            };
        }
        // v1.2 Track 2b: the guardian's and the wither's `LivingEntity`
        // goals: the nearest of the players and the mobs their selectors
        // take (`GuardianAttackSelector`: squid, glow squid and axolotls
        // more than 3 blocks away; `LIVING_ENTITY_SELECTOR`: anything not
        // `#wither_friends`), then the nearer.
        if matches!(slot, T::GuardianPrey | T::WitherLiving) {
            let pos = self.m.pos;
            let far = |p: DVec3| slot != T::GuardianPrey || p.distance_squared(pos) > 9.0;
            let player = self
                .ctx
                .players
                .iter()
                .filter(|t| far(t.pos))
                .filter(|t| self.conditions(Foe::Player(t.id), Some(range), true))
                .min_by(|a, b| a.pos.distance_squared(eye).total_cmp(&b.pos.distance_squared(eye)));
            let mob = self
                .cands
                .iter()
                .filter(|c| match slot {
                    T::GuardianPrey => matches!(c.kind, MobKind::Squid | MobKind::GlowSquid | MobKind::Axolotl),
                    _ => !crate::entity::wither::friend(c.kind),
                })
                .filter(|c| far(c.view.pos))
                .filter(|c| {
                    (c.view.pos - self.m.pos).abs().max_element() <= range
                        && self.conditions(Foe::Mob(c.uid), Some(range), true)
                })
                .min_by(|a, b| a.view.pos.distance_squared(eye).total_cmp(&b.view.pos.distance_squared(eye)));
            return match (player, mob) {
                (Some(p), Some(m)) if p.pos.distance_squared(eye) <= m.view.pos.distance_squared(eye) => {
                    Some(Foe::Player(p.id))
                }
                (_, Some(m)) => Some(Foe::Mob(m.uid)),
                (p, None) => p.map(|t| Foe::Player(t.id)),
            };
        }
        // v1.2 Track 2: the golem's player goal with `isAngryAt`.
        if slot == T::AngryPlayers {
            return self
                .ctx
                .players
                .iter()
                .filter(|t| self.m.golem_angry_at(t, self.universal_anger))
                .filter(|t| self.conditions(Foe::Player(t.id), Some(range), true))
                .min_by(|a, b| a.pos.distance_squared(eye).total_cmp(&b.pos.distance_squared(eye)))
                .map(|t| Foe::Player(t.id));
        }
        if matches!(slot, T::Players | T::WitchPlayers) {
            // R12d: the slimes', magma cubes' and ghasts' player predicate:
            // within 4 blocks up or down.
            let level = matches!(self.m.kind, MobKind::Slime | MobKind::MagmaCube | MobKind::Ghast);
            // R12e: the drowned's `okTarget`: by day only a player in water.
            let ok = |t: &Target| self.m.kind != MobKind::Drowned || !bright_outside(self.ctx) || t.in_water;
            let y = self.m.pos.y;
            return self
                .ctx
                .players
                .iter()
                .filter(|t| !level || (t.pos.y - y).abs() <= 4.0)
                .filter(|t| ok(t))
                .filter(|t| self.conditions(Foe::Player(t.id), Some(range), true))
                .min_by(|a, b| a.pos.distance_squared(eye).total_cmp(&b.pos.distance_squared(eye)))
                .map(|t| Foe::Player(t.id));
        }
        self.cands
            .iter()
            .filter(|c| match slot {
                T::Golems => c.kind == MobKind::IronGolem,
                // `Turtle.BABY_ON_LAND_SELECTOR`.
                T::BabyTurtles => c.kind == MobKind::Turtle && c.baby && !c.in_water,
                T::Piglins => matches!(c.kind, MobKind::Piglin | MobKind::PiglinBrute),
                T::Endermites => c.kind == MobKind::Endermite,
                // v1.2 Track 1: the ravager's selector takes no babies
                // (nor can an illager attack them, [`Self::can_attack`]).
                T::Villagers => drowned::villager(c.kind) && !(self.m.kind == MobKind::Ravager && c.baby),
                T::Axolotls => c.kind == MobKind::Axolotl,
                // `Raider`, with the witch's selector: in an active raid,
                // not a witch.
                T::HealRaider => crate::entity::illager::is_raider(c.kind) && c.kind != MobKind::Witch,
                // v1.2 Track 2: `target instanceof Enemy && !(target
                // instanceof Creeper)`.
                T::GolemEnemies => super::snow_golem::enemy(c.kind) && c.kind != MobKind::Creeper,
                // v1.10 Track 3: `ShulkerDefenseAttackGoal`'s `Enemy`.
                T::ShulkerDefense => super::snow_golem::enemy(c.kind),
                _ => false,
            })
            .filter(|c| {
                // v1.10 Track 3: `ShulkerDefenseAttackGoal.getTargetSearchArea`:
                // only 4 blocks along the axis of the face it is attached to.
                if slot == T::ShulkerDefense {
                    let reach = shulker_defense_reach(self.m, range);
                    return (c.view.pos - self.m.pos).abs().cmple(reach).all()
                        && self.conditions(Foe::Mob(c.uid), Some(range), true);
                }
                // `getTargetSearchArea`: the box the follow range spans.
                // v1.2 Track 2: `forCombat` checks sight whatever `mustSee`
                // says (the golem's mob goal; `mustSee` is read only by
                // `canContinueToUse`).
                let sight = must_see(self.m.kind, slot) || slot == T::GolemEnemies;
                (c.view.pos - self.m.pos).abs().max_element() <= range
                    && self.conditions(Foe::Mob(c.uid), Some(range), sight)
            })
            .min_by(|a, b| a.view.pos.distance_squared(eye).total_cmp(&b.view.pos.distance_squared(eye)))
            .map(|c| Foe::Mob(c.uid))
    }

    fn spider(&self) -> bool {
        matches!(self.m.kind, MobKind::Spider | MobKind::CaveSpider)
    }

    /// R12e: `Raider.hasActiveRaid`.
    fn active_raid(&self) -> bool {
        self.m.illager.as_ref().is_some_and(|s| s.raider.raid_active)
    }
}

/// `TargetGoal.mustSee`: every target goal here but the drowned's,
/// pillager's, evoker's and illusioner's `<AbstractVillager>(false)`, the
/// evoker's and illusioner's `<IronGolem>(false)` (v1.2 Track 1), and the
/// iron golem's `DefendVillageTargetGoal` and `<Mob>(false)` (v1.2 Track 2).
fn must_see(kind: MobKind, slot: T) -> bool {
    match slot {
        T::Villagers => matches!(kind, MobKind::Vindicator | MobKind::Ravager),
        T::Golems => !matches!(kind, MobKind::Evoker | MobKind::Illusioner),
        T::GolemEnemies | T::DefendVillage => false,
        // v1.2 Track 2b: the vex's copy of its owner's target and the
        // wither's `LivingEntity` goal.
        T::VexOwner | T::WitherLiving => false,
        _ => true,
    }
}

/// `TargetGoal.unseenMemoryTicks`: 60, or 300 where `registerGoals` sets
/// it (the evoker's player and villager goals, the illusioner's player,
/// villager and golem goals; v1.2 Track 1). `HurtByTargetGoal.start` sets
/// 300 itself.
fn unseen_memory(kind: MobKind, slot: T) -> i32 {
    match (kind, slot) {
        (_, T::HurtBy) => 300,
        (MobKind::Evoker, T::Players | T::Villagers) => 300,
        (MobKind::Illusioner, T::Players | T::Villagers | T::Golems) => 300,
        _ => UNSEEN_MEMORY,
    }
}

/// v1.10 Track 3: `ShulkerDefenseAttackGoal.getTargetSearchArea`: the
/// follow range each way, but 4 blocks along the axis of the face the
/// shulker is attached to (as distances from its position).
fn shulker_defense_reach(m: &Mob, range: f64) -> DVec3 {
    let axis = m.shulker.as_ref().map_or(1, |s| s.attach_axis());
    let mut reach = DVec3::splat(range);
    reach[axis] = 4.0;
    reach
}

/// v1.2 Track 2b: the kinds this track moved onto these tables.
fn track_2b(kind: MobKind) -> bool {
    matches!(kind, MobKind::Guardian | MobKind::ElderGuardian | MobKind::Vex | MobKind::Shulker | MobKind::Wither)
}

/// v1.2 Track 1: what a Johnny vindicator may pick among mobs
/// (`LivingEntity.attackable`, never an ally: `#illager_friends`; never a
/// ghast, `Mob.canAttack`). Armor stands aren't mobs here.
fn johnny_attackable(kind: MobKind) -> bool {
    !crate::entity::illager::illager_friend(kind) && kind != MobKind::Ghast
}

impl<W: MobWorld + ?Sized> Targets<'_, W> {
    /// `TargetGoal.canContinueToUse`: the mob's target, else
    /// `HurtByTargetGoal`'s `targetMob`, set as the target again.
    fn target_goal_continue(&mut self, goal: usize) -> bool {
        let own = self.m.hostile_goals().and_then(|h| h.goal_target);
        let held = if self.slots[goal] == T::HurtBy { own } else { None };
        let Some(target) = self.m.hostile_target().or(held) else { return false };
        if !self.can_attack(target) || self.allied(target) {
            return false;
        }
        let Some(v) = self.view_of(target) else { return false };
        let range = self.m.follow_range();
        if self.m.pos.distance_squared(v.pos) > range * range {
            return false;
        }
        // `mustSee` (R12e: all but the drowned's villager goal).
        if must_see(self.m.kind, self.slots[goal]) {
            let seen = self.m.sees_view(self.world, &v);
            let h = self.m.hostile_goals_mut();
            if seen {
                h.unseen = 0;
            } else {
                h.unseen += 1;
                if h.unseen > reduced(h.unseen_memory) {
                    return false;
                }
            }
        }
        self.m.set_hostile_target(Some(target));
        true
    }

    /// `TargetGoal.start` on `target`.
    fn target_goal_start(&mut self, target: Option<Foe>) {
        let h = self.m.hostile_goals_mut();
        h.unseen = 0;
        h.unseen_memory = UNSEEN_MEMORY;
        h.goal_target = target;
        self.m.set_hostile_target(target);
    }
}

impl<W: MobWorld + ?Sized> Host for Targets<'_, W> {
    fn can_use(&mut self, goal: usize) -> bool {
        let slot = self.slots[goal];
        match slot {
            T::EndermanLook => self.m.look_for_player_can_use(self.world, self.ctx, self.universal_anger),
            T::ResetAnger => self.m.reset_anger_can_use(self.universal_anger),
            T::DefendVillage => self.m.defend_village_can_use(self.ctx),
            T::HurtBy => {
                let Some((foe, stamp)) = self.m.last_hurt_by() else { return false };
                let seen = self.m.hostile_goals().map_or(0, |h| h.hurt_by_stamp);
                if stamp == seen {
                    return false;
                }
                if matches!(foe, Foe::Player(_)) && self.universal_anger {
                    return false;
                }
                // R12e: `toIgnoreDamage` (the drowned's other drowned, the
                // witch's raiders).
                if let Foe::Mob(uid) = foe
                    && self.cands.iter().any(|c| c.uid == uid && ignores_hurt_by(self.m.kind, c.kind))
                {
                    return false;
                }
                // `HURT_BY_TARGETING` ignores sight and invisibility, no range.
                self.conditions(foe, None, false)
            }
            // R12e: `NearestHealableRaiderTargetGoal.canUse`: the cooldown
            // over, a coin flip, an active raid, then the nearest raider
            // (not a witch) it sees.
            T::HealRaider => {
                if !self.m.witch_can_attack() || self.rng.next_int(2) != 0 || !self.active_raid() {
                    return false;
                }
                let pick = self.nearest(slot);
                self.m.hostile_goals_mut().found = pick;
                pick.is_some()
            }
            // v1.2 Track 1: `VindicatorJohnnyAttackGoal.canUse`: a Johnny,
            // then `NearestAttackableTargetGoal.canUse` with no random
            // interval (`reducedTickDelay(0)`). Its `mustReach` is never
            // read by `findTarget`.
            T::Johnny => {
                if !self.m.illager.as_ref().is_some_and(|s| s.johnny) {
                    return false;
                }
                let pick = self.nearest(slot);
                self.m.hostile_goals_mut().found = pick;
                pick.is_some()
            }
            // v1.2 Track 2b: `VexCopyOwnerTargetGoal.canUse`: the owner's
            // target, under `forNonCombat().ignoreLineOfSight()
            // .ignoreInvisibilityTesting()` (not itself, alive, not
            // spectating; no range) and within its home (it has none).
            T::VexOwner => {
                let pick = self.owner_target.filter(|&foe| match foe {
                    Foe::Player(id) => self.ctx.players.iter().any(|t| t.id == id && t.alive && !t.spectator),
                    Foe::Mob(uid) => uid != self.m.uid && self.cands.iter().any(|c| c.uid == uid && c.view.alive),
                });
                self.m.hostile_goals_mut().found = pick;
                pick.is_some()
            }
            // v1.2 Track 2b: `ShulkerDefenseAttackGoal.canUse`: only a
            // shulker on a scoreboard team (v1.10 Track 3: teams reach the
            // mobs since v1.5's scoreboard), then
            // `NearestAttackableTargetGoal.canUse` (interval 10).
            T::ShulkerDefense => {
                if self.team.is_none() || self.rng.next_int(reduced(10) as u32) != 0 {
                    return false;
                }
                let pick = self.nearest(slot);
                self.m.hostile_goals_mut().found = pick;
                pick.is_some()
            }
            // v1.2 Track 2b: the wither's goal has `randomInterval` 0: it
            // searches on every full update.
            T::WitherLiving => {
                let pick = self.nearest(slot);
                self.m.hostile_goals_mut().found = pick;
                pick.is_some()
            }
            _ => {
                // `SpiderTargetGoal.canUse`: not in bright light.
                if self.spider() && spider_bright(self.m, self.world, self.ctx) {
                    return false;
                }
                // R12e: `NearestAttackableWitchTargetGoal.canAttack`.
                if slot == T::WitchPlayers && !self.m.witch_can_attack() {
                    return false;
                }
                // v1.2 Track 2: the golem's mob goal's `randomInterval` 5.
                let interval = if slot == T::GolemEnemies { 5 } else { 10 };
                if self.rng.next_int(reduced(interval) as u32) != 0 {
                    return false;
                }
                let pick = self.nearest(slot);
                self.m.hostile_goals_mut().found = pick;
                pick.is_some()
            }
        }
    }

    fn can_continue(&mut self, goal: usize) -> bool {
        match self.slots[goal] {
            T::EndermanLook => match self.m.look_for_player_can_continue(self.world, self.ctx, self.universal_anger) {
                Some(keep) => keep,
                None => self.target_goal_continue(goal),
            },
            // `Goal.canContinueToUse`: `canUse()`, false once it started.
            T::ResetAnger => self.m.reset_anger_can_use(self.universal_anger),
            _ => self.target_goal_continue(goal),
        }
    }

    fn start(&mut self, goal: usize) {
        match self.slots[goal] {
            // `EndermanLookForPlayerGoal.start` holds the player pending
            // (`TargetGoal.start` comes once `aggroTime` runs out).
            T::EndermanLook => return self.m.look_for_player_start(),
            T::ResetAnger => return self.m.reset_anger_start(self.rng),
            _ => {}
        }
        let hurt = self.m.last_hurt_by();
        let alerts = alerts_others(self.m.kind);
        let memory = unseen_memory(self.m.kind, self.slots[goal]);
        // v1.2 Track 1: `VindicatorJohnnyAttackGoal.start`: `setNoActionTime(0)`.
        if self.slots[goal] == T::Johnny {
            self.m.idle = 0.0;
        }
        let h = self.m.hostile_goals_mut();
        // R12e: `NearestHealableRaiderTargetGoal.start`: the cooldown.
        if self.slots[goal] == T::HealRaider {
            h.witch.heal_cooldown = witch::HEAL_COOLDOWN;
        }
        h.unseen = 0;
        h.unseen_memory = memory;
        let target = match self.slots[goal] {
            T::HurtBy => {
                let (foe, stamp) = hurt.expect("canUse saw it");
                h.hurt_by_stamp = stamp;
                if alerts {
                    h.alert = Some(foe);
                }
                Some(foe)
            }
            T::DefendVillage => h.golem_defend_target(),
            _ => h.found,
        };
        h.found = None;
        h.goal_target = target;
        self.m.set_hostile_target(target);
    }

    fn stop(&mut self, goal: usize) {
        match self.slots[goal] {
            // `Goal.stop`: nothing.
            T::ResetAnger => return,
            T::EndermanLook => self.m.look_for_player_stop(),
            _ => {}
        }
        self.m.set_hostile_target(None);
        self.m.hostile_goals_mut().goal_target = None;
    }

    fn tick(&mut self, goal: usize) {
        if self.slots[goal] != T::EndermanLook {
            return;
        }
        // `if (enderman.getTarget() == null) super.setTarget(null)`.
        if self.m.hostile_target().is_none() {
            self.m.hostile_goals_mut().goal_target = None;
        }
        if let Some(target) = self.m.look_for_player_tick(self.world, self.ctx) {
            self.target_goal_start(Some(target));
        }
    }
}

impl Entities {
    /// v1.0 second gap round R12e: the boxes of the entities other than
    /// mobs and players within 4 blocks of `pos`, each Java's size
    /// (`EntityType.sized`), so `EndermanLeaveBlockGoal`'s
    /// `getEntities(enderman, AABB(pos))` sees every entity: dropped items,
    /// arrows, tridents, thrown potions, snowballs and eggs, pearls, eyes,
    /// bobbers, fireworks, fireballs, wither skulls, shulker bullets,
    /// fangs, primed TNT, ominous item spawners, lightning, experience
    /// orbs, minecarts, area effect clouds, hanging and standing decor.
    fn other_entity_boxes(&self, pos: DVec3) -> Vec<(DVec3, DVec3)> {
        let near = |p: DVec3| p.distance_squared(pos) < 16.0;
        let sized = |p: DVec3, w: f64, h: f64| {
            let half = DVec3::new(w / 2.0, 0.0, w / 2.0);
            (p - half, p + half + DVec3::Y * h)
        };
        let mut b: Vec<(DVec3, DVec3)> = Vec::new();
        let mut add = |p: DVec3, w: f64, h: f64| {
            if near(p) {
                b.push(sized(p, w, h));
            }
        };
        self.items.iter().for_each(|x| add(x.pos, 0.25, 0.25));
        self.arrows.iter().for_each(|x| add(x.pos, 0.5, 0.5));
        self.tridents.iter().for_each(|x| add(x.pos, 0.5, 0.5));
        self.potions.iter().for_each(|x| add(x.pos, 0.25, 0.25));
        self.thrown.iter().for_each(|x| add(x.pos, 0.25, 0.25));
        self.pearls.iter().for_each(|x| add(x.pos, 0.25, 0.25));
        self.eyes.iter().for_each(|x| add(x.pos, 0.25, 0.25));
        self.bobbers.iter().for_each(|x| add(x.pos, 0.25, 0.25));
        self.fireworks.iter().for_each(|x| add(x.pos, 0.25, 0.25));
        self.fireballs.iter().for_each(|x| {
            let w = if x.is_large() { 1.0 } else { 0.3125 };
            add(x.pos, w, w)
        });
        self.wither_skulls.iter().for_each(|x| add(x.pos, 0.3125, 0.3125));
        self.shulker_bullets.iter().for_each(|x| add(x.pos, 0.3125, 0.3125));
        self.fangs.iter().for_each(|x| add(x.pos, 0.5, 0.8));
        self.tnt.iter().for_each(|x| add(x.pos, 0.98, 0.98));
        self.item_spawners.iter().for_each(|x| add(x.pos, 0.25, 0.25));
        self.lightning.iter().for_each(|x| add(x.pos, 0.0, 0.0));
        let reach = |&(lo, hi): &(DVec3, DVec3)| {
            lo.cmplt(pos + DVec3::splat(4.0)).all() && hi.cmpgt(pos - DVec3::splat(4.0)).all()
        };
        b.extend(self.orbs.iter().map(|x| x.aabb()).filter(reach));
        b.extend(self.minecarts.iter().map(|x| x.aabb()).filter(reach));
        b.extend(self.clouds.iter().map(|x| x.aabb()).filter(reach));
        b.extend(self.decor.iter().map(|x| x.aabb()).filter(reach));
        b
    }

    /// v1.0 second gap round R12d: what a wither skeleton's or cave spider's
    /// melee hit that landed (`super.doHurtTarget` true) adds to mob `i`, as
    /// to a player: `WitherSkeleton.doHurtTarget`'s Wither for 200 ticks,
    /// `CaveSpider.doHurtTarget`'s Poison for 7 seconds on Normal and 15 on
    /// Hard (none on Easy). `canBeAffected` decides (spiders shrug off
    /// Poison, wither skeletons Wither, the undead Poison).
    ///
    /// v1.10 Track 3 (MOB-04d): the rest of `doHurtTarget`'s effects on a
    /// mob, in Java's order: `Mob.doHurtTarget`'s
    /// `EnchantmentHelper.doPostAttackEffects` (the main-hand weapon's Fire
    /// Aspect, 4 seconds a level; Bane's Slowness stays with the damage),
    /// `Zombie.doHurtTarget`'s spread of its own fire, then
    /// `Husk.doHurtTarget`'s Hunger (140 ticks times the whole local
    /// difficulty, empty main hand) and `Frostbite.doHurtTarget`'s Freezing
    /// for 60 ticks, so a frostbite's hit freezes a villager or a golem.
    pub(in crate::entity) fn hostile_melee_effects(&mut self, i: usize, attacker: u32) {
        use crate::simulation::difficulty::Difficulty;
        use crate::simulation::effects::Effect;
        let Some(a) = self.mobs.iter().find(|m| m.uid == attacker) else { return };
        let fire = a.weapon_fire_seconds();
        let spread = a.zombie_fire_spread(&mut self.rng);
        let effect = match (a.kind, a.difficulty) {
            (MobKind::WitherSkeleton, _) => Some((Effect::Wither, 200)),
            (MobKind::CaveSpider, Difficulty::Normal) => Some((Effect::Poison, 7 * 20)),
            (MobKind::CaveSpider, Difficulty::Hard) => Some((Effect::Poison, 15 * 20)),
            (MobKind::Husk, _) if a.local_difficulty as u32 > 0 && a.weapon_item().is_none() => {
                Some((Effect::Hunger, 140 * a.local_difficulty as u32))
            }
            (MobKind::Frostbite, _) => Some((Effect::Freezing, crate::entity::frostbite::FREEZING_TICKS_ON_MELEE)),
            _ => None,
        };
        let m = &mut self.mobs[i];
        if fire > 0.0 {
            m.ignite(fire);
        }
        if let Some(secs) = spread {
            m.ignite(secs);
        }
        if let Some((effect, ticks)) = effect
            && m.alive()
            && m.kind.accepts_potion_effect(effect)
        {
            m.effects.add(effect, 0, ticks);
        }
    }

    /// v1.0 second gap round R12c: the target selector of each mob on the
    /// hostile tables, before the mobs think (`Mob.serverAiStep` runs it
    /// before the goal selector), with the mobs it may target sensed within
    /// its follow range; then the views of mob targets.
    pub(in crate::entity) fn hostile_upkeep<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) {
        if !self.mobs.iter().any(|m| registered(m.kind) && !own_pass(m.kind)) {
            return;
        }
        self.ensure_mob_ids();
        self.mob_index.rebuild(&self.mobs);
        if self.mobs.iter().any(|m| m.kind == MobKind::IronGolem) {
            self.golem_index.rebuild(&self.mobs);
        }
        for i in 0..self.mobs.len() {
            if !own_pass(self.mobs[i].kind) {
                self.hostile_targets(i, world, ctx);
            }
        }
        // The views of mob targets, read by the goals.
        for i in 0..self.mobs.len() {
            if !own_pass(self.mobs[i].kind) {
                self.hostile_target_view(i);
            }
        }
    }

    /// The target selector of mob `i` on these tables for one tick, with
    /// the mobs it may target sensed within its follow range (v1.2 Track
    /// 2b: split out of [`Self::hostile_upkeep`] so the shulker's and the
    /// wither's own passes run it every tick before their goals).
    pub(in crate::entity) fn hostile_targets<W: MobWorld + ?Sized>(&mut self, i: usize, world: &W, ctx: &Ctx) {
        let universal_anger = self.neutral_universal_anger;
        let m = &self.mobs[i];
        if !registered(m.kind) || !m.alive() || !m.simulation_active || m.dying.is_some() {
            return;
        }
        // v1.2 Track 1: an immobile ravager skips `serverAiStep`, its
        // target selector included.
        if m.kind == MobKind::Ravager && m.illager.as_ref().is_some_and(|s| s.ravager_busy()) {
            return;
        }
        let (pos, uid, range, own) = (m.pos, m.uid, m.follow_range(), m.kind);
        let johnny = m.illager.as_ref().is_some_and(|s| s.johnny);
        // v1.10 Track 3: `getTeam`, for `isAlliedTo` and the shulker's
        // defense goal.
        let team = m.team;
        let wanted = |k: MobKind| {
            matches!(
                k,
                MobKind::IronGolem | MobKind::Turtle | MobKind::Piglin | MobKind::PiglinBrute | MobKind::Endermite
            ) || own == MobKind::Drowned && (drowned::villager(k) || k == MobKind::Axolotl)
                || own == MobKind::Frostbite && drowned::villager(k)
                || own == MobKind::IronGolem && super::snow_golem::enemy(k)
                || own == MobKind::Witch && crate::entity::illager::is_raider(k)
                // v1.2 Track 1: the raiders' `AbstractVillager` goals, and
                // a Johnny's `LivingEntity` one.
                || raider_kind(own) && (drowned::villager(k) || johnny)
                // v1.2 Track 2b: `GuardianAttackSelector`'s squid and
                // axolotls, and the wither's `LIVING_ENTITY_SELECTOR`.
                || matches!(own, MobKind::Guardian | MobKind::ElderGuardian)
                    && matches!(k, MobKind::Squid | MobKind::GlowSquid | MobKind::Axolotl)
                || own == MobKind::Wither && !crate::entity::wither::friend(k)
                // v1.10 Track 3: a shulker on a team defends it from `Enemy`.
                || own == MobKind::Shulker && team.is_some() && super::snow_golem::enemy(k)
        };
        // v1.2 Track 2b: a vex's owner (on its own tables) and its target,
        // for `VexCopyOwnerTargetGoal`.
        let owner_target = match (own, m.illager.as_ref().and_then(|s| s.owner)) {
            (MobKind::Vex, Some(o)) => {
                self.mobs.iter().find(|c| c.uid == o && c.alive()).and_then(|c| c.hostile_target())
            }
            _ => None,
        };
        let owner_uid = match owner_target {
            Some(Foe::Mob(u)) => Some(u),
            _ => None,
        };
        let target_uid = match m.hostile_target() {
            Some(Foe::Mob(u)) => Some(u),
            _ => None,
        };
        let hurt_uid = match m.last_hurt_by() {
            Some((Foe::Mob(u), _)) => Some(u),
            _ => None,
        };
        let mut cands: Vec<Cand> = Vec::new();
        let mut push = |j: usize, mobs: &[Mob], any: bool| {
            let c = &mobs[j];
            if c.uid == uid || !(any || wanted(c.kind)) || cands.iter().any(|k| k.uid == c.uid) {
                return;
            }
            cands.push(Cand {
                uid: c.uid,
                kind: c.kind,
                view: View { pos: c.pos, eye: c.eye_height(), shape: c.shape(), alive: c.alive() },
                baby: c.baby,
                in_water: c.in_water,
                team: c.team,
            });
        };
        self.mob_index.visit(pos, range + 2.0, |j| push(j, &self.mobs, false));
        for want in [target_uid, hurt_uid, owner_uid].into_iter().flatten() {
            if let Some(j) = self.mobs.iter().position(|c| c.uid == want) {
                push(j, &self.mobs, true);
            }
        }
        let full = selector::full_update(self.mobs[i].goals.ticks, uid);
        let mut rng = own_rng(uid, self.mobs[i].goals.ticks);
        // R12e: `Witch.aiStep` before its target selector: the heal
        // goal's cooldown and the drinking.
        if self.mobs[i].kind == MobKind::Witch {
            self.mobs[i].witch_ai_step(world, ctx, &mut rng);
        }
        // R12e: a zombie reinforcement's `setTarget` (a drowned's).
        if let Some(id) = self.mobs[i].reinforce_target.take() {
            self.mobs[i].set_hostile_target(Some(Foe::Player(id)));
        }
        // R12d: `Enderman.aiStep`'s `updatePersistentAnger` before its
        // target selector, and the boxes `EndermanLeaveBlockGoal` keeps
        // clear of.
        if self.mobs[i].kind == MobKind::Enderman {
            let target_alive = match self.mobs[i].hostile_target() {
                Some(Foe::Mob(u)) => self.mobs.iter().any(|c| c.uid == u && c.alive()),
                _ => true,
            };
            let boxes = if self.mobs[i].carried_block.is_some() {
                let near = |p: DVec3| p.distance_squared(pos) < 16.0;
                let mut b: Vec<(DVec3, DVec3)> =
                    self.mobs.iter().filter(|c| c.uid != uid && c.alive() && near(c.pos)).map(|c| c.aabb()).collect();
                b.extend(self.other_entity_boxes(pos));
                b
            } else {
                Vec::new()
            };
            let m = &mut self.mobs[i];
            m.hostile_goals_mut().nearby_boxes = boxes;
            m.enderman_update_anger(ctx, &mut rng, |_| target_alive);
        }
        // v1.2 Track 2: what the iron golem's goals read.
        if self.mobs[i].kind == MobKind::IronGolem {
            self.golem_sense(i, world, ctx, &mut rng, full);
        }
        // R12e: `AbstractCubeMob.push` hurts any iron golem it touches.
        if self.mobs[i].kind.is_cube() {
            let golems: Vec<(u32, View)> = self
                .mobs
                .iter()
                .filter(|c| c.kind == MobKind::IronGolem && c.alive() && c.pos.distance_squared(pos) < 64.0)
                .map(|c| (c.uid, View { pos: c.pos, eye: c.eye_height(), shape: c.shape(), alive: c.alive() }))
                .collect();
            self.mobs[i].hostile_goals_mut().nearby_golems = golems;
        }
        let m = &mut self.mobs[i];
        let (slots, specs) = targets(m.kind);
        let mut sel = m.hostile_goals_mut().tsel;
        let mut host =
            Targets { m, world, ctx, rng: &mut rng, cands: &cands, slots, universal_anger, owner_target, team };
        sel.tick(specs, full, &mut host);
        self.mobs[i].hostile_goals_mut().tsel = sel;
        // `HurtByTargetGoal.alertOthers` when it started this tick: every
        // other one of the kind without a target in the box its follow
        // range spans (10 up and down) from `unitCubeFromLowerCorner`
        // of its position (R12d: the position itself, not its block's
        // corner) takes the attacker.
        if let Some(foe) = self.mobs[i].hostile_goals_mut().alert.take() {
            let kind = self.mobs[i].kind;
            let reach = DVec3::new(range, 10.0, range);
            let (lo, hi) = (pos - reach, pos + DVec3::ONE + reach);
            for (j, o) in self.mobs.iter_mut().enumerate() {
                let (a, b) = o.aabb();
                if j != i
                    && o.kind == kind
                    && o.alive()
                    && a.cmplt(hi).all()
                    && b.cmpgt(lo).all()
                    && o.hostile_target().is_none()
                    && foe != Foe::Mob(o.uid)
                {
                    o.set_hostile_target(Some(foe));
                }
            }
        }
    }

    /// The view of mob `i`'s mob target, which its goals read.
    pub(in crate::entity) fn hostile_target_view(&mut self, i: usize) {
        if !registered(self.mobs[i].kind) || !self.mobs[i].alive() {
            return;
        }
        let view = match self.mobs[i].hostile_target() {
            Some(Foe::Mob(u)) => self.mobs.iter().find(|c| c.uid == u).map(|c| View {
                pos: c.pos,
                eye: c.eye_height(),
                shape: c.shape(),
                alive: c.alive(),
            }),
            _ => None,
        };
        // R12e: what the drowned and the witch read of a mob target.
        let extra = match self.mobs[i].hostile_target() {
            Some(Foe::Mob(u)) => self.mobs.iter().find(|c| c.uid == u).map(|c| {
                use crate::simulation::effects::Effect;
                Extra {
                    in_water: c.in_water,
                    vel: c.vel / crate::knockback::TICK_RATE,
                    health: c.health,
                    slowed: c.effects.has(Effect::Slowness),
                    poisoned: c.effects.has(Effect::Poison),
                    weak: c.effects.has(Effect::Weakness),
                    raider: crate::entity::illager::is_raider(c.kind),
                }
            }),
            _ => None,
        };
        // v1.2 Track 1: `Raider.aiStep` reads whether a mob target is an
        // iron golem.
        let golem = match self.mobs[i].hostile_target() {
            Some(Foe::Mob(u)) => self.mobs.iter().any(|c| c.uid == u && c.kind == MobKind::IronGolem),
            _ => false,
        };
        if let Some(s) = self.mobs[i].illager.as_mut() {
            s.foe_golem = golem;
        }
        if let Some(Foe::Mob(_)) = self.mobs[i].hostile_target() {
            match view {
                Some(v) => self.mobs[i].hostile_goals_mut().view = Some(v),
                // Gone from the world: `canAttack` fails on the next
                // update; nothing to aim at meanwhile.
                None => self.mobs[i].hostile_goals_mut().view = None,
            }
            self.mobs[i].hostile_goals_mut().extra = extra.unwrap_or_default();
        }
    }
}

/// R12d: `AbstractSkeleton.performRangedAttack`'s arrow at a mob: from
/// `(x, eyeY - 0.1, z)` (`ProjectileUtil.getMobArrow`) along
/// `(xd, yd + 0.2 * horizontal distance, zd)`, where `xd` and `zd` run from
/// the shooter's position and `yd` from the arrow to the target's
/// `getY(1/3)`, at 1.6 blocks a tick with `Projectile.getMovementToShoot`'s
/// triangle spread of `0.0172275 * (14 - 4 * difficulty)`. Returns the
/// start and the velocity in blocks a second.
pub(crate) fn java_mob_arrow(
    pos: DVec3,
    eye_y: f64,
    v: &View,
    difficulty: crate::simulation::difficulty::Difficulty,
    rng: &mut Rng,
) -> (DVec3, DVec3) {
    let from = DVec3::new(pos.x, eye_y - 0.1, pos.z);
    let xd = v.pos.x - pos.x;
    let yd = v.pos.y + v.shape.height / 3.0 - from.y;
    let zd = v.pos.z - pos.z;
    let horizontal = (xd * xd + zd * zd).sqrt();
    let aim = DVec3::new(xd, yd + horizontal * f64::from(0.2_f32), zd).normalize_or(DVec3::X);
    let spread = 0.0172275 * crate::entity::illager::uncertainty(difficulty);
    let noisy = aim + DVec3::new(rng.triangle(0.0, spread), rng.triangle(0.0, spread), rng.triangle(0.0, spread));
    (from, noisy * f64::from(1.6_f32) * crate::knockback::TICK_RATE)
}

/// The mob's own random draws for its target goals (Java's
/// `mob.getRandom()`), kept out of the shared stream.
fn own_rng(uid: u32, tick: u32) -> Rng {
    let base = (u64::from(uid) << 32) | u64::from(tick);
    Rng::new(base ^ 0x4057_11E5_EED5_0012)
}

#[cfg(test)]
mod r12d_tests;
#[cfg(test)]
mod r12e_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod v110_track3_tests;
#[cfg(test)]
mod v12_raider_tests;
#[cfg(test)]
mod v12_track2b_tests;
