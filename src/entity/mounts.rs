//! Saddleable animals and Java horse attributes, temper, equipment and rider controls.
use super::{Entities, Mob, MobKind, PlayerId, Rng};
use crate::inventory::{Inventory, Stack, stack_from_str, stack_to_string};
use crate::item::Item;
use crate::physics::{self, BlockSource};
use crate::player::{MoveInput, Player};
use crate::session::events::Trigger;
use glam::DVec3;
use serde_json::{Value, json};

/// Mob vehicle ids occupy the upper half; carts keep their existing ids.
pub const MOB_VEHICLE: u32 = 1 << 31;

/// Java's `AbstractHorse` family: temper taming, mount health and inventory, horse fall damage.
pub fn equine(kind: MobKind) -> bool {
    matches!(
        kind,
        MobKind::SkeletonHorse
            | MobKind::ZombieHorse
            | MobKind::Horse
            | MobKind::Donkey
            | MobKind::Mule
            | MobKind::Llama
            | MobKind::TraderLlama
            | MobKind::Camel
            | MobKind::CamelHusk
    )
}
pub fn rideable(kind: MobKind) -> bool {
    equine(kind)
        || matches!(kind, MobKind::Pig | MobKind::Strider | MobKind::HappyGhast)
        || super::nautilus::is_nautilus(kind)
}
/// The camel and the camel husk (`CamelHusk extends Camel`): two seats,
/// sitting, the dash and no taming.
/// R11d: what the camel brain's `LOOK_TARGET` follows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LookAt {
    Player(PlayerId),
    Mob(u32),
}

pub fn camel_like(kind: MobKind) -> bool {
    matches!(kind, MobKind::Camel | MobKind::CamelHusk)
}
/// Mounts with a charged jump (a camel's charge is its dash).
pub fn jumps(kind: MobKind) -> bool {
    matches!(
        kind,
        MobKind::SkeletonHorse
            | MobKind::ZombieHorse
            | MobKind::Horse
            | MobKind::Donkey
            | MobKind::Mule
            | MobKind::Camel
            | MobKind::CamelHusk
    )
}
/// Whether `m` has Java's mount inventory screen (`HasCustomInventoryScreen`
/// opening `HorseInventoryMenu` or, since v1.0 gap Track 3,
/// `NautilusInventoryMenu`): a tame adult horse, donkey, mule, llama, camel
/// or undead horse, or a tame adult nautilus or zombie nautilus.
pub fn has_mount_screen(m: &Mob) -> bool {
    ownable(m.kind) && !m.baby && m.mount.as_ref().is_some_and(|s| s.tame)
}
/// Mounts with an `Owner` reference in their entity data.
pub(crate) fn ownable(kind: MobKind) -> bool {
    equine(kind) || super::nautilus::is_nautilus(kind)
}
/// Donkeys, mules and llamas can carry a chest.
pub fn chested(kind: MobKind) -> bool {
    matches!(kind, MobKind::Donkey | MobKind::Mule) || kind.is_llama()
}
/// Java's `getMaxTemper`: llamas tame within 30 temper, other horses within 100.
pub fn max_temper(kind: MobKind) -> u8 {
    if kind.is_llama() { 30 } else { 100 }
}
/// Carpets are llama decor.
pub fn is_carpet(item: Item) -> bool {
    item.block().is_some_and(|b| b.carpet_color().is_some())
}
/// v1.0 gap Track 3b: what Java's mount inventory screen shows
/// (`AbstractMountInventoryScreen` with `HorseInventoryMenu` or
/// `NautilusInventoryMenu`): the saddle slot at (8, 18), the body slot at
/// (8, 36) with its sprite, and `columns` columns of three chest slots from
/// (80, 18). The vehicle's slots keep their order: 0 the saddle, 1 the body,
/// then the chest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MountScreen {
    pub saddle: bool,
    pub armor: Option<MountArmor>,
    pub columns: usize,
}

/// The body slot's empty sprite: `container/slot/horse_armor`,
/// `llama_armor` or `nautilus_armor_inventory`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MountArmor {
    Horse,
    Llama,
    Nautilus,
}

impl MountScreen {
    /// Java's slot corners (screen pixels from the panel's top left) for
    /// each of the vehicle's slots the screen shows, by slot index.
    pub fn slots(&self) -> Vec<(usize, f32, f32)> {
        let mut out = Vec::with_capacity(2 + self.columns * 3);
        if self.saddle {
            out.push((0, 8.0, 18.0));
        }
        if self.armor.is_some() {
            out.push((1, 8.0, 36.0));
        }
        for i in 0..self.columns * 3 {
            let (x, y) = (i % self.columns, i / self.columns);
            out.push((2 + i, 80.0 + 18.0 * x as f32, 18.0 + 18.0 * y as f32));
        }
        out
    }
}

/// v1.0 gap Track 3b: Java's `AbstractHorse.canPerformRearing`: every horse,
/// donkey, mule and undead horse rears; llamas, trader llamas and camels
/// (and camel husks) don't.
pub fn rears(kind: MobKind) -> bool {
    equine(kind) && !kind.is_llama() && !camel_like(kind)
}

/// v1.0 gap Track 3b: a mount sound Java plays from `Camel` (`CAMEL_SIT`,
/// `CAMEL_STAND`, `CAMEL_DASH`, `CAMEL_DASH_READY`, and `CamelHusk`'s own)
/// or `AbstractHorse.makeMad` (`getAngrySound`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cue {
    CamelSit,
    CamelStand,
    CamelDash,
    CamelDashReady,
    CamelHuskSit,
    CamelHuskStand,
    CamelHuskDash,
    CamelHuskDashReady,
    HorseAngry,
    HorseAngryBaby,
    DonkeyAngry,
    MuleAngry,
    ZombieHorseAngry,
    LlamaAngry,
    /// v1.0 gap Track 2c: `AbstractHorse.playJumpSound` and its overrides.
    HorseJump,
    DonkeyJump,
    MuleJump,
    SkeletonHorseJumpWater,
}

impl Cue {
    pub const ALL: [Cue; 18] = [
        Cue::CamelSit,
        Cue::CamelStand,
        Cue::CamelDash,
        Cue::CamelDashReady,
        Cue::CamelHuskSit,
        Cue::CamelHuskStand,
        Cue::CamelHuskDash,
        Cue::CamelHuskDashReady,
        Cue::HorseAngry,
        Cue::HorseAngryBaby,
        Cue::DonkeyAngry,
        Cue::MuleAngry,
        Cue::ZombieHorseAngry,
        Cue::LlamaAngry,
        Cue::HorseJump,
        Cue::DonkeyJump,
        Cue::MuleJump,
        Cue::SkeletonHorseJumpWater,
    ];

    /// The Java sound event.
    pub fn key(self) -> &'static str {
        match self {
            Cue::CamelSit => "entity.camel.sit",
            Cue::CamelStand => "entity.camel.stand",
            Cue::CamelDash => "entity.camel.dash",
            Cue::CamelDashReady => "entity.camel.dash_ready",
            Cue::CamelHuskSit => "entity.camel_husk.sit",
            Cue::CamelHuskStand => "entity.camel_husk.stand",
            Cue::CamelHuskDash => "entity.camel_husk.dash",
            Cue::CamelHuskDashReady => "entity.camel_husk.dash_ready",
            Cue::HorseAngry => "entity.horse.angry",
            Cue::HorseAngryBaby => "entity.baby_horse.angry",
            Cue::DonkeyAngry => "entity.donkey.angry",
            Cue::MuleAngry => "entity.mule.angry",
            Cue::ZombieHorseAngry => "entity.zombie_horse.angry",
            Cue::LlamaAngry => "entity.llama.angry",
            Cue::HorseJump => "entity.horse.jump",
            Cue::DonkeyJump => "entity.donkey.jump",
            Cue::MuleJump => "entity.mule.jump",
            Cue::SkeletonHorseJumpWater => "entity.skeleton_horse.jump_water",
        }
    }

    /// The cue `kind` (a `baby` or not) plays for `event`, if it has one:
    /// a skeleton horse has no angry sound, and only camels sit and dash.
    pub fn for_event(kind: MobKind, baby: bool, event: Event) -> Option<Cue> {
        let husk = kind == MobKind::CamelHusk;
        Some(match (event, kind) {
            (Event::Sit, MobKind::Camel | MobKind::CamelHusk) => {
                if husk {
                    Cue::CamelHuskSit
                } else {
                    Cue::CamelSit
                }
            }
            (Event::Stand, MobKind::Camel | MobKind::CamelHusk) => {
                if husk {
                    Cue::CamelHuskStand
                } else {
                    Cue::CamelStand
                }
            }
            (Event::Dash, MobKind::Camel | MobKind::CamelHusk) => {
                if husk {
                    Cue::CamelHuskDash
                } else {
                    Cue::CamelDash
                }
            }
            (Event::DashReady, MobKind::Camel | MobKind::CamelHusk) => {
                if husk {
                    Cue::CamelHuskDashReady
                } else {
                    Cue::CamelDashReady
                }
            }
            (Event::Angry, MobKind::Horse) => {
                if baby {
                    Cue::HorseAngryBaby
                } else {
                    Cue::HorseAngry
                }
            }
            (Event::Angry, MobKind::Donkey) => Cue::DonkeyAngry,
            (Event::Angry, MobKind::Mule) => Cue::MuleAngry,
            (Event::Angry, MobKind::ZombieHorse) => Cue::ZombieHorseAngry,
            (Event::Angry, MobKind::Llama | MobKind::TraderLlama) => Cue::LlamaAngry,
            // `playJumpSound`: the donkey's and mule's own; a skeleton horse
            // in water its `jump_water`; every other horse `HORSE_JUMP`.
            (Event::Jump { .. }, MobKind::Donkey) => Cue::DonkeyJump,
            (Event::Jump { .. }, MobKind::Mule) => Cue::MuleJump,
            (Event::Jump { water: true }, MobKind::SkeletonHorse) => Cue::SkeletonHorseJumpWater,
            (Event::Jump { .. }, MobKind::Horse | MobKind::SkeletonHorse | MobKind::ZombieHorse) => Cue::HorseJump,
            _ => return None,
        })
    }
}

/// v1.0 gap Track 3b: what a mount did that makes a sound, before the
/// mount's kind picks the cue ([`Cue::for_event`]). `Ambient` is
/// `RandomStandGoal`'s `getAmbientStandSound` (the ordinary ambient call).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Sit,
    Stand,
    Dash,
    DashReady,
    Angry,
    Ambient,
    /// v1.0 gap Track 2c: `handleStartJump`'s `playJumpSound` (0.4 volume),
    /// in water or not.
    Jump {
        water: bool,
    },
}

/// v1.0 gap Track 3b: `AbstractHorse`'s rearing (`setStanding(20)`).
pub const STAND_TICKS: u8 = 20;
/// `Mob.getAmbientSoundInterval`, `RandomStandGoal`'s reset (`getAmbientStandInterval`).
pub const AMBIENT_STAND_INTERVAL: i32 = 80;

/// `Avatar.DEFAULT_VEHICLE_ATTACHMENT`: a riding player's feet are this far
/// below the seat a vehicle offers.
pub const PLAYER_VEHICLE_ATTACHMENT: f64 = 0.6;
/// Ticks between camel dashes (Java's 55).
pub const DASH_COOLDOWN: u16 = 55;

/// v1.0 gap Track 3: Java 26.3's `Camel` (and `CamelHusk`, which extends
/// it) on its own: the pose clock, sitting dimensions and the two seats.
pub mod camel {
    use super::{Mob, State};
    use glam::DVec3;

    /// `SITDOWN_DURATION_TICKS` and `STANDUP_DURATION_TICKS`.
    pub const SITDOWN_TICKS: u32 = 40;
    pub const STANDUP_TICKS: u32 = 52;
    /// `resetLastPoseChangeTickToFullStand`: `gameTime - 52 - 1`.
    pub const FULL_STAND: u32 = STANDUP_TICKS + 1;
    /// `CamelAi.RandomSitting(20)`: 20 seconds in a pose before changing it.
    pub const RANDOM_SIT_TICKS: u32 = 400;
    /// Pose clocks stop counting here; nothing reads past 400.
    pub const POSE_TIME_CAP: u32 = 1_000_000;
    /// `Attributes.JUMP_STRENGTH` (0.42F) and `MOVEMENT_SPEED` (0.09F).
    pub const JUMP_STRENGTH: f64 = 0.42_f32 as f64;
    pub const MOVEMENT_SPEED: f32 = 0.09;
    /// `RUNNING_SPEED_BONUS`, `DASH_HORIZONTAL_MOMENTUM` and `DASH_VERTICAL_MOMENTUM`.
    pub const RUNNING_SPEED_BONUS: f32 = 0.1;
    pub const DASH_HORIZONTAL: f32 = 22.2222;
    pub const DASH_VERTICAL: f32 = 1.4285;
    /// `MAX_HEAD_Y_ROT`, degrees.
    pub const MAX_HEAD_Y_ROT: f32 = 30.0;
    /// `SITTING_HEIGHT_DIFFERENCE` and `BABY_SCALE`.
    pub const SITTING_HEIGHT_DIFFERENCE: f32 = 1.43;
    pub const BABY_SCALE: f32 = 0.6;

    /// `Camel.getDefaultDimensions`: (width, height) for the pose.
    pub fn dimensions(baby: bool, sitting: bool) -> (f64, f64) {
        match (baby, sitting) {
            (true, true) => (0.95_f32 as f64, 0.425_f32 as f64),
            (true, false) => (0.95_f32 as f64, 1.4_f32 as f64),
            (false, true) => (1.7_f32 as f64, (2.375_f32 - SITTING_HEIGHT_DIFFERENCE) as f64),
            (false, false) => (1.7_f32 as f64, 2.375_f32 as f64),
        }
    }

    /// `Camel.getBodyAnchorAnimationYOffset` at a whole tick: how high a
    /// rider's attachment sits for the front (`front`) or rear seat.
    pub fn body_anchor(s: &State, baby: bool, front: bool) -> f64 {
        let scale = if baby { BABY_SCALE } else { 1.0 };
        let height = dimensions(baby, s.camel_sitting).1;
        let mut offset = height - if baby { 0.09375 } else { 0.375 };
        let difference = scale * SITTING_HEIGHT_DIFFERENCE;
        let drop = difference - scale * 0.2;
        let bottom = difference - drop;
        if s.in_pose_transition() {
            let (duration, half, flex) = if s.camel_sitting {
                (SITDOWN_TICKS, 28, if front { 0.5 } else { 0.1 })
            } else {
                (STANDUP_TICKS, if front { 24 } else { 32 }, if front { 0.6 } else { 0.35 })
            };
            let t = (s.pose_time as f32).clamp(0.0, duration as f32);
            let first = t < half as f32;
            let part = if first { t / half as f32 } else { (t - half as f32) / (duration - half) as f32 };
            let flex_point = difference - flex * drop;
            let lerp = |a: f32, b: f32| a + part * (b - a);
            offset += f64::from(if s.camel_sitting {
                if first { lerp(difference, flex_point) } else { lerp(flex_point, bottom) }
            } else if first {
                lerp(bottom - difference, bottom - flex_point)
            } else {
                lerp(bottom - flex_point, 0.0)
            });
        } else if s.camel_sitting {
            offset += f64::from(bottom);
        }
        offset
    }

    /// `Camel.getPassengerAttachmentPoint` for passenger `index` of
    /// `count`: half a block forward alone or in front, 0.7 back behind
    /// (0.2 further forward for an animal), all times the age scale.
    pub fn attachment(m: &Mob, s: &State, index: usize, count: usize, animal: bool) -> DVec3 {
        let scale = if m.baby { f64::from(BABY_SCALE) } else { 1.0 };
        let front = index == 0;
        let mut offset = 0.5;
        if count > 1 {
            if !front {
                offset = -0.7;
            }
            if animal {
                offset += 0.2;
            }
        }
        let forward = DVec3::new(f64::from(m.yaw.cos()), 0.0, f64::from(m.yaw.sin()));
        m.pos + DVec3::Y * body_anchor(s, m.baby, front) + forward * (offset * scale)
    }
}

/// Java's `AbstractHorse.createOffspringAttribute`: the parents' mean, spread by a
/// triangular random draw, reflected back inside the attribute's natural range.
pub fn offspring_attribute(a: f64, b: f64, min: f64, max: f64, rng: &mut Rng) -> f64 {
    let (a, b) = (a.clamp(min, max), b.clamp(min, max));
    let spread = (a - b).abs() + 0.15 * (max - min) * 2.;
    let draw = (rng.next_f32() as f64 + rng.next_f32() as f64 + rng.next_f32() as f64) / 3. - 0.5;
    let v = (a + b) / 2. + spread * draw;
    if v > max {
        max - (v - max)
    } else if v < min {
        min + (min - v)
    } else {
        v
    }
}

/// Foal stats and coat from its parents (no-op for animals without mount state).
pub(super) fn inherit(child: &mut Mob, a: &Mob, b: &Mob, rng: &mut Rng) {
    let (Some(c), Some(x), Some(y)) = (child.mount.as_mut(), a.mount.as_deref(), b.mount.as_deref()) else { return };
    if !equine(child.kind) {
        return;
    }
    if child.kind == MobKind::Camel {
        return;
    }
    c.max_health = offspring_attribute(x.max_health as f64, y.max_health as f64, 15., 30., rng) as f32;
    if child.kind.is_llama() {
        // Java: a random strength up to the stronger parent's, rarely one more; a parent's coat.
        let top = x.strength.max(y.strength) as u32 + u32::from(rng.chance(0.03));
        c.strength = (1 + rng.next_int(top.max(1))).min(5) as u8;
        c.variant = if rng.chance(0.5) { x.variant } else { y.variant };
        child.health = c.max_health;
        return;
    }
    c.speed = offspring_attribute(x.speed, y.speed, 0.1125, 0.3375, rng);
    c.jump = offspring_attribute(x.jump, y.jump, 0.4, 1., rng);
    if child.kind == MobKind::Horse {
        // Java: each parent's coat 4/9 of the time, otherwise a random one; markings likewise.
        let mut pick = |p: u8, q: u8, n: u32| match rng.next_int(9) {
            0..=3 => p,
            4..=7 => q,
            _ => rng.next_int(n) as u8,
        };
        c.variant = pick(x.variant, y.variant, 7);
        c.marking = pick(x.marking, y.marking, 5);
    }
    child.health = c.max_health;
}

