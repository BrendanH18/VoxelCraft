//! Thrown splash potions, like Java's: they fly under gravity, shatter on a
//! block or whatever they hit, and splash everything within four blocks
//! (two vertically) with an effect scaled by distance. Players throw them
//! (10 blocks a second, aimed 20 degrees high) and witches lob them at
//! their targets.

use glam::DVec3;

use super::projectile_tick::ProjectileTick;
use super::{Ctx, EntityEvent, Mob, MobKind, PlayerId};
use crate::potion::Potion;
use crate::simulation::effects::{Active, Effect};

/// A player's throw speed (Java's 0.5 blocks a tick).
pub const THROW_SPEED: f64 = 10.0;
/// Blocks per second squared (Java's 0.05 per tick²).
const GRAVITY: f64 = 20.0;
/// How far a splash reaches horizontally and vertically.
const REACH: f64 = 4.0;
const REACH_Y: f64 = 2.0;
/// Java 26.3 splash items have no reduced duration component; the default is 1.
const DURATION_SCALE: f32 = 1.0;
/// Longest move per collision check (blocks).
const STEP: f64 = 0.2;
const MAX_FLIGHT: f32 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThrownPotion {
    pub potion: Potion,
    /// v1.14 Track 6: the stack thrown, where it holds more than `potion`
    /// ([`super::brew`]); Track 19: or is more in any way
    /// ([`super::brew::kept`]).
    pub own: Option<crate::inventory::Stack>,
    pub lingering: bool,
    /// The throwing player; witches throw with `None`.
    pub owner: Option<PlayerId>,
    /// v1.0 gap Track 8g: the witch that threw it (`Mob::uid`), whom its
    /// harm names. v1.0 final F8: saved as `thrower` when there is one
    /// (Java's `Projectile` saves its `Owner`), so a reloaded witch's
    /// potion still names her.
    pub thrower: Option<u32>,
    pub pos: DVec3,
    /// Position at the start of the last simulation step, for rendering.
    pub previous_pos: DVec3,
    pub vel: DVec3,
    age: f32,
    /// v1.0 gap Track 8d: `remainingFireTicks` (it applies block effects,
    /// `ThrowableProjectile.tick`). Saved (v1.0 gap Track 8e), as Java's `Fire`.
    fire: u16,
    /// v1.0 final Track F2: ticks until it can use a portal again
    /// (`Entity.portalCooldown`; not saved).
    pub portal_cooldown: u16,
    pub identity: super::objects::Identity,
    /// v1.0 second gap round R12e: `Projectile.leftOwner`: the potion has
    /// left its thrower's box (grown by its motion and a block), and
    /// `canHitEntity` lets it hit the thrower from then on. Saved as
    /// `left_owner` (Java's `LeftOwner`), written only once set.
    pub left_owner: bool,
}

/// Aims `dir` twenty degrees higher, Java's throw offset for potions.
pub fn aim_up(dir: DVec3) -> DVec3 {
    let dir = dir.normalize_or(DVec3::X);
    let pitch = dir.y.clamp(-1.0, 1.0).asin() + 20f64.to_radians();
    let flat = DVec3::new(dir.x, 0.0, dir.z).normalize_or(DVec3::X);
    flat * pitch.cos() + DVec3::Y * pitch.sin()
}

/// A potion, and the stack that holds more than it.
type Brew = (Potion, Option<crate::inventory::Stack>);

impl ThrownPotion {
    /// v1.14 Track 19: `Entity.tickCount`, for how it is drawn.
    pub(super) fn ticks(&self) -> u32 {
        (self.age * 20.0).round() as u32
    }

    /// v1.14 Track 19: a guest's copy, `ticks` old.
    pub(super) fn set_ticks(&mut self, ticks: u32) {
        self.age = ticks as f32 / 20.0;
    }

    /// v1.14 Track 19: the stack it is drawn as (`getItem`). A guest knows
    /// only the colour of contents of their own, on a splash potion.
    pub(crate) fn shown(&self) -> crate::inventory::Stack {
        use crate::inventory::Stack;
        use crate::item::Item;
        match (self.own, self.lingering) {
            (Some(own), true) => Stack { item: Item::LINGERING_POTION, ..own },
            (Some(own), false) => own,
            (None, true) => Stack::lingering_potion(self.potion),
            (None, false) => Stack::new(Item::splash_potion(self.potion), 1),
        }
    }

    /// v1.14 Track 19: thrown from `stack`, whose potion it already has.
    pub(super) fn of(mut self, stack: &crate::inventory::Stack) -> Self {
        self.own = None;
        self.own = super::brew::kept(stack, self.shown());
        self
    }

    /// The colour of its liquid and of its splash (`PotionContents.getColor`).
    pub fn colour(&self) -> [u8; 3] {
        super::brew::colour(self.own).unwrap_or_else(|| self.potion.colour())
    }

    /// v1.0 gap Track 8e: the level file's copy, with its fire.
    pub(super) fn save(&self) -> serde_json::Value {
        use super::saved_projectiles::v3;
        let mut v = serde_json::json!({
            "potion": self.potion.info().id,
            "lingering": self.lingering,
            "owner": self.owner.map(|p| p.0),
            "pos": v3(self.pos),
            "motion": v3(self.vel),
            "age": self.age,
            "fire": self.fire,
        });
        // v1.0 final F8: written only when a witch threw it.
        if let Some(uid) = self.thrower {
            v["thrower"] = uid.into();
        }
        // R9: Java's `PortalCooldown`, written only while it runs.
        if self.portal_cooldown > 0 {
            v["portal_cooldown"] = self.portal_cooldown.into();
        }
        // R12e: Java's `LeftOwner`, written only once true.
        if self.left_owner {
            v["left_owner"] = true.into();
        }
        if self.identity != Default::default() {
            v["identity"] = self.identity.save();
        }
        super::brew::save(self.own, &mut v);
        v
    }

