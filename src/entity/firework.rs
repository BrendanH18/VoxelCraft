//! Java 26.3 `FireworkRocketEntity` (v0.16 Track B): rockets launched from
//! a block, fired from crossbows and dispensers (`shotAtAngle`), and held by
//! a gliding player for a boost.
//!
//! A free rocket speeds up 1.15 times horizontally and 0.04 upward each
//! tick unless it was shot at an angle (then it flies straight, without
//! gravity); it lives `10 * (1 + flight) + rand(6) + rand(7)` ticks, then
//! bursts. Hitting a mob or player bursts it at once; hitting a block does
//! only when it carries stars. A burst with stars hurts the holder by
//! `5 + 2 * stars` and every other living thing within five blocks it can
//! see by that times `sqrt((5 - distance) / 5)` (`fireworks`, an explosion
//! type). A saved rocket keeps its owner and remaining flight.

use glam::{DVec3, Vec3};

use super::projectile::{OwnerGroup, ProjectileVehicles};
use super::{Entities, EntityEvent, MobSound, PlayerId, Rng, trident::Owner};
use crate::content::fireworks::{self as fw, Cue};
use crate::inventory::Stack;
use crate::inventory::components::{Payload, StackPayload};
use crate::physics::{BlockSource, Shape};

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
}

