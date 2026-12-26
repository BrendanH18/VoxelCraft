//! v1.0 round 2 R1: the motion and fall of dropped items, experience orbs
//! and armor stands in the level file and chunk records. Java saves every
//! entity's `Motion` and `fall_distance` (`Entity.saveWithoutId`); the
//! `items`, `orbs` and `decor` keys keep their formats, so each kind's
//! motion goes in a key of its own, one `;` entry per entity of the old key
//! in the same order: `vx,vy,vz,fall` (velocity as the entity keeps it, the
//! fall distance), or empty for an entity at rest that hasn't fallen. A key
//! whose entries are all empty isn't written. Older saves, and older builds
//! reading these, load the entities at rest as before.

use std::collections::BTreeMap;

use glam::DVec3;

use super::decor::Decor;
use super::{Entities, ItemEntity, XpOrb, tags};

/// The level file keys, beside `items`, `orbs` and `decor`.
pub const KEYS: [&str; 3] = ["item_motion", "orb_motion", "decor_motion"];

/// v1.4 Track 5: the command tags of `items`, `orbs`, `decor` and
/// `minecarts`, one `;` entry per entity of the old key in the same order.
pub const TAG_KEYS: [&str; 4] = ["item_tags", "orb_tags", "decor_tags", "minecart_tags"];

/// Preserve the old tenths-of-a-second field where it is exact. An odd
/// number of ticks needs a second decimal place (one tick is 0.05 s).
pub(super) fn age_precision(seconds: f32) -> usize {
    if (seconds * 10.).fract() == 0. { 1 } else { 2 }
}

fn entry(vel: DVec3, fall: f64) -> String {
    if vel == DVec3::ZERO && fall == 0.0 { String::new() } else { format!("{},{},{},{fall}", vel.x, vel.y, vel.z) }
}

/// A saved entry's velocity and fall distance; `None` when empty or malformed.
fn read(entry: Option<&&str>) -> Option<(DVec3, f64)> {
    let n: Vec<f64> =
        entry?.split(',').map(|v| v.parse().ok().filter(|v: &f64| v.is_finite())).collect::<Option<_>>()?;
    let &[x, y, z, fall] = &n[..] else { return None };
    Some((DVec3::new(x, y, z), fall.max(0.0)))
}

fn put(props: &mut BTreeMap<String, String>, key: &str, entries: impl Iterator<Item = String>) {
    let entries: Vec<String> = entries.collect();
    if entries.iter().any(|e| !e.is_empty()) {
        props.insert(key.to_string(), entries.join(";"));
    }
}

fn motions(props: &BTreeMap<String, String>, key: &str) -> Vec<String> {
    props.get(key).map(|m| m.split(';').map(str::to_owned).collect()).unwrap_or_default()
}

impl Entities {
    /// Writes [`KEYS`] in the order of `items_to_string`, `orbs_to_string`
    /// and `decor_to_string`, stored entities included.
    pub(super) fn save_motion(&self, props: &mut BTreeMap<String, String>) {
        let stored = self.storage.chunks();
        let items = self.items.iter().chain(stored.iter().flat_map(|c| &c.items));
        put(props, KEYS[0], items.map(|i| entry(i.vel, i.fall_distance)));
        let orbs = self.orbs.iter().chain(stored.iter().flat_map(|c| &c.orbs));
        put(props, KEYS[1], orbs.map(|o| entry(o.vel, o.fall_distance)));
        let decor = self.decor.iter().chain(stored.iter().flat_map(|c| &c.decor));
        put(props, KEYS[2], decor.map(|d| if !d.is_hanging() { entry(d.vel, d.fall_distance) } else { String::new() }));
    }

    /// v1.4 Track 5: writes [`TAG_KEYS`] in the same orders, and the
    /// minecarts'.
    pub(super) fn save_tags(&self, props: &mut BTreeMap<String, String>) {
        let stored = self.storage.chunks();
        tags::put(props, TAG_KEYS[0], self.items.iter().chain(stored.iter().flat_map(|c| &c.items)).map(|i| i.tags));
        tags::put(props, TAG_KEYS[1], self.orbs.iter().chain(stored.iter().flat_map(|c| &c.orbs)).map(|o| o.tags));
        tags::put(props, TAG_KEYS[2], self.decor.iter().chain(stored.iter().flat_map(|c| &c.decor)).map(|d| d.tags));
        let carts = self.minecarts.iter().chain(stored.iter().flat_map(|c| &c.minecarts));
        tags::put(props, TAG_KEYS[3], carts.map(|c| c.tags));
    }