    /// R9: Java's `yRot` (degrees), along its motion (see
    /// [`super::thrown::Thrown::java_yaw`]).
    pub(super) fn java_yaw(&self) -> f32 {
        super::projectile::rotation_of(self.vel).0
    }

    pub(super) fn load(v: &serde_json::Value) -> Option<Self> {
        use super::saved_projectiles as s;
        let pos = s::read_v3(&v["pos"])?;
        Some(Self {
            identity: super::objects::Identity::load(&v["identity"]),
            portal_cooldown: super::portal_travel::saved_cooldown(&v["portal_cooldown"]),
            potion: Potion::from_id(v["potion"].as_str()?)?,
            own: super::brew::saved(v),
            lingering: v["lingering"].as_bool().unwrap_or(false),
            owner: v["owner"].as_u64().and_then(|u| u32::try_from(u).ok()).map(PlayerId),
            thrower: v["thrower"].as_u64().and_then(|u| u32::try_from(u).ok()),
            pos,
            previous_pos: pos,
            vel: s::read_v3(&v["motion"]).unwrap_or(DVec3::ZERO),
            age: s::read_f32(v, "age", 0.0).clamp(0.0, MAX_FLIGHT),
            fire: s::read_fire(v),
            left_owner: v["left_owner"].as_bool().unwrap_or(false),
        })
    }

    /// v1.0 gap Track 8d: on fire (`isOnFire`).
    pub fn burning(&self) -> bool {
        self.fire > 0
    }

    /// v1.0 gap Track 8d: a LAN client's copy burns as the host says.
    pub fn set_burning(&mut self, burning: bool) {
        self.fire = if burning { self.fire.max(1) } else { 0 };
    }

    /// A LAN client's copy: drawn only, never simulated.
    pub(super) fn replica(potion: Potion, pos: DVec3, previous_pos: DVec3) -> Self {
        Self {
            identity: Default::default(),
            portal_cooldown: 0,
            potion,
            own: None,
            lingering: false,
            owner: None,
            thrower: None,
            pos,
            previous_pos,
            vel: DVec3::ZERO,
            age: 0.0,
            fire: 0,
            left_owner: false,
        }
    }

    pub fn new(potion: Potion, owner: Option<PlayerId>, pos: DVec3, vel: DVec3) -> Self {
        Self {
            identity: Default::default(),
            portal_cooldown: 0,
            potion,
            own: None,
            lingering: false,
            owner,
            thrower: None,
            pos,
            previous_pos: pos,
            vel,
            age: 0.0,
            fire: 0,
            left_owner: false,
        }
    }

    /// A player's throw from `eye` along their look direction `dir`, adding
    /// their own velocity `carry`.
    pub fn thrown(potion: Potion, owner: PlayerId, eye: DVec3, dir: DVec3, carry: DVec3) -> Self {
        Self::new(potion, Some(owner), eye - DVec3::Y * 0.1, aim_up(dir) * THROW_SPEED + carry)
    }

    /// Moves the potion; returns `false` once it has shattered.
    pub(super) fn update<W: super::MobWorld + ?Sized>(&mut self, tick: &mut ProjectileTick<'_, W>) -> bool {
        let (dt, world, ctx, mobs, boss, events) =
            (tick.dt, tick.world, tick.ctx, &mut *tick.mobs, tick.boss, &mut *tick.events);
        self.age += dt as f32;
        let water = world.block(self.pos.floor().as_ivec3()).is_some_and(|b| b.holds_water());
        self.vel *= if water { 0.8f64 } else { 0.99 }.powf(dt * 20.0);
        if !self.identity.no_gravity() {
            self.vel.y -= GRAVITY * dt;
        }
        let delta = self.vel * dt;
        super::projectile::tick_fire(&mut self.fire, world, self.pos, self.pos + delta, 0.125, 0.25);
        // v1.0 R15b (ENV-01a): `Projectile`'s bubble column pushes.
        let to = self.pos + delta;
        if let Some(dy) = super::projectile::bubble_columns(world, self.pos, to, 0.125, 0.25, self.vel.y / 20.0, false)
        {
            self.vel.y = dy * 20.0;
        }
        // v1.2 Track 4 (PLY-02c): and honey's side.
        if let Some(slide) = super::projectile::honey(world, to, 0.125, 0.25, self.vel / 20.0) {
            self.vel = slide * 20.0;
        }
        // R12e: `Projectile.tick`'s `checkLeftOwner` before the move.
        if !self.left_owner {
            self.left_owner = self.outside_owner(ctx, mobs);
        }
        let steps = (delta.length() / STEP).ceil().max(1.0) as u32;
        for _ in 0..steps {
            let next = self.pos + delta / steps as f64;
            if world.block(next.floor().as_ivec3()).is_some_and(|b| b.stops_flight()) {
                let cell = next.floor().as_ivec3();
                events.push(super::projectile::block_hit(
                    cell,
                    self.pos,
                    self.burning(),
                    self.owner.is_none(),
                    self.owner.map(super::trident::Owner::Player),
                    crate::datapack::game_tags::impact_projectile(
                        if self.lingering { "lingering_potion" } else { "splash_potion" },
                        false,
                    ),
                ));
                // R14: `onHitBlock`'s `douseFire` for water, in front of the face hit.
                if self.potion.is_water() {
                    let face = entry_face(self.pos, next, cell);
                    events.push(EntityEvent::SplashWater { cell, face, owner: self.owner });
                }
                self.pos = next;
                self.shatter(tick);
                return false;
            }
            // v1.1 Track 6 (AUT-01b): an entity hit's `projectile_land`
            // is at the hit location, where this step met the box.
            let prev = self.pos;
            let at = |(min, max): (DVec3, DVec3)| {
                super::projectile::landed(super::projectile::hit_location(prev, next, min, max))
            };
            self.pos = next;
            // v1.0 gap Track 4c: an End crystal or a dragon part stops it
            // too (it has no `onHitEntity`: a crystal survives).
            if let Some(struck) = boss.hit_at(next, true) {
                events.push(boss.box_of(struck).map_or_else(|| super::projectile::landed(next), at).on_boss(struck));
                self.shatter(tick);
                return false;
            }
            // R12e: `canHitEntity`: its thrower (player or witch) only once
            // the potion has left the thrower's box (`leftOwner`).
            let left = self.left_owner;
            let hit_player =
                ctx.players.iter().any(|t| t.alive && t.contains(next) && (left || self.owner != Some(t.id)));
            let hit_mob = mobs.iter().position(|m| {
                let (min, max) = m.aabb();
                m.alive() && (left || self.thrower != Some(m.uid)) && next.cmpge(min).all() && next.cmple(max).all()
            });
            if hit_player || hit_mob.is_some() {
                let hit_box = match hit_mob {
                    Some(i) => Some(mobs[i].aabb()),
                    None => ctx
                        .players
                        .iter()
                        .find(|t| t.alive && t.contains(next) && (left || self.owner != Some(t.id)))
                        .map(|t| t.aabb()),
                };
                let landed = hit_box.map_or_else(|| super::projectile::landed(next), at);
                let who =
                    ctx.players.iter().find(|t| t.alive && t.contains(next) && (left || self.owner != Some(t.id)));
                events.push(match (hit_mob, who) {
                    (Some(i), _) => landed.on_mob(&mobs[i]),
                    (None, Some(t)) => landed.on_player(t.id),
                    (None, None) => landed,
                });
                if self.lingering {
                    if let Some(i) = hit_mob {
                        self.pos = mobs[i].pos;
                    } else if let Some(t) =
                        ctx.players.iter().find(|t| t.alive && t.contains(next) && (left || self.owner != Some(t.id)))
                    {
                        self.pos = t.pos;
                    }
                }
                self.shatter(tick);
                return false;
            }
        }
        self.age < MAX_FLIGHT && !crate::physics::below_world(world, self.pos)
    }