pub struct State {
    pub tame: bool,
    pub temper: u8,
    pub owner: Option<PlayerId>,
    /// A template or command can name a player who isn't online yet.
    /// Keep that identity even after finding a local player number.
    pub(crate) owner_uuid: Option<super::holder::Uuid>,
    pub rider: Option<PlayerId>,
    pub max_health: f32,
    /// Java movement_speed attribute, converted to blocks/sec by control().
    pub speed: f64,
    pub jump: f64,
    pub variant: u8,
    pub marking: u8,
    pub chest: bool,
    /// v1.14 Track 5: ticks a mule is in love for (`Animal.inLove`), which
    /// only keeps it from eating another golden food; the kinds that breed
    /// keep theirs with their animal state. Not saved.
    pub(super) love: u16,
    /// Llama strength 1..=5: three chest slots per point.
    pub strength: u8,
    /// A camel's second (rear) seat.
    pub passenger: Option<PlayerId>,
    /// A llama's caravan: the uid of the llama it follows, and where that llama is.
    pub caravan: Option<u32>,
    pub caravan_pos: Option<DVec3>,
    /// R11b, never saved: what `LlamaFollowCaravanGoal` reads of the other
    /// llamas (`Entities::tick_llamas` gathers it each tick): the llama
    /// `canUse` would join, whether the caravan's first llama is leashed
    /// (`firstIsLeashed(this, 0)`), and the goal's `speedModifier` and
    /// `distCheckCounter`.
    pub(super) caravan_offer: Option<u32>,
    pub(super) caravan_led: bool,
    pub(super) caravan_speed: f64,
    pub(super) caravan_check: i32,
    /// R11b, never saved: where the llama's `RangedAttackGoal` target is
    /// (`Entities::tick_llamas` finds it), and its eye.
    pub(super) spit_at: Option<(DVec3, DVec3)>,
    /// Ticks until a camel can dash again (`Camel.dashCooldown`), and
    /// whether it is mid-dash (`Camel.DASH`, never saved).
    pub dash_cooldown: u16,
    pub dashing: bool,
    /// v1.0 gap Track 3: a camel's pose (`Camel.LAST_POSE_CHANGE_TICK`):
    /// whether it sits, and the ticks since it last sat down or stood up
    /// (`getPoseTime`), which time the 40-tick sit and 52-tick stand.
    pub camel_sitting: bool,
    pub pose_time: u32,
    /// The camel brain's idle `RunOne` (`DoNothing`'s ticks left), and
    /// whether a mob rider steers this camel husk (`isMobControlled`).
    pub(super) idle_wait: u16,
    pub(super) mob_controlled: bool,
    /// A LAN replica only needs to know whether to draw reins or suppress
    /// the strider's head turn. It doesn't own the host's passenger list.
    pub(super) replica_ridden: bool,
    /// v1.0 gap Track 3b: the camel brain's `LOOK_TARGET` memory (a player
    /// within 6 blocks, set by `SetEntityLookTargetSometimes` and erased by
    /// `LookAtTargetSink` after 45 to 89 ticks), its ticker, and the sink's
    /// ticks left.
    /// R11d: a mob too (its uid): `AnimalMakeLove`'s partner and
    /// `BabyFollowAdult`'s adult; `FollowTemptation` writes its player.
    pub(super) look_target: Option<(LookAt, DVec3)>,
    pub(super) look_ticker: i32,
    pub(super) look_left: u16,
    /// v1.0 gap Track 2d: a llama's `RangedAttackGoal.attackTime` in ticks
    /// (-1 with no target; not saved, as in Java).
    pub(super) spit_time: i32,
    /// v1.0 gap Track 3b: `BodyRotationControl`'s `headStableTime` and
    /// `lastStableYHeadRot` (radians, VoxelCraft's yaw).
    pub(super) head_stable: u8,
    pub(super) last_stable_head: f32,
    /// v1.0 gap Track 3b: ticks since `Camel.DASH` turned on, for the dash
    /// animation (`dashAnimationState`), and a released jump the server's
    /// `handleStartJump` still has to see (`floor(charge × 100)`).
    pub dash_ticks: u16,
    started_jump: Option<i32>,
    /// v1.0 gap Track 3b: `AbstractHorse`'s rearing: the `FLAG_STANDING`
    /// countdown (`standCounter`), `allowStandSliding`, `RandomStandGoal`'s
    /// `nextStand`, and the client's `standAnim` (now and a tick ago),
    /// which lifts and shifts the rider and drives the rearing animation.
    pub stand_counter: u8,
    allow_stand_sliding: bool,
    next_stand: i32,
    pub stand_anim: f32,
    pub stand_anim_o: f32,
    /// v1.0 gap Track 2c: `AbstractHorse`'s grazing: `FLAG_EATING`
    /// (`EatingHaystack`, saved only while set), `eatingCounter`, the
    /// client's `eatAnim` (now and a tick ago) for the head-down animation,
    /// and the mouth (`FLAG_OPEN_MOUTH`'s `mouthCounter` and `mouthAnim`).
    /// `on_grass` is whether a grass block is under its feet this tick.
    pub eating: bool,
    eating_counter: u8,
    pub eat_anim: f32,
    pub eat_anim_o: f32,
    mouth_counter: u8,
    pub mouth_anim: f32,
    pub mouth_anim_o: f32,
    pub(crate) on_grass: bool,
    /// v1.0 gap Track 3b: sounds this mount made since the last update.
    pub(super) events: Vec<Event>,
    /// A nautilus's dash cooldown as the rider's jump charge sees it
    /// (`PlayerRideableJumping.getJumpCooldown`), and whether the mount
    /// stood on the ground when the rider let go of jump.
    pub(super) jump_cooldown: i32,
    pub(super) vehicle_on_ground: bool,
    /// Saddle (llamas: unused), horse armor or llama carpet, then fifteen storage slots.
    /// Happy ghasts wear their harness and nautiluses their armor in slot 1.
    pub slots: [Option<Stack>; 17],
    /// A happy ghast's third and fourth seats (`MAX_PASSANGERS` is 4).
    pub seats: [Option<PlayerId>; 2],
    /// The controlling rider's look pitch (radians, positive up) and raw
    /// forward, strafe and jump keys, for flying and swimming mounts that
    /// steer with Java's `getRiddenInput`.
    pub look_pitch: f32,
    pub forward: f32,
    pub strafe: f32,
    pub ascend: bool,
    pub jump_charge: f32,
    /// `LocalPlayer.jumpRidingTicks` (negative for ten ticks after a jump).
    jump_ticks: i32,
    jump_held: bool,
    pending_jump: Option<f32>,
    pub boost_ticks: u16,
    pub boost_total: u16,
    wish: DVec3,
    /// The controlling rider's yaw (radians).
    pub(crate) yaw: f32,
    steering: bool,
    sprinting: bool,
    pub fall_distance: f64,
    pub(super) rider_fall: f32,
    regen_ticks: f32,
}

impl State {
    /// v1.8 Track 7: `PlayerRideableJumping.getJumpCooldown`, which keeps
    /// the jump bar in the locator bar's place (`willPrioritizeJumpInfo`).
    pub fn jump_cooldown(&self) -> i32 {
        self.jump_cooldown
    }

    pub fn new(kind: MobKind, rng: &mut Rng) -> Self {
        let horse = kind == MobKind::Horse;
        let camel = camel_like(kind);
        let max_health = if equine(kind) && !camel && !super::undead_mounts::undead(kind) {
            (15 + rng.next_int(8) + rng.next_int(9)) as f32
        } else {
            kind.max_health()
        };
        let speed = if kind == MobKind::SkeletonHorse {
            f64::from(0.2_f32)
        } else if kind == MobKind::ZombieHorse {
            (9. + rng.next_f32() as f64 + rng.next_f32() as f64 + rng.next_f32() as f64) / f64::from(42.16_f32)
        } else if horse {
            (0.45 + rng.next_f32() as f64 * 0.3 + rng.next_f32() as f64 * 0.3 + rng.next_f32() as f64 * 0.3) * 0.25
        } else if camel {
            0.09
        } else if kind == MobKind::HappyGhast {
            super::happy_ghast::FLYING_SPEED
        } else if super::nautilus::is_nautilus(kind) {
            super::nautilus::movement_speed(kind)
        } else {
            0.175
        };
        // Java: strength 1..=3, or 1..=5 one time in 25.
        let strength = if kind.is_llama() {
            let top = if rng.chance(0.04) { 5 } else { 3 };
            1 + rng.next_int(top) as u8
        } else {
            3
        };
        let jump = if camel {
            camel::JUMP_STRENGTH
        } else if kind == MobKind::ZombieHorse {
            0.5 + (rng.next_f32() as f64 + rng.next_f32() as f64 + rng.next_f32() as f64) / 15.
        } else if horse || kind == MobKind::SkeletonHorse {
            0.4 + rng.next_f32() as f64 * 0.2 + rng.next_f32() as f64 * 0.2 + rng.next_f32() as f64 * 0.2
        } else {
            0.5
        };
        Self {
            // Camels need no taming, only a saddle; nautiluses are tamed with pufferfish.
            tame: (!equine(kind) || camel) && !super::nautilus::is_nautilus(kind),
            temper: 0,
            owner: None,
            owner_uuid: None,
            rider: None,
            max_health,
            speed,
            jump,
            variant: match kind {
                MobKind::Horse => rng.next_int(7) as u8,
                k if k.is_llama() => rng.next_int(4) as u8,
                _ => 0,
            },
            marking: if horse { rng.next_int(5) as u8 } else { 0 },
            chest: false,
            love: 0,
            strength,
            passenger: None,
            caravan: None,
            caravan_pos: None,
            caravan_offer: None,
            caravan_led: false,
            caravan_speed: 2.1,
            caravan_check: 0,
            spit_at: None,
            dash_cooldown: 0,
            dashing: false,
            camel_sitting: false,
            pose_time: camel::FULL_STAND,
            idle_wait: 0,
            mob_controlled: false,
            replica_ridden: false,
            look_target: None,
            look_ticker: 0,
            look_left: 0,
            spit_time: -1,
            head_stable: 0,
            last_stable_head: 0.0,
            dash_ticks: 0,
            started_jump: None,
            stand_counter: 0,
            allow_stand_sliding: false,
            next_stand: -AMBIENT_STAND_INTERVAL,
            stand_anim: 0.0,
            stand_anim_o: 0.0,
            eating: false,
            eating_counter: 0,
            eat_anim: 0.0,
            eat_anim_o: 0.0,
            mouth_counter: 0,
            mouth_anim: 0.0,
            mouth_anim_o: 0.0,
            on_grass: false,
            events: Vec::new(),
            jump_cooldown: 0,
            vehicle_on_ground: true,
            slots: [None; 17],
            seats: [None; 2],
            look_pitch: 0.,
            forward: 0.,
            strafe: 0.,
            ascend: false,
            jump_charge: 0.,
            jump_ticks: 0,
            jump_held: false,
            pending_jump: None,
            boost_ticks: 0,
            boost_total: 0,
            wish: DVec3::ZERO,
            yaw: 0.,
            steering: false,
            sprinting: false,
            fall_distance: 0.,
            rider_fall: 0.,
            regen_ticks: 0.,
        }
    }
    pub fn controlled(&self) -> bool {
        self.rider.is_some() && self.steering
    }
    pub(super) fn tame_by(&mut self, player: PlayerId) {
        self.tame = true;
        self.owner = Some(player);
        self.owner_uuid = None;
    }
    #[cfg(test)]
    pub fn pending_jump_for_test(&mut self, charge: f32) {
        self.pending_jump = Some(charge);
    }
    /// The charged jump the rider released, once (a nautilus's dash).
    pub fn take_pending_jump(&mut self) -> Option<f32> {
        self.pending_jump.take()
    }
    pub fn saddled(&self) -> bool {
        self.slots[0].is_some_and(|s| s.item == Item::SADDLE)
    }
    /// v1.10 Track 4: whether anything rides it (`Entity.isVehicle`): a
    /// player in either seat or a mob steering it. `CamelSaddleModel`
    /// shows the reins only then.
    pub fn ridden(&self) -> bool {
        self.rider.is_some() || self.passenger.is_some() || self.mob_controlled || self.replica_ridden
    }
    pub fn slot_count(&self, kind: MobKind) -> usize {
        match kind {
            MobKind::HappyGhast => 2,
            k if super::nautilus::is_nautilus(k) => 2,
            k if k.is_llama() && self.chest => 2 + 3 * self.strength as usize,
            _ if self.chest => 17,
            MobKind::SkeletonHorse | MobKind::ZombieHorse | MobKind::Horse => 2,
            k if k.is_llama() => 2,
            _ => 1,
        }
    }
    pub fn accepts(&self, kind: MobKind, slot: usize, item: Item) -> bool {
        (self.tame || kind == MobKind::HappyGhast) && self.fits(kind, slot, item)
    }
    /// Taming controls player access. Commands can load a saddle or cargo
    /// on a wild mount, which must still be able to read its own save.
    fn fits(&self, kind: MobKind, slot: usize, item: Item) -> bool {
        if kind == MobKind::HappyGhast {
            return slot == 1 && crate::content::harness::colour(item).is_some() && takes_harness(kind);
        }
        if super::nautilus::is_nautilus(kind) {
            return match slot {
                0 => item == Item::SADDLE && takes_saddle(kind),
                1 => super::nautilus::wears(item) && wears_nautilus_armor(kind),
                _ => false,
            };
        }
        match slot {
            0 => item == Item::SADDLE && takes_saddle(kind),
            1 => wears_horse_armor(kind) && horse_material(item).is_some() || kind.is_llama() && is_carpet(item),
            2..=16 => self.chest && slot < self.slot_count(kind),
            _ => false,
        }
    }
    pub fn input(
        &mut self,
        kind: MobKind,
        player: &Player,
        input: MoveInput,
        held: Option<Item>,
        offhand: Option<Item>,
    ) {
        self.wish = player.ride_push(input) / 0.22;
        self.yaw = player.yaw;
        self.look_pitch = player.pitch;
        self.forward = input.forward as f32;
        self.strafe = input.right as f32;
        self.ascend = input.jump;
        self.sprinting = input.sprint;
        let steering_item = match kind {
            MobKind::Pig => Some(Item::CARROT_ON_A_STICK),
            MobKind::Strider => Some(Item::WARPED_FUNGUS_ON_A_STICK),
            _ => None,
        };
        self.steering =
            self.saddled() && self.tame && steering_item.is_none_or(|i| held == Some(i) || offhand == Some(i));
        if kind == MobKind::HappyGhast {
            // `HappyGhast.getControllingPassenger`: a harness; the still
            // timeout is checked where it flies.
            self.steering = self.slots[1].is_some();
        }
        // `LocalPlayer.aiStep`'s riding jump (v1.0 gap Track 3): only for a
        // vehicle the rider controls that `canJump` (saddled; a camel not
        // sitting or changing pose) while its `getJumpCooldown` is 0.
        let camel = camel_like(kind);
        let jumpable =
            (equine(kind) || super::nautilus::is_nautilus(kind)) && self.steering && !(camel && self.refuses_to_move());
        let cooldown = if camel { i32::from(self.dash_cooldown) } else { self.jump_cooldown };
        if jumpable && cooldown == 0 {
            if self.jump_ticks < 0 {
                self.jump_ticks += 1;
                if self.jump_ticks == 0 {
                    self.jump_charge = 0.;
                }
            }
            if self.jump_held && !input.jump {
                self.jump_ticks = -10;
                let amount = (self.jump_charge * 100.0).floor() as i32;
                // `onPlayerJump`: a camel dashes only from the ground; a
                // saddled horse rears (`standIfPossible`, sliding allowed).
                if !camel || self.vehicle_on_ground {
                    self.pending_jump = Some(self.jump_charge);
                }
                if !camel && self.saddled() && rears(kind) {
                    self.allow_stand_sliding = true;
                    self.stand_if_possible(kind);
                }
                // `sendRidingJump`: the server's `handleStartJump` runs
                // when the vehicle `canJump` and the amount is above 0.
                if amount > 0 {
                    self.started_jump = Some(amount);
                }
            } else if !self.jump_held && input.jump {
                self.jump_ticks = 0;
                self.jump_charge = 0.;
            } else if self.jump_held {
                self.jump_ticks += 1;
                self.jump_charge = jump_charge(self.jump_ticks);
            }
        } else {
            self.jump_charge = 0.;
        }
        self.jump_held = input.jump;
    }
    /// `Camel.tick`'s dash bookkeeping, once a tick: the dash ends once
    /// the cooldown is under 50 and the camel is down (on the ground, in a
    /// liquid or riding), and the cooldown counts down.
    pub(super) fn dash_clock(&mut self, settled: bool) {
        if self.dashing && self.dash_cooldown < 50 && settled {
            self.dashing = false;
        }
        // `Camel.tick`: the dash-ready sound as the cooldown runs out.
        if self.dash_cooldown > 0 {
            self.dash_cooldown -= 1;
            if self.dash_cooldown == 0 {
                self.events.push(Event::DashReady);
            }
        }
        self.dash_ticks = if self.dashing { self.dash_ticks.saturating_add(1) } else { 0 };
    }
    /// v1.0 gap Track 3b: `Camel.handleStartJump` for a released jump the
    /// camel `canJump` from (saddled, not sitting or changing pose): the
    /// dash sound and `DASH`, whose change sets a 55-tick cooldown when
    /// none is running (`onSyncedDataUpdated`), even for a release in the
    /// air that didn't dash. `AbstractHorse.handleStartJump` rears.
    pub(super) fn start_jump(&mut self, kind: MobKind, in_water: bool) {
        let Some(_amount) = self.started_jump.take() else { return };
        if !self.saddled() {
            return;
        }
        if camel_like(kind) {
            if self.refuses_to_move() {
                return;
            }
            self.events.push(Event::Dash);
            if !self.dashing {
                self.dashing = true;
                if self.dash_cooldown == 0 {
                    self.dash_cooldown = DASH_COOLDOWN;
                }
            }
        } else if rears(kind) {
            self.allow_stand_sliding = true;
            self.stand_if_possible(kind);
            // v1.0 gap Track 2c: `playJumpSound`.
            self.events.push(Event::Jump { water: in_water });
        }
    }
    /// `AbstractHorse.standIfPossible`: rear for 20 ticks (`setStanding`).
    pub fn stand_if_possible(&mut self, kind: MobKind) {
        if rears(kind) {
            // `setStanding`: rearing ends a meal.
            self.eating = false;
            self.stand_counter = STAND_TICKS;
        }
    }
    /// v1.0 gap Track 2c: `AbstractHorse.canEatGrass` (llamas and camels
    /// don't graze).
    pub fn grazes(kind: MobKind) -> bool {
        rears(kind)
    }
    #[cfg(test)]
    pub(crate) fn started_jump_for_test(&mut self, amount: i32) {
        self.started_jump = Some(amount);
    }
    /// v1.0 gap Track 2c: `AbstractHorse.isImmobile`: grazing or rearing.
    pub fn immobile(&self) -> bool {
        self.eating || self.standing()
    }
    /// v1.0 gap Track 2c: one tick of `AbstractHorse.aiStep`'s grazing (a
    /// 1-in-300 start while nobody rides it and a grass block is under it,
    /// ending after 50 ticks) for a living mount, then `tick`'s
    /// `eatAnim` and `mouthAnim` (`standAnim` zeroes the eating one).
    pub(super) fn eat_tick(&mut self, kind: MobKind, alive: bool, rng: &mut Rng) {
        if !Self::grazes(kind) {
            return;
        }
        if alive {
            let vehicle = self.rider.is_some() || self.passenger.is_some();
            if !self.eating && !vehicle && rng.next_int(300) == 0 && self.on_grass {
                self.eating = true;
            }
            if self.eating {
                self.eating_counter += 1;
                if self.eating_counter > 50 {
                    self.eating_counter = 0;
                    self.eating = false;
                }
            }
        }
        if self.mouth_counter > 0 {
            self.mouth_counter += 1;
            if self.mouth_counter > 30 {
                self.mouth_counter = 0;
            }
        }
        self.eat_anim_o = self.eat_anim;
        self.eat_anim = if self.eating {
            (self.eat_anim + ((1.0 - self.eat_anim) * 0.4 + 0.05)).min(1.0)
        } else {
            (self.eat_anim + ((0.0 - self.eat_anim) * 0.4 - 0.05)).max(0.0)
        };
        if self.standing() {
            self.eat_anim = 0.0;
            self.eat_anim_o = 0.0;
        }
        self.mouth_anim_o = self.mouth_anim;
        self.mouth_anim = if self.mouth_counter > 0 {
            (self.mouth_anim + ((1.0 - self.mouth_anim) * 0.7 + 0.05)).min(1.0)
        } else {
            (self.mouth_anim + ((0.0 - self.mouth_anim) * 0.7 - 0.05)).max(0.0)
        };
    }
    /// v1.0 gap Track 2c: `AbstractHorse.eating`'s `openMouth` when fed.
    pub fn open_mouth(&mut self) {
        self.mouth_counter = 1;
    }
    /// `AbstractHorse.getEatAnim` at `partial` of the way through the tick.
    pub fn eat_anim(&self, partial: f32) -> f32 {
        self.eat_anim_o + (self.eat_anim - self.eat_anim_o) * partial
    }
    /// `AbstractHorse.makeMad`: rear (if it can) and play the angry sound,
    /// unless it already rears.
    pub fn make_mad(&mut self, kind: MobKind) {
        if !self.standing() {
            self.stand_if_possible(kind);
            self.events.push(Event::Angry);
        }
    }
    /// `AbstractHorse.isStanding` (`FLAG_STANDING`): rearing. The rearing
    /// animation reads [`State::stand_anim`].
    pub fn standing(&self) -> bool {
        self.stand_counter > 0
    }
    /// `AbstractHorse.getStandAnim`: the rearing animation's progress at
    /// `partial` of the way through the tick, 0 to 1.
    pub fn stand_anim(&self, partial: f32) -> f32 {
        self.stand_anim_o + (self.stand_anim - self.stand_anim_o) * partial
    }
    /// `AbstractHorse.getRiddenInput` holds a rearing horse on the ground
    /// unless a jump is pending or `allowStandSliding`.
    pub(super) fn rearing_holds(&self, on_ground: bool) -> bool {
        on_ground && self.pending_jump.is_none() && self.standing() && !self.allow_stand_sliding
    }
    /// One tick of `AbstractHorse.tick`'s standing countdown and
    /// `standAnim`, and `RandomStandGoal` (every tick, `requiresUpdateEveryTick`)
    /// for an AI that runs: `nextStand` counts up from -80, and once past 0
    /// a `nextStand`-in-1000 roll resets it and, one time in ten, rears
    /// with the ambient call. `immobile` is `isImmobile` (eating or rearing).
    pub(super) fn rear_tick(&mut self, kind: MobKind, ai: bool, rng: &mut Rng) {
        if !rears(kind) {
            return;
        }
        if ai {
            self.next_stand += 1;
            if self.next_stand > 0 && (rng.next_int(1000) as i32) < self.next_stand {
                self.next_stand = -AMBIENT_STAND_INTERVAL;
                if !self.standing() && rng.next_int(10) == 0 {
                    self.stand_if_possible(kind);
                    self.events.push(Event::Ambient);
                }
            }
        }
        if self.stand_counter > 0 {
            self.stand_counter -= 1;
        }
        self.stand_anim_o = self.stand_anim;
        if self.standing() {
            self.stand_anim = (self.stand_anim + ((1.0 - self.stand_anim) * 0.4 + 0.05)).min(1.0);
        } else {
            self.allow_stand_sliding = false;
            let a = self.stand_anim;
            self.stand_anim = (a + ((0.8 * a * a * a - a) * 0.6 - 0.05)).max(0.0);
        }
    }
    /// The sounds since the last call, oldest first.
    pub(super) fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }
    pub fn rider_sprinting(&self) -> bool {
        self.sprinting
    }
    /// `Camel.isInPoseTransition`: sitting down takes 40 ticks, standing up 52.
    pub fn in_pose_transition(&self) -> bool {
        self.pose_time < if self.camel_sitting { camel::SITDOWN_TICKS } else { camel::STANDUP_TICKS }
    }
    /// `Camel.refuseToMove`: sitting, or between poses.
    pub fn refuses_to_move(&self) -> bool {
        self.camel_sitting || self.in_pose_transition()
    }
    /// `Camel.sitDown` and `standUp`: the pose changes and its clock restarts.
    /// v1.0 gap Track 3b: with Java's `CAMEL_SIT` and `CAMEL_STAND` sounds.
    pub fn sit_down(&mut self) {
        if !self.camel_sitting {
            self.camel_sitting = true;
            self.pose_time = 0;
            self.events.push(Event::Sit);
        }
    }
    pub fn stand_up(&mut self) {
        if self.camel_sitting {
            self.camel_sitting = false;
            self.pose_time = 0;
            self.events.push(Event::Stand);
        }
    }
    /// `Camel.standUpInstantly`: standing, with no transition left.
    pub fn stand_up_instantly(&mut self) {
        self.camel_sitting = false;
        self.pose_time = camel::FULL_STAND;
    }
    pub fn save(&self) -> Value {
        let mut v = json!({"tame":self.tame,"temper":self.temper,"owner":self.owner.map(|p|p.0),"rider":self.rider.map(|p|p.0),
            "health":self.max_health,"speed":self.speed,"jump":self.jump,"variant":self.variant,"marking":self.marking,
            "chest":self.chest,"strength":self.strength,"passenger":self.passenger.map(|p|p.0),
            "slots":self.slots.iter().map(|s|stack_to_string(*s)).collect::<Vec<_>>()});
        if let Some(uuid) = self.owner_uuid {
            v["owner_uuid"] = json!(uuid.to_string());
        }
        // v1.0 gap Track 3: a camel's pose and clock. A mount whose pose
        // never changed (every other mount, a fresh camel) writes the old
        // standing keys, so its record saves byte for byte as before.
        if self.camel_sitting || self.pose_time != camel::FULL_STAND {
            v["camel_sitting"] = json!(self.camel_sitting);
            v["pose_time"] = json!(self.pose_time);
        } else {
            v["sit_ticks"] = json!(0);
            v["stand_ticks"] = json!(0);
        }
        // A happy ghast's third and fourth seats, written only when taken so
        // older mounts save byte for byte as before.
        if self.seats.iter().any(Option::is_some) {
            v["seats"] = json!(self.seats.map(|p| p.map(|p| p.0)));
        }
        // v1.0 gap Track 2c: Java's `EatingHaystack`, written only while it
        // grazes so other mounts save byte for byte as before.
        if self.eating {
            v["eating"] = json!(true);
        }
        // v1.9 Track 6: Java 26.4's `ItemBasedSteering.save`, a pig's or
        // strider's boost, written only while it boosts.
        if self.boost_total > 0 {
            v["item_based_steering"] =
                json!({"boosting": true, "boost_time": self.boost_ticks, "boost_time_total": self.boost_total});
        }
        v
    }
    pub fn load(kind: MobKind, v: &Value) -> Option<Self> {
        use super::equipment::Slot;

        let mut s = Self::new(kind, &mut Rng::new(0));
        s.tame = v["tame"].as_bool()?;
        s.temper = u8::try_from(v["temper"].as_u64()?).ok()?.min(100);
        s.owner = v["owner"].as_u64().and_then(|p| u32::try_from(p).ok()).map(PlayerId);
        if ownable(kind) {
            s.owner_uuid = v["owner_uuid"].as_str().and_then(super::holder::Uuid::parse).filter(|id| id.is_some());
        }
        s.rider = v["rider"].as_u64().and_then(|p| u32::try_from(p).ok()).map(PlayerId);
        s.max_health = v["health"].as_f64()? as f32;
        s.speed = v["speed"].as_f64()?;
        s.jump = v["jump"].as_f64()?;
        // Happy ghasts and nautiluses keep their fixed attribute speeds.
        let speeds =
            if kind == MobKind::HappyGhast || super::nautilus::is_nautilus(kind) { 0.01..=1.2 } else { 0.05..=0.4 };
        // v1.14: a horse no spawn gave strength of its own has 53.
        if !s.max_health.is_finite()
            || !(1. ..=53.).contains(&s.max_health)
            || !speeds.contains(&s.speed)
            || !(0.4..=1.).contains(&s.jump)
        {
            return None;
        }
        s.variant = v["variant"].as_u64()?.min(6) as u8;
        s.marking = v["marking"].as_u64()?.min(4) as u8;
        s.chest = v["chest"].as_bool().unwrap_or(false) && chested(kind);
        s.strength = v["strength"].as_u64().map_or(s.strength, |n| n.clamp(1, 5) as u8);
        s.passenger = v["passenger"].as_u64().and_then(|p| u32::try_from(p).ok()).map(PlayerId);
        s.eating = v["eating"].as_bool().unwrap_or(false) && Self::grazes(kind);
        // `ItemBasedSteering.load`: the total only while boosting.
        let steering = &v["item_based_steering"];
        if steering["boosting"].as_bool().unwrap_or(false) {
            s.boost_total = steering["boost_time_total"].as_u64().map_or(0, |t| t.min(u64::from(u16::MAX)) as u16);
            s.boost_ticks = steering["boost_time"].as_u64().map_or(0, |t| t.min(u64::from(s.boost_total)) as u16);
        }
        if kind == MobKind::HappyGhast
            && let Some(seats) = v["seats"].as_array()
        {
            for (seat, p) in s.seats.iter_mut().zip(seats) {
                *seat = p.as_u64().and_then(|p| u32::try_from(p).ok()).map(PlayerId);
            }
        }
        if camel_like(kind) {
            s.jump = camel::JUMP_STRENGTH;
            if let Some(sitting) = v["camel_sitting"].as_bool() {
                s.camel_sitting = sitting;
                s.pose_time =
                    v["pose_time"].as_u64().map_or(camel::FULL_STAND, |t| t.min(camel::POSE_TIME_CAP as u64) as u32);
            } else if v["sit_ticks"].as_u64().unwrap_or(0) > 0 {
                // Saves before v1.0 gap Track 3 counted down a sit: it is
                // seated, free to stand when its brain chooses.
                s.camel_sitting = true;
                s.pose_time = camel::RANDOM_SIT_TICKS;
            } else if let Some(left) = v["stand_ticks"].as_u64().filter(|&t| t > 0) {
                s.pose_time = camel::STANDUP_TICKS - left.min(u64::from(camel::STANDUP_TICKS)) as u32;
            }
        }
        if kind.is_llama() {
            s.variant = s.variant.min(3);
        }
        for (i, piece) in v["slots"].as_array()?.iter().take(17).enumerate() {
            let stack = stack_from_str(piece.as_str()?)?;
            if let Some(stack) = stack
                && !s.fits(kind, i, stack.item)
            {
                // Commands also accept custom gear. Legacy skeleton horse
                // armor loads so load_nether_mobs can drop it beside the horse.
                let slot = *[Slot::Saddle, Slot::Body].get(i)?;
                let legacy = slot == Slot::Body && kind == MobKind::SkeletonHorse && armor_points(stack.item) > 0;
                if !legacy && !super::worn_gear::wears(kind, slot, &stack) {
                    return None;
                }
            }
            s.slots[i] = stack;
        }
        Some(s)
    }
}

