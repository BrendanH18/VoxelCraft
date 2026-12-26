//! Experience orbs, like Java Edition's: they pop out of mined ores, killed
//! mobs, furnaces and dying players, fall and drift, home in on the nearest
//! living player within eight blocks, merge with same-sized orbs nearby,
//! and are absorbed one every two ticks. They burn in lava and fire and
//! vanish after five minutes in loaded chunks.

use glam::DVec3;

use super::{Ctx, MobWorld, Rng};
use crate::physics::{self, Shape};
use crate::simulation::experience::{self, Experience};

/// Seconds an orb lasts (Java's 6000 ticks).
pub const LIFETIME: f32 = 300.0;
/// Orbs fly to players closer than this.
const FOLLOW_DIST: f64 = 8.0;
/// Blocks per second squared (Java's 0.03 per tick²).
const GRAVITY: f64 = 12.0;
/// Pull toward a player, scaled by (1 - distance / 8)², in blocks per
/// second squared (Java's 0.1 per tick²).
const PULL: f64 = 40.0;
/// Java's 0.5 x 0.5 box.
pub(crate) const SHAPE: Shape = Shape::new(0.25, 0.5);
/// `scanForMerges`: same-sized orbs within this of an orb's box
/// (`getBoundingBox().inflate(0.5)`) may merge into it.
const MERGE_DIST: f64 = 0.5;
/// `canMerge`: orbs merge only when their entity ids differ by a multiple
/// of 40.
pub const MERGE_ID_MODULUS: u32 = 40;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct XpOrb {
    /// v1.4 Track 5: command tags (`Entity.tags`), saved beside the record.
    pub tags: super::tags::Tags,
    pub map_data: super::flags::MapData,
    /// v1.6 Track 5: the score holder name (`getStringUUID`), given when a
    /// command first needs it ([`super::holder`]).
    pub uuid: super::holder::Uuid,
    /// Points per orb.
    pub value: u32,
    /// Merged orbs of the same value; each pickup takes one.
    pub count: u32,
    /// Bottom centre.
    pub pos: DVec3,
    /// Position at the start of the last simulation step, for rendering.
    pub previous_pos: DVec3,
    pub vel: DVec3,
    /// Seconds since spawned (only counts in loaded chunks).
    pub age: f32,
    /// Random phase for the colour shimmer.
    pub phase: f32,
    /// Java's `ExperienceOrb.health`: explosions take it, and at 0 the orb is gone.
    pub health: i32,
    /// v1.0 final Track F2: ticks until it can use a portal again
    /// (`Entity.portalCooldown`; saved since R9).
    pub portal_cooldown: u16,
    /// v1.0 final F9: `Entity.fallDistance` (not saved), for powder snow's
    /// collision shape: falling adds up, landing resets it.
    pub fall_distance: f64,
    /// R9: Java's `yRot`, random from the constructor
    /// (`setYRot(random.nextDouble() * 360)`), which a trip through an End
    /// portal or a turned Nether portal turns the motion by. VoxelCraft
    /// radians.
    pub yaw: f32,
    /// v1.0 R15b (AUT-04a): the orb's entity id (`Entity.getId`), which
    /// `canMerge` compares modulo 40; 0 until [`super::Entities`] hands one
    /// out. Not saved: Java's ids aren't either.
    pub id: u32,
    /// `Entity.tickCount`: `scanForMerges` runs when it is 1 more than a
    /// multiple of 20. Not saved, as Java's isn't.
    pub ticks: u32,
}

/// Health of a fresh orb (`ExperienceOrb.health`).
pub const HEALTH: i32 = 5;

impl XpOrb {
    /// A fresh orb popping out in a random direction, like Java's.
    pub fn new(value: u32, pos: DVec3, rng: &mut Rng) -> Self {
        let vel = DVec3::new(rng.range(-4.0, 4.0) as f64, rng.range(0.0, 8.0) as f64, rng.range(-4.0, 4.0) as f64);
        let phase = rng.range(0.0, std::f32::consts::TAU);
        Self {
            tags: Default::default(),
            map_data: Default::default(),
            uuid: Default::default(),
            portal_cooldown: 0,
            value,
            count: 1,
            pos,
            previous_pos: pos,
            vel,
            age: 0.0,
            phase,
            health: HEALTH,
            fall_distance: 0.0,
            yaw: super::item::random_yaw(phase),
            id: 0,
            ticks: 0,
        }
    }