    /// R12e: `Projectile.isOutsideOwnerCollisionRange`: no box of its
    /// thrower meets the potion's (0.25 wide) grown along its motion this
    /// tick and by a block each way; a thrower gone from the world counts
    /// as left (`getOwner()` is null).
    fn outside_owner(&self, ctx: &Ctx, mobs: &[Mob]) -> bool {
        let half = DVec3::new(0.125, 0.0, 0.125);
        let (mut lo, mut hi) = (self.pos - half, self.pos + half + DVec3::Y * 0.25);
        let motion = self.vel / crate::knockback::TICK_RATE;
        lo += motion.min(DVec3::ZERO);
        hi += motion.max(DVec3::ZERO);
        let (lo, hi) = (lo - DVec3::ONE, hi + DVec3::ONE);
        let meets = |a: DVec3, b: DVec3| a.cmplt(hi).all() && b.cmpgt(lo).all();
        if let Some(id) = self.owner {
            return ctx.players.iter().filter(|t| t.id == id && t.alive).all(|t| {
                let h = DVec3::new(t.shape.half_width, 0.0, t.shape.half_width);
                !meets(t.pos - h, t.pos + h + DVec3::Y * t.shape.height)
            });
        }
        match self.thrower {
            Some(uid) => mobs.iter().filter(|m| m.uid == uid && m.alive()).all(|m| {
                let (a, b) = m.aabb();
                !meets(a, b)
            }),
            None => true,
        }
    }

    fn shatter<W: ?Sized>(&self, tick: &mut ProjectileTick<'_, W>) {
        tick.events.push(EntityEvent::PotionSplashed {
            pos: self.pos,
            colour: self.colour(),
            instant: super::brew::instant(self.own, self.potion),
            silent: self.identity.silent(),
        });
        // R14: `AbstractThrownPotion.onHit`: `affectEntitiesAround` for
        // every potion (only water does anything), then `onHitAsPotion`
        // only when it has effects: a lingering water, awkward, mundane or
        // thick potion leaves no cloud.
        let by = self.owner.map(super::trident::Owner::Player).or(self.thrower.map(super::trident::Owner::Mob));
        if super::brew::is_water(self.own, self.potion) {
            let cause = crate::simulation::damage::Cause::potion_magic(by, false);
            splash_water(tick, self.pos, self.owner, cause);
        }
        if super::brew::effects(self.own, Some(self.potion)).next().is_none() {
            return;
        }
        if self.lingering {
            tick.events.push(EntityEvent::LingeringCloud {
                pos: self.pos,
                potion: self.potion,
                own: self.own.and_then(|s| super::brew::own(&s)),
                owner: self.owner,
            });
        } else {
            let cause = crate::simulation::damage::Cause::potion_magic(by, false);
            splash_by(tick, (self.potion, self.own), self.owner, cause, self.pos, self.age);
            splash_dragons((self.potion, self.own), self.owner, self.pos, self.age, tick.boss, tick.events);
        }
    }
}

/// R14: the face of `cell` a move from `from` to `to` entered through
/// (the `BlockHitResult` direction): the axis whose boundary it crossed
/// last. A move that starts inside the cell reads as a hit from above.
fn entry_face(from: DVec3, to: DVec3, cell: glam::IVec3) -> glam::IVec3 {
    let d = to - from;
    let mut best: Option<(f64, usize)> = None;
    for a in 0..3 {
        if d[a] == 0.0 {
            continue;
        }
        let boundary = if d[a] > 0.0 { f64::from(cell[a]) } else { f64::from(cell[a] + 1) };
        let t = (boundary - from[a]) / d[a];
        if (0.0..=1.0).contains(&t) && best.is_none_or(|(bt, _)| t > bt) {
            best = Some((t, a));
        }
    }
    let Some((_, axis)) = best else { return glam::IVec3::Y };
    let mut face = glam::IVec3::ZERO;
    face[axis] = if d[axis] > 0.0 { -1 } else { 1 };
    face
}