/// Java's `#can_wear_horse_armor` (horse and zombie horse): the animals horse
/// armor's `Equippable` lets on. Skeleton horses have the body slot but no tag.
pub fn wears_horse_armor(kind: MobKind) -> bool {
    use crate::datapack::game_tags::{EntityTag, entity};
    // v1.8 Track 2: a pack's change first.
    entity(EntityTag::CanWearHorseArmor, kind).unwrap_or(matches!(kind, MobKind::Horse | MobKind::ZombieHorse))
}

/// `#can_wear_nautilus_armor`: a pack's change (v1.8 Track 2), else the
/// nautiluses.
pub fn wears_nautilus_armor(kind: MobKind) -> bool {
    use crate::datapack::game_tags::{EntityTag, entity};
    entity(EntityTag::CanWearNautilusArmor, kind).unwrap_or(super::nautilus::is_nautilus(kind))
}

/// `#can_equip_harness`: a pack's change (v1.8 Track 2), else the happy ghast.
pub fn takes_harness(kind: MobKind) -> bool {
    use crate::datapack::game_tags::{EntityTag, entity};
    entity(EntityTag::CanEquipHarness, kind).unwrap_or(kind == MobKind::HappyGhast)
}

/// `#can_equip_saddle` among the kinds with a mount's slots: a pack's
/// change (v1.8 Track 2), else every one but the llama.
pub fn takes_saddle(kind: MobKind) -> bool {
    use crate::datapack::game_tags::{EntityTag, entity};
    entity(EntityTag::CanEquipSaddle, kind).unwrap_or(!kind.is_llama())
}

/// v1.12 Track 4: a capture scene's look for a horse, donkey, mule,
/// skeleton or zombie horse, llama or trader llama
/// (`--spawn kind,x,y,z[,baby],look`), colon-separated: a horse's coat
/// (`Horse.Variant`'s `white`, `creamy`, `chestnut`, `brown`, `black`,
/// `gray`, `dark_brown`) or a llama's (`creamy`, `white`, `brown`,
/// `gray`), a horse's markings (`markings_white`, `markings_whitefield`,
/// `markings_whitedots`, `markings_blackdots`), `saddle`, `chest`, horse
/// armor (`leather`, `leather_<dye>`, `copper`, `iron`, `gold`,
/// `diamond`, `netherite`) and a llama's `carpet_<dye>` (Java's dye
/// names).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Look {
    variant: Option<u8>,
    marking: Option<u8>,
    saddle: bool,
    chest: bool,
    body: Option<Stack>,
}

impl Look {
    /// The look `spec` names for `kind`, or `None` if it names anything
    /// else.
    pub fn parse(kind: MobKind, spec: &str) -> Option<Look> {
        const HORSE: [&str; 7] = ["white", "creamy", "chestnut", "brown", "black", "gray", "dark_brown"];
        const LLAMA: [&str; 4] = ["creamy", "white", "brown", "gray"];
        const MARKINGS: [&str; 4] =
            ["markings_white", "markings_whitefield", "markings_whitedots", "markings_blackdots"];
        const DYES: [&str; 16] = [
            "white",
            "orange",
            "magenta",
            "light_blue",
            "yellow",
            "lime",
            "pink",
            "gray",
            "light_gray",
            "cyan",
            "purple",
            "blue",
            "brown",
            "green",
            "red",
            "black",
        ];
        let llama = matches!(kind, MobKind::Llama | MobKind::TraderLlama);
        let horses = matches!(
            kind,
            MobKind::Horse | MobKind::Donkey | MobKind::Mule | MobKind::SkeletonHorse | MobKind::ZombieHorse
        );
        if !(llama || horses) {
            return None;
        }
        let dye = |name: &str| DYES.iter().position(|&d| d == name).map(|i| crate::color::DyeColor::ALL[i]);
        let coats: &[&str] = match kind {
            MobKind::Horse => &HORSE,
            _ if llama => &LLAMA,
            _ => &[],
        };
        let mut out = Look::default();
        for token in spec.split(':') {
            if let Some(i) = coats.iter().position(|&c| c == token) {
                out.variant = Some(i as u8);
            } else if let Some(i) = MARKINGS.iter().position(|&m| m == token).filter(|_| kind == MobKind::Horse) {
                out.marking = Some(i as u8 + 1);
            } else if token == "saddle" && !llama {
                out.saddle = true;
            } else if token == "chest" && (llama || matches!(kind, MobKind::Donkey | MobKind::Mule)) {
                out.chest = true;
            } else if let Some(colour) = token.strip_prefix("carpet_").filter(|_| llama) {
                out.body = Some(Stack::new(crate::world::block::Block::carpet(dye(colour)?), 1));
            } else if let Some(colour) = token.strip_prefix("leather_").filter(|_| !llama) {
                let plain = Stack::new(Item::LEATHER_HORSE_ARMOR, 1);
                out.body = Some(crate::inventory::components::apply_dyes(plain, &[dye(colour)?])?);
            } else if !llama && !matches!(kind, MobKind::Donkey | MobKind::Mule) {
                let item = match token {
                    "leather" => Item::LEATHER_HORSE_ARMOR,
                    "copper" => crate::equipment::COPPER_HORSE_ARMOR,
                    "iron" => Item::IRON_HORSE_ARMOR,
                    "gold" => Item::GOLDEN_HORSE_ARMOR,
                    "diamond" => Item::DIAMOND_HORSE_ARMOR,
                    "netherite" => crate::equipment::NETHERITE_HORSE_ARMOR,
                    _ => return None,
                };
                out.body = Some(Stack::new(item, 1));
            } else {
                return None;
            }
        }
        Some(out)
    }

    /// Dresses a mount's state in the look.
    pub fn apply(&self, s: &mut State) {
        if let Some(v) = self.variant {
            s.variant = v;
        }
        if let Some(m) = self.marking {
            s.marking = m;
        }
        if self.saddle {
            s.slots[0] = Some(Stack::new(Item::SADDLE, 1));
        }
        s.chest |= self.chest;
        if self.body.is_some() {
            s.slots[1] = self.body;
        }
    }
}

/// Horse armor's material, for the horse armor items only.
fn horse_material(item: Item) -> Option<crate::item::ArmorMaterial> {
    item.body_armor().filter(|(fits, _)| *fits == crate::equipment::BodyArmor::Horse).map(|(_, m)| m)
}

/// Any body armor's material: horse armor, or nautilus armor (v0.15).
fn body_material(item: Item) -> Option<crate::item::ArmorMaterial> {
    item.body_armor().map(|(_, m)| m)
}

/// The armor a horse or nautilus gains from wearing `item` (`ArmorType.BODY`
/// defense); 0 for anything that is not body armor.
pub fn armor_points(item: Item) -> u32 {
    body_material(item).map_or(0, |m| u32::from(m.body_defense()))
}

/// The armor toughness body armor adds (`ArmorMaterial.toughness`).
pub fn armor_toughness(item: Item) -> f32 {
    body_material(item).map_or(0.0, |m| m.toughness())
}

/// The knockback resistance body armor adds (netherite's 0.1).
pub fn armor_knockback_resistance(item: Item) -> f32 {
    body_material(item).map_or(0.0, |m| m.knockback_resistance())
}
/// Java charge peaks after ten ticks then drops toward 0.8 for a long hold.
pub fn jump_charge(ticks: i32) -> f32 {
    if ticks < 10 { ticks as f32 * 0.1 } else { 0.8 + 2. / (ticks - 9) as f32 * 0.1 }
}

/// Java's horse jump height in blocks for a jump strength `j` (the Minecraft Wiki's fit of
/// vanilla's per-tick motion: 1.1 blocks at 0.4 up to 5.3 at 1.0).
fn java_peak(j: f64) -> f64 {
    ((-0.181_758_495_2 * j + 3.689_713_992) * j + 2.128_599_134) * j - 0.343_930_367
}

/// Launch speed (blocks/s) that reaches Java's peak for jump strength `v` under
/// this crate's continuous equine physics: dv/dt = -g - c·v, with g = 32 and c = -20·ln 0.98.
pub fn launch_speed(v: f64) -> f64 {
    const G: f64 = 32.;
    let c = -20. * 0.98f64.ln();
    let peak = |v0: f64| v0 / c - G / (c * c) * (1. + c * v0 / G).ln();
    let target = java_peak(v);
    let (mut lo, mut hi) = (0., 80.);
    for _ in 0..50 {
        let mid = (lo + hi) / 2.;
        if peak(mid) < target { lo = mid } else { hi = mid }
    }
    lo
}

