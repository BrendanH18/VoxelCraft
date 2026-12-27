//! v1.0 final Track F2: entities through Nether portals, End portals and End
//! gateways, after Java 26.3's `Entity.setAsInsidePortal`, `handlePortal`,
//! `teleport` and `teleportCrossDimension`.
//!
//! In Java a block's `entityInside` marks an entity that can use portals
//! (`canUsePortal(false)`: not a passenger, alive, and for living entities
//! not asleep; never the Ender Dragon or the Wither, nor a heart-bound
//! creaking or a fishing hook) inside the portal, or restarts its cooldown
//! if it is on one. The next tick's `handlePortal` counts the cooldown down
//! and sends a marked entity on its way: for anything but a player the
//! Nether portal's `getPortalTransitionTime` is 0, so it goes at once, and
//! `setPortalCooldown` gives it `getDimensionChangingDelay` (300 ticks, or
//! the player's 10 for a vehicle a player rides first). A vehicle takes its
//! passengers with it (`teleportCrossDimension` teleports each, then they
//! start riding again).
//!
//! Ordinary entities and the host's vehicle travel as a batch of the
//! level file's entity keys. A party of guest players parks its vehicle
//! at the entrance until the exit loads. Both use the same arrival code
//! to allocate local IDs and reconnect passengers in the new level.

use glam::{DVec3, IVec3};
use rustc_hash::FxHashMap;

use super::dragon::gateway::Gateways;
use super::passengers::PassengerIndex;
use super::{Entities, Mob, MobKind, PlayerId, minecart::Minecart, mounts::MOB_VEHICLE};
use crate::world::World;
use crate::world::block::Block;
use crate::world::portal::PortalKind;
use crate::world::region::Props;

mod boat_leads;
pub(super) use boat_leads::PortalLeash;

/// Saved holder lookups for boats travelling between levels.
pub const PORTAL_BOAT_LEASHES_KEY: &str = "portal_boat_leashes";

/// `Entity.getDimensionChangingDelay` for an entity no player rides.
pub const ENTITY_PORTAL_COOLDOWN: u16 = 300;

/// Only a change of level replaces local identities and severs leads.
/// A gateway or a cancelled trip still belongs to the original level.
#[derive(Clone, Copy, Debug)]
pub enum PortalMove {
    WithinLevel,
    AcrossLevels { turn: f32 },
}

/// The vehicle determines the route and exit clearance, not its riders.
#[derive(Clone, Copy, Debug)]
pub struct Vehicle {
    pub pos: DVec3,
    pub vel: DVec3,
    pub yaw: f32,
    pub size: (f64, f64),
}

/// R9: a saved `PortalCooldown` (Java's `getIntOr("PortalCooldown", 0)`):
/// none, in older saves, is 0.
pub(super) fn saved_cooldown(v: &serde_json::Value) -> u16 {
    v.as_u64().map_or(0, |t| t.min(u64::from(u16::MAX)) as u16)
}

/// R9: the tail field a comma-separated entity record (items, orbs, carts)
/// gives its running portal cooldown: `pc=<ticks>`, written only while it
/// runs, so other records keep their older form.
pub(super) fn cooldown_field(ticks: u16) -> String {
    if ticks > 0 { format!(",pc={ticks}") } else { String::new() }
}

/// R9: splits a [`cooldown_field`] off the end of a record's fields.
pub(super) fn take_cooldown_field(fields: &mut Vec<&str>) -> Option<u16> {
    let ticks = fields.last()?.strip_prefix("pc=")?.parse().ok()?;
    fields.pop();
    Some(ticks)
}

/// R9: Java's yaw (`yRot`, degrees) as a VoxelCraft yaw (radians, 0 along +X).
pub(super) fn yaw_of_java(degrees: f32) -> f32 {
    (degrees + 90.0).to_radians().rem_euclid(std::f32::consts::TAU)
}

/// A travelling entity's saved properties. Only a live, same-level trip
/// also keeps the original rocket: Java's `teleportSameDimension` moves
/// the very same projectile, including its collision age and last deflector.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PortalBatch {
    saved: Props,
    rocket: Option<Box<super::firework::Rocket>>,
}

impl From<Props> for PortalBatch {
    fn from(saved: Props) -> Self {
        Self { saved, rocket: None }
    }
}

impl std::ops::Deref for PortalBatch {
    type Target = Props;

    fn deref(&self) -> &Props {
        &self.saved
    }
}

impl std::ops::DerefMut for PortalBatch {
    fn deref_mut(&mut self) -> &mut Props {
        // Edits to the saved batch supersede the live copy.
        self.rocket = None;
        &mut self.saved
    }
}

/// An entity on its way through a portal: taken out of the level with its
/// passengers, as level file entity keys.
#[derive(Clone, Debug, PartialEq)]
pub struct Departure {
    pub kind: PortalKind,
    /// The portal block it was marked inside (`getEntryPosition`).
    pub entry: IVec3,
    /// The root entity's position (bottom centre), motion and yaw.
    pub pos: DVec3,
    pub vel: DVec3,
    pub yaw: f32,
    /// Java's `EntityDimensions` of the root entity.
    pub width: f64,
    pub height: f64,
    pub batch: PortalBatch,
}

/// A Nether trip the `allow_entering_nether_using_portals` rule refused:
/// the entity stays (on cooldown), but the exit portal is still owed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Refused {
    pub entry: IVec3,
    pub pos: DVec3,
}

/// The portal block a box from `min` to `max` is inside (`entityInside`):
/// an End gateway or a Nether portal anywhere in its cell, an End portal
/// only in its slab from 6 to 12 sixteenths up (Java's shape).
pub fn touched_portal<W: crate::physics::BlockSource + ?Sized>(
    world: &W,
    min: DVec3,
    max: DVec3,
) -> Option<(PortalKind, IVec3)> {
    let (lo, hi) = (min.floor().as_ivec3(), (max - DVec3::splat(1e-6)).floor().as_ivec3());
    for y in lo.y..=hi.y {
        for z in lo.z..=hi.z {
            for x in lo.x..=hi.x {
                let p = IVec3::new(x, y, z);
                let Some(b) = world.block(p) else { continue };
                if b == Block::END_GATEWAY {
                    return Some((PortalKind::Gateway, p));
                }
                if b == Block::END_PORTAL && min.y < y as f64 + 0.75 && max.y > y as f64 + 6.0 / 16.0 {
                    return Some((PortalKind::End, p));
                }
                if b.is_nether_portal() {
                    return Some((PortalKind::Nether, p));
                }
            }
        }
    }
    None
}

/// One entity's portal step, at the start of its tick: the portal its box
/// was inside after last tick's move marks it (or restarts its cooldown),
/// the cooldown counts down (`processPortalCooldown`), and a marked entity
/// goes (`processPortalTeleportation` with a transition time of 0), its
/// cooldown set again. `open` is the End gateway's own check (not cooling
/// down; it starts its cooldown).
pub fn step(
    world: &World,
    (min, max): (DVec3, DVec3),
    allowed: bool,
    cooldown: &mut u16,
    open: &mut impl FnMut(IVec3) -> bool,
) -> Option<(PortalKind, IVec3)> {
    // R9: only an entity that ticks takes the step (`ServerLevel.tick` ticks
    // the entities of entity-ticking chunks); elsewhere even its cooldown
    // waits.
    let feet = DVec3::new((min.x + max.x) / 2.0, min.y, (min.z + max.z) / 2.0);
    if !world.is_entity_ticking(feet.floor().as_ivec3()) {
        return None;
    }
    let mut go = None;
    if allowed
        && let Some((kind, cell)) = touched_portal(world, min, max)
        && (kind != PortalKind::Gateway || open(cell))
    {
        if *cooldown > 0 {
            *cooldown = ENTITY_PORTAL_COOLDOWN;
        } else {
            go = Some((kind, cell));
        }
    }
    *cooldown = cooldown.saturating_sub(1);
    if go.is_some() {
        *cooldown = ENTITY_PORTAL_COOLDOWN;
    }
    go
}

/// v1.0 second gap round R8c: the End fight's dragon fireballs' portal steps
/// (`AbstractHurtingProjectile.tick` calls `handlePortal`; a 1 × 1 box).
/// These step separately from fireballs no fight owns.
/// One that goes leaves as a `dragon_fireballs` batch and arrives as a
/// fireball no fight owns; a refused Nether trip stays, on cooldown.
pub fn fight_fireball_departures(
    world: &World,
    fireballs: &mut Vec<super::dragon::DragonFireball>,
    nether_allowed: bool,
    gateways: &mut Gateways,
) -> (Vec<Departure>, Vec<Refused>) {
    let (mut out, mut refused) = (Vec::new(), Vec::new());
    fireballs.retain_mut(|f| {
        let mut open = |cell| gateways.try_trigger(cell);
        let Some((kind, entry)) = step(world, square(f.pos, 1.0), true, &mut f.portal_cooldown, &mut open) else {
            return true;
        };
        if kind == PortalKind::Gateway && !gateways.leads(world, entry) {
            return true;
        }
        if kind == PortalKind::Nether && !nether_allowed {
            refused.push(Refused { entry, pos: f.pos });
            return true;
        }
        let batch = vec![(DRAGON_FIREBALLS_KEY.to_string(), serde_json::Value::Array(vec![f.save()]).to_string())];
        let vel = f.motion();
        let batch = PortalBatch::from(batch);
        out.push(Departure { kind, entry, pos: f.pos, vel, yaw: along(vel), width: 1.0, height: 1.0, batch });
        false
    });
    (out, refused)
}

/// R8c: the level-file and batch key of dragon fireballs no fight owns.
pub const DRAGON_FIREBALLS_KEY: &str = "dragon_fireballs";

/// Java's `EntityDimensions` (floats) of a box.
fn size((min, max): (DVec3, DVec3)) -> (f64, f64) {
    (f64::from((max.x - min.x) as f32), f64::from((max.y - min.y) as f32))
}

/// R8b: the yaw (VoxelCraft's) of an entity facing along its motion
/// (`ProjectileUtil.rotateTowardsMovement`'s heading).
fn along(vel: DVec3) -> f32 {
    yaw_of_java(super::projectile::rotation_of(vel).0)
}

/// What a departing root entity is, by list and index.
#[derive(Clone, Copy)]
enum Root {
    Mob(usize),
    Cart(usize),
    Item(usize),
    Orb(usize),
    Arrow(usize),
    Trident(usize),
    Thrown(usize),
    Potion(usize),
    // v1.0 second gap round R8b.
    Pearl(usize),
    Fireball(usize),
    Skull(usize),
    Bullet(usize),
    // v1.0 second gap round R8c.
    Crystal(usize),
    DragonFireball(usize),
    Rocket(usize),
    Eye(usize),
    Tnt(usize),
    Cloud(usize),
    Stand(usize),
}

/// The box of a projectile `size` blocks square with its feet at `pos`.
fn square(pos: DVec3, size: f64) -> (DVec3, DVec3) {
    let r = size / 2.0;
    (pos - DVec3::new(r, 0.0, r), pos + DVec3::new(r, size, r))
}

