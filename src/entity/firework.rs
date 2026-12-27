//! Java `FireworkRocketEntity` (v0.16 Track B): rockets launched from
//! a block, fired from crossbows and dispensers (`shotAtAngle`), and held by
//! a gliding player for a boost.
//!
//! A free rocket speeds up 1.15 times horizontally and 0.04 upward each
//! tick unless it was shot at an angle (then it flies straight, without
//! gravity); it lives `10 * (1 + flight) + rand(6) + rand(7)` ticks, then
//! bursts. A deflecting entity reverses the rocket. Other entity hits
//! burst it at once. Block hits burst it only when it carries stars.
//! A burst with stars hurts the holder by
//! `5 + 2 * stars` and every other living thing within five blocks it can
//! see by that times `sqrt((5 - distance) / 5)` (`fireworks`, an explosion
//! type). A saved rocket keeps its owner and remaining flight.

use glam::{DVec3, IVec3, Vec3};

use super::projectile::{OwnerGroup, ProjectileVehicles, clip_blocks};
use super::{Entities, EntityEvent, MobSound, PlayerId, Rng, trident::Owner};
use crate::content::fireworks::{self as fw, Cue};
use crate::inventory::Stack;
use crate::inventory::components::{Payload, StackPayload};
use crate::physics::{BlockSource, Shape};
use crate::world::{BlockHit, vibration::GameEvent};

/// `EntityTypes.FIREWORK_ROCKET`'s 0.25-block box.
pub const SHAPE: Shape = Shape::new(0.125, 0.25);
/// `FireworkRocketEntity`'s horizontal speed-up and upward push a tick.
pub const HORIZONTAL_ACCELERATION: f64 = 1.15;
pub const VERTICAL_ACCELERATION: f64 = 0.04;
/// `random.triangle(0.0, 0.002297)` of the launch drift.
pub const LAUNCH_DRIFT: f64 = 0.002297;
pub const LAUNCH_SPEED: f64 = 0.05;
/// The burst's reach and base damage (`dealExplosionDamage`).
pub const DAMAGE_RADIUS: f64 = 5.0;
pub const BASE_DAMAGE: f32 = 5.0;
pub const DAMAGE_PER_STAR: f32 = 2.0;
/// `CrossbowItem.FIREWORK_POWER` and the dispenser's `power(0.5)`.
pub const CROSSBOW_POWER: f64 = 1.6;
pub const DISPENSER_POWER: f64 = 0.5;
/// `FireworkRocketItem.ROCKET_PLACEMENT_OFFSET`.
pub const PLACEMENT_OFFSET: f64 = 0.15;

/// `FireworkParticles.Starter`'s lifetime: two ticks a star, less one, and
/// fifteen more when any star twinkles (its twinkle sounds after).
pub fn starter_lifetime(explosions: &[fw::Explosion]) -> u32 {
    let base = (explosions.len() as u32 * 2).saturating_sub(1);
    if explosions.iter().any(|e| e.twinkle) { base + 15 } else { base }
}

/// The flight time of a rocket of `flight` duration with the two rolls
/// (`nextInt(6)`, `nextInt(7)`).
pub fn lifetime(flight: u8, roll6: u32, roll7: u32) -> u32 {
    10 * (1 + u32::from(flight)) + roll6.min(5) + roll7.min(6)
}

