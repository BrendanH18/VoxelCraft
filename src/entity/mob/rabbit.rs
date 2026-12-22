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
//! | 4 | `MeleeAttackGoal(1.4, true)`, the killer bunny's only | move, look (every tick) |
//!
//! `RaidGardenGoal` is ported as Java has it, including its
//! `canContinueToUse`, which asks `isValidTarget` again: that answers no
//! once `canRaid` is set, so a raid that doesn't reach the carrot within
//! the ticks before the next full update ends there (the goal still eats a
//! carrot it reaches on its start tick or the one after).
//!
//! `customServerAiStep` counts `moreCarrotTicks` down by `nextInt(3)` a
//! tick; it is saved (`MoreCarrotTicks`, here `more_carrot_ticks` in the
//! animal state).
//!
//! v1.1 Track 4 (MOB-03a): the killer bunny, `Variant.EVIL` (id 99). It has
//! no natural spawn in 26.3: it comes from `RabbitType` 99 or the
//! `rabbit/variant` component (here `/summon rabbit ~ ~ ~ {RabbitType:99}`)
//! and from breeding, whose kits take a parent's variant. `setVariant` adds
//! its `MeleeAttackGoal(1.4, true)` after `registerGoals` (so last, at 4;
//! the table lists it for every rabbit and only the killer bunny's
//! `canUse` passes), its target selector (`mob::killer_bunny`), 8 armor,
//! 5 more attack damage and, without a custom name, the name "The Killer
//! Bunny"; its `RabbitAvoidEntityGoal`s don't start, and
//! `customServerAiStep` hops it at a target within 4 blocks.
use glam::{DVec3, IVec3};

use super::Mob;
use super::registered::{Reg, Slot as S, r};
use super::selector::{JUMP, LOOK, MOVE, every_tick, reduced, spec};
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
    // v1.1 Track 4: `setVariant(EVIL)`'s `MeleeAttackGoal(this, 1.4, true)`.
    r(every_tick(4, MOVE | LOOK), S::Melee),
];

/// v1.1 Track 4: `Rabbit.Variant.EVIL`'s id, saved as the variant.
pub(crate) const EVIL: u8 = 99;
/// `Rabbit.KILLER_BUNNY`'s name (`entity.minecraft.killer_bunny`).
pub(crate) const KILLER_BUNNY_NAME: &str = "The Killer Bunny";
/// `EVIL_ARMOR_VALUE` and `EVIL_ATTACK_POWER_INCREMENT`.
pub(crate) const EVIL_ARMOR: u32 = 8;
pub(crate) const EVIL_ATTACK_BONUS: f32 = 5.0;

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

/// R11f: `Rabbit`'s movement state, `RabbitMoveControl`'s and
/// `RabbitJumpControl`'s (never saved, as in Java: a new or reloaded
/// rabbit's constructor `setSpeedModifier(0)` wants the world origin, as
/// `MOVE_TO`, at speed 0, so it hops in place until a goal moves it).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hop {
    /// `MoveControl.wantedX/Y/Z`, `speedModifier` and `operation`.
    wanted: DVec3,
    modifier: f64,
    op: Op,
    /// `RabbitMoveControl.nextJumpSpeed`.
    next: f64,
    /// `Rabbit.jumpDelayTicks` and `wasOnGround`.
    delay: i32,
    was_on_ground: bool,
    /// `LivingEntity.jumping` and `noJumpDelay`; `JumpControl.jump`.
    jumping: bool,
    no_jump_delay: i32,
    want_jump: bool,
    /// `Rabbit.jumpTicks` and `jumpDuration`.
    jump_ticks: u8,
    jump_duration: u8,
    /// `getSpeed()` and the forward input (`zza`) the move control set.
    speed: f64,
    zza: f64,
    /// `startJumping` ran this tick (its `RABBIT_JUMP`).
    pub(crate) started: bool,
    /// `jumpFromGround`'s entity event 1: the client's
    /// `spawnSprintParticle` (position, motion, the block's cell and the
    /// block), for the entity pass to draw.
    pub(crate) dust: Option<(DVec3, DVec3, IVec3, Block)>,
    /// v1.1 Track 4: a killer bunny's target's feet (`getTarget`), for
    /// `customServerAiStep`'s hop at it.
    pub(crate) evil_target: Option<DVec3>,
}

