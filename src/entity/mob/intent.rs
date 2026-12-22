//! v1.13 Track 3 (custom mobs): `mob.intent`, what a mod's code asks one mob
//! to do in place of its own goals until the intent is cleared or can't be
//! carried out.
//!
//! [`Entities::aim_intents`] runs before anything else in the entity update:
//! it finds whoever an intent names, ends the ones that can't go on, and says
//! which mobs follow theirs this tick ([`Mob::steered`]). A followed intent
//! takes the place of the mob's own thinking ([`Mob::follow_intent`]), and
//! moves it with the same navigation and move controls its goals use.
//!
//! For its first two ticks the mob's own goals run once more with their
//! movement and look flags disabled, as `Mob.updateControlFlags` does for a
//! steered mob, so each goal stops in its own way before the intent begins.
//!
//! An intent waits, and the mob is its own again, while a rider steers it and
//! while it sleeps, sits on its owner's order, trades, or is held in a state
//! of its own ([`Mob::intent_waits`]). A lead pulls harder than an intent, and
//! a mob riding something doesn't walk. Death ends it. An intent isn't saved.

use glam::DVec3;
use serde_json::Value;

use super::illager::Aim;
use super::{Mob, MobKind, line_of_sight};
use crate::entity::holder::Uuid;
use crate::entity::nether::Foe;
use crate::entity::{Ctx, Entities, EntityEvent, MobWorld, PlayerId, Rng};
use crate::physics::Shape;

/// The fastest an intent moves a mob, as a goal's speed modifier.
pub const MAX_SPEED: f64 = 4.0;
/// How near a place an intent may ask for, in blocks.
pub const WITHIN: (f64, f64) = (0.5, 64.0);
/// The furthest coordinate an intent takes, which is Java's world border.
const FAR: f64 = 3.0e7;
/// How far ahead of a mob its way is looked for. A ghast sweeps its body along
/// all of it each time, so a place at the world's end would stop the game.
const AHEAD: f64 = 48.0;
/// `MeleeAttackGoal.attackInterval`.
const ATTACK_INTERVAL: i32 = 20;
/// Ticks without moving a block after which a place counts as out of reach.
const STALL_TICKS: u32 = 200;
/// Ticks the mob's own goals get to stop, one full selector update at least.
const SETTLE: u8 = 2;
/// Ends kept for [`Entities::take_ended_intents`].
const MAX_ENDED: usize = 256;

/// Someone an intent names. Mobs go by the UUID commands know them by, and
/// players by their id here, since only the host knows their UUIDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Who {
    Player(PlayerId),
    Mob(Uuid),
}

/// Where an intent points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spot {
    At(DVec3),
    Entity(Who),
}

/// What a mod's code asks a mob to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Intent {
    /// Go there and stay there. `speed` is a goal's speed modifier (1 is the
    /// mob's own pace) and `within` how near is near enough, in blocks.
    MoveTo { to: Spot, speed: f64, within: f64 },
    /// Stand still and look at it.
    LookAt(Spot),
    /// Go to it and hit it once a second, as `MeleeAttackGoal` does.
    Attack { target: Who, speed: f64 },
    /// Stand still.
    Stop,
}

/// Why a mob wasn't given an intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntentError {
    /// No living mob has that UUID in this level.
    NoMob,
    /// The kind has no navigation a goal could use.
    Kind(MobKind),
    /// The mob has no attack damage.
    NoAttack(MobKind),
    /// The intent names the mob itself.
    Itself,
    /// A number is out of range or not a number.
    Value,
    /// The JSON isn't an intent ([`Intent::parse`]).
    Json(&'static str),
}

