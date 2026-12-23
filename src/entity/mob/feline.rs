//! v1.0 second gap round R11c: cats and ocelots on the shared goal selector
//! ([`super::selector`]), from Java 26.3's `Cat` and `Ocelot`.
//!
//! `Cat.registerGoals`, in registration order (the constructor's
//! `reassessTameGoals` adds the untamed cat's player avoidance last):
//!
//! | Priority | Goal | Flags |
//! |---|---|---|
//! | 1 | `FloatGoal` | jump (every tick) |
//! | 1 | `TamableAnimalPanicGoal(1.5)` | move |
//! | 2 | `SitWhenOrderedToGoal` | jump, move |
//! | 3 | `CatRelaxOnOwnerGoal` | none |
//! | 4 | `CatTemptGoal(0.6)` | move, look |
//! | 5 | `CatLieOnBlockGoal(1.1, 8)` | jump, move (every tick) |
//! | 6 | `FollowOwnerGoal(1.0, 10, 5)` | move, look |
//! | 7 | `CatSitOnBlockGoal(0.8)` | move, jump (every tick) |
//! | 8 | `LeapAtTargetGoal(0.3)` | jump, move |
//! | 9 | `OcelotAttackGoal` | move, look (every tick) |
//! | 10 | `BreedGoal(0.8)` | move, look |
//! | 11 | `WaterAvoidingRandomStrollGoal(0.8)` | move |
//! | 12 | `LookAtPlayerGoal(10)` | look |
//! | 4 | `CatAvoidEntityGoal<Player>(16, 0.8, 1.33)`, untamed | move |
//!
//! Its target selector: `NonTameRandomTargetGoal<Rabbit>` and
//! `NonTameRandomTargetGoal<Turtle>(BABY_ON_LAND_SELECTOR)`, both at 1.
//!
//! `Ocelot.registerGoals`: `FloatGoal` (1), `OcelotTemptGoal(0.6)` (3),
//! `LeapAtTargetGoal(0.3)` (7), `OcelotAttackGoal` (8), `BreedGoal(0.8)`
//! (9), `WaterAvoidingRandomStrollGoal(0.8)` (10), `LookAtPlayerGoal(10)`
//! (11), and the constructor's `reassessTrustingGoals` adds
//! `OcelotAvoidEntityGoal<Player>(16, 0.8, 1.33)` at 4 while it doesn't
//! trust. Its target selector: `NearestAttackableTargetGoal<Chicken>` and
//! `NearestAttackableTargetGoal<Turtle>(10, BABY_ON_LAND_SELECTOR)`, both at
//! 1. No panic goal.
//!
//! `customServerAiStep` (both): with a wanted position, the move control's
//! speed modifier 0.6 crouches and 1.33 sprints.
//!
//! The target selector runs in [`Entities::feline_upkeep`] before the mobs
//! think (`Mob.serverAiStep` runs it before the goal selector), with the
//! candidates it needs; the goal selector runs in the mob's own tick. Java's
//! goals keep no saved state; neither does this (`Cat.isLying` and
//! `RELAX_STATE_ONE` are synced entity data, not saved).
use glam::{DVec3, IVec3};

use super::JavaGoals;
use super::goals::{self, Goal as G};
use super::registered::{Reg, Slot as S, r};
use super::selector::{self, Host, JUMP, LOOK, MOVE, Selector, Spec, TARGET, every_tick, reduced, spec};
use super::wolf::View;
use super::{Mob, MobKind, line_of_sight};
use crate::entity::{Ctx, Entities, EntityEvent, MobWorld, PlayerId, Rng};
use crate::world::block::Block;

/// The kind's own goals ([`S::Own`]).
pub(super) const RELAX: u8 = 0;
pub(super) const LIE: u8 = 1;
pub(super) const SIT_ON: u8 = 2;
pub(super) const LEAP: u8 = 3;
pub(super) const ATTACK: u8 = 4;

/// `Cat.registerGoals` (`goals::CAT` is panic, tempt, avoid, follow owner,
/// breed, stroll).
pub(super) const CAT: &[Reg] = &[
    r(every_tick(1, JUMP), S::Float),
    r(spec(1, MOVE), S::Table(0)),
    r(spec(2, JUMP | MOVE), S::Sit),
    r(spec(3, 0), S::Own(RELAX)),
    r(spec(4, MOVE | LOOK), S::Table(1)),
    r(every_tick(5, JUMP | MOVE), S::Own(LIE)),
    r(spec(6, MOVE | LOOK), S::Table(3)),
    r(every_tick(7, MOVE | JUMP), S::Own(SIT_ON)),
    r(spec(8, JUMP | MOVE), S::Own(LEAP)),
    r(every_tick(9, MOVE | LOOK), S::Own(ATTACK)),
    r(spec(10, MOVE | LOOK), S::Table(4)),
    r(spec(11, MOVE), S::Table(5)),
    r(spec(12, LOOK), S::Look(0)),
    r(spec(4, MOVE), S::Table(2)),
];

/// `Ocelot.registerGoals` (`goals::OCELOT` is tempt, avoid, breed, stroll).
pub(super) const OCELOT: &[Reg] = &[
    r(every_tick(1, JUMP), S::Float),
    r(spec(3, MOVE | LOOK), S::Table(0)),
    r(spec(7, JUMP | MOVE), S::Own(LEAP)),
    r(every_tick(8, MOVE | LOOK), S::Own(ATTACK)),
    r(spec(9, MOVE | LOOK), S::Table(2)),
    r(spec(10, MOVE), S::Table(3)),
    r(spec(11, LOOK), S::Look(0)),
    r(spec(4, MOVE), S::Table(1)),
];

/// The target selector: two `TARGET` goals at 1.
const TARGET_SPECS: [Spec; 2] = [selector::spec(1, TARGET), selector::spec(1, TARGET)];