impl Minecart {
    /// Rebuild the first frame's seat offsets after a portal turn. The
    /// ordinary cart tick will position these passengers again as it moves.
    pub(super) fn seat_after_portal(&mut self, mobs: &mut [Mob]) {
        self.previous_yaw = self.yaw;
        self.rail = None;
        let mut passengers = PassengerIndex::new(mobs);
        let direct = passengers.take_direct(self.id);
        let players = self.update_seats(direct.len());
        // `calculatePassengerTransition` keeps offsets until rideTick.
        // With a player aboard we lay out the seats for the camera right
        // away. Carry each seat's whole stack by the same displacement.
        if players == 0 {
            return;
        }
        for (i, j) in direct.into_iter().enumerate() {
            let seat = self.mob_seat(players + i, &mobs[j]);
            let delta = seat - mobs[j].pos;
            mobs[j].pos = seat;
            mobs[j].previous_pos = seat;
            for k in passengers.take_tree(MOB_VEHICLE | mobs[j].uid, mobs) {
                mobs[k].pos += delta;
                mobs[k].previous_pos = mobs[k].pos;
            }
        }
    }
}

impl Entities {
    /// Whether a mob can use a portal (`canUsePortal(false)`).
    fn mob_uses_portals(m: &Mob) -> bool {
        m.alive()
            && m.riding.is_none()
            && !m.animal.as_ref().is_some_and(|a| a.perched.is_some())
            && !m.villager.as_ref().is_some_and(|v| v.sleeping)
            && !matches!(m.kind, MobKind::Wither)
            && !m.creaking.as_ref().is_some_and(|c| c.home.is_some())
    }

    /// v1.0 final Track F2: every entity's portal step this tick. Entities
    /// that go leave the level (with their passengers) as [`Departure`]s;
    /// `nether_allowed` is the `allow_entering_nether_using_portals` rule
    /// for a trip from here, and a refused trip leaves the entity where it
    /// is, on cooldown, and is listed as [`Refused`]. The player's vehicle
    /// is the player's to take.
    pub fn portal_departures(
        &mut self,
        world: &World,
        nether_allowed: bool,
        gateways: &mut Gateways,
    ) -> (Vec<Departure>, Vec<Refused>) {
        let mut open = |cell| gateways.try_trigger(cell);
        let mut roots: Vec<(Root, PortalKind, IVec3)> = Vec::new();
        let ancestors = self.ridden_ancestors();
        for i in 0..self.mobs.len() {
            let m = &mut self.mobs[i];
            let allowed = Self::mob_uses_portals(m)
                && m.player_riders().next().is_none()
                && !ancestors.contains(&(MOB_VEHICLE | m.uid));
            let aabb = m.aabb();
            if let Some((kind, cell)) = step(world, aabb, allowed, &mut m.portal_cooldown, &mut open) {
                roots.push((Root::Mob(i), kind, cell));
            }
        }
        for (i, c) in self.minecarts.iter_mut().enumerate() {
            let allowed = !c.occupied() && !ancestors.contains(&c.id) && c.kind.cushion().is_none();
            if let Some((kind, cell)) = step(world, c.aabb(), allowed, &mut c.portal_cooldown, &mut open) {
                roots.push((Root::Cart(i), kind, cell));
            }
        }
        for (i, e) in self.items.iter_mut().enumerate() {
            if let Some((kind, cell)) = step(world, e.aabb(), true, &mut e.portal_cooldown, &mut open) {
                roots.push((Root::Item(i), kind, cell));
            }
        }
        for (i, e) in self.orbs.iter_mut().enumerate() {
            let aabb = (e.pos - DVec3::new(0.25, 0.0, 0.25), e.pos + DVec3::new(0.25, 0.5, 0.25));
            if let Some((kind, cell)) = step(world, aabb, true, &mut e.portal_cooldown, &mut open) {
                roots.push((Root::Orb(i), kind, cell));
            }
        }
        for (i, e) in self.arrows.iter_mut().enumerate() {
            let aabb = (e.pos - DVec3::new(0.25, 0.0, 0.25), e.pos + DVec3::new(0.25, 0.5, 0.25));
            if let Some((kind, cell)) = step(world, aabb, true, &mut e.portal_cooldown, &mut open) {
                roots.push((Root::Arrow(i), kind, cell));
            }
        }
        for (i, e) in self.tridents.iter_mut().enumerate() {
            let aabb = (e.pos - DVec3::new(0.25, 0.0, 0.25), e.pos + DVec3::new(0.25, 0.5, 0.25));
            if let Some((kind, cell)) = step(world, aabb, true, &mut e.portal_cooldown, &mut open) {
                roots.push((Root::Trident(i), kind, cell));
            }
        }
        for (i, e) in self.thrown.iter_mut().enumerate() {
            let aabb = (e.pos - DVec3::new(0.125, 0.0, 0.125), e.pos + DVec3::new(0.125, 0.25, 0.125));
            if let Some((kind, cell)) = step(world, aabb, true, &mut e.portal_cooldown, &mut open) {
                roots.push((Root::Thrown(i), kind, cell));
            }
        }
        for (i, e) in self.potions.iter_mut().enumerate() {
            let aabb = (e.pos - DVec3::new(0.125, 0.0, 0.125), e.pos + DVec3::new(0.125, 0.25, 0.125));
            if let Some((kind, cell)) = step(world, aabb, true, &mut e.portal_cooldown, &mut open) {
                roots.push((Root::Potion(i), kind, cell));
            }
        }
        // v1.0 second gap round R8b: the rest of the entities Java lets use
        // portals (`canUsePortal`: projectiles always, other entities alive
        // and not riding). A pearl passes End gateways on its own (it carries
        // its owner through, `ThrownEnderpearl.onInsideBlock`), so only
        // Nether and End portals take it here.
        for (i, e) in self.pearls.iter_mut().enumerate() {
            let mut no_gateway = |_: IVec3| false;
            if let Some((kind, cell)) = step(world, square(e.pos, 0.25), true, &mut e.portal_cooldown, &mut no_gateway)
            {
                roots.push((Root::Pearl(i), kind, cell));
            }
        }
        for (i, e) in self.fireballs.iter_mut().enumerate() {
            if let Some((kind, cell)) = step(world, square(e.pos, e.size()), true, &mut e.portal_cooldown, &mut open) {
                roots.push((Root::Fireball(i), kind, cell));
            }
        }
        for (i, e) in self.wither_skulls.iter_mut().enumerate() {
            if let Some((kind, cell)) = step(world, square(e.pos, 0.3125), true, &mut e.portal_cooldown, &mut open) {
                roots.push((Root::Skull(i), kind, cell));
            }
        }
        // v1.2 Track 4 (GEN-04c): a shulker bullet marks and takes its
        // portal right after its own move (`ShulkerBullet.tick`), so here,
        // in `baseTick`'s `handlePortal`, it only counts its cooldown down
        // (the portal it was in has been used: `insidePortalThisTick` is
        // already spent). See [`Entities::bound_bullet_departures`].
        for e in &mut self.shulker_bullets {
            let (min, max) = square(e.pos, 0.3125);
            let feet = DVec3::new((min.x + max.x) / 2.0, min.y, (min.z + max.z) / 2.0);
            if world.is_entity_ticking(feet.floor().as_ivec3()) {
                e.portal_cooldown = e.portal_cooldown.saturating_sub(1);
            }
        }
        // R8c: End crystals (`EndCrystal.tick` calls `handlePortal`; their
        // 2 × 2 box) and dragon fireballs no fight owns (1 × 1). The
        // fight's fireballs take their step with the fight
        // ([`Entities::fight_fireball_departures`]).
        for (i, e) in self.crystals.list.iter_mut().enumerate() {
            if let Some((kind, cell)) = step(world, e.aabb(), true, &mut e.portal_cooldown, &mut open) {
                roots.push((Root::Crystal(i), kind, cell));
            }
        }
        for (i, e) in self.wild_dragons.fireballs.iter_mut().enumerate() {
            if let Some((kind, cell)) = step(world, square(e.pos, 1.0), true, &mut e.portal_cooldown, &mut open) {
                roots.push((Root::DragonFireball(i), kind, cell));
            }
        }
        for (i, e) in self.fireworks.iter_mut().enumerate() {
            if let Some((kind, cell)) = step(world, square(e.pos, 0.25), true, &mut e.portal_cooldown, &mut open) {
                roots.push((Root::Rocket(i), kind, cell));
            }
        }
        for (i, e) in self.eyes.iter_mut().enumerate() {
            if let Some((kind, cell)) = step(world, square(e.pos, 0.25), true, &mut e.portal_cooldown, &mut open) {
                roots.push((Root::Eye(i), kind, cell));
            }
        }
        for (i, e) in self.tnt.iter_mut().enumerate() {
            if let Some((kind, cell)) = step(world, square(e.pos, 0.98), true, &mut e.portal_cooldown, &mut open) {
                roots.push((Root::Tnt(i), kind, cell));
            }
        }
        for (i, e) in self.clouds.iter_mut().enumerate() {
            if let Some((kind, cell)) = step(world, e.aabb(), true, &mut e.portal_cooldown, &mut open) {
                roots.push((Root::Cloud(i), kind, cell));
            }
        }
        for (i, e) in self.decor.iter_mut().enumerate() {
            if e.is_hanging() {
                continue;
            }
            if let Some((kind, cell)) = step(world, e.aabb(), true, &mut e.portal_cooldown, &mut open) {
                roots.push((Root::Stand(i), kind, cell));
            }
        }
        let mut refused = Vec::new();
        roots.retain(|&(root, kind, entry)| {
            if kind == PortalKind::Gateway {
                return gateways.leads(world, entry);
            }
            if kind == PortalKind::Nether && !nether_allowed {
                refused.push(Refused { entry, pos: self.root_pos(root) });
                return false;
            }
            true
        });
        if roots.is_empty() {
            return (Vec::new(), refused);
        }
        (self.take_roots(roots), refused)
    }

    /// v1.2 Track 4 (GEN-04c): the shulker bullets whose move this tick
    /// ended in a portal they took (`ShulkerBullet.tick`'s `handlePortal`
    /// after `applyEffectsFromBlocks`), leaving the level as
    /// [`Departure`]s in the same tick, and the Nether trips refused inside
    /// entities' ticks since the last call. The game calls it right after
    /// the entities' tick.
    pub fn bound_bullet_departures(&mut self) -> (Vec<Departure>, Vec<Refused>) {
        let refused = std::mem::take(&mut self.refused_trips);
        let roots: Vec<(Root, PortalKind, IVec3)> = self
            .shulker_bullets
            .iter_mut()
            .enumerate()
            .filter_map(|(i, b)| b.portal_bound.take().map(|(kind, cell)| (Root::Bullet(i), kind, cell)))
            .collect();
        if roots.is_empty() {
            return (Vec::new(), refused);
        }
        (self.take_roots(roots), refused)
    }

    /// A level with a fight still keeps its links and cooldowns there.
    pub fn gateways(&self) -> &Gateways {
        self.fight.as_ref().map_or(&self.standalone_gateways, |f| &f.gateway_entities)
    }

    pub fn gateways_mut(&mut self) -> &mut Gateways {
        self.fight.as_mut().map_or(&mut self.standalone_gateways, |f| &mut f.gateway_entities)
    }

    /// `EndGatewayBlock.entityInside` for players and shulker bullets.
    pub fn gateway_lets_in(&mut self, cell: IVec3) -> bool {
        self.gateways_mut().try_trigger(cell)
    }