/// `isFood` gates the species' own `handleEating`. Horse and llama
/// nutrition is per item, independent of the items they follow.
fn food_override(kind: MobKind, item: Item) -> Option<bool> {
    use crate::datapack::game_tags::{self, ItemTag};
    let tag = match kind {
        MobKind::Horse | MobKind::Donkey | MobKind::Mule => ItemTag::HorseFood,
        MobKind::ZombieHorse => ItemTag::ZombieHorseFood,
        MobKind::Llama | MobKind::TraderLlama => ItemTag::LlamaFood,
        MobKind::Camel => ItemTag::CamelFood,
        MobKind::CamelHusk => ItemTag::CamelHuskFood,
        _ => return None,
    };
    game_tags::item(tag, item)
}

/// `isFood`: the kind's food tag, as the packs leave it.
pub fn is_food(kind: MobKind, item: Item) -> bool {
    food_override(kind, item).unwrap_or_else(|| food(kind, item).is_some())
}

/// Java `handleEating`: health healed, temper gained and baby growth in ticks.
pub fn food(kind: MobKind, item: Item) -> Option<(f32, u8, i32)> {
    let changed = food_override(kind, item);
    if kind == MobKind::SkeletonHorse || changed == Some(false) {
        return None;
    }
    let mushroom = Item::from_block(crate::world::block::Block::RED_MUSHROOM);
    if kind == MobKind::ZombieHorse && changed.is_none() {
        return (item == mushroom).then_some((3., 3, 0));
    }
    let hay = Item::from_block(crate::world::block::Block::HAY_BALE);
    if kind.is_llama() {
        return match item {
            Item::WHEAT => Some((2., 3, 200)),
            i if i == hay => Some((10., 6, 1800)),
            _ => None,
        };
    }
    if kind == MobKind::Camel {
        return changed.unwrap_or(item == Item::from_block(crate::world::block::Block::CACTUS)).then_some((2., 0, 200));
    }
    // `#camel_husk_food`: a rabbit's foot heals 2; husks never love or grow.
    if kind == MobKind::CamelHusk {
        return changed.unwrap_or(item == Item::RABBIT_FOOT).then_some((2., 0, 0));
    }
    Some(match item {
        Item::SUGAR => (1., 3, 600),
        Item::WHEAT => (2., 3, 400),
        Item::APPLE => (3., 3, 1200),
        Item::CARROT => (3., 3, 1200),
        // `AbstractHorse.handleEating` is also used by zombie horses.
        i if i == mushroom && changed == Some(true) => (3., 3, 0),
        Item::GOLDEN_CARROT => (4., 5, 1200),
        Item::GOLDEN_APPLE | Item::ENCHANTED_GOLDEN_APPLE => (10., 10, 4800),
        i if i == hay => (20., 0, 3600),
        _ => return None,
    })
}

/// R11: `RunAroundLikeCrazyGoal(1.2)` (1, `MOVE`) of an untamed horse with
/// a rider (Java 26.3). `canUse`: a `DefaultRandomPos.getPos(5, 4)` spot,
/// walked at 1.2 (`start`) until the path is done (`canContinueToUse`), then
/// another. `tick` (on the selector's full updates): one chance in
/// `adjustedTickDelay(50)`: with a player aboard, `nextInt(maxTemper) <
/// temper` tames it to them (`tameWithName`), otherwise the temper rises by
/// 5; then the rider is thrown off and the horse is made mad.
fn run_around_like_crazy<W: super::MobWorld + ?Sized>(
    mob: &mut Mob,
    rider: PlayerId,
    world: &W,
    ctx: &super::Ctx,
    rng: &mut Rng,
) -> (Option<DVec3>, f64) {
    let full = mob.goals.full(mob.uid);
    mob.goals.ticks = mob.goals.ticks.wrapping_add(1);
    let speed = mob.goal_speed(1.2);
    if full {
        if mob.nav.is_done()
            && let Some(p) = mob.random_pos(world, ctx, rng, 5, 4, false)
        {
            mob.walk_to(world, p, 0, speed, false);
        }
        if rng.next_int(super::mob::selector::reduced(50) as u32) == 0 {
            let kind = mob.kind;
            let s = mob.mount.as_mut().expect("a mount");
            let max = max_temper(kind);
            if max > 0 && rng.next_int(u32::from(max)) < u32::from(s.temper) {
                s.tame_by(rider);
                mob.reports.push((rider, Trigger::TameAnimal.entity(mob.subject())));
                mob.stop_navigation();
                return (None, 0.0);
            }
            s.temper = (s.temper + 5).min(max);
            s.rider = None;
            s.make_mad(kind);
            mob.stop_navigation();
            return (None, 0.0);
        }
    }
    (mob.follow_path(world, speed, false), speed)
}

impl MobKind {
    /// R11b: a llama or trader llama (`Llama` and its subclass).
    pub fn is_llama(self) -> bool {
        matches!(self, MobKind::Llama | MobKind::TraderLlama)
    }
}

impl Mob {
    /// All the player seats, including the attachment used by `/ride` on
    /// an entity without a saddle or a mount controller.
    pub(super) fn player_riders(&self) -> impl Iterator<Item = PlayerId> + '_ {
        self.mount.iter().flat_map(|s| super::happy_ghast::passengers(s)).chain(self.player_passenger)
    }

    /// R11b: `RunAroundLikeCrazyGoal.canUse` on a registered table: not
    /// steered by a mob, untamed, carrying a rider, and a
    /// `DefaultRandomPos.getPos(5, 4)` spot.
    pub(crate) fn run_around_can_use<W: super::MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &super::Ctx,
        rng: &mut Rng,
    ) -> bool {
        if self.head.carrying_mob || !self.mount.as_ref().is_some_and(|s| !s.tame && s.rider.is_some()) {
            return false;
        }
        self.goals.spot = self.random_pos(world, ctx, rng, 5, 4, false);
        self.goals.spot.is_some()
    }

    /// `canContinueToUse`: untamed, the path not done, still ridden.
    pub(crate) fn run_around_can_continue(&self) -> bool {
        self.mount.as_ref().is_some_and(|s| !s.tame && s.rider.is_some()) && !self.nav.is_done()
    }

    /// `start`: `moveTo` the spot at 1.2.
    pub(crate) fn run_around_start<W: super::MobWorld + ?Sized>(&mut self, world: &W) {
        if let Some(p) = self.goals.spot.take() {
            let speed = self.goal_speed(1.2);
            self.walk_to(world, p, 0, speed, false);
        }
    }

    /// `tick` (full updates): one chance in `adjustedTickDelay(50)`: with a
    /// player aboard, `nextInt(maxTemper) < temper` tames the mount to them,
    /// otherwise its temper rises by 5, the rider is thrown and it is made
    /// mad.
    pub(crate) fn run_around_tick(&mut self, rng: &mut Rng) {
        let kind = self.kind;
        let Some(s) = self.mount.as_mut() else { return };
        let Some(rider) = s.rider.filter(|_| !s.tame) else { return };
        if rng.next_int(super::mob::selector::reduced(50) as u32) != 0 {
            return;
        }
        let max = max_temper(kind);
        if max > 0 && rng.next_int(u32::from(max)) < u32::from(s.temper) {
            s.tame_by(rider);
            self.reports.push((rider, Trigger::TameAnimal.entity(self.subject())));
        } else {
            s.temper = (s.temper + 5).min(max);
            s.rider = None;
            s.make_mad(kind);
        }
        self.stop_navigation();
    }

    /// R11b: `RandomStandGoal.canUse`, on the selector's full updates:
    /// `nextStand` counts up from `-getAmbientStandInterval()`; once past 0 a
    /// `nextStand`-in-1000 roll resets it and, one time in ten, the goal
    /// starts unless the mount is immobile.
    pub(crate) fn random_stand_can_use(&mut self, rng: &mut Rng) -> bool {
        let Some(s) = self.mount.as_mut() else { return false };
        s.next_stand += 1;
        if s.next_stand > 0 && (rng.next_int(1000) as i32) < s.next_stand {
            s.next_stand = -AMBIENT_STAND_INTERVAL;
            return !s.immobile() && rng.next_int(10) == 0;
        }
        false
    }

    /// R11b: `LlamaFollowCaravanGoal.canUse`: not leashed nor in a
    /// caravan, and a llama to follow (`tick_llamas` applied the search,
    /// the 2-block minimum and `firstIsLeashed`): `joinCaravan`.
    pub(crate) fn caravan_can_use(&mut self) -> bool {
        let leashed = self.leash.is_some();
        let Some(s) = self.mount.as_mut() else { return false };
        if leashed || s.caravan.is_some() {
            return false;
        }
        s.caravan = s.caravan_offer;
        s.caravan.is_some()
    }

    /// `canContinueToUse`: in a caravan whose head lives and whose first
    /// llama is leashed; past 26 blocks the speed rises by a fifth up to 3
    /// (each time with `reducedTickDelay(40)` updates of grace), and then
    /// the goal ends once the grace runs out.
    pub(crate) fn caravan_can_continue(&mut self) -> bool {
        let pos = self.pos;
        let Some(s) = self.mount.as_mut() else { return false };
        let Some(head) = s.caravan_pos.filter(|_| s.caravan.is_some() && s.caravan_led) else { return false };
        if pos.distance_squared(head) > 676.0 {
            if s.caravan_speed <= 3.0 {
                s.caravan_speed *= 1.2;
                s.caravan_check = super::mob::selector::reduced(40);
                return true;
            }
            if s.caravan_check == 0 {
                return false;
            }
        }
        if s.caravan_check > 0 {
            s.caravan_check -= 1;
        }
        true
    }

    /// `stop`: `leaveCaravan`, and the speed back to 2.1.
    pub(crate) fn caravan_stop(&mut self) {
        if let Some(s) = self.mount.as_mut() {
            s.caravan = None;
            s.caravan_pos = None;
            s.caravan_speed = 2.1;
        }
    }

    /// `tick` (full updates): unless tied to a fence, walk to two blocks
    /// short of the llama ahead at the goal's speed.
    pub(crate) fn caravan_tick<W: super::MobWorld + ?Sized>(&mut self, world: &W) {
        if matches!(self.leash, Some(super::leash::Leash::Fence(_))) {
            return;
        }
        let Some((head, speed)) = self.mount.as_ref().and_then(|s| Some((s.caravan_pos?, s.caravan_speed))) else {
            return;
        };
        let delta = head - self.pos;
        let goal = self.pos + delta.normalize_or_zero() * (delta.length() - 2.0).max(0.0);
        let speed = self.goal_speed(speed);
        self.walk_to(world, goal.floor().as_ivec3(), 0, speed, false);
    }

    /// The llama's movement while its caravan goal runs.
    fn caravan_move<W: super::MobWorld + ?Sized>(&mut self, world: &W) -> (Option<DVec3>, f64) {
        let speed = self.goal_speed(self.mount.as_ref().map_or(2.1, |s| s.caravan_speed));
        (self.follow_path(world, speed, false), speed)
    }

    /// R11b: the llama's `RangedAttackGoal(1.25, 40, 20)` `canUse` and
    /// `canContinueToUse`: a target its target goals chose
    /// (`tick_llamas`).
    pub(crate) fn spit_target(&self) -> bool {
        self.mount.as_ref().is_some_and(|s| s.spit_at.is_some())
    }

    /// `RangedAttackGoal.stop`: `attackTime = -1`.
    pub(crate) fn spit_stop(&mut self) {
        if let Some(s) = self.mount.as_mut() {
            s.spit_time = -1;
        }
    }

    /// `RangedAttackGoal.tick`'s movement: within 20 blocks the llama stops
    /// (it aims and spits in `tick_llamas`), farther it walks to the target
    /// at 1.25.
    fn spit_move<W: super::MobWorld + ?Sized>(&mut self, world: &W, rng: &mut Rng) -> (Option<DVec3>, f64) {
        let Some((at, eye)) = self.mount.as_ref().and_then(|s| s.spit_at) else { return (None, 0.0) };
        if at.distance_squared(self.pos) <= 400.0 {
            self.stop_navigation();
            return (None, 0.0);
        }
        let speed = self.goal_speed(1.25);
        let sees = super::mob::line_of_sight(world, self.look_eye(), eye);
        (self.pursue(world, at, speed, sees, true, rng), speed)
    }

    /// `RandomStandGoal.start`: `standIfPossible` and the stand sound.
    pub(crate) fn random_stand_start(&mut self) {
        let kind = self.kind;
        if let Some(s) = self.mount.as_mut() {
            s.stand_if_possible(kind);
            s.events.push(Event::Ambient);
        }
    }
}

/// Run before ordinary AI movement. Untamed mounts run and occasionally buck/tame.
/// Tamed unsaddled animals and pigs without a steering item keep their normal AI.
pub(super) fn control<W: super::MobWorld + ?Sized>(
    mob: &mut Mob,
    dt: f64,
    world: &W,
    ctx: &super::Ctx,
    rng: &mut Rng,
) -> Option<(Option<DVec3>, f64)> {
    // v1.2 Track 2c: a happy ghast's goals run while a player rides it (a
    // player passenger leaves the control flags enabled); its Java tick
    // replaces their movement with the ridden travel (`happy_ghast`).
    if mob.kind == MobKind::HappyGhast {
        return None;
    }
    if super::nautilus::is_nautilus(mob.kind) {
        // Swimming mounts travel in their own Java ticks (`nautilus`); a
        // steering rider replaces their AI.
        mob.mount.as_ref()?;
        return (mob.nautilus_controlled() && mob.alive()).then_some((None, 0.));
    }
    let max_health = mob.max_health();
    let steered = mob.steered();
    let s = mob.mount.as_mut()?;
    if mob.health <= 0.0 {
        s.rider = None;
        s.passenger = None;
        return None;
    }
    let ticks = (dt * 20.).round() as u32;
    s.love = s.love.saturating_sub(ticks as u16);
    s.regen_ticks += dt as f32 * 20.;
    if equine(mob.kind) && s.regen_ticks >= 900. {
        mob.health = (mob.health + 1.).min(max_health);
        s.regen_ticks = 0.;
    }
    // v1.0 gap Track 3b: `AbstractHorse`'s rearing a tick at a time;
    // `RandomStandGoal` runs while the AI does (not while it rears). R11b: a
    // registered table runs it in its selector (the horse family's tables,
    // which register `RunAroundLikeCrazyGoal`; pigs and striders don't).
    let registered = super::mob::registered::index_of(mob.kind, super::mob::registered::Slot::RunAround).is_some();
    for _ in 0..ticks {
        let ai = !s.immobile() && !registered;
        s.rear_tick(mob.kind, ai, rng);
        s.eat_tick(mob.kind, mob.health > 0.0, rng);
    }
    if camel_like(mob.kind) {
        // v1.0 gap Track 3: the pose clock, and `Camel.tick` standing a
        // sitting camel up in water. Sitting and standing otherwise come
        // from its brain (`Mob::camel_idle`) and rider; a steered camel's
        // dash clock runs in its ridden tick.
        s.pose_time = s.pose_time.saturating_add(ticks).min(camel::POSE_TIME_CAP);
        if s.camel_sitting && mob.in_water {
            s.stand_up_instantly();
        }
        if !s.controlled() {
            for _ in 0..ticks {
                s.dash_clock(mob.on_ground || mob.in_water || mob.riding.is_some());
            }
        }
    } else {
        s.dash_cooldown = s.dash_cooldown.saturating_sub(ticks as u16);
    }
    // `LivingEntity.aiStep`: a rearing or grazing horse is immobile
    // (`isImmobile`): its AI doesn't run and it walks nowhere.
    if s.immobile() && !s.controlled() {
        return Some((None, 0.));
    }
    // v1.13 Track 3: a mod's intent takes the place of its own goals.
    if steered {
        return None;
    }
    // A caravan llama walks after the one ahead, keeping about two blocks back.
    // R11b: a registered llama runs `LlamaFollowCaravanGoal` instead.
    if !registered
        && s.rider.is_none()
        && let Some(ahead) = s.caravan_pos
    {
        let flat = (ahead - mob.pos) * DVec3::new(1., 0., 1.);
        if flat.length_squared() > 2.5 * 2.5 {
            // `LlamaFollowCaravanGoal` doesn't look (v1.0 gap Track 2c).
            return Some((Some(flat.normalize()), 2.6));
        }
    }
    // R11b: a registered table runs its whole selector here, unless a
    // player steers (the ridden tick below); `RunAroundLikeCrazyGoal` moves
    // the mount, and anything else is left to the mob's AI, which takes this
    // tick's result instead of running the selector again.
    if registered && !(s.tame && s.steering && s.rider.is_some()) {
        let base = mob.run_goals(world, ctx, rng);
        use super::mob::registered::Slot;
        if mob.slot_running(Slot::RunAround) {
            let speed = mob.goal_speed(1.2);
            return Some((mob.follow_path(world, speed, false), speed));
        }
        // R11b: llamas' caravan and spit goals move them here.
        if mob.slot_running(Slot::Caravan) {
            return Some(mob.caravan_move(world));
        }
        if mob.slot_running(Slot::Spit) {
            return Some(mob.spit_move(world, rng));
        }
        mob.goals.pre = Some(base);
        return None;
    }
    let rider = s.rider?;
    if !s.tame {
        return Some(run_around_like_crazy(mob, rider, world, ctx, rng));
    }
    if !s.steering {
        return None;
    }
    // v1.0 Track 7: steered horses take their whole Java tick (and the
    // released jump) in `Mob::equine_ridden_tick`; camels too since v1.0
    // gap Track 3.
    if super::mob::equine::java_ridden(mob.kind) {
        return Some((None, 0.));
    }
    mob.yaw = s.yaw;
    let forward = DVec3::new(mob.yaw.cos() as f64, 0., mob.yaw.sin() as f64);
    if mob.on_ground
        && let Some(charge) = s.pending_jump.take()
    {
        mob.vel.y = launch_speed(s.jump * if charge >= 0.9 { 1. } else { 0.4 + 0.4 * charge as f64 / 0.9 });
    }
    let mut speed = if equine(mob.kind) {
        s.speed * 43.17
    } else if mob.kind == MobKind::Pig {
        2.42
    } else if mob.nether.as_ref().is_some_and(|n| n.cold) {
        1.74
    } else {
        4.14
    };
    if s.boost_total > 0 {
        if s.boost_ticks >= s.boost_total {
            s.boost_total = 0;
            s.boost_ticks = 0;
        } else {
            s.boost_ticks += 1;
            speed *= 1. + 1.15 * (std::f64::consts::PI * s.boost_ticks as f64 / s.boost_total as f64).sin();
        }
    }
    Some((Some(if equine(mob.kind) { s.wish } else { forward }), speed))
}

