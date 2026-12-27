//! Blaze fireballs, like Java's small fireballs: they speed up along their
//! heading toward 1.9 blocks a tick, set a target they hurt alight for
//! 5 s, and light a fire where they hit a block.

use glam::{DVec3, IVec3, Vec3};

use super::projectile::{OwnerGroup, ProjectileVehicles};
use super::{Ctx, EntityEvent, trident::Owner};
use crate::physics::BlockSource;

/// Damage to the target hit by a blaze fireball, and seconds they burn.
pub const DAMAGE: f32 = 5.0;
/// v1.0 final F8: a ghast fireball's direct hit (`LargeFireball.onHitEntity`).
pub const LARGE_HIT: f32 = 6.0;
pub const BURN: f32 = 5.0;
/// Ghast fireballs explode with this power (Java's large fireball).
pub const GHAST_POWER: f32 = 1.0;
/// Top speed in blocks per second (Java's 0.1 per tick acceleration with
/// 0.95 inertia), and the speed at launch. Ghast fireballs stay slower
/// so a player can punch them back.
const TOP_SPEED: f64 = 38.0;
const LARGE_TOP_SPEED: f64 = 16.0;
const LAUNCH_SPEED: f64 = 2.0;
/// Longest move per ghast fireball collision check (blocks).
const STEP: f64 = 0.2;
const LIFETIME: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fireball {
    pub pos: DVec3,
    /// Position at the start of the last simulation step, for rendering.
    pub previous_pos: DVec3,
    pub(super) vel: DVec3,
    /// Unit heading it accelerates along.
    dir: DVec3,
    age: f32,
    /// Ghast fireball: explodes and can be deflected.
    pub large: bool,
    /// `LargeFireball.ExplosionPower`, in blocks.
    pub power: u8,
    /// A command or a deflection can change the acceleration.
    pub acceleration: Option<f64>,
    /// Launched shots time out even if a deflection changes their acceleration.
    /// A summoned fireball can wait indefinitely.
    expires: bool,
    /// A player punched this fireball, so the blast counts as their kill.
    deflected: bool,
    /// v1.0 gap Track 8e: its owner (`Projectile.owner`): the blaze or ghast
    /// that shot it, the player who punched it back (`deflect` hands it to
    /// them), none from a dispenser. TNT it primes or sets off names them.
    pub owner: Option<Owner>,
    /// A small fireball must clear the shooter and their whole riding group.
    left_owner: bool,
    /// The last mob to turn it back (`Projectile.lastDeflectedBy`), not saved.
    deflector: Option<u32>,
    /// The mob this fireball just hit, by index; taken by the caller.
    pub(super) struck: Option<usize>,
    /// v1.0 second gap round R8b: ticks until it can use a portal again
    /// (`Entity.portalCooldown`), saved as Java's `PortalCooldown`.
    pub portal_cooldown: u16,
    pub identity: super::objects::Identity,
    /// Optional display stack (`Fireball.Item`). It never changes the blast.
    pub(crate) own: Option<crate::inventory::Stack>,
    /// What a spectator watching it knows it by ([`super::targets::Watch`]).
    /// Not saved.
    pub(super) watch: u32,
}

/// One hit for the entire small-fireball move, in travel order.
enum SmallHit<'a> {
    Player(&'a super::Target),
    Cart(u32),
    Mob(usize),
    Boss(super::dragon::Hit),
    Block { cell: IVec3, normal: IVec3 },
}

impl Fireball {
    pub(crate) fn shown(&self) -> crate::inventory::Stack {
        self.own.unwrap_or_else(|| crate::inventory::Stack::new(crate::item::Item::FIRE_CHARGE, 1))
    }

    /// v1.0 gap Track 8e: the level file's copy. A fireball is always on
    /// fire (`shouldBurn`), so its `Fire` is not kept.
    pub(super) fn save(&self) -> serde_json::Value {
        use super::saved_projectiles::{owner_json, v3};
        let mut data = serde_json::json!({
            "pos": v3(self.pos),
            "motion": v3(self.vel),
            "dir": v3(self.dir),
            "age": self.age,
            "large": self.large,
            "power": self.power,
            "acceleration": self.acceleration,
            "deflected": self.deflected,
            "owner": owner_json(self.owner),
            "identity": self.identity.save(),
            "portal_cooldown": self.portal_cooldown,
        });
        if self.left_owner {
            data["left_owner"] = true.into();
        }
        if self.expires && self.acceleration.is_some() {
            data["expires"] = true.into();
        }
        super::brew::save(self.own, &mut data);
        data
    }

    pub(super) fn load(v: &serde_json::Value) -> Option<Self> {
        use super::saved_projectiles as s;
        let pos = s::read_v3(&v["pos"])?;
        let acceleration = v["acceleration"].as_f64().filter(|a| a.is_finite()).map(|a| a.clamp(-10., 10.));
        Some(Self {
            pos,
            previous_pos: pos,
            vel: s::read_v3(&v["motion"]).unwrap_or(DVec3::ZERO),
            dir: s::read_v3(&v["dir"]).unwrap_or(DVec3::X).normalize_or_zero(),
            age: s::read_f32(v, "age", 0.0).clamp(0.0, LIFETIME),
            large: v["large"].as_bool().unwrap_or(false),
            power: v["power"].as_u64().unwrap_or(1).min(127) as u8,
            acceleration,
            expires: v["expires"].as_bool().unwrap_or(acceleration.is_none()),
            deflected: v["deflected"].as_bool().unwrap_or(false),
            owner: s::read_owner(&v["owner"]),
            left_owner: v["left_owner"].as_bool().unwrap_or(false),
            deflector: None,
            struck: None,
            identity: super::objects::Identity::load(&v["identity"]),
            own: super::brew::saved(v),
            portal_cooldown: super::portal_travel::saved_cooldown(&v["portal_cooldown"]),
            watch: super::targets::next_watch(),
        })
    }

    /// A LAN client's copy: drawn only, never simulated.
    pub(super) fn replica(pos: DVec3, previous_pos: DVec3, large: bool) -> Self {
        Self { previous_pos, large, ..Self::new(pos, DVec3::X) }
    }

    /// Launches from `from` with a normalized heading, falling back to +X for zero.
    pub fn new(from: DVec3, dir: DVec3) -> Self {
        let dir = dir.normalize_or(DVec3::X);
        Self {
            pos: from,
            previous_pos: from,
            vel: dir * LAUNCH_SPEED,
            dir,
            age: 0.0,
            large: false,
            power: 1,
            acceleration: None,
            expires: true,
            deflected: false,
            owner: None,
            left_owner: false,
            deflector: None,
            struck: None,
            identity: Default::default(),
            own: None,
            portal_cooldown: 0,
            watch: super::targets::next_watch(),
        }
    }