impl Default for Hop {
    fn default() -> Self {
        Self {
            wanted: DVec3::ZERO,
            modifier: 0.0,
            op: Op::MoveTo,
            next: 0.0,
            delay: 0,
            was_on_ground: false,
            jumping: false,
            no_jump_delay: 0,
            want_jump: false,
            jump_ticks: 0,
            jump_duration: 0,
            speed: 0.0,
            zza: 0.0,
            started: false,
            dust: None,
            evil_target: None,
        }
    }
}

/// `MoveControl.Operation` (`STRAFE` isn't used by rabbits).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Op {
    Wait,
    MoveTo,
    Jumping,
}

/// `Rabbit.createAttributes`: `MOVEMENT_SPEED` 0.3.
const MOVEMENT_SPEED: f64 = 0.3;
/// `Attributes.GRAVITY`.
const GRAVITY: f64 = 0.08;

impl Hop {
    /// `MoveControl.setWantedPosition` with `RabbitMoveControl`'s
    /// `nextJumpSpeed`.
    fn set_wanted(&mut self, at: DVec3, modifier: f64, in_water: bool) {
        let modifier = if in_water { 1.5 } else { modifier };
        self.wanted = at;
        self.modifier = modifier;
        if self.op != Op::Jumping {
            self.op = Op::MoveTo;
        }
        if modifier > 0.0 {
            self.next = modifier;
        }
    }

    /// `Rabbit.setSpeedModifier`: the navigation's speed and the move
    /// control's wanted position again at `modifier`.
    fn set_speed_modifier(&mut self, modifier: f64, in_water: bool) {
        let at = self.wanted;
        self.set_wanted(at, modifier, in_water);
    }

    /// `startJumping`: `setJumping(true)` (with its sound) and the 15-tick
    /// jump.
    fn start_jumping(&mut self) {
        self.jumping = true;
        self.started = true;
        self.jump_duration = 15;
        self.jump_ticks = 0;
    }
}

