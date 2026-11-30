//! v1.0 second gap round R11c: rabbits on the shared goal selector
//! ([`super::selector`]), from Java 26.3's `Rabbit`.
//!
//! `Rabbit.registerGoals`, in registration order:
//!
//! | Priority | Goal | Flags |
//! |---|---|---|
//! | 1 | `FloatGoal` | jump (every tick) |
//! | 1 | `ClimbOnTopOfPowderSnowGoal` | jump (every tick) |
//! | 1 | `RabbitPanicGoal(2.2)` | move |
//! | 2 | `BreedGoal(0.8)` | move, look |
//! | 3 | `TemptGoal(1.0, #rabbit_food, false)` | move, look |
//! | 4 | `RabbitAvoidEntityGoal<Player>(8, 2.2, 2.2)` | move |
//! | 4 | `RabbitAvoidEntityGoal<Wolf>(10, 2.2, 2.2)` | move |
//! | 4 | `RabbitAvoidEntityGoal<Monster>(4, 2.2, 2.2)` | move |
//! | 5 | `RaidGardenGoal` (`MoveToBlockGoal(0.7, 16)`) | move, jump (every tick) |
//! | 6 | `WaterAvoidingRandomStrollGoal(0.6)` | move |
//! | 11 | `LookAtPlayerGoal(10)` | look |
//!
//! `RaidGardenGoal` is ported as Java has it, including its
//! `canContinueToUse`, which asks `isValidTarget` again: that answers no
//! once `canRaid` is set, so a raid that doesn't reach the carrot within
//! the ticks before the next full update ends there (the goal still eats a
//! carrot it reaches on its start tick or the one after).
//!
//! `customServerAiStep` counts `moreCarrotTicks` down by `nextInt(3)` a
//! tick; it is saved (`MoreCarrotTicks`, here `more_carrot_ticks` in the
//! animal state). The killer bunny (`Variant.EVIL`, with its own attack
//! goals) has no natural spawn in 26.3 and isn't in this game.
use glam::{DVec3, IVec3};

use super::registered::{Reg, Slot as S, r};
use super::selector::{JUMP, LOOK, MOVE, every_tick, reduced, spec};
use super::{Mob, MobKind};
use crate::entity::{EntityEvent, MobWorld, Rng};
use crate::world::block::{Block, Crop};

/// The rabbit's own goals ([`S::Own`]).
pub(super) const CLIMB: u8 = 0;
pub(super) const RAID: u8 = 1;

/// `Rabbit.registerGoals` (`goals::RABBIT` is panic, breed, tempt, the
/// three avoid goals, stroll).
pub(super) const RABBIT: &[Reg] = &[
    r(every_tick(1, JUMP), S::Float),
    r(every_tick(1, JUMP), S::Own(CLIMB)),
    r(spec(1, MOVE), S::Table(0)),
    r(spec(2, MOVE | LOOK), S::Table(1)),
    r(spec(3, MOVE | LOOK), S::Table(2)),
    r(spec(4, MOVE), S::Table(3)),
    r(spec(4, MOVE), S::Table(4)),
    r(spec(4, MOVE), S::Table(5)),
    r(every_tick(5, MOVE | JUMP), S::Own(RAID)),
    r(spec(6, MOVE), S::Table(6)),
    r(spec(11, LOOK), S::Look(0)),
];

/// `RaidGardenGoal`'s state (`MoveToBlockGoal` and its own flags).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Raid {
    next_start: i32,
    try_ticks: i32,
    max_stay: i32,
    block: IVec3,
    reached: bool,
    wants_to_raid: bool,
    can_raid: bool,
}

/// `Blocks.POWDER_SNOW`.
fn powder_snow(b: Block) -> bool {
    b == crate::world::scaffolding::POWDER_SNOW
}

impl Mob {
    fn raid(&self) -> Raid {
        self.goals.raid
    }

    /// `Entity.isInPowderSnow`/`wasInPowderSnow`: the box touches powder
    /// snow.
    pub(crate) fn in_powder_snow<W: crate::physics::BlockSource + ?Sized>(&self, w: &W) -> bool {
        crate::physics::touches_block(w, self.pos, self.shape(), powder_snow)
    }

