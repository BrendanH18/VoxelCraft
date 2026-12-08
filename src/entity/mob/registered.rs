//! v1.0 second gap round R10: whole `registerGoals` tables on the shared
//! [`super::selector`], so every goal a kind registers runs through one
//! `GoalSelector` with Java's priorities and flags, in registration order.
//!
//! Kinds here (Java 26.3 `registerGoals`):
//!
//! - **`AbstractCow`** (cows and mooshrooms) and **`Chicken`**: `FloatGoal`
//!   (0), `PanicGoal` (1), `BreedGoal` (2), `TemptGoal` (3),
//!   `FollowParentGoal` (4), `WaterAvoidingRandomStrollGoal` (5),
//!   `LookAtPlayerGoal` (6, 6 blocks), `RandomLookAroundGoal` (7).
//! - **`Pig`**: the same at 0, 1, 3, 4 (its carrot-on-a-stick and food
//!   `TemptGoal`s, one entry here since they share priority, speed and
//!   flags), 5, 6, 7 and 8.
//! - **`Sheep`**: as the cow, with `EatBlockGoal` at 5 (`MOVE`, `LOOK` and
//!   `JUMP`), strolling at 6 and the looks at 7 and 8.
//! - **`Strider`**: `PanicGoal` (1), `BreedGoal` (2), `TemptGoal` (3),
//!   `StriderGoToLavaGoal` (4, `MOVE` and `JUMP`, every tick),
//!   `FollowParentGoal` (5), `RandomStrollGoal` (7, interval 60),
//!   `LookAtPlayerGoal` (8), `RandomLookAroundGoal` (8) and
//!   `LookAtPlayerGoal(Strider)` (9); no `FloatGoal`.
//! - **`Wolf`**: `FloatGoal` (1), `TamableAnimalPanicGoal` (1),
//!   `SitWhenOrderedToGoal` (2, `JUMP` and `MOVE`), `WolfAvoidEntityGoal`
//!   (3, llamas), `MeleeAttackGoal` (5, every tick), `FollowOwnerGoal` (6),
//!   `BreedGoal` (7), `WaterAvoidingRandomStrollGoal` (8), `BegGoal` (9,
//!   `LOOK`), `LookAtPlayerGoal` (10, 8 blocks) and `RandomLookAroundGoal`
//!   (10); R11 added `LeapAtTargetGoal` (4, `JUMP` and `MOVE`) and Java's
//!   `MeleeAttackGoal` body, on the target its target selector chooses
//!   ([`super::wolf`]).
//!
//! Flags (`Goal.setFlags` in each class): `FloatGoal` `JUMP` (every tick);
//! `PanicGoal`, the strolls and `AvoidEntityGoal` `MOVE`; `BreedGoal`,
//! `TemptGoal`, `FollowOwnerGoal` and `MeleeAttackGoal` `MOVE` and `LOOK`;
//! `FollowParentGoal` none (it runs beside strolling, as in Java);
//! `LookAtPlayerGoal` and `BegGoal` `LOOK`; `RandomLookAroundGoal` `MOVE`
//! and `LOOK` (every tick).
//!
//! A goal's body is the existing code for it: the panic and stroll runs in
//! `Ai::Panic` and `Ai::Wander` (damage arms the panic, the selector starts
//! it), the table goals of [`super::goals`], the look goals of
//! [`super::head`]; sitting, begging, eating grass and floating here. Other
//! kinds keep the older split selectors until their tracks move them.
use glam::DVec3;

use super::goals::{self, Goal as G};
use super::selector::{self, Host, JUMP, LOOK, MOVE, Spec, every_tick, reduced, spec};
use super::{Ai, Mob, MobKind};
use crate::entity::{Ctx, MobWorld, Rng};
use crate::item::Item;
use crate::world::block::Block;

/// What a registered goal runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    /// `FloatGoal`.
    Float,
    /// Entry `i` of [`goals::table`].
    Table(u8),
    /// Entry `i` of the kind's idle look goals ([`super::head`]).
    Look(u8),
    /// `BegGoal(wolf, 8)`.
    Beg,
    /// `EatBlockGoal`.
    EatGrass,
    /// `SitWhenOrderedToGoal`.
    Sit,
    /// The wolf's `MeleeAttackGoal(1.0, true)` ([`super::wolf`]).
    Melee,
    /// R11: `LeapAtTargetGoal(0.4)` ([`super::wolf`]).
    Leap,
    /// R11b: `RunAroundLikeCrazyGoal(1.2)` (horses and llamas;
    /// [`crate::entity::mounts`]).
    RunAround,
    /// R11b: `RandomStandGoal` (no flags, every tick; horses, donkeys,
    /// mules and the undead horses, not llamas).
    Stand,
    /// R11b: `PolarBearMeleeAttackGoal` (`MeleeAttackGoal(1.25, true)`,
    /// [`super::polar_bear`]) on the target its target goals chose.
    PolarMelee,
    /// R11b: `LlamaFollowCaravanGoal(2.1)` ([`crate::entity::mounts`]).
    Caravan,
    /// R11b: the llama's `RangedAttackGoal(1.25, 40, 20)`: it aims and
    /// spits in `Entities::tick_llamas`.
    Spit,
    /// R11c: goal `i` of the kind's own goals (cats' and ocelots' in
    /// [`super::feline`]; R11e: foxes' in [`super::fox`]), dispatched by
    /// [`Mob::own_can_use`] and its siblings.
    Own(u8),
}