    /// Loads `items`, `orbs` and `decor` with their motion and tag keys.
    pub(super) fn load_with_motion(&mut self, props: &BTreeMap<String, String>) {
        if let Some(text) = props.get("items") {
            let motion = motions(props, KEYS[0]);
            let tags = tags::read(props, TAG_KEYS[0]);
            let uuids = super::holder::read(props, super::holder::KEYS[0]);
            let rng = &mut self.rng;
            for (i, s) in text.split(';').filter(|s| !s.is_empty()).enumerate() {
                if let Some(mut item) = ItemEntity::deserialize(s, rng) {
                    if let Some((vel, fall)) = read(motion.get(i).map(String::as_str).as_ref()) {
                        (item.vel, item.fall_distance) = (vel, fall);
                    }
                    item.tags = tags.get(i).copied().unwrap_or_default();
                    item.uuid = uuids.get(i).copied().unwrap_or_default();
                    self.items.push(item);
                }
            }
        }
        if let Some(text) = props.get("orbs") {
            let motion = motions(props, KEYS[1]);
            let tags = tags::read(props, TAG_KEYS[1]);
            let uuids = super::holder::read(props, super::holder::KEYS[1]);
            let rng = &mut self.rng;
            for (i, s) in text.split(';').filter(|s| !s.is_empty()).enumerate() {
                if let Some(mut orb) = XpOrb::deserialize(s, rng) {
                    if let Some((vel, fall)) = read(motion.get(i).map(String::as_str).as_ref()) {
                        (orb.vel, orb.fall_distance) = (vel, fall);
                    }
                    orb.tags = tags.get(i).copied().unwrap_or_default();
                    orb.uuid = uuids.get(i).copied().unwrap_or_default();
                    self.orbs.push(orb);
                }
            }
        }
        if let Some(text) = props.get("decor") {
            let motion = motions(props, KEYS[2]);
            let tags = tags::read(props, TAG_KEYS[2]);
            let uuids = super::holder::read(props, super::holder::KEYS[2]);
            for (i, s) in text.split(';').filter(|s| !s.is_empty()).enumerate() {
                if let Some(mut d) = Decor::deserialize(s) {
                    if !d.is_hanging()
                        && let Some((vel, fall)) = read(motion.get(i).map(String::as_str).as_ref())
                    {
                        (d.vel, d.fall_distance) = (vel, fall);
                    }
                    d.tags = tags.get(i).copied().unwrap_or_default();
                    d.uuid = uuids.get(i).copied().unwrap_or_default();
                    self.decor.push(d);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::Stack;
    use crate::item::Item;

    /// v1.0 round 2 R1: a save mid-flight keeps the velocity and fall of
    /// items, orbs and armor stands, and an older save's entries load at
    /// rest; the old keys keep their format.
    #[test]
    fn items_orbs_and_stands_keep_their_motion_and_fall_across_a_save() {
        let mut e = Entities::new(3);
        e.drop_from_block(Stack::new(Item::DIAMOND, 2), glam::IVec3::new(4, 70, 4));
        e.drop_from_block(Stack::new(Item::STICK, 1), glam::IVec3::new(9, 70, 4));
        e.items[0].vel = DVec3::new(1.5, -4.0, 0.25);
        e.items[0].fall_distance = 3.5;
        e.items[1].vel = DVec3::ZERO;
        e.items[1].fall_distance = 0.0;
        e.spawn_xp(DVec3::new(2.5, 80.0, 2.5), 7);
        e.orbs[0].vel = DVec3::new(0.0, -2.0, 0.5);
        e.orbs[0].fall_distance = 1.25;
        let mut stand = Decor::dispensed_stand(glam::IVec3::new(1, 90, 1), 0.0);
        stand.vel.y = -0.75;
        stand.fall_distance = 6.0;
        e.decor.push(stand);
        let mut props = BTreeMap::new();
        e.save_props(&mut props);
        assert_eq!(props["item_motion"].split(';').nth(1), Some(""), "the item at rest has an empty entry");
        let mut loaded = Entities::new(3);
        loaded.load_props(&props);
        assert_eq!(loaded.items.len(), 2);
        assert_eq!((loaded.items[0].vel, loaded.items[0].fall_distance), (DVec3::new(1.5, -4.0, 0.25), 3.5));
        assert_eq!((loaded.items[1].vel, loaded.items[1].fall_distance), (DVec3::ZERO, 0.0));
        assert_eq!((loaded.orbs[0].vel, loaded.orbs[0].fall_distance), (DVec3::new(0.0, -2.0, 0.5), 1.25));
        assert_eq!((loaded.decor[0].vel.y, loaded.decor[0].fall_distance), (-0.75, 6.0));
        // The old keys are as an older build wrote them, and load at rest
        // without the motion keys.
        props.retain(|k, _| !KEYS.contains(&k.as_str()));
        let mut old = Entities::new(3);
        old.load_props(&props);
        assert_eq!((old.items[0].vel, old.items[0].fall_distance), (DVec3::ZERO, 0.0));
        assert_eq!(old.orbs[0].vel, DVec3::ZERO);
        assert_eq!((old.decor[0].vel.y, old.decor[0].fall_distance), (0.0, 0.0));
    }
}