/// R14: `AbstractThrownPotion.affectEntitiesAround` for a water bottle,
/// splash or lingering. Every living entity whose box meets the potion's
/// 0.25-wide box grown by 4 × 2 × 4, and whose position is within 4 blocks
/// of the potion's (`distanceToSqr < 16`): the water-sensitive (endermen,
/// blazes, striders and snow golems) take 1 of `indirectMagic(potion,
/// owner)`, and the burning are put out. Every axolotl in the box gets
/// 1800 ticks of air back (`rehydrate`).
fn splash_water<W: ?Sized>(
    tick: &mut ProjectileTick<'_, W>,
    pos: DVec3,
    owner: Option<PlayerId>,
    cause: crate::simulation::damage::Cause,
) {
    let (ctx, mobs, rng, events) = (tick.ctx, &mut *tick.mobs, &mut *tick.rng, &mut *tick.events);
    let lo = pos - DVec3::new(0.125 + REACH, REACH_Y, 0.125 + REACH);
    let hi = pos + DVec3::new(0.125 + REACH, 0.25 + REACH_Y, 0.125 + REACH);
    let meets = |min: DVec3, max: DVec3| max.cmpgt(lo).all() && min.cmplt(hi).all();
    for t in ctx.players.iter().filter(|t| t.alive) {
        let (min, max) = t.shape.aabb(t.pos);
        if meets(min, max) && t.pos.distance_squared(pos) < REACH * REACH {
            events.push(EntityEvent::PlayerDoused { player: t.id });
        }
    }
    for mob in mobs.iter_mut().filter(|m| m.alive()) {
        let (min, max) = mob.aabb();
        if !meets(min, max) {
            continue;
        }
        if mob.kind == MobKind::Axolotl
            && let Some(a) = mob.aquatic.as_mut()
        {
            a.rehydrate();
        }
        if mob.pos.distance_squared(pos) >= REACH * REACH {
            continue;
        }
        if mob.kind.hurt_by_water() || mob.kind == MobKind::SnowGolem {
            // R13b: `indirectMagic(potion, owner)`'s source entity.
            if let Some(owner) = owner {
                mob.player_hit_by(owner);
            }
            // `EnderMan.hurtServer`: a potion's hit goes through
            // `hurtWithCleanWater`, then it tries to teleport away.
            if mob.kind == MobKind::Enderman && mob.riding.is_none() {
                mob.teleport_pending = true;
            }
            let (kind, burning, at) = (mob.kind, mob.burning, mob.pos);
            mob.hit_cause = Some(cause);
            let killed = mob.damage_bypassing_wolf_armor(1.0, None, rng);
            mob.hit_cause = None;
            if owner.is_some() {
                events.push(EntityEvent::MobShot { kind, pos: at, killed, burning, player_kill: true, owner });
            }
        }
        if mob.alive() {
            mob.extinguish();
        }
    }
}

/// Java 26.3 measures between the potion's 0.25 × 0.25 collision box at
/// impact and the recipient's box inflated by ProjectileUtil.computeMargin.
/// The candidate query uses the uninflated recipient and a 4 × 2 × 4 expansion.
fn splash_intensity(pos: DVec3, age: f32, min: DVec3, max: DVec3) -> Option<f64> {
    let potion_min = pos - DVec3::new(0.125, 0.0, 0.125);
    let potion_max = pos + DVec3::new(0.125, 0.25, 0.125);
    let reach = DVec3::new(REACH, REACH_Y, REACH);
    if !(max.cmpgt(potion_min - reach).all() && min.cmplt(potion_max + reach).all()) {
        return None;
    }
    let margin = f64::from((((age * 20.0).round() - 2.0) / 20.0).clamp(0.0, 0.3));
    let separation = (min - margin - potion_max).max(potion_min - max - margin).max(DVec3::ZERO);
    let distance = separation.length();
    (distance < REACH).then_some(1.0 - distance / REACH)
}

/// v1.0 gap Track 4c: `ThrownSplashPotion.onHitAsPotion` on the dragons,
/// each a `LivingEntity` with its own 16 × 8 box. `EnderDragon.addEffect`
/// refuses every lasting effect, so only Harming and Healing reach it:
/// Harming through `hurtServer` (its body; only a player's potion takes
/// health), Healing through `heal`.
fn splash_dragons(
    (potion, own): Brew,
    owner: Option<PlayerId>,
    pos: DVec3,
    age: f32,
    boss: &super::dragon::Boxes,
    events: &mut Vec<EntityEvent>,
) {
    for Active { effect, amplifier, .. } in super::brew::effects(own, Some(potion)) {
        for &(hit, feet) in &boss.dragons {
            let (min, max) = super::dragon::WILD_SHAPE.aabb(feet);
            let Some(scale) = splash_intensity(pos, age, min, max) else { continue };
            match effect {
                Effect::InstantDamage => {
                    let blow = super::dragon::Blow::projectile(instant_amount(6.0, amplifier, scale), owner.is_some());
                    let blow = blow.of("indirect_magic");
                    events.push(EntityEvent::DragonStruck { hit, blow, by: owner });
                }
                Effect::InstantHealth => {
                    events.push(EntityEvent::DragonHealed { hit, amount: instant_amount(4.0, amplifier, scale) });
                }
                _ => {}
            }
        }
    }
}

