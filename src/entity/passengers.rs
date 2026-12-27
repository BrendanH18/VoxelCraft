//! v1.12 Track 6: Java 26.4's passenger attachments, for riders on a mob
//! that has no seat of its own (`/ride`'s forced `startRiding`).
//!
//! `Entity.positionRider` puts a passenger's feet at the vehicle's
//! `getPassengerRidingPosition` less the passenger's own
//! `getVehicleAttachmentPoint`. A living vehicle's riding position is its
//! position plus `getPassengerAttachmentPoint`, which by default is the
//! type's `PASSENGER` attachment for the passenger's index
//! (`EntityAttachments.getClamped`, turned by the vehicle's yaw): the
//! points `EntityTypes` gives with `passengerAttachments`, or the top of the
//! box (`EntityAttachments.createDefault`). They scale with the vehicle's
//! dimensions (its age and `scale`). The `VEHICLE` attachment is
//! `ridingOffset`'s negation ([`super::minecart::riding_offset`]), or the
//! player's 0.6 (`Avatar.DEFAULT_VEHICLE_ATTACHMENT`).
//!
//! Vehicles that override `getPassengerAttachmentPoint` keep their own
//! seats elsewhere (camels, horses, striders, nautili, hoglins and baby
//! piglins); the cube mobs' override (`AbstractCubeMob`) is here.

use super::{Mob, MobKind, minecart::Minecart, mounts::MOB_VEHICLE, trident::Owner};
use glam::DVec3;
use rustc_hash::FxHashMap;

/// Java 26.4.1 Entity.getRootVehicle. The same group check applies to
/// piercing weapons and to shots which haven't cleared their owner.
#[derive(Default)]
pub struct VehicleRoots(FxHashMap<Owner, (u32, DVec3)>);

impl VehicleRoots {
    pub(super) fn new(mobs: &[Mob], carts: &[Minecart]) -> Self {
        let mut vehicles = Self::default();
        let mut riders = FxHashMap::<u32, Vec<Owner>>::default();
        for cart in carts {
            for player in [cart.rider, cart.second_rider].into_iter().flatten() {
                riders.entry(cart.id).or_default().push(Owner::Player(player));
            }
        }
        for m in mobs.iter().filter(|m| m.uid != 0) {
            if let Some(parent) = m.riding {
                riders.entry(parent).or_default().push(Owner::Mob(m.uid));
            }
            for player in m.player_riders() {
                riders.entry(MOB_VEHICLE | m.uid).or_default().push(Owner::Player(player));
            }
        }
        if riders.is_empty() {
            return vehicles;
        }
        // Walk down from loaded roots. Each passenger list is removed
        // once. A broken link or cycle in a save cannot join two groups
        // through an absent vehicle or keep the walk running.
        let roots = mobs.iter().filter(|m| m.uid != 0 && m.riding.is_none()).map(|m| (MOB_VEHICLE | m.uid, m.vel));
        let carts = carts.iter().map(|c| (c.id, c.vel * crate::knockback::TICK_RATE));
        for (root, velocity) in roots.chain(carts) {
            let Some(mut pending) = riders.remove(&root) else { continue };
            if root & MOB_VEHICLE != 0 {
                vehicles.0.insert(Owner::Mob(root & !MOB_VEHICLE), (root, velocity));
            }
            while let Some(rider) = pending.pop() {
                vehicles.0.insert(rider, (root, velocity));
                if let Owner::Mob(uid) = rider
                    && let Some(children) = riders.remove(&(MOB_VEHICLE | uid))
                {
                    pending.extend(children);
                }
            }
        }
        vehicles
    }

    pub(super) fn of(&self, rider: Owner) -> Option<u32> {
        self.0.get(&rider).map(|&(root, _)| root)
    }

    /// KineticWeapon.getMotion takes the root's speed for a mob passenger.
    /// A cart stores blocks per tick, a mob already stores blocks per second.
    pub(crate) fn mob_motion(&self, mob: &Mob) -> DVec3 {
        self.0.get(&Owner::Mob(mob.uid)).map_or(mob.vel, |&(_, velocity)| velocity)
    }

    /// A cart, unmounted mob or unresolved link has no parent.
    pub fn root(&self, vehicle: u32) -> u32 {
        if vehicle & MOB_VEHICLE == 0 {
            return vehicle;
        }
        self.of(Owner::Mob(vehicle & !MOB_VEHICLE)).unwrap_or(vehicle)
    }
}