/// The damage a burst of `stars` stars deals at `distance` (`None` out of
/// reach; the holder takes it at distance zero).
pub fn burst_damage(stars: usize, distance: f64) -> Option<f32> {
    if stars == 0 || distance > DAMAGE_RADIUS {
        return None;
    }
    let full = BASE_DAMAGE + stars as f32 * DAMAGE_PER_STAR;
    Some(full * ((DAMAGE_RADIUS - distance) / DAMAGE_RADIUS).sqrt() as f32)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rocket {
    pub pos: DVec3,
    /// Position at the start of the last tick, for rendering.
    pub previous_pos: DVec3,
    /// Blocks per tick.
    pub vel: DVec3,
    pub life: u32,
    pub lifetime: u32,
    /// Entity.tickCount for ProjectileUtil.computeMargin. Unlike the fuse,
    /// the counter restarts when loaded and only the first eight ticks matter.
    ticks: u8,
    /// `Projectile.lastDeflectedBy`, independent of the shooter and never saved.
    deflector: Option<Contact>,
    /// The rocket's `fireworks` (`None`: the item default).
    pub fireworks: Option<StackPayload>,
    pub owner: Option<PlayerId>,
    /// The gliding player holding it (`attachedToEntity`).
    pub attached: Option<PlayerId>,
    pub shot_at_angle: bool,
    horizontal_collision: bool,
    /// The mob that launched it (a celebrating villager).
    pub shooter: Option<u32>,
    /// Projectile.LeftOwner, independent of the rocket's fuse.
    pub(crate) left_owner: bool,
    /// v1.0 gap Track 8d: `remainingFireTicks` (it applies block effects,
    /// `FireworkRocketEntity.tick`). Saved (v1.0 gap Track 8e), as Java's `Fire`.
    pub(crate) fire: u16,
    /// v1.0 second gap round R8b: ticks until it can use a portal again
    /// (`Entity.portalCooldown`), saved as Java's `PortalCooldown`.
    pub portal_cooldown: u16,
    pub identity: super::objects::Identity,
    /// v1.14 Track 19: the stack launched, where it is more than a rocket
    /// with these `fireworks` ([`super::brew::kept`]).
    pub(crate) own: Option<Stack>,
}

impl Rocket {
    /// v1.14 Track 19: the stack it is drawn as (`getItem`).
    pub(crate) fn shown(&self) -> Stack {
        self.own.unwrap_or_else(|| Self::plain(self.fireworks))
    }

    fn plain(fireworks: Option<StackPayload>) -> Stack {
        Stack { payload: fireworks, ..Stack::new(fw::FIREWORK_ROCKET, 1) }
    }

    /// v1.0 gap Track 8e: the level file's copy (`FireworkRocketEntity`'s
    /// `Life`, `LifeTime`, `FireworksItem` and `ShotAtAngle`, with `Fire`).
    /// A rocket a glider holds is saved loose: Java doesn't save
    /// `attachedToEntity` either.
    pub(super) fn save(&self) -> Option<serde_json::Value> {
        use super::saved_projectiles::{owner_json, v3};
        let mut data = serde_json::json!({
            "item": crate::inventory::stack_to_string(Some(self.shown())),
            "pos": v3(self.pos),
            "motion": v3(self.vel),
            "life": self.life,
            "lifetime": self.lifetime,
            "owner": owner_json(super::projectile::owner_of(self.owner, self.shooter)),
            "shot_at_angle": self.shot_at_angle,
            "fire": self.fire,
            "identity": self.identity.save(),
            "portal_cooldown": self.portal_cooldown,
        });
        if self.left_owner {
            data["left_owner"] = true.into();
        }
        Some(data)
    }

    pub(super) fn load(v: &serde_json::Value) -> Option<Self> {
        use super::saved_projectiles as s;
        let stack = crate::inventory::stack_from_str(v["item"].as_str()?).flatten()?;
        let pos = s::read_v3(&v["pos"])?;
        let owner = s::read_owner(&v["owner"]);
        let small = |key: &str| v[key].as_u64().and_then(|n| u32::try_from(n).ok());
        let fireworks = stack.payload.filter(|p| matches!(p.get(), Payload::Fireworks(_)));
        Some(Self {
            pos,
            previous_pos: pos,
            vel: s::read_v3(&v["motion"]).unwrap_or(DVec3::ZERO),
            life: small("life").unwrap_or(0),
            lifetime: small("lifetime").unwrap_or(0),
            ticks: 0,
            deflector: None,
            fireworks,
            owner: s::player_of(owner),
            attached: None,
            shot_at_angle: v["shot_at_angle"].as_bool().unwrap_or(false),
            horizontal_collision: false,
            shooter: s::mob_of(owner),
            left_owner: v["left_owner"].as_bool().unwrap_or(false),
            fire: s::read_fire(v),
            identity: super::objects::Identity::load(&v["identity"]),
            portal_cooldown: super::portal_travel::saved_cooldown(&v["portal_cooldown"]),
            own: super::brew::kept(&stack, Self::plain(fireworks)),
        })
    }

    /// v1.0 gap Track 8d: on fire (`isOnFire`).
    pub fn burning(&self) -> bool {
        self.fire > 0
    }

    /// `new FireworkRocketEntity(level, x, y, z, stack)`.
    pub fn new(pos: DVec3, stack: &Stack, owner: Option<PlayerId>, rng: &mut Rng) -> Self {
        let fireworks = stack.payload.filter(|p| matches!(p.get(), Payload::Fireworks(_)));
        let flight = fw::fireworks(stack).flight;
        let vel = DVec3::new(rng.triangle(0.0, LAUNCH_DRIFT), LAUNCH_SPEED, rng.triangle(0.0, LAUNCH_DRIFT));
        let lifetime = lifetime(flight, rng.next_int(6), rng.next_int(7));
        Self {
            pos,
            previous_pos: pos,
            vel,
            life: 0,
            lifetime,
            ticks: 0,
            deflector: None,
            fireworks,
            owner,
            attached: None,
            shot_at_angle: false,
            horizontal_collision: false,
            shooter: None,
            left_owner: false,
            fire: 0,
            identity: Default::default(),
            portal_cooldown: 0,
            own: super::brew::kept(stack, Self::plain(fireworks)),
        }
    }

    /// A rocket held by a gliding player (`FireworkRocketItem.use`).
    pub fn attached(player: PlayerId, feet: DVec3, stack: &Stack, rng: &mut Rng) -> Self {
        Self { attached: Some(player), ..Self::new(feet, stack, Some(player), rng) }
    }

    /// A rocket shot at an angle (crossbows and dispensers):
    /// `Projectile.shoot` along `dir` at `power` blocks a tick with
    /// `uncertainty`.
    pub fn shot(
        pos: DVec3,
        stack: &Stack,
        owner: Option<PlayerId>,
        dir: DVec3,
        power: f64,
        uncertainty: f64,
        rng: &mut Rng,
    ) -> Self {
        let mut r = Self::new(pos, stack, owner, rng);
        r.shot_at_angle = true;
        let d = crate::knockback::java_normalize(dir);
        let noise = 0.0172275 * uncertainty;
        r.vel = DVec3::new(rng.triangle(d.x, noise), rng.triangle(d.y, noise), rng.triangle(d.z, noise)) * power;
        r
    }

    /// A LAN client's copy: drawn only, never simulated.
    pub(super) fn replica(pos: DVec3, previous_pos: DVec3) -> Self {
        Self {
            pos,
            previous_pos,
            vel: DVec3::ZERO,
            life: 1,
            lifetime: u32::MAX,
            ticks: 0,
            deflector: None,
            fireworks: None,
            owner: None,
            attached: None,
            shot_at_angle: true,
            horizontal_collision: false,
            shooter: None,
            left_owner: false,
            fire: 0,
            identity: Default::default(),
            portal_cooldown: 0,
            own: None,
        }
    }

    /// The stars it bursts into.
    pub fn explosions(&self) -> &'static [fw::Explosion] {
        match self.fireworks.map(StackPayload::get) {
            Some(Payload::Fireworks(f)) => &f.explosions,
            _ => &[],
        }
    }

    /// The direction the model points (`updateRotation`).
    pub fn heading(&self) -> Vec3 {
        self.vel.as_vec3().normalize_or(Vec3::Y)
    }

    /// Java 26.4.1 ProjectileUtil.getHitResultOnMoveVector. The ray starts
    /// at the rocket's feet. AABB.clip needs an entry strictly between there
    /// and the first block, even for a box that encloses the launch point.
    fn first_hit<W: super::MobWorld + ?Sized>(
        &self,
        world: &W,
        movement: DVec3,
        mobs: &[super::Mob],
        players: &[super::Target],
        group: &OwnerGroup<'_>,
        boss: &super::dragon::Boxes,
    ) -> Option<Hit> {
        let from = self.pos;
        let end = from + movement;
        if from == end {
            return None;
        }
        let movement = end - from;
        let mut block = clip_blocks(world, from, movement, from.y, clip_box).map(|(t, cell, normal)| BlockHit {
            cell,
            normal,
            point: from + movement * t,
        });
        let mut to = block.map_or(end, |hit| hit.point);
        // CollisionGetter.clipIncludingBorder clamps the end before testing entities.
        if let Some(level) = world.loot_world()
            && level.border.within(from.x, from.z, 0.0)
            && !level.border.within(to.x, to.z, 0.0)
        {
            let normal = -crate::physics::inside_hit_face(to - from);
            to = level.border.clamp(to);
            block = Some(BlockHit { cell: to.floor().as_ivec3(), normal, point: to });
        }
        let delta = to - from;
        let margin = f32::from(self.ticks.saturating_sub(2).min(6)) / 20.0;
        let grow = DVec3::splat(f64::from(margin));
        let mut nearest = 1.0;
        let mut hit = block.map(Hit::Block);
        let mut consider = |(min, max): (DVec3, DVec3), on| {
            if let Some((t, _)) = clip_box(from, delta, min - grow, max + grow)
                && t < nearest
            {
                nearest = t;
                hit = Some(Hit::Entity { pos: from + delta * t, on });
            }
        };
        for m in mobs.iter().filter(|m| m.alive() && !group.contains(Owner::Mob(m.uid))) {
            consider(m.aabb(), Contact::Actor(Owner::Mob(m.uid)));
        }
        for p in players.iter().filter(|p| p.alive && !p.spectator && !group.contains(Owner::Player(p.id))) {
            consider(p.aabb(), Contact::Actor(Owner::Player(p.id)));
        }
        for (id, min, max) in group.hittable_carts() {
            consider((min, max), Contact::Cart(id));
        }
        for &(part, min, max) in &boss.list {
            consider((min, max), Contact::End(part));
        }
        hit
    }

    /// Java 26.4.1 `Projectile.hitTargetOrDeflectSelf`. Even a repeat
    /// contact consumes the hit. Only a different deflector turns it again.
    fn deflect(&mut self, on: Contact, entities: &Entities, events: &mut Vec<EntityEvent>) -> bool {
        use crate::datapack::game_tags::{EntityTag, entity_id};
        let tagged = |id: &str| entity_id(EntityTag::DeflectsProjectiles, id) == Some(true);
        let mut mob = None;
        let deflects = match on {
            Contact::Actor(Owner::Mob(uid)) => {
                mob = entities.mobs.iter().find(|m| m.uid == uid);
                mob.is_some_and(|m| super::breeze::deflects(m.kind, false))
            }
            Contact::Actor(Owner::Player(_)) => tagged("player"),
            Contact::Cart(id) => entities
                .minecarts
                .iter()
                .position(|c| c.id == id)
                .is_some_and(|i| tagged(&entities.target_type(super::targets::Key::Cart(i)))),
            Contact::End(part) => tagged(if part.is_dragon() { "ender_dragon" } else { "end_crystal" }),
        };
        if deflects && self.deflector != Some(on) {
            self.deflector = Some(on);
            self.vel *= -0.5;
            if let Some(m) = mob {
                super::breeze::deflect_sound(m.kind, m.pos, events);
            }
        }
        deflects
    }
}

/// `Entity.getHandHoldingItemAngle` checks the current stacks on every
/// gliding tick, including after the last rocket has been consumed.
fn hand_offset(holder: &super::Target) -> DVec3 {
    let rocket = Some(fw::FIREWORK_ROCKET);
    let offhand_only = holder.offhand_item == rocket && holder.held_item != rocket;
    let left = holder.left_handed ^ offhand_only;
    let yaw = crate::knockback::java_yaw_degrees(holder.yaw) + if left { -80.0 } else { 80.0 };
    // In 26.4.1 Mth rounds to the nearest table entry and zeroes both
    // crossings. The shared elytra look helper still truncates as in 26.3.
    const SCALE: f64 = 65536.0 / std::f64::consts::TAU;
    let index = (f64::from(-yaw.to_radians()) * SCALE).round() as i64 & 65535;
    let sin = |i: i64| match i & 65535 {
        0 | 32768 => 0.,
        sample => f64::from((sample as f64 / SCALE).sin() as f32),
    };
    DVec3::new(sin(index), 0., sin(index + 16384)) * 0.5
}

/// Java 26.4.1 AABB.clip. Test entry faces only, excluding both endpoints.
/// The tolerance is transverse to the ray's entry axis. Inflating the whole
/// box instead would move the face and turn a tie with a block into a hit.
fn clip_box(from: DVec3, delta: DVec3, min: DVec3, max: DVec3) -> Option<(f64, IVec3)> {
    use crate::physics::JAVA_EPSILON;
    let mut nearest = 1.0;
    let mut normal = IVec3::ZERO;
    for axis in 0..3 {
        let d = delta[axis];
        if d.abs() <= JAVA_EPSILON {
            continue;
        }
        let face = if d > 0.0 { min[axis] } else { max[axis] };
        let t = (face - from[axis]) / d;
        let within = |i: usize| {
            let p = from[i] + t * delta[i];
            min[i] - JAVA_EPSILON < p && p < max[i] + JAVA_EPSILON
        };
        if t > 0.0 && t < nearest && within((axis + 1) % 3) && within((axis + 2) % 3) {
            nearest = t;
            normal = IVec3::ZERO;
            normal[axis] = if d > 0.0 { -1 } else { 1 };
        }
    }
    (nearest < 1.0).then_some((nearest, normal))
}

/// Deflection distinguishes individual entities, including dragon parts
/// and vehicles that have no corresponding player or mob ID for mods.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Contact {
    Actor(Owner),
    Cart(u32),
    End(super::dragon::Hit),
}