/// Java's instant effect amount: `base << amplifier`, scaled and rounded.
fn instant_amount(base: f32, amplifier: u8, intensity: f64) -> f32 {
    (intensity * f64::from(base) * f64::from(1u32 << amplifier.min(20)) + 0.5).floor() as f32
}

/// Splashes `potion` at the impact position. Players get [`EntityEvent::PlayerEffect`] or
/// [`EntityEvent::PlayerMagic`]; mobs take instant damage and healing (undead
/// the other way round, witches shrug off most of the harm). Every other
/// effect is added to mobs with the attenuated duration, except Poison and
/// Regeneration on the undead. Weakness also lands on zombie villagers so a
/// golden apple can start a cure.
#[cfg(test)]
pub(super) fn splash<W: ?Sized>(
    tick: &mut ProjectileTick<'_, W>,
    potion: Potion,
    owner: Option<PlayerId>,
    pos: DVec3,
    age: f32,
) {
    let cause = crate::simulation::damage::Cause::potion_magic(owner.map(super::trident::Owner::Player), false);
    splash_by(tick, (potion, None), owner, cause, pos, age);
}

/// [`splash`], the harm to players dealt as `cause` (v1.0 gap Track 8g:
/// `indirectMagic(potion, owner)`).
pub(super) fn splash_by<W: ?Sized>(
    tick: &mut ProjectileTick<'_, W>,
    (potion, own): Brew,
    owner: Option<PlayerId>,
    cause: crate::simulation::damage::Cause,
    pos: DVec3,
    age: f32,
) {
    let (ctx, mobs, rng, events) = (tick.ctx, &mut *tick.mobs, &mut *tick.rng, &mut *tick.events);
    // `ThrownSplashPotion.onHitAsPotion`: `(int)(scale * duration *
    // durationScale + 0.5)`; an endless effect stays endless.
    let lasts = super::brew::scale(own, DURATION_SCALE);
    let shorter = |active: Active, scale: f64| match active.is_infinite() {
        true => active,
        false => Active { ticks: (scale * f64::from(active.ticks) * f64::from(lasts) + 0.5) as u32, ..active },
    };
    for active in super::brew::effects(own, Some(potion)) {
        let Active { effect, amplifier, .. } = active;
        for t in ctx.players.iter().filter(|t| t.alive) {
            let (min, max) = t.shape.aabb(t.pos);
            let Some(scale) = splash_intensity(pos, age, min, max) else { continue };
            match effect {
                Effect::InstantDamage => {
                    let amount = instant_amount(6.0, amplifier, scale);
                    events.push(EntityEvent::PlayerMagic { player: t.id, amount, cause });
                }
                Effect::InstantHealth => {
                    let amount = instant_amount(4.0, amplifier, scale);
                    events.push(EntityEvent::PlayerMagic { player: t.id, amount: -amount, cause });
                }
                _ => {
                    let active = shorter(active, scale);
                    if !active.ends_within(20) {
                        events.push(EntityEvent::potion_effect(t.id, active));
                    }
                }
            }
        }
        if !effect.is_instant() {
            // Java's `ThrownSplashPotion` adds every other effect to each
            // living recipient; the undead ignore Poison and Regeneration.
            for mob in mobs.iter_mut() {
                if !mob.alive() || !mob.kind.accepts_potion_effect(effect) {
                    continue;
                }
                let (min, max) = mob.aabb();
                let Some(scale) = splash_intensity(pos, age, min, max) else {
                    continue;
                };
                let active = shorter(active, scale);
                if !active.ends_within(20) {
                    mob.effects.add_instance(active);
                }
            }
        }
        if effect == Effect::Weakness {
            for mob in mobs.iter_mut() {
                if !mob.alive() || mob.kind != MobKind::ZombieVillager {
                    continue;
                }
                let (min, max) = mob.aabb();
                let Some(scale) = splash_intensity(pos, age, min, max) else { continue };
                let active = shorter(active, scale);
                if !active.ends_within(20) {
                    mob.weakness_left = mob.weakness_left.max(active.ticks as f32 / 20.0);
                }
            }
        }
        if !effect.is_instant() {
            continue;
        }
        for mob in mobs.iter_mut() {
            if !mob.alive() {
                continue;
            }
            let (min, max) = mob.aabb();
            let Some(scale) = splash_intensity(pos, age, min, max) else { continue };
            let undead = mob.kind.inverted_healing();
            // Healing hurts the undead and harming heals them.
            let harms = (effect == Effect::InstantDamage) != undead;
            let base = if effect == Effect::InstantDamage { 6.0 } else { 4.0 };
            let amount = instant_amount(base, amplifier, scale);
            if harms {
                if owner.is_some() && mob.allay.as_ref().is_some_and(|s| s.player == owner) {
                    continue;
                }
                // R14: `EnderMan.hurtServer`: a thrown potion's harm goes
                // through `hurtWithCleanWater`, which refuses all but water,
                // and it tries to teleport away (unless riding).
                if mob.kind == MobKind::Enderman {
                    mob.teleport_pending |= mob.riding.is_none();
                    continue;
                }
                let amount = if mob.kind == MobKind::Witch { amount * 0.15 } else { amount };
                // R13b: `indirectMagic(potion, owner)`'s source entity.
                if let Some(owner) = owner {
                    mob.player_hit_by(owner);
                }
                let (kind, burning, at) = (mob.kind, mob.burning, mob.pos);
                mob.expect_hit("indirect_magic", owner.map(super::trident::Owner::Player));
                let killed = mob.damage_bypassing_wolf_armor(amount, None, rng);
                if owner.is_some() {
                    events.push(EntityEvent::MobShot { kind, pos: at, killed, burning, player_kill: true, owner });
                }
            } else {
                mob.health = (mob.health + amount).min(mob.max_health());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::entity::{Rng, Target, projectile_tick::ProjectileTick};
    use crate::physics::test_util::Grid;

    /// v1.0 final F8: a witch's potion saved mid-flight keeps its thrower
    /// (`Projectile`'s `Owner`); a player's writes no `thrower`.
    #[test]
    fn a_witchs_potion_keeps_its_thrower_through_a_save() {
        let (eye, dir) = (DVec3::new(0.5, 70.0, 0.5), DVec3::X);
        let mut potion = ThrownPotion::thrown(crate::potion::Potion::AWKWARD, PlayerId::HOST, eye, dir, DVec3::ZERO);
        assert!(potion.save().get("thrower").is_none(), "only when there is one");
        potion.owner = None;
        potion.thrower = Some(12);
        let saved = potion.save();
        assert_eq!(saved["thrower"], 12);
        assert_eq!(ThrownPotion::load(&saved).unwrap().thrower, Some(12));
    }

    fn ctx(players: Vec<Target>) -> Ctx {
        Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            players,
            daylight: 1.0,
            spawning: false,
            raining: false,
            dimension: crate::world::terrain::Dimension::Overworld,
        }
    }

    #[test]
    fn thrown_potions_arc_and_shatter_on_the_ground() {
        let world = Grid::flat(10);
        let mut p = ThrownPotion::thrown(
            Potion::from_id("harming").unwrap(),
            PlayerId::HOST,
            DVec3::new(0.5, 11.62, 0.5),
            DVec3::X,
            DVec3::ZERO,
        );
        let mut events = Vec::new();
        let c = ctx(vec![]);
        let mut n = 0;
        while p.update(&mut ProjectileTick::at(&world, &c, &mut [], &Default::default(), &mut Rng::new(1), &mut events))
        {
            n += 1;
            assert!(n < 200);
        }
        // v1.0 gap Track 8d: `onProjectileHit` (the block hit) comes first.
        assert!(matches!(events[0], EntityEvent::ProjectileBlockHit { burning: false, .. }));
        assert!(matches!(events[1], EntityEvent::PotionSplashed { pos, .. } if (4.0..14.0).contains(&pos.x)));
    }

    #[test]
    fn splash_scales_with_distance_for_every_player() {
        let harming = Potion::from_id("harming").unwrap();
        let c = ctx(vec![
            Target::new(PlayerId::HOST, DVec3::new(0.0, 10.0, 0.0), true),
            Target::new(PlayerId(2), DVec3::new(2.0, 10.0, 0.0), true),
            Target::new(PlayerId(3), DVec3::new(9.0, 10.0, 0.0), true),
        ]);
        let world = Grid::flat(0);
        let mut events = Vec::new();
        splash(
            &mut ProjectileTick::at(&world, &c, &mut [], &Default::default(), &mut Rng::new(1), &mut events),
            harming,
            None,
            DVec3::new(0.0, 10.0, 0.0),
            0.0,
        );
        let amount = |id| {
            events.iter().find_map(|e| match *e {
                EntityEvent::PlayerMagic { player, amount, .. } if player == PlayerId(id) => Some(amount),
                _ => None,
            })
        };
        assert_eq!(amount(0), Some(6.0), "standing in it hits for full strength");
        assert!(amount(2).is_some_and(|a| a < 6.0 && a > 0.0), "{:?}", amount(2));
        assert_eq!(amount(3), None, "out of reach");
    }

    #[test]
    fn turtle_master_splash_applies_both_effects_with_reference_box_distance() {
        let potion = Potion::from_id("turtle_master").unwrap();
        let origin = DVec3::new(0., 10., 0.);
        let c = ctx(vec![
            Target::new(PlayerId::HOST, origin, true),
            Target::new(PlayerId(2), origin + DVec3::X * 2., true),
            Target::new(PlayerId(3), origin + DVec3::Y * 2.3, true),
        ]);
        let mut mobs = [Mob::new(MobKind::Horse, origin, 0.)];
        let mut events = Vec::new();
        let world = Grid::flat(0);
        splash(
            &mut ProjectileTick::at(&world, &c, &mut mobs, &Default::default(), &mut Rng::new(1), &mut events),
            potion,
            None,
            origin,
            0.,
        );
        for (effect, amplifier) in [(Effect::Slowness, 3), (Effect::Resistance, 2)] {
            assert_eq!(mobs[0].effects.get(effect).map(|e| (e.amplifier, e.ticks)), Some((amplifier, 400)));
            assert!(events.iter().any(|e| matches!(e, EntityEvent::PlayerEffect { player: PlayerId::HOST, effect: actual, amplifier: amp, ticks: 400 } if *actual == effect && *amp == amplifier)));
            // Player half-width .3 + potion half-width .125, so separation is 1.575.
            assert!(events.iter().any(|e| matches!(e, EntityEvent::PlayerEffect { player: PlayerId(2), effect: actual, amplifier: amp, ticks: 243 } if *actual == effect && *amp == amplifier)));
        }
        assert!(!events.iter().any(|e| matches!(e, EntityEvent::PlayerEffect { player: PlayerId(3), .. })));
        // After eight flight ticks, the recipient's box has the maximum .3 margin.
        let (min, max) = c.players[1].shape.aabb(c.players[1].pos);
        assert!((splash_intensity(origin, 0.4, min, max).unwrap() - 0.68125).abs() < 1e-6);
    }

    #[test]
    fn splash_effects_keep_reference_duration_and_mobs_take_instant_damage() {
        let poison = Potion::from_id("poison").unwrap();
        let c = ctx(vec![Target::new(PlayerId(4), DVec3::new(0.0, 10.0, 0.0), true)]);
        let world = Grid::flat(0);
        let mut events = Vec::new();
        splash(
            &mut ProjectileTick::at(&world, &c, &mut [], &Default::default(), &mut Rng::new(1), &mut events),
            poison,
            None,
            DVec3::new(0.0, 10.0, 0.0),
            0.0,
        );
        let EntityEvent::PlayerEffect { effect: Effect::Poison, ticks, .. } = events[0] else { panic!("{events:?}") };
        assert_eq!(ticks, 900, "Java 26.3 default splash duration scale is one");

        let mut mobs = [
            Mob::new(MobKind::Zombie, DVec3::new(1.0, 10.0, 0.0), 0.0),
            Mob::new(MobKind::Witch, DVec3::new(1.0, 10.0, 1.0), 0.0),
        ];
        let harming = Potion::from_id("harming").unwrap();
        let mut events = Vec::new();
        splash(
            &mut ProjectileTick::at(&world, &c, &mut mobs, &Default::default(), &mut Rng::new(1), &mut events),
            harming,
            Some(PlayerId::HOST),
            DVec3::new(0.0, 10.0, 0.0),
            0.0,
        );
        // The undead are healed by harming; their health was already full.
        assert_eq!(mobs[0].health, MobKind::Zombie.max_health());
        assert!(mobs[1].health > MobKind::Witch.max_health() - 2.0, "witches resist magic: {}", mobs[1].health);
        let healing = Potion::from_id("healing").unwrap();
        splash(
            &mut ProjectileTick::at(&world, &c, &mut mobs, &Default::default(), &mut Rng::new(1), &mut events),
            healing,
            Some(PlayerId::HOST),
            DVec3::new(0.0, 10.0, 0.0),
            0.0,
        );
        assert!(mobs[0].health < MobKind::Zombie.max_health(), "healing hurts the undead");
    }

    #[test]
    fn panda_splash_healing_respects_the_expressed_weak_gene_health() {
        use crate::entity::panda::Gene;
        let mut mobs = [Mob::new(MobKind::Panda, DVec3::new(0.5, 10.0, 0.0), 0.0)];
        let s = mobs[0].panda.as_mut().unwrap();
        s.main = Gene::Weak;
        s.hidden = Gene::Weak;
        mobs[0].health = 9.0;
        let world = Grid::flat(0);
        splash(
            &mut ProjectileTick::at(
                &world,
                &ctx(vec![]),
                &mut mobs,
                &Default::default(),
                &mut Rng::new(3),
                &mut Vec::new(),
            ),
            Potion::from_id("healing").unwrap(),
            None,
            DVec3::new(0.5, 10.0, 0.0),
            0.0,
        );
        assert_eq!(mobs[0].health, 10.0);
    }
    #[test]
    fn mobs_take_every_splash_effect_except_undead_poison_and_regeneration() {
        let c = ctx(vec![]);
        let mut mobs = [
            Mob::new(MobKind::Cow, DVec3::new(0.5, 10.0, 0.0), 0.0),
            Mob::new(MobKind::Zombie, DVec3::new(-0.5, 10.0, 0.0), 0.0),
        ];
        let world = Grid::flat(0);
        for id in ["swiftness", "poison", "regeneration", "strength", "fire_resistance"] {
            let potion = Potion::from_id(id).unwrap();
            splash(
                &mut ProjectileTick::at(&world, &c, &mut mobs, &Default::default(), &mut Rng::new(1), &mut Vec::new()),
                potion,
                None,
                DVec3::new(0.0, 10.0, 0.0),
                0.0,
            );
        }
        let has = |m: &Mob, e| m.effects.has(e);
        for e in [Effect::Speed, Effect::Poison, Effect::Regeneration, Effect::Strength, Effect::FireResistance] {
            assert!(has(&mobs[0], e), "{e:?}");
        }
        assert!(has(&mobs[1], Effect::Speed) && has(&mobs[1], Effect::Strength));
        assert!(!has(&mobs[1], Effect::Poison) && !has(&mobs[1], Effect::Regeneration));
    }

    /// R14 (PRO-02): `AbstractThrownPotion.onHitBlock`: a water bottle
    /// that lands on the floor names the cell it hit and the top face, for
    /// the world's `douseFire`; other potions don't.
    #[test]
    fn a_water_bottle_landing_douses_in_front_of_the_face_it_hit() {
        let world = Grid::flat(10);
        let throw = |potion| {
            let mut p =
                ThrownPotion::new(potion, Some(PlayerId::HOST), DVec3::new(3.3, 12.0, 0.5), DVec3::new(1.0, -6.0, 0.0));
            let mut events = Vec::new();
            let c = ctx(vec![]);
            while p.update(&mut ProjectileTick::at(
                &world,
                &c,
                &mut [],
                &Default::default(),
                &mut Rng::new(1),
                &mut events,
            )) {}
            events
        };
        let events = throw(Potion::WATER);
        let water = events.iter().find_map(|e| match *e {
            EntityEvent::SplashWater { cell, face, .. } => Some((cell, face)),
            _ => None,
        });
        let (cell, face) = water.expect("a water bottle douses");
        assert_eq!((cell.y, face), (9, glam::IVec3::Y), "the floor's top face");
        assert!(!throw(Potion::AWKWARD).iter().any(|e| matches!(e, EntityEvent::SplashWater { .. })));
        // A move into a wall's side reads its side face.
        let wall = glam::IVec3::new(5, 10, 0);
        assert_eq!(entry_face(DVec3::new(4.9, 10.5, 0.5), DVec3::new(5.1, 10.4, 0.5), wall), glam::IVec3::NEG_X);
        assert_eq!(entry_face(DVec3::new(5.5, 11.1, 0.5), DVec3::new(5.6, 10.9, 0.5), wall), glam::IVec3::Y);
    }

    /// R14 (PRO-02): `affectEntitiesAround` for water: water-sensitive mobs
    /// (endermen, blazes, striders, snow golems) take 1 within 4 blocks,
    /// burning mobs and players are put out, axolotls in the box get air
    /// back; nothing else is harmed and no other potion does it.
    #[test]
    fn a_water_splash_hurts_the_water_sensitive_and_puts_out_fires() {
        let at = DVec3::new(0.0, 10.0, 0.0);
        let c = ctx(vec![
            Target::new(PlayerId::HOST, at + DVec3::X, true),
            Target::new(PlayerId(2), at + DVec3::X * 6.0, true),
        ]);
        let mut mobs = vec![
            Mob::new(MobKind::Enderman, at + DVec3::new(2.0, 0.0, 0.0), 0.0),
            Mob::new(MobKind::Blaze, at + DVec3::new(0.0, 0.0, 2.0), 0.0),
            Mob::new(MobKind::Strider, at + DVec3::new(-2.0, 0.0, 0.0), 0.0),
            Mob::new(MobKind::SnowGolem, at + DVec3::new(0.0, 0.0, -2.0), 0.0),
            Mob::new(MobKind::Zombie, at + DVec3::new(1.0, 0.0, 1.0), 0.0),
            Mob::new(MobKind::Enderman, at + DVec3::new(4.2, 0.0, 0.0), 0.0),
            Mob::new(MobKind::Axolotl, at + DVec3::new(4.2, 0.0, 0.0), 0.0),
        ];
        mobs[4].ignite(8.0);
        mobs[6].aquatic.as_mut().unwrap().set_dry(250.0);
        let potion = ThrownPotion::new(Potion::WATER, Some(PlayerId::HOST), at, DVec3::ZERO);
        let world = Grid::flat(0);
        let mut events = Vec::new();
        potion.shatter(&mut ProjectileTick::at(
            &world,
            &c,
            &mut mobs,
            &Default::default(),
            &mut Rng::new(1),
            &mut events,
        ));
        for m in &mobs[..4] {
            assert_eq!(m.health, m.kind.max_health() - 1.0, "{:?} takes 1", m.kind);
        }
        assert!(mobs[0].teleport_pending, "the enderman tries to teleport away");
        assert_eq!(mobs[4].health, MobKind::Zombie.max_health(), "a zombie isn't hurt");
        assert!(!mobs[4].burning, "but its fire is out");
        assert_eq!(mobs[5].health, MobKind::Enderman.max_health(), "4.2 blocks away is out of reach");
        assert_eq!(mobs[6].aquatic.as_ref().unwrap().dry(), 160.0, "the axolotl in the box gets 1800 ticks of air");
        assert!(events.contains(&EntityEvent::PlayerDoused { player: PlayerId::HOST }));
        assert!(!events.contains(&EntityEvent::PlayerDoused { player: PlayerId(2) }));
        assert!(
            !events.iter().any(|e| matches!(e, EntityEvent::LingeringCloud { .. })),
            "water has no effects to splash"
        );

        // Awkward potions do nothing of this.
        let mut mobs = vec![Mob::new(MobKind::Blaze, at + DVec3::X, 0.0)];
        let mut events = Vec::new();
        let world = Grid::flat(0);
        ThrownPotion::new(Potion::AWKWARD, None, at, DVec3::ZERO).shatter(&mut ProjectileTick::at(
            &world,
            &c,
            &mut mobs,
            &Default::default(),
            &mut Rng::new(1),
            &mut events,
        ));
        assert_eq!(mobs[0].health, MobKind::Blaze.max_health());
        assert!(!events.iter().any(|e| matches!(e, EntityEvent::PlayerDoused { .. })));
    }

    /// R14 (PRO-02): `ThrownLingeringPotion.onHitAsPotion` runs only for a
    /// potion with effects: lingering water and the effectless bases leave
    /// no cloud.
    #[test]
    fn only_lingering_potions_with_effects_leave_a_cloud() {
        let at = DVec3::new(0.0, 10.0, 0.0);
        let c = ctx(vec![]);
        for (potion, cloud) in [
            (Potion::WATER, false),
            (Potion::AWKWARD, false),
            (Potion::from_id("mundane").unwrap(), false),
            (Potion::from_id("thick").unwrap(), false),
            (Potion::from_id("regeneration").unwrap(), true),
        ] {
            let mut p = ThrownPotion::new(potion, None, at, DVec3::ZERO);
            p.lingering = true;
            let mut events = Vec::new();
            p.shatter(&mut ProjectileTick::at(
                &Grid::flat(0),
                &c,
                &mut [],
                &Default::default(),
                &mut Rng::new(1),
                &mut events,
            ));
            assert_eq!(events.iter().any(|e| matches!(e, EntityEvent::LingeringCloud { .. })), cloud, "{potion:?}");
            assert!(events.iter().any(|e| matches!(e, EntityEvent::PotionSplashed { .. })), "it still breaks");
        }
    }

    /// R14 (PRO-02): `EnderMan.hurtServer`: a thrown harming potion's hit
    /// goes through `hurtWithCleanWater`, which refuses it, and the
    /// enderman tries to teleport away; healing still heals it.
    #[test]
    fn endermen_shrug_off_thrown_harming_and_teleport() {
        let at = DVec3::new(0.0, 10.0, 0.0);
        let c = ctx(vec![]);
        let mut mobs =
            [Mob::new(MobKind::Enderman, at + DVec3::X, 0.0), Mob::new(MobKind::Creeper, at - DVec3::X, 0.0)];
        let harming = Potion::from_id("harming").unwrap();
        splash(
            &mut ProjectileTick::at(
                &Grid::flat(0),
                &c,
                &mut mobs,
                &Default::default(),
                &mut Rng::new(1),
                &mut Vec::new(),
            ),
            harming,
            Some(PlayerId::HOST),
            at,
            0.0,
        );
        assert_eq!(mobs[0].health, MobKind::Enderman.max_health());
        assert!(mobs[0].teleport_pending);
        assert!(mobs[1].health < MobKind::Creeper.max_health(), "others take it");
    }
}