    fn root_pos(&self, root: Root) -> DVec3 {
        match root {
            Root::Mob(i) => self.mobs[i].pos,
            Root::Cart(i) => self.minecarts[i].pos,
            Root::Item(i) => self.items[i].pos,
            Root::Orb(i) => self.orbs[i].pos,
            Root::Arrow(i) => self.arrows[i].pos,
            Root::Trident(i) => self.tridents[i].pos,
            Root::Thrown(i) => self.thrown[i].pos,
            Root::Potion(i) => self.potions[i].pos,
            Root::Pearl(i) => self.pearls[i].pos,
            Root::Fireball(i) => self.fireballs[i].pos,
            Root::Skull(i) => self.wither_skulls[i].pos,
            Root::Bullet(i) => self.shulker_bullets[i].pos,
            Root::Crystal(i) => self.crystals.list[i].pos,
            Root::DragonFireball(i) => self.wild_dragons.fireballs[i].pos,
            Root::Rocket(i) => self.fireworks[i].pos,
            Root::Eye(i) => self.eyes[i].pos,
            Root::Tnt(i) => self.tnt[i].pos,
            Root::Cloud(i) => self.clouds[i].pos,
            Root::Stand(i) => self.decor[i].pos,
        }
    }

    /// v1.0 final Track F2: takes the vehicle `id` (a cart, boat or mount)
    /// the host rides out of the level with its other passengers, for the
    /// host's own trip. `None` if there's no such vehicle.
    pub fn take_vehicle(&mut self, id: u32) -> Option<Departure> {
        let root = if id & MOB_VEHICLE != 0 {
            Root::Mob(self.mobs.iter().position(|m| m.uid == id & !MOB_VEHICLE)?)
        } else {
            Root::Cart(self.minecarts.iter().position(|c| c.id == id)?)
        };
        self.take_roots(vec![(root, PortalKind::Nether, IVec3::ZERO)]).pop()
    }

    /// Takes each root (and the mobs riding it) out of the level as a batch.
    fn take_roots(&mut self, roots: Vec<(Root, PortalKind, IVec3)>) -> Vec<Departure> {
        // An owner and its projectile can leave as separate batches, in
        // either order. Capture their shared identity before draining.
        self.capture_mob_references();
        let mobs_before = self.mobs.len();
        let mut empty = std::collections::BTreeMap::new();
        Entities::new(0).save_props(&mut empty);
        let small = |pos: DVec3, r: f64| (pos - DVec3::new(r, 0.0, r), pos + DVec3::new(r, 2.0 * r, r));
        // Index the level once for all travelling vehicles. Removing a
        // parent's list keeps each passenger in exactly one batch.
        let mut passengers = if roots.iter().any(|(root, ..)| matches!(root, Root::Mob(_) | Root::Cart(_))) {
            self.ensure_mob_ids();
            PassengerIndex::new(&self.mobs)
        } else {
            PassengerIndex::default()
        };
        let mut plans = Vec::with_capacity(roots.len());
        for &(root, kind, entry) in &roots {
            let (pos, vel, yaw, aabb, vehicle) = match root {
                Root::Mob(i) => {
                    let m = &self.mobs[i];
                    (m.pos, m.vel, m.yaw, m.aabb(), (m.uid != 0).then_some(MOB_VEHICLE | m.uid))
                }
                Root::Cart(i) => {
                    self.capture_boat_holder(i, None);
                    let c = &self.minecarts[i];
                    (c.pos, c.vel, c.yaw, c.aabb(), Some(c.id))
                }
                // R9: each entity's own `yRot`: an item's or orb's random
                // one, an arrow's or trident's eased toward its motion, a
                // thrown item's or potion's along its motion
                // (`Projectile.shoot`, `updateRotation`).
                Root::Item(i) => {
                    let e = &self.items[i];
                    (e.pos, e.vel, e.yaw, e.aabb(), None)
                }
                Root::Orb(i) => {
                    let e = &self.orbs[i];
                    (e.pos, e.vel, e.yaw, small(e.pos, 0.25), None)
                }
                Root::Arrow(i) => {
                    let e = &self.arrows[i];
                    (e.pos, e.vel, yaw_of_java(e.java_yaw()), small(e.pos, 0.25), None)
                }
                Root::Trident(i) => {
                    let e = &self.tridents[i];
                    (e.pos, e.vel, yaw_of_java(e.java_yaw()), small(e.pos, 0.25), None)
                }
                Root::Thrown(i) => {
                    let e = &self.thrown[i];
                    (e.pos, e.vel, yaw_of_java(e.java_yaw()), small(e.pos, 0.125), None)
                }
                Root::Potion(i) => {
                    let e = &self.potions[i];
                    (e.pos, e.vel, yaw_of_java(e.java_yaw()), small(e.pos, 0.125), None)
                }
                // R8b: each one's own box and yaw; those Java turns toward
                // their motion (`Projectile.shoot`, `rotateTowardsMovement`)
                // face along it, the rest keep none here.
                Root::Pearl(i) => {
                    let e = &self.pearls[i];
                    (e.pos, e.vel, along(e.vel), square(e.pos, 0.25), None)
                }
                Root::Fireball(i) => {
                    let e = &self.fireballs[i];
                    (e.pos, e.vel, along(e.vel), square(e.pos, e.size()), None)
                }
                Root::Skull(i) => {
                    let e = &self.wither_skulls[i];
                    (e.pos, e.motion, along(e.motion), square(e.pos, 0.3125), None)
                }
                Root::Bullet(i) => {
                    let e = &self.shulker_bullets[i];
                    (e.pos, e.vel, along(e.vel), square(e.pos, 0.3125), None)
                }
                Root::Crystal(i) => {
                    let e = &self.crystals.list[i];
                    (e.pos, DVec3::ZERO, 0.0, e.aabb(), None)
                }
                Root::DragonFireball(i) => {
                    let e = &self.wild_dragons.fireballs[i];
                    (e.pos, e.motion(), along(e.motion()), square(e.pos, 1.0), None)
                }
                Root::Rocket(i) => {
                    let e = &self.fireworks[i];
                    (e.pos, e.vel, along(e.vel), square(e.pos, 0.25), None)
                }
                Root::Eye(i) => {
                    let e = &self.eyes[i];
                    (e.pos, e.vel, along(e.vel), square(e.pos, 0.25), None)
                }
                Root::Tnt(i) => {
                    let e = &self.tnt[i];
                    (e.pos, e.vel, 0.0, square(e.pos, 0.98), None)
                }
                Root::Cloud(i) => {
                    let e = &self.clouds[i];
                    (e.pos, DVec3::ZERO, 0.0, e.aabb(), None)
                }
                Root::Stand(i) => {
                    let e = &self.decor[i];
                    (e.pos, e.vel, yaw_of_java(e.yaw), e.aabb(), None)
                }
            };
            // Java's `teleportCrossDimension` visits every passenger.
            let riders = vehicle.map(|id| passengers.take_tree(id, &self.mobs)).unwrap_or_default();
            let (width, height) = size(aabb);
            let batch = PortalBatch::default();
            plans.push((root, riders, Departure { kind, entry, pos, vel, yaw, width, height, batch }));
        }
        let mut mobs: Vec<Option<_>> = self.mobs.drain(..).map(Some).collect();
        let mut carts: Vec<Option<_>> = self.minecarts.drain(..).map(Some).collect();
        let mut items: Vec<Option<_>> = self.items.drain(..).map(Some).collect();
        let mut orbs: Vec<Option<_>> = self.orbs.drain(..).map(Some).collect();
        let mut arrows: Vec<Option<_>> = self.arrows.drain(..).map(Some).collect();
        let mut tridents: Vec<Option<_>> = self.tridents.drain(..).map(Some).collect();
        let mut thrown: Vec<Option<_>> = self.thrown.drain(..).map(Some).collect();
        let mut potions: Vec<Option<_>> = self.potions.drain(..).map(Some).collect();
        let mut pearls: Vec<Option<_>> = self.pearls.drain(..).map(Some).collect();
        let mut fireballs: Vec<Option<_>> = self.fireballs.drain(..).map(Some).collect();
        let mut skulls: Vec<Option<_>> = self.wither_skulls.drain(..).map(Some).collect();
        let mut bullets: Vec<Option<_>> = self.shulker_bullets.drain(..).map(Some).collect();
        let mut crystals: Vec<Option<_>> = self.crystals.list.drain(..).map(Some).collect();
        let mut dragon_fireballs: Vec<Option<_>> = self.wild_dragons.fireballs.drain(..).map(Some).collect();
        let mut rockets: Vec<Option<_>> = self.fireworks.drain(..).map(Some).collect();
        let mut eyes: Vec<Option<_>> = self.eyes.drain(..).map(Some).collect();
        let mut tnt: Vec<Option<_>> = self.tnt.drain(..).map(Some).collect();
        let mut clouds: Vec<Option<_>> = self.clouds.drain(..).map(Some).collect();
        let mut decor: Vec<Option<_>> = self.decor.drain(..).map(Some).collect();
        let mut out = Vec::with_capacity(plans.len());
        for (root, riders, mut departure) in plans {
            let mut scratch = Entities::new(0);
            scratch.game_time = self.game_time;
            match root {
                Root::Mob(i) => scratch.mobs.extend(mobs[i].take()),
                Root::Cart(i) => scratch.minecarts.extend(carts[i].take()),
                Root::Item(i) => scratch.items.extend(items[i].take()),
                Root::Orb(i) => scratch.orbs.extend(orbs[i].take()),
                Root::Arrow(i) => scratch.arrows.extend(arrows[i].take()),
                Root::Trident(i) => scratch.tridents.extend(tridents[i].take()),
                Root::Thrown(i) => scratch.thrown.extend(thrown[i].take()),
                Root::Potion(i) => scratch.potions.extend(potions[i].take()),
                Root::Pearl(i) => scratch.pearls.extend(pearls[i].take()),
                Root::Fireball(i) => scratch.fireballs.extend(fireballs[i].take()),
                Root::Skull(i) => scratch.wither_skulls.extend(skulls[i].take()),
                Root::Bullet(i) => scratch.shulker_bullets.extend(bullets[i].take()),
                Root::Crystal(i) => scratch.crystals.list.extend(crystals[i].take()),
                Root::DragonFireball(i) => scratch.wild_dragons.fireballs.extend(dragon_fireballs[i].take()),
                Root::Rocket(i) => scratch.fireworks.extend(rockets[i].take()),
                Root::Eye(i) => scratch.eyes.extend(eyes[i].take()),
                Root::Tnt(i) => scratch.tnt.extend(tnt[i].take()),
                Root::Cloud(i) => scratch.clouds.extend(clouds[i].take()),
                Root::Stand(i) => scratch.decor.extend(decor[i].take()),
            }
            for j in riders {
                scratch.mobs.extend(mobs[j].take());
            }
            scratch.tag_departing_memories(self.dimension);
            let mut props = std::collections::BTreeMap::new();
            scratch.save_props(&mut props);
            // R8b: a pearl is saved with its owner, not the level; in the
            // batch it goes under the key a level file's pearls once took.
            if scratch.pearls.iter().any(|p| p.owner.is_some()) {
                // The legacy batch below already carries every pearl.
                props.remove("unowned_pearls");
                let list = scratch.pearls.iter().map(super::pearl::Pearl::save).collect();
                props.insert(
                    super::saved_projectiles::PEARLS_KEY.to_string(),
                    serde_json::Value::Array(list).to_string(),
                );
            }
            departure.batch.saved = props.into_iter().filter(|(k, v)| empty.get(k) != Some(v)).collect();
            departure.batch.rocket = scratch.fireworks.pop().map(Box::new);
            out.push(departure);
        }
        self.mobs = mobs.into_iter().flatten().collect();
        self.minecarts = carts.into_iter().flatten().collect();
        self.items = items.into_iter().flatten().collect();
        self.orbs = orbs.into_iter().flatten().collect();
        self.arrows = arrows.into_iter().flatten().collect();
        self.tridents = tridents.into_iter().flatten().collect();
        self.thrown = thrown.into_iter().flatten().collect();
        self.potions = potions.into_iter().flatten().collect();
        self.pearls = pearls.into_iter().flatten().collect();
        self.fireballs = fireballs.into_iter().flatten().collect();
        self.wither_skulls = skulls.into_iter().flatten().collect();
        self.shulker_bullets = bullets.into_iter().flatten().collect();
        self.crystals.list = crystals.into_iter().flatten().collect();
        self.wild_dragons.fireballs = dragon_fireballs.into_iter().flatten().collect();
        self.fireworks = rockets.into_iter().flatten().collect();
        self.eyes = eyes.into_iter().flatten().collect();
        self.tnt = tnt.into_iter().flatten().collect();
        self.clouds = clouds.into_iter().flatten().collect();
        self.decor = decor.into_iter().flatten().collect();
        if self.mobs.len() != mobs_before {
            self.refresh_mob_references();
        }
        out
    }