/// `Mob.FOLLOW_RANGE`'s default (cats and ocelots don't change it).
const FOLLOW_RANGE: f64 = 16.0;

/// `LeapAtTargetGoal(this, 0.3F)`'s vertical speed (blocks a tick).
const LEAP_Y: f64 = 0.3;

/// `CAT_WAKING_UP_GIFT_CHANCE` in the overworld.
const GIFT_CHANCE: f32 = 0.7;

/// `MoveToBlockGoal`'s state.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct MoveToBlock {
    next_start: i32,
    try_ticks: i32,
    max_stay: i32,
    block: IVec3,
    reached: bool,
}

/// A mob the target goals may pick, gathered by the entity pass.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Cand {
    uid: u32,
    kind: MobKind,
    view: View,
    baby: bool,
    in_water: bool,
    /// v1.12 Track 5: its scoreboard team.
    team: Option<u16>,
}

/// The cat's and ocelot's goal state (never saved, as in Java).
#[derive(Clone, Debug, Default)]
pub(crate) struct Goals {
    /// The target selector.
    tsel: Selector,
    /// `Mob.target`: a mob's uid and what the pass last saw of it.
    pub(crate) target: Option<(u32, View)>,
    /// `NearestAttackableTargetGoal.target`.
    found: Option<u32>,
    /// The candidates the entity pass gathered this tick.
    cands: Vec<Cand>,
    /// `OcelotAttackGoal.target` and `attackTime`.
    attack: Option<u32>,
    attack_time: i32,
    /// The attack's speed modifier this tick (`customServerAiStep`).
    attack_speed: f64,
    /// A bite `OcelotAttackGoal.tick` made, for the mob's tick to send.
    hit: Option<u32>,
    /// `CatLieOnBlockGoal` and `CatSitOnBlockGoal`.
    lie: MoveToBlock,
    sit: MoveToBlock,
    /// `CatRelaxOnOwnerGoal`: `ownerPlayer`, `goalPos`, `onBedTicks`.
    relax_owner: Option<PlayerId>,
    relax_pos: Option<IVec3>,
    on_bed: i32,
    /// Where the other cats near this one lie or relax (`isLying` or
    /// `isRelaxStateOne`), for `spaceIsOccupied`.
    busy_near: Vec<DVec3>,
    /// The owner's `getSleepTimer()`: ticks asleep, or the 100 to 109 a
    /// player keeps for ten ticks after waking in the morning
    /// (`stopSleepInBed(false, true)`); `None` awake otherwise.
    owner_sleep: Option<u32>,
    /// `giveMorningGift` is due (the relax goal stopped).
    pub(crate) gift: bool,
    /// `Cat.isLying` and `isRelaxStateOne` (synced entity data).
    pub(crate) lying: bool,
    /// R11f: `isLyingOnTopOfSleepingPlayer`: lying with a sleeping player
    /// in its block grown by 2 (`handleLieDown`), which the renderer
    /// shifts 0.15 further.
    pub(crate) on_sleeper: bool,
    pub(crate) relax_one: bool,
    /// `CatTemptGoal.selectedPlayer`.
    selected: Option<PlayerId>,
    /// `TemptGoal`'s `px/py/pz` and `pRotX/pRotY` for the cat's scare.
    tempt_anchor: Option<(PlayerId, DVec3, DVec3)>,
    /// The owner is within 12 blocks and has a `getLastHurtByMob`.
    pub(crate) owner_attacked: bool,
    /// `customServerAiStep`'s pose: crouching and sprinting.
    pub(crate) crouching: bool,
    pub(crate) sprinting: bool,
}

#[cfg(test)]
impl Goals {
    /// Make `id` the `CatTemptGoal.selectedPlayer`.
    pub(crate) fn select_for_test(&mut self, id: PlayerId) {
        self.selected = Some(id);
    }
}

/// What the cat's and ocelot's target goals hunt.
fn prey(kind: MobKind, goal: usize, c: &Cand) -> bool {
    match (kind, goal) {
        (MobKind::Cat, 0) => c.kind == MobKind::Rabbit,
        (MobKind::Ocelot, 0) => c.kind == MobKind::Chicken,
        // `Turtle.BABY_ON_LAND_SELECTOR`.
        _ => c.kind == MobKind::Turtle && c.baby && !c.in_water,
    }
}

/// `CatSitOnBlockGoal.isValidTarget`'s block test (`#cats_can_sit_on`:
/// furnaces, chests and beds): a chest nobody has open, a lit furnace, a
/// bed's foot.
fn sit_block<W: MobWorld + ?Sized>(w: &W, p: IVec3) -> bool {
    if w.block(p + IVec3::Y) != Some(Block::AIR) {
        return false;
    }
    let Some(b) = w.block(p) else { return false };
    // v1.8 Track 2: a pack's `#cats_can_sit_on`; Java's own checks for
    // chests, furnaces and beds follow, and any other block in it will do.
    match crate::datapack::game_tags::block(crate::datapack::game_tags::BlockTag::CatsCanSitOn, b) {
        Some(false) => return false,
        Some(true) if !matches!(b.base(), Block::CHEST | Block::LIT_FURNACE | Block::FURNACE) && !b.is_bed() => {
            return true;
        }
        _ => {}
    }
    match b.base() {
        Block::CHEST => w.chest_open_count(p) < 1,
        Block::LIT_FURNACE => true,
        Block::FURNACE => false,
        // The PART check applies only to members of #beds. A pack
        // can name a bed independently in #cats_can_sit_on.
        _ if b.is_bed() => {
            !b.is_bed_head()
                || !crate::datapack::game_tags::block_or(crate::datapack::game_tags::BlockTag::Beds, b, || true)
        }
        _ => false,
    }
}