/// One `goalSelector.addGoal`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Reg {
    pub spec: Spec,
    pub slot: Slot,
}

pub(super) const fn r(spec: Spec, slot: Slot) -> Reg {
    Reg { spec, slot }
}

use Slot as S;
const COW: &[Reg] = &[
    r(every_tick(0, JUMP), S::Float),
    r(spec(1, MOVE), S::Table(0)),
    r(spec(2, MOVE | LOOK), S::Table(1)),
    r(spec(3, MOVE | LOOK), S::Table(2)),
    r(spec(4, 0), S::Table(3)),
    r(spec(5, MOVE), S::Table(4)),
    r(spec(6, LOOK), S::Look(0)),
    r(every_tick(7, MOVE | LOOK), S::Look(1)),
];
const PIG: &[Reg] = &[
    r(every_tick(0, JUMP), S::Float),
    r(spec(1, MOVE), S::Table(0)),
    r(spec(3, MOVE | LOOK), S::Table(1)),
    r(spec(4, MOVE | LOOK), S::Table(2)),
    r(spec(5, 0), S::Table(3)),
    r(spec(6, MOVE), S::Table(4)),
    r(spec(7, LOOK), S::Look(0)),
    r(every_tick(8, MOVE | LOOK), S::Look(1)),
];
const SHEEP: &[Reg] = &[
    r(every_tick(0, JUMP), S::Float),
    r(spec(1, MOVE), S::Table(0)),
    r(spec(2, MOVE | LOOK), S::Table(1)),
    r(spec(3, MOVE | LOOK), S::Table(2)),
    r(spec(4, 0), S::Table(3)),
    r(spec(5, MOVE | LOOK | JUMP), S::EatGrass),
    r(spec(6, MOVE), S::Table(4)),
    r(spec(7, LOOK), S::Look(0)),
    r(every_tick(8, MOVE | LOOK), S::Look(1)),
];
// `Strider.registerGoals`: no `FloatGoal`; `StriderGoToLavaGoal` is a
// `MoveToBlockGoal` (`MOVE` and `JUMP`, every tick).
const STRIDER: &[Reg] = &[
    r(spec(1, MOVE), S::Table(0)),
    r(spec(2, MOVE | LOOK), S::Table(1)),
    r(spec(3, MOVE | LOOK), S::Table(2)),
    r(every_tick(4, MOVE | JUMP), S::Table(3)),
    r(spec(5, 0), S::Table(4)),
    r(spec(7, MOVE), S::Table(5)),
    r(spec(8, LOOK), S::Look(0)),
    r(every_tick(8, MOVE | LOOK), S::Look(1)),
    r(spec(9, LOOK), S::Look(2)),
];
const WOLF: &[Reg] = &[
    r(every_tick(1, JUMP), S::Float),
    r(spec(1, MOVE), S::Table(0)),
    r(spec(2, JUMP | MOVE), S::Sit),
    r(spec(3, MOVE), S::Table(1)),
    r(spec(4, JUMP | MOVE), S::Leap),
    r(every_tick(5, MOVE | LOOK), S::Melee),
    r(spec(6, MOVE | LOOK), S::Table(2)),
    r(spec(7, MOVE | LOOK), S::Table(3)),
    r(spec(8, MOVE), S::Table(4)),
    r(spec(9, LOOK), S::Beg),
    r(spec(10, LOOK), S::Look(0)),
    r(every_tick(10, MOVE | LOOK), S::Look(1)),
];

// R11b: `AbstractHorse.registerGoals` in registration order, then
// `addBehaviourGoals` (`FloatGoal` 0, `MountPanicGoal(1.2)` 1, `TemptGoal`
// 3). The goals table (`goals::HORSE`) is panic, breed, tempt, follow parent,
// stroll.
const HORSE: &[Reg] = &[
    r(spec(1, MOVE), S::RunAround),
    r(spec(2, MOVE | LOOK), S::Table(1)),
    r(spec(4, 0), S::Table(3)),
    r(spec(6, MOVE), S::Table(4)),
    r(spec(7, LOOK), S::Look(0)),
    r(every_tick(8, MOVE | LOOK), S::Look(1)),
    r(every_tick(9, 0), S::Stand),
    r(every_tick(0, JUMP), S::Float),
    r(spec(1, MOVE), S::Table(0)),
    r(spec(3, MOVE | LOOK), S::Table(2)),
];
// `ZombieHorse.addBehaviourGoals`: `FloatGoal` and its `TemptGoal`, no panic
// (`goals::ZOMBIE_HORSE`: breed, tempt, follow parent, stroll).
const ZOMBIE_HORSE: &[Reg] = &[
    r(spec(1, MOVE), S::RunAround),
    r(spec(2, MOVE | LOOK), S::Table(0)),
    r(spec(4, 0), S::Table(2)),
    r(spec(6, MOVE), S::Table(3)),
    r(spec(7, LOOK), S::Look(0)),
    r(every_tick(8, MOVE | LOOK), S::Look(1)),
    r(every_tick(9, 0), S::Stand),
    r(every_tick(0, JUMP), S::Float),
    r(spec(3, MOVE | LOOK), S::Table(1)),
];
// `SkeletonHorse.addBehaviourGoals` adds nothing (`goals::SKELETON_HORSE`:
// breed, follow parent, stroll).
const SKELETON_HORSE: &[Reg] = &[
    r(spec(1, MOVE), S::RunAround),
    r(spec(2, MOVE | LOOK), S::Table(0)),
    r(spec(4, 0), S::Table(1)),
    r(spec(6, MOVE), S::Table(2)),
    r(spec(7, LOOK), S::Look(0)),
    r(every_tick(8, MOVE | LOOK), S::Look(1)),
    r(every_tick(9, 0), S::Stand),
];