impl Contact {
    fn actor(self) -> Option<Owner> {
        match self {
            Self::Actor(owner) => Some(owner),
            Self::End(super::dragon::Hit::Dragon(_)) => Some(super::dragon::DRAGON_OWNER),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Block(BlockHit),
    Entity { pos: DVec3, on: Contact },
}

impl Entities {
    /// v0.16 Track B: a rocket launched from a block face at `pos`.
    pub fn launch_firework(&mut self, stack: &Stack, pos: DVec3, owner: Option<super::PlayerId>) {
        let r = Rocket::new(pos, stack, owner, &mut self.rng);
        self.fireworks.push(r);
    }

    /// v1.0 Track 6: a rocket a mob launches from `pos`
    /// (`new FireworkRocketEntity(level, shooter, x, y, z, stack)`).
    pub(super) fn launch_mob_firework(&mut self, stack: &Stack, pos: DVec3, shooter: u32) {
        let r = Rocket { shooter: Some(shooter), ..Rocket::new(pos, stack, None, &mut self.rng) };
        self.fireworks.push(r);
    }

    /// v0.16 Track B: a rocket a gliding player uses, attached to them.
    pub fn boost_firework(&mut self, stack: &Stack, player: PlayerId, feet: DVec3) {
        let r = Rocket::attached(player, feet, stack, &mut self.rng);
        self.fireworks.push(r);
    }

    /// v0.16 Track B: a crossbow's rocket from the shooter's eye less 0.15
    /// (`CrossbowItem.createProjectile`), along `dir`.
    pub fn shoot_firework(&mut self, stack: &Stack, eye: DVec3, dir: DVec3, owner: PlayerId) {
        let pos = eye - DVec3::Y * f64::from(0.15f32);
        let r = Rocket::shot(pos, stack, Some(owner), dir, CROSSBOW_POWER, 1.0, &mut self.rng);
        self.fireworks.push(r);
        self.sculk.shot(pos, crate::world::vibration::EventSource::player(owner, false));
    }

    /// v0.16 Track B: `FireworkRocketItem.asProjectile` from a dispenser at
    /// `block` facing `step`: just outside the face, shot at 0.5 with
    /// uncertainty 1, with the dispenser's level event 1004 sound.
    pub fn dispense_firework(&mut self, stack: Stack, block: glam::IVec3, step: glam::IVec3) {
        let pos = block.as_dvec3() + DVec3::splat(0.5) + step.as_dvec3() * 0.500_009_999_999_747_4;
        let one = Stack { count: 1, ..stack };
        let r = Rocket::shot(pos, &one, None, step.as_dvec3(), DISPENSER_POWER, 1.0, &mut self.rng);
        self.fireworks.push(r);
        self.sculk.shot(pos, crate::world::vibration::EventSource::NONE);
        self.pending_sounds.push(EntityEvent::Sound { sound: MobSound::Flight(Cue::Shoot), pos });
    }

    /// One tick of every rocket: flight, hits, the launch sound and trail,
    /// and bursts with their damage.
    pub(super) fn update_fireworks<W: super::MobWorld + ?Sized>(
        &mut self,
        world: &W,
        ctx: &super::Ctx,
        boss: &super::dragon::Boxes,
        events: &mut Vec<EntityEvent>,
    ) {
        // Twinkles after their bursts' sparks.
        if !self.firework_twinkles.is_empty() {
            for (pos, delay) in &mut self.firework_twinkles {
                *delay = delay.saturating_sub(1);
                if *delay == 0 {
                    events.push(EntityEvent::Sound { sound: MobSound::Flight(Cue::Twinkle), pos: *pos });
                }
            }
            self.firework_twinkles.retain(|(_, delay)| *delay > 0);
        }
        if self.fireworks.is_empty() {
            return;
        }
        // Newly spawned mobs can still have uid zero. Deflectors must
        // remain distinguishable if the mob list changes between ticks.
        self.ensure_mob_ids();
        let mut rockets = std::mem::take(&mut self.fireworks);
        let check_owners = rockets.iter().any(|r| !r.left_owner && (r.owner.is_some() || r.shooter.is_some()));
        let vehicles = ProjectileVehicles::new(&self.mobs, &self.minecarts, check_owners);
        // Java applies each boost to the glider immediately. Our events run
        // later, so remember the motion each subsequent rocket will see.
        // Only simultaneous boosts for different players need a heap entry.
        let mut first_glider = None;
        let mut other_gliders = rustc_hash::FxHashMap::default();
        rockets.retain_mut(|r| {
            r.previous_pos = r.pos;
            // FireworkRocketEntity.tick calls Projectile.tick before it
            // changes speed. A slow launch can overlap the owner for many ticks.
            let owner = super::projectile::owner_of(r.owner, r.shooter);
            let mut group = vehicles.group(owner.filter(|_| !r.left_owner), &ctx.players);
            if !r.left_owner {
                r.left_owner = group.check_left_owner(SHAPE.aabb(r.pos), r.vel, &self.mobs, &ctx.players);
            }
            r.ticks = r.ticks.saturating_add(1);
            let mut movement = DVec3::ZERO;
            if let Some(holder) = r.attached {
                // The rocket follows the glider's hand. Its velocity is the
                // holder's motion, independent of how far the hand moved.
                if let Some(t) = ctx.players.iter().find(|t| t.id == holder && t.alive) {
                    movement = t.vel / 20.0;
                    r.pos = t.pos;
                    if t.fall_flying {
                        let (first, velocity) = first_glider.get_or_insert((holder, movement));
                        let velocity = if *first == holder {
                            velocity
                        } else {
                            other_gliders.entry(holder).or_insert(movement)
                        };
                        movement = crate::content::elytra::rocket_boost(*velocity, t.look);
                        *velocity = movement;
                        r.pos += hand_offset(t);
                        events.push(EntityEvent::RocketBoost { player: holder });
                    }
                    r.vel = movement;
                }
            } else {
                if !r.shot_at_angle {
                    let h = if r.horizontal_collision { 1.0 } else { HORIZONTAL_ACCELERATION };
                    r.vel = DVec3::new(r.vel.x * h, r.vel.y + VERTICAL_ACCELERATION, r.vel.z * h);
                }
                movement = r.vel;
            }
            // FireworkRocketEntity.tick traces before moving, then applies
            // the winning hit at the end of the move. A grazing box can
            // restrict the move without a hit on the ray, and vice versa.
            let hit = r.first_hit(world, movement, &self.mobs, &ctx.players, &group, boss);
            if r.attached.is_none() {
                let mut vel = r.vel;
                let moved = crate::physics::move_box(world, &mut r.pos, &mut vel, r.vel, SHAPE);
                r.horizontal_collision = moved.horizontal;
                super::projectile::tick_fire(&mut r.fire, world, r.previous_pos, r.pos, SHAPE.half_width, SHAPE.height);
            }
            let hit = hit.filter(|h| !matches!(*h, Hit::Entity { on, .. } if r.deflect(on, self, events)));
            let burst = match hit {
                Some(Hit::Entity { .. }) => true,
                Some(Hit::Block(_)) => !r.explosions().is_empty(),
                None => false,
            };
            if burst {
                self.burst_firework(r, world, ctx, boss, events);
            }
            if let Some(hit) = hit {
                // Projectile.onHit posts projectile_land for both kinds,
                // including a starless rocket that survives a block hit.
                let source = super::sculk_events::Sculk::projectile_source(r.owner, r.shooter);
                let (pos, block, on) = match hit {
                    Hit::Entity { pos, on } => {
                        self.sculk.post(pos, GameEvent::ProjectileLand, source, None);
                        (pos, None, on.actor())
                    }
                    Hit::Block(BlockHit { cell, normal, point }) => {
                        events.push(EntityEvent::ProjectileBlockHit {
                            cell,
                            pos: point,
                            normal,
                            arrow: false,
                            burning: r.burning(),
                            mob_owned: r.shooter.is_some(),
                            by: owner,
                            impact: crate::datapack::game_tags::impact_projectile("firework_rocket", true),
                        });
                        let block = world.block(cell);
                        let center = cell.as_dvec3() + DVec3::splat(0.5);
                        self.sculk.post(center, GameEvent::ProjectileLand, source, block);
                        (point, block.map(|b| (cell, b)), None)
                    }
                };
                // The mod event is for hits that end the rocket.
                if burst {
                    self.sculk.flies("firework_rocket", Default::default());
                    self.sculk.tell_hit(pos, block, on, source);
                }
            }
            if r.life == 0 && !r.identity.silent() {
                events.push(EntityEvent::Sound { sound: MobSound::Flight(Cue::Launch), pos: r.pos });
            }
            r.life += 1;
            if r.attached.is_none() {
                // The `FIREWORK` trail: down against the climb, scattered sideways.
                let mut b = crate::particles::Burst::new(crate::particles::Kind::FireworkSpark, r.pos, 1);
                b.velocity = DVec3::new(0.0, -r.vel.y * 0.5, 0.0);
                b.velocity_spread = DVec3::new(0.05, 0.0, 0.05);
                self.particles.push(crate::particles::Request::Burst(b));
            }
            if !burst && r.life > r.lifetime {
                self.burst_firework(r, world, ctx, boss, events);
            }
            !burst && r.life <= r.lifetime
        });
        // Rockets added during the tick (none today) go after the old ones.
        rockets.append(&mut self.fireworks);
        self.fireworks = rockets;
    }

    /// `FireworkRocketEntity.explode`: the particles and sounds (entity
    /// event 17) and `dealExplosionDamage`.
    fn burst_firework<W: BlockSource + ?Sized>(
        &mut self,
        r: &Rocket,
        world: &W,
        ctx: &super::Ctx,
        boss: &super::dragon::Boxes,
        events: &mut Vec<EntityEvent>,
    ) {
        events.push(EntityEvent::FireworkBurst { pos: r.pos, vel: r.vel, fireworks: r.fireworks });
        // `FireworkRocketEntity.explode`: `explode` from the rocket's owner.
        let source = r.owner.map_or(crate::world::vibration::EventSource::NONE, |p| {
            crate::world::vibration::EventSource::player(p, false)
        });
        self.sculk.post(r.pos, GameEvent::Explode, source, None);
        let explosions = r.explosions();
        let stars = explosions.len();
        if stars == 0 {
            // `ClientLevel.createFireworks` without stars: a few puffs of smoke.
            let mut b =
                crate::particles::Burst::new(crate::particles::Kind::Poof, r.pos, 1 + self.rng.next_int(3) as u16);
            b.velocity_spread = DVec3::splat(0.05);
            self.particles.push(crate::particles::Request::Burst(b));
            return;
        }
        // `FireworkParticles.Starter`: its blast (large for three stars or a
        // large ball), its sparks, and a twinkle once the last star is done.
        self.particles.push(crate::particles::Request::Firework { pos: r.pos, vel: r.vel, fireworks: r.fireworks });
        if !r.identity.silent() {
            let large = stars >= 3 || explosions.iter().any(|e| e.shape == fw::Shape::LargeBall);
            let blast = if large { Cue::LargeBlast } else { Cue::Blast };
            events.push(EntityEvent::Sound { sound: MobSound::Flight(blast), pos: r.pos });
            if explosions.iter().any(|e| e.twinkle) && self.firework_twinkles.len() < 64 {
                self.firework_twinkles.push((r.pos, starter_lifetime(explosions) + 1));
            }
        }
        if let Some(holder) = r.attached {
            let full = BASE_DAMAGE + stars as f32 * DAMAGE_PER_STAR;
            events.push(EntityEvent::PlayerFirework { player: holder, damage: full, from: r.pos });
        }
        // Line of sight to the feet or the middle of the body (`getY(0.5 * step)`).
        let sees = |pos: DVec3, height: f64| {
            [pos, pos + DVec3::Y * (height * 0.5)]
                .into_iter()
                .any(|to| clip_blocks(world, r.pos, to - r.pos, r.pos.y, clip_box).is_none())
        };
        for p in ctx.players.iter().filter(|p| p.alive && !p.spectator && Some(p.id) != r.attached) {
            let d = p.pos.distance(r.pos);
            if let Some(damage) = burst_damage(stars, d)
                && sees(p.pos, p.shape.height)
            {
                events.push(EntityEvent::PlayerFirework { player: p.id, damage, from: r.pos });
            }
        }
        let owner = r.owner;
        // v1.0 gap Track 4c: each dragon is a `LivingEntity` measured from
        // its feet; `fireworks` is `#is_explosion`, so it takes the blast
        // (through its body) whoever launched the rocket.
        for &(hit, feet) in &boss.dragons {
            if let Some(damage) = burst_damage(stars, feet.distance(r.pos))
                && sees(feet, super::dragon::WILD_SHAPE.height)
            {
                events.push(EntityEvent::DragonStruck {
                    hit,
                    blow: super::dragon::Blow::explosion(damage).of("fireworks"),
                    by: owner,
                });
            }
        }
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            if !m.alive() {
                continue;
            }
            let (min, max) = m.aabb();
            let d = m.pos.distance(r.pos);
            let Some(damage) = burst_damage(stars, d) else { continue };
            if !sees(m.pos, max.y - min.y) {
                continue;
            }
            let m = &mut self.mobs[i];
            if let Some(owner) = owner {
                m.player_hit_by(owner);
            }
            // `calculateHorizontalHurtKnockbackDirection`: from the rocket
            // to the victim, which `knockback` turns into a pull toward it.
            let push = crate::knockback::Push::hurt(m.pos, r.pos);
            let before = m.health;
            m.expect_hit("fireworks", owner.map(super::trident::Owner::Player));
            let killed = m.damage_pushed(damage, &[push], &mut self.rng);
            if killed || m.health < before {
                events.push(EntityEvent::MobShot {
                    kind: m.kind,
                    pos: m.pos,
                    killed,
                    burning: m.burning,
                    player_kill: owner.is_some(),
                    owner,
                });
            }
        }
    }

    /// Rockets near `at` for a LAN client: position and previous position.
    pub fn fireworks_near(&self, at: DVec3, radius: f64) -> Vec<serde_json::Value> {
        self.fireworks
            .iter()
            .filter(|r| r.attached.is_none() && r.pos.distance_squared(at) < radius * radius)
            .take(256)
            .map(|r| {
                // v1.0 gap Track 8d: a seventh number, 1, when it burns.
                // v1.14 Track 19: 2 more when it was shot at an angle.
                let mut v = vec![r.pos.x, r.pos.y, r.pos.z, r.previous_pos.x, r.previous_pos.y, r.previous_pos.z];
                let looks = u8::from(r.burning()) | u8::from(r.shot_at_angle) << 1;
                if looks != 0 {
                    v.push(f64::from(looks));
                }
                r.identity.with_look(v.into())
            })
            .collect()
    }

    /// Replaces a LAN client's rockets with the host's.
    pub fn replace_fireworks(&mut self, list: &serde_json::Value) {
        self.fireworks.clear();
        let Some(list) = list.as_array() else { return };
        for v in list.iter().take(256) {
            let Some((pos, prev)) = super::replica::unpair(v) else { continue };
            let Some(a) = v.as_array().filter(|a| (6..=8).contains(&a.len())) else { continue };
            let a = if a.last().is_some_and(serde_json::Value::is_object) { &a[..a.len() - 1] } else { &a[..] };
            let looks = match &a[6..] {
                [] => 0,
                [bits] if bits.is_number() => bits.as_f64().unwrap_or_default() as u8,
                _ => continue,
            };
            let mut r = Rocket::replica(pos, prev);
            r.identity = super::objects::Identity::from_look(v);
            r.fire = u16::from(looks & 1);
            r.shot_at_angle = looks & 2 != 0;
            self.fireworks.push(r);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Ctx, MobKind, Target, breeze, minecart::CartKind, mounts::MOB_VEHICLE};
    use crate::physics::test_util::Grid;
    use crate::world::block::Block;

    fn shot(from: DVec3, movement: DVec3, stars: bool) -> Rocket {
        let explosions = if stars { vec![fw::Explosion::default_small_ball()] } else { vec![] };
        let stack = fw::rocket(fw::Fireworks { flight: 3, explosions }, 1);
        Rocket::shot(from, &stack, None, movement, movement.length(), 0.0, &mut Rng::new(42))
    }

    fn landing(e: &Entities) -> (DVec3, Option<Block>) {
        let mut lands = e.sculk.events.iter().filter(|ev| ev.1 == GameEvent::ProjectileLand);
        let &(pos, _, _, block) = lands.next().expect("one projectile_land");
        assert!(lands.next().is_none(), "only the nearest hit posts a landing");
        (pos, block)
    }

    #[test]
    fn a_breeze_deflects_once_and_still_blocks_hits_on_the_return_ray() {
        use crate::mods::tests::{Folder, heard, support::recorder};
        let folder = Folder::new("rocket-deflect");
        folder.code("recorder", &recorder(serde_json::json!({"events": ["projectile.hit"]}), ""));
        let mut e = Entities::new(1);
        e.mods = folder.start();
        e.tell_mods(false);
        let world = Grid::flat(0);
        let from = DVec3::new(0.5, 10.25, 0.5);
        let owner = PlayerId(7);
        let mut ctx = Ctx::overworld(vec![Target::new(owner, from - DVec3::X * 3., true)], 1.);
        e.spawn(MobKind::Breeze, from + DVec3::X * 3.);
        let mut rocket = shot(from, DVec3::X * 4., true);
        rocket.owner = Some(owner);
        e.fireworks.push(rocket);
        let mut events = vec![];
        let mut tick = |e: &mut Entities, ctx: &Ctx| {
            e.update_fireworks(&world, ctx, &Default::default(), &mut events);
            assert_eq!(e.fireworks.len(), 1);
            let r = e.fireworks[0];
            assert_eq!((r.owner, r.shooter, r.left_owner), (Some(owner), None, true));
            assert_eq!(r.lifetime, rocket.lifetime);
            r
        };
        let first = tick(&mut e, &ctx);
        assert_eq!(first.pos, from + rocket.vel, "the free rocket moves before deflecting");
        assert_eq!(first.vel, -rocket.vel * 0.5);
        assert_eq!(first.deflector, Some(Contact::Actor(Owner::Mob(e.mobs[0].uid))));
        let loaded = Rocket::load(&first.save().unwrap()).unwrap();
        assert_eq!((loaded.deflector, loaded.life, loaded.owner), (None, 1, Some(owner)));

        // The return move enters the same breeze before the other player.
        // Filtering the last deflector out of the ray would burst the rocket.
        ctx.players.push(Target::new(PlayerId(8), from + DVec3::X * 2., true));
        let second = tick(&mut e, &ctx);
        assert_eq!((second.vel, second.deflector, second.life), (first.vel, first.deflector, 2));
        ctx.players.pop();
        e.spawn(MobKind::Breeze, from + DVec3::X);
        e.mobs.swap(0, 1);
        let third = tick(&mut e, &ctx);
        assert_eq!((third.vel, third.life), (rocket.vel * 0.25, 3));
        assert_eq!(third.deflector, Some(Contact::Actor(Owner::Mob(e.mobs[0].uid))));
        assert_ne!(first.deflector, third.deflector);
        let deflect = MobSound::Breeze(breeze::Cue::Deflect);
        let sounds = events.iter().filter(|ev| matches!(ev, EntityEvent::Sound { sound, .. } if *sound == deflect));
        assert_eq!(sounds.count(), 2);
        assert!(!events.iter().any(|ev| matches!(ev, EntityEvent::FireworkBurst { .. } | EntityEvent::MobShot { .. })));
        assert!(!e.sculk.events.iter().any(|ev| matches!(ev.1, GameEvent::ProjectileLand | GameEvent::Explode)));
        e.mods.deliver(None);
        assert!(heard(&e.mods, "recorder").is_empty());
    }

    #[test]
    fn a_deflected_rocket_can_still_burst_on_its_fuse_that_tick() {
        let world = Grid::flat(0);
        let ctx = Ctx::overworld(vec![], 1.0);
        let mut e = Entities::new(1);
        let from = DVec3::new(0.5, 10.25, 0.5);
        let mut r = shot(from, DVec3::new(2., 0.5, 0.5), false);
        r.life = r.lifetime;
        e.spawn(MobKind::Breeze, from + r.vel * 0.5 - DVec3::Y * 0.25);
        e.fireworks.push(r);
        let mut events = vec![];
        e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
        assert!(e.fireworks.is_empty());
        let [
            EntityEvent::Sound { sound: MobSound::Breeze(breeze::Cue::Deflect), .. },
            EntityEvent::FireworkBurst { pos, vel, .. },
        ] = events[..]
        else {
            panic!("{events:?}")
        };
        assert_eq!((pos, vel), (from + r.vel, -r.vel * 0.5));
        assert_eq!(e.sculk.events.iter().filter(|ev| ev.1 == GameEvent::Explode).count(), 1);
        assert!(!e.sculk.events.iter().any(|ev| ev.1 == GameEvent::ProjectileLand));
    }

    #[test]
    fn a_near_miss_beside_a_boat_depends_on_ticks_since_launch_or_reload() {
        let world = Grid::flat(0);
        let ctx = Ctx::overworld(vec![], 1.0);
        let from = DVec3::new(0.0, 10.25, 0.0);
        // ProjectileUtil.computeMargin grows by 0.05 a tick from tick three.
        for (tick, gap, reload, hits) in [
            (1, 0.02, false, false),
            (2, 0.02, false, false),
            (3, 0.02, false, true),
            (3, 0.06, false, false),
            (7, 0.28, false, false),
            (8, 0.28, false, true),
            (9, 0.31, false, false),
            (9, 0.02, true, false),
        ] {
            let mut e = Entities::new(1);
            e.fireworks.push(shot(from, DVec3::X * 2.0, false));
            let tick_rocket = |e: &mut Entities| e.update_fireworks(&world, &ctx, &Default::default(), &mut vec![]);
            for _ in 1..tick {
                tick_rocket(&mut e);
            }
            if reload {
                e.fireworks[0] = Rocket::load(&e.fireworks[0].save().unwrap()).unwrap();
                assert_eq!(e.fireworks[0].life, tick - 1, "the fuse survives the reload");
            }
            let at = e.fireworks[0].pos + DVec3::new(1.0, -0.25, 0.6875 + gap);
            e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, at);
            tick_rocket(&mut e);
            assert_eq!(e.fireworks.is_empty(), hits, "tick {tick}, gap {gap}, reload {reload}");
            if hits {
                let margin = if tick == 3 { 0.05f32 } else { 0.3 };
                assert!((landing(&e).0.x - (at.x - 0.6875 - f64::from(margin))).abs() < 1e-10);
            }
        }
    }

    #[test]
    fn a_rocket_must_enter_an_entity_in_the_open_segment() {
        let world = Grid::flat(0);
        let feet = DVec3::new(0.0, 10.0, 0.5);
        let ctx = Ctx::overworld(vec![Target::new(PlayerId::HOST, feet, true)], 1.0);
        // Inside the box, starting flush, and ending flush all lack an entry.
        for (from, delta) in [(feet + DVec3::Y, DVec3::X), (feet, DVec3::Y), (feet - DVec3::Y, DVec3::Y)] {
            let mut e = Entities::new(1);
            e.fireworks.push(shot(from, delta, false));
            e.update_fireworks(&world, &ctx, &Default::default(), &mut vec![]);
            assert_eq!(e.fireworks.len(), 1, "from {from} along {delta}");
        }
    }

    #[test]
    fn a_rocket_hits_only_the_nearest_target_even_when_its_body_reaches_tnt() {
        use crate::mods::tests::{Folder, heard, support::recorder};
        use crate::world::terrain::Dimension;
        let folder = Folder::new("rocket-hit");
        folder.code("recorder", &recorder(serde_json::json!({"events": ["projectile.hit"]}), ""));
        let mut world = Grid::flat(0);
        let cell = IVec3::new(2, 10, 0);
        world.set(cell, Block::TNT);
        let from = DVec3::new(0.5, 10.25, 0.5);
        let ctx = Ctx::overworld(vec![Target::new(PlayerId::HOST, from + DVec3::X, true)], 1.0);
        let mut e = Entities::new(1);
        e.mods = folder.start();
        e.mods.set_players(std::iter::once((PlayerId::HOST, "Ann", Dimension::Overworld)));
        e.tell_mods(false);
        let mut rocket = shot(from, DVec3::X * 1.75, false);
        rocket.fire = 20;
        e.fireworks.push(rocket);
        let mut events = vec![];
        e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
        assert!(e.fireworks.is_empty());
        assert!(!events.iter().any(|ev| matches!(ev, EntityEvent::ProjectileBlockHit { .. })));
        assert!(!events.iter().any(|ev| matches!(ev, EntityEvent::PlayerFirework { .. })));
        let bursts: Vec<_> = events
            .iter()
            .filter_map(|ev| match ev {
                EntityEvent::FireworkBurst { pos, vel, .. } => Some((*pos, *vel)),
                _ => None,
            })
            .collect();
        let [(pos, vel)] = bursts[..] else { panic!("{events:?}") };
        assert_eq!(pos.x, 2.0 - SHAPE.half_width - crate::physics::EPS);
        assert_eq!(vel, rocket.vel, "the move preserves the launch velocity");
        let (contact, block) = landing(&e);
        assert!((contact.x - ctx.players[0].aabb().0.x).abs() < 1e-9);
        assert_eq!(block, None);
        e.mods.deliver(None);
        let hits = heard(&e.mods, "recorder");
        let [hit] = hits.as_slice() else { panic!("{hits:?}") };
        assert_eq!(hit["entity"], e.mods.player_json(PlayerId::HOST));
        assert_eq!(hit["pos"], serde_json::json!(contact.to_array()));
        assert!(hit["block"].is_null() && hit["block_pos"].is_null());

        // Remove the nearer player. Only the starred rocket ends at the
        // TNT, so only that block hit reaches the mod.
        let ctx = Ctx::overworld(vec![], 1.0);
        for stars in [false, true] {
            e.fireworks.clear();
            e.fireworks.push(shot(from, DVec3::X * 1.75, stars));
            e.update_fireworks(&world, &ctx, &Default::default(), &mut vec![]);
            e.mods.deliver(None);
            let hits = heard(&e.mods, "recorder");
            assert_eq!(hits.len(), 1 + usize::from(stars));
            if stars {
                assert_eq!(hits[1]["block_pos"], serde_json::json!(cell.to_array()));
                assert_eq!(hits[1]["pos"], serde_json::json!([2.0, 10.25, 0.5]));
                assert!(hits[1]["entity"].is_null());
            }
        }
    }

    #[test]
    fn rockets_clip_to_the_slab_and_only_stars_burst_on_a_block() {
        let mut world = Grid::flat(0);
        let cell = IVec3::new(2, 10, 0);
        world.set(cell - IVec3::X, Block::WATER);
        world.set(cell, Block::STONE_SLAB);
        let ctx = Ctx::overworld(vec![Target::new(PlayerId::HOST, DVec3::new(3.5, 10.0, 0.5), true)], 1.0);
        for (y, stars, blocked) in [(10.25, false, true), (10.25, true, true), (10.75, false, false)] {
            let mut e = Entities::new(1);
            let from = DVec3::new(0.5, y, 0.5);
            e.fireworks.push(shot(from, DVec3::X * 3.0, stars));
            let mut events = vec![];
            e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
            assert_eq!(e.fireworks.is_empty(), stars || !blocked);
            let blocks: Vec<_> = events
                .iter()
                .filter_map(|ev| match ev {
                    EntityEvent::ProjectileBlockHit { cell, pos, normal, .. } => Some((*cell, *pos, *normal)),
                    _ => None,
                })
                .collect();
            if blocked {
                assert_eq!(blocks, [(cell, DVec3::new(2.0, y, 0.5), IVec3::NEG_X)]);
            } else {
                assert!(blocks.is_empty());
            }
            assert_eq!(landing(&e).1, blocked.then_some(Block::STONE_SLAB));
        }
    }

    #[test]
    fn a_solid_wall_hides_both_the_target_and_the_blast() {
        let mut world = Grid::flat(0);
        let cell = IVec3::new(2, 10, 0);
        world.set(cell, Block::STONE);
        let from = DVec3::new(0.5, 10.25, 0.5);
        let ctx = Ctx::overworld(vec![Target::new(PlayerId::HOST, DVec3::new(3.5, 10.0, 0.5), true)], 1.0);
        let mut e = Entities::new(1);
        e.fireworks.push(shot(from, DVec3::X * 1.75, true));
        let mut events = vec![];
        e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
        assert_eq!(landing(&e), (cell.as_dvec3() + DVec3::splat(0.5), Some(Block::STONE)));
        assert!(events.iter().any(|ev| matches!(ev, EntityEvent::FireworkBurst { .. })));
        assert!(!events.iter().any(|ev| matches!(ev, EntityEvent::PlayerFirework { .. })));
    }

    #[test]
    fn the_block_wins_a_tie_and_an_inside_block_hit_uses_the_probe() {
        let mut world = Grid::flat(0);
        let cell = IVec3::new(2, 10, 0);
        world.set(cell, Block::STONE);
        let feet = DVec3::new(2.5, 10.0, 0.5);
        let ctx = Ctx::overworld(vec![Target::new(PlayerId::HOST, feet, true)], 1.0);
        // AABB.clip excludes the endpoint at the player's feet. Starting
        // inside the block, VoxelShape.clip uses 0.001 of the move.
        for (start_y, contact_y) in [(8.0, 10.0), (10.25, 10.253)] {
            let mut e = Entities::new(1);
            let mut r = shot(feet.with_y(start_y), DVec3::Y * 3.0, false);
            r.fire = 20;
            e.fireworks.push(r);
            let mut events = vec![];
            e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
            assert_eq!(e.fireworks.len(), 1);
            let EntityEvent::ProjectileBlockHit { cell: at, pos, normal, burning, .. } = events[0] else {
                panic!("{events:?}")
            };
            assert_eq!((at, normal, burning), (cell, IVec3::NEG_Y, true));
            assert!((pos.y - contact_y).abs() < 1e-9);
        }
    }

    #[test]
    fn diagonal_rockets_use_the_cell_order_and_face_tolerance_at_a_floor_corner() {
        // Java 26.4.1 BlockGetter.traverseBlocks with Shapes.block().clip.
        // The exact tie visits the lower cell first. Just above that line
        // the west face still counts within AABB.clip's transverse epsilon.
        let world = Grid::flat(10);
        let vehicles = ProjectileVehicles::default();
        let group = vehicles.group(None, &[]);
        for (dy, x, face) in [(0.0, 2, IVec3::Y), (1e-8, 3, IVec3::NEG_X), (1e-6, 3, IVec3::Y)] {
            let from = DVec3::new(2.5, 10.5 + dy, 0.5);
            let movement = DVec3::new(1.0, -1.0, 0.0);
            let r = shot(from, movement, false);
            let hit = r.first_hit(&world, movement, &[], &[], &group, &Default::default());
            let Some(Hit::Block(block)) = hit else { panic!("{hit:?}") };
            assert_eq!((block.cell, block.normal), (IVec3::new(x, 9, 0), face), "dy = {dy}");
        }
    }

    #[test]
    fn movement_collision_alone_does_not_trigger_a_block_hit() {
        let mut world = Grid::flat(0);
        world.set(IVec3::new(2, 10, 0), Block::STONE);
        let mut e = Entities::new(1);
        let ctx = Ctx::overworld(vec![], 1.0);
        let from = DVec3::new(0.5, 10.25, 0.5);
        let mut r = shot(from, DVec3::X * 1.45, true);
        r.lifetime = 1; // The fuse will also expire on the impact tick.
        e.fireworks.push(r);
        let mut events = vec![];
        e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
        assert_eq!(e.fireworks.len(), 1, "the ray only reaches x=1.95");
        assert!(e.fireworks[0].horizontal_collision);
        assert!(!events.iter().any(|ev| matches!(ev, EntityEvent::ProjectileBlockHit { .. })));
        e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
        assert!(e.fireworks.is_empty(), "the ray crosses the face on the next tick");
        assert_eq!(events.iter().filter(|ev| matches!(ev, EntityEvent::ProjectileBlockHit { .. })).count(), 1);
        assert_eq!(events.iter().filter(|ev| matches!(ev, EntityEvent::FireworkBurst { .. })).count(), 1);
    }

    #[test]
    fn the_level_border_clips_the_ray_before_an_outside_target() {
        use crate::world::{World, terrain::Generator};
        let mut world = World::new_headless(std::sync::Arc::new(Generator::new(7)), Default::default(), 2);
        world.load_test_column(glam::IVec2::ZERO, 0);
        world.border.set_size(4.0);
        let from = DVec3::new(0.5, 10.25, 0.5);
        let r = shot(from, DVec3::X * 4.0, false);
        let outside = Target::new(PlayerId::HOST, from + DVec3::X * 3.0, true);
        let vehicles = ProjectileVehicles::default();
        let group = vehicles.group(None, &[outside]);
        let hit = r.first_hit(&world, r.vel, &[], &[outside], &group, &Default::default());
        let Some(Hit::Block(block)) = hit else { panic!("{hit:?}") };
        assert_eq!(block.normal, IVec3::X);
        assert_eq!(block.point, world.border.clamp(from + r.vel));
    }

    #[test]
    fn an_attached_rocket_traces_the_boost_from_its_holder_without_moving_twice() {
        let world = Grid::flat(0);
        let feet = DVec3::new(0.5, 10.25, 0.5);
        let holder = Target { fall_flying: true, look: DVec3::X, ..Target::new(PlayerId::HOST, feet, true) };
        // Java 26.4.1 Entity.calculateViewVector(0, -90 + 80) scaled by 0.5.
        // The centerline misses the first player and hits the second.
        let hand = feet + DVec3::new(0.08680310845375061, 0., 0.49240759015083313);
        let boost = DVec3::X * 0.85;
        for (last, target, hits) in [
            (feet, hand + DVec3::X, true),
            (feet, feet + DVec3::X, false),
            (feet - DVec3::X * 10., hand + DVec3::X * 2., false),
        ] {
            let mut e = Entities::new(1);
            let other = Target::new(PlayerId(1), target, true);
            let ctx = Ctx::overworld(vec![holder, other], 1.0);
            e.boost_firework(&Stack::new(fw::FIREWORK_ROCKET, 1), holder.id, last);
            let mut events = vec![];
            e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
            assert!(events.contains(&EntityEvent::RocketBoost { player: holder.id }));
            assert_eq!(e.fireworks.is_empty(), hits);
            if hits {
                assert!(events.contains(&EntityEvent::FireworkBurst { pos: hand, vel: boost, fireworks: None }));
                assert!((landing(&e).0.x - other.aabb().0.x).abs() < 1e-9);
            } else {
                assert_eq!((e.fireworks[0].pos, e.fireworks[0].vel), (hand, boost));
            }
        }
    }

    #[test]
    fn only_the_second_rocket_reaches_a_target_after_two_boosts_for_the_same_glider() {
        let world = Grid::flat(0);
        let mut e = Entities::new(1);
        let feet = DVec3::new(0.5, 10.25, 0.5);
        let holder = Target { fall_flying: true, look: DVec3::X, ..Target::new(PlayerId::HOST, feet, true) };
        let guest = Target { id: PlayerId(1), pos: feet + DVec3::Z * 5., look: DVec3::Y, ..holder };
        // From rest the traces reach 0.85 then 1.275 blocks. The near face
        // of this target is a block away from the host's hand.
        let hand = feet + hand_offset(&holder);
        let target = Target::new(PlayerId(2), hand + DVec3::X * 1.3, true);
        let ctx = Ctx::overworld(vec![holder, guest, target], 1.);
        let stack = Stack::new(fw::FIREWORK_ROCKET, 1);
        for t in [holder, guest, holder, guest] {
            e.boost_firework(&stack, t.id, t.pos);
        }
        let mut events = vec![];
        e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
        let boosts = events.iter().filter_map(|ev| match ev {
            EntityEvent::RocketBoost { player } => Some(*player),
            _ => None,
        });
        assert!(boosts.eq([holder.id, guest.id, holder.id, guest.id]));
        let [first, up, faster] = &e.fireworks[..] else { panic!("only the second host rocket should burst") };
        assert_eq!((first.vel, up.vel), (DVec3::X * 0.85, DVec3::Y * 0.85));
        assert_eq!(faster.vel, DVec3::Y * 1.275);
        assert!((landing(&e).0.x - target.aabb().0.x).abs() < 1e-9);
        let burst = EntityEvent::FireworkBurst { pos: hand, vel: DVec3::X * 1.275, fireworks: None };
        assert!(events.contains(&burst));
    }

    #[test]
    fn attached_rockets_recheck_both_hands_each_tick_and_lose_the_offset_when_gliding_ends() {
        let world = Grid::flat(0);
        let mut e = Entities::new(1);
        let feet = DVec3::new(0.5, 10.25, 0.5);
        let holder = Target {
            fall_flying: true,
            look: DVec3::Y,
            yaw: std::f32::consts::FRAC_PI_2,
            ..Target::new(PlayerId::HOST, feet, true)
        };
        let mut ctx = Ctx::overworld(vec![holder], 1.);
        let rocket = fw::FIREWORK_ROCKET;
        e.boost_firework(&Stack::new(rocket, 1), holder.id, feet);
        // Java yaw zero, looking vertically: pitch does not affect the offset.
        for (left, main, off, side) in [
            (false, false, true, 1.),
            (false, true, true, -1.),
            (false, true, false, -1.),
            (false, false, false, -1.),
            (true, false, true, -1.),
            (true, true, true, 1.),
            (true, true, false, 1.),
            (true, false, false, 1.),
        ] {
            let p = &mut ctx.players[0];
            p.left_handed = left;
            p.held_item = main.then_some(rocket);
            p.offhand_item = off.then_some(rocket);
            e.update_fireworks(&world, &ctx, &Default::default(), &mut vec![]);
            let hand = feet + DVec3::new(side * 0.49240759015083313, 0., 0.08680310845375061);
            assert_eq!(e.fireworks[0].pos, hand, "left={left}, main={main}, off={off}");
        }
        // A cardinal axis and an oblique heading from the 26.4.1 server.
        let p = &mut ctx.players[0];
        p.left_handed = false;
        p.yaw = 100f32.to_radians();
        assert_eq!(hand_offset(p), DVec3::NEG_X * 0.5);
        p.yaw = 225f32.to_radians();
        assert_eq!(hand_offset(p), DVec3::new(0.286805659532547, 0., -0.409563809633255));
        ctx.players[0].fall_flying = false;
        ctx.players[0].vel = DVec3::Z * 20.;
        ctx.players.push(Target::new(PlayerId(1), feet + DVec3::Z, true));
        let mut events = vec![];
        e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
        assert!(!events.contains(&EntityEvent::RocketBoost { player: holder.id }));
        assert!(events.contains(&EntityEvent::FireworkBurst { pos: feet, vel: DVec3::Z, fireworks: None }));
    }

    #[test]
    fn crystals_and_dragon_parts_compete_with_the_other_expanded_boxes() {
        use crate::entity::dragon::{self, Part};
        let mut e = Entities::new(2);
        let mut world = Grid::flat(0);
        let from = DVec3::new(0.0, 10.25, 0.5);
        let mut rocket = shot(from, DVec3::X * 6.0, false);
        rocket.ticks = 8;
        let feet = from.with_y(10.0);
        let player = Target::new(PlayerId::HOST, feet + DVec3::X * 4.5, true);
        e.spawn(MobKind::Cow, feet + DVec3::X * 4.5);
        e.ensure_mob_ids();
        e.spawn_cart(CartKind::Rideable, feet + DVec3::X * 4.5);
        let vehicles = ProjectileVehicles::new(&e.mobs, &e.minecarts, false);
        let group = vehicles.group(None, &[player]);
        let mut boss = dragon::Boxes::default();
        // The first box encloses the origin. The next two are slightly
        // off the centre line and only in range with the late-flight margin.
        let mut add = |part, min| boss.list.push((part, min, min + DVec3::ONE));
        add(dragon::Hit::Dragon(Part::Body), from - DVec3::splat(0.5));
        add(dragon::Hit::Dragon(Part::Head), DVec3::new(3.5, 10.0, 0.75));
        add(dragon::Hit::Crystal(4), DVec3::new(3.0, 10.0, 0.75));
        let hit = |world: &Grid, boss: &dragon::Boxes| {
            rocket.first_hit(world, rocket.vel, &e.mobs, &[player], &group, boss).unwrap()
        };
        let Hit::Entity { pos, on } = hit(&world, &boss) else { panic!("expected crystal") };
        assert_eq!(on, Contact::End(dragon::Hit::Crystal(4)));
        assert_eq!(on.actor(), None);
        assert!((pos.x - 2.7).abs() < 1e-6);
        boss.list.pop();
        let Hit::Entity { pos, on } = hit(&world, &boss) else { panic!("expected dragon") };
        assert_eq!(on.actor(), Some(dragon::DRAGON_OWNER));
        assert!((pos.x - 3.2).abs() < 1e-6);
        world.set(IVec3::new(2, 10, 0), Block::STONE);
        assert!(matches!(hit(&world, &boss), Hit::Block(_)));
    }

    fn boarded_ghast() -> (Entities, u32, Ctx) {
        use crate::{color::DyeColor, content::harness::harness};
        let mut e = Entities::new(42);
        e.spawn(MobKind::HappyGhast, DVec3::new(0.5, 14.0, 0.5));
        e.ensure_mob_ids();
        e.mobs[0].yaw = 0.0;
        let vehicle = MOB_VEHICLE | e.mobs[0].uid;
        e.use_happy_ghast(0, Some(Stack::new(harness(DyeColor::Red), 1)));
        let mut players = Vec::new();
        for id in [PlayerId::HOST, PlayerId(1), PlayerId(2)] {
            assert!(e.board_happy_ghast(0, id));
            let pos = e.mount_seat(vehicle, id).unwrap();
            players.push(Target { passenger: true, ..Target::new(id, pos, true) });
        }
        (e, vehicle, Ctx::overworld(players, 1.0))
    }

    #[test]
    fn clearance_includes_riders_and_mounts_that_cannot_be_hit() {
        let (mut e, _, mut ctx) = boarded_ghast();
        let world = Grid::flat(0);
        // While these links still exist, Projectile.isOutsideOwnerCollisionRange
        // checks every box. Only canHitEntity asks whether it is pickable and alive.
        e.mobs[0].health = 0.0;
        e.mobs[0].dying = Some(0.0);
        let vehicles = ProjectileVehicles::new(&e.mobs, &e.minecarts, true);
        let mount = e.mobs[0].pos + DVec3::Y;
        let side = ctx.players[1].eye();
        let rear = ctx.players[2].eye();
        for (alive, spectator) in [(true, true), (false, false)] {
            ctx.players[1].spectator = spectator;
            ctx.players[1].alive = alive;
            ctx.players[1].targetable = false;
            let mut group = vehicles.group(Some(Owner::Player(PlayerId::HOST)), &ctx.players);
            let hit = |at: DVec3, group: &OwnerGroup<'_>| {
                let r = shot(at - DVec3::X * 2.5, DVec3::X * 5.0, false);
                r.first_hit(&world, r.vel, &e.mobs, &ctx.players, group, &Default::default())
            };
            // At each of these points only that member intersects the expanded box.
            for at in [mount, side, rear] {
                assert!(!group.check_left_owner(SHAPE.aabb(at), DVec3::ZERO, &e.mobs, &ctx.players));
            }
            assert!(hit(rear, &group).is_none(), "the living rider is still protected");
            assert!(group.check_left_owner(SHAPE.aabb(rear + DVec3::Y * 4.0), DVec3::ZERO, &e.mobs, &ctx.players));
            assert!(hit(mount, &group).is_none());
            assert!(hit(side, &group).is_none());
            assert!(matches!(
                hit(rear, &group),
                Some(Hit::Entity { on: Contact::Actor(Owner::Player(PlayerId(2))), .. })
            ));
        }
    }