impl super::Entities {
    /// Snapshot the occupied seats once for this action.
    pub fn vehicle_roots(&self) -> VehicleRoots {
        VehicleRoots::new(&self.mobs, &self.minecarts)
    }
}

/// Mob indices in seat order, keyed by the parent vehicle's level-local ID.
#[derive(Default)]
pub(super) struct PassengerIndex(FxHashMap<u32, Vec<usize>>);

impl PassengerIndex {
    pub(super) fn new(mobs: &[Mob]) -> Self {
        let mut index = Self::default();
        for (i, m) in mobs.iter().enumerate() {
            if let Some(parent) = m.riding {
                index.0.entry(parent).or_default().push(i);
            }
        }
        index
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(super) fn carries(&self, parent: u32) -> bool {
        self.0.contains_key(&parent)
    }

    pub(super) fn take_direct(&mut self, parent: u32) -> Vec<usize> {
        self.0.remove(&parent).unwrap_or_default()
    }

    /// Take all passengers of a root, including riders on other passengers.
    /// Consume each list once, even for a malformed cycle, without recursion.
    pub(super) fn take_tree(&mut self, parent: u32, mobs: &[Mob]) -> Vec<usize> {
        let mut riders = self.take_direct(parent);
        let mut next = 0;
        while let Some(&i) = riders.get(next) {
            if mobs[i].uid != 0
                && let Some(children) = self.0.remove(&(MOB_VEHICLE | mobs[i].uid))
            {
                riders.extend(children);
            }
            next += 1;
        }
        riders
    }
}

/// The happy ghast's four seats (`HAPPY_GHAST.passengerAttachments`).
const HAPPY_GHAST: [(f64, f64, f64); 4] = [(0.0, 4.0, 1.7), (-1.7, 4.0, 0.0), (0.0, 4.0, -1.7), (1.7, 4.0, 0.0)];

/// `EntityTypes`' `passengerAttachments` for an adult of `kind`, as
/// (x, y, z) with z forward; `None` where the type keeps the default
/// (the top of its box).
pub fn points(kind: MobKind) -> Option<&'static [(f64, f64, f64)]> {
    use MobKind as K;
    // Java's floats, widened as `Vec3` widens them.
    macro_rules! at {
        ($y:expr) => {
            Some(&[(0.0, $y as f32 as f64, 0.0)])
        };
        ($y:expr, $z:expr) => {
            Some(&[(0.0, $y as f32 as f64, $z as f32 as f64)])
        };
    }
    match kind {
        K::Cat => at!(0.5125),
        K::Chicken => at!(0.7, -0.1),
        K::Cow | K::Mooshroom => at!(1.36875),
        K::Donkey => at!(1.1125),
        K::Drowned | K::Frostbite | K::Piglin | K::PiglinBrute | K::Zombie => at!(2.0125),
        K::ElderGuardian => at!(2.350625),
        K::Enderman => at!(2.80625),
        K::Endermite | K::Silverfish => at!(0.2375),
        K::Evoker | K::Illusioner | K::Pillager | K::Vindicator | K::ZombifiedPiglin => at!(2.0),
        K::Fox => at!(0.6375, -0.25),
        K::Frog => at!(0.375, -0.25),
        K::Ghast => at!(4.0625),
        K::HappyGhast => Some(&HAPPY_GHAST),
        K::Goat => at!(1.1125),
        K::Guardian => at!(0.975),
        K::Hoglin | K::Zoglin => at!(1.49375),
        K::Horse => at!(1.44375),
        K::Husk => at!(2.075),
        K::Llama | K::TraderLlama => at!(1.37, -0.3),
        K::Mule => at!(1.2125),
        K::Nautilus | K::ZombieNautilus => at!(1.1375),
        K::Ocelot => at!(0.6375),
        K::Parrot => at!(0.4625),
        K::Phantom => at!(0.3375),
        K::Pig => at!(0.86875),
        K::Ravager => at!(2.2625, -0.0625),
        K::Sheep => at!(1.2375),
        K::SkeletonHorse | K::ZombieHorse => at!(1.31875),
        K::Sniffer => at!(2.09375),
        K::Spider => at!(0.765),
        K::Turtle => at!(0.55625, -0.25),
        K::Vex => at!(0.7375),
        K::Warden => at!(3.15),
        K::Witch => at!(2.2625),
        K::Wolf => at!(0.81875, -0.0625),
        K::ZombieVillager => at!(2.125),
        _ => None,
    }
}

