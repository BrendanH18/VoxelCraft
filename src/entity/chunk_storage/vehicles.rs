//! A vehicle leaves the simulation with its sole rider on logout
//! (`PlayerList.remove`, `ServerPlayer.saveParentVehicle`) or with all
//! its passengers while their portal destination is loading. Keep
//! it in this dimension's save order, alongside the unloaded entities,
//! so existing saves still identify the seat by player ID.

use super::{ChunkEntities, Entities, FxHashMap, FxHashSet};
use crate::entity::PlayerId;
use crate::entity::mounts::MOB_VEHICLE;

impl Entities {
    /// Vehicles under a mob which itself carries a player. Usually there
    /// are none. Only build the parent index for a nested ride.
    pub(in crate::entity) fn ridden_ancestors(&self) -> FxHashSet<u32> {
        let mut ancestors = FxHashSet::default();
        let mut parents = None;
        for m in &self.mobs {
            let Some(mut v) = m.riding else { continue };
            if m.player_riders().next().is_none() {
                continue;
            }
            let parents = parents.get_or_insert_with(|| {
                self.mobs.iter().filter_map(|m| Some((MOB_VEHICLE | m.uid, m.riding?))).collect::<FxHashMap<_, _>>()
            });
            while ancestors.insert(v) {
                let Some(&parent) = parents.get(&v) else { break };
                v = parent;
            }
        }
        ancestors
    }

    /// Reconcile the level file with newer chunk records before a player
    /// can claim (or park) an older copy of the same vehicle.
    pub fn saved_player_seats(&mut self) -> Vec<(PlayerId, u32)> {
        self.drop_superseded();
        self.player_seats().collect()
    }

    fn player_seats(&self) -> impl Iterator<Item = (PlayerId, u32)> + '_ {
        let mobs = self
            .mobs
            .iter()
            .filter(|m| m.alive())
            .flat_map(|m| m.player_riders().map(move |p| (p, MOB_VEHICLE | m.uid)));
        let carts =
            self.minecarts.iter().flat_map(|c| [c.rider, c.second_rider].into_iter().flatten().map(move |p| (p, c.id)));
        mobs.chain(carts)
    }

    /// Store a sole rider's whole vehicle, including non-player passengers.
    /// On a shared vehicle, only the departing player's seat is released.
    pub fn park_vehicle(&mut self, player: PlayerId, vehicle: u32) {
        if !self.park_riders(vehicle, &[player]) {
            self.leave_vehicle(player, vehicle);
        }
    }

    /// A portal parks the whole party until its exit is ready. Match both
    /// sides of every seat before removing anything, including players on
    /// a passenger of the vehicle. A logout requests just one seat.
    pub fn park_riders(&mut self, vehicle: u32, riders: &[PlayerId]) -> bool {
        let Some(&owner) = riders.first() else { return false };
        if riders.iter().any(|p| self.storage.parked.contains_key(p)) {
            return false;
        }
        // A newly boarded mob must not share the placeholder ID 0 with
        // another spawn when the connected riding tree is removed.
        self.ensure_mob_ids();
        // Follow both directions. A /ride passenger can itself be a vehicle.
        let mut links = FxHashMap::<u32, Vec<u32>>::default();
        for m in &self.mobs {
            if let Some(parent) = m.riding {
                let child = MOB_VEHICLE | m.uid;
                links.entry(parent).or_default().push(child);
                links.entry(child).or_default().push(parent);
            }
        }
        let mut tree = FxHashSet::default();
        let mut todo = vec![vehicle];
        while let Some(id) = todo.pop() {
            if tree.insert(id)
                && let Some(others) = links.get(&id)
            {
                todo.extend(others);
            }
        }
        let mut expected: FxHashSet<_> = riders.iter().copied().collect();
        if expected.len() != riders.len() {
            return false;
        }
        for (player, seat) in self.player_seats() {
            if tree.contains(&seat) && (seat != vehicle || !expected.remove(&player)) {
                return false;
            }
        }
        if !expected.is_empty() {
            return false;
        }
        self.tell_mods(false);
        self.capture_mob_references();
        self.capture_boat_holders(None);
        let mut parked = ChunkEntities {
            mobs: self.mobs.extract_if(.., |m| tree.contains(&(MOB_VEHICLE | m.uid))).collect(),
            minecarts: self.minecarts.extract_if(.., |c| tree.contains(&c.id)).collect(),
            ..Default::default()
        };
        for m in &mut parked.mobs {
            self.storage.suspend_mob(m);
        }
        self.storage.parked.insert(owner, parked);
        self.refresh_mob_references();
        self.tell_mods(true);
        true
    }

    pub(in crate::entity) fn unpark(&mut self, player: PlayerId) -> Option<ChunkEntities> {
        let parked = self.storage.parked.remove(&player)?;
        for m in &parked.mobs {
            self.storage.release_claims(m);
        }
        Some(parked)
    }

    /// Reattach the original objects and IDs only in their own level.
    pub fn resume_vehicle(&mut self, player: PlayerId) -> Option<u32> {
        if let Some(parked) = self.unpark(player) {
            self.tell_mods(false);
            self.mobs.extend(parked.mobs);
            self.minecarts.extend(parked.minecarts);
            self.refresh_mob_references();
            self.tell_mods(true);
        }
        self.mount_for_player(player).or_else(|| self.claim_rider(player))
    }

    /// A gateway within one level keeps the vehicle and mob passenger IDs.
    pub fn resume_vehicle_at(&mut self, player: PlayerId, delta: glam::DVec3) -> Option<u32> {
        let parked = self.storage.parked.get_mut(&player)?;
        for m in &mut parked.mobs {
            m.pos += delta;
            m.previous_pos = m.pos;
        }
        for c in &mut parked.minecarts {
            c.pos += delta;
            c.previous_pos = c.pos;
            c.seat_after_portal(&mut parked.mobs);
        }
        self.resume_vehicle(player)
    }
}