    /// v1.0 final Track F2: a traveller arrives (`addDuringTeleport`): the
    /// batch's root entity stands at `pos` with its passengers around it as
    /// they were, its motion `vel` (kept when `None`), turned by `turn`
    /// radians, on its portal cooldown. Mobs and carts take this level's
    /// next ids; villagers keep their POI memories with the dimension they
    /// belong to (R13). A player riding the root stays aboard only
    /// with `keep_riders`. Returns the root's vehicle id, if it is a cart,
    /// boat or mount.
    pub fn arrive(
        &mut self,
        batch: &Props,
        pos: DVec3,
        vel: Option<DVec3>,
        turn: f32,
        keep_riders: bool,
    ) -> Option<u32> {
        let mut scratch = Entities::new(0);
        scratch.load_props(&batch.iter().cloned().collect());
        self.arrive_entities(&mut scratch, pos, vel, PortalMove::AcrossLevels { turn }, keep_riders)
    }

    /// A waiting same-level batch still owns its IDs. Use the ordinary
    /// readers so the root and every passenger count, including villagers.
    pub fn reserve_portal_ids(&mut self, batch: &PortalBatch) {
        let mut waiting = Self::new(0);
        for (key, text) in batch.iter() {
            match key.as_str() {
                "minecarts" => waiting.load_minecarts(text),
                "villagers" => waiting.load_villagers(text),
                "nether_mobs" => waiting.load_nether_mobs(text),
                _ => {}
            }
        }
        self.next_cart = self.next_cart.max(waiting.next_cart);
        self.next_uid = self.next_uid.max(waiting.next_uid);
        self.next_villager_id = self.next_villager_id.max(waiting.next_villager_id);
    }

    /// Like [`Self::arrive`], also handling a move within this level.
    pub fn arrive_via(
        &mut self,
        batch: &PortalBatch,
        pos: DVec3,
        vel: Option<DVec3>,
        travel: PortalMove,
        keep_riders: bool,
    ) -> Option<u32> {
        if let PortalMove::AcrossLevels { turn } = travel {
            // `teleportCrossDimension` creates a new entity. Rocket::load
            // preserves the fuse and LeftOwner but resets Entity.tickCount.
            return self.arrive(batch, pos, vel, turn, keep_riders);
        }
        let mut scratch = Entities::new(0);
        if let Some(rocket) = &batch.rocket {
            scratch.fireworks.push(**rocket);
        } else {
            scratch.load_props(&batch.iter().cloned().collect());
        }
        // A queued rocket's shooter may have left or changed local IDs
        // while the exit loaded. Resolve its saved UUID in this level.
        if scratch.fireworks.first().is_some_and(|r| r.identity.origin_uuid.is_some()) {
            scratch.rebind_travelling_mob_ids(self);
        }
        self.arrive_entities(&mut scratch, pos, vel, travel, keep_riders)
    }

    fn tag_departing_memories(&mut self, from: crate::world::terrain::Dimension) {
        // A villager's POI memories are GlobalPoses in the old level.
        for v in self.mobs.iter_mut().filter_map(|m| m.villager.as_mut()) {
            v.tag_memories(from);
        }
    }

    fn clear_source_references(&mut self) {
        use super::mob::goals::Foe;

        // `removeAfterChangingDimensions` removes a leash without a drop.
        // Wait until the crossing succeeds, including for a saved batch.
        self.detach_portal_boat_leashes();
        for m in &mut self.mobs {
            m.leash = None;
            m.leash_pos = None;
            // Both mob loaders have already restored the live target from
            // saved anger. A local UID could name a different resident here.
            // End that grudge too, or its timer can become universal anger.
            let target = match m.kind {
                MobKind::Wolf => m.wolf_target(),
                MobKind::Enderman | MobKind::IronGolem => m.hostile_target(),
                _ => None,
            };
            if matches!(target, Some(Foe::Mob(_))) {
                m.stop_being_angry();
            } else if m.kind == MobKind::Wolf {
                // A player takes precedence if a record has both IDs.
                m.set_wolf_angry_mob(None);
            } else if matches!(m.kind, MobKind::Enderman | MobKind::IronGolem) && m.enderman_angry_mob().is_some() {
                m.set_enderman_angry_mob(None);
            }
            if let Some(bee) = &mut m.bee {
                bee.angry_mob = None;
            }
        }
    }

    /// Move a parked party only once its destination is ready. The level
    /// still owns the originals until this call, even across an autosave.
    pub fn transfer_vehicle(
        &mut self,
        from: &mut Self,
        owner: PlayerId,
        pos: DVec3,
        vel: DVec3,
        turn: f32,
    ) -> Option<u32> {
        let parked = from.unpark(owner)?;
        let mut scratch = Entities::new(0);
        scratch.game_time = from.game_time;
        scratch.minecarts = parked.minecarts;
        scratch.mobs = parked.mobs;
        for i in 0..scratch.minecarts.len() {
            scratch.capture_boat_holder(i, Some(from));
        }
        scratch.tag_departing_memories(from.dimension);
        scratch.reload_parked_mobs();
        self.arrive_entities(&mut scratch, pos, Some(vel), PortalMove::AcrossLevels { turn }, true)
    }

    /// Use both of the level's mob save paths, as for an independent
    /// traveller. A villager going through the generic mob loader would
    /// lose its trades and memories. Restore the original seat order by
    /// the unique IDs assigned when the party was parked.
    fn reload_parked_mobs(&mut self) {
        if self.mobs.is_empty() {
            return;
        }
        let villagers = self.villagers_to_string();
        let others = self.nether_mobs_to_string();
        let mut original = std::mem::take(&mut self.mobs);
        self.load_villagers(&villagers);
        self.load_nether_mobs(&others);
        let mut loaded: FxHashMap<_, _> = self.mobs.drain(..).map(|m| (m.uid, m)).collect();
        for m in &mut original {
            if let Some(fresh) = loaded.remove(&m.uid) {
                *m = fresh;
            } else {
                // Keep a live passenger even if its saved form is invalid.
                m.goals = Default::default();
                m.nav = Default::default();
                m.hurt_by = None;
            }
        }
        self.mobs = original;
    }