    #[test]
    fn a_mounted_crossbow_rocket_can_only_hit_the_rear_passenger_on_its_return() {
        let (mut e, vehicle, ctx) = boarded_ghast();
        let world = Grid::flat(10);
        // At eye height the rocket clears the ghast's box. Only the third
        // passenger keeps the launch area occupied once it passes the middle.
        let stack = fw::rocket(fw::Fireworks { flight: 3, explosions: vec![] }, 1);
        e.shoot_firework(&stack, ctx.players[0].eye(), DVec3::NEG_X, PlayerId::HOST);
        let tick = |e: &mut Entities| e.update_fireworks(&world, &ctx, &Default::default(), &mut Vec::new());
        let reload = |e: &mut Entities| {
            let mut props = Default::default();
            e.save_props(&mut props);
            *e = Entities::new(43);
            e.load_props(&props);
            assert_eq!(e.mount_for_player(PlayerId(2)), Some(vehicle));
        };
        tick(&mut e);
        reload(&mut e);
        tick(&mut e);
        assert_eq!(e.fireworks.len(), 1, "the rear rider is still protected");
        assert!(!e.fireworks[0].left_owner);
        for _ in 0..3 {
            tick(&mut e);
        }
        assert!(e.fireworks[0].left_owner);
        e.fireworks[0].vel *= -1.0;
        tick(&mut e);
        tick(&mut e);
        reload(&mut e);
        assert!(e.fireworks[0].left_owner);
        tick(&mut e);
        assert!(e.fireworks.is_empty(), "the returning shot hits the rear rider before reaching its owner");
    }