impl std::fmt::Display for IntentError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            IntentError::NoMob => f.write_str("there is no such mob here"),
            IntentError::Kind(k) => write!(f, "a {} can't be steered", k.name().replace('_', " ")),
            IntentError::NoAttack(k) => write!(f, "a {} has no attack of its own", k.name().replace('_', " ")),
            IntentError::Itself => f.write_str("an intent can't name the mob it is for"),
            IntentError::Value => write!(
                f,
                "an intent needs a place inside the world, a speed above 0 and up to {MAX_SPEED}, and a distance from {} to {}",
                WITHIN.0, WITHIN.1
            ),
            IntentError::Json(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for IntentError {}

/// Why an intent ended by itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// The mob died or left the level.
    Died,
    /// Whoever it names died, left, or can't be attacked.
    Gone,
    /// There is no way there: the mob stood still for ten seconds.
    Unreachable,
}

/// Whoever an intent names, as the entity pass last saw them.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Seen {
    foe: Foe,
    pos: DVec3,
    shape: Shape,
    /// Eye height above `pos`.
    eye: f64,
}

/// A mob's intent and how it is going.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Steered {
    intent: Intent,
    /// Whether the mob follows it this tick rather than its own goals.
    on: bool,
    settle: u8,
    seen: Option<Seen>,
    arrived: bool,
    /// Ticks until the next blow.
    wait: i32,
    /// Where it last got on, and the ticks since.
    mark: DVec3,
    stalled: u32,
}

/// The level's intents, for [`Entities`].
#[derive(Clone, Debug, Default)]
pub(in crate::entity) struct Steering {
    /// Whether any mob may have an intent.
    any: bool,
    ended: Vec<(Uuid, Ended)>,
}

impl Intent {
    /// Reads what a mod's code passes to `mob.intent`: one of
    /// `{"move_to": place, "speed": 1, "within": 1.5}`, `{"look_at": place}`,
    /// `{"attack": uuid, "speed": 1}` and `{"stop": true}`. A place is
    /// `[x, y, z]` or an entity's UUID. `player` says which player a UUID
    /// is, since only the host knows theirs; any other UUID is a mob's.
    pub fn parse(v: &Value, player: impl Fn(Uuid) -> Option<PlayerId>) -> Result<Self, IntentError> {
        const PLACE: IntentError = IntentError::Json("a place is three numbers or an entity's UUID");
        let wrong = |why| Err(IntentError::Json(why));
        let Some(map) = v.as_object() else { return wrong("an intent is a JSON object") };
        let mut what = map.keys().filter(|k| matches!(k.as_str(), "move_to" | "look_at" | "attack" | "stop"));
        let (Some(what), None) = (what.next(), what.next()) else {
            return wrong("an intent has exactly one of move_to, look_at, attack and stop");
        };
        let takes: &[&str] = match what.as_str() {
            "move_to" => &["speed", "within"],
            "attack" => &["speed"],
            _ => &[],
        };
        if map.keys().any(|k| k != what && !takes.contains(&k.as_str())) {
            return wrong("an intent has a key that isn't one of its own (move_to: speed, within; attack: speed)");
        }
        let number = |key: &str, default: f64| match map.get(key) {
            None => Ok(default),
            Some(n) => n.as_f64().ok_or(IntentError::Json("an intent's speed and within are numbers")),
        };
        let who = |v: &Value| {
            let uuid = v.as_str().and_then(Uuid::parse).filter(|u| u.is_some())?;
            Some(player(uuid).map_or(Who::Mob(uuid), Who::Player))
        };
        let spot = |v: &Value| match v.as_array().map(Vec::as_slice) {
            Some([x, y, z]) => match (x.as_f64(), y.as_f64(), z.as_f64()) {
                (Some(x), Some(y), Some(z)) => Ok(Spot::At(DVec3::new(x, y, z))),
                _ => Err(PLACE),
            },
            Some(_) => Err(PLACE),
            None => who(v).map(Spot::Entity).ok_or(PLACE),
        };
        let at = &map[what];
        let intent = match what.as_str() {
            "move_to" => Intent::MoveTo { to: spot(at)?, speed: number("speed", 1.0)?, within: number("within", 1.5)? },
            "look_at" => Intent::LookAt(spot(at)?),
            "attack" => {
                let target = who(at).ok_or(IntentError::Json("attack takes an entity's UUID"))?;
                Intent::Attack { target, speed: number("speed", 1.0)? }
            }
            _ if *at == Value::Bool(true) => Intent::Stop,
            _ => return wrong("stop takes true"),
        };
        if intent.valid() { Ok(intent) } else { Err(IntentError::Value) }
    }