// R11b: `PolarBear.registerGoals`: `FloatGoal` (0),
// `PolarBearMeleeAttackGoal` (1, every tick), `PanicGoal(2.0)` (1, its
// damage tags), `FollowParentGoal(1.25)` (4), `RandomStrollGoal` (5),
// `LookAtPlayerGoal` (6) and `RandomLookAroundGoal` (7). `goals::POLAR_BEAR`
// is panic, follow parent, stroll.
const POLAR_BEAR: &[Reg] = &[
    r(every_tick(0, JUMP), S::Float),
    r(every_tick(1, MOVE | LOOK), S::PolarMelee),
    r(spec(1, MOVE), S::Table(0)),
    r(spec(4, 0), S::Table(1)),
    r(spec(5, MOVE), S::Table(2)),
    r(spec(6, LOOK), S::Look(0)),
    r(every_tick(7, MOVE | LOOK), S::Look(1)),
];

// R11b: `Llama.registerGoals`: `FloatGoal` (0), `RunAroundLikeCrazyGoal`
// (1), `LlamaFollowCaravanGoal` (2, `MOVE`), `RangedAttackGoal` (3, `MOVE`
// and `LOOK`, every tick), `PanicGoal(1.2)` (3), `BreedGoal` (4),
// `TemptGoal` (5), `FollowParentGoal` (6), `WaterAvoidingRandomStrollGoal`
// (7), `LookAtPlayerGoal` (8) and `RandomLookAroundGoal` (9); no
// `RandomStandGoal` (`canPerformRearing` is false). `goals::LLAMA` is panic,
// breed, tempt, follow parent, stroll.
const LLAMA: &[Reg] = &[
    r(every_tick(0, JUMP), S::Float),
    r(spec(1, MOVE), S::RunAround),
    r(spec(2, MOVE), S::Caravan),
    r(every_tick(3, MOVE | LOOK), S::Spit),
    r(spec(3, MOVE), S::Table(0)),
    r(spec(4, MOVE | LOOK), S::Table(1)),
    r(spec(5, MOVE | LOOK), S::Table(2)),
    r(spec(6, 0), S::Table(3)),
    r(spec(7, MOVE), S::Table(4)),
    r(spec(8, LOOK), S::Look(0)),
    r(every_tick(9, MOVE | LOOK), S::Look(1)),
];
// `TraderLlama.registerGoals` adds `PanicGoal(2.0)` at 1 after the llama's
// goals; on the same damage it always takes over the llama's own
// `PanicGoal(1.2)` (3), so one panic entry stands for both here
// (`goals::TRADER_LLAMA`'s, at 2.0).
const TRADER_LLAMA: &[Reg] = &[
    r(every_tick(0, JUMP), S::Float),
    r(spec(1, MOVE), S::RunAround),
    r(spec(2, MOVE), S::Caravan),
    r(every_tick(3, MOVE | LOOK), S::Spit),
    r(spec(4, MOVE | LOOK), S::Table(1)),
    r(spec(5, MOVE | LOOK), S::Table(2)),
    r(spec(6, 0), S::Table(3)),
    r(spec(7, MOVE), S::Table(4)),
    r(spec(8, LOOK), S::Look(0)),
    r(every_tick(9, MOVE | LOOK), S::Look(1)),
    r(spec(1, MOVE), S::Table(0)),
];

/// Every registered table, for [`specs`].
const TABLES: &[&[Reg]] = &[
    COW,
    PIG,
    SHEEP,
    STRIDER,
    WOLF,
    HORSE,
    ZOMBIE_HORSE,
    SKELETON_HORSE,
    POLAR_BEAR,
    LLAMA,
    TRADER_LLAMA,
    // R11c.
    super::feline::CAT,
    super::feline::OCELOT,
    super::rabbit::RABBIT,
    super::parrot::PARROT,
    // R11e.
    super::fox::FOX,
    super::turtle::TURTLE,
    super::fish::SCHOOLING,
    super::fish::PUFFERFISH,
    super::fish::SQUID,
    super::panda_ai::PANDA,
    // R11d.
    super::bee_goals::BEE,
    // v1.1 Track 4.
    super::snow_golem::SNOW_GOLEM,
    // v1.2 Track 1.
    super::trader_goals::WANDERING_TRADER,
];