impl Mob {
    /// R11f: `Rabbit`'s movement for one Java tick, from the navigation's
    /// wanted position on: `customServerAiStep`'s hop timing,
    /// `RabbitMoveControl.tick` (no speed on the ground between hops),
    /// `MoveControl.tick`, `RabbitJumpControl.tick`, `LivingEntity.aiStep`'s
    /// jump (`jumpFromGround` with `getJumpPower` 0.2, 0.3 or 0.5 and the
    /// slow hop's `moveRelative(0.1, …)`), `travel` and `Rabbit.aiStep`.
    /// `dm` is the motion in blocks a tick after `aiStep` dropped tiny
    /// components.
    pub(super) fn rabbit_hop_tick<W: MobWorld + ?Sized>(&mut self, w: &W, dm: &mut DVec3, in_water: bool, alive: bool) {
        use super::swim::{move_relative, rotlerp};
        let mut h = self.goals.hop;
        h.started = false;
        h.no_jump_delay = (h.no_jump_delay - 1).max(0);
        let lava = self.touching_lava(w);
        let liquid = in_water || lava;
        // The navigation's `setWantedPosition(next node, speedModifier)`
        // (`RabbitMoveControl`'s override: 1.5 in water).
        let node = self.move_ctl.wanted.filter(|_| alive && !self.nav.is_done());
        if let Some(at) = node {
            // The goal's modifier back from the ground speed, to Java's
            // exact value (its `< 2.2` decides the landing delay).
            let modifier = (self.move_ctl.speed / MOVEMENT_SPEED * 1e6).round() / 1e6;
            h.set_wanted(at, modifier, in_water);
        }
        // `FloatGoal` and `ClimbOnTopOfPowderSnowGoal` call
        // `jumpControl.jump()` in their ticks.
        let climb = std::mem::take(&mut self.goals.climb_snow);
        if alive && (liquid && self.float_can_use(w) || climb) {
            h.want_jump = true;
        }
        if alive {
            // `customServerAiStep`.
            if h.delay > 0 {
                h.delay -= 1;
            }
            if self.on_ground {
                if !h.was_on_ground {
                    h.jumping = false;
                    // `checkLandingDelay`.
                    h.delay = if h.modifier < 2.2 { 10 } else { 3 };
                }
                // v1.1 Track 4: the killer bunny with a target within 4
                // blocks faces it, wants its feet at the current modifier
                // and hops (`wasOnGround = true`).
                if h.delay == 0
                    && let Some(t) = h.evil_target.filter(|t| t.distance_squared(self.pos) < 16.0)
                {
                    let yaw = ((t.z - self.pos.z).atan2(t.x - self.pos.x).to_degrees() as f32) - 90.0;
                    self.set_yrot(yaw);
                    h.set_wanted(t, h.modifier, in_water);
                    h.start_jumping();
                    h.was_on_ground = true;
                }
                if !h.want_jump && h.op == Op::MoveTo && h.delay == 0 {
                    // `facePoint` the next node (or the wanted position).
                    let at = node.unwrap_or(h.wanted);
                    let yaw = ((at.z - self.pos.z).atan2(at.x - self.pos.x).to_degrees() as f32) - 90.0;
                    self.set_yrot(yaw);
                    h.start_jumping();
                }
            }
            h.was_on_ground = self.on_ground;
            // `RabbitMoveControl.tick`.
            if self.on_ground && !h.jumping && !h.want_jump {
                h.set_speed_modifier(0.0, in_water);
            } else if h.op == Op::MoveTo || h.op == Op::Jumping {
                h.set_speed_modifier(h.next, in_water);
            }
            let attribute = MOVEMENT_SPEED * self.effects.speed_factor() * self.speed_ratio();
            match h.op {
                Op::MoveTo => {
                    h.op = Op::Wait;
                    let d = h.wanted - self.pos;
                    if d.length_squared() < f64::from(2.500_000_3e-7_f32) {
                        h.zza = 0.0;
                    } else {
                        let yaw = (d.z.atan2(d.x).to_degrees() as f32) - 90.0;
                        let r = rotlerp(self.yrot(), yaw, 90.0);
                        self.set_yrot(r);
                        h.speed = f64::from((h.modifier * attribute) as f32);
                        h.zza = h.speed;
                        let shape = self.shape();
                        let jump = crate::entity::path::steer(
                            w,
                            self.pos,
                            self.yaw,
                            h.wanted,
                            self.step_height() as f32,
                            (shape.half_width * 2.0) as f32,
                        )
                        .is_some_and(|(_, jump)| jump);
                        if jump {
                            h.want_jump = true;
                            h.op = Op::Jumping;
                        }
                    }
                }
                Op::Jumping => {
                    h.speed = f64::from((h.modifier * attribute) as f32);
                    h.zza = h.speed;
                    if self.on_ground || liquid {
                        h.op = Op::Wait;
                    }
                }
                Op::Wait => h.zza = 0.0,
            }
            // `RabbitJumpControl.tick`.
            if std::mem::take(&mut h.want_jump) {
                h.start_jumping();
            }
        } else {
            h.jumping = false;
            h.zza = 0.0;
        }
        // `LivingEntity.aiStep`'s jump.
        let threshold = if self.eye_height() < 0.4 { 0.0 } else { 0.4 };
        if h.jumping {
            let c = self.fluid_contact(w, false);
            let height = if lava { c.lava_height } else { c.water_height };
            let wet = in_water && height > 0.0;
            // `jumpInLiquid` in water (or lava) the rabbit isn't standing in
            // shallowly.
            if (wet || lava) && !(self.on_ground && height <= threshold) {
                dm.y += f64::from(0.04_f32);
            } else if (self.on_ground || wet && height <= threshold) && h.no_jump_delay == 0 {
                self.rabbit_jump_from_ground(w, dm, &h, node);
                h.dust = self.goals.hop.dust.take();
                h.no_jump_delay = 10;
            }
        } else {
            h.no_jump_delay = 0;
        }
        // `travel`.
        let input = DVec3::new(0.0, 0.0, h.zza);
        let falling = dm.y <= 0.0;
        let gravity =
            if falling && self.effects.has(crate::simulation::effects::Effect::SlowFalling) { 0.01 } else { GRAVITY };
        if liquid {
            let from_y = self.pos.y;
            move_relative(dm, f64::from(0.02_f32), input, self.yrot());
            self.java_move(w, dm, self.step_height());
            if in_water {
                *dm *= f64::from(0.8_f32);
                if !(falling && (dm.y - 0.005).abs() >= 0.003 && (dm.y - gravity / 16.0).abs() < 0.003) {
                    dm.y -= gravity / 16.0;
                } else {
                    dm.y = -0.003;
                }
            } else {
                *dm *= 0.5;
                dm.y -= gravity / 4.0;
            }
            let to = self.pos + DVec3::new(dm.x, dm.y + f64::from(0.6_f32) - self.pos.y + from_y, dm.z);
            if self.blocked
                && !crate::physics::overlaps_solid(w, to, self.shape())
                && !crate::physics::touches_block(w, to, self.shape(), |b| b.holds_water() || b.is_lava())
            {
                dm.y = f64::from(0.3_f32);
            }
        } else {
            self.move_ctl.cur = h.speed;
            self.rabbit_travel_in_air(w, dm, input, gravity, h.jumping);
        }
        // `Rabbit.aiStep`: the jump ends 15 ticks after it started.
        if h.jump_ticks != h.jump_duration {
            h.jump_ticks += 1;
        } else if h.jump_duration != 0 {
            h.jump_ticks = 0;
            h.jump_duration = 0;
            h.jumping = false;
        }
        self.goals.hop = h;
    }