    /// A ghast's explosive fireball.
    pub fn large(from: DVec3, dir: DVec3) -> Self {
        Self { large: true, ..Self::new(from, dir) }
    }

    pub(super) fn stationary(feet: DVec3, large: bool) -> Self {
        let mut f = Self {
            large,
            vel: DVec3::ZERO,
            dir: DVec3::ZERO,
            acceleration: Some(0.1),
            expires: false,
            ..Self::new(feet, DVec3::X)
        };
        f.pos.y += f.size() * 0.5;
        f.previous_pos = f.pos;
        f
    }

    pub(super) fn set_motion(&mut self, motion: DVec3) {
        self.vel = motion * 20.;
        self.dir = motion.normalize_or_zero();
    }

    pub fn is_large(&self) -> bool {
        self.large
    }

    /// v1.0 gap Track 8d: the box (`EntityTypes`): a ghast's fireball is
    /// 1 block square, a blaze's 0.3125.
    pub fn size(&self) -> f64 {
        if self.large { 1.0 } else { 0.3125 }
    }

    /// Sends a ghast fireball back along the puncher's look direction; it
    /// is `by`'s now (`Projectile.deflect` sets the owner).
    pub fn deflect(&mut self, look: DVec3, by: super::PlayerId) {
        let dir = look.normalize_or(DVec3::X);
        self.dir = dir;
        self.vel = dir * 10.0;
        self.deflected = true;
        self.owner = Some(super::trident::Owner::Player(by));
        self.identity.origin_uuid = Default::default();
        self.age = 0.0;
    }

    pub(super) fn protected_owner(&self) -> Option<Owner> {
        self.owner.filter(|_| !self.large && !self.left_owner)
    }

    /// Java 26.4.1 BlockGetter.clip with COLLIDER and no fluid. Walk the
    /// crossed cells in order, including brief crossings at block corners.
    fn small_block_hit<W: BlockSource + ?Sized>(&self, world: &W, delta: DVec3) -> Option<(f64, IVec3, IVec3)> {
        if delta.length_squared() < 1e-7 {
            return None;
        }
        let mut cell = (self.pos - delta * 1e-7).floor().as_ivec3();
        let step = delta.signum().as_ivec3();
        let interval = delta.abs().recip();
        let mut next = DVec3::from_array(std::array::from_fn(|i| {
            if delta[i] == 0.0 {
                return f64::INFINITY;
            }
            let edge = f64::from(cell[i]) + if delta[i] > 0.0 { 1.0 } else { 0.0 };
            (edge - self.pos[i]) / delta[i]
        }));
        let context = crate::physics::CollisionContext::entity(self.pos.y - self.size() * 0.5, 0.0, false);
        let probe = self.pos + delta * 0.001;
        for _ in 0..(delta.abs().ceil().element_sum() + 4.0) as usize {
            let mut hit = None;
            if world.block(cell).is_some_and(|b| b != crate::world::block::Block::AIR) {
                crate::physics::cell_boxes_context(world, cell, Some(context), |min, max| {
                    // VoxelShape.clip handles a shot starting inside the
                    // shape at a point just along its motion.
                    if probe.cmpge(min).all() && probe.cmplt(max).all() {
                        let axis = (0..3).max_by(|&a, &b| delta[a].abs().total_cmp(&delta[b].abs())).unwrap();
                        let mut normal = IVec3::ZERO;
                        normal[axis] = -step[axis];
                        hit = Some((0.001, cell, normal));
                    } else if let Some((t, normal)) = crate::physics::ray_aabb_face(self.pos, delta, min, max)
                        && t > 0.0
                        && t < 1.0
                        && hit.is_none_or(|(best, ..)| t < best)
                    {
                        hit = Some((t, cell, normal));
                    }
                });
            }
            if hit.is_some() {
                return hit;
            }
            let axis = if next.x < next.y && next.x < next.z {
                0
            } else if next.y < next.z {
                1
            } else {
                2
            };
            if next[axis] > 1.0 {
                break;
            }
            cell[axis] += step[axis];
            next[axis] += interval[axis];
        }
        None
    }