/// The goals `kind` registers, if its whole table runs on the shared
/// selector.
pub(crate) fn table(kind: MobKind) -> Option<&'static [Reg]> {
    use MobKind as K;
    Some(match kind {
        K::Cow | K::Mooshroom | K::Chicken => COW,
        K::Pig => PIG,
        K::Sheep => SHEEP,
        K::Wolf => WOLF,
        K::Strider => STRIDER,
        K::Horse | K::Donkey | K::Mule => HORSE,
        K::ZombieHorse => ZOMBIE_HORSE,
        K::SkeletonHorse => SKELETON_HORSE,
        K::PolarBear => POLAR_BEAR,
        K::Llama => LLAMA,
        K::TraderLlama => TRADER_LLAMA,
        // R11c.
        K::Cat => super::feline::CAT,
        K::Ocelot => super::feline::OCELOT,
        K::Rabbit => super::rabbit::RABBIT,
        K::Parrot => super::parrot::PARROT,
        // R11e.
        K::Fox => super::fox::FOX,
        K::Turtle => super::turtle::TURTLE,
        K::Cod | K::Salmon | K::TropicalFish => super::fish::SCHOOLING,
        K::Pufferfish => super::fish::PUFFERFISH,
        K::Squid | K::GlowSquid => super::fish::SQUID,
        K::Panda => super::panda_ai::PANDA,
        // R11d.
        K::Bee => super::bee_goals::BEE,
        // v1.1 Track 4.
        K::SnowGolem => super::snow_golem::SNOW_GOLEM,
        // v1.2 Track 1.
        K::WanderingTrader => super::trader_goals::WANDERING_TRADER,
        _ => return None,
    })
}

/// Whether `kind`'s goals run on a whole registered table.
pub(crate) fn registered(kind: MobKind) -> bool {
    table(kind).is_some()
}

/// The [`Spec`]s of a table, for [`selector::Selector::tick`] (built once
/// per kind).
fn specs(kind: MobKind) -> &'static [Spec] {
    use std::sync::OnceLock;
    static SPECS: OnceLock<Vec<Vec<Spec>>> = OnceLock::new();
    let all = SPECS.get_or_init(|| TABLES.iter().map(|t| t.iter().map(|g| g.spec).collect()).collect());
    let t = table(kind).unwrap_or(COW);
    let i = TABLES.iter().position(|x| std::ptr::eq(*x, t)).expect("a listed table");
    &all[i]
}

/// The registered index of `slot` in `kind`'s table.
pub(crate) fn index_of(kind: MobKind, slot: Slot) -> Option<usize> {
    table(kind)?.iter().position(|g| g.slot == slot)
}

/// `BegGoal.playerHoldingInteresting`: a bone or wolf food in either hand
/// (R11b: the off hand too, [`crate::entity::Target::holds`]).
fn interesting(i: Item) -> bool {
    i == Item::BONE || crate::entity::animals::wolf_food(i)
}

/// `EatBlockGoal.IS_EDIBLE` (`#edible_for_sheep`) at the feet, or a grass
/// block below.
pub(crate) fn sheep_food_at<W: MobWorld + ?Sized>(world: &W, feet: glam::IVec3) -> bool {
    edible_for_sheep(world.block(feet)) || world.block(feet - glam::IVec3::Y) == Some(Block::GRASS)
}

/// `#minecraft:edible_for_sheep` in 26.3: short grass (this game's
/// `TALL_GRASS`), short dry grass, tall dry grass and fern.
pub(crate) fn edible_for_sheep(b: Option<Block>) -> bool {
    if let Some(v) =
        b.and_then(|b| crate::datapack::game_tags::block(crate::datapack::game_tags::BlockTag::EdibleForSheep, b))
    {
        return v;
    }
    use crate::world::biome_plants as bp;
    b.is_some_and(|b| b == Block::TALL_GRASS || b == Block::FERN || b == bp::SHORT_DRY_GRASS || b == bp::TALL_DRY_GRASS)
}

struct Animal<'a, W: MobWorld + ?Sized> {
    m: &'a mut Mob,
    world: &'a W,
    ctx: &'a Ctx,
    rng: &'a mut Rng,
    table: &'static [Reg],
}

impl<W: MobWorld + ?Sized> Animal<'_, W> {
    fn entry(&self, t: u8) -> goals::Entry {
        goals::table(self.m.kind)[t as usize]
    }
}