    fn who(&self) -> Option<Who> {
        match *self {
            Intent::MoveTo { to: Spot::Entity(who), .. } | Intent::LookAt(Spot::Entity(who)) => Some(who),
            Intent::Attack { target, .. } => Some(target),
            _ => None,
        }
    }

    /// Whether every number is one a mob can use.
    fn valid(&self) -> bool {
        let speed_ok = |s: f64| s > 0.0 && s <= MAX_SPEED;
        let spot_ok = |s: Spot| match s {
            Spot::At(p) => p.is_finite() && p.abs().max_element() <= FAR,
            Spot::Entity(_) => true,
        };
        match *self {
            Intent::MoveTo { to, speed, within } => {
                spot_ok(to) && speed_ok(speed) && (WITHIN.0..=WITHIN.1).contains(&within)
            }
            Intent::LookAt(at) => spot_ok(at),
            Intent::Attack { speed, .. } => speed_ok(speed),
            Intent::Stop => true,
        }
    }
}

/// Kinds no intent moves: they have no navigation a goal could use (each
/// flies, swims or sits by rules of its own), or they are a boss.
fn unsteerable(kind: MobKind) -> bool {
    use MobKind as K;
    matches!(kind, K::Bat | K::Phantom | K::Vex | K::Squid | K::GlowSquid | K::Shulker | K::Wither)
}

/// Kinds whose move control heads straight for a point, with no path.
fn heads_straight(kind: MobKind) -> bool {
    matches!(kind, MobKind::Ghast | MobKind::HappyGhast) || crate::entity::nautilus::is_nautilus(kind)
}

impl Mob {
    /// Whether an intent moves it this tick rather than its own goals.
    #[inline]
    pub(in crate::entity) fn steered(&self) -> bool {
        self.intent.as_ref().is_some_and(|s| s.on)
    }

    /// Whether it has an attack a blow could use. A creeper has the
    /// attribute, but `Creeper.doHurtTarget` does nothing.
    fn has_blow(&self) -> bool {
        let d = crate::entity::attributes::by_id("attack_damage").expect("an attribute");
        self.custom_def().is_some_and(|c| c.attack.is_some())
            || self.kind != MobKind::Creeper && self.attribute_holder().default_base(d).is_some()
    }

    /// Whether an intent waits while the mob does as it would without one.
    fn intent_waits(&self) -> bool {
        let steered = self.player_riders().next().is_some()
            || self.head.carrying_mob
            || self.mob_steered
            || self.mount.as_ref().is_some_and(|s| s.mob_controlled);
        let pet = self.animal.as_ref().is_some_and(|a| {
            a.sleeping || a.sit_pose || a.sitting || a.perched.is_some() || a.long_jumping || a.long_jump.is_some()
        });
        steered
            || pet
            || self.villager.as_ref().is_some_and(|v| v.sleeping || v.trading)
            || self.warden.as_ref().is_some_and(|s| s.digging_or_emerging())
            || self.creaking.as_ref().is_some_and(|s| !s.can_move || s.teardown > 0.0)
            || self.aquatic.as_ref().is_some_and(|a| a.play_dead > 0.0)
            || self.armadillo.as_ref().is_some_and(|s| s.scared())
            || self.frog.as_ref().is_some_and(|s| s.pose != 0)
            || self.sulfur_has_block()
    }