    /// `ClimbOnTopOfPowderSnowGoal.canUse`: in powder snow, a kind that
    /// walks on it, and powder snow or nothing solid above.
    fn climb_can_use<W: MobWorld + ?Sized>(&self, w: &W) -> bool {
        if !self.in_powder_snow(w) || !matches!(self.kind, MobKind::Rabbit | MobKind::Endermite | MobKind::Silverfish | MobKind::Fox) {
            return false;
        }
        let above = self.pos.floor().as_ivec3() + IVec3::Y;
        w.block(above).is_some_and(|b| powder_snow(b) || !b.is_solid())
    }

    /// `RaidGardenGoal.isValidTarget`: farmland (`#supports_crops`) under a
    /// ripe carrot, while the rabbit wants to raid and hasn't found one yet;
    /// finding one sets `canRaid`.
    fn raid_valid<W: MobWorld + ?Sized>(&mut self, w: &W, p: IVec3) -> bool {
        let r = self.goals.raid;
        if w.block(p).is_some_and(|b| b.is_farmland()) && r.wants_to_raid && !r.can_raid {
            if w.block(p + IVec3::Y).and_then(Block::as_crop) == Some((Crop::Carrot, 7)) {
                self.goals.raid.can_raid = true;
                return true;
            }
        }
        false
    }