    #[test]
    fn dismounting_during_launch_makes_the_cart_a_rocket_target_immediately() {
        let world = Grid::flat(10);
        let id = PlayerId::HOST;
        for dismount in [false, true] {
            let mut e = Entities::new(1);
            let cart = e.spawn_cart(CartKind::Rideable, DVec3::new(0.5, 11.0, 0.5));
            e.minecarts[0].rider = Some(id);
            let feet = e.minecarts[0].seat_for(id).unwrap();
            let mut ctx = Ctx::overworld(vec![Target { passenger: true, ..Target::new(id, feet, true) }], 1.0);
            let stack = Stack::new(fw::FIREWORK_ROCKET, 1);
            let start = ctx.players[0].eye() - DVec3::Y * 0.15;
            e.fireworks.push(Rocket::shot(start, &stack, Some(id), DVec3::NEG_Y, 0.2, 0.0, &mut e.rng));
            e.update_fireworks(&world, &ctx, &Default::default(), &mut Vec::new());
            assert!(!e.fireworks[0].left_owner);
            if dismount {
                e.leave_vehicle(id, cart).unwrap();
                ctx.players[0].passenger = false;
                ctx.players[0].pos += DVec3::X;
            }
            e.update_fireworks(&world, &ctx, &Default::default(), &mut Vec::new());
            assert_eq!(e.fireworks.is_empty(), dismount);
        }
    }