impl<W: MobWorld + ?Sized> Host for Animal<'_, W> {
    fn can_use(&mut self, goal: usize) -> bool {
        let (world, ctx) = (self.world, self.ctx);
        match self.table[goal].slot {
            S::Float => self.m.float_can_use(world),
            S::Table(t) => {
                let e = self.entry(t);
                match e.goal {
                    // `PanicGoal.canUse`: damage armed the run (`Ai::Panic`
                    // with the hurt memory); it starts here.
                    G::Panic => self.m.ai == Ai::Panic,
                    G::Stroll => self.m.stroll_can_use(world, ctx, self.rng),
                    // The lava goal keeps its own `canUse` state.
                    G::Lava => self.m.go_to_lava_can_use(world, self.rng),
                    // v1.1 Track 4: `RabbitAvoidEntityGoal.canUse`: never
                    // for the killer bunny.
                    G::Avoid(_) if self.m.is_killer_bunny() => false,
                    _ => self.m.goal_can_use(world, ctx, self.rng, e),
                }
            }
            S::Look(l) => {
                // R11e: `PandaBreedGoal` pointed the panda's look goal.
                if self.m.panda.is_some() {
                    self.m.panda_preset_look(world, ctx);
                }
                self.m.look_slot_can_use(world, ctx, self.rng, l)
            }
            S::Beg => self.m.beg_can_use(world, ctx),
            S::EatGrass => {
                // This game saves the meal's timer (Java keeps it in the
                // goal): a meal loaded mid-way resumes.
                if self.m.animal.as_ref().is_some_and(|a| a.grazing > 0.0) {
                    return true;
                }
                let n = reduced(if self.m.baby { 50 } else { 1000 }) as u32;
                self.rng.next_int(n) == 0 && sheep_food_at(world, self.m.pos.floor().as_ivec3())
            }
            S::Sit => self.m.wolf_sit_can_use(ctx),
            S::Melee => self.m.wolf_melee_can_use(world, ctx),
            S::Leap => self.m.wolf_leap_can_use(ctx, self.rng),
            S::RunAround => self.m.run_around_can_use(world, ctx, self.rng),
            S::Stand => self.m.random_stand_can_use(self.rng),
            S::PolarMelee => self.m.polar_melee_target(),
            S::Caravan => self.m.caravan_can_use(),
            S::Spit => self.m.spit_target(),
            S::Own(i) => self.m.own_can_use(world, ctx, self.rng, i),
        }
    }

    fn can_continue(&mut self, goal: usize) -> bool {
        let (world, ctx) = (self.world, self.ctx);
        match self.table[goal].slot {
            S::Float => self.m.float_can_use(world),
            S::Table(t) => {
                let e = self.entry(t);
                match e.goal {
                    // R11e: `PandaPanicGoal.canContinueToUse`: a sitting
                    // panda stops (and its navigation with it).
                    G::Panic if self.m.panda.as_ref().is_some_and(|s| s.sitting) => {
                        self.m.nav.stop();
                        false
                    }
                    G::Panic => self.m.ai == Ai::Panic,
                    // `RandomStrollGoal.canContinueToUse`: the path runs.
                    G::Stroll => self.m.ai == Ai::Wander && self.m.path_move,
                    _ => self.m.goal_can_continue(world, ctx, e),
                }
            }
            S::Look(l) => self.m.look_slot_can_continue(ctx, l),
            S::Beg => self.m.beg_can_continue(ctx),
            S::EatGrass => self.m.animal.as_ref().is_some_and(|a| a.grazing > 0.0),
            S::Sit => self.m.animal.as_ref().is_some_and(|a| a.sitting),
            S::Melee => self.m.wolf_melee_can_continue(ctx),
            // `LeapAtTargetGoal.canContinueToUse`: until it lands.
            S::Leap => !self.m.on_ground,
            S::RunAround => self.m.run_around_can_continue(),
            // `RandomStandGoal.canContinueToUse` is false.
            S::Stand => false,
            S::PolarMelee => self.m.polar_melee_target(),
            S::Caravan => self.m.caravan_can_continue(),
            S::Spit => self.m.spit_target(),
            S::Own(i) => self.m.own_can_continue(world, ctx, self.rng, i),
        }
    }

    fn start(&mut self, goal: usize) {
        match self.table[goal].slot {
            S::Float | S::Look(_) | S::PolarMelee | S::Caravan | S::Spit => {}
            S::RunAround => self.m.run_around_start(self.world),
            S::Own(i) => self.m.own_start(self.world, self.ctx, self.rng, i),
            S::Stand => self.m.random_stand_start(),
            S::Melee => self.m.wolf_melee_start(),
            S::Leap => self.m.wolf_leap_start(self.ctx),
            S::Table(t) => {
                let e = self.entry(t);
                match e.goal {
                    G::Panic => {}
                    // `try_stroll` set off in `canUse` (`getPosition`);
                    // `start` follows its path.
                    G::Stroll => self.m.path_move = true,
                    G::FollowParent => self.m.goal_start(self.world, self.rng, e),
                    _ => {
                        // R11: `WolfAvoidEntityGoal.start` drops the target.
                        if matches!(e.goal, G::Avoid(_)) && self.m.kind == MobKind::Wolf {
                            self.m.set_wolf_target(None);
                        }
                        self.m.goals.running = Some(t);
                        self.m.goal_start(self.world, self.rng, e);
                    }
                }
            }
            S::Beg => {
                // `adjustedTickDelay(40 + nextInt(40))`; `setIsInterested`.
                let time = reduced(40 + self.rng.next_int(40) as i32);
                if let Some((_, left)) = &mut self.m.goals.beg {
                    *left = time;
                }
                if let Some(a) = &mut self.m.animal {
                    a.begging = true;
                }
            }
            S::EatGrass => {
                // `eatAnimationTick = adjustedTickDelay(40)` (2 seconds of
                // full updates); `navigation.stop()`.
                if let Some(a) = &mut self.m.animal {
                    a.grazing = 2.0;
                }
                self.m.nav.stop();
            }
            S::Sit => {
                self.m.stop_navigation();
                if let Some(a) = &mut self.m.animal {
                    a.sit_pose = true;
                }
            }
        }
    }

    fn stop(&mut self, goal: usize) {
        match self.table[goal].slot {
            S::Float | S::Leap | S::RunAround | S::Stand => {}
            S::Own(i) => self.m.own_stop(self.world, self.rng, i),
            // `MeleeAttackGoal.stop`: the navigation stops.
            S::PolarMelee => self.m.stop_navigation(),
            S::Caravan => self.m.caravan_stop(),
            S::Spit => self.m.spit_stop(),
            S::Melee => self.m.wolf_melee_stop(self.ctx),
            S::Table(t) => {
                let e = self.entry(t);
                match e.goal {
                    G::Panic => {
                        if self.m.ai == Ai::Panic {
                            self.m.ai = Ai::Idle;
                            self.m.ai_timer = 0.0;
                            self.m.path_move = false;
                            self.m.stop_navigation();
                        }
                    }
                    G::Stroll => self.m.stop_stroll(),
                    _ => {
                        if self.m.goals.running == Some(t) {
                            self.m.goals.running = None;
                        }
                        self.m.stop_table_goal(e.goal);
                    }
                }
            }
            S::Look(l) => self.m.look_slot_stop(l),
            S::Beg => {
                self.m.goals.beg = None;
                if let Some(a) = &mut self.m.animal {
                    a.begging = false;
                }
            }
            S::EatGrass => {
                if let Some(a) = &mut self.m.animal {
                    a.grazing = 0.0;
                }
            }
            S::Sit => {
                if let Some(a) = &mut self.m.animal {
                    a.sit_pose = false;
                }
            }
        }
    }

    fn tick(&mut self, goal: usize) {
        match self.table[goal].slot {
            S::Float => {
                // `FloatGoal.tick`: jump 4 ticks in 5 (`getRandom().nextFloat() < 0.8F`).
                if self.rng.next_f32() < 0.8 {
                    self.m.jump = true;
                }
            }
            // The panic, stroll, melee and eating run in their own code.
            // The polar bear's chase and bite run in `polar_think`.
            S::EatGrass | S::Sit | S::Melee | S::Leap | S::Stand | S::PolarMelee | S::Spit => {}
            S::Caravan => self.m.caravan_tick(self.world),
            S::RunAround => self.m.run_around_tick(self.rng),
            S::Own(i) => self.m.own_tick(self.world, self.ctx, self.rng, i),
            S::Table(t) => {
                let e = self.entry(t);
                // R11: so does `WolfAvoidEntityGoal.tick`.
                if matches!(e.goal, G::Avoid(_)) && self.m.kind == MobKind::Wolf {
                    self.m.set_wolf_target(None);
                }
                if !matches!(e.goal, G::Panic | G::Stroll) {
                    self.m.goal_tick(self.world, self.ctx, self.rng, e);
                }
                // R11c: `CatTemptGoal.tick`'s `selectedPlayer`.
                if e.goal == G::Tempt && self.m.kind == MobKind::Cat {
                    self.m.cat_tempt_tick(self.rng);
                }
            }
            S::Look(l) => self.m.look_slot_tick(self.ctx, l),
            S::Beg => self.m.beg_tick(self.ctx),
        }
    }
}