    /// `travelInAir`: `getSpeed()` on the ground (by the block's
    /// friction), 0.02 in the air, gravity, 0.98 vertical drag.
    fn rabbit_travel_in_air<W: MobWorld + ?Sized>(
        &mut self,
        w: &W,
        dm: &mut DVec3,
        input: DVec3,
        gravity: f64,
        jumping: bool,
    ) {
        let below = (self.pos - DVec3::Y * 0.5).floor().as_ivec3();
        let f = if self.on_ground { super::swim::friction(w.block(below)) } else { 1.0 };
        let speed = if !self.on_ground {
            f64::from(0.02_f32)
        } else if f > 0.6 {
            self.move_ctl.cur * (0.216 / (f * f * f))
        } else {
            self.move_ctl.cur
        };
        super::swim::move_relative(dm, speed, input, self.yrot());
        // `handleOnClimbable`: 0.15 a tick at most on a ladder or vine.
        let climbable = w.block(self.pos.floor().as_ivec3()).is_some_and(Block::is_climbable);
        if climbable {
            *dm = DVec3::new(dm.x.clamp(-0.15, 0.15), dm.y.max(-0.15), dm.z.clamp(-0.15, 0.15));
        }
        self.java_move(w, dm, self.step_height());
        // Climbing, or out of powder snow it walks on, 0.2 a tick up.
        if (self.blocked || jumping) && (climbable || self.was_in_powder_snow && self.walks_on_powder_snow()) {
            dm.y = 0.2;
        }
        let y = match self.effects.levitation() {
            Some(a) => dm.y + (0.05 * (f64::from(a) + 1.0) - dm.y) * 0.2,
            None => dm.y - gravity,
        };
        let drag = f * f64::from(0.91_f32);
        *dm = DVec3::new(dm.x * drag, y * f64::from(0.98_f32), dm.z * drag);
    }

    /// `Rabbit.jumpFromGround`: `getJumpPower` (0.2 at a speed modifier up
    /// to 0.6, else 0.3; 0.5 up to a node or wanted position more than half
    /// a block higher, or against a wall), times the block's jump factor,
    /// plus Jump Boost; a hop from near rest gets `moveRelative(0.1, (0,
    /// 1.5, 1))` (0.5 up for a baby).
    fn rabbit_jump_from_ground<W: MobWorld + ?Sized>(&mut self, w: &W, dm: &mut DVec3, h: &Hop, node: Option<DVec3>) {
        let mut base = if h.modifier <= 0.6 { 0.2_f32 } else { 0.3 };
        if node.is_some_and(|n| n.y > self.pos.y + 0.5) {
            base = 0.5;
        }
        if self.blocked || h.jumping && h.wanted.y > self.pos.y + 0.5 {
            base = 0.5;
        }
        let here = w.block(self.pos.floor().as_ivec3());
        let below = w.block((self.pos - DVec3::Y * 0.5).floor().as_ivec3());
        let factor = match crate::player::travel::jump_factor(here) {
            1.0 => crate::player::travel::jump_factor(below),
            f => f,
        };
        let boost = self
            .effects
            .get(crate::simulation::effects::Effect::JumpBoost)
            .map_or(0.0, |e| 0.1 * (f32::from(e.amplifier) + 1.0));
        let power = 0.42_f32 * (base / 0.42) * factor + boost;
        if power > 1.0e-5 {
            dm.y = dm.y.max(f64::from(power));
        }
        if h.modifier > 0.0 && dm.x * dm.x + dm.z * dm.z < 0.01 {
            let up = if self.baby { 0.5 } else { 1.5 };
            super::swim::move_relative(dm, f64::from(0.1_f32), DVec3::new(0.0, up, 1.0), self.yrot());
        }
        // Entity event 1: `spawnSprintParticle` from the block under the
        // rabbit (`getOnPosLegacy`), unless it draws nothing (air, fluids).
        let on = (self.pos - DVec3::Y * f64::from(0.2_f32)).floor().as_ivec3();
        if let Some(block) = w.block(on).filter(|b| *b != Block::AIR && !b.is_fluid()) {
            let width = self.shape().half_width * 2.0;
            let here = self.pos.floor().as_ivec3();
            let roll = |seed: u32| f64::from(crate::entity::mob_anim::roll(self.uid, self.tick_count, seed));
            let mut x = self.pos.x + (roll(11) - 0.5) * width;
            let mut z = self.pos.z + (roll(12) - 0.5) * width;
            if here.x != on.x {
                x = x.clamp(f64::from(on.x), f64::from(on.x) + 1.0);
            }
            if here.z != on.z {
                z = z.clamp(f64::from(on.z), f64::from(on.z) + 1.0);
            }
            let vel = DVec3::new(dm.x * -4.0, 1.5, dm.z * -4.0);
            self.goals.hop.dust = Some((DVec3::new(x, self.pos.y + 0.1, z), vel, on, block));
        }
    }