    /// `RaidGardenGoal.canUse`: with `mobGriefing`, `wantsMoreFood` read
    /// when the wait is over, then `MoveToBlockGoal.canUse`.
    fn raid_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng) -> bool {
        if self.goals.raid.next_start <= 0 {
            if !self.griefing {
                return false;
            }
            let wants = self.animal.as_ref().is_none_or(|a| a.more_carrot_ticks <= 0);
            let r = &mut self.goals.raid;
            r.can_raid = false;
            r.wants_to_raid = wants;
        }
        let r = &mut self.goals.raid;
        if r.next_start > 0 {
            r.next_start -= 1;
            return false;
        }
        r.next_start = reduced(200 + rng.next_int(200) as i32);
        // `findNearestBlock` (16 across, 1 up and down) with the side
        // effects of `isValidTarget`.
        let base = self.pos.floor().as_ivec3();
        let next = |v: i32| if v > 0 { -v } else { 1 - v };
        let mut y = 0;
        while y <= 1 {
            for ring in 0..16 {
                let mut x = 0;
                while x <= ring {
                    let mut z = if x < ring && x > -ring { ring } else { 0 };
                    while z <= ring {
                        let p = base + IVec3::new(x, y - 1, z);
                        if self.within_home(p) && self.raid_valid(w, p) {
                            self.goals.raid.block = p;
                            return true;
                        }
                        z = next(z);
                    }
                    x = next(x);
                }
            }
            y = next(y);
        }
        false
    }

    /// `RaidGardenGoal.canContinueToUse`: `canRaid` and
    /// `MoveToBlockGoal.canContinueToUse` (whose `isValidTarget` refuses
    /// once `canRaid` is set).
    fn raid_can_continue<W: MobWorld + ?Sized>(&mut self, w: &W) -> bool {
        let r = self.raid();
        r.can_raid && r.try_ticks >= -r.max_stay && r.try_ticks <= 1200 && self.raid_valid(w, r.block)
    }

    /// `MoveToBlockGoal.start`.
    fn raid_start<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng) {
        let r = &mut self.goals.raid;
        r.try_ticks = 0;
        let bound = rng.next_int(1200) + 1200;
        r.max_stay = rng.next_int(bound) as i32 + 1200;
        let target = r.block + IVec3::Y;
        let speed = self.goal_speed(0.7);
        self.walk_to(w, target, 1, speed, false);
    }

    /// `RaidGardenGoal.tick` (every tick): `MoveToBlockGoal.tick`, a look at
    /// the crop, and on reaching it the bite: a carrot at age 0 goes, an
    /// older one loses an age (with the break particles); 40
    /// `moreCarrotTicks`; then a 10-tick wait.
    fn raid_tick<W: MobWorld + ?Sized>(&mut self, w: &W, events: &mut Vec<EntityEvent>) {
        let speed = self.goal_speed(0.7);
        let pos = self.pos;
        let r = &mut self.goals.raid;
        let target = r.block + IVec3::Y;
        let close = (target.as_dvec3() + DVec3::splat(0.5)).distance_squared(pos) < 1.0;
        let mut replan = false;
        if close {
            r.reached = true;
            r.try_ticks -= 1;
        } else {
            r.reached = false;
            r.try_ticks += 1;
            replan = r.try_ticks % 40 == 0;
        }
        let (block, reached, can_raid) = (r.block, r.reached, r.can_raid);
        if replan {
            self.walk_to(w, target, 1, speed, false);
        }
        let x = self.max_head_x_rot();
        self.goal_look_at(block.as_dvec3() + DVec3::new(0.5, 1.0, 0.5), 10.0, x);
        if !reached {
            return;
        }
        let crop = block + IVec3::Y;
        if can_raid && let Some(b) = w.block(crop) {
            if let Some((Crop::Carrot, age)) = b.as_crop() {
                let to = if age == 0 { Block::AIR } else { Block::crop(Crop::Carrot, age - 1) };
                events.push(EntityEvent::AnimalBlock { cell: crop, from: b, to });
                if age > 0 {
                    events.push(EntityEvent::DestroyEffect { cell: crop });
                }
                if let Some(a) = &mut self.animal {
                    a.more_carrot_ticks = 40;
                }
            }
        }
        let r = &mut self.goals.raid;
        r.can_raid = false;
        r.next_start = 10;
    }

    /// `Rabbit.customServerAiStep`'s count of `moreCarrotTicks`.
    pub(super) fn rabbit_server_step(&mut self, rng: &mut Rng) {
        if let Some(a) = self.animal.as_mut().filter(|a| a.more_carrot_ticks > 0) {
            a.more_carrot_ticks = (a.more_carrot_ticks - rng.next_int(3) as i32).max(0);
        }
    }

    pub(super) fn rabbit_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng, goal: u8) -> bool {
        match goal {
            CLIMB => self.climb_can_use(w),
            RAID => self.raid_can_use(w, rng),
            _ => false,
        }
    }

    pub(super) fn rabbit_can_continue<W: MobWorld + ?Sized>(&mut self, w: &W, goal: u8) -> bool {
        match goal {
            // `Goal.canContinueToUse` is `canUse`.
            CLIMB => self.climb_can_use(w),
            RAID => self.raid_can_continue(w),
            _ => false,
        }
    }

    pub(super) fn rabbit_start<W: MobWorld + ?Sized>(&mut self, w: &W, rng: &mut Rng, goal: u8) {
        if goal == RAID {
            self.raid_start(w, rng);
        }
    }

    pub(super) fn rabbit_tick<W: MobWorld + ?Sized>(&mut self, w: &W, goal: u8) {
        match goal {
            // `jumpControl.jump()`: `LivingEntity.travel` lifts a mob that
            // jumps after being in powder snow it can walk on 0.2 a tick.
            CLIMB => self.goals.climb_snow = true,
            RAID => {
                let mut events = std::mem::take(&mut self.goals.raid_events);
                self.raid_tick(w, &mut events);
                self.goals.raid_events = events;
            }
            _ => {}
        }
    }

    /// The raid's movement while it holds `MOVE`.
    pub(super) fn rabbit_wish<W: MobWorld + ?Sized>(&mut self, w: &W) -> Option<(Option<DVec3>, f64)> {
        let table = super::registered::table(self.kind)?;
        let g = self.goals.sel.holder(MOVE)?;
        if table[g].slot != S::Own(RAID) {
            return None;
        }
        let speed = self.goal_speed(0.7);
        Some((self.follow_path(w, speed, false), speed))
    }

    /// After the goals: the raid's block changes, and
    /// `customServerAiStep`.
    pub(super) fn rabbit_after_goals(&mut self, rng: &mut Rng, events: &mut Vec<EntityEvent>) {
        events.append(&mut self.goals.raid_events);
        self.rabbit_server_step(rng);
    }

    #[cfg(test)]
    pub(crate) fn rabbit_raid_target(&self) -> Option<IVec3> {
        let r = self.raid();
        r.can_raid.then_some(r.block)
    }
}