impl Mob {
    /// `FloatGoal.canUse`: deeper in water than `getFluidJumpThreshold`
    /// (0.4, or 0 for an eye below 0.4), or in lava.
    pub(super) fn float_can_use<W: MobWorld + ?Sized>(&self, world: &W) -> bool {
        let c = self.fluid_contact(world, false);
        let threshold = if self.eye_height() < 0.4 { 0.0 } else { 0.4 };
        c.water_height > threshold || c.in_lava()
    }

    /// `RandomStrollGoal.canUse`: not steered by a passenger, idle for less
    /// than 100 ticks (`noActionTime`), one chance in
    /// `reducedTickDelay(interval)`, and a spot to walk to (`try_stroll`
    /// plans the path, `start` follows it).
    fn stroll_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx, rng: &mut Rng) -> bool {
        self.ai == Ai::Idle
            && !self.head.carrying_mob
            && self.idle < 5.0
            && rng.next_int(reduced(self.kind.stroll_interval() as i32) as u32) == 0
            && self.try_stroll(world, ctx, rng)
    }

    /// `BegGoal.canUse`: the nearest player within 8 blocks the wolf can
    /// see (`TargetingConditions.forNonCombat().range(8)`) holding a bone or
    /// wolf food.
    fn beg_can_use<W: MobWorld + ?Sized>(&mut self, world: &W, ctx: &Ctx) -> bool {
        let found = self.look_nearest_player(world, ctx, 8.0).filter(|t| t.holds(interesting)).map(|t| t.id);
        self.goals.beg = found.map(|id| (id, 0));
        found.is_some()
    }

    fn beg_player<'a>(&self, ctx: &'a Ctx) -> Option<&'a crate::entity::Target> {
        let (id, _) = self.goals.beg?;
        ctx.players.iter().find(|t| t.id == id)
    }

    /// `BegGoal.canContinueToUse`: the player alive, within 8 blocks, still
    /// holding it, and look time left.
    fn beg_can_continue(&self, ctx: &Ctx) -> bool {
        let left = self.goals.beg.map_or(0, |(_, l)| l);
        self.beg_player(ctx)
            .is_some_and(|t| t.alive && t.pos.distance_squared(self.pos) <= 64.0 && left > 0 && t.holds(interesting))
    }

    /// `BegGoal.tick`: `setLookAt(player eyes, 10, getMaxHeadXRot())`.
    fn beg_tick(&mut self, ctx: &Ctx) {
        if let Some(eye) = self.beg_player(ctx).map(|t| t.eye()) {
            let x = self.max_head_x_rot();
            self.goal_look_at(eye, 10.0, x);
        }
        if let Some((_, left)) = &mut self.goals.beg {
            *left -= 1;
        }
    }

    /// Whether registered goal `slot` runs.
    pub(crate) fn slot_running(&self, slot: Slot) -> bool {
        index_of(self.kind, slot).is_some_and(|i| self.goals.sel.running(i))
    }

    /// `Mob.updateControlFlags`: a mob passenger steering disables `MOVE`,
    /// `LOOK` and `JUMP`; riding a boat disables `JUMP`. R11b: `Mob.tick`
    /// runs it when `tickCount % 5 == 0`, so a flag a lead disabled
    /// (`leashTooFarBehaviour`) stays off until then.
    fn update_control_flags(&mut self) {
        let controlled = self.head.carrying_mob;
        let sel = &mut self.goals.sel;
        sel.set_control_flags(MOVE | LOOK, !controlled);
        sel.set_control_flags(JUMP, !controlled && !self.head.in_boat);
    }

    /// Run a registered kind's whole goal table for this tick. `Some` is
    /// this tick's movement from a running goal that isn't the panic or
    /// stroll run.
    pub(super) fn run_registered<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
    ) -> Option<(Option<DVec3>, f64)> {
        let table = table(self.kind)?;
        let full = selector::full_update(self.goals.ticks, self.uid);
        let flags = self.goals.ticks.is_multiple_of(5);
        self.goals.ticks = self.goals.ticks.wrapping_add(1);
        if flags {
            self.update_control_flags();
        }
        let mut sel = self.goals.sel;
        sel.tick(specs(self.kind), full, &mut Animal { m: self, world, ctx, rng, table });
        self.goals.sel = sel;
        // Damage armed a panic the selector's full update couldn't start: it
        // is dropped. (Between full updates the armed run already moves.)
        // R11b: a table without a panic goal (skeleton and zombie horses)
        // drops it too.
        let panic = goals::table(self.kind)
            .iter()
            .position(|e| e.goal == G::Panic)
            .and_then(|t| index_of(self.kind, S::Table(t as u8)))
            .is_some_and(|i| sel.running(i));
        // R11e: the turtle's own `TurtlePanicGoal` keeps trying while the
        // hit is fresh (`turtle_after_goals`).
        // R11e: so do the fish's (`mob::fish`).
        if full && self.ai == Ai::Panic && !panic && self.kind != MobKind::Turtle && !super::fish::own_panic(self.kind)
        {
            self.ai = Ai::Idle;
            self.path_move = false;
        }
        if self.slot_running(S::EatGrass) || self.slot_running(S::Sit) {
            self.nav.stop();
            return Some((None, 0.0));
        }
        // R11c: a kind's own goals that move it.
        if let Some(wish) = self.own_wish(world) {
            return Some(wish);
        }
        if let Some(t) = self.goals.running {
            let entry = goals::table(self.kind)[t as usize];
            // `StriderGoToLavaGoal` moves the strider itself every tick, and
            // ends itself when its target goes.
            if entry.goal == G::Lava {
                return match self.go_to_lava_tick(world) {
                    Some(wish) => Some(wish),
                    None => {
                        self.forget_registered(t);
                        self.goals.running = None;
                        None
                    }
                };
            }
            let speed = match entry.goal {
                G::Avoid(a) => self.goal_speed(
                    if self.goals.avoiding.is_some_and(|(_, at)| at.distance_squared(self.pos) < 49.0) {
                        a.sprint
                    } else {
                        a.walk
                    },
                ),
                _ => self.goal_speed(entry.speed),
            };
            return Some((self.follow_path(world, speed, false), speed));
        }
        // `FollowParentGoal` (flagless) walks its path when nothing that
        // holds `MOVE` does; beside a stroll, the stroll's run follows the
        // shared navigation.
        let follow = goals::table(self.kind).iter().position(|e| e.goal == G::FollowParent);
        if let Some(f) = follow
            && self.slot_running(S::Table(f as u8))
            && self.ai == Ai::Idle
            && !self.nav.is_done()
        {
            let speed = self.goal_speed(goals::table(self.kind)[f].speed);
            return Some((self.follow_path(world, speed, false), speed));
        }
        None
    }

    /// The running registered table goal `stop_goal` ends from outside the
    /// selector (a mob that stops thinking, an armadillo rolling up).
    pub(super) fn forget_registered(&mut self, t: u8) {
        if let Some(i) = index_of(self.kind, S::Table(t)) {
            self.goals.sel.forget(i);
        }
    }
}