impl Entities {
    /// Java llama behaviour beyond riding: spit at whoever hurt them (once per hit) and at
    /// wild wolves, scare wild wolves off, and follow a led llama in a caravan.
    ///
    /// R11b: llamas run their goals on the shared selector
    /// ([`super::mob::registered`]). This pass gathers what those goals read
    /// of other mobs: the spit target (`LlamaHurtByTargetGoal`,
    /// `LlamaAttackWolfGoal`) for `RangedAttackGoal`, which aims and spits
    /// here while it runs, and `LlamaFollowCaravanGoal.canUse`'s search.
    pub(super) fn tick_llamas<W: super::MobWorld + ?Sized>(&mut self, world: &W, ctx: &super::Ctx) {
        if !self.mobs.iter().any(|m| matches!(m.kind, MobKind::Llama | MobKind::TraderLlama)) {
            return;
        }
        self.ensure_mob_ids();
        // R11c: each llama's target selector (`mob::llama`), before the
        // mobs think, with what it can see around it.
        self.mob_index.rebuild(&self.mobs);
        let peaceful = self.difficulty == crate::simulation::difficulty::Difficulty::Peaceful;
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if !m.simulation_active || !m.kind.is_llama() || !m.alive() {
                continue;
            }
            let (pos, uid) = (m.pos, m.uid);
            let target = m.llama_target();
            let mut seen = Vec::new();
            let push = |o: &Mob, seen: &mut Vec<super::mob::llama::Seen>| {
                if o.uid != uid && !seen.iter().any(|s: &super::mob::llama::Seen| s.uid == o.uid) {
                    seen.push(super::mob::llama::Seen {
                        uid: o.uid,
                        kind: o.kind,
                        pos: o.pos,
                        eye: o.eye_height(),
                        alive: o.alive(),
                        tame: o.animal.as_ref().is_some_and(|a| a.owner.is_some()),
                    });
                }
            };
            self.mob_index.visit(pos, 42.0, |j| {
                let o = &self.mobs[j];
                if matches!(o.kind, MobKind::Wolf) || o.kind.is_zombie() || o.illager.is_some() {
                    push(o, &mut seen);
                }
            });
            let ai = m.llama_ai();
            let wanted = [target, ai.and_then(|a| a.hurt.map(|h| h.0)), ai.and_then(|a| a.trader_hurt.map(|h| h.0))];
            for foe in wanted.into_iter().flatten() {
                if let super::mob::goals::Foe::Mob(u) = foe
                    && let Some(o) = self.mobs.iter().find(|o| o.uid == u)
                {
                    push(o, &mut seen);
                }
            }
            // The trader that leads a trader llama (`getLeashHolder() instanceof
            // WanderingTrader`), and its last attacker.
            let trader_hurt = m
                .trader
                .as_ref()
                .filter(|_| m.led_by_trader())
                .and_then(|t| self.trader_hurt_by.get(&t.leader).copied());
            let full = super::mob::selector::full_update(m.goals.ticks, uid);
            let mut rng =
                crate::entity::Rng::new(u64::from(uid) << 32 ^ u64::from(m.goals.ticks) ^ 0x11A3_A5B1_7000_0001);
            let m = &mut self.mobs[i];
            m.llama_ai_mut().trader_hurt = trader_hurt;
            m.llama_targets(world, ctx, &seen, peaceful, full, &mut rng);
        }
        // Spitting: Java's LlamaSpit, 1.5 blocks a tick with a little spread,
        // at `getTarget()` (`Llama.spit` aims a third of the way up it).
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if !m.simulation_active || !m.kind.is_llama() || !m.alive() || m.baby {
                continue;
            }
            // v1.0 gap Track 2d: `RangedAttackGoal.tick` looks at the target's
            // eyes every tick it runs (`setLookAt(target, 30, 30)`).
            let target = match m.llama_target() {
                Some(super::mob::goals::Foe::Player(id)) => ctx
                    .players
                    .iter()
                    .find(|t| t.id == id && t.targetable)
                    .map(|t| (t.pos + DVec3::Y * (t.shape.height / 3.0), t.eye())),
                Some(super::mob::goals::Foe::Mob(u)) => self
                    .mobs
                    .iter()
                    .find(|o| o.uid == u && o.alive())
                    .map(|o| (o.pos + DVec3::Y * (o.shape().height / 3.0), o.look_eye())),
                None => None,
            };
            // R11b: the goal starts on the selector's next full update.
            let running = self.mobs[i].slot_running(super::mob::registered::Slot::Spit);
            if let Some(s) = self.mobs[i].mount.as_mut() {
                s.spit_at = target;
            }
            let Some((target, eye)) = target.filter(|_| running) else {
                // `RangedAttackGoal.stop`: `attackTime = -1`.
                if let Some(s) = self.mobs[i].mount.as_mut() {
                    s.spit_time = -1;
                }
                continue;
            };
            let m = &self.mobs[i];
            let head = m.look_eye();
            let mouth = head + (target - head).with_y(0.0).normalize_or_zero() * 0.5;
            let m = &mut self.mobs[i];
            m.set_look_at(eye, super::mob::head::ATTACK_LOOK, super::mob::head::ATTACK_LOOK);
            // `attackTime`: 40 ticks from the first tick (`lerp(d / 20, 40,
            // 40)`), then the spit when it counts down to 0.
            let Some(s) = m.mount.as_mut() else { continue };
            s.spit_time -= 1;
            if s.spit_time < 0 {
                s.spit_time = 40;
            }
            if s.spit_time != 0 || m.attack_cooldown > 0.0 || (target - mouth).length_squared() > 16.0 * 16.0 {
                continue;
            }
            s.spit_time = 40;
            let spit = super::thrown::Thrown::spit(mouth, target, m.uid, &mut self.rng);
            let spit_vel = spit.vel / 20.0;
            self.sculk.shot(mouth, crate::world::vibration::EventSource::mob(m.uid));
            // R16c: `Llama.spit`'s `LLAMA_SPIT` (1, `1 ± 0.2`) at the llama.
            let at = m.pos;
            if !m.silent() {
                self.pending_sounds.push(super::EntityEvent::Sound {
                    sound: super::MobSound::Event(crate::event_cues::Cue::LlamaSpit),
                    pos: at,
                });
            }
            let m = &mut self.mobs[i];
            m.attack_cooldown = 2.0;
            m.attack_anim = 0.3;
            // `Llama.performRangedAttack` sets `didSpit`, which ends the hurt
            // goal (`LlamaHurtByTargetGoal.canContinueToUse`): one spit per
            // provocation. The wolf goal keeps spitting every 40 ticks.
            m.llama_ai_mut().did_spit = true;
            if let Some(s) = m.mount.as_mut() {
                s.spit_at = None;
            }
            self.thrown.push(spit);
            // `LlamaSpit.recreateFromPacket`: seven drops along its way.
            for i in 0..7 {
                let way = spit_vel * DVec3::new(0.4 + 0.1 * f64::from(i), 1.0, 0.4 + 0.1 * f64::from(i));
                let drop = crate::particles::Burst::one(crate::particles::Kind::Spit, mouth, way);
                self.particles.push(crate::particles::Request::Burst(drop));
            }
        }
        // Caravans (`LlamaFollowCaravanGoal`, llamas and trader llamas): per
        // llama its uid, position, whether it is leashed (a trader llama on
        // its trader's lead counts), the llama it follows and whether it
        // lives.
        struct L {
            uid: u32,
            pos: DVec3,
            leashed: bool,
            caravan: Option<u32>,
        }
        let all: Vec<L> = self
            .mobs
            .iter()
            .filter(|m| m.kind.is_llama() && m.alive())
            .map(|m| L {
                uid: m.uid,
                pos: m.pos,
                leashed: m.leash.is_some() || m.led_by_trader(),
                caravan: m.mount.as_ref().and_then(|s| s.caravan),
            })
            .collect();
        let find = |uid: u32| all.iter().find(|l| l.uid == uid);
        let has_tail = |uid: u32| all.iter().any(|l| l.caravan == Some(uid));
        // `firstIsLeashed(llama, counter)`.
        let first_led = |mut uid: u32, mut counter: u32| loop {
            if counter > 8 {
                return false;
            }
            let Some(next) = find(uid).and_then(|l| l.caravan) else { return false };
            match find(next) {
                Some(head) if head.leashed => return true,
                Some(_) => {
                    uid = next;
                    counter += 1;
                }
                None => return false,
            }
        };
        for m in self.mobs.iter_mut().filter(|m| m.simulation_active && m.kind.is_llama()) {
            let (uid, pos) = (m.uid, m.pos);
            let Some(s) = m.mount.as_mut() else { continue };
            // `canUse`'s search in the box grown 9, 4 and 9: the nearest
            // llama in a caravan without a tail, else the nearest leashed one
            // without a tail; not within 2 blocks; it, or its caravan's first
            // llama, leashed.
            let near = |l: &&L| {
                l.uid != uid && (l.pos.x - pos.x).abs() <= 9.0 + 0.9 && (l.pos.z - pos.z).abs() <= 9.0 + 0.9 && {
                    (l.pos.y - pos.y).abs() <= 4.0 + 1.87
                }
            };
            let nearest = |pick: &dyn Fn(&L) -> bool| {
                all.iter()
                    .filter(near)
                    .filter(|l| pick(l) && !has_tail(l.uid))
                    .min_by(|a, b| a.pos.distance_squared(pos).total_cmp(&b.pos.distance_squared(pos)))
            };
            let closest = nearest(&|l| l.caravan.is_some()).or_else(|| nearest(&|l| l.leashed));
            s.caravan_offer = closest
                .filter(|c| c.pos.distance_squared(pos) >= 4.0 && (c.leashed || first_led(c.uid, 1)))
                .map(|c| c.uid);
            s.caravan_led = first_led(uid, 0);
            s.caravan_pos = s.caravan.and_then(find).map(|l| l.pos);
        }
    }
}

impl Entities {
    /// Assign identities before scripted or interactive riding, including newly spawned mobs.
    pub fn ensure_mob_ids(&mut self) {
        for m in &mut self.mobs {
            if m.uid == 0 {
                self.next_uid = self.next_uid.max(1);
                m.uid = self.next_uid;
                self.next_uid = self.next_uid.wrapping_add(1).max(1);
            }
        }
    }
    /// Keep the physical player and camera on their seat, or clear a lost vehicle.
    pub fn seat_player(&self, world: &crate::world::World, player: &mut Player, id: PlayerId) {
        let Some(vehicle) = player.vehicle else { return };
        let seat = self.mount_seat(vehicle, id).or_else(|| self.cart(vehicle)?.seat_for(id));
        if let Some(pos) = seat {
            player.pos = pos;
            player.vel = DVec3::ZERO;
            player.on_ground = true;
        } else {
            // v1.14 Track 3: `LivingEntity.dismountVehicle`: beside a cart
            // that threw the player out, else out of the ground the seat of
            // a broken one dips into.
            player.pos = match self.cart(vehicle) {
                Some(cart) => cart.dismount_position(world),
                None => {
                    super::mob::fit::step_clear(world, player.pos, crate::player::SHAPE, player.collision_context())
                }
            };
            player.vehicle = None;
            player.vel = DVec3::ZERO;
        }
    }
    /// v1.0 Track 7: `AbstractBoat.positionRider` for a player riding a
    /// boat: the boat's turn this tick carries the rider's yaw, kept within
    /// 105° of the boat's heading.
    pub fn turn_boat_rider(&self, player: &mut Player, id: PlayerId) {
        let Some(cart) = player.vehicle.and_then(|v| self.cart(v)) else { return };
        if cart.kind.boat().is_some() && (cart.rider == Some(id) || cart.second_rider == Some(id)) {
            player.yaw = cart.turn_boat_rider(player.yaw);
        }
    }

    /// R11: `AbstractBoat.onPassengerTurned`: a rider's own turn (each mouse
    /// or stick move, through `Entity.turn`) is held within 105° of the
    /// boat's heading (`clampRotation`), without the boat's turn.
    pub fn clamp_boat_rider(&self, player: &mut Player, id: PlayerId) {
        let Some(cart) = player.vehicle.and_then(|v| self.cart(v)) else { return };
        if cart.kind.boat().is_some() && (cart.rider == Some(id) || cart.second_rider == Some(id)) {
            player.yaw = cart.clamp_boat_rider(player.yaw);
        }
    }

    pub fn mount(&self, vehicle: u32) -> Option<&Mob> {
        (vehicle & MOB_VEHICLE != 0)
            .then(|| self.mobs.iter().find(|m| m.uid == vehicle & !MOB_VEHICLE && m.alive()))
            .flatten()
    }
    pub fn mount_mut(&mut self, vehicle: u32) -> Option<&mut Mob> {
        (vehicle & MOB_VEHICLE != 0)
            .then(|| self.mobs.iter_mut().find(|m| m.uid == vehicle & !MOB_VEHICLE && m.alive()))
            .flatten()
    }
    pub fn mount_seat(&self, vehicle: u32, player: PlayerId) -> Option<DVec3> {
        let m = self.mount(vehicle)?;
        if m.player_passenger == Some(player) {
            // v1.12 Track 6: a mob without a seat carries the player on its
            // passenger attachment.
            return Some(super::passengers::seat(m, 0, PLAYER_VEHICLE_ATTACHMENT));
        }
        let s = m.mount.as_ref()?;
        let seat = m.pos + DVec3::Y * (m.shape().height * 0.75 - 0.35);
        if m.kind == MobKind::HappyGhast {
            return super::happy_ghast::seat(m, s, player);
        }
        if super::nautilus::is_nautilus(m.kind) {
            return (s.rider == Some(player)).then(|| super::nautilus::seat(m));
        }
        if !camel_like(m.kind) {
            // v1.0 gap Track 3b: `AbstractHorse.getPassengerAttachmentPoint`
            // lifts the rider 0.15 and moves them 0.7 back as it rears
            // (`standAnimO`).
            let rear = f64::from(s.stand_anim_o) * if m.baby { 0.5 } else { 1.0 };
            let forward = DVec3::new(f64::from(m.yaw.cos()), 0.0, f64::from(m.yaw.sin()));
            let seat = seat + DVec3::Y * (0.15 * rear) - forward * (0.7 * rear);
            return (s.rider == Some(player)).then_some(seat);
        }
        // v1.0 gap Track 3: `Camel.getPassengerAttachmentPoint`, less the
        // player's 0.6 vehicle attachment (`Avatar.DEFAULT_VEHICLE_ATTACHMENT`).
        let count = usize::from(s.rider.is_some()) + usize::from(s.passenger.is_some());
        let index = if s.rider == Some(player) {
            0
        } else if s.passenger == Some(player) {
            usize::from(s.rider.is_some())
        } else {
            return None;
        };
        Some(camel::attachment(m, s, index, count, false) - DVec3::Y * PLAYER_VEHICLE_ATTACHMENT)
    }
    /// v1.0 Track 9: `Camera.alignWithEntity`'s third-person distance for a
    /// rider: the larger of the player's (`own`: `camera_distance` times
    /// `scale`, v1.8 Track 6) and a living mount's (the happy ghast's 8, or
    /// what `/attribute` made it); carts, boats and cushions aren't living.
    pub fn camera_distance(&self, vehicle: Option<u32>, own: f64) -> f64 {
        let mount = vehicle.and_then(|v| self.mount(v)).map_or(own, |m| {
            let default = if m.kind == MobKind::HappyGhast {
                crate::camera::HAPPY_GHAST_CAMERA_DISTANCE
            } else {
                crate::camera::CAMERA_DISTANCE
            };
            m.changed_attribute("camera_distance").unwrap_or(default) * m.changed_attribute("scale").unwrap_or(1.0)
        });
        mount.max(own)
    }
    /// Where a vehicle is: a mount's or a cart, boat or cushion's position.
    pub fn vehicle_pos(&self, id: u32) -> Option<DVec3> {
        if id & MOB_VEHICLE != 0 { self.mount(id).map(|m| m.pos) } else { self.cart(id).map(|c| c.pos) }
    }
    pub fn mount_for_player(&self, player: PlayerId) -> Option<u32> {
        self.mount_for_player_except(player, None)
    }

    /// [`Entities::mount_for_player`] other than `except`: the mount a
    /// rider just boarded from its old vehicle's seat.
    pub fn mount_for_player_except(&self, player: PlayerId, except: Option<u32>) -> Option<u32> {
        self.mobs
            .iter()
            .find(|m| m.alive() && except != Some(MOB_VEHICLE | m.uid) && m.player_riders().any(|p| p == player))
            .map(|m| MOB_VEHICLE | m.uid)
    }

    /// R15d (ENV-01b): `Entity.startRiding` from a seat stops riding first
    /// (`stopRiding` → `removeVehicle`): the old vehicle lets go of
    /// `player` (a mount's rear passenger slides forward, a happy ghast's
    /// riders move up a seat, a cart's second rider takes the first seat),
    /// and the player isn't moved, as the new vehicle seats it. Returns
    /// where the old vehicle is, for its `entity_dismount`.
    pub fn leave_vehicle(&mut self, player: PlayerId, vehicle: u32) -> Option<DVec3> {
        if vehicle & MOB_VEHICLE == 0 {
            let cart = self.cart_mut(vehicle).filter(|c| c.seat_for(player).is_some())?;
            if cart.rider == Some(player) {
                cart.rider = cart.second_rider.take();
            } else {
                cart.second_rider = None;
            }
            return Some(cart.pos);
        }
        let m = self.mount_mut(vehicle)?;
        let pos = m.pos;
        if m.player_passenger == Some(player) {
            m.player_passenger = None;
            return Some(pos);
        }
        if m.kind == MobKind::HappyGhast {
            if !m.player_riders().any(|p| p == player) {
                return None;
            }
            super::happy_ghast::dismount(m, player);
            return Some(pos);
        }
        let s = m.mount.as_mut()?;
        if s.rider == Some(player) {
            s.rider = s.passenger.take();
        } else if s.passenger == Some(player) {
            s.passenger = None;
        } else {
            return None;
        }
        Some(pos)
    }
    pub fn mount_input(
        &mut self,
        id: PlayerId,
        player: &Player,
        input: MoveInput,
        inventory: &Inventory,
        selected: usize,
    ) {
        if let Some(vehicle) = player.vehicle
            && let Some(m) = self.mount_mut(vehicle)
            && let Some(s) = m.mount.as_mut()
            && s.rider == Some(id)
        {
            s.jump_cooldown = m.nautilus.as_ref().map_or(0, |n| n.dash_cooldown);
            s.vehicle_on_ground = m.on_ground;
            s.input(m.kind, player, input, inventory.get(selected).map(|s| s.item), None);
        }
    }
    /// v1.1 Track 2 (PLY-02a): `LocalPlayer.jumpableVehicle() != null`:
    /// `player` (`id`) controls the mob it rides and that mob `canJump` (a
    /// saddled horse, donkey, mule, undead horse or nautilus; a camel not
    /// sitting or changing pose). Creative flight toggles only then while
    /// riding; never from a boat, minecart, pig, strider or happy ghast.
    pub fn rides_jumpable(&self, id: PlayerId, player: &Player) -> bool {
        player.vehicle.and_then(|v| self.mount(v)).is_some_and(|m| {
            m.mount.as_ref().is_some_and(|s| {
                s.rider == Some(id)
                    && (equine(m.kind) || super::nautilus::is_nautilus(m.kind))
                    // `getControllingPassenger`: saddled and tamed, as
                    // `input` steers (a LAN client sees both replicated).
                    && s.saddled()
                    && s.tame
                    && !(camel_like(m.kind) && s.refuses_to_move())
            })
        })
    }
    /// v1.2 Track 6 (FOO-04c): shears on a horse, donkey, mule, undead
    /// horse, camel, camel husk, llama, trader llama, pig or strider
    /// (`Entity.interact` before `mobInteract`): while nobody rides it
    /// (`canShearEquipment`: `!isVehicle`) and the player isn't sneaking,
    /// `Mob.attemptToShearEquipment` takes the first piece in
    /// `EquipmentSlot.VALUES` order whose `Equippable` can be sheared (the
    /// body's horse armor or carpet before the saddle) and that has no
    /// Curse of Binding unless the player is in Creative: it drops at the
    /// mob's passenger attachment (`spawnAtLocation`), plays the piece's
    /// `shearingSound` and posts `shear` from the player. Returns whether
    /// it took one (the caller wears the shears).
    pub fn shear_mount_gear(&mut self, index: usize, player: PlayerId, sneaking: bool, creative: bool) -> bool {
        use crate::event_cues::Cue;
        let Some(m) = self.mobs.get(index) else { return false };
        let kind = m.kind;
        let gear_mount = equine(kind)
            || camel_like(kind)
            || matches!(kind, MobKind::Llama | MobKind::TraderLlama | MobKind::Pig | MobKind::Strider);
        if sneaking || !gear_mount || !m.alive() {
            return false;
        }
        let uid = m.uid;
        let vehicle = MOB_VEHICLE | uid;
        let ridden = self.mobs.iter().any(|r| r.riding == Some(vehicle) && r.alive());
        let Some(s) = self.mobs[index].mount.as_ref() else { return false };
        if ridden || s.rider.is_some() || s.passenger.is_some() {
            return false;
        }
        let cursed = |st: &Stack| !creative && st.active_enchants().has(crate::enchant::Enchantment::BindingCurse);
        // `EquipmentSlot.VALUES`: ... BODY, then SADDLE.
        let slot = [1usize, 0].into_iter().find(|&i| s.slots[i].is_some_and(|st| !cursed(&st)));
        let Some(slot) = slot else { return false };
        let m = &mut self.mobs[index];
        let stack = m.mount.as_mut().and_then(|s| s.slots[slot].take()).expect("the piece found above");
        let cue = if slot == 0 {
            Cue::SaddleUnequip
        } else if matches!(kind, MobKind::Llama | MobKind::TraderLlama) {
            Cue::LlamaCarpetUnequip
        } else {
            Cue::HorseArmorUnequip
        };
        // `getAttachments().getAverage(PASSENGER)` (`EntityTypes`'
        // `passengerAttachments`, the box's height where none is given),
        // scaled with a baby.
        let scale = if m.baby { 0.5 } else { 1.0 };
        let attachment = match kind {
            MobKind::Horse => DVec3::new(0.0, 1.44375, 0.0) * scale,
            MobKind::Donkey => DVec3::new(0.0, 1.1125, 0.0) * scale,
            MobKind::Mule => DVec3::new(0.0, 1.2125, 0.0) * scale,
            MobKind::SkeletonHorse | MobKind::ZombieHorse => DVec3::new(0.0, 1.31875, 0.0) * scale,
            MobKind::Llama | MobKind::TraderLlama => DVec3::new(0.0, 1.37, -0.3) * scale,
            MobKind::Pig => DVec3::new(0.0, 0.86875, 0.0) * scale,
            // Camels and striders: the (already scaled) box's height.
            _ => DVec3::new(0.0, m.shape().height, 0.0),
        };
        let pos = m.pos;
        self.drop_copper_golem_equipment(stack, pos + attachment);
        self.play_cue_at(cue, pos);
        let source = crate::world::vibration::EventSource::player(player, false);
        self.sculk.post(pos, crate::world::vibration::GameEvent::Shear, source, None);
        true
    }