    #[test]
    fn a_rocket_passes_through_its_mount_but_not_an_unrelated_rider() {
        let world = Grid::flat(0);
        let mut e = Entities::new(2);
        let at = DVec3::new(0.5, 14.0, 0.5);
        let id = PlayerId::HOST;
        e.spawn(MobKind::Cow, at);
        e.spawn(MobKind::Cow, at);
        e.ensure_mob_ids();
        // A /ride seat, above a cow in a separate minecart.
        e.mobs[0].player_passenger = Some(id);
        let seat = e.mount_seat(MOB_VEHICLE | e.mobs[0].uid, id).unwrap();
        let ctx = Ctx::overworld(vec![Target { passenger: true, ..Target::new(id, seat, true) }], 1.0);
        let cart = e.spawn_cart(CartKind::Rideable, at - DVec3::Y * 2.4);
        e.mobs[1].riding = Some(cart);
        e.mobs[1].pos = e.minecarts[0].mob_seat(0, &e.mobs[1]);
        e.shoot_firework(&Stack::new(fw::FIREWORK_ROCKET, 1), ctx.players[0].eye(), DVec3::NEG_Y, id);
        let mut events = Vec::new();
        e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
        assert_eq!(e.fireworks.len(), 1, "the shot passes through its own mount");
        assert!(!e.fireworks[0].left_owner);
        e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
        assert!(e.fireworks.is_empty());
        assert!(events.iter().any(|e| matches!(e, EntityEvent::FireworkBurst { .. })));
    }