/// `CatLieOnBlockGoal.isValidTarget`: a bed (`#cats_can_lie_on`) with air
/// above.
fn lie_block<W: MobWorld + ?Sized>(w: &W, p: IVec3) -> bool {
    w.block(p + IVec3::Y) == Some(Block::AIR)
        && w.block(p).is_some_and(|b| {
            crate::datapack::game_tags::block_or(crate::datapack::game_tags::BlockTag::CatsCanLieOn, b, || b.is_bed())
        })
}

impl Mob {
    pub(crate) fn feline(&self) -> Option<&Goals> {
        match self.java_goals.as_deref() {
            Some(JavaGoals::Feline(f)) => Some(f),
            _ => None,
        }
    }

    pub(crate) fn feline_mut(&mut self) -> &mut Goals {
        let goals = self.java_goals.get_or_insert_with(|| Box::new(JavaGoals::Feline(Goals::default())));
        if !matches!(goals.as_ref(), JavaGoals::Feline(_)) {
            **goals = JavaGoals::Feline(Goals::default());
        }
        match goals.as_mut() {
            JavaGoals::Feline(f) => f,
            _ => unreachable!(),
        }
    }

    /// A tame cat posed for a capture scene: sitting (ordered to), or lying
    /// (`isLying`, fully lain down).
    pub fn pose_cat_for_capture(&mut self, lying: bool) {
        if self.kind != MobKind::Cat {
            return;
        }
        if let Some(a) = &mut self.animal {
            a.owner = Some(crate::entity::PlayerId::HOST);
            a.sitting = !lying;
            a.sit_pose = !lying;
        }
        self.feline_mut().lying = lying;
        let v = if lying { 1.0 } else { 0.0 };
        (self.anim.lie, self.anim.o_lie, self.anim.lie_tail, self.anim.o_lie_tail) = (v, v, v, v);
    }

    /// `Cat.isLying`.
    pub(crate) fn cat_lying(&self) -> bool {
        self.feline().is_some_and(|f| f.lying)
    }

    /// `Cat.isRelaxStateOne`.
    pub(crate) fn cat_relax_one(&self) -> bool {
        self.feline().is_some_and(|f| f.relax_one)
    }

    /// `Pose.CROUCHING` and `isSprinting` from `customServerAiStep`.
    pub(crate) fn feline_pose(&self) -> (bool, bool) {
        self.feline().map_or((false, false), |f| (f.crouching, f.sprinting))
    }

    /// The cat's or ocelot's `Mob.target`.
    pub(crate) fn feline_target(&self) -> Option<(u32, View)> {
        self.feline().and_then(|f| f.target)
    }

    fn tame(&self) -> bool {
        self.animal.as_ref().is_some_and(|a| a.owner.is_some())
    }

    fn ordered_to_sit(&self) -> bool {
        self.animal.as_ref().is_some_and(|a| a.sitting)
    }

    fn set_sit_pose(&mut self, on: bool) {
        if let Some(a) = &mut self.animal {
            a.sit_pose = on;
        }
    }