    /// R11f: a hop started this tick (`startJumping`'s `RABBIT_JUMP`).
    pub(crate) fn rabbit_started_jumping(&self) -> bool {
        self.goals.hop.started
    }

    fn raid(&self) -> Raid {
        self.goals.raid
    }

    /// `ClimbOnTopOfPowderSnowGoal.canUse` (R12b's,
    /// [`super::climb_snow`]): was or is in powder snow, walks on it, and
    /// powder snow or nothing solid above.
    fn climb_can_use<W: MobWorld + ?Sized>(&self, w: &W) -> bool {
        self.climb_snow_can_use(w)
    }

    /// `RaidGardenGoal.isValidTarget`: farmland (`#supports_crops`) under a
    /// ripe carrot, while the rabbit wants to raid and hasn't found one yet;
    /// finding one sets `canRaid`.
    fn raid_valid<W: MobWorld + ?Sized>(&mut self, w: &W, p: IVec3) -> bool {
        let r = self.goals.raid;
        if w.block(p).is_some_and(|b| b.is_farmland())
            && r.wants_to_raid
            && !r.can_raid
            && w.block(p + IVec3::Y).and_then(Block::as_crop) == Some((Crop::Carrot, 7))
        {
            self.goals.raid.can_raid = true;
            return true;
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
        if can_raid
            && let Some(b) = w.block(crop)
            && let Some((Crop::Carrot, age)) = b.as_crop()
        {
            let to = if age == 0 { Block::AIR } else { Block::crop(Crop::Carrot, age - 1) };
            // Age 0: `setBlock(AIR, 2)` posts nothing (`destroyBlock` then
            // finds air); older: `gameEvent(BLOCK_CHANGE, rabbit)`.
            let by = (age > 0).then_some(self.uid);
            events.push(EntityEvent::AnimalBlock { cell: crop, from: b, to, by });
            if age > 0 {
                events.push(EntityEvent::DestroyEffect { cell: crop });
            }
            if let Some(a) = &mut self.animal {
                a.more_carrot_ticks = 40;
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
    pub(super) fn rabbit_after_goals<W: MobWorld + ?Sized>(
        &mut self,
        w: &W,
        ctx: &crate::entity::Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) {
        events.append(&mut self.goals.raid_events);
        // v1.1 Track 4: the killer bunny's target for the hop step.
        self.goals.hop.evil_target = if self.is_killer_bunny() { self.bunny_target_feet(ctx) } else { None };
        self.rabbit_server_step(rng);
        // `wasInPowderSnow` for the next tick's climb goal.
        self.was_in_powder_snow = self.in_powder_snow(w);
    }
}

impl Mob {
    /// v1.1 Track 4: a rabbit of `Variant.EVIL`.
    pub fn is_killer_bunny(&self) -> bool {
        self.kind == super::MobKind::Rabbit && self.animal.as_ref().is_some_and(|a| a.variant == EVIL)
    }

    /// v1.1 Track 4: `Rabbit.setVariant`: the variant, and for the killer
    /// bunny its name unless it has one (its goals, armor and attack follow
    /// the variant).
    pub fn set_rabbit_variant(&mut self, variant: u8) {
        if self.kind != super::MobKind::Rabbit {
            return;
        }
        let Some(a) = self.animal.as_mut() else { return };
        a.variant = variant;
        if variant == EVIL && self.name.as_str().is_none() {
            self.name = crate::inventory::StackName::new(KILLER_BUNNY_NAME).unwrap_or_default();
        }
    }
}