    /// `ExperienceOrb(level, pos, roughly, value)`: a fresh orb whose random
    /// pop is flipped onto the side of `toward`, set a quarter block (half
    /// the box size) out along it.
    pub fn toward(value: u32, pos: DVec3, toward: DVec3, rng: &mut Rng) -> Self {
        let mut orb = Self::new(value, pos, rng);
        if toward.length_squared() > 0.0 {
            if toward.dot(orb.vel) < 0.0 {
                orb.vel = -orb.vel;
            }
            orb.pos += toward.normalize() * 0.25;
            orb.previous_pos = orb.pos;
        }
        orb
    }

    /// Eye height of Java's 0.5 x 0.5 orb (`EntityDimensions`: 0.85 of it).
    pub const EYE: f64 = 0.5 * 0.85;

    /// `ExperienceOrb.hurtServer`: health drops by `amount` (whole points,
    /// truncated); returns false once the orb, with every orb merged into
    /// it, is gone.
    pub fn hurt(&mut self, amount: f32) -> bool {
        if self.map_data.has(super::flags::Flag::Invulnerable) {
            return true;
        }
        self.hurt_after_check(amount)
    }

    /// The command path already checked the damage source, including
    /// bypass damage and attacks by Creative players.
    pub(super) fn hurt_after_check(&mut self, amount: f32) -> bool {
        self.health = (self.health as f32 - amount) as i32;
        self.health > 0
    }

    /// Steps physics; returns `false` when the orb is gone (burnt or
    /// expired).
    pub fn update<W: MobWorld + ?Sized>(&mut self, dt: f64, world: &W, ctx: &Ctx) -> bool {
        self.update_among(dt, world, ctx, &[])
    }

    /// [`XpOrb::update`] among entities: v1.2 Track 4 (PLY-02c), its move
    /// stops at `solids` (`Entities::collidable_boxes`), as
    /// `Entity.collide`'s entity colliders.
    pub fn update_among<W: MobWorld + ?Sized>(
        &mut self,
        dt: f64,
        world: &W,
        ctx: &Ctx,
        solids: &[physics::EntityBox],
    ) -> bool {
        self.age += dt as f32;
        self.ticks = self.ticks.wrapping_add(1);
        if self.age >= LIFETIME
            || !self.map_data.has(super::flags::Flag::Invulnerable)
                && physics::touches_block(world, self.pos, SHAPE, |b| b.is_lava() || b.is_fire())
        {
            return false;
        }
        let ticks = dt * 20.0;
        if physics::is_fluid_at(world, self.pos + DVec3::Y * 0.25) {
            // Java's underwater drift: rise slowly, slow down sideways.
            self.vel.y = (self.vel.y + 0.2 * dt).min(1.2);
            let drag = 0.99f64.powf(ticks);
            self.vel.x *= drag;
            self.vel.z *= drag;
        } else if !self.map_data.has(super::flags::Flag::NoGravity) {
            self.vel.y -= GRAVITY * dt;
        }
        if physics::overlaps_solid(world, self.pos, SHAPE) {
            self.pos.y = self.pos.y.floor() + 1.0;
            self.vel = DVec3::ZERO;
            return true;
        }
        let centre = self.pos + DVec3::Y * 0.25;
        let nearest = ctx
            .players
            .iter()
            .filter(|t| t.alive)
            // Aim at the middle of the player, half their eye height up.
            .map(|t| t.pos + DVec3::Y * (crate::player::EYE_HEIGHT * 0.5) - centre)
            .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
        if let Some(to) = nearest.filter(|to| to.length_squared() < FOLLOW_DIST * FOLLOW_DIST) {
            let f = 1.0 - to.length() / FOLLOW_DIST;
            self.vel += to.normalize_or_zero() * f * f * PULL * dt;
        }
        let mut delta = self.vel * dt;
        // v1.0 round 2 R1: cobwebs and powder snow (`makeStuckInBlock`).
        let (min, max) = SHAPE.aabb(self.pos);
        if let Some(stuck) = physics::stuck_multiplier(world, min, max, None) {
            delta *= stuck;
            self.vel = DVec3::ZERO;
        }
        let context = Some(physics::CollisionContext::entity(self.pos.y, self.fall_distance, false));
        let start_y = self.pos.y;
        let hit = physics::move_box_with(world, &mut self.pos, &mut self.vel, delta, SHAPE, context, solids);
        self.fall_distance = super::item::fallen(self.fall_distance, hit.on_ground, start_y, self.pos.y);
        // v1.1 Track 2 (PLY-02c): honey's side slows its fall.
        if let Some(slide) = physics::honey_slide(world, self.pos, SHAPE, hit.on_ground, self.vel / 20.0) {
            self.vel = slide * 20.0;
            self.fall_distance = 0.0;
        }
        // Java's drag: 0.98 per tick, and ground friction sideways.
        let side = if hit.on_ground { 0.6f64 * 0.98 } else { 0.98 }.powf(ticks);
        self.vel *= DVec3::new(side, 0.98f64.powf(ticks), side);
        // v1.14 Track 3: a cactus wears it away as it does an item.
        let (min, max) = SHAPE.aabb(self.pos);
        if crate::world::hazards::touching(world, min, max).cactus && !self.hurt(1.0) {
            return false;
        }
        !physics::below_world(world, self.pos)
    }