    fn arrive_entities(
        &mut self,
        scratch: &mut Self,
        pos: DVec3,
        vel: Option<DVec3>,
        travel: PortalMove,
        keep_riders: bool,
    ) -> Option<u32> {
        let turn = match travel {
            PortalMove::WithinLevel => 0.0,
            PortalMove::AcrossLevels { turn } => {
                scratch.clear_source_references();
                // A legacy batch may have only a numeric owner. Never let
                // that number identify a resident of the destination.
                scratch.rebind_travelling_mob_ids(self);
                turn
            }
        };
        let local = matches!(travel, PortalMove::WithinLevel);
        let owner_arriving = scratch.mobs.iter().any(|m| m.uuid.is_some());
        let root_pos = scratch
            .minecarts
            .first()
            .map(|c| c.pos)
            .or_else(|| scratch.mobs.iter().find(|m| m.riding.is_none()).map(|m| m.pos))
            .or_else(|| scratch.items.first().map(|e| e.pos))
            .or_else(|| scratch.orbs.first().map(|e| e.pos))
            .or_else(|| scratch.arrows.first().map(|e| e.pos))
            .or_else(|| scratch.tridents.first().map(|e| e.pos))
            .or_else(|| scratch.thrown.first().map(|e| e.pos))
            .or_else(|| scratch.potions.first().map(|e| e.pos))
            .or_else(|| scratch.pearls.first().map(|e| e.pos))
            .or_else(|| scratch.fireballs.first().map(|e| e.pos))
            .or_else(|| scratch.wither_skulls.first().map(|e| e.pos))
            .or_else(|| scratch.shulker_bullets.first().map(|e| e.pos))
            .or_else(|| scratch.crystals.list.first().map(|e| e.pos))
            .or_else(|| scratch.wild_dragons.fireballs.first().map(|e| e.pos))
            .or_else(|| scratch.fireworks.first().map(|e| e.pos))
            .or_else(|| scratch.eyes.first().map(|e| e.pos))
            .or_else(|| scratch.tnt.first().map(|e| e.pos))
            .or_else(|| scratch.clouds.first().map(|e| e.pos))
            .or_else(|| scratch.decor.first().map(|e| e.pos))?;
        let delta = pos - root_pos;
        let turned = |v: DVec3| {
            let (s, c) = (-turn as f64).sin_cos();
            DVec3::new(v.x * c - v.z * s, v.y, v.x * s + v.z * c)
        };
        let mut carts: FxHashMap<u32, u32> = FxHashMap::default();
        let mut uids: FxHashMap<u32, u32> = FxHashMap::default();
        let mut vehicle = None;
        for c in &mut scratch.minecarts {
            // A same-level trip kept the original connection.
            if c.leash.is_some() {
                c.portal_leash = None;
            }
            let id = if local { c.id } else { self.next_cart };
            self.next_cart = self.next_cart.max(id.saturating_add(1));
            carts.insert(c.id, id);
            c.id = id;
            c.pos += delta;
            c.previous_pos = c.pos;
            c.vel = vel.unwrap_or_else(|| turned(c.vel));
            c.yaw = (c.yaw + turn).rem_euclid(std::f32::consts::TAU);
            c.portal_cooldown = ENTITY_PORTAL_COOLDOWN;
            if !keep_riders {
                c.rider = None;
                c.second_rider = None;
            }
            vehicle = Some(id);
        }
        for m in &mut scratch.mobs {
            let uid = if local { m.uid } else { self.next_uid };
            self.next_uid = self.next_uid.max(uid.saturating_add(1));
            if m.uid != 0 {
                uids.insert(m.uid, uid);
            }
            m.uid = uid;
            m.pos += delta;
            m.previous_pos = m.pos;
            m.yaw = (m.yaw + turn).rem_euclid(std::f32::consts::TAU);
            m.body_yaw = (m.body_yaw + turn).rem_euclid(std::f32::consts::TAU);
            m.previous_pose = m.pose_values();
            if let Some(v) = &mut m.villager {
                // v1.0 second gap round R13: Java keeps the memories (of the
                // other dimension); those of this one are local again.
                v.untag_memories(self.dimension);
                if !local {
                    v.id = self.next_villager_id;
                }
                self.next_villager_id = self.next_villager_id.max(v.id.saturating_add(1));
            }
            if !keep_riders {
                m.player_passenger = None;
                if let Some(s) = &mut m.mount {
                    s.rider = None;
                    s.passenger = None;
                    s.seats.fill(None);
                }
            }
        }
        for m in &mut scratch.mobs {
            match m.riding {
                Some(r) if r & MOB_VEHICLE != 0 => m.riding = uids.get(&(r & !MOB_VEHICLE)).map(|&u| MOB_VEHICLE | u),
                Some(r) => m.riding = carts.get(&r).copied(),
                None => {
                    m.vel = vel.unwrap_or_else(|| turned(m.vel));
                    m.portal_cooldown = ENTITY_PORTAL_COOLDOWN;
                    if (m.mount.is_some() || m.player_passenger.is_some()) && vehicle.is_none() {
                        vehicle = Some(MOB_VEHICLE | m.uid);
                    }
                }
            }
        }
        for c in &mut scratch.minecarts {
            c.seat_after_portal(&mut scratch.mobs);
        }
        for e in &mut scratch.items {
            e.pos += delta;
            e.previous_pos = e.pos;
            e.vel = vel.unwrap_or_else(|| turned(e.vel));
            e.yaw = (e.yaw + turn).rem_euclid(std::f32::consts::TAU);
            e.portal_cooldown = ENTITY_PORTAL_COOLDOWN;
        }
        for e in &mut scratch.orbs {
            e.pos += delta;
            e.previous_pos = e.pos;
            e.vel = vel.unwrap_or_else(|| turned(e.vel));
            e.yaw = (e.yaw + turn).rem_euclid(std::f32::consts::TAU);
            e.portal_cooldown = ENTITY_PORTAL_COOLDOWN;
        }
        // The projectiles, whose types share these four fields.
        macro_rules! arrive {
            ($($list:ident),*) => {$(for e in &mut scratch.$list {
                e.pos += delta;
                e.previous_pos = e.pos;
                e.vel = vel.unwrap_or_else(|| turned(e.vel));
                e.portal_cooldown = ENTITY_PORTAL_COOLDOWN;
            })*};
        }
        arrive!(arrows, tridents, thrown, potions, pearls, fireballs, shulker_bullets, fireworks, eyes);
        for e in &mut scratch.wither_skulls {
            e.pos += delta;
            e.previous_pos = e.pos;
            e.motion = vel.unwrap_or_else(|| turned(e.motion));
            e.portal_cooldown = ENTITY_PORTAL_COOLDOWN;
        }
        // R8c: a crystal is a new one here (this level's next id), with
        // its beam and plate (`restoreFrom` copies its data).
        for c in std::mem::take(&mut scratch.crystals.list) {
            let id = self.crystals.spawn(c.pos + delta, c.beam, c.show_bottom, c.invulnerable);
            if let Some(n) = self.crystals.get_mut(id) {
                n.map_data = c.map_data;
                n.tags = c.tags;
                n.uuid = c.uuid;
                n.portal_cooldown = ENTITY_PORTAL_COOLDOWN;
            }
        }
        for e in &mut scratch.wild_dragons.fireballs {
            let v = vel.unwrap_or_else(|| turned(e.motion()));
            e.arrive(e.pos + delta, v, ENTITY_PORTAL_COOLDOWN);
            e.bind_owner(self.fight.as_ref(), &self.wild_dragons.dragons);
        }
        self.wild_dragons.fireballs.append(&mut scratch.wild_dragons.fireballs);
        for e in &mut scratch.tnt {
            e.pos += delta;
            e.previous_pos = e.pos;
            e.vel = vel.unwrap_or_else(|| turned(e.vel));
            e.portal_cooldown = ENTITY_PORTAL_COOLDOWN;
            // `PrimedTnt.teleport`: `setUsedPortal(true)`.
            e.used_portal = true;
        }
        for e in &mut scratch.clouds {
            e.pos += delta;
            e.portal_cooldown = ENTITY_PORTAL_COOLDOWN;
            e.forget_local_victims();
        }
        for e in &mut scratch.decor {
            e.pos += delta;
            e.previous_pos = e.pos;
            e.cell = e.pos.floor().as_ivec3();
            e.vel = vel.unwrap_or_else(|| turned(e.vel));
            e.yaw += turn.to_degrees();
            e.portal_cooldown = ENTITY_PORTAL_COOLDOWN;
        }
        self.pearls.append(&mut scratch.pearls);
        self.fireballs.append(&mut scratch.fireballs);
        self.wither_skulls.append(&mut scratch.wither_skulls);
        self.shulker_bullets.append(&mut scratch.shulker_bullets);
        self.fireworks.append(&mut scratch.fireworks);
        self.eyes.append(&mut scratch.eyes);
        self.tnt.append(&mut scratch.tnt);
        self.clouds.append(&mut scratch.clouds);
        self.decor.append(&mut scratch.decor);
        self.mobs.append(&mut scratch.mobs);
        self.minecarts.append(&mut scratch.minecarts);
        self.items.append(&mut scratch.items);
        self.orbs.append(&mut scratch.orbs);
        self.arrows.append(&mut scratch.arrows);
        self.tridents.append(&mut scratch.tridents);
        self.thrown.append(&mut scratch.thrown);
        self.potions.append(&mut scratch.potions);
        // An earlier batch may already be waiting for its owner here.
        if owner_arriving {
            self.refresh_mob_references();
        }
        vehicle
    }

    /// A root cart, boat or living mount. Block-attached cushions and
    /// vehicles which are themselves passengers cannot enter.
    pub fn portal_vehicle(&self, id: u32) -> Option<Vehicle> {
        if id & MOB_VEHICLE != 0 {
            let m = self.mount(id).filter(|m| Self::mob_uses_portals(m))?;
            Some(Vehicle { pos: m.pos, vel: m.vel, yaw: m.yaw, size: size(m.aabb()) })
        } else {
            let c = self.cart(id).filter(|c| c.kind.cushion().is_none())?;
            Some(Vehicle { pos: c.pos, vel: c.vel, yaw: c.yaw, size: size(c.aabb()) })
        }
    }

    /// In seat order, independent of player name or input device.
    pub fn vehicle_riders(&self, id: u32) -> Vec<PlayerId> {
        if let Some(m) = self.mount(id) {
            m.player_riders().collect()
        } else if let Some(c) = self.cart(id) {
            [c.rider, c.second_rider].into_iter().flatten().collect()
        } else {
            Vec::new()
        }
    }

    /// The first passenger's delay applies on entry and on each further
    /// contact with the portal. The ordinary entity step counts down once.
    pub fn mark_ridden_portal(&mut self, id: u32, delay: u16) -> bool {
        let cooldown = if id & MOB_VEHICLE != 0 {
            self.mount_mut(id).map(|m| &mut m.portal_cooldown)
        } else {
            self.cart_mut(id).map(|c| &mut c.portal_cooldown)
        };
        cooldown.is_some_and(|ticks| std::mem::replace(ticks, delay) == 0)
    }

    /// The box of the vehicle `id` (a cart, boat or mount).
    pub fn vehicle_aabb(&self, id: u32) -> Option<(DVec3, DVec3)> {
        if id & MOB_VEHICLE != 0 { self.mount(id).map(|m| m.aabb()) } else { self.cart(id).map(|c| c.aabb()) }
    }

    /// The motion of the vehicle `id` (a cart, boat or mount).
    pub fn vehicle_vel(&self, id: u32) -> Option<DVec3> {
        if id & MOB_VEHICLE != 0 { self.mount(id).map(|m| m.vel) } else { self.cart(id).map(|c| c.vel) }
    }

