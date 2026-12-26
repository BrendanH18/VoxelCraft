//! v1.6 Track 5: entities as score holders (Java's `ScoreHolder`). Java
//! names every entity but a player on the scoreboard by its UUID
//! (`Entity.getScoreboardName` is `getStringUUID`), and when an entity is
//! destroyed (`ServerLevel.EntityCallbacks.onDestroyed`: killed or
//! discarded, not unloaded) `Scoreboard.entityRemoved` resets its scores and
//! takes it off its team.
//!
//! Here mobs, dropped items, experience orbs, minecarts and boats, and
//! decorations (item frames, paintings, armor stands) carry a [`Uuid`],
//! given the first time a command needs one, so entities nobody names keep
//! none. It is saved: mobs' in their identity record, the other lists' in
//! [`KEYS`], one `;` entry per entity of the old key, as their tags are.
//! v1.10 Track 6: arrows, tridents, primed TNT, End crystals and the
//! End fight's dragon carry one too, saved with each (`uuid` in an arrow's,
//! trident's or charge's own record, the level file's `crystal_uuids` list
//! and the fight's `;uuid` section), so they hold scores as Java's do.

use std::collections::BTreeMap;
use std::fmt;

use rustc_hash::FxHashSet;

use super::Entities;
use super::passing::Passing;
use super::targets::Key;

/// The level file keys of the `items`, `orbs`, `decor` and `minecarts`
/// lists' UUIDs.
pub const KEYS: [&str; 4] = ["item_uuids", "orb_uuids", "decor_uuids", "minecart_uuids"];

/// v1.10 Track 6: the level file key of the `end_crystals` list's UUIDs.
pub const CRYSTAL_KEY: &str = "crystal_uuids";

/// v1.12 Track 6: the End crystals' command tags, in `end_crystals`' order.
pub const CRYSTAL_TAGS_KEY: &str = "crystal_tags";

/// v1.10 Track 6: a UUID as an entity's own record saves it (`null`
/// while it has none).
pub(super) fn save(uuid: Uuid) -> serde_json::Value {
    if uuid.is_some() { uuid.to_string().into() } else { serde_json::Value::Null }
}

/// v1.10 Track 6: the `uuid` of an entity's own record.
pub(super) fn saved(v: &serde_json::Value) -> Uuid {
    v["uuid"].as_str().and_then(Uuid::parse).unwrap_or_default()
}

/// An entity's UUID; zero while it has none.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, PartialOrd, Ord)]
pub struct Uuid(pub u128);

/// A new UUID. It comes from the system and not from the game's random
/// numbers, which a mod that listens must not disturb.
pub(crate) fn new_uuid() -> Uuid {
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let half = |salt: u64| {
        let mut h = std::hash::RandomState::new().build_hasher();
        h.write_u64(n);
        h.write_u64(salt);
        h.finish()
    };
    Uuid::random(half(1), half(2))
}

impl Uuid {
    pub fn is_some(self) -> bool {
        self.0 != 0
    }

    /// An optional entity reference in an existing save record. Older
    /// records only have the simulation's numeric owner.
    pub(super) fn write_reference(self, v: &mut serde_json::Value, key: &str) {
        if self.is_some() {
            v[key] = self.to_string().into();
        }
    }

    pub(super) fn read_reference(v: &serde_json::Value, key: &str) -> Self {
        v[key].as_str().and_then(Self::parse).unwrap_or_default()
    }

    /// `UUID.randomUUID`'s shape (version 4, the IETF variant) from two
    /// random longs.
    pub fn random(high: u64, low: u64) -> Self {
        let high = (high & !0xF000) | 0x4000;
        let low = (low & !(0b11 << 62)) | (0b10 << 62);
        Self((u128::from(high) << 64) | u128::from(low))
    }

    /// `UUID.fromString` for the canonical `8-4-4-4-12` form, which is the
    /// one `getStringUUID` writes and the selector reads (36 characters).
    pub fn parse(text: &str) -> Option<Self> {
        let groups: Vec<&str> = text.split('-').collect();
        let lengths = groups.iter().map(|g| g.len()).collect::<Vec<_>>();
        if lengths != [8, 4, 4, 4, 12] {
            return None;
        }
        let mut value = 0u128;
        for g in groups {
            value = (value << (4 * g.len())) | u128::from_str_radix(g, 16).ok()?;
        }
        Some(Self(value)).filter(|u| u.is_some())
    }

    /// Java's `UUID` int array (`UUIDUtil.uuidToIntArray`), most significant first.
    pub fn ints(self) -> [i32; 4] {
        [(self.0 >> 96) as u32 as i32, (self.0 >> 64) as u32 as i32, (self.0 >> 32) as u32 as i32, self.0 as u32 as i32]
    }
}