    /// ProjectileUtil.getHitResult clips the move to the first block.
    /// All entity boxes grow by the same margin, from zero through tick
    /// two to 0.3 at tick eight. An entry exactly at the block loses.
    fn first_small_hit<'a, W: BlockSource + ?Sized>(
        &self,
        world: &W,
        ctx: &'a Ctx,
        mobs: &[super::Mob],
        group: &OwnerGroup<'_>,
        boss: &super::dragon::Boxes,
        delta: DVec3,
    ) -> Option<(f64, SmallHit<'a>)> {
        let mut nearest =
            self.small_block_hit(world, delta).map(|(t, cell, normal)| (t, SmallHit::Block { cell, normal }));
        let grow = DVec3::splat(f64::from((self.age - 0.1).clamp(0.0, 0.3)));
        let mut consider = |(min, max): (DVec3, DVec3), hit| {
            if let Some(t) = crate::physics::ray_aabb(self.pos, delta, min - grow, max + grow)
                && t > 0.0
                && t < nearest.as_ref().map_or(1.0, |(best, _)| *best)
            {
                nearest = Some((t, hit));
            }
        };
        for p in &ctx.players {
            if p.alive && !p.spectator && (p.targetable || p.invulnerable) && !group.contains(Owner::Player(p.id)) {
                consider(p.aabb(), SmallHit::Player(p));
            }
        }
        for (id, min, max) in group.hittable_carts() {
            consider((min, max), SmallHit::Cart(id));
        }
        for &(hit, min, max) in &boss.list {
            consider((min, max), SmallHit::Boss(hit));
        }
        for (i, m) in mobs.iter().enumerate() {
            if m.alive() && self.deflector != Some(m.uid) && !group.contains(Owner::Mob(m.uid)) {
                consider(m.aabb(), SmallHit::Mob(i));
            }
        }
        nearest
    }

    fn apply_small_hit(&mut self, hit: SmallHit<'_>, mobs: &[super::Mob], events: &mut Vec<EntityEvent>) -> bool {
        let landed = super::projectile::landed(self.pos);
        match hit {
            SmallHit::Player(p) => {
                events.push(landed.on_player(p.id));
                // Creative players consume the shot but refuse the damage and fire.
                if !p.invulnerable {
                    self.impact(Some(p), events);
                }
            }
            SmallHit::Cart(id) => {
                events.push(landed);
                events.push(EntityEvent::EntityShot {
                    struck: super::projectile::Struck::Cart(id),
                    pos: self.pos,
                    damage: DAMAGE,
                    burning: true,
                    arrow: false,
                    owner: None,
                    motion: self.vel / 20.0,
                });
            }
            SmallHit::Mob(i) => {
                let mob = &mobs[i];
                if super::breeze::deflects(mob.kind, false) {
                    self.vel *= -0.5;
                    self.dir = -self.dir;
                    self.acceleration = Some(self.acceleration.unwrap_or(0.1) * 0.5);
                    self.deflector = Some(mob.uid);
                    super::breeze::deflect_sound(mob.kind, mob.pos, events);
                    return true;
                }
                events.push(landed.on_mob(mob));
                self.struck = Some(i);
            }
            SmallHit::Boss(struck) => events.push(landed.on_boss(struck)),
            SmallHit::Block { cell, normal } => {
                // Projectile.onHitBlock first. Only SmallFireball.onHitBlock
                // lights a cell, on the outside of the struck face.
                let mob_owned = matches!(self.owner, Some(Owner::Mob(_)));
                events.push(EntityEvent::ProjectileBlockHit {
                    cell,
                    pos: self.pos,
                    normal,
                    arrow: false,
                    burning: true,
                    mob_owned,
                    by: self.owner,
                    impact: crate::datapack::game_tags::impact_projectile("small_fireball", true),
                });
                events.push(EntityEvent::IgniteBlock { cell: cell + normal, mob_owned });
            }
        }
        false
    }

    /// Moves the fireball; returns `false` once it has hit something or
    /// burnt out.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn update<W: BlockSource + ?Sized>(
        &mut self,
        dt: f64,
        world: &W,
        ctx: &Ctx,
        mobs: &[super::Mob],
        vehicles: &ProjectileVehicles,
        boss: &super::dragon::Boxes,
        events: &mut Vec<EntityEvent>,
    ) -> bool {
        // v1.9 Track 6: Java 26.4's `killIfTooHigh`: a ghast's fireball
        // explodes there (`LargeFireball.killFromHeight`), a blaze's is gone.
        if super::projectile::too_high(self.pos, ctx.dimension) {
            if self.large {
                self.impact(None, events);
            }
            return false;
        }
        self.age += dt as f32;
        let keep = 0.95f64.powf(dt * 20.0);
        let top = self.acceleration.map_or(if self.large { LARGE_TOP_SPEED } else { TOP_SPEED }, |a| a * 380.);
        self.vel = self.vel * keep + self.dir * top * (1.0 - keep);
        let movement = self.vel * dt;
        let start = self.pos;
        let size = self.size();
        let mut group = vehicles.group(self.protected_owner(), &ctx.players);
        if self.large {
            let steps = (movement.length() / STEP).ceil().max(1.0) as u32;
            for _ in 0..steps {
                let next = self.pos + movement / steps as f64;
                if world.block(next.floor().as_ivec3()).is_some_and(|b| b.stops_flight()) {
                    // v1.0 gap Track 8d: `Projectile.onHitBlock`'s
                    // `onProjectileHit` first; a fireball is always on fire
                    // (`AbstractHurtingProjectile.shouldBurn`), so it lights a
                    // candle or campfire or primes TNT.
                    let cell = next.floor().as_ivec3();
                    let mob_owned = matches!(self.owner, Some(super::trident::Owner::Mob(_)));
                    let impact = crate::datapack::game_tags::impact_projectile("fireball", true);
                    events.push(super::projectile::block_hit(cell, self.pos, true, mob_owned, self.owner, impact));
                    self.impact(None, events);
                    return false;
                }
                // v1.1 Track 6 (AUT-01b): an entity hit's `projectile_land`
                // is at the hit location, where this step met the box.
                let prev = self.pos;
                let at = |(min, max): (DVec3, DVec3)| {
                    super::projectile::landed(super::projectile::hit_location(prev, next, min, max))
                };
                self.pos = next;
                if let Some(hit) = ctx.players.iter().find(|t| t.targetable && t.contains(next)) {
                    events.push(at(hit.aabb()).on_player(hit.id));
                    self.impact(Some(hit), events);
                    return false;
                }
                // Creative players still trigger the blast.
                if let Some(t) =
                    ctx.players.iter().find(|t| t.invulnerable && t.alive && !t.spectator && t.contains(next))
                {
                    events.push(at(t.aabb()).on_player(t.id));
                    self.impact(None, events);
                    return false;
                }
                if let Some((_, min, max)) =
                    group.hittable_carts().find(|(_, min, max)| next.cmpge(*min).all() && next.cmple(*max).all())
                {
                    events.push(at((min, max)));
                    self.impact(None, events);
                    return false;
                }
                // v1.0 gap Track 4c: an End crystal or a dragon part. Both are
                // fire immune, so the direct hit (`DamageTypes.FIREBALL`, in
                // `#is_fire`) does nothing; a ghast's fireball explodes there
                // (and the blast hurts the dragon and breaks the crystal), a
                // blaze's is simply gone (`SmallFireball` sets no block alight
                // when it hits an entity).
                if let Some(struck) = boss.hit_at(next, true) {
                    events
                        .push(boss.box_of(struck).map_or_else(|| super::projectile::landed(next), at).on_boss(struck));
                    self.impact(None, events);
                    return false;
                }
                if let Some((i, m)) = mobs.iter().enumerate().find(|(_, m)| {
                    if !m.alive() {
                        return false;
                    }
                    let (min, max) = m.aabb();
                    next.cmpge(min).all() && next.cmple(max).all()
                }) {
                    events.push(at(m.aabb()).on_mob(m));
                    self.struck = Some(i);
                    self.impact(None, events);
                    return false;
                }
            }
        } else {
            let hit = self.first_small_hit(world, ctx, mobs, &group, boss, movement);
            self.pos += movement * hit.as_ref().map_or(1.0, |(t, _)| *t);
            // AbstractHurtingProjectile.tick checks LeftOwner after moving
            // to the hit point and before deflecting. The game stores the
            // fireball's centre (see Passing::Fireball).
            if !self.left_owner {
                let half = DVec3::splat(size * 0.5);
                self.left_owner =
                    group.check_left_owner((self.pos - half, self.pos + half), movement, mobs, &ctx.players);
            }
            if let Some((_, hit)) = hit {
                return self.apply_small_hit(hit, mobs, events);
            }
        }
        // v1.0 R15b (ENV-01a): `AbstractHurtingProjectile.tick`'s
        // `applyEffectsFromBlocks`: `Projectile`'s bubble column pushes.
        if let Some(dy) =
            super::projectile::bubble_columns(world, start, self.pos, size / 2.0, size, self.vel.y / 20.0, false)
        {
            self.vel.y = dy * 20.0;
        }
        // v1.2 Track 4 (PLY-02c): and honey's side.
        if let Some(slide) = super::projectile::honey(world, self.pos, size / 2.0, size, self.vel / 20.0) {
            self.vel = slide * 20.0;
        }
        (!self.expires || self.age < LIFETIME) && !crate::physics::below_world(world, self.pos)
    }

    /// Blaze fireballs burn whoever they touch. Ghast fireballs explode.
    fn impact(&self, player: Option<&super::Target>, events: &mut Vec<EntityEvent>) {
        if self.large {
            // v1.0 final F8: `LargeFireball.onHitEntity` hurts the player it
            // hits by 6 (`fireball(fireball, owner)`, else
            // `unattributed_fireball`) before `onHit`'s blast.
            if let Some(hit) = player {
                let push = DVec3::new(self.vel.x, 0.0, self.vel.z).normalize_or_zero() * 2.0 + DVec3::Y * 2.0;
                let cause = match self.owner {
                    Some(_) => crate::simulation::damage::Cause::GHAST_FIREBALL_HIT.by(self.owner),
                    None => crate::simulation::damage::Cause::UNATTRIBUTED_FIREBALL,
                };
                events.push(EntityEvent::PlayerHit {
                    // v1.0 second gap round R3: `hurtServer`'s default push
                    // along the fireball's flight.
                    java: Some(crate::knockback::Hit {
                        pushes: [Some(crate::knockback::Push::projectile(self.vel)), None],
                        ..Default::default()
                    }),
                    player: hit.id,
                    damage: LARGE_HIT,
                    knockback: push.as_vec3(),
                    cause,
                });
                if let Some(super::trident::Owner::Mob(attacker)) = self.owner {
                    events.push(EntityEvent::OwnerHurt { player: hit.id, attacker });
                }
            }
            events.push(EntityEvent::Explosion {
                center: self.pos,
                power: f32::from(self.power),
                silent: self.identity.silent(),
                cause: crate::simulation::damage::Cause::GHAST_FIREBALL.by(self.owner),
                credit_player: self.deflected,
            });
            return;
        }
        if let Some(hit) = player {
            let push = DVec3::new(self.vel.x, 0.0, self.vel.z).normalize_or_zero() * 2.0 + DVec3::Y * 2.0;
            events.push(EntityEvent::PlayerHit {
                // v1.0 second gap round R3: `hurtServer`'s default push along
                // the fireball's flight.
                java: Some(crate::knockback::Hit {
                    pushes: [Some(crate::knockback::Push::projectile(self.vel)), None],
                    ..Default::default()
                }),
                player: hit.id,
                damage: DAMAGE,
                knockback: push.as_vec3(),
                // v1.0 gap Track 8g: named after the blaze (or whoever) behind it.
                cause: crate::simulation::damage::Cause::BLAZE_FIREBALL.by(self.owner),
            });
            events.push(EntityEvent::Ignite { player: hit.id, secs: BURN });
            // v1.0 gap Track 2h: the hit is the shooter's (`DamageSources.fireball`
            // names the owner), so the player's `lastHurtByMob` is the blaze.
            if let Some(super::trident::Owner::Mob(attacker)) = self.owner {
                events.push(EntityEvent::OwnerHurt { player: hit.id, attacker });
            }
        }
    }

    /// Direction of travel, for drawing.
    pub fn heading(&self) -> Vec3 {
        self.dir.as_vec3()
    }
}