/// `LivingEntity.getScale`: the `scale` attribute.
fn scale(m: &Mob) -> f64 {
    m.changed_attribute("scale").unwrap_or(1.0)
}

/// The vehicle's turned offset for local (x, y, z), z forward.
fn turned(m: &Mob, (x, y, z): (f64, f64, f64)) -> DVec3 {
    let (sin, cos) = (f64::from(m.yaw.sin()), f64::from(m.yaw.cos()));
    DVec3::new(cos * z - sin * x, y, sin * z + cos * x)
}

/// `getPassengerAttachmentPoint` for the `index`th passenger of `m`:
/// relative to its feet, scaled and turned.
pub fn attachment(m: &Mob, index: usize) -> DVec3 {
    let shape = m.shape();
    let scale = scale(m);
    if m.kind.is_cube() {
        // `AbstractCubeMob.getPassengerAttachmentPoint`:
        // `(0, height - 0.015625 * size * scale, 0)`.
        return DVec3::Y * (shape.height * scale - 0.015625 * f64::from(m.size) * scale);
    }
    match points(m.kind) {
        Some(points) => {
            // The type's dimensions scaled by age (and pose) and `scale`.
            let grown = shape.height / m.kind.shape().height * scale;
            let (x, y, z) = points[index.min(points.len() - 1)];
            turned(m, (x * grown, y * grown, z * grown))
        }
        None => DVec3::Y * (shape.height * scale),
    }
}

/// Where the `index`th passenger of `m` stands, given its own `VEHICLE`
/// attachment's height (`rider`).
pub fn seat(m: &Mob, index: usize, rider: f64) -> DVec3 {
    m.pos + attachment(m, index) - DVec3::Y * rider
}

/// `Entity.getDismountLocationForPassenger`: the middle of the vehicle's
/// top.
pub fn dismount(m: &Mob) -> DVec3 {
    m.pos + DVec3::Y * (m.shape().height * scale(m))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mob(kind: MobKind) -> Mob {
        Mob::new(kind, DVec3::new(1.0, 64.0, 2.0), 0.0)
    }

    #[test]
    fn default_and_listed_points() {
        // A cow's listed point; a skeleton's the top of its box.
        let cow = mob(MobKind::Cow);
        assert!((attachment(&cow, 0).y - f64::from(1.36875f32)).abs() < 1e-9);
        let skeleton = mob(MobKind::Skeleton);
        assert!((attachment(&skeleton, 0).y - skeleton.shape().height).abs() < 1e-9);
        // A zombie on a cow sinks by its riding offset of -0.7.
        let seat = seat(&cow, 0, 0.7f32 as f64);
        assert!((seat.y - (64.0 + f64::from(1.36875f32) - f64::from(0.7f32))).abs() < 1e-9);
        // Babies scale the point.
        let mut calf = mob(MobKind::Cow);
        calf.baby = true;
        let ratio = calf.shape().height / MobKind::Cow.shape().height;
        assert!((attachment(&calf, 0).y - f64::from(1.36875f32) * ratio).abs() < 1e-9);
    }

    #[test]
    fn points_turn_with_the_vehicle() {
        // A llama's point sits 0.3 behind its middle, whichever way it faces.
        let mut llama = mob(MobKind::Llama);
        for yaw in [0.0f32, 1.0, 2.5] {
            llama.yaw = yaw;
            let a = attachment(&llama, 0);
            // The yaw's sine and cosine are `f32`s.
            assert!(((a.x * a.x + a.z * a.z).sqrt() - f64::from(0.3f32)).abs() < 1e-6);
            let forward = DVec3::new(f64::from(yaw.cos()), 0.0, f64::from(yaw.sin()));
            assert!(a.dot(forward) < 0.0, "behind");
        }
        // The happy ghast's fourth seat and beyond: the last point.
        let ghast = mob(MobKind::HappyGhast);
        assert_eq!(attachment(&ghast, 3), attachment(&ghast, 9));
    }

    #[test]
    fn cube_mobs_sink_by_size() {
        let mut slime = mob(MobKind::Slime);
        slime.size = 4;
        let a = attachment(&slime, 0);
        assert!((a.y - (slime.shape().height - 0.015625 * 4.0)).abs() < 1e-9);
    }
}