/// The first entity box the segment `from..to` passes through. A cart or
/// boat stops a rocket too, without a living target for the hit event.
fn first_hit(
    from: DVec3,
    to: DVec3,
    mobs: &[super::Mob],
    players: &[super::Target],
    skip: &OwnerGroup<'_>,
) -> Option<(f64, Option<Owner>)> {
    let dir = to - from;
    let grow = DVec3::splat(SHAPE.half_width);
    let mut best = None;
    let mut consider = |min: DVec3, max: DVec3, who| {
        if let Some(t) = crate::physics::ray_aabb(from, dir, min - grow, max + grow)
            && t <= 1.0
            && best.is_none_or(|(b, _)| t < b)
        {
            best = Some((t, who));
        }
    };
    for m in mobs.iter().filter(|m| m.alive() && !skip.contains(Owner::Mob(m.uid))) {
        let (min, max) = m.aabb();
        consider(min, max, Some(Owner::Mob(m.uid)));
    }
    for p in players.iter().filter(|p| p.alive && !p.spectator && !skip.contains(Owner::Player(p.id))) {
        let (min, max) = p.shape.aabb(p.pos);
        consider(min, max, Some(Owner::Player(p.id)));
    }
    for (_, min, max) in skip.hittable_carts() {
        consider(min, max, None);
    }
    best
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
        let mut rockets = std::mem::take(&mut self.fireworks);
        let check_owners = rockets.iter().any(|r| !r.left_owner && (r.owner.is_some() || r.shooter.is_some()));
        let vehicles = ProjectileVehicles::new(&self.mobs, &self.minecarts, check_owners);
        rockets.retain_mut(|r| {
            r.previous_pos = r.pos;
            // FireworkRocketEntity.tick calls Projectile.tick before it
            // changes speed. A slow launch can overlap the owner for many ticks.
            let owner = super::projectile::owner_of(r.owner, r.shooter);
            let mut group = vehicles.group(owner.filter(|_| !r.left_owner), &ctx.players);
            if !r.left_owner {
                r.left_owner = group.check_left_owner(SHAPE.aabb(r.pos), r.vel, &self.mobs, &ctx.players);
            }
            let mut burst = false;
            if let Some(holder) = r.attached {
                // `isAttachedToEntity`: follow the holder and push it along
                // while it glides.
                if let Some(t) = ctx.players.iter().find(|t| t.id == holder && t.alive) {
                    if t.fall_flying {
                        events.push(EntityEvent::RocketBoost { player: holder });
                    }
                    r.vel = t.pos - r.pos;
                    r.pos = t.pos;
                }
            } else {
                if !r.shot_at_angle {
                    let h = if r.horizontal_collision { 1.0 } else { HORIZONTAL_ACCELERATION };
                    r.vel = DVec3::new(r.vel.x * h, r.vel.y + VERTICAL_ACCELERATION, r.vel.z * h);
                }
                let movement = r.vel;
                // v1.0 gap Track 4c: an End crystal or a dragon part stops it
                // too (`onHitEntity` explodes; its blast reaches only the
                // living, so a crystal stands).
                let entity_hit = first_hit(r.pos, r.pos + movement, &self.mobs, &ctx.players, &group)
                    .map(|(_, who)| who)
                    .or_else(|| boss.raycast(r.pos, movement, 1.0, true).map(|_| None));
                let (mut pos, mut vel) = (r.pos, movement);
                let hit = crate::physics::move_box(world, &mut pos, &mut vel, movement, SHAPE);
                let block_hit = hit.on_ground || hit.ceiling || hit.horizontal;
                r.horizontal_collision = hit.horizontal;
                // v1.0 gap Track 8d: `applyEffectsFromBlocks` along the
                // move, then `baseTick`'s burn.
                super::projectile::tick_fire(&mut r.fire, world, r.pos, pos, SHAPE.half_width, SHAPE.height);
                // A burning rocket's `onHitBlock` lights a candle or
                // campfire or primes TNT (`onProjectileHit`); v1.0 R2: any
                // rocket, an impact projectile, breaks a chorus flower or a
                // decorated pot.
                let mut block_cell = None;
                if block_hit {
                    let toward = if hit.on_ground {
                        -DVec3::Y * 0.05
                    } else if hit.ceiling {
                        DVec3::Y * (SHAPE.height + 0.05)
                    } else {
                        movement.with_y(0.0).normalize_or_zero() * (SHAPE.half_width + 0.05)
                    };
                    let cell = (pos + toward).floor().as_ivec3();
                    block_cell = Some(cell);
                    if r.burning() || world.block(cell).is_some_and(super::projectile::breaks_on_impact) {
                        events.push(super::projectile::block_hit(
                            cell,
                            pos,
                            r.burning(),
                            r.shooter.is_some(),
                            owner,
                            crate::datapack::game_tags::impact_projectile("firework_rocket", true),
                        ));
                    }
                }
                r.pos = pos;
                // `setDeltaMovement(movement)`: the move doesn't slow it.
                r.vel = movement;
                if entity_hit.is_some() || (block_hit && !r.explosions().is_empty()) {
                    burst = true;
                    // v1.13 Track 5: `projectile.hit`, for a hit that ends it.
                    self.sculk.flies("firework_rocket", Default::default());
                    let cell = block_cell.filter(|_| entity_hit.is_none());
                    let block = cell.and_then(|c| Some((c, world.block(c)?)));
                    let source = super::sculk_events::Sculk::projectile_source(r.owner, r.shooter);
                    self.sculk.tell_hit(r.pos, block, entity_hit.flatten(), source);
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
            if burst || r.life > r.lifetime {
                self.burst_firework(r, world, ctx, boss, events);
                return false;
            }
            true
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
        self.sculk.post(r.pos, crate::world::vibration::GameEvent::Explode, source, None);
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
            (0..2).any(|step| super::clear_line(world, r.pos, pos + DVec3::Y * (height * 0.5 * f64::from(step))))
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
    use crate::entity::{Ctx, MobKind, Target, minecart::CartKind, mounts::MOB_VEHICLE};
    use crate::physics::test_util::Grid;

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
                first_hit(at - DVec3::X * 2.5, at + DVec3::X * 2.5, &e.mobs, &ctx.players, group)
            };
            // At each of these points only that member intersects the expanded box.
            for at in [mount, side, rear] {
                assert!(!group.check_left_owner(SHAPE.aabb(at), DVec3::ZERO, &e.mobs, &ctx.players));
            }
            assert!(hit(rear, &group).is_none(), "the living rider is still protected");
            assert!(group.check_left_owner(SHAPE.aabb(rear + DVec3::Y * 4.0), DVec3::ZERO, &e.mobs, &ctx.players));
            assert!(hit(mount, &group).is_none());
            assert!(hit(side, &group).is_none());
            assert!(matches!(hit(rear, &group), Some((_, Some(Owner::Player(PlayerId(2)))))));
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