    /// Use saddle/armor/chest/food or mount an adult under the crosshair.
    /// Returns true when the interaction was handled; callers attach via mount_for_player.
    #[allow(clippy::too_many_arguments)]
    pub fn use_mount(
        &mut self,
        eye: DVec3,
        dir: DVec3,
        reach: f64,
        player: PlayerId,
        inventory: &mut Inventory,
        selected: usize,
        creative: bool,
    ) -> bool {
        let Some((i, _)) = self.raycast(eye, dir, reach) else { return false };
        self.ensure_mob_ids();
        let occupied = self.mobs.iter().any(|r| r.riding == Some(MOB_VEHICLE | self.mobs[i].uid) && r.alive());
        if self.mobs[i].kind == MobKind::HappyGhast {
            // `HappyGhast.mobInteract`: a harnessed adult takes up to four players.
            return !occupied && self.board_happy_ghast(i, player);
        }
        let m = &mut self.mobs[i];
        if occupied
            || m.kind == MobKind::SkeletonHorse && m.mount.as_ref().is_some_and(|s| !s.tame)
            || !rideable(m.kind)
            || m.riding.is_some()
        {
            return false;
        }
        // v1.7 Track 6 review: food heals up to `getMaxHealth`, with
        // `/attribute`'s changes.
        let max_health = m.max_health();
        let kind = m.kind;
        let held = inventory.get(selected).map(|s| s.item);
        // v1.14 Track 5: the horse and llama families eat before anything
        // else (`mobInteract`), while nobody rides them.
        if !m.mount.as_ref().is_some_and(|s| s.ridden())
            && let Some(used) = held.and_then(|item| self.feed_mount(i, item, player))
        {
            if used && !creative {
                inventory.take_one(selected);
            }
            return used;
        }
        let m = &mut self.mobs[i];
        let start = self.pending_sounds.len();
        let by_merchant = m.led_by_trader();
        let s = m.mount.as_mut().unwrap();
        let mut consume = false;
        if held == Some(Item::SADDLE) && s.tame && !s.saddled() && !m.baby && takes_saddle(kind) {
            s.slots[0] = Some(Stack::new(Item::SADDLE, 1));
            consume = true;
            // R16c: `onEquipItem`'s `getEquipSound(SADDLE)` (1, 1, the
            // animal's category).
            if let Some(cue) = saddle_cue(kind, m.in_water) {
                self.pending_sounds.push(super::EntityEvent::Sound { sound: super::MobSound::Event(cue), pos: m.pos });
            }
        } else if let Some(item) = held
            && (matches!(kind, MobKind::SkeletonHorse | MobKind::ZombieHorse | MobKind::Horse)
                || kind.is_llama()
                || super::nautilus::is_nautilus(kind))
            && !m.baby
            && s.accepts(kind, 1, item)
        {
            // Horse armor or llama carpet: equip, returning what was worn.
            // The worn stack keeps its components (a dyed colour, enchantments).
            let worn = inventory.get(selected).map_or_else(|| Stack::new(item, 1), |s| Stack { count: 1, ..s });
            let previous = s.slots[1].replace(worn);
            if !creative {
                inventory.take_one(selected);
            }
            m.keep();
            let pos = m.pos;
            // v1.0 second gap round R3: `onEquipItem`'s equip sound for
            // horse or nautilus armor (`entity.horse.armor`,
            // `item.armor.equip_nautilus`), in the animal's category.
            if previous.is_none_or(|p| Stack { damage: 0, ..p } != Stack { damage: 0, ..worn }) {
                if let Some(cue) = crate::combat_cues::Cue::equip(item) {
                    self.pending_sounds
                        .push(super::EntityEvent::Sound { sound: super::MobSound::MobEquip(cue, false), pos });
                } else if kind.is_llama() {
                    // R16c: a carpet's `Equippable.llamaSwag` equip sound.
                    let sound = super::MobSound::Event(crate::event_cues::Cue::LlamaSwag);
                    self.pending_sounds.push(super::EntityEvent::Sound { sound, pos });
                }
            }
            if let Some(stack) = previous {
                let count = inventory.add_stack(stack);
                if count > 0 {
                    self.scatter(Stack { count, ..stack }, pos);
                }
            }
            return true;
        } else if held == Some(Item::from_block(crate::world::block::Block::CHEST))
            && s.tame
            && !m.baby
            && !s.chest
            && chested(kind)
        {
            s.chest = true;
            consume = true;
            // R16b: `AbstractChestedHorse.playChestEquipsSound` (1, `1 ± 0.2`).
            let cue = match kind {
                MobKind::Mule => crate::event_cues::Cue::MuleChest,
                MobKind::Donkey => crate::event_cues::Cue::DonkeyChest,
                _ => crate::event_cues::Cue::LlamaChest,
            };
            self.pending_sounds
                .push(super::EntityEvent::Sound { sound: super::MobSound::Event(cue), pos: m.pos + DVec3::Y });
        } else if camel_like(kind)
            && let Some((heal, _, growth)) = held.and_then(|i| food(kind, i))
        {
            if m.baby && !super::undead_mounts::undead(kind) {
                m.age = (m.age + growth).min(0);
                m.baby = m.age < 0;
                consume = true;
            }
            let grew = consume && growth > 0;
            if m.health < max_health {
                m.health = (m.health + heal).min(max_health);
                consume = true;
            } else if !consume {
                return false;
            }
            // v1.0 Track 9: `Camel.handleEating` posts `eat` once the food
            // did something.
            let source = super::warden::mob_source(m);
            self.sculk.post(m.pos, crate::world::vibration::GameEvent::Eat, source, None);
            // v1.14 Track 8: with a sparkle over a foal it makes older.
            if grew {
                self.particles.push(crate::particles::sparkle(m.pos, m.shape()));
            }
            // R16b: and plays `getEatingSound` (1, `1 ± 0.2`).
            let cue = if kind == MobKind::Camel {
                crate::event_cues::Cue::CamelEat
            } else {
                crate::event_cues::Cue::CamelHuskEat
            };
            let pos = m.pos + DVec3::Y;
            self.pending_sounds.push(super::EntityEvent::Sound { sound: super::MobSound::Event(cue), pos });
        } else if held.is_some_and(|i| food_override(kind, i) == Some(true)) {
            // A pack can make an item food without giving it an eating
            // effect. `fedFood` passes the click instead of riding or rearing.
            return false;
        } else if !m.baby
            && s.rider.is_none()
            && (equine(kind) && (s.tame || held.is_none())
                || super::nautilus::is_nautilus(kind) && s.tame && !held.is_some_and(super::nautilus::food)
                || !equine(kind) && !super::nautilus::is_nautilus(kind) && s.saddled())
        {
            // `TraderLlama.doPlayerRide`: the click counts, but nobody gets
            // on while the merchant leads it.
            if by_merchant {
                return true;
            }
            s.rider = Some(player);
        } else if !m.baby
            && camel_like(kind)
            && s.rider.is_some_and(|r| r != player)
            && s.passenger.is_none()
            && held.is_none_or(|i| food(kind, i).is_none())
        {
            // A camel's rear seat.
            s.passenger = Some(player);
        } else if !m.baby
            && !s.tame
            && held.is_some()
            && (matches!(kind, MobKind::Horse | MobKind::Donkey | MobKind::Mule | MobKind::ZombieHorse)
                || kind.is_llama())
        {
            // v1.0 gap Track 3b: `Horse`, `ZombieHorse` and
            // `AbstractChestedHorse.mobInteract`: any item that isn't food
            // makes an untamed animal mad (it rears, if it can, and plays
            // its angry sound) instead of letting the player on.
            s.make_mad(kind);
            return true;
        } else {
            return false;
        }
        if consume && !creative {
            inventory.take_one(selected);
        }
        m.filter_sounds(&mut self.pending_sounds, start);
        m.keep();
        true
    }
    pub fn boost_mount(
        &mut self,
        player: PlayerId,
        inventory: &mut Inventory,
        selected: usize,
        creative: bool,
    ) -> bool {
        let Some(vehicle) = self.mount_for_player(player) else { return false };
        let m = self.mount_mut(vehicle).unwrap();
        let (item, wear) = match m.kind {
            MobKind::Pig => (Item::CARROT_ON_A_STICK, 7),
            MobKind::Strider => (Item::WARPED_FUNGUS_ON_A_STICK, 1),
            _ => return false,
        };
        let Some(stack) = inventory.get(selected) else { return false };
        if stack.item != item || stack.durability().is_some_and(|max| stack.damage >= max) {
            return false;
        }
        let s = m.mount.as_mut().unwrap();
        if !s.saddled() || s.boost_total > 0 {
            return false;
        }
        // v1.9 Track 6: Java 26.4's `ItemBasedSteering.boost`,
        // `nextIntBetweenInclusive(140, 700)`: 7–35 seconds (26.3's
        // `nextInt(841) + 140` gave 7–49), a smooth sine speed boost.
        let total = self.rng.next_int(561) as u16 + 140;
        let s = self.mount_mut(vehicle).unwrap().mount.as_mut().unwrap();
        s.boost_total = total;
        s.boost_ticks = 0;
        if !creative && inventory.wear(selected, wear) {
            inventory.slots[selected] = Some(Stack { enchants: stack.enchants, ..Stack::new(Item::FISHING_ROD, 1) });
        }
        true
    }
    pub fn dismount_animal<W: BlockSource + ?Sized>(&mut self, world: &W, player: PlayerId) -> Option<DVec3> {
        let id = self.mount_for_player(player)?;
        let m = self.mount_mut(id)?;
        if m.player_passenger == Some(player) {
            // v1.12 Track 6: `Entity.getDismountLocationForPassenger`.
            m.player_passenger = None;
            return Some(super::passengers::dismount(m));
        }
        let s = m.mount.as_mut()?;
        if m.kind == MobKind::HappyGhast {
            return Some(super::happy_ghast::dismount(m, player));
        }
        if s.rider == Some(player) {
            // The rear passenger slides forward, as in Java.
            s.rider = s.passenger.take();
        } else {
            s.passenger = None;
        }
        let side = DVec3::new(-(m.yaw.sin() as f64), 0., m.yaw.cos() as f64) * (m.shape().half_width + 0.4);
        for offset in [side, -side, DVec3::X * 1.5, DVec3::NEG_X * 1.5, DVec3::Z * 1.5, DVec3::NEG_Z * 1.5] {
            for dy in [0., 1., -1.] {
                let mut pos = m.pos + offset + DVec3::Y * dy;
                if !physics::overlaps_solid(world, pos, crate::player::SHAPE)
                    && !physics::touches_block(world, pos, crate::player::SHAPE, |b| b.is_lava())
                {
                    let mut velocity = DVec3::NEG_Y;
                    let floor =
                        physics::move_box(world, &mut pos, &mut velocity, DVec3::NEG_Y * 2., crate::player::SHAPE);
                    if floor.on_ground && !physics::touches_block(world, pos, crate::player::SHAPE, |b| b.is_lava()) {
                        return Some(pos);
                    }
                }
            }
        }
        Some(m.pos + DVec3::Y * m.shape().height)
    }
}

impl Entities {
    /// v1.0 second gap round R15: the store the inventory key opens for a
    /// rider (`ServerGamePacketListenerImpl.handlePlayerCommand`'s
    /// `OPEN_INVENTORY`: a vehicle that `HasCustomInventoryScreen`), if any.
    /// A rider's use click never opens it (Java's `mobInteract` passes for a
    /// ridden horse), so a held bucket or item acts instead.
    pub fn ridden_store(&self, vehicle: Option<u32>) -> Option<u32> {
        vehicle.filter(|&id| self.vehicle_slots(id).is_some_and(|slots| !slots.is_empty()))
    }

    /// Shared container access: cart ids stay unchanged, equines use tagged mob ids.
    pub fn vehicle_slots(&self, id: u32) -> Option<&[Option<Stack>]> {
        if id & MOB_VEHICLE == 0 {
            let c = self.cart(id)?;
            return Some(&c.slots[..c.slot_count()]);
        }
        let m = self.mount(id)?;
        let s = m.mount.as_ref()?;
        has_mount_screen(m).then(|| &s.slots[..s.slot_count(m.kind)])
    }
    pub fn vehicle_slots_mut(&mut self, id: u32) -> Option<&mut [Option<Stack>]> {
        if id & MOB_VEHICLE == 0 {
            let c = self.cart_mut(id)?;
            let n = c.slot_count();
            return Some(&mut c.slots[..n]);
        }
        let m = self.mount_mut(id)?;
        let open = has_mount_screen(m);
        let s = m.mount.as_mut()?;
        let n = s.slot_count(m.kind);
        open.then(|| &mut s.slots[..n])
    }
    pub fn vehicle_accepts(&self, id: u32, slot: usize, item: Item) -> bool {
        if id & MOB_VEHICLE == 0 {
            return self.vehicle_slots(id).is_some_and(|s| slot < s.len());
        }
        self.mount(id).is_some_and(|m| {
            m.mount.as_ref().is_some_and(|s| slot < s.slot_count(m.kind) && s.accepts(m.kind, slot, item))
        })
    }
    pub fn insert_vehicle(&mut self, id: u32, mut stack: Stack) -> Option<Stack> {
        let n = self.vehicle_slots(id)?.len();
        for i in 0..n {
            if !self.vehicle_accepts(id, i, stack.item) {
                continue;
            }
            let slots = self.vehicle_slots_mut(id)?;
            let cell = &mut slots[i];
            let room = match cell {
                None => stack.max(),
                Some(s) if s.stacks_with(&stack) => s.max() - s.count,
                _ => 0,
            };
            let count = room.min(stack.count);
            if count > 0 {
                *cell = Some(Stack { count: cell.map_or(0, |s| s.count) + count, ..stack });
                stack.count -= count;
            }
            if stack.count == 0 {
                return None;
            }
        }
        Some(stack)
    }
    /// v1.0 gap Track 3b: the layout of Java's mount inventory screen for
    /// mob vehicle `id` (`HorseInventoryMenu`, `NautilusInventoryMenu`), or
    /// `None` for carts, boats and mobs without one.
    pub fn mount_screen(&self, id: u32) -> Option<MountScreen> {
        let m = self.mount(id)?;
        let s = m.mount.as_ref()?;
        if !equine(m.kind) && !super::nautilus::is_nautilus(m.kind) {
            return None;
        }
        // `inventoryColumns`: a donkey's or mule's chest is 5 wide, a
        // llama's 3 slots a strength point.
        let columns = match m.kind {
            k if k.is_llama() && s.chest => usize::from(s.strength),
            _ if s.chest => 5,
            _ => 0,
        };
        Some(MountScreen {
            // `#can_equip_saddle` (not llamas) and `canUseSlot(SADDLE)`.
            saddle: takes_saddle(m.kind),
            // `#can_wear_horse_armor` or a llama, or a nautilus's body slot.
            armor: match m.kind {
                k if k.is_llama() => Some(MountArmor::Llama),
                k if super::nautilus::is_nautilus(k) => Some(MountArmor::Nautilus),
                // v1.8 Track 2: a horse-family mount a pack lets wear it
                // (`Horse.canUseSlot(BODY)` holds for the family).
                MobKind::Horse | MobKind::ZombieHorse | MobKind::SkeletonHorse | MobKind::Donkey | MobKind::Mule
                    if wears_horse_armor(m.kind) =>
                {
                    Some(MountArmor::Horse)
                }
                _ => None,
            },
            columns,
        })
    }
    /// v1.0 gap Track 3b: the mount screen's title, Java's
    /// `getDisplayName`: the custom name, else the kind's.
    pub fn mount_name(&self, id: u32) -> Option<String> {
        let m = self.mount(id)?;
        Some(m.name.as_str().or(m.custom().and_then(|c| c.name())).map_or_else(
            || {
                let name = m.kind.name();
                let mut out = String::with_capacity(name.len());
                let mut up = true;
                for ch in name.chars().map(|c| if c == '_' { ' ' } else { c }) {
                    out.extend(if up { ch.to_uppercase().collect::<Vec<_>>() } else { vec![ch] });
                    up = ch == ' ';
                }
                out
            },
            str::to_string,
        ))
    }
    pub fn vehicle_title(&self, id: u32) -> &'static str {
        if let Some(m) = self.mount(id) {
            return match m.kind {
                MobKind::Horse => "Horse (saddle, armor)",
                MobKind::Donkey => "Donkey (saddle, storage)",
                MobKind::Mule => "Mule (saddle, storage)",
                // v1.0 gap Track 3: `NautilusInventoryMenu`'s saddle and
                // body armor slots.
                MobKind::Nautilus => "Nautilus (saddle, armor)",
                MobKind::ZombieNautilus => "Zombie Nautilus (saddle, armor)",
                _ => "Mount",
            };
        }
        if let Some(c) = self.cart(id) {
            return if c.kind.boat().is_some() {
                "Boat with Chest"
            } else if c.slot_count() == 5 {
                "Minecart with Hopper"
            } else {
                "Minecart with Chest"
            };
        }
        "Storage"
    }
    pub fn vehicle_container(&self, eye: DVec3, dir: DVec3, reach: f64) -> Option<u32> {
        let cart = self.cart_container(eye, dir, reach).map(|(id, _)| id);
        let animal = self.raycast(eye, dir, reach).and_then(|(i, _)| {
            let m = &self.mobs[i];
            // `AbstractHorse.mobInteract` and `AbstractNautilus.openCustomInventoryScreen`:
            // not while someone rides it. `Camel.mobInteract` opens it anyway.
            let ridden = m.mount.as_ref().is_some_and(|s| s.rider.is_some() || s.passenger.is_some());
            (has_mount_screen(m) && (!ridden || camel_like(m.kind))).then_some(MOB_VEHICLE | m.uid)
        });
        match (cart, animal) {
            (Some(c), Some(m)) => {
                if self.cart(c)?.pos.distance_squared(eye) < self.mount(m)?.pos.distance_squared(eye) {
                    Some(c)
                } else {
                    Some(m)
                }
            }
            (c, m) => c.or(m),
        }
    }
    /// Java `ContainerEntity.isChestVehicleStillValid`/horse inventories: the
    /// vehicle's box is within `range` of the eye.
    pub fn vehicle_in_reach(&self, id: u32, eye: DVec3, range: f64) -> bool {
        let aabb = self.cart(id).map(|c| c.aabb()).or_else(|| self.mount(id).map(|m| m.aabb()));
        self.vehicle_slots(id).is_some()
            && aabb.is_some_and(|(min, max)| crate::physics::box_distance_squared(eye, min, max) < range * range)
    }
}