    /// Java's 0.5 x 0.5 collision box.
    pub fn aabb(&self) -> (DVec3, DVec3) {
        SHAPE.aabb(self.pos)
    }

    /// Whether the player's box (feet at `player`) grown by Java's pickup
    /// margin touches this orb.
    pub fn touches_player(&self, player: DVec3) -> bool {
        let (min, max) = SHAPE.aabb(self.pos);
        let (pmin, pmax) =
            Shape::new(crate::player::HALF_WIDTH + 1.0, crate::player::HEIGHT + 1.0).aabb(player - DVec3::Y * 0.5);
        min.cmplt(pmax).all() && max.cmpgt(pmin).all()
    }

    /// `x,y,z,age,value,count` for the level file, then `,health` once hurt.
    /// R9: then `,health,yaw` (Java's `Rotation`, degrees), then
    /// `,pc=<ticks>` while its portal cooldown runs.
    pub fn serialize(&self) -> String {
        let p = self.pos;
        let tail = format!(",{},{:.2}", self.health, crate::knockback::java_yaw_degrees(self.yaw));
        let cooldown = super::portal_travel::cooldown_field(self.portal_cooldown);
        let flags = self.map_data.field();
        let digits = super::saved_motion::age_precision(self.age);
        format!(
            "{:.3},{:.3},{:.3},{:.digits$},{},{}{tail}{cooldown}{flags}",
            p.x, p.y, p.z, self.age, self.value, self.count
        )
    }

    /// Restores a stationary orb, rejecting nonfinite positions and empty counts.
    pub fn deserialize(text: &str, rng: &mut Rng) -> Option<Self> {
        let mut f: Vec<&str> = text.split(',').collect();
        let data = super::flags::MapData::take_field(&mut f);
        let cooldown = super::portal_travel::take_cooldown_field(&mut f).unwrap_or(0);
        let (&[x, y, z, age, value, count], health) = (&f[..f.len().min(6)], f.get(6)) else { return None };
        if f.len() > 8 {
            return None;
        }
        let num = |s: &str| s.parse::<f64>().ok().filter(|v| v.is_finite());
        // A command can create a zero-value orb (`ExperienceOrb`'s default).
        let mut orb = Self::new(value.parse().ok()?, DVec3::new(num(x)?, num(y)?, num(z)?), rng);
        orb.map_data = data;
        orb.vel = DVec3::ZERO;
        orb.age = num(age)?.clamp(f64::from(i16::MIN) / 20., f64::from(i16::MAX) / 20.) as f32;
        orb.count = count.parse().ok().filter(|&c| c > 0)?;
        if let Some(health) = health {
            orb.health = i32::from(health.parse::<i16>().ok()?);
        }
        orb.portal_cooldown = cooldown;
        // Older records have no yaw: the fresh random one stands.
        if let Some(yaw) = f.get(7) {
            let degrees: f32 = yaw.parse().ok().filter(|y: &f32| y.is_finite())?;
            orb.yaw = super::portal_travel::yaw_of_java(degrees);
        }
        Some(orb)
    }
}