/// R11c: the kinds' own goals ([`Slot::Own`]), by kind.
impl Mob {
    pub(super) fn own_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng, i: u8) -> bool {
        match self.kind {
            MobKind::Cat | MobKind::Ocelot => self.feline_can_use(w, ctx, rng, i),
            MobKind::Rabbit => self.rabbit_can_use(w, rng, i),
            MobKind::Parrot => self.parrot_can_use(w, ctx, rng, i),
            MobKind::Fox => self.fox_own_can_use(w, ctx, rng, i),
            MobKind::Turtle => self.turtle_can_use(w, ctx, rng, i),
            MobKind::Panda => self.panda_can_use(w, rng, i),
            k if k.is_fish() || matches!(k, MobKind::Squid | MobKind::GlowSquid) => self.fish_can_use(w, ctx, rng, i),
            MobKind::Bee => self.bee_can_use(w, ctx, i),
            MobKind::SnowGolem => self.snow_golem_can_use(ctx, i),
            MobKind::WanderingTrader => self.trader_can_use(w, ctx, rng, i),
            _ => false,
        }
    }

    pub(super) fn own_can_continue<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng, i: u8) -> bool {
        match self.kind {
            MobKind::Fox => self.fox_own_can_continue(w, ctx, rng, i),
            MobKind::Turtle => self.turtle_can_continue(i),
            MobKind::Panda => self.panda_can_continue(rng, i),
            k if k.is_fish() || matches!(k, MobKind::Squid | MobKind::GlowSquid) => self.fish_can_continue(ctx, i),
            MobKind::Cat | MobKind::Ocelot => self.feline_can_continue(w, ctx, i),
            MobKind::Rabbit => self.rabbit_can_continue(w, i),
            MobKind::Parrot => self.parrot_can_continue(ctx, i),
            MobKind::Bee => self.bee_can_continue(w, ctx, i),
            MobKind::SnowGolem => self.snow_golem_can_continue(ctx, i),
            MobKind::WanderingTrader => self.trader_can_continue(w, ctx, rng, i),
            _ => false,
        }
    }

    pub(super) fn own_start<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng, i: u8) {
        match self.kind {
            MobKind::Cat | MobKind::Ocelot => self.feline_start(w, rng, i),
            MobKind::Rabbit => self.rabbit_start(w, rng, i),
            MobKind::Parrot => self.parrot_start(w, i),
            MobKind::Fox => self.fox_own_start(w, ctx, rng, i),
            MobKind::Turtle => self.turtle_start(w, rng, i),
            MobKind::Panda => self.panda_start(w, i),
            k if k.is_fish() || matches!(k, MobKind::Squid | MobKind::GlowSquid) => self.fish_start(w, i),
            MobKind::Bee => self.bee_start(w, i),
            MobKind::WanderingTrader => self.trader_start(i),
            _ => {}
        }
    }

    pub(super) fn own_stop<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng, i: u8) {
        match self.kind {
            MobKind::Cat | MobKind::Ocelot => self.feline_stop(rng, i),
            MobKind::Parrot => self.parrot_stop(i),
            MobKind::Fox => self.fox_own_stop(w, rng, i),
            MobKind::Turtle => self.turtle_stop(i),
            MobKind::Panda => self.panda_stop(rng, i),
            k if k.is_fish() => self.fish_stop(i),
            MobKind::Bee => self.bee_stop(i),
            MobKind::SnowGolem => self.snow_golem_stop(i),
            MobKind::WanderingTrader => self.trader_stop(i),
            _ => {}
        }
    }

    pub(super) fn own_tick<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng, i: u8) {
        let _ = rng;
        match self.kind {
            MobKind::Cat | MobKind::Ocelot => self.feline_tick(w, ctx, i),
            MobKind::Rabbit => self.rabbit_tick(w, i),
            MobKind::Parrot => self.parrot_tick(w, i),
            MobKind::Fox => self.fox_own_tick(rng, i),
            MobKind::Turtle => self.turtle_goal_tick(w, ctx, rng, i),
            MobKind::Panda => self.panda_goal_tick(i),
            k if k.is_fish() || matches!(k, MobKind::Squid | MobKind::GlowSquid) => self.fish_goal_tick(w, ctx, rng, i),
            MobKind::Bee => self.bee_tick(w, ctx, i),
            MobKind::SnowGolem => self.snow_golem_tick(w, ctx, i),
            MobKind::WanderingTrader => self.trader_tick(w, i),
            _ => {}
        }
    }

    /// This tick's movement from a running own goal, if one moves the mob.
    fn own_wish<W: MobWorld + ?Sized>(&mut self, w: &W) -> Option<(Option<DVec3>, f64)> {
        match self.kind {
            MobKind::Cat | MobKind::Ocelot => self.feline_wish(w),
            MobKind::Rabbit => self.rabbit_wish(w),
            MobKind::Parrot => self.parrot_wish(w),
            MobKind::Turtle => self.turtle_wish(w),
            k if k.is_fish() => self.fish_wish(w),
            MobKind::Bee => self.bee_wish(w),
            MobKind::SnowGolem => self.snow_golem_wish(w),
            MobKind::WanderingTrader => self.trader_wish(w),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