    /// Include players on a passenger of this vehicle, e.g. a mob someone
    /// attached with `/ride`. The host's trip accepts no other players.
    pub fn vehicle_has_other_riders(&self, id: u32, host: PlayerId) -> bool {
        if self.ridden_ancestors().contains(&id) {
            return true;
        }
        let other = |p: Option<PlayerId>| p.is_some_and(|p| p != host);
        if id & MOB_VEHICLE != 0 {
            self.mount(id).is_some_and(|m| m.player_riders().any(|p| p != host))
        } else {
            self.cart(id).is_some_and(|c| other(c.rider) || other(c.second_rider))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Stack;
    use crate::item::Item;

    mod vehicles;

    #[test]
    fn a_departure_arrives_with_new_ids_and_its_cooldown() {
        let mut from = Entities::new(1);
        from.spawn(MobKind::Pig, DVec3::new(0.5, 70.0, 0.5));
        from.ensure_mob_ids();
        let cart = from.spawn_cart(super::super::minecart::CartKind::Rideable, DVec3::new(4.5, 70.0, 0.5));
        from.mobs[0].riding = Some(cart);
        from.drop_from_block(Stack::new(Item::DIAMOND, 3), IVec3::new(8, 70, 0));
        let i = from.minecarts.iter().position(|c| c.id == cart).unwrap();
        let departures = from.take_roots(vec![(Root::Cart(i), PortalKind::Nether, IVec3::new(4, 70, 0))]);
        assert_eq!(departures.len(), 1);
        assert!(from.minecarts.is_empty() && from.mobs.is_empty(), "the cart takes its passenger");
        assert_eq!(from.items.len(), 1, "the item stays");
        let mut to = Entities::new(2);
        to.spawn(MobKind::Cow, DVec3::new(0.5, 70.0, 0.5));
        to.ensure_mob_ids();
        let cow = to.mobs[0].uid;
        let at = DVec3::new(100.5, 40.0, -7.5);
        let id = to.arrive(&departures[0].batch, at, None, 0.0, false).expect("a cart");
        let c = to.cart(id).unwrap();
        assert_eq!((c.pos, c.portal_cooldown), (at, ENTITY_PORTAL_COOLDOWN));
        let pig = to.mobs.iter().find(|m| m.kind == MobKind::Pig).unwrap();
        assert_ne!(pig.uid, cow, "the pig takes a new uid here");
        assert_eq!(pig.riding, Some(id), "and still rides its cart");
        assert!((pig.pos - DVec3::new(96.5, 40.0, -7.5)).length() < 1e-9, "beside it as before");
    }

    fn world() -> World {
        let mut w =
            World::new_headless(std::sync::Arc::new(crate::world::terrain::Generator::new(3)), Default::default(), 2);
        w.load_test_column(glam::IVec2::ZERO, 64);
        w
    }

    #[test]
    fn only_a_new_rocket_restarts_the_collision_margin_after_portal_travel() {
        use crate::entity::{Ctx, Target, firework::Rocket, minecart::CartKind};
        let w = world();
        let mut from = Entities::new(1);
        let owner = PlayerId(7);
        let launch = DVec3::new(1.5, 70.25, 2.5);
        let ctx = Ctx::overworld(vec![Target::new(owner, launch, true)], 1.);
        let stack = Stack::new(crate::content::fireworks::FIREWORK_ROCKET, 1);
        let mut rocket = Rocket::shot(launch, &stack, Some(owner), DVec3::X, 1., 0., &mut from.rng);
        rocket.lifetime = 9;
        from.fireworks.push(rocket);
        let tick = |e: &mut Entities| e.update_fireworks(&w, &ctx, &Default::default(), &mut vec![]);
        for _ in 0..8 {
            tick(&mut from);
        }
        let trip = from.take_roots(vec![(Root::Rocket(0), PortalKind::Gateway, IVec3::ZERO)]).pop().unwrap();
        let saved = PortalBatch::from(trip.batch.saved.clone());
        let exit = DVec3::new(4.5, 70.25, 8.5);
        // Only the old projectile's 0.3 margin reaches this boat. A
        // cancelled trip, too, returns the live projectile to its level.
        for (batch, travel, at, hits) in [
            (&trip.batch, PortalMove::WithinLevel, exit, true),
            (&trip.batch, PortalMove::WithinLevel, trip.pos, true),
            (&trip.batch, PortalMove::AcrossLevels { turn: 0. }, exit, false),
            (&saved, PortalMove::WithinLevel, exit, false),
        ] {
            let mut to = Entities::new(2);
            to.arrive_via(batch, at, None, travel, false);
            let r = to.fireworks[0];
            assert_eq!((r.pos, r.previous_pos, r.vel), (at, at, rocket.vel));
            assert_eq!((r.life, r.lifetime, r.owner, r.left_owner), (8, 9, Some(owner), true));
            to.spawn_cart(CartKind::Boat { wood: 0, chest: false }, at + DVec3::new(1., -0.25, 0.8875));
            tick(&mut to);
            assert_eq!(to.fireworks.is_empty(), hits, "{travel:?}, at {at}");
            if !hits {
                assert_eq!(to.fireworks[0].life, 9);
                tick(&mut to);
                assert!(to.fireworks.is_empty(), "the original fuse still expires");
            }
        }
    }

    #[test]
    fn a_gateway_keeps_the_last_deflector_and_mob_owner_local_to_the_rocket() {
        use crate::entity::{Ctx, firework::Rocket};
        let w = world();
        let ctx = Ctx::overworld(vec![], 1.);
        let mut from = Entities::new(1);
        let launch = DVec3::new(2.5, 70.25, 2.5);
        let at = launch + DVec3::X * 3.;
        from.spawn(MobKind::Villager, launch);
        from.spawn(MobKind::Breeze, at);
        from.ensure_mob_ids();
        let owner = from.mobs[0].uid;
        let stack = Stack::new(crate::content::fireworks::FIREWORK_ROCKET, 1);
        let mut rocket = Rocket::shot(launch, &stack, None, DVec3::X, 4., 0., &mut from.rng);
        rocket.shooter = Some(owner);
        from.fireworks.push(rocket);
        let tick = |e: &mut Entities| e.update_fireworks(&w, &ctx, &Default::default(), &mut vec![]);
        tick(&mut from);
        assert_eq!(from.fireworks[0].vel, -DVec3::X * 2.);
        let trip = from.take_roots(vec![(Root::Rocket(0), PortalKind::Nether, IVec3::ZERO)]).pop().unwrap();
        from.arrive_via(&trip.batch, trip.pos, None, PortalMove::WithinLevel, false);
        assert_eq!((from.fireworks[0].shooter, from.fireworks[0].left_owner), (Some(owner), false));
        tick(&mut from);
        assert_eq!(from.fireworks[0].vel, trip.vel, "the same breeze cannot turn it twice");

        let mut to = Entities::new(2);
        to.spawn(MobKind::Cow, launch);
        to.spawn(MobKind::Breeze, at);
        to.ensure_mob_ids();
        assert_eq!(to.mobs[0].uid, owner);
        assert_eq!(to.mobs[1].uid, from.mobs[1].uid);
        to.arrive_via(&trip.batch, trip.pos, None, PortalMove::AcrossLevels { turn: 0. }, false);
        let r = to.fireworks[0];
        assert_eq!((r.shooter, r.left_owner, r.life), (None, false, 1));
        assert!(r.identity.origin_uuid.is_some());
        assert_eq!(r.identity.origin_uuid, from.mobs[0].uuid);
        tick(&mut to);
        assert_eq!(to.fireworks[0].vel, DVec3::X, "a new breeze may deflect despite the reused uid");
    }

    #[test]
    fn travelling_shots_follow_their_mobs_in_either_arrival_order() {
        use crate::entity::objects::Object;
        use crate::entity::relations::Reference;
        use crate::entity::trident::Owner;

        let at = DVec3::new(4.5, 65., 4.5);
        let mut w = world();
        let mut from = Entities::new(1);
        from.spawn(MobKind::Cow, at);
        from.spawn(MobKind::Pig, at);
        from.ensure_mob_ids();
        let (owner, target) = (from.mobs[0].uid, from.mobs[1].uid);
        let mut origins = Vec::new();
        let mut roots = Vec::new();
        for (object, root) in [
            (Object::Arrow { spectral: false }, Root::Arrow(0)),
            (Object::Trident, Root::Trident(0)),
            (Object::Thrown(crate::entity::thrown::Kind::Snowball), Root::Thrown(0)),
            (Object::Potion { lingering: false }, Root::Potion(0)),
            (Object::Fireball { large: true }, Root::Fireball(0)),
            (Object::Skull, Root::Skull(0)),
            (Object::Bullet, Root::Bullet(0)),
            (Object::Rocket, Root::Rocket(0)),
            (Object::Tnt, Root::Tnt(0)),
            (Object::Item, Root::Item(0)),
        ] {
            let key = from.spawn_object(&mut w, object, at, Some(Stack::new(Item::DIAMOND, 1)), None).unwrap();
            // Natural shots start with just the local uid.
            let origin = Reference::Origin(key);
            origin.set(&mut from, Default::default(), Some(Owner::Mob(owner)));
            assert_eq!(origin.actor(&from), Some(Owner::Mob(owner)), "{object:?}");
            origins.push(origin);
            roots.push((root, PortalKind::Nether, IVec3::ZERO));
        }
        let aim = Reference::BulletTarget(0);
        aim.set(&mut from, Default::default(), Some(Owner::Mob(target)));
        for i in 0..2 {
            roots.push((Root::Mob(i), PortalKind::Nether, IVec3::ZERO));
        }
        let gone = from.take_roots(roots);
        let (shots, mobs) = gone.split_at(origins.len());
        let reload = |e: &mut Entities| {
            let mut props = std::collections::BTreeMap::new();
            e.save_props(&mut props);
            *e = Entities::new(3);
            e.load_props(&props);
        };
        let blame = |e: &Entities| {
            crate::entity::tnt::blast_cause(e.tnt[0].owner, |uid| e.mobs.iter().find(|m| m.uid == uid).map(|m| m.kind))
                .0
                .by
        };
        for owners_first in [false, true] {
            let mut to = Entities::new(2);
            to.spawn(MobKind::Sheep, at);
            to.spawn(MobKind::Sheep, at);
            to.ensure_mob_ids();
            assert_eq!((to.mobs[0].uid, to.mobs[1].uid), (owner, target));
            let arrive = |e: &mut Entities, batches: &[Departure]| {
                for d in batches {
                    e.arrive(&d.batch, at, None, 0., false);
                }
            };
            if owners_first {
                arrive(&mut to, mobs);
            }
            arrive(&mut to, shots);
            reload(&mut to);
            if !owners_first {
                assert!(origins.iter().all(|r| r.actor(&to).is_none() && r.uuid(&to).is_some()));
                assert_eq!(aim.actor(&to), None);
                assert_eq!(blame(&to), None);
                arrive(&mut to, mobs);
            }
            let cow = to.mobs.iter().find(|m| m.kind == MobKind::Cow).unwrap();
            let pig = to.mobs.iter().find(|m| m.kind == MobKind::Pig).unwrap();
            assert_ne!(cow.uid, owner);
            assert_ne!(pig.uid, target);
            assert!(cow.uuid.is_some() && pig.uuid.is_some());
            for origin in &origins {
                assert_eq!(origin.uuid(&to), cow.uuid);
                assert_eq!(origin.actor(&to), Some(Owner::Mob(cow.uid)));
            }
            assert_eq!(blame(&to), Some(Owner::Mob(cow.uid)));
            assert_eq!(aim.uuid(&to), pig.uuid);
            assert_eq!(aim.actor(&to), Some(Owner::Mob(pig.uid)));
        }
    }

    #[test]
    fn a_travelling_mob_arrow_hits_a_resident_with_the_shooters_old_number() {
        use crate::entity::{Arrow, Ctx, EntityEvent, projectile_tick::ProjectileTick};
        use crate::physics::test_util::Grid;
        use crate::world::terrain::Dimension;
        let world = Grid::flat(0);
        let ctx = Ctx { dimension: Dimension::Nether, ..Ctx::overworld(vec![], 1.) };
        let feet = DVec3::new(0.5, 1., 0.5);
        let victim = feet + DVec3::X * 4.;
        let mut from = Entities::new(1);
        from.spawn(MobKind::Piglin, feet);
        from.ensure_mob_ids();
        let uid = from.mobs[0].uid;
        let mut arrow = Arrow::aimed(feet + DVec3::Y, victim + DVec3::Y, "was shot by a piglin", &mut from.rng);
        arrow.shooter = Some(uid);
        from.arrows.push(arrow);
        let shots = from.take_roots(vec![(Root::Arrow(0), PortalKind::Nether, IVec3::ZERO)]);
        let mobs = from.take_roots(vec![(Root::Mob(0), PortalKind::Nether, IVec3::ZERO)]);
        for together in [false, true] {
            let mut to = Entities::new(2);
            to.spawn(MobKind::Cow, victim);
            to.ensure_mob_ids();
            assert_eq!(to.mobs[0].uid, uid);
            to.arrive(&shots[0].batch, feet + DVec3::Y, Some(DVec3::X * 30.), 0., false);
            if together {
                to.arrive(&mobs[0].batch, feet, None, 0., false);
            }
            let mut events = Vec::new();
            let mut arrow = to.arrows.pop().unwrap();
            let boss = Default::default();
            for _ in 0..6 {
                let mut tick = ProjectileTick::at(&world, &ctx, &mut to.mobs, &boss, &mut to.rng, &mut events);
                if !arrow.update(&mut tick, &[], None) {
                    break;
                }
            }
            let credit = events.iter().find_map(|ev| match ev {
                EntityEvent::MobHit { target, attacker, .. } => Some((*target, *attacker)),
                _ => None,
            });
            assert_eq!(credit, together.then(|| (uid, to.mobs[1].uid)));
            to.resolve_mob_hits(&mut events);
            assert!(to.mobs[0].health < MobKind::Cow.max_health());
            if together {
                assert_eq!(to.mobs[1].health, MobKind::Piglin.max_health());
            }
        }
    }

    #[test]
    fn a_legacy_batch_with_only_a_shooter_number_cannot_claim_a_resident() {
        use crate::entity::Arrow;
        let at = DVec3::new(4.5, 65., 4.5);
        let mut to = Entities::new(2);
        to.spawn(MobKind::Sheep, at);
        to.ensure_mob_ids();
        let mut old = Entities::new(1);
        old.arrows.push(Arrow::mob_shot(
            at,
            DVec3::X,
            crate::simulation::damage::Cause::SKELETON_ARROW,
            to.mobs[0].uid,
        ));
        let mut props = std::collections::BTreeMap::new();
        old.save_props(&mut props);
        to.arrive(&props.into_iter().collect(), at, None, 0., false);
        assert_eq!(to.arrows[0].shooter, None);
        assert!(!to.arrows[0].origin_uuid.is_some());
    }

    #[test]
    fn mobs_and_items_go_through_a_portal_on_the_next_tick_then_cool_down() {
        let mut w = world();
        let portal = IVec3::new(4, 65, 4);
        w.set_block(portal, Block::NETHER_PORTAL);
        let mut e = Entities::new(1);
        e.spawn(MobKind::Cow, DVec3::new(4.5, 65.0, 4.5));
        e.drop_from_block(Stack::new(Item::DIAMOND, 1), portal);
        e.items[0].pos = DVec3::new(4.5, 65.0, 4.5);
        e.ensure_mob_ids();
        let (gone, refused) = e.portal_departures(&w, false, &mut Gateways::default());
        assert!(gone.is_empty(), "the rule refuses the trip into the Nether");
        assert_eq!(refused.len(), 2);
        assert_eq!(e.mobs[0].portal_cooldown, ENTITY_PORTAL_COOLDOWN, "set again as it is refused");
        // On cooldown, standing inside only restarts it.
        let (gone, _) = e.portal_departures(&w, true, &mut Gateways::default());
        assert!(gone.is_empty());
        assert_eq!(e.mobs[0].portal_cooldown, ENTITY_PORTAL_COOLDOWN - 1);
        e.mobs[0].portal_cooldown = 0;
        e.items[0].portal_cooldown = 0;
        let (gone, _) = e.portal_departures(&w, true, &mut Gateways::default());
        assert_eq!(gone.len(), 2);
        assert!(gone.iter().all(|d| d.kind == PortalKind::Nether && d.entry == portal));
        assert!(e.mobs.is_empty() && e.items.is_empty());
        // The Wither, a mob riding and a sleeping villager never use portals.
        e.spawn(MobKind::Wither, DVec3::new(4.5, 65.0, 4.5));
        assert!(!Entities::mob_uses_portals(&e.mobs[0]));
    }

    /// R8b: pearls, fireballs, Wither skulls, shulker bullets, rockets,
    /// eyes of ender, primed TNT, clouds and armor stands use portals as
    /// Java's do (`canUsePortal`): each leaves as its own batch, arrives on
    /// its cooldown (TNT having `usedPortal`), and a save keeps each
    /// cooldown (`PortalCooldown`). Item frames and paintings never move.
    #[test]
    fn projectiles_tnt_clouds_and_armor_stands_go_through_portals() {
        let mut w = world();
        let portal = IVec3::new(4, 65, 4);
        w.set_block(portal, Block::NETHER_PORTAL);
        let at = DVec3::new(4.5, 65.2, 4.5);
        let mut e = Entities::new(1);
        let mut pearl = super::super::pearl::Pearl::thrown(PlayerId::HOST, at, DVec3::X, DVec3::ZERO, &mut e.rng);
        pearl.pos = at;
        e.pearls.push(pearl);
        e.fireballs.push(super::super::fireball::Fireball::large(at, DVec3::X));
        e.wither_skulls.push(super::super::wither::Skull::new(at, DVec3::X, true, None));
        // v1.2 Track 4: a bullet takes its portal inside its own tick, so
        // it is bound here as its move would leave it.
        let mut bullet = super::super::shulker::Bullet::replica(at, at);
        bullet.portal_bound = Some((PortalKind::Nether, portal));
        e.shulker_bullets.push(bullet);
        e.fireworks.push(super::super::firework::Rocket::replica(at, at));
        e.eyes.push(super::super::eye::EnderEye::signalled(at, at + DVec3::X * 100.0, true));
        e.tnt.push(super::super::tnt::PrimedTnt::new(at, DVec3::ZERO, 3.0));
        e.clouds.push(super::super::lingering::Cloud::new(at, crate::potion::Potion(1), None));
        e.decor.push(super::super::decor::Decor::dispensed_stand(portal, 90.0));
        let frame = super::super::decor::Decor::structure_frame(portal, IVec3::X, Stack::new(Item::DIAMOND, 1));
        e.decor.push(frame);
        let (mut gone, refused) = e.portal_departures(&w, true, &mut Gateways::default());
        assert!(refused.is_empty());
        assert_eq!(gone.len(), 8, "the bullet isn't the start of tick's: {gone:?}");
        assert_eq!(e.shulker_bullets.len(), 1);
        let (bullets, refused) = e.bound_bullet_departures();
        assert!(refused.is_empty());
        gone.extend(bullets);
        assert_eq!(gone.len(), 9, "{gone:?}");
        assert!(gone.iter().all(|d| d.kind == PortalKind::Nether && d.entry == portal));
        assert!(e.pearls.is_empty() && e.fireballs.is_empty() && e.wither_skulls.is_empty());
        assert!(e.shulker_bullets.is_empty() && e.fireworks.is_empty() && e.eyes.is_empty());
        assert!(e.tnt.is_empty() && e.clouds.is_empty());
        assert_eq!(e.decor.len(), 1, "the frame stays");
        assert!(e.decor[0].is_hanging());
        let mut to = Entities::new(2);
        let there = DVec3::new(-30.5, 40.0, 12.5);
        for d in &gone {
            to.arrive(&d.batch, there, None, 0.0, false);
        }
        assert_eq!(to.pearls.len(), 1);
        assert_eq!(to.pearls[0].owner, Some(PlayerId::HOST), "a pearl keeps its owner");
        assert!(to.tnt[0].used_portal, "`PrimedTnt.teleport` sets `usedPortal`");
        let cooldowns = [
            to.pearls[0].portal_cooldown,
            to.fireballs[0].portal_cooldown,
            to.wither_skulls[0].portal_cooldown,
            to.shulker_bullets[0].portal_cooldown,
            to.fireworks[0].portal_cooldown,
            to.eyes[0].portal_cooldown,
            to.tnt[0].portal_cooldown,
            to.clouds[0].portal_cooldown,
            to.decor[0].portal_cooldown,
        ];
        assert_eq!(cooldowns, [ENTITY_PORTAL_COOLDOWN; 9]);
        assert!((to.decor[0].pos - DVec3::new(-30.5, 40.0, 12.5)).length() < 1e-3, "{:?}", to.decor[0].pos);
        assert!((to.tnt[0].pos - there).length() < 1e-9 && (to.clouds[0].pos - there).length() < 1e-9);
        // A save keeps every cooldown (the pearl's with its owner's data).
        let mut props = std::collections::BTreeMap::new();
        to.save_props(&mut props);
        let mut back = Entities::new(3);
        back.load_props(&props);
        let pearl = super::super::pearl::Pearl::load(&to.pearls[0].save()).unwrap();
        let cooldowns = [
            pearl.portal_cooldown,
            back.fireballs[0].portal_cooldown,
            back.wither_skulls[0].portal_cooldown,
            back.shulker_bullets[0].portal_cooldown,
            back.fireworks[0].portal_cooldown,
            back.eyes[0].portal_cooldown,
            back.tnt[0].portal_cooldown,
            back.clouds[0].portal_cooldown,
            back.decor[0].portal_cooldown,
        ];
        assert_eq!(cooldowns, [ENTITY_PORTAL_COOLDOWN; 9]);
        // Without a running cooldown an armor stand's record keeps its form.
        back.decor[0].portal_cooldown = 0;
        assert!(!back.decor_to_string().contains("pc="));
    }

    /// R8c: End crystals (`EndCrystal.tick` calls `handlePortal`) and
    /// dragon fireballs (`AbstractHurtingProjectile.tick`), the fight's and
    /// those no fight owns, go through portals; each arrives on its
    /// cooldown, which a save keeps (save/reload), and the fireball keeps
    /// its motion and age.
    #[test]
    fn end_crystals_and_dragon_fireballs_go_through_portals() {
        let mut w = world();
        let portal = IVec3::new(4, 65, 4);
        w.set_block(portal, Block::NETHER_PORTAL);
        let at = DVec3::new(4.5, 65.2, 4.5);
        let mut e = Entities::new(1);
        let id = e.crystals.place(at);
        e.crystals.get_mut(id).unwrap().beam = Some(IVec3::new(0, 80, 0));
        let mut ball = super::super::dragon::DragonFireball::new(at, DVec3::X);
        ball.vel = DVec3::new(0.3, 0.0, 0.0);
        e.wild_dragons.fireballs.push(ball);
        // Elsewhere, a crystal stays.
        e.crystals.place(DVec3::new(10.5, 66.0, 10.5));
        let (gone, refused) = e.portal_departures(&w, true, &mut Gateways::default());
        assert!(refused.is_empty());
        assert_eq!(gone.len(), 2, "{gone:?}");
        assert!(gone.iter().all(|d| d.kind == PortalKind::Nether && d.entry == portal));
        assert_eq!(e.crystals.len(), 1);
        assert!(e.wild_dragons.fireballs.is_empty());
        // The fight's fireballs step beside the gateways.
        let mut fight_balls = vec![super::super::dragon::DragonFireball::new(at, DVec3::Z)];
        let (more, kept) = fight_fireball_departures(&w, &mut fight_balls, true, &mut Gateways::default());
        assert!(fight_balls.is_empty() && kept.is_empty());
        assert_eq!(more.len(), 1);
        // A refused Nether trip keeps it, on its cooldown.
        let mut refused_balls = vec![super::super::dragon::DragonFireball::new(at, DVec3::Z)];
        let (none, kept) = fight_fireball_departures(&w, &mut refused_balls, false, &mut Gateways::default());
        assert!(none.is_empty() && kept.len() == 1 && refused_balls.len() == 1);
        assert_eq!(refused_balls[0].portal_cooldown, ENTITY_PORTAL_COOLDOWN);
        let mut to = Entities::new(2);
        let there = DVec3::new(-30.5, 40.0, 12.5);
        for d in gone.iter().chain(&more) {
            to.arrive(&d.batch, there, None, 0.0, false);
        }
        assert_eq!(to.crystals.len(), 1);
        let c = &to.crystals.list[0];
        assert!((c.pos - there).length() < 1e-9);
        assert_eq!((c.beam, c.show_bottom, c.portal_cooldown), (Some(IVec3::new(0, 80, 0)), false, 300));
        assert_eq!(to.wild_dragons.fireballs.len(), 2);
        assert!(to.wild_dragons.fireballs.iter().all(|f| f.portal_cooldown == ENTITY_PORTAL_COOLDOWN));
        assert!((to.wild_dragons.fireballs[0].motion() - DVec3::new(0.3, 0.0, 0.0)).length() < 1e-9);
        // A save keeps them and their cooldowns; older saves' crystals (five
        // fields) load at 0.
        let mut props = std::collections::BTreeMap::new();
        to.save_props(&mut props);
        let mut back = Entities::new(3);
        back.load_props(&props);
        assert_eq!(back.crystals.list[0].portal_cooldown, 300);
        assert_eq!(back.wild_dragons.fireballs.len(), 2);
        assert!(back.wild_dragons.fireballs.iter().all(|f| f.portal_cooldown == ENTITY_PORTAL_COOLDOWN));
        assert!((back.wild_dragons.fireballs[0].pos - there).length() < 1e-9);
        let mut old = Entities::new(4);
        old.crystals.load("1.5 70 2.5 - 1");
        assert_eq!((old.crystals.len(), old.crystals.list[0].portal_cooldown), (1, 0));
        back.crystals.list[0].portal_cooldown = 0;
        assert_eq!(back.crystals.serialize().split(' ').count(), 5, "no cooldown, the older form");
    }

    /// R8c: `ShulkerBullet.tick` checks the portal again after its move: a
    /// bullet whose move ends in a portal goes (at its next portal step)
    /// without its hit.
    #[test]
    fn a_shulker_bullet_entering_a_portal_skips_its_hit() {
        let mut w = world();
        let portal = IVec3::new(4, 65, 4);
        w.set_block(portal, Block::NETHER_PORTAL);
        assert!(touched_portal(&w, DVec3::new(4.3, 65.1, 4.3), DVec3::new(4.6, 65.4, 4.6)).is_some());
        assert!(touched_portal(&w, DVec3::new(6.3, 65.1, 4.3), DVec3::new(6.6, 65.4, 4.6)).is_none());
    }

    #[test]
    fn the_portal_step_counts_its_cooldown_down_outside() {
        let w = world();
        let mut cd = 5u16;
        let b = (DVec3::new(0.2, 66.0, 0.2), DVec3::new(0.8, 67.0, 0.8));
        assert_eq!(step(&w, b, true, &mut cd, &mut |_| true), None);
        assert_eq!(cd, 4);
    }

    /// R9: Java saves `PortalCooldown` with every entity: a mob, item, orb
    /// and cart saved and reloaded within their cooldown can't go straight
    /// back, and an item and orb keep their random yaw (`Rotation`).
    #[test]
    fn portal_cooldowns_and_yaws_survive_a_save_and_reload() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Cow, DVec3::new(0.5, 70.0, 0.5));
        e.drop_from_block(Stack::new(Item::DIAMOND, 2), IVec3::new(4, 70, 0));
        let orb = crate::entity::XpOrb::new(3, DVec3::new(8.5, 70.0, 0.5), &mut e.rng);
        e.orbs.push(orb);
        e.spawn_cart(super::super::minecart::CartKind::Rideable, DVec3::new(12.5, 70.0, 0.5));
        e.mobs[0].portal_cooldown = 211;
        e.items[0].portal_cooldown = 7;
        e.orbs[0].portal_cooldown = 300;
        e.minecarts[0].portal_cooldown = 1;
        let (item_yaw, orb_yaw) = (e.items[0].yaw, e.orbs[0].yaw);
        let mut props = std::collections::BTreeMap::new();
        e.save_props(&mut props);
        let mut back = Entities::new(2);
        back.load_props(&props);
        assert_eq!(back.mobs[0].portal_cooldown, 211);
        assert_eq!(back.items[0].portal_cooldown, 7);
        assert_eq!(back.orbs[0].portal_cooldown, 300);
        assert_eq!(back.minecarts[0].portal_cooldown, 1);
        assert!((back.items[0].yaw - item_yaw).abs() < 1e-3, "{} {}", back.items[0].yaw, item_yaw);
        assert!((back.orbs[0].yaw - orb_yaw).abs() < 1e-3);
        // Records without a cooldown keep their older form, and load at 0.
        e.mobs[0].portal_cooldown = 0;
        e.items[0].portal_cooldown = 0;
        e.minecarts[0].portal_cooldown = 0;
        assert!(!e.items[0].serialize().contains("pc="));
        assert!(!e.minecarts[0].serialize().contains("pc="));
        assert!(crate::entity::nether::save_mob(&e.mobs[0]).get("portal_cooldown").is_none());
        // An older record: position, age and stack only.
        let full = e.items[0].serialize();
        let old_item = full.split(',').take(5).collect::<Vec<_>>().join(",");
        let item = crate::entity::ItemEntity::deserialize(&old_item, &mut e.rng).expect("an older item");
        assert_eq!((item.portal_cooldown, item.stack), (0, e.items[0].stack));
    }