    /// Java 26.4.1 Projectile.checkLeftOwner and FireworkRocketEntity.onHitEntity.
    /// A slow rocket stays safe through launch but can hit on its way back.
    #[test]
    fn a_rocket_can_hit_its_owner_only_after_leaving_them() {
        let world = Grid::flat(10);
        let feet = DVec3::new(0.5, 10.0, 0.5);
        let id = PlayerId(7);
        let ctx = super::super::Ctx::overworld(vec![super::super::Target::new(id, feet, true)], 1.0);
        let stack = fw::rocket(fw::Fireworks { flight: 3, explosions: vec![fw::Explosion::default_small_ball()] }, 1);
        let mut e = Entities::new(1);
        let mut events = Vec::new();
        let mut tick = |e: &mut Entities| e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
        let rocket = Rocket::shot(feet + DVec3::Y, &stack, Some(id), DVec3::X, 0.1, 0.0, &mut e.rng);
        let launch = rocket.save().unwrap();
        assert!(launch.get("left_owner").is_none());
        e.fireworks.push(Rocket::load(&launch).unwrap());
        for _ in 0..17 {
            tick(&mut e);
            assert_eq!(e.fireworks.len(), 1, "the launch can take longer than two ticks");
        }
        // Turn back and save once it is inside the owner's launch area again.
        e.fireworks[0].vel = -DVec3::X * 0.5;
        tick(&mut e);
        tick(&mut e);
        let saved = e.fireworks[0].save().unwrap();
        assert_eq!(saved["left_owner"], true);
        e.fireworks[0] = Rocket::load(&saved).unwrap();
        tick(&mut e);
        assert!(e.fireworks.is_empty(), "the owner is now a valid collision target");
        assert!(events.iter().any(|e| matches!(e, EntityEvent::PlayerFirework { player, .. } if *player == id)));
    }