    /// One tick of the intent it follows, in place of [`Mob::think`].
    pub(super) fn follow_intent<W: MobWorld + ?Sized>(
        &mut self,
        dt: f32,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        // Without it in place, `think` below is the mob's own.
        let Some(mut s) = self.intent.take() else { return (None, 0.0) };
        let wish = if s.settle > 0 {
            s.settle -= 1;
            let carrying = std::mem::replace(&mut self.head.carrying_mob, true);
            let _ = self.think(dt, world, ctx, rng, events);
            self.head.carrying_mob = carrying;
            if s.settle == 0 {
                self.still_own_goals();
                s.mark = self.pos;
                s.stalled = 0;
            }
            (None, 0.0)
        } else {
            self.carry_out(&mut s, dt, world, ctx, rng, events)
        };
        self.intent = Some(s);
        wish
    }

    /// What its goals leave behind once they have stopped.
    fn still_own_goals(&mut self) {
        self.drop_chase_target();
        self.stop_brain_walk();
        self.move_ctl.wanted = None;
        self.path_move = false;
        self.ai = super::Ai::Idle;
        self.lift = false;
        // One lit by hand burns on (`Creeper.tick`).
        if !self.ignited {
            self.fuse = 0.0;
        }
        self.swelling = false;
        if let Some(f) = self.fox.as_mut() {
            (f.sitting, f.crouching) = (false, false);
        }
    }

    fn carry_out<W: MobWorld + ?Sized>(
        &mut self,
        s: &mut Steered,
        dt: f32,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        let ticks = ((dt / crate::entity::motion::TICK).round() as i32).max(1);
        s.wait = (s.wait - ticks).max(0);
        // v1.14 Track 5: a creeper lit by hand goes off whatever it does.
        if self.ignited {
            self.creeper_swell(events);
            if self.dying.is_some() {
                return (None, 0.0);
            }
        }
        // `FloatGoal`, which only holds `JUMP`.
        if self.kind.floats() && self.ground_moves(world) && self.float_can_use(world) && rng.next_f32() < 0.8 {
            self.jump = true;
        }
        let wish = match s.intent {
            Intent::Stop => None,
            Intent::LookAt(at) => {
                if let Some(eye) = look_point(at, s.seen) {
                    self.look_toward(eye);
                }
                None
            }
            Intent::MoveTo { to, speed, within } => {
                let goal = match to {
                    Spot::At(p) => Some(p),
                    Spot::Entity(_) => s.seen.map(|seen| seen.pos),
                };
                goal.and_then(|goal| {
                    // Once there, it stays until pushed a block away.
                    let near = within + if s.arrived { 1.0 } else { 0.0 };
                    s.arrived = self.near(goal, near);
                    (!s.arrived).then_some((goal, speed, false))
                })
            }
            Intent::Attack { speed, .. } => s.seen.and_then(|seen| {
                let eye = seen.pos + DVec3::Y * seen.eye;
                self.set_look_at(eye, super::head::ATTACK_LOOK, super::head::ATTACK_LOOK);
                let reach = crate::entity::endermite::within_melee(self.pos, self.shape(), seen.pos, seen.shape);
                if reach && line_of_sight(world, self.look_eye(), eye) {
                    s.stalled = 0;
                    if s.wait == 0 {
                        s.wait = ATTACK_INTERVAL;
                        self.blow(seen, ctx, rng, events);
                    }
                }
                let beside = (seen.pos - self.pos).with_y(0.0).length() <= 0.8 && reach;
                (!beside).then_some((seen.pos, speed, true))
            }),
        };
        // `closeRangeLeashBehaviour` pulls before any goal's move.
        if let Some(lead) = self.leash_think(dt, world, rng) {
            s.stalled = 0;
            return lead;
        }
        let Some((goal, speed, hunting)) = wish.filter(|_| self.riding.is_none()) else {
            s.stalled = 0;
            s.mark = self.pos;
            if !self.nav.is_done() || self.move_ctl.wanted.is_some() {
                self.stop_navigation();
                self.move_ctl.wanted = None;
            }
            if self.kind == MobKind::Rabbit {
                self.rabbit_after_goals(world, ctx, rng, events);
            }
            return (None, 0.0);
        };
        // At the end of a taut lead it strains until the lead comes off.
        if self.pos.distance_squared(s.mark) >= 1.0 || self.leash.is_some() {
            s.mark = self.pos;
            s.stalled = 0;
        }
        s.stalled = s.stalled.saturating_add(ticks as u32);
        self.go(goal, speed, hunting, world, ctx, rng, events)
    }