/// R16c: `getEquipSound(SADDLE)` for a saddle put on `kind`: the horse
/// family's (`AbstractHorse`), the camels', the pig's and the nautiluses'
/// (`AbstractNautilus`: its underwater one in water). Striders' has no
/// subtitle and plays nothing here.
pub fn saddle_cue(kind: MobKind, in_water: bool) -> Option<crate::event_cues::Cue> {
    use crate::event_cues::Cue as C;
    Some(match kind {
        MobKind::Camel => C::CamelSaddle,
        MobKind::CamelHusk => C::CamelHuskSaddle,
        MobKind::Pig => C::PigSaddle,
        k if super::nautilus::is_nautilus(k) && in_water => C::NautilusSaddleUnderwaterEquip,
        k if super::nautilus::is_nautilus(k) => C::NautilusSaddleEquip,
        k if equine(k) => C::HorseSaddle,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::Block;
    use crate::world::{World, chunk::ChunkData, terrain::Generator};
    use glam::IVec3;
    use std::sync::Arc;

    /// [`control`] on flat ground with no players.
    fn ctl(m: &mut Mob, dt: f64, rng: &mut Rng) -> Option<(Option<DVec3>, f64)> {
        let ctx = super::super::Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            players: Vec::new(),
            daylight: 1.0,
            spawning: false,
            raining: false,
            dimension: crate::world::terrain::Dimension::Overworld,
        };
        control(m, dt, &crate::physics::test_util::Grid::flat(0), &ctx, rng)
    }

    fn world() -> World {
        let mut w = World::new_headless(Arc::new(Generator::new(1)), Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        for x in 0..16 {
            for z in 0..16 {
                w.set_block(IVec3::new(x, 139, z), Block::STONE);
            }
        }
        w
    }
    /// v1.0 gap Track 2d: `RangedAttackGoal(1.25, 40, 20)`: an angry llama
    /// looks at the player for its 40-tick `attackTime` and spits then, not
    /// at once.
    #[test]
    fn an_angry_llama_aims_for_forty_ticks_before_it_spits() {
        let mut e = Entities::new(5);
        e.mobs.push(Mob::new(MobKind::Llama, DVec3::new(0.5, 64.0, 0.5), 0.0));
        e.ensure_mob_ids();
        // R11c: the hurt reaches `LlamaHurtByTargetGoal` (`mob::llama`).
        e.mobs[0].llama_hurt_by(crate::entity::mob::goals::Foe::Player(PlayerId::HOST), 1);
        let ctx = crate::entity::Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            players: vec![crate::entity::Target::new(PlayerId::HOST, DVec3::new(6.5, 64.0, 0.5), true)],
            daylight: 1.0,
            spawning: false,
            raining: false,
            dimension: crate::world::terrain::Dimension::Overworld,
        };
        // R11b: the target found, the llama's selector starts
        // `RangedAttackGoal`, which aims and spits while it runs.
        e.tick_llamas(&crate::physics::test_util::Grid::flat(63), &ctx);
        assert!(e.thrown.is_empty() && !e.mobs[0].look.looking(), "no aim before the goal runs");
        let w = crate::physics::test_util::Grid::flat(63);
        e.mobs[0].run_goals(&w, &ctx, &mut Rng::new(1));
        assert!(e.mobs[0].slot_running(crate::entity::mob::registered::Slot::Spit));
        let mut ticks = 0;
        while e.thrown.is_empty() {
            e.tick_llamas(&crate::physics::test_util::Grid::flat(63), &ctx);
            assert!(e.mobs[0].look.looking(), "it looks at the player every tick");
            ticks += 1;
            assert!(ticks < 100);
        }
        assert_eq!(ticks, 41, "attackTime: 40 after the first tick");
    }

    #[test]
    fn natural_packs_share_variants_and_follow_java_pack_baby_rules() {
        use crate::entity::monster_spawns::PackGroup;
        use crate::world::terrain::Biome;
        let mut e = Entities::new(94);
        let mut pack = PackGroup::default();
        for _ in 0..25 {
            e.spawn_natural(MobKind::Horse, DVec3::ZERO, Biome::Plains, &mut pack);
        }
        let coat = pack.variant.unwrap();
        let first = e.mobs[0].mount.as_ref().unwrap().marking;
        assert!(e.mobs.iter().any(|m| m.mount.as_ref().unwrap().marking != first));
        assert!(!e.mobs[0].baby, "a pack's first member is an adult");
        for m in &e.mobs {
            let state = m.mount.as_ref().unwrap();
            assert_eq!(state.variant, coat);
            let reloaded = State::load(MobKind::Horse, &state.save()).unwrap();
            assert_eq!((reloaded.variant, reloaded.marking), (coat, state.marking));
        }
        let mut donkeys = PackGroup::default();
        e.spawn_natural(MobKind::Donkey, DVec3::ZERO, Biome::Plains, &mut donkeys);
        assert_eq!(donkeys.variant, None);
        assert_eq!(e.mobs.last().unwrap().mount.as_ref().unwrap().variant, 0);
        // RabbitGroupData: an adult, then babies. FoxGroupData: two adults, then babies.
        for (kind, babies) in [(MobKind::Llama, None), (MobKind::Rabbit, Some(1)), (MobKind::Fox, Some(2))] {
            e.mobs.clear();
            let mut pack = PackGroup::default();
            for _ in 0..12 {
                e.spawn_natural(kind, DVec3::ZERO, Biome::Plains, &mut pack);
            }
            assert!(pack.variant.is_some(), "{kind:?}");
            assert!(e.mobs.iter().all(|m| {
                let v = m.mount.as_ref().map(|s| s.variant).or(m.animal.as_ref().map(|a| a.variant));
                v == pack.variant
            }));
            if let Some(adults) = babies {
                let pattern: Vec<_> = e.mobs.iter().map(|m| m.baby).collect();
                assert!(pattern.iter().enumerate().all(|(i, &b)| b == (i >= adults)), "{kind:?}: {pattern:?}");
            }
        }
    }

    #[test]
    fn java_horse_distributions_and_fixed_pack_animal_attributes() {
        let mut rng = Rng::new(17);
        let mut totals = [0.; 3];
        for _ in 0..10000 {
            let s = State::new(MobKind::Horse, &mut rng);
            assert!((15. ..=30.).contains(&s.max_health));
            assert!((0.1125..0.3375).contains(&s.speed));
            assert!((0.4..1.).contains(&s.jump));
            assert!(s.variant < 7 && s.marking < 5);
            totals[0] += s.max_health as f64;
            totals[1] += s.speed;
            totals[2] += s.jump;
        }
        assert!((totals[0] / 10000. - 22.5).abs() < 0.15);
        assert!((totals[1] / 10000. - 0.225).abs() < 0.002);
        assert!((totals[2] / 10000. - 0.7).abs() < 0.005);
        for kind in [MobKind::Donkey, MobKind::Mule] {
            let s = State::new(kind, &mut rng);
            assert_eq!((s.speed, s.jump), (0.175, 0.5));
        }
        assert!(!MobKind::Mule.is_breedable());
    }
    #[test]
    /// R11: `RunAroundLikeCrazyGoal`: an untamed horse with a rider walks
    /// to `DefaultRandomPos(5, 4)` spots at 1.2 and, one full update in 25,
    /// throws the rider (temper + 5) or, by `nextInt(maxTemper) < temper`,
    /// is tamed to them.
    fn bucking_raises_temper_and_a_full_temper_mount_tames_to_its_rider() {
        let mut m = Mob::new(MobKind::Horse, DVec3::new(0.5, 0.0, 0.5), 0.);
        m.on_ground = true;
        let mut rng = Rng::new(5);
        m.mount.as_mut().unwrap().rider = Some(PlayerId(7));
        let (mut ticks, mut walked) = (0, false);
        while m.mount.as_ref().unwrap().rider.is_some() {
            // R11b: the registered selector runs the goal; a tick it doesn't
            // run leaves the horse to its other goals (`None`).
            let (wish, speed) = ctl(&mut m, 0.05, &mut rng).unwrap_or((None, 0.0));
            walked |= wish.is_some() && (speed - m.goal_speed(1.2)).abs() < 1e-9;
            ticks += 1;
            assert!(ticks < 2000);
        }
        assert!(walked, "it runs around on a path at 1.2");
        assert!(ticks > 2, "the roll is one full update in 25, not at once: {ticks}");
        let s = m.mount.as_ref().unwrap();
        assert_eq!((s.temper, s.rider, s.tame), (5, None, false));
        let s = m.mount.as_mut().unwrap();
        s.temper = 100;
        s.rider = Some(PlayerId(7));
        let mut ticks = 0;
        while !m.mount.as_ref().unwrap().tame {
            ctl(&mut m, 0.05, &mut rng);
            ticks += 1;
            assert!(ticks < 2000);
        }
        let s = m.mount.as_ref().unwrap();
        assert_eq!((s.owner, s.rider), (Some(PlayerId(7)), Some(PlayerId(7))));
    }
    #[test]
    fn pig_needs_a_saddle_and_matching_stick_and_boost_uses_durability_once() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Pig, DVec3::new(5., 140., 5.));
        let mut inv = Inventory::default();
        inv.slots[0] = Some(Stack::new(Item::SADDLE, 1));
        let eye = DVec3::new(5., 140.5, 2.);
        assert!(e.use_mount(eye, DVec3::Z, 5., PlayerId::HOST, &mut inv, 0, false));
        assert!(inv.slots[0].is_none());
        assert!(e.use_mount(eye, DVec3::Z, 5., PlayerId::HOST, &mut inv, 0, false));
        let id = e.mount_for_player(PlayerId::HOST).unwrap();
        let mut p = Player::new(eye);
        p.vehicle = Some(id);
        e.mount_input(PlayerId::HOST, &p, MoveInput::default(), &inv, 0);
        assert!(!e.mount(id).unwrap().mount.as_ref().unwrap().controlled());
        inv.slots[0] = Some(Stack::new(Item::CARROT_ON_A_STICK, 1));
        e.mount_input(PlayerId::HOST, &p, MoveInput::default(), &inv, 0);
        assert!(e.mount(id).unwrap().mount.as_ref().unwrap().controlled());
        assert!(e.boost_mount(PlayerId::HOST, &mut inv, 0, false));
        assert_eq!(inv.get(0).unwrap().damage, 7);
        assert!(!e.boost_mount(PlayerId::HOST, &mut inv, 0, false));
        assert_eq!(inv.get(0).unwrap().damage, 7);
        assert!((140..=700).contains(&e.mount(id).unwrap().mount.as_ref().unwrap().boost_total));
    }
    /// v1.9 Track 6 (Java 26.4 `ItemBasedSteering`): boosts last 7–35 s
    /// and save in `item_based_steering`; a mount not boosting saves as
    /// before, and a save that isn't boosting loads no total.
    #[test]
    fn steering_boosts_last_seven_to_thirty_five_seconds_and_save() {
        let mut totals = Vec::new();
        for seed in 0..200 {
            let mut e = Entities::new(seed);
            e.spawn(MobKind::Strider, DVec3::new(5., 140., 5.));
            let id = MOB_VEHICLE | e.mobs[0].uid;
            let mut inv = Inventory::default();
            let s = e.mobs[0].mount.as_mut().unwrap();
            s.slots[0] = Some(Stack::new(Item::SADDLE, 1));
            s.rider = Some(PlayerId::HOST);
            inv.slots[0] = Some(Stack::new(Item::WARPED_FUNGUS_ON_A_STICK, 1));
            if e.boost_mount(PlayerId::HOST, &mut inv, 0, false) {
                totals.push(e.mount(id).unwrap().mount.as_ref().unwrap().boost_total);
            }
        }
        assert!(totals.len() > 100);
        assert!(totals.iter().all(|t| (140..=700).contains(t)), "{totals:?}");
        assert!(totals.iter().any(|&t| t > 600) && totals.iter().any(|&t| t < 240));
        let mut s = State::new(MobKind::Pig, &mut Rng::new(1));
        let plain = s.save();
        assert!(plain.get("item_based_steering").is_none());
        s.boost_total = 333;
        s.boost_ticks = 41;
        let saved = s.save();
        assert_eq!(saved["item_based_steering"], json!({"boosting": true, "boost_time": 41, "boost_time_total": 333}));
        let loaded = State::load(MobKind::Pig, &saved).unwrap();
        assert_eq!((loaded.boost_ticks, loaded.boost_total), (41, 333));
        let mut idle = saved.clone();
        idle["item_based_steering"]["boosting"] = json!(false);
        let loaded = State::load(MobKind::Pig, &idle).unwrap();
        assert_eq!((loaded.boost_ticks, loaded.boost_total), (0, 0));
    }
    #[test]
    fn equine_storage_validates_gear_and_saves_owner_stats_chest_and_rider() {
        let mut e = Entities::new(3);
        e.spawn(MobKind::Donkey, DVec3::new(5., 140., 5.));
        let m = &mut e.mobs[0];
        m.uid = 7;
        let s = m.mount.as_mut().unwrap();
        s.tame = true;
        s.owner = Some(PlayerId(3));
        s.rider = Some(PlayerId(4));
        s.chest = true;
        let id = MOB_VEHICLE | 7;
        assert_eq!(e.vehicle_slots(id).unwrap().len(), 17);
        assert!(!e.vehicle_accepts(id, 1, Item::DIAMOND_HORSE_ARMOR));
        assert!(e.insert_vehicle(id, Stack::new(Item::SADDLE, 1)).is_none());
        assert!(e.insert_vehicle(id, Stack::new(Item::DIAMOND, 64)).is_none());
        let saved = e.nether_mobs_to_string();
        let mut restored = Entities::new(3);
        restored.load_nether_mobs(&saved);
        assert_eq!(restored.nether_mobs_to_string(), saved);
        assert_eq!(restored.mount_for_player(PlayerId(4)), Some(id));
        let pos = restored.dismount_animal(&world(), PlayerId(4)).unwrap();
        assert!(!physics::overlaps_solid(&world(), pos, crate::player::SHAPE));
    }
    #[test]
    fn charged_jump_uses_mount_attribute_and_armor_reduces_damage_without_wear() {
        assert_eq!(jump_charge(10), 1.);
        assert_eq!(jump_charge(0), 0.);
        assert!(jump_charge(100) > 0.8 && jump_charge(100) < 0.81);
        let mut m = Mob::new(MobKind::Horse, DVec3::ZERO, 0.);
        m.on_ground = true;
        let s = m.mount.as_mut().unwrap();
        s.tame = true;
        s.rider = Some(PlayerId::HOST);
        s.slots[0] = Some(Stack::new(Item::SADDLE, 1));
        s.slots[1] = Some(Stack::new(Item::DIAMOND_HORSE_ARMOR, 1));
        s.jump = 0.7;
        let p = Player::new(DVec3::ZERO);
        for _ in 0..10 {
            m.mount.as_mut().unwrap().input(
                MobKind::Horse,
                &p,
                MoveInput { jump: true, ..Default::default() },
                None,
                None,
            );
        }
        m.mount.as_mut().unwrap().input(MobKind::Horse, &p, MoveInput::default(), None, None);
        // v1.0 Track 7: the released jump waits for the Java ridden tick.
        // `LocalPlayer`: the press tick starts at 0, nine held ticks reach
        // 0.9, a full jump.
        ctl(&mut m, 0.05, &mut Rng::new(1));
        let charge = m.mount.as_mut().unwrap().take_pending_jump().unwrap();
        assert_eq!(charge, 9.0 * 0.1f32);
        assert_eq!(crate::entity::mob::equine::jump_scale(charge), 1.0);
        let before = m.health;
        m.damage(5., None, &mut Rng::new(1));
        assert!(m.health > before - 5.);
        assert_eq!(m.mount.as_ref().unwrap().slots[1].unwrap().damage, 0);
    }
    #[test]
    fn feeding_heals_raises_temper_and_grows_foals_without_mounting_them() {
        let mut e = Entities::new(5);
        e.spawn(MobKind::Horse, DVec3::new(5., 140., 5.));
        e.mobs[0].baby = true;
        e.mobs[0].age = -24000;
        e.mobs[0].health = 5.;
        let mut inv = Inventory::default();
        inv.slots[0] = Some(Stack::new(Item::GOLDEN_CARROT, 2));
        assert!(e.use_mount(DVec3::new(5., 140.5, 3.), DVec3::Z, 5., PlayerId::HOST, &mut inv, 0, false));
        assert_eq!(e.mobs[0].health, 9.);
        assert_eq!(e.mobs[0].age, -22800);
        // v1.14 Track 8: `AbstractHorse.handleEating`'s one sparkle.
        let sparkle = |r: crate::particles::Request| {
            matches!(r, crate::particles::Request::Burst(b)
                if (b.kind, b.count) == (crate::particles::Kind::HappyVillager, 1))
        };
        assert_eq!(e.particles.drain().filter(|r| sparkle(*r)).count(), 1);
        assert_eq!(e.mobs[0].mount.as_ref().unwrap().temper, 5);
        assert_eq!(e.mount_for_player(PlayerId::HOST), None);
        assert_eq!(inv.get(0).unwrap().count, 1);
    }
    #[test]
    fn old_persistent_pig_save_loads_and_boat_passenger_identity_survives() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Pig, DVec3::new(5., 140., 5.));
        e.mobs[0].persistent = true;
        e.mobs[0].riding = Some(13);
        let text = e.nether_mobs_to_string();
        let mut old: Value = serde_json::from_str(&text).unwrap();
        old["mobs"][0].as_object_mut().unwrap().remove("mount");
        old["mobs"][0].as_object_mut().unwrap().remove("uid");
        let mut loaded = Entities::new(1);
        loaded.load_nether_mobs(&old.to_string());
        assert_eq!(loaded.mobs.len(), 1);
        assert_eq!(loaded.mobs[0].riding, Some(13));
        assert!(loaded.mobs[0].mount.is_some());
        assert!(!loaded.mobs[0].mount.as_ref().unwrap().saddled());
    }
    #[test]
    fn strider_shivering_changes_riding_speed_and_pig_uses_java_speed() {
        for (kind, cold, speed) in
            [(MobKind::Pig, false, 2.42), (MobKind::Strider, false, 4.14), (MobKind::Strider, true, 1.74)]
        {
            let mut m = Mob::new(kind, DVec3::ZERO, 0.);
            if let Some(n) = &mut m.nether {
                n.cold = cold;
            }
            let s = m.mount.as_mut().unwrap();
            s.rider = Some(PlayerId::HOST);
            s.slots[0] = Some(Stack::new(Item::SADDLE, 1));
            let item = if kind == MobKind::Pig { Item::CARROT_ON_A_STICK } else { Item::WARPED_FUNGUS_ON_A_STICK };
            s.input(kind, &Player::new(DVec3::ZERO), MoveInput::default(), Some(item), None);
            assert_eq!(ctl(&mut m, 0.05, &mut Rng::new(1)).unwrap().1, speed);
        }
    }
    #[test]
    fn equine_steps_a_full_block_and_rounds_half_fall_damage() {
        let mut w = world();
        for z in 0..16 {
            w.set_block(IVec3::new(7, 140, z), Block::STONE);
        }
        let mut m = Mob::new(MobKind::Horse, DVec3::new(5., 140., 5.), 0.);
        m.on_ground = true;
        let mut top = m.pos.y;
        for _ in 0..30 {
            m.physics_step(0.05, &w, Some(DVec3::X), 5.);
            top = top.max(m.pos.y);
        }
        // Climbs onto the one-block wall at x = 7 without jumping, then walks off it.
        assert!(m.pos.x > 8. && top >= 141., "{:?} peak {top}", m.pos);
        // `calculateFallDamage`: floor((fall - 6) * 0.5), so seven blocks
        // don't hurt (Java 26.3 floors; this used to round up) and ten do 2.
        for (from, hurt) in [(147., 0.), (151., 2.)] {
            m.pos = DVec3::new(4., from, 5.);
            m.vel = DVec3::ZERO;
            m.on_ground = false;
            let before = m.health;
            for _ in 0..240 {
                m.physics_step(1. / 120., &w, None, 0.);
                if m.on_ground {
                    break;
                }
            }
            assert!(m.on_ground);
            // v1.0 gap Track 8d: the fall hurts through `hurtServer`, which
            // the tick's `take_fall` applies after the moves.
            m.damage_cooldown = 0;
            m.take_fall(&mut crate::entity::Rng::new(1));
            assert_eq!(before - m.health, hurt, "from {from}");
        }
    }
    #[test]
    fn horse_jump_height_matches_java_attribute_range() {
        let w = world();
        for (jump, expected) in [(0.4, 1.1093), (0.7, 2.8933), (1., 5.29997)] {
            let mut m = Mob::new(MobKind::Horse, DVec3::new(5., 140., 5.), 0.);
            m.vel.y = launch_speed(jump);
            let mut peak = m.pos.y;
            for _ in 0..240 {
                m.physics_step(1. / 120., &w, None, 0.);
                peak = peak.max(m.pos.y);
                if m.on_ground {
                    break;
                }
            }
            assert!((peak - 140. - expected).abs() < 0.2, "jump {jump}: {} vs {expected}", peak - 140.);
        }
    }
    #[test]
    fn offspring_attributes_stay_in_range_and_centre_on_the_parents() {
        let mut rng = Rng::new(3);
        let mut sum = 0.;
        for _ in 0..20000 {
            let v = offspring_attribute(0.2, 0.3, 0.1125, 0.3375, &mut rng);
            assert!((0.1125..=0.3375).contains(&v));
            sum += v;
        }
        assert!((sum / 20000. - 0.25).abs() < 0.005);
        // Reflection keeps a draw past the top inside the range.
        for _ in 0..1000 {
            assert!(offspring_attribute(1., 1., 0.4, 1., &mut rng) <= 1.);
        }
    }
    #[test]
    fn tamed_horse_and_donkey_breed_a_mule_but_untamed_horses_do_not_love() {
        let mut e = Entities::new(4);
        // Inside the loaded chunk: the breeding goal runs through full updates.
        e.spawn(MobKind::Horse, DVec3::new(6., 140., 6.));
        e.spawn(MobKind::Donkey, DVec3::new(8., 140., 6.));
        assert_eq!(e.use_animal(0, Some(Stack::new(Item::GOLDEN_CARROT, 1)), PlayerId::HOST), None);
        for i in 0..2 {
            e.mobs[i].uid = i as u32 + 1;
            e.mobs[i].mount.as_mut().unwrap().tame = true;
            assert_eq!(e.use_animal(i, Some(Stack::new(Item::GOLDEN_CARROT, 1)), PlayerId::HOST), Some(true));
        }
        let w = world();
        let ctx = super::super::Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            players: vec![super::super::Target::new(PlayerId::HOST, DVec3::new(0., 140., 0.), false)],
            daylight: 1.,
            spawning: false,
            raining: false,
            dimension: crate::world::terrain::Dimension::Overworld,
        };
        for _ in 0..80 {
            e.update(0.05, &w, &ctx);
        }
        assert_eq!(e.mobs.len(), 3);
        let foal = &e.mobs[2];
        assert_eq!(foal.kind, MobKind::Mule);
        assert!(foal.baby);
        let s = foal.mount.as_ref().unwrap();
        assert!((15. ..=30.).contains(&s.max_health) && (0.4..=1.).contains(&s.jump));
        assert_eq!(foal.health, s.max_health);
    }
    #[test]
    fn llamas_have_java_strength_coats_and_chest_slots() {
        let mut rng = Rng::new(11);
        let mut seen = [0u32; 6];
        for _ in 0..4000 {
            let s = State::new(MobKind::Llama, &mut rng);
            seen[s.strength as usize] += 1;
            assert!(s.variant < 4 && !s.tame);
        }
        assert_eq!(seen[0], 0);
        // Strength 4 and 5 only come from the 1-in-25 roll.
        assert!(seen[4] + seen[5] > 0 && seen[4] + seen[5] < 200);
        let mut s = State::new(MobKind::Llama, &mut rng);
        s.tame = true;
        s.chest = true;
        s.strength = 2;
        assert_eq!(s.slot_count(MobKind::Llama), 8);
        assert!(!s.accepts(MobKind::Llama, 0, Item::SADDLE));
        let carpet = Item::from_block(crate::world::block::Block::carpet(crate::color::DyeColor::Blue));
        assert!(s.accepts(MobKind::Llama, 1, carpet));
        assert!(s.accepts(MobKind::Llama, 7, Item::WHEAT) && !s.accepts(MobKind::Llama, 8, Item::WHEAT));
        let saved = State::load(MobKind::Llama, &s.save()).unwrap();
        assert_eq!((saved.strength, saved.chest), (2, true));
    }
    #[test]
    fn camel_poses_save_and_old_saves_load_seated_or_mid_stand() {
        let mut e = Entities::new(43);
        e.spawn(MobKind::Camel, DVec3::new(5., 140., 5.));
        let s = e.mobs[0].mount.as_mut().unwrap();
        // `finalizeSpawn`: standing, fully (`resetLastPoseChangeTickToFullStand`).
        assert!(!s.camel_sitting && s.pose_time == camel::FULL_STAND && !s.refuses_to_move());
        assert_eq!(s.jump, camel::JUMP_STRENGTH);
        s.sit_down();
        assert!(s.camel_sitting && s.in_pose_transition() && s.refuses_to_move());
        s.pose_time = 17;
        let loaded = State::load(MobKind::Camel, &s.save()).unwrap();
        assert_eq!((loaded.camel_sitting, loaded.pose_time), (true, 17));
        // Before v1.0 gap Track 3: a countdown sitting, or the stand-up left.
        let mut old = s.save();
        let o = old.as_object_mut().unwrap();
        o.remove("camel_sitting");
        o.remove("pose_time");
        o.insert("sit_ticks".into(), json!(300));
        o.insert("jump".into(), json!(0.5));
        let seated = State::load(MobKind::Camel, &old).unwrap();
        assert!(seated.camel_sitting && seated.pose_time == camel::RANDOM_SIT_TICKS && !seated.in_pose_transition());
        assert_eq!(seated.jump, camel::JUMP_STRENGTH, "the fixed attribute, not the old 0.5");
        let o = old.as_object_mut().unwrap();
        o.insert("sit_ticks".into(), json!(0));
        o.insert("stand_ticks".into(), json!(12));
        let rising = State::load(MobKind::Camel, &old).unwrap();
        assert!(!rising.camel_sitting && rising.pose_time == 40 && rising.in_pose_transition());
        old.as_object_mut().unwrap().remove("stand_ticks");
        let standing = State::load(MobKind::Camel, &old).unwrap();
        assert!(!standing.camel_sitting && !standing.refuses_to_move());
        // `standUpInstantly` (a hit, water) skips the transition and resets
        // the clock to a full stand.
        let s = e.mobs[0].mount.as_mut().unwrap();
        s.pose_time = 5000;
        s.stand_up_instantly();
        assert!(!s.refuses_to_move() && s.pose_time == camel::FULL_STAND);
        s.sit_down();
        e.mobs[0].damage(1.0, None, &mut Rng::new(1));
        assert!(!e.mobs[0].mount.as_ref().unwrap().camel_sitting, "`actuallyHurt` stands it up");
    }

    #[test]
    fn camel_dimensions_and_seats_follow_the_pose() {
        let mut e = Entities::new(3);
        e.spawn(MobKind::Camel, DVec3::new(5., 140., 5.));
        e.mobs[0].on_ground = true;
        e.mobs[0].yaw = 0.0;
        assert_eq!(e.mobs[0].shape().height, 2.375_f32 as f64);
        let mut inv = Inventory::default();
        inv.slots[0] = Some(Stack::new(Item::SADDLE, 1));
        let eye = DVec3::new(5., 141.5, 2.);
        assert!(e.use_mount(eye, DVec3::Z, 5., PlayerId::HOST, &mut inv, 0, false));
        assert!(e.mobs[0].mount.as_ref().unwrap().saddled());
        assert!(e.use_mount(eye, DVec3::Z, 5., PlayerId::HOST, &mut inv, 1, false));
        let id = e.mount_for_player(PlayerId::HOST).unwrap();
        // One rider sits half a block forward at the standing anchor 2.0
        // (2.375 - 0.375), feet 0.6 below it.
        let lone = e.mount_seat(id, PlayerId::HOST).unwrap();
        assert!((lone - DVec3::new(5.5, 140. + 2.0 - 0.6, 5.)).length() < 1e-6, "{lone}");
        assert!(e.use_mount(eye, DVec3::Z, 5., PlayerId(7), &mut inv, 1, false));
        let (front, back) = (e.mount_seat(id, PlayerId::HOST).unwrap(), e.mount_seat(id, PlayerId(7)).unwrap());
        assert!((front.x - 5.5).abs() < 1e-6 && (back.x - 4.3).abs() < 1e-6, "{front} {back}");
        // Seated: the 0.945-tall box, both riders at 0.945 - 0.375 + 0.2.
        let s = e.mobs[0].mount.as_mut().unwrap();
        s.sit_down();
        s.pose_time = camel::SITDOWN_TICKS;
        assert!((e.mobs[0].shape().height - (2.375_f32 - 1.43_f32) as f64).abs() < 1e-6);
        let front = e.mount_seat(id, PlayerId::HOST).unwrap();
        let anchor = (2.375_f32 - 1.43_f32) as f64 - 0.375 + 0.2_f32 as f64;
        assert!((front.y - (140. + anchor - 0.6)).abs() < 1e-5, "{}", front.y - 140.);
        // Halfway down, the front seat is between the two.
        e.mobs[0].mount.as_mut().unwrap().pose_time = 20;
        let mid = e.mount_seat(id, PlayerId::HOST).unwrap().y - 140. + 0.6;
        assert!(mid > anchor && mid < 2.0, "{mid}");
        // The rear rider moves to the front when the driver gets off.
        assert!(e.dismount_animal(&world(), PlayerId::HOST).is_some());
        assert_eq!(e.mobs[0].mount.as_ref().unwrap().rider, Some(PlayerId(7)));
        // Babies: 0.95 × 1.4 standing, 0.95 × 0.425 seated.
        let mut baby = Mob::new(MobKind::Camel, DVec3::ZERO, 0.0);
        baby.baby = true;
        assert_eq!((baby.shape().half_width * 2.0, baby.shape().height), (0.95_f32 as f64, 1.4_f32 as f64));
        baby.mount.as_mut().unwrap().sit_down();
        assert_eq!(baby.shape().height, 0.425_f32 as f64);
    }

    /// v1.2 Track 6 (FOO-04c): shears take the body's piece, then the
    /// saddle, off a mount nobody rides, dropping it at the passenger
    /// attachment with the piece's sound and a `shear` event; never while
    /// ridden or sneaking, and a cursed piece only in Creative.
    #[test]
    fn shears_take_gear_off_mounts() {
        use crate::event_cues::Cue;
        let sounds = |e: &Entities| -> Vec<Cue> {
            e.pending_sounds
                .iter()
                .filter_map(|ev| match ev {
                    super::super::EntityEvent::Sound { sound: super::super::MobSound::Event(c), .. } => Some(*c),
                    _ => None,
                })
                .collect()
        };
        let mut e = Entities::new(41);
        let at = DVec3::new(5.5, 140.0, 5.5);
        e.spawn(MobKind::Horse, at);
        e.ensure_mob_ids();
        {
            let s = e.mobs[0].mount.as_mut().unwrap();
            s.tame = true;
            s.slots[0] = Some(Stack::new(Item::SADDLE, 1));
            s.slots[1] = Some(Stack::new(Item::DIAMOND_HORSE_ARMOR, 1));
        }
        assert!(!e.shear_mount_gear(0, PlayerId::HOST, true, false), "not while sneaking");
        e.mobs[0].mount.as_mut().unwrap().rider = Some(PlayerId(2));
        assert!(!e.shear_mount_gear(0, PlayerId::HOST, false, false), "not while ridden");
        e.mobs[0].mount.as_mut().unwrap().rider = None;
        assert!(e.shear_mount_gear(0, PlayerId::HOST, false, false));
        let item = e.items.last().unwrap();
        assert_eq!(item.stack.item, Item::DIAMOND_HORSE_ARMOR, "the body before the saddle");
        assert!((item.pos - (at + DVec3::new(0.0, 1.44375, 0.0))).length() < 1e-9, "{}", item.pos);
        assert!(e.shear_mount_gear(0, PlayerId::HOST, false, false));
        assert_eq!(e.items.last().unwrap().stack.item, Item::SADDLE);
        assert!(!e.shear_mount_gear(0, PlayerId::HOST, false, false), "nothing left");
        assert_eq!(sounds(&e), [Cue::HorseArmorUnequip, Cue::SaddleUnequip]);
        // A llama's cursed carpet stays on but for a Creative player.
        let mut e = Entities::new(42);
        e.spawn(MobKind::Llama, at);
        e.ensure_mob_ids();
        let mut carpet =
            Stack::new(Item::from_block(crate::world::block::Block::carpet(crate::color::DyeColor::Red)), 1);
        carpet.enchants.set(crate::enchant::Enchantment::BindingCurse, 1);
        e.mobs[0].mount.as_mut().unwrap().slots[1] = Some(carpet);
        assert!(!e.shear_mount_gear(0, PlayerId::HOST, false, false));
        assert!(e.shear_mount_gear(0, PlayerId::HOST, false, true));
        assert_eq!(sounds(&e), [Cue::LlamaCarpetUnequip]);
        let item = e.items.last().unwrap();
        assert!((item.pos - (at + DVec3::new(0.0, 1.37, -0.3))).length() < 1e-9, "{}", item.pos);
        // Pigs and striders lose their saddles.
        for kind in [MobKind::Pig, MobKind::Strider, MobKind::Camel] {
            let mut e = Entities::new(43);
            e.spawn(kind, at);
            e.ensure_mob_ids();
            e.mobs[0].mount.as_mut().unwrap().slots[0] = Some(Stack::new(Item::SADDLE, 1));
            assert!(e.shear_mount_gear(0, PlayerId::HOST, false, false), "{kind:?}");
            assert!(!e.mobs[0].mount.as_ref().unwrap().saddled(), "{kind:?}");
        }
        // Other mobs aren't this rule's.
        let mut e = Entities::new(44);
        e.spawn(MobKind::Cow, at);
        assert!(!e.shear_mount_gear(0, PlayerId::HOST, false, false));
    }
}