    #[test]
    fn a_rocket_checks_the_whole_move_before_leaving_its_mob_owner() {
        let world = Grid::flat(10);
        let feet = DVec3::new(0.5, 10.0, 0.5);
        let mut e = Entities::new(9);
        e.spawn(crate::entity::MobKind::Villager, feet);
        e.ensure_mob_ids();
        let stack = fw::rocket(fw::Fireworks { flight: 1, explosions: vec![] }, 1);
        let start = feet + DVec3::Y + DVec3::X * 2.0;
        let mut r = Rocket::shot(start, &stack, None, DVec3::NEG_X, 2.0, 0.0, &mut e.rng);
        r.shooter = Some(e.mobs[0].uid);
        e.fireworks.push(r);
        let ctx = super::super::Ctx::overworld(vec![], 1.0);
        let tick = |e: &mut Entities| e.update_fireworks(&world, &ctx, &Default::default(), &mut Vec::new());
        tick(&mut e);
        assert!(!e.fireworks[0].left_owner, "the movement still intersects the owner");
        tick(&mut e);
        tick(&mut e);
        assert!(e.fireworks[0].left_owner);
        e.fireworks[0].vel = DVec3::X * 4.0;
        tick(&mut e);
        assert!(e.fireworks.is_empty());
    }

    #[test]
    fn lifetimes_and_damage_follow_java() {
        assert_eq!(lifetime(1, 0, 0), 20);
        assert_eq!(lifetime(3, 5, 6), 51);
        assert_eq!(burst_damage(0, 0.0), None);
        assert_eq!(burst_damage(1, 0.0), Some(7.0));
        assert_eq!(burst_damage(3, 0.0), Some(11.0));
        assert!((burst_damage(1, 3.75).unwrap() - 3.5).abs() < 1e-5);
        assert_eq!(burst_damage(2, 5.5), None);
    }

    /// v1.0 gap Track 4c: a rocket with a star that bursts within five
    /// blocks of a dragon's feet, in sight of them, hurts it through its
    /// body (`fireworks` is `#is_explosion`); one bursting by its head, far
    /// from its feet, doesn't.
    #[test]
    fn a_firework_blast_reaches_the_dragon_from_its_feet() {
        let ctx = super::super::Ctx::overworld(Vec::new(), 1.0);
        let stack = fw::rocket(fw::Fireworks { flight: 1, explosions: vec![fw::Explosion::default_small_ball()] }, 1);
        let world = Grid::flat(10);
        for (offset, hurt) in [(DVec3::new(-2.0, 0.5, 0.0), true), (DVec3::new(0.0, 0.5, -9.0), false)] {
            let mut e = Entities::new(1);
            e.wild_dragons.spawn(DVec3::new(0.5, 40.0, 0.5), 0.0);
            let feet = e.wild_dragons.dragons[0].dragon.pos;
            let mut r = Rocket::new(feet + offset, &stack, Some(crate::entity::PlayerId::HOST), &mut Rng::new(2));
            r.life = r.lifetime;
            e.fireworks.push(r);
            let mut events = Vec::new();
            let boss = super::super::dragon::Boxes::new(None, &e.wild_dragons, &e.crystals);
            e.update_fireworks(&world, &ctx, &boss, &mut events);
            assert!(e.fireworks.is_empty());
            let struck = events.iter().any(|ev| matches!(ev, EntityEvent::DragonStruck { blow, .. } if blow.explosion));
            assert_eq!(struck, hurt, "{offset}");
            e.apply_dragon_hits(&mut events);
            let lost = super::super::dragon::MAX_HEALTH - e.wild_dragons.dragons[0].dragon.health;
            assert_eq!(lost > 0.0, hurt, "{offset}: {lost}");
        }
    }

    #[test]
    fn free_rockets_climb_and_speed_up() {
        let mut rng = Rng::new(3);
        let mut r = Rocket::new(DVec3::new(0.5, 11.0, 0.5), &Stack::new(fw::FIREWORK_ROCKET, 1), None, &mut rng);
        assert!(r.vel.y == LAUNCH_SPEED && r.vel.x.abs() <= LAUNCH_DRIFT);
        assert!((20..=31).contains(&r.lifetime));
        let world = Grid::flat(10);
        let mut e = Entities::new(1);
        e.fireworks.push(r);
        let ctx = super::super::Ctx::overworld(Vec::new(), 1.0);
        let mut events = Vec::new();
        for _ in 0..5 {
            e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
        }
        r = e.fireworks[0];
        // Five ticks of +0.04: 0.05 + 0.2.
        assert!((r.vel.y - 0.25).abs() < 1e-9, "{}", r.vel.y);
        assert!(events.iter().any(|ev| matches!(ev, EntityEvent::Sound { sound: MobSound::Flight(Cue::Launch), .. })));
        for _ in 0..40 {
            e.update_fireworks(&world, &ctx, &Default::default(), &mut events);
        }
        assert!(e.fireworks.is_empty(), "burst once its lifetime ran out");
        assert!(events.iter().any(|ev| matches!(ev, EntityEvent::FireworkBurst { .. })));
    }
}