    /// Whether `goal` is within `reach` blocks: across and up or down for a
    /// walker, which stands on the ground below a point in the air, and in a
    /// straight line for the rest.
    fn near(&self, goal: DVec3, reach: f64) -> bool {
        let d = goal - self.pos;
        if self.kind.walks_on_ground() || self.kind.is_cube() {
            d.with_y(0.0).length() <= reach && d.y.abs() <= reach.max(2.0)
        } else {
            d.length() <= reach + self.shape().half_width
        }
    }

    /// One tick toward `goal` at a goal's speed modifier.
    #[allow(clippy::too_many_arguments)]
    fn go<W: MobWorld + ?Sized>(
        &mut self,
        goal: DVec3,
        modifier: f64,
        hunting: bool,
        world: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> (Option<DVec3>, f64) {
        // No column has a path above or below the world.
        let (low, high) = (f64::from(crate::world::chunk::WORLD_MIN_Y), 320.0);
        let goal = DVec3::new(goal.x, goal.y.clamp(low, high), goal.z);
        let goal = self.pos + (goal - self.pos).clamp_length_max(AHEAD);
        if self.kind.is_cube() {
            self.cube_head_for(world, goal, modifier, hunting, rng);
            return (None, 0.0);
        }
        if heads_straight(self.kind) {
            self.move_ctl.wanted = Some(goal);
            self.move_ctl.speed = modifier;
            return (None, 0.0);
        }
        let speed = self.goal_speed(modifier);
        let wish = self.pursue(world, goal, speed, true, hunting, rng);
        match self.kind {
            // `Rabbit.customServerAiStep` is what hops.
            MobKind::Rabbit => self.rabbit_after_goals(world, ctx, rng, events),
            MobKind::Villager | MobKind::WanderingTrader => self.open_path_doors(world, events),
            _ => {}
        }
        (wish, speed)
    }

    /// `Mob.doHurtTarget` on whoever the intent names.
    fn blow(&mut self, seen: Seen, ctx: &Ctx, rng: &mut Rng, events: &mut Vec<EntityEvent>) {
        match seen.foe {
            Foe::Player(id) => {
                if let Some(t) = ctx.players.iter().find(|t| t.id == id) {
                    let dir = (t.pos - self.pos).with_y(0.0).normalize_or(DVec3::X);
                    self.hostile_melee_hit(t, dir, rng, events);
                }
            }
            Foe::Mob(uid) => self.melee_hit(Aim::Mob(uid, seen.pos, seen.shape, seen.eye), rng, events),
        }
    }
}

fn look_point(at: Spot, seen: Option<Seen>) -> Option<DVec3> {
    match at {
        Spot::At(p) => Some(p),
        Spot::Entity(_) => seen.map(|s| s.pos + DVec3::Y * s.eye),
    }
}

impl Entities {
    /// `mob.intent`: has the mob with this UUID do `intent` in place of its
    /// own goals, and in place of any intent it had.
    pub fn set_mob_intent(&mut self, mob: Uuid, intent: Intent) -> Result<(), IntentError> {
        if !intent.valid() {
            return Err(IntentError::Value);
        }
        if intent.who() == Some(Who::Mob(mob)) {
            return Err(IntentError::Itself);
        }
        let m = self.mobs.iter_mut().find(|m| mob.is_some() && m.uuid == mob && m.alive()).ok_or(IntentError::NoMob)?;
        if unsteerable(m.kind) {
            return Err(IntentError::Kind(m.kind));
        }
        if matches!(intent, Intent::Attack { .. }) && !m.has_blow() {
            return Err(IntentError::NoAttack(m.kind));
        }
        // A new intent goes on from the old one, blow and all.
        let (on, settle, wait) = m.intent.as_ref().map_or((false, SETTLE, 0), |s| (s.on, s.settle, s.wait));
        let (seen, mark) = (None, m.pos);
        m.intent = Some(Box::new(Steered { intent, on, settle, seen, arrived: false, wait, mark, stalled: 0 }));
        self.steering.any = true;
        Ok(())
    }