    /// R9: an entity in a loaded chunk that doesn't tick entities takes no
    /// portal step, and its cooldown waits (Java ticks only the entities of
    /// entity-ticking chunks).
    #[test]
    fn entities_beyond_the_simulation_distance_take_no_portal_step() {
        let mut w = world();
        let portal = IVec3::new(4, 65, 4);
        w.set_block(portal, Block::NETHER_PORTAL);
        w.set_simulation_players_with_host(Some(DVec3::new(50_000.5, 70.0, 0.5)), [], [false]);
        let mut cd = 5u16;
        let b = (DVec3::new(4.2, 65.0, 4.2), DVec3::new(4.8, 66.0, 4.8));
        assert!(!w.is_entity_ticking(portal));
        assert_eq!(step(&w, b, true, &mut cd, &mut |_| true), None);
        assert_eq!(cd, 5, "nothing ticks there");
        w.set_simulation_players_with_host(Some(DVec3::new(4.5, 65.0, 4.5)), [], [false]);
        cd = 0;
        assert_eq!(step(&w, b, true, &mut cd, &mut |_| true), Some((PortalKind::Nether, portal)));
    }

    #[test]
    fn a_ride_attachment_cannot_portal_away_under_its_player() {
        let mut w = world();
        w.set_block(IVec3::new(4, 65, 4), Block::NETHER_PORTAL);
        let mut e = Entities::new(1);
        e.spawn(MobKind::Cow, DVec3::new(4.5, 65.0, 4.5));
        e.ensure_mob_ids();
        e.mobs[0].player_passenger = Some(PlayerId::HOST);
        let vehicle = e.mount_for_player(PlayerId::HOST).unwrap();
        assert!(e.portal_departures(&w, true, &mut Gateways::default()).0.is_empty());
        // A host travelling with the vehicle receives its new level ID.
        let v = e.take_vehicle(vehicle).unwrap();
        let mut to = Entities::new(2);
        let pos = DVec3::new(42.5, 70.0, 10.5);
        let id = to.arrive(&v.batch, pos, None, 0.0, true).unwrap();
        assert_eq!(to.mount_for_player(PlayerId::HOST), Some(id));
        // An independent arrival cannot create a player in the destination.
        let mut alone = Entities::new(3);
        alone.arrive(&v.batch, pos, None, 0.0, false);
        assert_eq!(alone.mobs.len(), 1);
        assert_eq!(alone.mount_for_player(PlayerId::HOST), None);
    }