/// `ExperienceOrb.canMerge(orb, id, value)`: ids a multiple of 40 apart
/// (Java's `(orb.getId() - id) % 40 == 0`) and the same value.
pub fn can_merge(orb: &XpOrb, id: u32, value: u32) -> bool {
    (i64::from(orb.id) - i64::from(id)) % i64::from(MERGE_ID_MODULUS) == 0 && orb.value == value
}

/// `ExperienceOrb.scanForMerges` for the orb at `i`: it absorbs every other
/// orb whose box meets its own grown by 0.5 and that [`can_merge`] with it,
/// taking their counts and the younger age (`merge`). `active` says which
/// orbs are in ticking chunks (the rest aren't in the level's lists).
/// The list keeps its order (absorbed orbs are discarded, as Java's are);
/// returns the scanning orb's index after the removals.
pub(super) fn scan_for_merges(orbs: &mut Vec<XpOrb>, i: usize, active: impl Fn(DVec3) -> bool) -> usize {
    let (pos, id, value) = (orbs[i].pos, orbs[i].id, orbs[i].value);
    let (lo, hi) = SHAPE.aabb(pos);
    let (lo, hi) = (lo - DVec3::splat(MERGE_DIST), hi + DVec3::splat(MERGE_DIST));
    let mut j = 0;
    let mut i = i;
    while j < orbs.len() {
        let (b_lo, b_hi) = SHAPE.aabb(orbs[j].pos);
        if j != i
            && active(orbs[j].pos)
            && can_merge(&orbs[j], id, value)
            && b_lo.cmplt(hi).all()
            && b_hi.cmpgt(lo).all()
        {
            let b = orbs.remove(j);
            if j < i {
                i -= 1;
            }
            let a = &mut orbs[i];
            a.count = a.count.saturating_add(b.count);
            a.age = a.age.min(b.age);
            continue;
        }
        j += 1;
    }
    i
}

/// `ExperienceOrb.tryMergeToExisting`: an award of `value` at `pos` joins an
/// orb whose box meets the block-sized box around `pos` and whose id
/// [`can_merge`] with `id` (the level random's `nextInt(40)`): its count
/// goes up by one and its age starts again. Returns whether one took it.
pub fn try_merge_to_existing(orbs: &mut [XpOrb], pos: DVec3, value: u32, id: u32) -> bool {
    let (lo, hi) = (pos - DVec3::splat(0.5), pos + DVec3::splat(0.5));
    let Some(orb) = orbs.iter_mut().find(|o| {
        let (o_lo, o_hi) = SHAPE.aabb(o.pos);
        o_lo.cmplt(hi).all() && o_hi.cmpgt(lo).all() && can_merge(o, id, value)
    }) else {
        return false;
    };
    orb.count = orb.count.saturating_add(1);
    orb.age = 0.0;
    true
}

