//! The old boat's active lead ends on a change of level. Java 26.4.1
//! copies its saved leash data first (`Entity.teleportCrossDimension`),
//! so the new boat can look up the same holder on a later leash tick.

use super::super::{
    Ctx, Entities, ItemEntity, PlayerId,
    holder::Uuid,
    item::PICKUP_DELAY,
    leash::{self, Leash},
    targets::Key,
};
use crate::inventory::Stack;
use crate::item::Item;
use glam::{DVec3, IVec3};
use rustc_hash::FxHashMap;
use std::collections::BTreeMap;

/// Player identities span levels. Mob and cart numbers do not.
#[derive(Clone, Copy, Debug)]
pub(in crate::entity) enum PortalLeash {
    Player(PlayerId),
    Fence(IVec3),
    Entity(Uuid),
}

impl PortalLeash {
    fn code(self) -> String {
        match self {
            Self::Player(p) => leash::leash_code(Leash::Player(p)),
            Self::Fence(p) => leash::leash_code(Leash::Fence(p)),
            Self::Entity(uuid) if uuid.is_some() => format!("u{uuid}"),
            Self::Entity(_) => "missing".into(),
        }
    }

    fn parse(text: &str) -> Option<Self> {
        if text == "missing" {
            return Some(Self::Entity(Uuid::default()));
        }
        if let Some(id) = text.strip_prefix('u') {
            return Some(Self::Entity(Uuid::parse(id)?));
        }
        match leash::leash_from_code(text)? {
            Leash::Player(p) => Some(Self::Player(p)),
            Leash::Fence(p) => Some(Self::Fence(p)),
            Leash::Mob(_) | Leash::Boat(_) => None,
        }
    }
}

impl Entities {
    fn holder_uuid(&mut self, leash: Leash) -> Option<Uuid> {
        let key = match leash {
            Leash::Mob(id) => Key::Mob(self.mobs.iter().position(|m| m.uid == id && id != 0)?),
            Leash::Boat(id) => Key::Cart(self.minecarts.iter().position(|c| c.id == id && c.kind.boat().is_some())?),
            _ => return None,
        };
        self.give_uuid(key)
    }

    /// Before draining a level, or moving an already parked party from
    /// `source`, remember the holder even if it travels in a separate batch.
    pub(super) fn capture_boat_holder(&mut self, i: usize, source: Option<&mut Self>) {
        let Some(l @ (Leash::Mob(_) | Leash::Boat(_))) = self.minecarts[i].leash else { return };
        let uuid = self.holder_uuid(l).or_else(|| source?.holder_uuid(l)).unwrap_or_default();
        self.minecarts[i].portal_leash = Some(PortalLeash::Entity(uuid));
    }

    pub(super) fn detach_portal_boat_leashes(&mut self) {
        for i in 0..self.minecarts.len() {
            let cart = &self.minecarts[i];
            let lookup = match cart.leash {
                None => continue,
                Some(Leash::Player(id)) => PortalLeash::Player(id),
                Some(Leash::Fence(at)) => PortalLeash::Fence(at),
                // A legacy queued boat may only name a local number. It
                // can time out but must never bind to a different holder.
                Some(Leash::Mob(_) | Leash::Boat(_)) => {
                    cart.portal_leash.unwrap_or(PortalLeash::Entity(Uuid::default()))
                }
            };
            self.drop_boat_leash(i, false);
            self.minecarts[i].portal_leash = Some(lookup);
        }
    }

    /// `Leashable.restoreLeashFromSave`. A successful lookup goes through
    /// the ordinary distance and break checks in this same tick.
    pub(in crate::entity) fn restore_portal_boat_leash(&mut self, i: usize, ctx: &Ctx) {
        let Some(lookup) = self.minecarts[i].portal_leash.take() else { return };
        if self.minecarts[i].leash.is_some() {
            return;
        }
        let holder = match lookup {
            PortalLeash::Player(p) => ctx.players.iter().any(|t| t.id == p).then_some(Leash::Player(p)),
            PortalLeash::Fence(at) => Some(Leash::Fence(at)),
            PortalLeash::Entity(uuid) => match self.find_uuid(uuid) {
                Some(Key::Mob(j)) => {
                    // A newly loaded holder can have a UUID before it has
                    // a local number. Zero cannot name a mob in a lead.
                    if self.mobs[j].uid == 0 {
                        self.ensure_mob_ids();
                    }
                    Some(Leash::Mob(self.mobs[j].uid))
                }
                Some(Key::Cart(j)) if i != j && self.minecarts[j].kind.boat().is_some() => {
                    Some(Leash::Boat(self.minecarts[j].id))
                }
                _ => None,
            },
        };
        let c = &mut self.minecarts[i];
        if let Some(leash) = holder {
            c.leash = Some(leash);
            c.leash_wait = 0;
        } else if c.leash_wait < leash::MISSING_HOLDER_TICKS {
            c.leash_wait += 1;
            c.portal_leash = Some(lookup);
        } else {
            c.leash_wait = 0;
            let pos = c.pos;
            // restoreLeashFromSave calls spawnAtLocation directly, even
            // with entity drops off. The pickup delay is ten ticks.
            let vel = DVec3::new(self.rng.range(-2., 2.) as f64, 4., self.rng.range(-2., 2.) as f64);
            self.items.push(ItemEntity::new(Stack::new(Item::LEAD, 1), pos, vel, PICKUP_DELAY, &mut self.rng));
        }
    }

    /// An optional property beside the existing cart records. Neither the
    /// old cart format nor the network snapshot needs a pending reference.
    pub(in crate::entity) fn save_portal_boat_leashes(&self, props: &mut BTreeMap<String, String>) {
        let stored = self.storage.chunks();
        let leads: Vec<_> = self
            .minecarts
            .iter()
            .chain(stored.iter().flat_map(|c| &c.minecarts))
            .filter_map(|c| Some(format!("{}={}", c.id, c.portal_leash?.code())))
            .collect();
        if leads.is_empty() {
            props.remove(super::PORTAL_BOAT_LEASHES_KEY);
        } else {
            props.insert(super::PORTAL_BOAT_LEASHES_KEY.into(), leads.join(";"));
        }
    }

    pub(in crate::entity) fn load_portal_boat_leashes(&mut self, text: &str) {
        let mut lookups: FxHashMap<u32, _> = text
            .split(';')
            .filter_map(|s| {
                let (id, code) = s.split_once('=')?;
                Some((id.parse().ok()?, PortalLeash::parse(code)?))
            })
            .collect();
        for cart in &mut self.minecarts {
            if cart.kind.boat().is_some() {
                cart.portal_leash = lookups.remove(&cart.id);
            }
        }
    }
}