    mod anger {
        use super::*;
        use crate::entity::{minecart::CartKind, mob::goals::Foe};

        const KINDS: [MobKind; 3] = [MobKind::Wolf, MobKind::Enderman, MobKind::IronGolem];

        fn levels(kind: MobKind) -> (Entities, Entities) {
            let mut from = Entities::new(1);
            from.spawn(MobKind::Zombie, DVec3::X * 8.);
            from.spawn(kind, DVec3::ZERO);
            from.ensure_mob_ids();
            let uid = from.mobs[0].uid;
            let m = &mut from.mobs[1];
            m.persistent = true;
            m.hurt_by = Some((Foe::Mob(uid), 1));
            m.provoked = 10.;
            if kind == MobKind::Wolf {
                m.set_wolf_angry_mob(Some(uid));
            } else {
                m.set_enderman_angry_mob(Some(uid));
            }

            let mut to = Entities::new(2);
            to.spawn(MobKind::Cow, DVec3::X);
            to.ensure_mob_ids();
            assert_eq!(to.mobs[0].uid, uid, "the cow reuses the zombie's local ID");
            (from, to)
        }

        fn targets(m: &Mob) -> (Option<Foe>, Option<u32>) {
            if m.kind == MobKind::Wolf {
                (m.wolf_target(), m.wolf_angry_mob())
            } else {
                (m.hostile_target(), m.enderman_angry_mob())
            }
        }

        fn check_arrival(to: &Entities, kind: MobKind) {
            let check = |level: &Entities| {
                let m = level.mobs.iter().find(|m| m.kind == kind).unwrap();
                assert_eq!(targets(m), (None, None), "{kind:?} must not target the cow");
                assert!(m.hurt_by.is_none());
                assert_eq!(m.provoked, 0., "mob anger must not turn into universal anger");
            };
            check(to);
            let mut saved = Default::default();
            to.save_props(&mut saved);
            let mut reopened = Entities::new(2);
            reopened.load_props(&saved);
            check(&reopened);
        }

        #[test]
        fn a_parked_crossing_keeps_seats_but_forgets_targets_from_the_old_level() {
            for kind in KINDS {
                let (mut from, mut to) = levels(kind);
                let rider = PlayerId(7);
                let boat = from.spawn_cart(CartKind::Boat { wood: 0, chest: false }, DVec3::ZERO);
                from.cart_mut(boat).unwrap().rider = Some(rider);
                from.mobs[1].riding = Some(boat);
                assert!(from.park_riders(boat, &[rider]));
                let id = to.transfer_vehicle(&mut from, rider, DVec3::Y, DVec3::ZERO, 0.0).unwrap();
                assert_eq!(to.vehicle_riders(id), [rider]);
                assert_eq!(to.mobs[1].riding, Some(id));
                check_arrival(&to, kind);
            }
        }

        #[test]
        fn ordinary_travellers_keep_mob_targets_only_within_the_same_level() {
            for kind in KINDS {
                let (mut from, mut to) = levels(kind);
                let uid = from.mobs[0].uid;
                let trip = from.take_roots(vec![(Root::Mob(1), PortalKind::Nether, IVec3::ZERO)]).pop().unwrap();
                from.arrive_via(&trip.batch, DVec3::Y, None, PortalMove::WithinLevel, false);
                assert_eq!(targets(&from.mobs[1]), (Some(Foe::Mob(uid)), Some(uid)), "{kind:?}");
                assert_eq!(from.mobs[1].provoked, 10.);
                to.arrive(&trip.batch, DVec3::Y, None, 0., false);
                check_arrival(&to, kind);
            }
        }

        #[test]
        fn a_player_target_takes_precedence_over_a_stale_mob_id() {
            let player = PlayerId(7);
            for kind in KINDS {
                let (mut from, mut to) = levels(kind);
                from.mobs[1].angry_player = Some(player);
                let trip = from.take_roots(vec![(Root::Mob(1), PortalKind::Nether, IVec3::ZERO)]).pop().unwrap();
                to.arrive(&trip.batch, DVec3::Y, None, 0., false);
                let m = &to.mobs[1];
                assert_eq!(targets(m), (Some(Foe::Player(player)), None), "{kind:?}");
                assert_eq!(m.angry_player, Some(player));
                assert_eq!(m.provoked, 10.);
            }
        }
    }

    #[test]
    fn the_hosts_mount_keeps_its_rider_only_with_the_host() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Horse, DVec3::new(0.5, 70.0, 0.5));
        e.ensure_mob_ids();
        let s = e.mobs[0].mount.as_mut().unwrap();
        s.tame = true;
        s.rider = Some(PlayerId::HOST);
        let id = MOB_VEHICLE | e.mobs[0].uid;
        let v = e.take_vehicle(id).expect("the horse");
        assert!(e.mobs.is_empty());
        assert!(v.width > 1.0 && v.height > 1.0, "the horse's size: {} x {}", v.width, v.height);
        let mut to = Entities::new(2);
        let at = DVec3::new(10.5, 64.0, 10.5);
        let new_id = to.arrive(&v.batch, at, Some(DVec3::ZERO), 0.0, true).expect("a mount");
        assert_eq!(to.mount_for_player(PlayerId::HOST), Some(new_id), "the host rides it again");
        assert_eq!(to.mobs[0].pos, at);
        // Arriving on its own, nobody rides it.
        let mut alone = Entities::new(3);
        alone.arrive(&v.batch, at, None, 0.0, false);
        assert_eq!(alone.mount_for_player(PlayerId::HOST), None);
    }
}