impl fmt::Display for Uuid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let v = self.0;
        write!(
            f,
            "{:08x}-{:04x}-{:04x}-{:04x}-{:012x}",
            (v >> 96) as u32,
            (v >> 80) as u16,
            (v >> 64) as u16,
            (v >> 48) as u16,
            v & 0xFFFF_FFFF_FFFF
        )
    }
}

/// Writes one list's UUIDs; no key while none has one.
pub(super) fn put(props: &mut BTreeMap<String, String>, key: &str, ids: impl Iterator<Item = Uuid>) {
    let entries: Vec<String> = ids.map(|u| if u.is_some() { u.to_string() } else { String::new() }).collect();
    if entries.iter().any(|e| !e.is_empty()) {
        props.insert(key.to_string(), entries.join(";"));
    }
}

/// Reads [`put`]'s list: the UUID of the entity at each place.
pub(super) fn read(props: &BTreeMap<String, String>, key: &str) -> Vec<Uuid> {
    props.get(key).map(|t| t.split(';').map(|e| Uuid::parse(e).unwrap_or_default()).collect()).unwrap_or_default()
}

impl Entities {
    /// The UUID of the entity a key names; `None` for one that can't have one.
    pub fn target_uuid(&self, key: Key) -> Option<Uuid> {
        Some(match key {
            Key::Mob(i) => self.mobs.get(i)?.uuid,
            Key::Item(i) => self.items.get(i)?.uuid,
            Key::Orb(i) => self.orbs.get(i)?.uuid,
            Key::Cart(i) => self.minecarts.get(i)?.uuid,
            Key::Decor(i) => self.decor.get(i)?.uuid,
            Key::Display(i) => self.displays.get(i)?.uuid,
            Key::Arrow(i) => self.arrows.get(i)?.uuid,
            Key::Trident(i) => self.tridents.get(i)?.uuid,
            Key::Tnt(i) => self.tnt.get(i)?.uuid,
            Key::Crystal(i) => self.crystals.list.get(i)?.uuid,
            Key::Dragon => self.fight.as_ref()?.dragon.as_ref()?.uuid,
            Key::Passing(Passing::Dragon(i)) => self.wild_dragons.dragons.get(i)?.dragon.uuid,
            Key::Passing(p) => self.object_fields(p)?.0.uuid,
        })
    }

    pub fn target_uuid_mut(&mut self, key: Key) -> Option<&mut Uuid> {
        Some(match key {
            Key::Mob(i) => &mut self.mobs.get_mut(i)?.uuid,
            Key::Item(i) => &mut self.items.get_mut(i)?.uuid,
            Key::Orb(i) => &mut self.orbs.get_mut(i)?.uuid,
            Key::Cart(i) => &mut self.minecarts.get_mut(i)?.uuid,
            Key::Decor(i) => &mut self.decor.get_mut(i)?.uuid,
            Key::Display(i) => &mut self.displays.get_mut(i)?.uuid,
            Key::Arrow(i) => &mut self.arrows.get_mut(i)?.uuid,
            Key::Trident(i) => &mut self.tridents.get_mut(i)?.uuid,
            Key::Tnt(i) => &mut self.tnt.get_mut(i)?.uuid,
            Key::Crystal(i) => &mut self.crystals.list.get_mut(i)?.uuid,
            Key::Dragon => &mut self.fight.as_mut()?.dragon.as_mut()?.uuid,
            Key::Passing(Passing::Dragon(i)) => &mut self.wild_dragons.dragons.get_mut(i)?.dragon.uuid,
            Key::Passing(p) => &mut self.object_fields_mut(p)?.0.uuid,
        })
    }

    /// The loaded entity with this UUID.
    pub fn find_uuid(&self, uuid: Uuid) -> Option<Key> {
        if !uuid.is_some() {
            return None;
        }
        self.command_targets(0).find(|&k| self.target_uuid(k) == Some(uuid))
    }