/// A player at `feet` absorbs one touching orb if their pickup cooldown
/// allows; mending gear in `inventory` (held in `selected` or worn) takes
/// its share first. Returns `Some(chime)` when one was absorbed, where
/// `chime` is the level-up sound volume if it reached a multiple of five
/// levels.
pub fn absorb(
    orbs: &mut Vec<XpOrb>,
    feet: DVec3,
    xp: &mut Experience,
    inventory: &mut crate::inventory::Inventory,
    selected: usize,
) -> Option<Option<f32>> {
    if xp.pickup_cooldown > 0.0 {
        return None;
    }
    let i = orbs.iter().position(|o| o.touches_player(feet))?;
    let value = orbs[i].value;
    orbs[i].count -= 1;
    if orbs[i].count == 0 {
        orbs.swap_remove(i);
    }
    xp.pickup_cooldown = experience::PICKUP_INTERVAL;
    let value = inventory.mend(value, selected);
    Some(xp.add_points(value as i64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{PlayerId, Target};
    use crate::physics::test_util::Grid;
    use crate::world::block::Block;
    use glam::IVec3;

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

    fn run(orb: &mut XpOrb, world: &Grid, ctx: &Ctx, secs: f64) -> bool {
        (0..(secs * 20.0) as usize).all(|_| orb.update(0.05, world, ctx))
    }

    #[test]
    fn orbs_fall_settle_and_expire() {
        let world = Grid::flat(10);
        let mut rng = Rng::new(1);
        let mut orb = XpOrb::new(3, DVec3::new(0.5, 11.0, 0.5), &mut rng);
        assert!(run(&mut orb, &world, &ctx(vec![]), 4.0));
        assert!((orb.pos.y - 10.0).abs() < 1e-3, "rests on the floor: {:?}", orb.pos);
        assert!(orb.vel.length() < 0.05, "stopped: {:?}", orb.vel);
        orb.age = LIFETIME - 0.5;
        assert!(!run(&mut orb, &world, &ctx(vec![]), 1.0), "despawns after five minutes");
    }

    #[test]
    fn orbs_home_in_on_the_nearest_living_player_within_eight_blocks() {
        let world = Grid::flat(10);
        let mut rng = Rng::new(2);
        let start = DVec3::new(0.5, 10.0, 0.5);
        let near = Target::new(PlayerId::HOST, DVec3::new(3.5, 10.0, 0.5), false);
        let mut orb = XpOrb::new(1, start, &mut rng);
        orb.vel = DVec3::ZERO;
        let c = ctx(vec![near]);
        assert!((0..60).any(|_| {
            orb.update(0.05, &world, &c);
            orb.touches_player(near.pos)
        }));

        let far = Target::new(PlayerId::HOST, DVec3::new(9.5, 10.0, 0.5), false);
        let dead = Target { alive: false, ..near };
        for players in [vec![far], vec![dead]] {
            let mut orb = XpOrb::new(1, start, &mut rng);
            orb.vel = DVec3::ZERO;
            run(&mut orb, &world, &ctx(players), 3.0);
            assert!((orb.pos.x - 0.5).abs() < 0.01, "stays put: {:?}", orb.pos);
        }
    }

    #[test]
    fn orbs_float_and_burn() {
        let mut world = Grid::flat(0);
        for x in -2..=2 {
            for z in -2..=2 {
                for y in 0..5 {
                    world.set(IVec3::new(x, y, z), Block::WATER);
                }
                world.set(IVec3::new(x, 0, z + 10), Block::LAVA);
            }
        }
        let mut rng = Rng::new(3);
        let mut orb = XpOrb::new(1, DVec3::new(0.5, 1.0, 0.5), &mut rng);
        orb.vel = DVec3::ZERO;
        run(&mut orb, &world, &ctx(vec![]), 10.0);
        assert!(orb.pos.y > 4.0, "rises in water: {:?}", orb.pos);
        let mut orb = XpOrb::new(1, DVec3::new(0.5, 3.0, 10.5), &mut rng);
        orb.vel = DVec3::ZERO;
        assert!(!run(&mut orb, &world, &ctx(vec![]), 2.0), "burns in lava");
    }

    #[test]
    fn same_values_merge_and_pickups_take_one_every_two_ticks() {
        let mut rng = Rng::new(4);
        let at = |value, x: f64, rng: &mut Rng| XpOrb::new(value, DVec3::new(x, 10.0, 0.0), rng);
        let mut orbs = vec![at(3, 0.0, &mut rng), at(3, 0.4, &mut rng), at(7, 0.2, &mut rng), at(3, 5.0, &mut rng)];
        // Ids 1, 41, 81 and 121: all a multiple of 40 apart.
        for (n, o) in orbs.iter_mut().enumerate() {
            o.id = 1 + 40 * n as u32;
        }
        assert_eq!(scan_for_merges(&mut orbs, 0, |_| true), 0);
        let mut counts: Vec<(u32, u32)> = orbs.iter().map(|o| (o.value, o.count)).collect();
        counts.sort();
        assert_eq!(counts, [(3, 1), (3, 2), (7, 1)]);

        orbs.retain(|o| o.pos.x < 1.0);
        let mut xp = Experience::default();
        let feet = DVec3::new(0.0, 10.0, 0.0);
        assert!(absorb(&mut orbs, feet, &mut xp, &mut Default::default(), 0).is_some());
        assert!(absorb(&mut orbs, feet, &mut xp, &mut Default::default(), 0).is_none(), "cooling down");
        let mut ticks = 1;
        while !orbs.is_empty() {
            xp.tick(0.05);
            absorb(&mut orbs, feet, &mut xp, &mut Default::default(), 0);
            ticks += 1;
        }
        assert_eq!(xp.total, 13);
        assert_eq!(ticks, 5, "three orbs, one every two ticks");
        assert!(absorb(&mut orbs, feet, &mut xp, &mut Default::default(), 0).is_none());
    }

    /// v1.0 R15b (AUT-04a): `canMerge` takes ids a multiple of 40 apart, so
    /// most neighbours stay apart; `tryMergeToExisting` adds an award to a
    /// matching orb in the block around it and restarts its age.
    #[test]
    fn orbs_merge_only_with_ids_forty_apart() {
        let mut rng = Rng::new(9);
        let at = |x: f64, id: u32, rng: &mut Rng| XpOrb { id, ..XpOrb::new(3, DVec3::new(x, 10.0, 0.0), rng) };
        let mut orbs = vec![at(0.0, 5, &mut rng), at(0.3, 6, &mut rng), at(0.6, 45, &mut rng), at(0.2, 85, &mut rng)];
        scan_for_merges(&mut orbs, 0, |_| true);
        let mut left: Vec<(u32, u32)> = orbs.iter().map(|o| (o.id, o.count)).collect();
        left.sort();
        assert_eq!(left, [(5, 3), (6, 1)]);
        // A scan from the other side: an id below the scanner's still counts.
        let mut orbs = vec![at(0.3, 5, &mut rng), at(0.0, 45, &mut rng)];
        assert_eq!(scan_for_merges(&mut orbs, 1, |_| true), 0);
        assert_eq!((orbs.len(), orbs[0].id, orbs[0].count), (1, 45, 2));
        // Out of reach: boxes more than half a block apart.
        let mut orbs = vec![at(0.0, 5, &mut rng), at(1.0, 45, &mut rng)];
        scan_for_merges(&mut orbs, 0, |_| true);
        assert_eq!(orbs.len(), 2);
        assert!(can_merge(&at(0.0, 7, &mut rng), 47, 3) && !can_merge(&at(0.0, 7, &mut rng), 46, 3));
        assert!(!can_merge(&at(0.0, 7, &mut rng), 47, 4), "values differ");

        let mut orbs = vec![at(0.0, 13, &mut rng)];
        orbs[0].age = 30.0;
        assert!(!try_merge_to_existing(&mut orbs, DVec3::new(0.0, 10.2, 0.0), 3, 12));
        assert!(!try_merge_to_existing(&mut orbs, DVec3::new(0.8, 10.2, 0.0), 3, 13), "out of the box");
        assert!(try_merge_to_existing(&mut orbs, DVec3::new(0.5, 10.2, 0.0), 3, 13));
        assert_eq!((orbs[0].count, orbs[0].age), (2, 0.0));
    }

    #[test]
    fn pickup_range_and_saving() {
        let mut rng = Rng::new(5);
        let mut orb = XpOrb::new(17, DVec3::new(1.2, 10.0, 0.0), &mut rng);
        orb.count = 4;
        assert!(orb.touches_player(DVec3::new(0.0, 10.0, 0.0)));
        assert!(!orb.touches_player(DVec3::new(-1.5, 10.0, 0.0)));
        assert!(!orb.touches_player(DVec3::new(0.0, 13.0, 0.0)));
        let back = XpOrb::deserialize(&orb.serialize(), &mut rng).unwrap();
        assert_eq!((back.value, back.count, back.age), (17, 4, orb.age));
        assert!(back.pos.distance(orb.pos) < 1e-3);
        // ExperienceOrb starts with value zero until a command supplies one.
        let zero = XpOrb::deserialize("1,2,3,0,0,1", &mut rng).unwrap();
        let zero = XpOrb::deserialize(&zero.serialize(), &mut rng).unwrap();
        assert_eq!((zero.value, zero.count), (0, 1));
        for bad in ["1,2,3", "1,2,3,0,-1,1", "1,2,3,0,5,0", "nan,2,3,0,5,1"] {
            assert!(XpOrb::deserialize(bad, &mut rng).is_none(), "{bad}");
        }
    }
}