    /// `MoveToBlockGoal.canUse` with `nextStartTick` and the search.
    fn feline_block_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng, lie: bool) -> bool {
        let f = self.feline_mut();
        let s = if lie { &mut f.lie } else { &mut f.sit };
        if s.next_start > 0 {
            s.next_start -= 1;
            return false;
        }
        // `CatLieOnBlockGoal.nextStartTick` is 40; the sitting goal's is
        // `reducedTickDelay(200 + nextInt(200))`.
        s.next_start = if lie { 40 } else { reduced(200 + rng.next_int(200) as i32) };
        let found = if lie {
            self.find_nearest_block(w, 8, -2, 6, |w, p| lie_block(w, p))
        } else {
            self.find_nearest_block(w, 8, 0, 1, |w, p| sit_block(w, p))
        };
        let f = self.feline_mut();
        let s = if lie { &mut f.lie } else { &mut f.sit };
        match found {
            Some(p) => {
                s.block = p;
                true
            }
            None => false,
        }
    }

    fn feline_block(&self, lie: bool) -> MoveToBlock {
        self.feline().map(|f| if lie { f.lie } else { f.sit }).unwrap_or_default()
    }

    /// `MoveToBlockGoal.canContinueToUse`.
    fn feline_block_can_continue<W: MobWorld + ?Sized>(&self, w: &W, lie: bool) -> bool {
        let s = self.feline_block(lie);
        s.try_ticks >= -s.max_stay
            && s.try_ticks <= 1200
            && if lie { lie_block(w, s.block) } else { sit_block(w, s.block) }
    }

    /// `MoveToBlockGoal.start`: `moveMobToBlock`, the stay roll.
    fn feline_block_start<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng, lie: bool) {
        let speed = self.goal_speed(if lie { 1.1 } else { 0.8 });
        let f = self.feline_mut();
        let s = if lie { &mut f.lie } else { &mut f.sit };
        s.try_ticks = 0;
        let bound = rng.next_int(1200) + 1200;
        s.max_stay = rng.next_int(bound) as i32 + 1200;
        let target = s.block + IVec3::Y;
        self.walk_to(w, target, 1, speed, false);
        self.set_sit_pose(false);
    }

    /// `MoveToBlockGoal.tick` (every tick): toward the cell above the
    /// block, replanning every 40 ticks away from it; then the cat goal's
    /// own pose.
    fn feline_block_tick<W: MobWorld + ?Sized>(&mut self, w: &W, lie: bool) {
        let speed = self.goal_speed(if lie { 1.1 } else { 0.8 });
        let pos = self.pos;
        let f = self.feline_mut();
        let s = if lie { &mut f.lie } else { &mut f.sit };
        let target = s.block + IVec3::Y;
        // `closerToCenterThan(position, acceptedDistance())`.
        let close = (target.as_dvec3() + DVec3::splat(0.5)).distance_squared(pos) < 1.0;
        let mut replan = false;
        if close {
            s.reached = true;
            s.try_ticks -= 1;
        } else {
            s.reached = false;
            s.try_ticks += 1;
            replan = s.try_ticks % 40 == 0;
        }
        let reached = s.reached;
        if replan {
            self.walk_to(w, target, 1, speed, false);
        }
        if lie {
            // `CatLieOnBlockGoal.tick`.
            self.set_sit_pose(false);
            self.feline_mut().lying = reached;
        } else {
            // `CatSitOnBlockGoal.tick`.
            self.set_sit_pose(reached);
        }
    }

    /// The bed cell the cat walks to beside its sleeping owner
    /// (`ownerPos.relative(bedDir.getOpposite())`: the foot of the bed the
    /// owner sleeps in, else the owner's own cell).
    fn relax_spot<W: MobWorld + ?Sized>(w: &W, owner: IVec3) -> Option<IVec3> {
        let b = w.block(owner)?;
        if !b.is_bed() {
            return None;
        }
        if !b.is_bed_head() {
            return Some(owner);
        }
        // v1.2 Track 8: a bed with its facing names its foot; the
        // original states look for a foot of their colour beside them.
        let colour = b.bed_color()?;
        if let Some(f) = crate::world::bed_facing::facing(b) {
            return Some(owner - f.offset());
        }
        let found = [IVec3::X, IVec3::NEG_X, IVec3::Z, IVec3::NEG_Z]
            .into_iter()
            .map(|d| owner + d)
            .find(|&p| w.block(p).is_some_and(|n| n.bed_color() == Some(colour) && !n.is_bed_head()));
        Some(found.unwrap_or(owner))
    }

    /// `spaceIsOccupied`: another cat lying or relaxing in the box around
    /// the spot grown 2.
    fn relax_space_occupied(&self, spot: IVec3) -> bool {
        let (lo, hi) = (spot.as_dvec3() - DVec3::splat(2.0), spot.as_dvec3() + DVec3::splat(3.0));
        self.feline().is_some_and(|f| {
            f.busy_near.iter().any(|p| {
                let half = MobKind::Cat.shape().half_width;
                p.x + half > lo.x
                    && p.x - half < hi.x
                    && p.z + half > lo.z
                    && p.z - half < hi.z
                    && p.y + MobKind::Cat.shape().height > lo.y
                    && p.y < hi.y
            })
        })
    }

    fn relax_owner<'a>(&self, ctx: &'a Ctx) -> Option<&'a crate::entity::Target> {
        let owner = self.animal.as_ref()?.owner?;
        ctx.players.iter().find(|t| t.id == owner)
    }

    /// `CatRelaxOnOwnerGoal.canUse`.
    fn relax_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx) -> bool {
        if !self.tame() || self.ordered_to_sit() {
            return false;
        }
        let Some(t) = self.relax_owner(ctx) else { return false };
        let (id, sleeping, pos) = (t.id, t.sleeping, t.pos);
        self.feline_mut().relax_owner = Some(id);
        if !sleeping || self.pos.distance_squared(pos) > 100.0 {
            return false;
        }
        let Some(spot) = Self::relax_spot(w, pos.floor().as_ivec3()) else { return false };
        self.feline_mut().relax_pos = Some(spot);
        !self.relax_space_occupied(spot)
    }

    /// `CatRelaxOnOwnerGoal.canContinueToUse`.
    fn relax_can_continue(&self, ctx: &Ctx) -> bool {
        let Some(f) = self.feline() else { return false };
        self.tame()
            && !self.ordered_to_sit()
            && f.relax_owner.is_some_and(|id| ctx.players.iter().any(|t| t.id == id && t.sleeping))
            && f.relax_pos.is_some_and(|p| !self.relax_space_occupied(p))
    }

    /// `CatRelaxOnOwnerGoal.start` and its `tick`'s `moveTo(goalPos, 1.1)`.
    fn relax_move<W: MobWorld + ?Sized>(&mut self, w: &W) {
        let Some(spot) = self.feline().and_then(|f| f.relax_pos) else { return };
        self.set_sit_pose(false);
        let speed = self.goal_speed(1.1);
        self.walk_to(w, spot, 1, speed, false);
    }

    /// `CatRelaxOnOwnerGoal.stop`: the morning gift when the owner woke
    /// from a full sleep, and the pose back.
    fn relax_stop(&mut self, rng: &mut Rng) {
        let woke = self.feline().and_then(|f| f.owner_sleep).is_some_and(|t| t >= 100);
        let f = self.feline_mut();
        f.lying = false;
        if woke && rng.next_f32() < GIFT_CHANCE {
            f.gift = true;
        }
        f.on_bed = 0;
        f.relax_one = false;
        self.nav.stop();
    }

    /// `CatRelaxOnOwnerGoal.tick` (on full updates).
    fn relax_tick<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx) {
        let Some(t) = self.feline().and_then(|f| f.relax_owner).and_then(|id| ctx.players.iter().find(|t| t.id == id))
        else {
            return;
        };
        let (pos, eye) = (t.pos, t.eye());
        if self.feline().and_then(|f| f.relax_pos).is_none() {
            return;
        }
        self.relax_move(w);
        if self.pos.distance_squared(pos) < 2.5 {
            let f = self.feline_mut();
            f.on_bed += 1;
            // `adjustedTickDelay(16)`: the goal ticks on full updates.
            if f.on_bed > reduced(16) {
                f.lying = true;
                f.relax_one = false;
            } else {
                f.relax_one = true;
                self.set_look_at(eye, 45.0, 45.0);
            }
        } else {
            self.feline_mut().lying = false;
        }
    }

    /// `LeapAtTargetGoal.canUse`.
    fn feline_leap_can_use(&self, rng: &mut Rng) -> bool {
        if self.head.carrying_mob {
            return false;
        }
        let Some((_, v)) = self.feline_target() else { return false };
        let d = self.pos.distance_squared(v.pos);
        (4.0..=16.0).contains(&d) && self.on_ground && rng.next_int(reduced(5) as u32) == 0
    }

    /// `LeapAtTargetGoal.start`: 0.4 a tick toward the target plus a fifth
    /// of the motion, and 0.3 up.
    fn feline_leap_start(&mut self) {
        let Some((_, v)) = self.feline_target() else { return };
        let tick = f64::from(crate::entity::motion::TICK);
        let mut d = DVec3::new(v.pos.x - self.pos.x, 0.0, v.pos.z - self.pos.z);
        if d.length_squared() > 1.0e-7 {
            d = d.normalize() * 0.4 + self.vel * tick * 0.2;
        }
        self.vel = DVec3::new(d.x, LEAP_Y, d.z) / tick;
        self.on_ground = false;
    }

    fn attack_view(&self) -> Option<View> {
        let f = self.feline()?;
        let uid = f.attack?;
        f.target
            .filter(|(u, _)| *u == uid)
            .map(|(_, v)| v)
            .or_else(|| f.cands.iter().find(|c| c.uid == uid).map(|c| c.view))
    }

    /// `OcelotAttackGoal.tick` (every tick): look at the target, walk to it
    /// at 1.33 just out of reach within 4 blocks, crouching at 0.6 within
    /// 15, else 0.8; bite within reach every 20 ticks.
    fn feline_attack_tick<W: MobWorld + ?Sized>(&mut self, w: &W) {
        let Some(v) = self.attack_view() else { return };
        self.set_look_at(v.pos + DVec3::Y * v.eye, super::head::ATTACK_LOOK, super::head::ATTACK_LOOK);
        let width = self.shape().half_width * 2.0;
        let reach = (width * 2.0) * (width * 2.0);
        let d = self.pos.distance_squared(v.pos);
        let modifier = if d > reach && d < 16.0 {
            1.33
        } else if d < 225.0 {
            0.6
        } else {
            0.8
        };
        let speed = self.goal_speed(modifier);
        // `moveTo(target, speed)`: `createPath` keeps the running path while
        // the target stays in its cell.
        let cell = v.pos.floor().as_ivec3();
        if self.nav.is_done() || self.pathed.is_none_or(|p| p.floor().as_ivec3() != cell) {
            self.pathed = Some(v.pos);
            self.walk_to(w, cell, 1, speed, true);
        }
        self.nav.speed = speed;
        let f = self.feline_mut();
        f.attack_speed = modifier;
        f.attack_time = (f.attack_time - 1).max(0);
        if d <= reach && f.attack_time <= 0 {
            f.attack_time = 20;
            f.hit = f.attack;
        }
    }

    /// `customServerAiStep`'s speed modifier: the goal that holds `MOVE`.
    fn feline_move_modifier(&self) -> f64 {
        let Some(t) = super::registered::table(self.kind) else { return 1.0 };
        let Some(g) = self.goals.sel.holder(MOVE) else { return 1.0 };
        match t[g].slot {
            S::Table(i) => {
                let e = goals::table(self.kind)[i as usize];
                match e.goal {
                    G::Avoid(a) => {
                        if self.goals.avoiding.is_some_and(|(_, at)| at.distance_squared(self.pos) < 49.0) {
                            a.sprint
                        } else {
                            a.walk
                        }
                    }
                    _ => e.speed,
                }
            }
            S::Own(ATTACK) => self.feline().map_or(0.8, |f| f.attack_speed),
            S::Own(LIE) => 1.1,
            S::Own(SIT_ON) => 0.8,
            _ => 1.0,
        }
    }

    /// The cat's or ocelot's own goals' movement this tick, when one holds
    /// `MOVE` (or, flagless, the relax goal walks its path).
    pub(super) fn feline_wish<W: MobWorld + ?Sized>(&mut self, w: &W) -> Option<(Option<DVec3>, f64)> {
        let table = super::registered::table(self.kind)?;
        let slot = self.goals.sel.holder(MOVE).map(|g| table[g].slot);
        match slot {
            Some(S::Own(LEAP)) => {
                // `travelInAir`'s 0.91 a tick across, which the air steering
                // leaves undamped (ocelots travel in the air themselves).
                if !self.on_ground && self.kind == MobKind::Cat {
                    self.vel.x *= 0.91;
                    self.vel.z *= 0.91;
                }
                Some((None, 0.0))
            }
            Some(S::Own(ATTACK)) => {
                let speed = self.goal_speed(self.feline().map_or(0.8, |f| f.attack_speed));
                Some((self.follow_path(w, speed, true), speed))
            }
            Some(S::Own(g @ (LIE | SIT_ON))) => {
                let speed = self.goal_speed(if g == LIE { 1.1 } else { 0.8 });
                Some((self.follow_path(w, speed, false), speed))
            }
            _ => {
                let relax =
                    super::registered::index_of(self.kind, S::Own(RELAX)).is_some_and(|i| self.goals.sel.running(i));
                if relax && !self.nav.is_done() {
                    let speed = self.goal_speed(1.1);
                    return Some((self.follow_path(w, speed, false), speed));
                }
                None
            }
        }
    }

    /// After the goals: `customServerAiStep`'s crouch and sprint, and the
    /// attack goal's bite.
    pub(super) fn feline_after_goals(&mut self, wish: Option<(Option<DVec3>, f64)>, events: &mut Vec<EntityEvent>) {
        let wanted = wish.is_some_and(|w| w.0.is_some());
        let modifier = self.feline_move_modifier();
        let (crouching, sprinting) = (wanted && modifier == 0.6, wanted && modifier == 1.33);
        let f = self.feline_mut();
        f.crouching = crouching;
        f.sprinting = sprinting;
        let hit = f.hit.take();
        if let Some(s) = &mut self.ocelot {
            s.crouching = crouching;
            s.sprinting = sprinting;
        }
        let Some(uid) = hit else { return };
        let Some(v) = self.attack_view() else { return };
        let flat = (v.pos - self.pos) * DVec3::new(1.0, 0.0, 1.0);
        self.attack_anim = 0.3;
        events.push(EntityEvent::MobHit {
            target: uid,
            attacker: self.uid,
            damage: 3.0,
            knockback: flat.normalize_or(DVec3::X) * 4.0 + DVec3::Y * 2.0,
            melee: true,
        });
    }

    /// `CatTemptGoal.tick`'s `selectedPlayer` (a player it won't be scared
    /// by): picked one chance in `adjustedTickDelay(600)`, dropped one in
    /// `adjustedTickDelay(500)`.
    pub(super) fn cat_tempt_tick(&mut self, rng: &mut Rng) {
        let player = self.goals.tempt_player;
        let f = self.feline_mut();
        if f.selected.is_none() && rng.next_int(reduced(600) as u32) == 0 {
            f.selected = player;
        } else if rng.next_int(reduced(500) as u32) == 0 {
            f.selected = None;
        }
    }

    /// `CatTemptGoal.canScare` within `TemptGoal.canContinueToUse`: a player
    /// within 6 blocks who moves or turns more than 5 degrees scares the
    /// cat off, unless it is the selected player.
    pub(crate) fn cat_tempt_allowed(&mut self, t: &crate::entity::Target) -> bool {
        let pos = self.pos;
        let f = self.feline_mut();
        let scare = f.selected != Some(t.id);
        match f.tempt_anchor.filter(|(id, _, _)| *id == t.id) {
            Some((_, at, look)) if scare && pos.distance_squared(t.pos) < 36.0 => {
                let turn = |a: DVec3, b: DVec3| {
                    a.length_squared() > 0.5
                        && b.length_squared() > 0.5
                        && ((a.x.atan2(a.z) - b.x.atan2(b.z)).abs().to_degrees() > 5.0
                            || (a.y.clamp(-1.0, 1.0).asin() - b.y.clamp(-1.0, 1.0).asin()).abs().to_degrees() > 5.0)
                };
                if t.pos.distance_squared(at) > 0.01 || turn(t.look, look) {
                    return false;
                }
                f.tempt_anchor = Some((t.id, at, t.look));
            }
            _ => f.tempt_anchor = Some((t.id, t.pos, t.look)),
        }
        true
    }

    /// `SitWhenOrderedToGoal`'s owner-under-attack test for cats.
    pub(crate) fn feline_owner_attacked(&self) -> bool {
        self.feline().is_some_and(|f| f.owner_attacked)
    }

    /// The registered own goal `goal`'s `canUse`.
    pub(super) fn feline_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng, goal: u8) -> bool {
        match goal {
            RELAX => self.relax_can_use(w, ctx),
            LIE => {
                self.tame() && !self.ordered_to_sit() && !self.cat_lying() && self.feline_block_can_use(w, rng, true)
            }
            SIT_ON => self.tame() && !self.ordered_to_sit() && self.feline_block_can_use(w, rng, false),
            LEAP => self.feline_leap_can_use(rng),
            ATTACK => {
                let target = self.feline_target().map(|(u, _)| u);
                self.feline_mut().attack = target;
                target.is_some()
            }
            _ => false,
        }
    }

    pub(super) fn feline_can_continue<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, goal: u8) -> bool {
        match goal {
            RELAX => self.relax_can_continue(ctx),
            LIE => self.feline_block_can_continue(w, true),
            SIT_ON => self.feline_block_can_continue(w, false),
            // `LeapAtTargetGoal.canContinueToUse`: until it lands.
            LEAP => !self.on_ground,
            ATTACK => {
                let Some(v) = self.attack_view() else { return false };
                v.alive
                    && self.pos.distance_squared(v.pos) <= 225.0
                    && (!self.nav.is_done()
                        || self.feline_target().is_some_and(|(u, _)| {
                            self.feline_mut().attack = Some(u);
                            true
                        }))
            }
            _ => false,
        }
    }

    pub(super) fn feline_start<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng, goal: u8) {
        match goal {
            RELAX => self.relax_move(w),
            LIE => self.feline_block_start(w, rng, true),
            SIT_ON => self.feline_block_start(w, rng, false),
            LEAP => self.feline_leap_start(),
            ATTACK => self.pathed = None,
            _ => {}
        }
    }

    pub(super) fn feline_stop(&mut self, rng: &mut Rng, goal: u8) {
        match goal {
            RELAX => self.relax_stop(rng),
            LIE => self.feline_mut().lying = false,
            SIT_ON => self.set_sit_pose(false),
            ATTACK => {
                self.feline_mut().attack = None;
                self.stop_navigation();
            }
            _ => {}
        }
    }

    pub(super) fn feline_tick<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, goal: u8) {
        match goal {
            RELAX => self.relax_tick(w, ctx),
            LIE => self.feline_block_tick(w, true),
            SIT_ON => self.feline_block_tick(w, false),
            ATTACK => self.feline_attack_tick(w),
            _ => {}
        }
    }
}