    /// Adds the UUID of every entity this level keeps, loaded or stored in
    /// an unloaded chunk.
    pub fn holder_uuids(&self, out: &mut FxHashSet<Uuid>) {
        let stored = self.storage.chunks();
        let mobs = self.mobs.iter().chain(stored.iter().flat_map(|c| &c.mobs)).map(|m| m.uuid);
        let items = self.items.iter().chain(stored.iter().flat_map(|c| &c.items)).map(|e| e.uuid);
        let orbs = self.orbs.iter().chain(stored.iter().flat_map(|c| &c.orbs)).map(|e| e.uuid);
        let carts = self.minecarts.iter().chain(stored.iter().flat_map(|c| &c.minecarts)).map(|e| e.uuid);
        let decor = self.decor.iter().chain(stored.iter().flat_map(|c| &c.decor)).map(|e| e.uuid);
        out.extend(mobs.chain(items).chain(orbs).chain(carts).chain(decor).filter(|u| u.is_some()));
        let displays = self.displays.iter().chain(stored.iter().flat_map(|c| &c.displays));
        out.extend(displays.map(|e| e.uuid).filter(|u| u.is_some()));
        // v1.10 Track 6.
        let arrows = self.arrows.iter().chain(stored.iter().flat_map(|c| &c.arrows)).map(|e| e.uuid);
        let tridents = self.tridents.iter().chain(stored.iter().flat_map(|c| &c.tridents)).map(|e| e.uuid);
        let tnt = self.tnt.iter().chain(stored.iter().flat_map(|c| &c.tnt)).map(|e| e.uuid);
        let crystals = self.crystals.list.iter().map(|c| c.uuid);
        let dragon = self.fight.as_ref().and_then(|f| f.dragon.as_ref()).map(|d| d.uuid);
        out.extend(arrows.chain(tridents).chain(tnt).chain(crystals).chain(dragon).filter(|u| u.is_some()));
        let live = self.object_targets(0).filter_map(|k| self.target_uuid(k));
        out.extend(live.filter(|u| u.is_some()));
        for chunk in stored {
            let ids = chunk
                .clouds
                .iter()
                .map(|c| c.identity.uuid)
                .chain(chunk.thrown.iter().map(|c| c.identity.uuid))
                .chain(chunk.fireballs.iter().map(|c| c.identity.uuid))
                .chain(chunk.eyes.iter().map(|c| c.identity.uuid))
                .chain(chunk.pearls.iter().map(|c| c.identity.uuid))
                .chain(chunk.fangs.iter().map(|c| c.identity.uuid))
                .chain(chunk.potions.iter().map(|c| c.identity.uuid));
            out.extend(ids.filter(|u| u.is_some()));
        }
    }

    /// The outline colours of entities on coloured teams, by UUID, for the
    /// next meshes (`getTeamColor`).
    pub fn set_outline_colors(&mut self, colors: Vec<(Uuid, [u8; 3])>) {
        self.mesh.set_outline_colors(colors);
    }

    /// Writes [`KEYS`] in the orders of the lists' own keys.
    pub(super) fn save_uuids(&self, props: &mut BTreeMap<String, String>) {
        let stored = self.storage.chunks();
        put(props, KEYS[0], self.items.iter().chain(stored.iter().flat_map(|c| &c.items)).map(|e| e.uuid));
        put(props, KEYS[1], self.orbs.iter().chain(stored.iter().flat_map(|c| &c.orbs)).map(|e| e.uuid));
        put(props, KEYS[2], self.decor.iter().chain(stored.iter().flat_map(|c| &c.decor)).map(|e| e.uuid));
        put(props, KEYS[3], self.minecarts.iter().chain(stored.iter().flat_map(|c| &c.minecarts)).map(|e| e.uuid));
        // v1.10 Track 6: in `end_crystals`' order.
        put(props, CRYSTAL_KEY, self.crystals.list.iter().map(|c| c.uuid));
        // v1.12 Track 6: their command tags, in the same order.
        super::tags::put(props, CRYSTAL_TAGS_KEY, self.crystals.list.iter().map(|c| c.tags));
    }

    /// v1.10 Track 6: gives the crystals [`Entities::save_uuids`] saved
    /// their UUIDs back, by place in the list.
    pub(super) fn load_crystal_uuids(&mut self, props: &BTreeMap<String, String>) {
        for (c, uuid) in self.crystals.list.iter_mut().zip(read(props, CRYSTAL_KEY)) {
            c.uuid = uuid;
        }
        for (c, tags) in self.crystals.list.iter_mut().zip(super::tags::read(props, CRYSTAL_TAGS_KEY)) {
            c.tags = tags;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuids_print_and_read_as_javas() {
        let u = Uuid::random(0x0123_4567_89ab_cdef, 0xfedc_ba98_7654_3210);
        let text = u.to_string();
        assert_eq!(text, "01234567-89ab-4def-bedc-ba9876543210");
        assert_eq!(Uuid::parse(&text), Some(u));
        assert_eq!(u.ints(), [0x0123_4567, 0x89ab_4def_u32 as i32, 0xbedc_ba98_u32 as i32, 0x7654_3210]);
        assert_eq!(Uuid::parse("Steve"), None);
        assert_eq!(Uuid::parse("00000000-0000-0000-0000-000000000000"), None);
    }
}