#[cfg(test)]
mod look_tests {
    use super::*;

    /// v1.12 Track 4: the capture scenes' looks name a coat, markings,
    /// saddle, chest, armor or carpet, only on the kinds that take them.
    #[test]
    fn capture_looks_dress_horses_and_llamas() {
        let mut rng = Rng::new(3);
        let mut horse = State::new(MobKind::Horse, &mut rng);
        let look = Look::parse(MobKind::Horse, "dark_brown:markings_blackdots:saddle:leather_lime").unwrap();
        look.apply(&mut horse);
        assert_eq!((horse.variant, horse.marking), (6, 4));
        assert!(horse.saddled());
        let armor = horse.slots[1].unwrap();
        assert_eq!(armor.item, Item::LEATHER_HORSE_ARMOR);
        assert_eq!(crate::inventory::components::dye_tint(&armor), Some(crate::color::DyeColor::Lime.rgb()));
        let mut llama = State::new(MobKind::Llama, &mut rng);
        Look::parse(MobKind::Llama, "gray:chest:carpet_light_blue").unwrap().apply(&mut llama);
        assert_eq!(llama.variant, 3);
        assert!(llama.chest);
        let carpet = crate::world::block::Block::carpet(crate::color::DyeColor::LightBlue);
        assert_eq!(llama.slots[1].unwrap().item, Item::from_block(carpet));
        assert!(Look::parse(MobKind::Donkey, "chest:saddle").is_some());
        for (kind, spec) in [
            (MobKind::Llama, "saddle"),
            (MobKind::Donkey, "iron"),
            (MobKind::Donkey, "markings_white"),
            (MobKind::Horse, "carpet_red"),
            (MobKind::Horse, "chest"),
            (MobKind::Horse, "leather_mauve"),
            (MobKind::Wolf, "white"),
        ] {
            assert!(Look::parse(kind, spec).is_none(), "{kind:?} {spec}");
        }
    }
}