/// The cat's or ocelot's target goals.
struct Targets<'a, W: MobWorld + ?Sized> {
    m: &'a mut Mob,
    world: &'a W,
    rng: &'a mut Rng,
}

impl<W: MobWorld + ?Sized> Targets<'_, W> {
    /// `TargetingConditions.forCombat().range(16)` with sight, and (v1.12
    /// Track 5) not `isAlliedTo` the prey: the goals run only for untamed
    /// cats and ocelots, which answer by their own team.
    fn conditions(&self, c: &Cand) -> bool {
        c.view.alive
            && !(self.m.team.is_some() && c.team == self.m.team)
            && self.m.pos.distance_squared(c.view.pos) <= FOLLOW_RANGE * FOLLOW_RANGE
            && line_of_sight(self.world, self.m.look_eye(), c.view.pos + DVec3::Y * c.view.eye)
    }

    fn cand(&self, uid: u32) -> Option<Cand> {
        self.m.feline().and_then(|f| f.cands.iter().find(|c| c.uid == uid).copied())
    }
}

impl<W: MobWorld + ?Sized> Host for Targets<'_, W> {
    fn can_use(&mut self, goal: usize) -> bool {
        // `NonTameRandomTargetGoal.canUse`: untamed cats only.
        if self.m.kind == MobKind::Cat && self.m.tame() {
            return false;
        }
        // `randomInterval`: `reducedTickDelay(10)`.
        if self.rng.next_int(reduced(10) as u32) != 0 {
            return false;
        }
        // `getNearestEntity` to the eye, in the box grown 16 every way.
        let eye = self.m.look_eye();
        let kind = self.m.kind;
        let pick = self.m.feline().and_then(|f| {
            f.cands
                .iter()
                .filter(|c| prey(kind, goal, c) && self.conditions(c))
                .min_by(|a, b| a.view.pos.distance_squared(eye).total_cmp(&b.view.pos.distance_squared(eye)))
                .map(|c| c.uid)
        });
        self.m.feline_mut().found = pick;
        pick.is_some()
    }

    fn can_continue(&mut self, goal: usize) -> bool {
        let Some((uid, _)) = self.m.feline_target() else { return false };
        let Some(c) = self.cand(uid) else { return false };
        if self.m.kind == MobKind::Cat {
            // `NonTameRandomTargetGoal.canContinueToUse`: its conditions
            // again (range, sight, the selector).
            return prey(MobKind::Cat, goal, &c) && self.conditions(&c);
        }
        // `TargetGoal.canContinueToUse` (`mustSee` false): alive, not on
        // its team (v1.12 Track 5), within the follow range.
        c.view.alive
            && !(self.m.team.is_some() && c.team == self.m.team)
            && self.m.pos.distance_squared(c.view.pos) <= FOLLOW_RANGE * FOLLOW_RANGE
    }

    fn start(&mut self, _goal: usize) {
        let f = self.m.feline_mut();
        let found = f.found.take();
        f.target = found.and_then(|u| f.cands.iter().find(|c| c.uid == u).map(|c| (u, c.view)));
    }

    fn stop(&mut self, _goal: usize) {
        self.m.feline_mut().target = None;
    }

    fn tick(&mut self, _goal: usize) {}
}

