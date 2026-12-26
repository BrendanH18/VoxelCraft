//! Thrown ender pearls, like Java's: they fly at 1.5 blocks a tick under
//! gravity and drag, and where they hit a block or a mob their thrower
//! teleports there, taking 5 damage.

use glam::DVec3;

use crate::inventory::Stack;
use crate::item::Item;

use super::projectile_tick::ProjectileTick;
use super::{EntityEvent, PlayerId, Rng};

/// Launch speed (Java's 1.5 blocks a tick).
pub const SPEED: f64 = 30.0;
/// Seconds before the same player can throw another (Java's 20 ticks).
pub const COOLDOWN: f32 = 1.0;
/// Damage the thrower takes on landing.
pub const DAMAGE: f32 = 5.0;
/// Blocks per second squared (Java's 0.03 per tick²).
const GRAVITY: f64 = 12.0;
/// Longest move per collision check (blocks).
const STEP: f64 = 0.2;
/// Seconds of flight before a pearl that never lands is dropped.
const MAX_FLIGHT: f32 = 60.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pearl {
    /// A pearl made by a command can have no owner. It grants no tickets
    /// and teleports nobody when it lands.
    pub owner: Option<PlayerId>,
    pub pos: DVec3,
    /// Position at the start of the last simulation step, for rendering.
    pub previous_pos: DVec3,
    pub vel: DVec3,
    age: f32,
    /// v1.0 gap Track 8d: `remainingFireTicks` (it applies block effects,
    /// `ThrowableProjectile.tick`). Saved (v1.0 gap Track 8e), as Java's `Fire`.
    fire: u16,
    /// v1.0 final F11: `ThrownEnderpearl.ticketTimer` and the Java chunk it
    /// was in when its last tick began (neither is saved, as in Java).
    ticket_timer: i32,
    ticket_chunk: Option<glam::IVec2>,
    /// v1.0 second gap round R8b: ticks until it can use a portal again
    /// (`Entity.portalCooldown`), saved as Java's `PortalCooldown`.
    pub portal_cooldown: u16,
    pub identity: super::objects::Identity,
    /// v1.14 Track 19: the stack thrown, where it is more than a pearl
    /// ([`super::brew::kept`]). Saved as `item`, only then.
    pub(crate) own: Option<Stack>,
}

impl Pearl {
    /// v1.14 Track 19: thrown from `stack`.
    pub(super) fn of(mut self, stack: &Stack) -> Self {
        self.own = super::brew::kept(stack, Stack::new(Item::ENDER_PEARL, 1));
        self
    }

    /// v1.14 Track 19: the stack it is drawn as (`getItem`).
    pub(crate) fn shown(&self) -> Stack {
        self.own.unwrap_or_else(|| Stack::new(Item::ENDER_PEARL, 1))
    }

    /// v1.14 Track 19: `Entity.tickCount`, for how it is drawn.
    pub(super) fn ticks(&self) -> u32 {
        (self.age * 20.0).round() as u32
    }

    /// v1.14 Track 19: a guest's copy, `ticks` old.
    pub(super) fn set_ticks(&mut self, ticks: u32) {
        self.age = ticks as f32 / 20.0;
    }

    /// v1.0 final F11: the end of `ThrownEnderpearl.tick`: the chunk to
    /// (re)place its owner's `ENDER_PEARL` ticket at
    /// (`registerAndUpdateEnderPearlTicket`, radius 2, which also resets
    /// its level's `emptyTime`) when its timer runs out (every 39 ticks
    /// after the first) or it has moved into another chunk.
    pub fn ticket(&mut self) -> Option<glam::IVec2> {
        self.owner?;
        let chunk = crate::world::tickets::chunk_of(self.pos.x.floor() as i32, self.pos.z.floor() as i32);
        let before = self.ticket_chunk.replace(chunk);
        self.ticket_timer -= 1;
        if self.ticket_timer <= 0 || before.is_some_and(|b| b != chunk) {
            self.ticket_timer = (crate::world::tickets::TicketKind::EnderPearl.timeout() - 1) as i32;
            return Some(chunk);
        }
        None
    }

    /// v1.0 gap Track 8e: the saved copy, with its fire. v1.0 gap Track
    /// 8f: kept with its owner's player data, as Java's
    /// `ServerPlayer.saveEnderPearls` keeps it.
    pub fn save(&self) -> serde_json::Value {
        use super::saved_projectiles::v3;
        let mut v = serde_json::json!({
            "owner": self.owner.map(|id| id.0),
            "pos": v3(self.pos),
            "motion": v3(self.vel),
            "age": self.age,
            "fire": self.fire,
            "portal_cooldown": self.portal_cooldown,
        });
        if self.identity != Default::default() {
            v["identity"] = self.identity.save();
        }
        super::brew::save(self.own, &mut v);
        v
    }