    /// `mob.clear_intent`: gives the mob its own goals back. False when it
    /// had no intent.
    pub fn clear_mob_intent(&mut self, mob: Uuid) -> bool {
        let m = self.mobs.iter_mut().find(|m| mob.is_some() && m.uuid == mob && m.intent.is_some());
        m.map(Mob::end_intent).is_some()
    }

    /// The intent the mob has, and whether a `MoveTo` has arrived.
    pub fn mob_intent(&self, mob: Uuid) -> Option<(Intent, bool)> {
        let m = self.mobs.iter().find(|m| mob.is_some() && m.uuid == mob)?;
        m.intent.as_ref().map(|s| (s.intent, s.arrived))
    }

    /// The intents that ended by themselves since the last call, oldest
    /// first. Only the latest [`MAX_ENDED`] are kept.
    pub fn take_ended_intents(&mut self) -> Vec<(Uuid, Ended)> {
        std::mem::take(&mut self.steering.ended)
    }

    /// Before the update: see [`self`].
    pub(in crate::entity) fn aim_intents(&mut self, ctx: &Ctx) {
        if !self.steering.any {
            return;
        }
        let mut views = rustc_hash::FxHashMap::default();
        for m in self.mobs.iter().filter(|m| m.intent.is_some()) {
            if let Some(who @ Who::Mob(_)) = m.intent.as_ref().and_then(|s| s.intent.who()) {
                views.insert(uuid_of(who), None);
            }
        }
        if !views.is_empty() {
            self.ensure_mob_ids();
            for m in self.mobs.iter().filter(|m| m.uuid.is_some() && m.alive()) {
                if let Some(view) = views.get_mut(&m.uuid) {
                    *view = Some(Seen { foe: Foe::Mob(m.uid), pos: m.pos, shape: m.shape(), eye: m.eye_height() });
                }
            }
        }
        let mut any = false;
        for m in self.mobs.iter_mut().filter(|m| m.intent.is_some()) {
            let alive = m.alive();
            let waits = m.intent_waits();
            let s = m.intent.as_mut().expect("filtered");
            let attack = matches!(s.intent, Intent::Attack { .. });
            s.seen = s.intent.who().and_then(|who| match who {
                Who::Mob(uuid) => views.get(&uuid).copied().flatten(),
                Who::Player(id) => ctx
                    .players
                    .iter()
                    .find(|t| t.id == id && t.alive && !t.spectator && (!attack || t.targetable))
                    .map(|t| Seen { foe: Foe::Player(id), pos: t.pos, shape: t.shape, eye: t.eye().y - t.pos.y }),
            });
            let ended = if !alive {
                Some(Ended::Died)
            } else if s.intent.who().is_some() && s.seen.is_none() {
                Some(Ended::Gone)
            } else {
                (s.stalled > STALL_TICKS).then_some(Ended::Unreachable)
            };
            if let Some(why) = ended {
                m.end_intent();
                if self.steering.ended.len() >= MAX_ENDED {
                    self.steering.ended.remove(0);
                }
                self.steering.ended.push((m.uuid, why));
                continue;
            }
            any = true;
            if s.on == waits {
                s.on = !waits;
                s.settle = SETTLE;
            }
        }
        self.steering.any = any;
    }
}

fn uuid_of(who: Who) -> Uuid {
    match who {
        Who::Mob(uuid) => uuid,
        Who::Player(_) => Uuid::default(),
    }
}

impl Mob {
    pub(in crate::entity) fn end_intent(&mut self) {
        let on = self.steered();
        self.intent = None;
        if on {
            self.stop_navigation();
            self.move_ctl.wanted = None;
        }
    }
}

#[cfg(test)]
mod tests;