/// The cat's own random draws for its target goals (Java's
/// `mob.getRandom()`), kept out of the shared stream.
fn own_rng(uid: u32, tick: u32) -> Rng {
    let base = (u64::from(uid) << 32) | u64::from(tick);
    Rng::new(base ^ 0xCA75_0CE1_07F0_0D11)
}

impl Entities {
    /// v1.0 second gap round R11c: the cats' and ocelots' target selectors
    /// (before the mobs think), what their goals read of other entities
    /// (prey, the cats lying near, the owner's sleep and attackers), and
    /// the cats' morning gifts.
    pub(in crate::entity) fn feline_upkeep<W: MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &Ctx,
        events: &mut Vec<EntityEvent>,
    ) {
        if !self.mobs.iter().any(|m| matches!(m.kind, MobKind::Cat | MobKind::Ocelot)) {
            return;
        }
        let _ = events;
        self.ensure_mob_ids();
        self.mob_index.rebuild(&self.mobs);
        // The morning wake the bed code reported (`getSleepTimer()` 100 for
        // ten ticks).
        for left in self.cat_wake.values_mut() {
            *left = left.saturating_sub(1);
        }
        self.cat_wake.retain(|_, left| *left > 0);
        let busy: Vec<(u32, DVec3)> = self
            .mobs
            .iter()
            .filter(|m| m.kind == MobKind::Cat && m.alive() && (m.cat_lying() || m.cat_relax_one()))
            .map(|m| (m.uid, m.pos))
            .collect();
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if !matches!(m.kind, MobKind::Cat | MobKind::Ocelot) || !m.alive() || !m.simulation_active {
                continue;
            }
            let (pos, uid, kind) = (m.pos, m.uid, m.kind);
            let owner = m.animal.as_ref().and_then(|a| a.owner);
            let target_uid = m.feline_target().map(|(u, _)| u);
            let attack_uid = m.feline().and_then(|f| f.attack);
            let mut cands = Vec::new();
            let mut push = |j: usize, mobs: &[Mob]| {
                let c = &mobs[j];
                if c.uid == uid || cands.iter().any(|k: &Cand| k.uid == c.uid) {
                    return;
                }
                let wanted = match kind {
                    MobKind::Cat => matches!(c.kind, MobKind::Rabbit | MobKind::Turtle),
                    _ => matches!(c.kind, MobKind::Chicken | MobKind::Turtle),
                };
                if !wanted {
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
            // `getTargetSearchArea`: the box grown 16 every way.
            self.mob_index.visit(pos, FOLLOW_RANGE + 2.0, |j| push(j, &self.mobs));
            for want in [target_uid, attack_uid].into_iter().flatten() {
                if let Some(j) = self.mobs.iter().position(|c| c.uid == want) {
                    push(j, &self.mobs);
                }
            }
            let owner_t = owner.and_then(|o| ctx.players.iter().find(|t| t.id == o));
            let owner_sleep = owner.and_then(|o| {
                let asleep = owner_t.filter(|t| t.sleeping).map(|t| t.sleep_ticks);
                asleep.or_else(|| self.cat_wake.get(&o).map(|left| 100 + (10 - u32::from(*left))))
            });
            // R11f: `handleLieDown`'s sleeping players in the cat's block
            // grown by 2.
            let on_sleeper = self.mobs[i].cat_lying() && {
                let cell = pos.floor();
                let (lo, hi) = (cell - DVec3::splat(2.0), cell + DVec3::splat(3.0));
                ctx.players.iter().any(|t| {
                    let w = DVec3::new(t.shape.half_width, 0.0, t.shape.half_width);
                    let (a, b) = (t.pos - w, t.pos + w + DVec3::Y * t.shape.height);
                    t.sleeping && a.cmplt(hi).all() && b.cmpgt(lo).all()
                })
            };
            let owner_attacked = owner.is_some_and(|o| self.player_hurt_by.contains_key(&o))
                && owner_t.is_some_and(|t| t.pos.distance_squared(pos) < 144.0);
            let full = selector::full_update(self.mobs[i].goals.ticks, uid);
            let mut rng = own_rng(uid, self.mobs[i].goals.ticks);
            let m = &mut self.mobs[i];
            {
                let f = m.feline_mut();
                f.cands = cands;
                f.busy_near = busy
                    .iter()
                    .filter(|(u, p)| *u != uid && p.distance_squared(pos) < 400.0)
                    .map(|(_, p)| *p)
                    .collect();
                f.owner_sleep = owner_sleep;
                f.owner_attacked = owner_attacked;
                f.on_sleeper = on_sleeper;
                // Refresh the target's view, or lose a target that's gone.
                if let Some((u, _)) = f.target {
                    f.target = f.cands.iter().find(|c| c.uid == u).map(|c| (u, c.view));
                }
            }
            let mut sel = m.feline().map(|f| f.tsel).unwrap_or_default();
            sel.tick(&TARGET_SPECS, full, &mut Targets { m, world, rng: &mut rng });
            m.feline_mut().tsel = sel;
        }
        // `giveMorningGift`: a teleport near the cat (or what leads it),
        // then the `cat_morning_gift` loot where it lands.
        for i in 0..self.mobs.len() {
            if self.mobs[i].kind != MobKind::Cat || !self.mobs[i].feline().is_some_and(|f| f.gift) {
                continue;
            }
            self.mobs[i].feline_mut().gift = false;
            self.cat_morning_gift(world, i);
        }
    }

    /// `CatRelaxOnOwnerGoal.giveMorningGift`.
    fn cat_morning_gift<W: MobWorld + ?Sized>(&mut self, world: &W, i: usize) {
        let from = self.mobs[i].leash_pos.unwrap_or(self.mobs[i].pos).floor().as_ivec3();
        let target = from
            + IVec3::new(
                self.rng.next_int(11) as i32 - 5,
                self.rng.next_int(5) as i32 - 2,
                self.rng.next_int(11) as i32 - 5,
            );
        let m = &mut self.mobs[i];
        if let Some(to) = random_teleport(world, target, m.shape()) {
            m.pos = to;
            m.previous_pos = to;
            m.nav.stop();
        }
        // `yBodyRot`: this game's body yaw is measured from +X, Java's
        // from +Z (`-sin`, `cos` of Java's angle).
        let cell = m.pos.floor();
        let java = f64::from(m.body_yaw) - std::f64::consts::FRAC_PI_2;
        let at = DVec3::new(cell.x - java.sin(), cell.y, cell.z + java.cos());
        // v1.7 Track 2: a pack's `gameplay/cat_morning_gift` rolls instead.
        if let Some(stacks) = self.pack_gift("minecraft:gameplay/cat_morning_gift", Some(i), at) {
            for stack in stacks {
                self.scatter(stack, at);
            }
            return;
        }
        let item = crate::entity::animals::cat_gift_roll(&mut self.rng);
        self.scatter(crate::inventory::Stack::new(item, 1), at);
    }
}