impl super::Entities {
    pub(super) fn fireball_hit_mob(&mut self, f: &Fireball, i: usize, ctx: &Ctx, events: &mut Vec<EntityEvent>) {
        use super::loot_context::{Direct, Shot, Striker};
        use crate::session::events::Blow;
        use crate::simulation::damage::{Cause, DamageTag};
        let mob = &mut self.mobs[i];
        if f.large {
            let Some(Owner::Player(by)) = f.owner else { return };
            // Ghast.hurtServer: a reflected large fireball's hit is 1000.
            let damage = if mob.kind == super::MobKind::Ghast { 1000.0 } else { LARGE_HIT };
            mob.player_hit_by(by);
            mob.blow = Some(Blow::new("fireball", "fireball"));
            let (kind, pos, burning) = (mob.kind, mob.pos, mob.burning);
            if mob.damage(damage, Some(DVec3::ZERO), &mut self.rng) {
                self.drop_loot_with_fire(kind, pos, 0, burning, true);
            }
            return;
        }

        // SmallFireball.onHitEntity restores the previous fire on a
        // refused hit. Check acceptance before lighting the target, so a
        // lethal hit still drops cooked loot.
        let owner = super::saved_projectiles::player_of(f.owner);
        let mut cause =
            if f.owner.is_some() { Cause::BLAZE_FIREBALL.by(f.owner) } else { Cause::UNATTRIBUTED_FIREBALL };
        cause.creative_player = super::projectile::creative_owner(owner, ctx);
        if mob.fire_immune() && cause.is(DamageTag::IsFire) {
            return;
        }
        if super::projectile::dodges_projectiles(mob) && cause.is(DamageTag::IsProjectile) {
            mob.teleport_pending = true;
            return;
        }
        mob.hit_cause = Some(cause);
        mob.expect_hit(cause.kind.id(), f.owner);
        if mob.turns_hit_away(DAMAGE, true) {
            mob.hit_cause = None;
            return;
        }
        let push = crate::knockback::Push::projectile(f.vel / crate::knockback::TICK_RATE);
        mob.ignite(BURN);
        if let Some(player) = owner {
            mob.player_hit_by(player);
        }
        mob.blow = Some(Blow::new(cause.kind.id(), "small fireball"));
        let shot = Shot { pos: f.pos, velocity: f.vel, on_fire: true };
        mob.striker = Some(Striker {
            attacker: f.owner,
            direct: Some(Direct::Projectile("small fireball", Some(shot))),
            damage: cause.kind.id(),
            weapon: None,
        });
        let killed = mob.damage_pushed(DAMAGE, &[push], &mut self.rng);
        mob.hit_cause = None;
        events.push(EntityEvent::MobShot {
            kind: mob.kind,
            pos: mob.pos,
            killed,
            burning: mob.burning,
            player_kill: owner.is_some(),
            owner,
        });
        if let Some(Owner::Mob(uid)) = f.owner
            && uid != mob.uid
            && !killed
        {
            self.hurt_by_mob(i, uid, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{
        Entities, MobKind, PlayerId, Target, flags::Flag, minecart::CartKind, mounts::MOB_VEHICLE, projectile::Struck,
    };
    use crate::physics::test_util::Grid;
    use crate::world::terrain::Dimension;

    fn ctx(players: Vec<Target>) -> Ctx {
        Ctx { dimension: Dimension::Nether, ..Ctx::overworld(players, 0.0) }
    }

    #[test]
    fn a_mounted_blazes_fireball_must_clear_the_whole_stack_before_hitting_the_cart_on_return() {
        let world = Grid::flat(0);
        let c = ctx(vec![]);
        let mut e = Entities::new(1);
        let at = DVec3::new(0.5, 10.0, 0.5);
        let cart = e.spawn_cart(CartKind::Rideable, at);
        // A /ride stack, with the blaze on the cow in the minecart.
        e.spawn(MobKind::Cow, at);
        e.spawn(MobKind::Blaze, at);
        e.ensure_mob_ids();
        for m in &mut e.mobs {
            m.flags.set(Flag::NoAi, true);
        }
        e.mobs[0].riding = Some(cart);
        e.mobs[0].pos = e.minecarts[0].mob_seat(0, &e.mobs[0]);
        e.mobs[1].riding = Some(MOB_VEHICLE | e.mobs[0].uid);
        e.position_mob_riders();
        let blaze = &e.mobs[1];
        let from = blaze.pos + DVec3::Y * (blaze.shape().height * 0.5 + 0.5);
        let mut ball = Fireball::new(from, DVec3::NEG_Y);
        ball.owner = Some(Owner::Mob(blaze.uid));
        ball.set_motion(DVec3::NEG_Y * 0.62);
        e.fireballs.push(ball);
        let reload = |e: &mut Entities| {
            let mut props = Default::default();
            e.save_props(&mut props);
            *e = Entities::new(2);
            e.load_props(&props);
            assert_eq!(e.fireballs[0].owner, ball.owner);
            assert_eq!(e.mobs[0].riding, Some(cart));
            assert_eq!(e.mobs[1].riding, Some(MOB_VEHICLE | e.mobs[0].uid));
        };
        for tick in 1..=5 {
            let events = e.update(0.05, &world, &c);
            assert_eq!(e.fireballs.len(), 1, "outbound tick {tick}: {events:?}");
            assert!(!e.fireballs[0].left_owner, "the stack still overlaps on tick {tick}");
            if tick == 3 {
                reload(&mut e);
            }
        }
        // Below the cow, only the minecart still intersects the inflated
        // box. The next tick clears it and permanently ends the exclusion.
        let top = e.fireballs[0].pos.y + ball.size() * 0.5 + 1.0;
        assert!(top > at.y && top < e.mobs[0].pos.y);
        assert_eq!(e.mobs[0].health, MobKind::Cow.max_health());
        e.update(0.05, &world, &c);
        assert!(e.fireballs[0].left_owner);
        e.fireballs[0].set_motion(DVec3::Y);
        e.update(0.05, &world, &c);
        reload(&mut e);
        assert!(e.fireballs[0].left_owner);
        let hits = e.update(0.05, &world, &c);
        assert!(e.fireballs.is_empty());
        let struck = hits.iter().find_map(|ev| match ev {
            EntityEvent::EntityShot { struck, .. } => Some(*struck),
            _ => None,
        });
        assert_eq!(struck, Some(Struck::Cart(cart)), "{hits:?}");
        assert!(e.cart(cart).is_none());
        assert_eq!(e.mobs[0].health, MobKind::Cow.max_health());
    }

    #[test]
    fn a_boat_passenger_only_intercepts_a_small_fireball_after_dismounting() {
        let world = Grid::flat(10);
        let rider = PlayerId::HOST;
        for dismount in [false, true] {
            let mut e = Entities::new(3);
            let at = DVec3::new(0.5, 11.0, 0.5);
            let boat = e.spawn_cart(CartKind::Boat { wood: 0, chest: false }, at);
            e.spawn(MobKind::Blaze, at);
            e.ensure_mob_ids();
            e.mobs[0].flags.set(Flag::NoAi, true);
            e.mobs[0].riding = Some(boat);
            e.minecarts[0].rider = Some(rider);
            e.minecarts[0].passengers = 2;
            let seat = e.minecarts[0].seat_for(rider).unwrap();
            e.mobs[0].pos = e.minecarts[0].mob_seat(1, &e.mobs[0]);
            let mut c = ctx(vec![Target { passenger: true, ..Target::new(rider, seat, true) }]);
            let mut ball = Fireball::new(e.mobs[0].pos + DVec3::Y, DVec3::X);
            ball.owner = Some(Owner::Mob(e.mobs[0].uid));
            e.fireballs.push(ball);
            e.update(0.05, &world, &c);
            assert!(!e.fireballs[0].left_owner);
            if dismount {
                e.leave_vehicle(rider, boat).unwrap();
                c.players[0].passenger = false;
                c.players[0].pos += DVec3::X * 0.7;
            }
            e.fireballs[0].set_motion(DVec3::X * 1.5);
            let events = e.update(0.05, &world, &c);
            assert_eq!(e.fireballs.is_empty(), dismount, "{events:?}");
            assert_eq!(events.contains(&EntityEvent::Ignite { player: rider, secs: BURN }), dismount);
        }
    }

    /// Java 26.4.1 SmallFireball.onHitEntity consumes the shot on the
    /// first mob, even if hurtServer refuses the fire damage.
    #[test]
    fn a_blaze_fireball_hits_the_first_mob_after_leaving_its_shooter() {
        use crate::entity::mob::goals::Foe;
        use crate::simulation::{damage::Cause, effects::Effect};
        let world = Grid::flat(10);
        let feet = DVec3::new(0.5, 10.0, 0.5);
        let c = ctx(vec![Target::new(PlayerId::HOST, feet + DVec3::X * 8.0, true)]);
        for (kind, resistant) in [(MobKind::Cow, false), (MobKind::Cow, true), (MobKind::Blaze, false)] {
            let mut e = Entities::new(3);
            e.spawn(MobKind::Blaze, feet);
            e.spawn(kind, feet + DVec3::X * 4.0);
            e.ensure_mob_ids();
            for m in &mut e.mobs {
                m.flags.set(Flag::NoAi, true);
            }
            if resistant {
                e.mobs[1].effects.add(Effect::FireResistance, 0, 200);
            }
            let shooter = e.mobs[0].uid;
            let mut ball = Fireball::new(feet + DVec3::Y, DVec3::X);
            ball.owner = Some(Owner::Mob(shooter));
            e.fireballs.push(ball);
            let mut events = Vec::new();
            for _ in 0..25 {
                events.extend(e.update(0.05, &world, &c));
                if e.fireballs.is_empty() {
                    break;
                }
            }
            assert!(e.fireballs.is_empty());
            assert!(
                !events.iter().any(|e| matches!(
                    e,
                    EntityEvent::PlayerHit { .. } | EntityEvent::IgniteBlock { .. } | EntityEvent::Explosion { .. }
                )),
                "a mob shields the player behind it: {events:?}"
            );
            let victim = &e.mobs[1];
            if resistant || kind == MobKind::Blaze {
                assert_eq!(victim.health, kind.max_health());
                assert!(!victim.burning);
                assert!(victim.hurt_by.is_none());
            } else {
                assert_eq!(victim.health, kind.max_health() - 5.0);
                assert!(victim.burning && victim.vel.x > 0.0);
                assert_eq!(victim.last_cause, Some(Cause::BLAZE_FIREBALL.by(ball.owner)));
                assert_eq!(victim.hurt_by.map(|(foe, _)| foe), Some(Foe::Mob(shooter)));
                assert_eq!(victim.credit_player(), None);
            }
        }
    }

    #[test]
    fn a_fast_small_fireball_stops_at_a_wall_or_the_nearest_mob_and_cooks_its_drop() {
        use crate::item::Item;
        use crate::world::block::Block;
        let feet = DVec3::new(0.5, 10.0, 0.5);
        for wall in [true, false] {
            let mut world = Grid::flat(10);
            if wall {
                world.set(glam::IVec3::new(2, 10, 0), Block::STONE);
            }
            let mut e = Entities::new(4);
            e.spawn(MobKind::Cow, feet + DVec3::X * 6.0);
            e.spawn(MobKind::Chicken, feet + DVec3::X * 3.0);
            for m in &mut e.mobs {
                m.flags.set(Flag::NoAi, true);
            }
            let mut ball = Fireball::new(feet + DVec3::Y * 0.4, DVec3::X);
            ball.set_motion(DVec3::X * 8.0);
            e.fireballs.push(ball);
            let events = e.update(0.05, &world, &ctx(vec![]));
            assert!(e.fireballs.is_empty());
            assert_eq!(e.mobs[0].health, MobKind::Cow.max_health());
            assert_eq!(events.iter().any(|ev| matches!(ev, EntityEvent::IgniteBlock { .. })), wall);
            assert_eq!(
                events.iter().any(|ev| matches!(
                    ev,
                    EntityEvent::MobShot {
                        kind: MobKind::Chicken,
                        killed: true,
                        burning: true,
                        player_kill: false,
                        ..
                    }
                )),
                !wall
            );
            assert_eq!(e.items.iter().any(|drop| drop.stack.item == Item::COOKED_CHICKEN), !wall);
        }
    }

    #[test]
    fn small_fireballs_choose_the_nearest_expanded_box_across_target_types() {
        use crate::entity::{
            Mob,
            minecart::{self, Minecart},
        };
        let world = Grid::flat(10);
        let feet = DVec3::new(0.0, 10.0, 0.5);
        let from = feet + DVec3::new(0.5, 0.4, 0.0);
        // Three near faces within 0.1 blocks. Put the farther player and
        // cart first to exercise iteration order.
        for (player, cart, cow) in [(3.0, 3.05, 3.1), (3.1, 3.0, 3.05), (3.05, 3.1, 3.0)] {
            let player_at = |id, x| Target::new(id, feet + DVec3::X * (x + crate::player::SHAPE.half_width), true);
            let c = ctx(vec![player_at(PlayerId(2), 3.12), player_at(PlayerId::HOST, player)]);
            let cart_at =
                |id, x| Minecart::new(id, CartKind::Rideable, feet + DVec3::X * (x + minecart::SHAPE.half_width));
            let vehicles = ProjectileVehicles::new(&[], &[cart_at(8, 3.12), cart_at(7, cart)], false);
            let victim = Mob::new(MobKind::Cow, feet + DVec3::X * (cow + MobKind::Cow.shape().half_width), 0.0);
            let mut f = Fireball::new(from, DVec3::X);
            f.age = 0.35;
            f.set_motion(DVec3::X * 5.0);
            let mut events = Vec::new();
            assert!(!f.update(0.05, &world, &c, &[victim], &vehicles, &Default::default(), &mut events));
            assert!((f.pos.x - 2.7).abs() < 1e-6, "{events:?}");
            assert_eq!(f.struck, (cow == 3.0).then_some(0));
            assert_eq!(events.contains(&EntityEvent::Ignite { player: PlayerId::HOST, secs: BURN }), player == 3.0);
            assert_eq!(
                events.iter().any(|e| matches!(e, EntityEvent::EntityShot { struck: Struck::Cart(7), .. })),
                cart == 3.0
            );
            assert!(!events.iter().any(|e| matches!(e, EntityEvent::IgniteBlock { .. })));
        }
    }

    #[test]
    fn small_fireballs_clip_to_the_block_shape_and_light_only_the_hit_face() {
        use crate::world::block::Block;
        let mut world = Grid::flat(0);
        let slab = IVec3::new(2, 10, 0);
        world.set(slab, Block::STONE_SLAB);
        let id = PlayerId::HOST;
        let owner = Some(Owner::Mob(7));
        let shoot = |from: DVec3, motion: DVec3, target: DVec3| {
            let c = ctx(vec![Target::new(id, target, true)]);
            let mut f = Fireball::new(from, motion);
            f.owner = owner;
            f.set_motion(motion);
            let mut events = Vec::new();
            assert!(!f.update(0.05, &world, &c, &[], &Default::default(), &Default::default(), &mut events));
            events
        };
        let blocked = |events: &[EntityEvent], face| {
            assert_eq!(events.len(), 2, "{events:?}");
            let EntityEvent::ProjectileBlockHit { cell, pos, normal, burning, mob_owned, by, .. } = events[0] else {
                panic!("{events:?}")
            };
            assert!(burning && mob_owned);
            assert_eq!((cell, normal, by), (slab, face, owner));
            assert_eq!(events[1], EntityEvent::IgniteBlock { cell: slab + face, mob_owned: true });
            pos
        };
        let behind = DVec3::new(3.5, 10.0, 0.5);
        let hit = shoot(DVec3::new(0.5, 10.25, 0.5), DVec3::X * 5.0, behind);
        assert!((blocked(&hit, IVec3::NEG_X).x - 2.0).abs() < 1e-9);
        let clear = shoot(DVec3::new(0.5, 10.75, 0.5), DVec3::X * 5.0, behind);
        assert!(clear.contains(&EntityEvent::Ignite { player: id, secs: BURN }));
        assert!(clear.contains(&EntityEvent::OwnerHurt { player: id, attacker: 7 }));
        assert!(
            !clear
                .iter()
                .any(|e| matches!(e, EntityEvent::IgniteBlock { .. } | EntityEvent::ProjectileBlockHit { .. }))
        );
        // This crosses only 0.04 blocks along X at the slab's corner.
        let corner = shoot(DVec3::new(1.96, 10.25, 0.92), DVec3::new(1.0, 0.0, 1.0), DVec3::new(2.5, 10.0, 1.5));
        blocked(&corner, IVec3::NEG_X);
        // A player's feet exactly at the lower face are at the end of
        // the block-clipped segment. AABB.clip requires a strict entry.
        let tie = shoot(DVec3::new(2.5, 8.0, 0.5), DVec3::Y * 4.0, DVec3::new(2.5, 10.0, 0.5));
        blocked(&tie, IVec3::NEG_Y);
    }

    #[test]
    fn a_small_fireball_must_enter_a_box_and_uses_the_current_ticks_margin() {
        let world = Grid::flat(0);
        let feet = DVec3::new(0.5, 10.0, 0.5);
        let next = Target::new(PlayerId::HOST, feet + DVec3::X * 3.0, true);
        // No entry face for the player at the start. The spectator and
        // dying cow in front of the living target cannot intercept it.
        let spectator =
            Target { spectator: true, invulnerable: true, ..Target::new(PlayerId(3), feet + DVec3::X, false) };
        let c = ctx(vec![Target::new(PlayerId(2), feet, true), spectator, next]);
        let mut cow = crate::entity::Mob::new(MobKind::Cow, feet + DVec3::X * 2.0, 0.0);
        cow.health = 0.0;
        cow.dying = Some(0.0);
        let mobs = [cow];
        for (tick, margin) in [(1, 0.0), (2, 0.0), (3, 0.05), (7, 0.25), (8, 0.3), (9, 0.3)] {
            let mut f = Fireball::new(feet + DVec3::Y, DVec3::X);
            f.age = (tick - 1) as f32 / 20.0;
            f.set_motion(DVec3::X * 4.0);
            let mut events = Vec::new();
            assert!(!f.update(0.05, &world, &c, &mobs, &Default::default(), &Default::default(), &mut events));
            let expected = next.aabb().0.x - margin;
            let EntityEvent::ProjectileLanded { pos, on } = events[0] else { panic!("{events:?}") };
            assert_eq!(on, Some(Owner::Player(PlayerId::HOST)));
            assert!((pos.x - expected).abs() < 1e-6, "tick {tick}: {events:?}");
        }
    }

    #[test]
    fn a_breeze_returns_a_small_fireball_without_taking_ownership() {
        use crate::entity::Mob;
        let world = Grid::flat(10);
        let feet = DVec3::new(0.5, 10.0, 0.5);
        let mut mobs = [Mob::new(MobKind::Blaze, feet, 0.0), Mob::new(MobKind::Breeze, feet + DVec3::X * 5.0, 0.0)];
        mobs[0].uid = 7;
        mobs[1].uid = 8;
        let mut ball = Fireball::new(feet + DVec3::Y, DVec3::X);
        ball.owner = Some(Owner::Mob(7));
        let mut ball = Fireball::load(&ball.save()).unwrap();
        assert!(!ball.left_owner);
        let c = ctx(vec![]);
        let vehicles = ProjectileVehicles::new(&mobs, &[], true);
        let tick =
            |f: &mut Fireball| f.update(0.05, &world, &c, &mobs, &vehicles, &Default::default(), &mut Vec::new());
        for _ in 0..20 {
            assert!(tick(&mut ball));
            if ball.vel.x < 0.0 {
                break;
            }
        }
        assert_eq!(ball.deflector, Some(8));
        assert!(ball.struck.is_none() && ball.vel.x < 0.0);
        assert!(tick(&mut ball));
        let mut ball = Fireball::load(&ball.save()).unwrap();
        assert!(ball.left_owner && ball.expires);
        assert_eq!(ball.owner, Some(Owner::Mob(7)));
        assert_eq!(ball.acceleration, Some(0.05));
        for _ in 0..20 {
            if !tick(&mut ball) {
                break;
            }
        }
        assert_eq!(ball.struck, Some(0));
    }

    #[test]
    fn fireballs_speed_up_hit_and_ignite_players() {
        let world = Grid::flat(0);
        let player = Target::new(PlayerId(2), DVec3::new(20.5, 10.0, 0.5), true);
        let c = ctx(vec![player]);
        let mut f = Fireball::new(DVec3::new(0.5, 11.0, 0.5), DVec3::X);
        // v1.0 gap Track 2h: a blaze's fireball names its shooter.
        f.owner = Some(crate::entity::trident::Owner::Mob(7));
        let mut events = Vec::new();
        let mut ticks = 0;
        while f.update(0.05, &world, &c, &[], &Default::default(), &Default::default(), &mut events) {
            ticks += 1;
            assert!(ticks < 100);
        }
        // ~20 blocks: about 1.2 s from a standing start.
        assert!((15..35).contains(&ticks), "{ticks} ticks");
        assert!(events.contains(&EntityEvent::Ignite { player: PlayerId(2), secs: BURN }));
        assert!(events.iter().any(|e| matches!(e, EntityEvent::PlayerHit { damage: DAMAGE, .. })));
        assert!(events.contains(&EntityEvent::OwnerHurt { player: PlayerId(2), attacker: 7 }));
        assert!(!events.iter().any(|e| matches!(e, EntityEvent::IgniteBlock { .. })));
        // A target excluded from both player hit paths is flown past.
        let c = ctx(vec![Target::new(PlayerId(2), DVec3::new(20.5, 10.0, 0.5), false)]);
        let mut f = Fireball::new(DVec3::new(0.5, 11.0, 0.5), DVec3::X);
        let mut events = Vec::new();
        while f.update(0.05, &world, &c, &[], &Default::default(), &Default::default(), &mut events) {}
        assert!(events.is_empty());
    }

    /// v1.0 final F8: a ghast's fireball hurts the player it hits by 6,
    /// naming the ghast (`fireball(fireball, ghast)`), before it bursts; an
    /// ownerless one's hit is `unattributed_fireball`.
    #[test]
    fn a_ghast_fireball_hits_the_player_before_it_bursts() {
        use crate::simulation::damage::Cause;
        let world = Grid::flat(0);
        let c = ctx(vec![Target::new(PlayerId(2), DVec3::new(20.5, 10.0, 0.5), true)]);
        for owner in [Some(crate::entity::trident::Owner::Mob(7)), None] {
            let mut f = Fireball::large(DVec3::new(0.5, 11.0, 0.5), DVec3::X);
            f.owner = owner;
            let mut events = Vec::new();
            while f.update(0.05, &world, &c, &[], &Default::default(), &Default::default(), &mut events) {}
            let hit = events.iter().position(|e| matches!(e, EntityEvent::PlayerHit { .. })).expect("a direct hit");
            let blast = events.iter().position(|e| matches!(e, EntityEvent::Explosion { .. })).expect("a blast");
            assert!(hit < blast, "{events:?}");
            let EntityEvent::PlayerHit { damage, cause, .. } = events[hit] else { unreachable!() };
            assert_eq!(damage, LARGE_HIT);
            let expected =
                if owner.is_some() { Cause::GHAST_FIREBALL_HIT.by(owner) } else { Cause::UNATTRIBUTED_FIREBALL };
            assert_eq!(cause, expected);
            assert_eq!(events.contains(&EntityEvent::OwnerHurt { player: PlayerId(2), attacker: 7 }), owner.is_some());
        }
    }

    /// v1.0 gap Track 8d: a creative player (`abilities.invulnerable`) is
    /// hit and refuses it: a blaze's fireball is spent with no damage, fire
    /// or burning block, and a ghast's bursts there.
    #[test]
    fn fireballs_are_spent_on_creative_players() {
        let world = Grid::flat(0);
        let creative = Target { invulnerable: true, ..Target::new(PlayerId(2), DVec3::new(20.5, 10.0, 0.5), false) };
        for large in [false, true] {
            let from = DVec3::new(0.5, 11.0, 0.5);
            let mut f = if large { Fireball::large(from, DVec3::X) } else { Fireball::new(from, DVec3::X) };
            let mut events = Vec::new();
            while f.update(
                0.05,
                &world,
                &ctx(vec![creative]),
                &[],
                &Default::default(),
                &Default::default(),
                &mut events,
            ) {}
            assert!(f.pos.x < 21.0, "stopped at the player");
            // Small fireballs hit the box grown by ProjectileUtil.computeMargin.
            let x = if large { 20.2 } else { 19.9 };
            assert!(
                matches!(events.first(), Some(EntityEvent::ProjectileLanded { pos, .. }) if (pos.x - x).abs() < 1e-6)
            );
            events.remove(0);
            if large {
                assert!(matches!(events.as_slice(), [EntityEvent::Explosion { .. }]), "{events:?}");
            } else {
                assert!(events.is_empty(), "{events:?}");
            }
        }
    }

    #[test]
    fn burning_fireballs_hit_carts() {
        let world = Grid::flat(0);
        let cart = crate::entity::minecart::Minecart::new(7, CartKind::Rideable, DVec3::new(9.99, 10.6, 0.5));
        let vehicles = ProjectileVehicles::new(&[], &[cart], false);
        for large in [false, true] {
            let from = DVec3::new(0.5, 11.0, 0.5);
            let mut f = if large { Fireball::large(from, DVec3::X) } else { Fireball::new(from, DVec3::X) };
            let mut events = Vec::new();
            while f.update(0.05, &world, &ctx(vec![]), &[], &vehicles, &Default::default(), &mut events) {}
            assert!(f.pos.x < 10.6, "stopped at the cart");
            let EntityEvent::ProjectileLanded { pos, on: None } = events.remove(0) else { panic!("{events:?}") };
            if large {
                assert_eq!(pos, DVec3::new(9.5, 11.0, 0.5));
                assert!(matches!(events.as_slice(), [EntityEvent::Explosion { .. }]), "{events:?}");
            } else {
                // By tick eight the small-fireball margin is 0.3 for carts too.
                assert!(pos.abs_diff_eq(DVec3::new(9.2, 11.0, 0.5), 1e-6));
                assert!(
                    matches!(
                        events.as_slice(),
                        [EntityEvent::EntityShot {
                            struck: Struck::Cart(7),
                            pos: impact,
                            damage: DAMAGE,
                            burning: true,
                            arrow: false,
                            ..
                        }] if *impact == pos
                    ),
                    "{events:?}"
                );
            }
        }
    }

    #[test]
    fn fireballs_light_fires_where_they_land() {
        let world = Grid::flat(10);
        let mut f = Fireball::new(DVec3::new(0.5, 12.5, 0.5), DVec3::new(1.0, -1.0, 0.0));
        let mut events = Vec::new();
        while f.update(0.05, &world, &ctx(vec![]), &[], &Default::default(), &Default::default(), &mut events) {}
        // v1.0 gap Track 8d: `onProjectileHit` (the block hit) comes first.
        assert!(matches!(events.first(), Some(EntityEvent::ProjectileBlockHit { burning: true, .. })), "{events:?}");
        // v1.0 gap Track 8f: nobody's (a dispensed fire charge's), so it
        // sets its fire without `mob_griefing`.
        let Some(EntityEvent::IgniteBlock { cell, mob_owned: false }) = events.get(1).copied() else {
            panic!("{events:?}")
        };
        assert_eq!(cell.y, 10, "the air cell above the floor");
        assert!(cell.x >= 2 && cell.x <= 3, "{cell}");
    }

    #[test]
    fn ghast_fireballs_explode_and_remember_a_deflection() {
        let world = Grid::flat(10);
        let mut f = Fireball::large(DVec3::new(0.5, 16.0, 0.5), DVec3::X);
        f.deflect(DVec3::NEG_Y, crate::entity::PlayerId::HOST);
        assert!(f.heading().y < 0.0);
        let mut events = Vec::new();
        while f.update(0.05, &world, &ctx(vec![]), &[], &Default::default(), &Default::default(), &mut events) {}
        assert!(events.iter().any(|e| matches!(
            e,
            EntityEvent::Explosion {
                credit_player: true,
                power: GHAST_POWER,
                cause,
                ..
            } if *cause == crate::simulation::damage::Cause::GHAST_FIREBALL.by(Some(crate::entity::trident::Owner::Player(crate::entity::PlayerId::HOST)))
        )), "the punched fireball is the player's (`deflect`): {events:?}");
        assert!(!events.iter().any(|e| matches!(e, EntityEvent::IgniteBlock { .. } | EntityEvent::PlayerHit { .. })));
    }
}