    pub fn load(v: &serde_json::Value) -> Option<Self> {
        use super::saved_projectiles as s;
        let pos = s::read_v3(&v["pos"])?;
        Some(Self {
            owner: match v.get("owner")? {
                serde_json::Value::Null => None,
                id => Some(PlayerId(u32::try_from(id.as_u64()?).ok()?)),
            },
            pos,
            previous_pos: pos,
            vel: s::read_v3(&v["motion"]).unwrap_or(DVec3::ZERO),
            age: s::read_f32(v, "age", 0.0).clamp(0.0, MAX_FLIGHT),
            fire: s::read_fire(v),
            ticket_timer: 0,
            ticket_chunk: None,
            identity: super::objects::Identity::load(&v["identity"]),
            portal_cooldown: super::portal_travel::saved_cooldown(&v["portal_cooldown"]),
            own: super::brew::saved(v),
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
    pub(super) fn replica(pos: DVec3, previous_pos: DVec3) -> Self {
        Self { previous_pos, ..Self::unowned(pos) }
    }

    pub(super) fn unowned(pos: DVec3) -> Self {
        Self {
            owner: None,
            pos,
            previous_pos: pos,
            vel: DVec3::ZERO,
            age: 0.0,
            fire: 0,
            ticket_timer: 0,
            ticket_chunk: None,
            identity: Default::default(),
            portal_cooldown: 0,
            own: None,
        }
    }

    /// Thrown from `eye` along `dir`, carrying the thrower's velocity
    /// `carry`, with Java's slight random spread.
    pub fn thrown(owner: PlayerId, eye: DVec3, dir: DVec3, carry: DVec3, rng: &mut Rng) -> Self {
        let mut spread = || rng.range(-1.0, 1.0) as f64 * 0.0075 * 1.7;
        let aim = dir.normalize_or(DVec3::X) + DVec3::new(spread(), spread(), spread());
        let pos = eye - DVec3::Y * 0.1;
        Self {
            owner: Some(owner),
            pos,
            previous_pos: pos,
            vel: aim.normalize() * SPEED + carry,
            age: 0.0,
            fire: 0,
            ticket_timer: 0,
            ticket_chunk: None,
            identity: Default::default(),
            portal_cooldown: 0,
            own: None,
        }
    }

    /// Moves the pearl; returns `false` once it has landed (pushing a
    /// [`EntityEvent::PearlLanded`]) or is lost.
    pub(super) fn update<W: super::MobWorld + ?Sized>(
        &mut self,
        tick: &mut ProjectileTick<'_, W>,
        gateways: &mut super::dragon::gateway::Gateways,
    ) -> bool {
        let (dt, world, mobs, rng, events, boss) =
            (tick.dt, tick.world, &mut *tick.mobs, &mut *tick.rng, &mut *tick.events, tick.boss);
        // `oldPosition()`: where it was when this tick began.
        let start = self.pos;
        self.age += dt as f32;
        let ticks = dt * 20.0;
        let water = world.block(self.pos.floor().as_ivec3()).is_some_and(|b| b.holds_water());
        self.vel *= if water { 0.8f64 } else { 0.99 }.powf(ticks);
        if !self.identity.no_gravity() {
            self.vel.y -= GRAVITY * dt;
        }
        let delta = self.vel * dt;
        super::projectile::tick_fire(&mut self.fire, world, self.pos, self.pos + delta, 0.125, 0.25);
        // v1.0 R15b (ENV-01a): bubble columns along the move, with
        // `Entity`'s caps (`ThrownEnderpearl` overrides `Projectile`'s).
        let to = self.pos + delta;
        if let Some(dy) = super::projectile::bubble_columns(world, self.pos, to, 0.125, 0.25, self.vel.y / 20.0, true) {
            self.vel.y = dy * 20.0;
        }
        // v1.2 Track 4 (PLY-02c): and honey's side.
        if let Some(slide) = super::projectile::honey(world, to, 0.125, 0.25, self.vel / 20.0) {
            self.vel = slide * 20.0;
        }
        let steps = (delta.length() / STEP).ceil().max(1.0) as u32;
        for _ in 0..steps {
            let next = self.pos + delta / steps as f64;
            let cell = next.floor().as_ivec3();
            // The game takes the thrower through directly. A gateway
            // cooling down or without a destination lets the pearl fly on.
            if let Some(owner) = self.owner
                && world.block(cell) == Some(crate::world::block::Block::END_GATEWAY)
                && gateways.try_trigger(cell)
                && gateways.leads(world, cell)
            {
                events.push(EntityEvent::PearlGateway { owner, cell, pos: self.pos });
                return false;
            }
            if world.block(cell).is_some_and(|b| b.stops_flight()) {
                events.push(super::projectile::block_hit(
                    cell,
                    self.pos,
                    self.burning(),
                    false,
                    self.owner.map(super::trident::Owner::Player),
                    crate::datapack::game_tags::impact_projectile("ender_pearl", false),
                ));
                // Land just outside the block it hit.
                if let Some(owner) = self.owner {
                    events.push(EntityEvent::PearlLanded { owner, pos: self.pos });
                }
                return false;
            }
            // v1.1 Track 6 (AUT-01b): an entity hit's `projectile_land`
            // is at the hit location, where this step met the box.
            let prev = self.pos;
            let at = |(min, max): (DVec3, DVec3)| {
                super::projectile::landed(super::projectile::hit_location(prev, next, min, max))
            };
            self.pos = next;
            if let Some(mob) = mobs.iter_mut().find(|m| {
                let (min, max) = m.aabb();
                m.alive() && next.cmpge(min).all() && next.cmple(max).all()
            }) {
                events.push(at(mob.aabb()).on_mob(mob));
                // Java's pearl hit deals no damage but still knocks back.
                let push = DVec3::new(self.vel.x, 0.0, self.vel.z).normalize_or_zero() * 2.0 + DVec3::Y * 2.0;
                mob.expect_hit("thrown", self.owner.map(super::trident::Owner::Player));
                mob.damage(0.0, Some(push), rng);
                if let Some(owner) = self.owner {
                    events.push(EntityEvent::PearlLanded { owner, pos: mob.pos });
                }
                return false;
            }
            // v1.0 gap Track 4c: an End crystal (`hurt(thrown, 0)` breaks
            // it) or a dragon part (it refuses so little). Either way the
            // thrower goes to where the pearl was when the tick began
            // (`ThrownEnderpearl.onHit` teleports to `oldPosition()`).
            if let Some(struck) = boss.hit_at(next, true) {
                events.push(boss.box_of(struck).map_or_else(|| super::projectile::landed(next), at).on_boss(struck));
                if !struck.is_dragon() {
                    let blow = super::dragon::Blow::thrown(self.owner.is_some());
                    events.push(EntityEvent::DragonStruck { hit: struck, blow, by: self.owner });
                }
                if let Some(owner) = self.owner {
                    events.push(EntityEvent::PearlLanded { owner, pos: start });
                }
                return false;
            }
        }
        self.age < MAX_FLIGHT && !crate::physics::below_world(world, self.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Ctx, Mob, MobKind, Target, projectile_tick::ProjectileTick};
    use crate::physics::test_util::Grid;
    use crate::world::block::Block;
    use glam::IVec3;

    fn ctx(players: Vec<Target>) -> Ctx {
        Ctx {
            players,
            daylight: 1.0,
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            spawning: false,
            raining: false,
            dimension: crate::world::terrain::Dimension::Overworld,
        }
    }

    fn fly(pearl: &mut Pearl, world: &Grid, mobs: &mut [Mob]) -> Option<(PlayerId, DVec3)> {
        let mut rng = Rng::new(1);
        let mut events = Vec::new();
        for _ in 0..400 {
            if !pearl.update(
                &mut ProjectileTick::at(world, &ctx(vec![]), mobs, &Default::default(), &mut rng, &mut events),
                &mut Default::default(),
            ) {
                break;
            }
        }
        events.iter().find_map(|e| match *e {
            EntityEvent::PearlLanded { owner, pos } => Some((owner, pos)),
            _ => None,
        })
    }

    #[test]
    fn pearls_arc_onto_the_ground_like_java() {
        let world = Grid::flat(10);
        let mut rng = Rng::new(2);
        // Thrown 45° up from eye height over flat ground, Java's pearl
        // (1.5 blocks a tick, 0.99 drag, 0.03 gravity) lands about 50 away.
        let dir = DVec3::new(1.0, 1.0, 0.0).normalize();
        let mut pearl = Pearl::thrown(PlayerId(3), DVec3::new(0.5, 11.62, 0.5), dir, DVec3::ZERO, &mut rng);
        let (owner, pos) = fly(&mut pearl, &world, &mut []).expect("lands");
        assert_eq!(owner, PlayerId(3));
        assert!((45.0..56.0).contains(&pos.x), "landed at {pos}");
        assert!((pos.y - 10.0).abs() < 0.5, "on the ground: {pos}");
    }

    #[test]
    fn pearls_stop_at_walls_and_mobs() {
        let mut world = Grid::flat(10);
        for y in 10..20 {
            world.set(IVec3::new(6, y, 0), Block::STONE);
        }
        let mut rng = Rng::new(3);
        let mut pearl = Pearl::thrown(PlayerId::HOST, DVec3::new(0.5, 11.6, 0.5), DVec3::X, DVec3::ZERO, &mut rng);
        let (_, pos) = fly(&mut pearl, &world, &mut []).unwrap();
        assert!(pos.x < 6.0 && pos.x > 5.0, "just short of the wall: {pos}");

        let world = Grid::flat(10);
        let mut mobs = [Mob::new(MobKind::Zombie, DVec3::new(4.5, 10.0, 0.5), 0.0)];
        let mut pearl = Pearl::thrown(PlayerId::HOST, DVec3::new(0.5, 11.0, 0.5), DVec3::X, DVec3::ZERO, &mut rng);
        let (_, pos) = fly(&mut pearl, &world, &mut mobs).unwrap();
        assert!(pos.distance(mobs[0].pos) < 1e-6, "lands on the mob");
        assert_eq!(mobs[0].health, MobKind::Zombie.max_health(), "unhurt");
    }
}