/// `#dangerous_for_teleportation` (`#cat_does_not_teleport_to`): fire, soul
/// fire, lava cauldrons, campfires, cactus, magma, sweet berry bushes,
/// wither roses, pointed dripstone, powder snow and (Java 26.4, v1.9
/// Track 2) sulfur spikes and icicles.
fn dangerous_for_teleport(b: Block) -> bool {
    use crate::datapack::game_tags::{BlockTag, block};
    use crate::world::{overworld_blocks as ob, scaffolding, utilities, wither_rose};
    if let Some(v) = block(BlockTag::CatDoesNotTeleportTo, b) {
        return v;
    }
    b.is_fire()
        || b == utilities::LAVA_CAULDRON
        || (utilities::CAMPFIRE.0..utilities::CAMPFIRE.0 + 64).contains(&b.0)
        || b.canonical() == Block::CACTUS
        || b == Block::MAGMA
        || (ob::SWEET_BERRY_BUSH.0..=ob::SWEET_BERRY_BUSH.0 + 3).contains(&b.0)
        || b == wither_rose::WITHER_ROSE
        || crate::world::speleothem::of(b).is_some()
        || b == scaffolding::POWDER_SNOW
}

/// `LivingEntity.randomTeleport(x, y, z, false, CAT_DOES_NOT_TELEPORT_TO)`
/// aimed at the corner of `target`: down to the first block that blocks
/// motion (`#entities_can_teleport_to`); that block not forbidden, and the
/// body fitting there out of liquid and clear of forbidden blocks.
fn random_teleport<W: MobWorld + ?Sized>(w: &W, target: IVec3, shape: crate::physics::Shape) -> Option<DVec3> {
    if !w.loaded(target) {
        return None;
    }
    let mut pos = target;
    let mut y = f64::from(target.y);
    // `level.getMinY()`: the lowest world in this game starts at -64.
    while pos.y > -64 {
        pos.y -= 1;
        let state = w.block(pos).unwrap_or(Block::AIR);
        if crate::physics::teleport_floor(state) {
            if dangerous_for_teleport(state) {
                return None;
            }
            let to = DVec3::new(f64::from(target.x), y, f64::from(target.z));
            let fits = !crate::physics::overlaps_solid(w, to, shape)
                && !crate::physics::touches_block(w, to, shape, |b| b.is_fluid() || b.holds_water())
                && !crate::physics::touches_block(w, to, shape, dangerous_for_teleport);
            return fits.then_some(to);
        }
        y -= 1.0;
    }
    None
}
