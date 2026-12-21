//! v1.7 Track 1: the host's data pack recipes and advancements go to a
//! guest in ordered [`Packet::PackRecipes`] and [`Packet::PackAdvancements`]
//! parts (LAN tags 15 and 16), one part per host tick, after every data
//! pack install. Java's server sends the recipe book's displays
//! (`ClientboundRecipeBookAddPacket`) and the advancement tree
//! (`ClientboundUpdateAdvancementsPacket`); here the guest gets the pack
//! files and builds both itself, as the host does. The host always sends
//! all five kinds, even if empty. Only the last dialog part publishes
//! the install. Until then the guest continues using the previous one.

use std::collections::VecDeque;

use serde_json::Value;
use voxelcraft::lan::{MAX_PACK_BYTES, PACK_PART_BYTES, Packet};

/// The host's parts still to go to one guest.
#[derive(Default)]
pub(super) struct Sender {
    queue: VecDeque<Packet>,
    /// The data pack install (`datapack::generation`) last queued.
    pub(super) generation: Option<u64>,
}

/// The key of the placeholder a guest gets in place of a payload too large
/// to send (issue #147): `{"unsynced": bytes}`.
const UNSYNCED_KEY: &str = "unsynced";

/// Splits one payload into its parts.
fn parts(payload: &Value, make: fn(bool, Vec<u8>) -> Packet) -> Vec<Packet> {
    parts_within(payload, make, MAX_PACK_BYTES)
}

/// [`parts`] with the limit `max`. v1.10 Track 1 (issue #147): a payload
/// over it isn't skipped, which left a guest presenting the previous
/// install's data of that kind as current, but replaced by one placeholder
/// part (`{"unsynced": bytes}`): the guest falls back to the built-in data
/// of that kind and says the host's couldn't be sent.
fn parts_within(payload: &Value, make: fn(bool, Vec<u8>) -> Packet, max: usize) -> Vec<Packet> {
    let bytes = serde_json::to_vec(payload).unwrap_or_default();
    if bytes.is_empty() || bytes.len() > max {
        log::warn!(
            "Data pack data too large for LAN guests: {} bytes; they are told and use the built-in data",
            bytes.len()
        );
        let placeholder = serde_json::to_vec(&serde_json::json!({ UNSYNCED_KEY: bytes.len() })).unwrap_or_default();
        return vec![make(true, placeholder)];
    }
    let chunks: Vec<&[u8]> = bytes.chunks(PACK_PART_BYTES).collect();
    let n = chunks.len();
    chunks.into_iter().enumerate().map(|(i, c)| make(i + 1 == n, c.to_vec())).collect()
}

impl Sender {
    /// Queues the installed packs' data when an install since the last one
    /// sent changed it. A guest that has only ever had the built-in data
    /// gets nothing.
    pub(super) fn update(&mut self) {
        // A transfer under way finishes first, so the guest never joins two
        // installs' parts; the newest install goes after it.
        if !self.queue.is_empty() {
            return;
        }
        let generation = voxelcraft::datapack::generation();
        if self.generation == Some(generation) {
            return;
        }
        let first = self.generation.is_none();
        self.generation = Some(generation);
        if first && voxelcraft::datapack::active::active().is_none() {
            return;
        }
        let (recipes, advancements) = voxelcraft::datapack::active::lan_payload();
        // v1.8 Track 2: the behaviour tags first (LAN tag 22).
        let tags = voxelcraft::datapack::active::lan_tags_payload();
        self.queue.extend(parts(&tags, |last, bytes| Packet::PackTags { last, bytes }));
        // v1.9 Track 7: the changed block sound sets (LAN tag 42).
        let sound_sets = voxelcraft::datapack::sound_sets::lan_payload();
        self.queue.extend(parts(&sound_sets, |last, bytes| Packet::PackSoundSets { last, bytes }));
        self.queue.extend(parts(&recipes, |last, bytes| Packet::PackRecipes { last, bytes }));
        self.queue.extend(parts(&advancements, |last, bytes| Packet::PackAdvancements { last, bytes }));
        // v1.8 Track 7: the dialogs and dialog tags (LAN tag 30).
        let dialogs = voxelcraft::dialog::Registry::current().to_lan();
        self.queue.extend(parts(&dialogs, |last, bytes| Packet::DialogRegistryPart { last, bytes }));
    }

    /// The next part, and whether it was the last of all.
    pub(super) fn next(&mut self) -> Option<(Packet, bool)> {
        let p = self.queue.pop_front()?;
        Some((p, self.queue.is_empty()))
    }

    /// Progress snapshots must follow the entire install they refer to.
    /// A newer reload might already be waiting behind this transfer.
    pub(super) fn current(&self) -> bool {
        self.queue.is_empty() && self.generation == Some(voxelcraft::datapack::generation())
    }
}

/// The guest's next install, built in the order used by the sender.
#[derive(Default)]
pub(super) struct Receiver {
    next: Done,
    pending: Vec<u8>,
    pub(super) dialogs: Value,
    pub(super) remote: voxelcraft::datapack::active::Remote,
    /// v1.10 Track 1 (issue #147): the kinds the host couldn't send since
    /// the game last asked, with their size in bytes.
    unsynced: Vec<(Done, usize)>,
}

/// What a completed payload changed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Done {
    Recipes,
    Advancements,
    #[default]
    Tags,
    /// v1.9 Track 7: the block sound sets.
    SoundSets,
    /// v1.8 Track 7: the dialog registry, in [`Receiver::dialogs`].
    Dialogs,
}

impl Receiver {
    /// Returns true only for the last part of a complete install. A
    /// skipped or repeated kind would mix different installs.
    pub(super) fn push(&mut self, packet: &Packet) -> Result<bool, ()> {
        let (last, bytes, done) = match packet {
            Packet::PackRecipes { last, bytes } => (*last, bytes, Done::Recipes),
            Packet::PackAdvancements { last, bytes } => (*last, bytes, Done::Advancements),
            Packet::PackTags { last, bytes } => (*last, bytes, Done::Tags),
            Packet::PackSoundSets { last, bytes } => (*last, bytes, Done::SoundSets),
            Packet::DialogRegistryPart { last, bytes } => (*last, bytes, Done::Dialogs),
            _ => return Err(()),
        };
        let pending = &mut self.pending;
        if done != self.next || bytes.is_empty() || pending.len() + bytes.len() > MAX_PACK_BYTES {
            return Err(());
        }
        pending.extend_from_slice(bytes);
        if !last {
            return Ok(false);
        }
        let whole = std::mem::take(pending);
        let v: Value = serde_json::from_slice(&whole).map_err(|_| ())?;
        if !v.is_object() {
            return Err(());
        }
        self.next = match done {
            Done::Tags => Done::SoundSets,
            Done::SoundSets => Done::Recipes,
            Done::Recipes => Done::Advancements,
            Done::Advancements => Done::Dialogs,
            Done::Dialogs => Done::Tags,
        };
        // v1.10 Track 1 (issue #147): the host's data of this kind was too
        // large to send: the built-in data of the kind, not the last
        // install's, and the game says so.
        if let Some(bytes) = v.get(UNSYNCED_KEY).and_then(Value::as_u64) {
            let empty = serde_json::json!({});
            match done {
                Done::Recipes => self.remote.set_recipes(&empty),
                Done::Advancements => self.remote.set_advancements(&empty),
                Done::Tags => self.remote.set_tags(&empty),
                Done::SoundSets => self.remote.sound_sets = Value::Null,
                Done::Dialogs => self.dialogs = voxelcraft::dialog::Registry::builtin().to_lan(),
            }
            self.unsynced.push((done, usize::try_from(bytes).unwrap_or(usize::MAX)));
            return Ok(done == Done::Dialogs);
        }
        match done {
            Done::Recipes => self.remote.set_recipes(&v),
            Done::Advancements => self.remote.set_advancements(&v),
            Done::Tags => self.remote.set_tags(&v),
            Done::SoundSets => self.remote.sound_sets = v,
            Done::Dialogs => self.dialogs = v,
        }
        Ok(done == Done::Dialogs)
    }

    /// v1.10 Track 1 (issue #147): the lines telling the player which of
    /// the host's data couldn't be sent since the last call.
    pub(super) fn take_unsynced(&mut self) -> Vec<String> {
        std::mem::take(&mut self.unsynced).into_iter().map(|(done, bytes)| unsynced_line(done, bytes)).collect()
    }
}

/// What a guest is told when the host's data of one kind was too large.
fn unsynced_line(done: Done, bytes: usize) -> String {
    let what = match done {
        Done::Recipes => "recipes",
        Done::Advancements => "advancements",
        Done::Tags => "tags",
        Done::SoundSets => "block sound sets",
        Done::Dialogs => "dialogs",
    };
    let mib = |b: usize| b.div_ceil(1024 * 1024);
    format!(
        "The host's data pack {what} couldn't be sent ({} MiB, over the {} MiB limit): the built-in {what} are used instead",
        mib(bytes),
        mib(MAX_PACK_BYTES)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_data_over_a_frame_reaches_the_guest_in_parts() {
        let files: Vec<Value> = (0..3000)
            .map(|i| {
                serde_json::json!([
                    format!("demo:r{i}"),
                    format!("{{\"type\":\"x\",\"pad\":\"{}\"}}", "y".repeat(200)),
                    true
                ])
            })
            .collect();
        let recipes = serde_json::json!({"files": files, "tags": {"planks": ["oak_planks"]}});
        let advancements = serde_json::json!({"files": [["demo:root", "{}", true]]});
        let recipe_parts = parts(&recipes, |last, bytes| Packet::PackRecipes { last, bytes });
        assert!(recipe_parts.len() > 1, "over one frame");
        // v1.8 Track 2: the behaviour tags (LAN tag 22).
        let tags =
            serde_json::json!({"block": {"mineable/pickaxe": ["dirt"], "not_read": ["x"]}, "nope": {"a": ["b"]}});
        let mut queue = parts(&tags, |last, bytes| Packet::PackTags { last, bytes });
        // v1.9 Track 7: the block sound sets (LAN tag 42).
        let sets = serde_json::json!({"wood": {"volume": 1.0, "pitch": 1.5}});
        queue.extend(parts(&sets, |last, bytes| Packet::PackSoundSets { last, bytes }));
        queue.extend(recipe_parts);
        queue.extend(parts(&advancements, |last, bytes| Packet::PackAdvancements { last, bytes }));
        let dialogs = serde_json::json!({"files": {}, "tags": {}});
        queue.extend(parts(&dialogs, |last, bytes| Packet::DialogRegistryPart { last, bytes }));
        let mut receiver = Receiver::default();
        let count = queue.len();
        for (i, packet) in queue.into_iter().enumerate() {
            let wire = packet.encode().unwrap();
            assert!(wire.len() - 4 <= voxelcraft::lan::MAX_FRAME);
            let back = Packet::decode(&wire[4..]).unwrap();
            assert_eq!(receiver.push(&back).unwrap(), i + 1 == count);
        }
        assert_eq!(receiver.dialogs, dialogs);
        assert_eq!(receiver.remote.sound_sets, sets);
        assert_eq!(receiver.remote.tags.len(), 1, "only kinds and tags the game reads");
        assert_eq!(receiver.remote.tags["block"].len(), 1);
        assert_eq!(receiver.remote.tags["block"]["mineable/pickaxe"], ["dirt"]);
        assert_eq!(receiver.remote.recipes.len(), 3000);
        assert_eq!(receiver.remote.recipes[0].0, "demo:r0");
        assert_eq!(receiver.remote.item_tags["planks"], ["oak_planks"]);
        assert_eq!(receiver.remote.advancements[0].0, "demo:root");
        // A part that isn't JSON when whole is refused.
        let mut bad = Receiver::default();
        assert!(bad.push(&Packet::PackTags { last: true, bytes: b"{nope".to_vec() }).is_err());
    }

    #[test]
    fn missing_repeated_and_interleaved_kinds_never_publish_a_partial_install() {
        let mut receiver = Receiver::default();
        let tags = Packet::PackTags { last: true, bytes: b"{}".to_vec() };
        let dialogs = Packet::DialogRegistryPart { last: true, bytes: b"{}".to_vec() };
        assert!(receiver.push(&dialogs).is_err());
        assert!(!receiver.push(&tags).unwrap());
        assert!(receiver.push(&tags).is_err());
        assert!(!receiver.push(&Packet::PackSoundSets { last: false, bytes: b"{".to_vec() }).unwrap());
        assert!(receiver.push(&Packet::PackRecipes { last: true, bytes: b"{}".to_vec() }).is_err());
        assert!(receiver.push(&dialogs).is_err());
    }

    /// v1.10 Track 1 (issue #147): a later install whose recipes are too
    /// large to send doesn't leave the guest presenting the old ones as
    /// current: it gets one placeholder part, drops to the built-in recipes
    /// and is told once; the other kinds arrive as usual, and each kind
    /// falls back the same way.
    #[test]
    fn a_payload_too_large_to_send_clears_the_guests_copy_and_says_so() {
        let mut receiver = Receiver::default();
        let old = serde_json::json!({"files": [["demo:old", "{}", true]], "tags": {"planks": ["oak_planks"]}});
        let tags = serde_json::json!({"block": {"mineable/pickaxe": ["dirt"]}});
        let sets = serde_json::json!({"wood": {"volume": 1.0, "pitch": 1.5}});
        let advancements = serde_json::json!({"files": [["demo:root", "{}", true]]});
        let dialogs = serde_json::json!({"files": {}, "tags": {}});
        let first = || {
            parts(&tags, |last, bytes| Packet::PackTags { last, bytes })
                .into_iter()
                .chain(parts(&sets, |last, bytes| Packet::PackSoundSets { last, bytes }))
        };
        let last = || {
            parts(&advancements, |last, bytes| Packet::PackAdvancements { last, bytes })
                .into_iter()
                .chain(parts(&dialogs, |last, bytes| Packet::DialogRegistryPart { last, bytes }))
        };
        for p in first().chain(parts(&old, |last, bytes| Packet::PackRecipes { last, bytes })).chain(last()) {
            assert_eq!(receiver.push(&p).unwrap(), matches!(p, Packet::DialogRegistryPart { last: true, .. }));
        }
        assert_eq!(receiver.remote.recipes[0].0, "demo:old");
        assert!(receiver.take_unsynced().is_empty());
        // The next install: its recipes are over the limit.
        let big = serde_json::json!({"files": [["demo:new", "x".repeat(4096), true]], "tags": {}});
        let queue = parts_within(&big, |last, bytes| Packet::PackRecipes { last, bytes }, 1024);
        assert_eq!(queue.len(), 1, "one placeholder part");
        for packet in first().chain(queue).chain(last()) {
            let wire = packet.encode().unwrap();
            assert_eq!(
                receiver.push(&Packet::decode(&wire[4..]).unwrap()).unwrap(),
                matches!(packet, Packet::DialogRegistryPart { last: true, .. })
            );
        }
        assert!(receiver.remote.recipes.is_empty(), "no stale pack recipes");
        assert!(receiver.remote.item_tags.is_empty());
        assert_eq!(receiver.remote.advancements[0].0, "demo:root");
        let lines = receiver.take_unsynced();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].starts_with("The host's data pack recipes couldn't be sent"), "{}", lines[0]);
        assert!(receiver.take_unsynced().is_empty(), "told once");
        // Tags, sound sets and advancements fall back the same way.
        let tags_part = parts_within(&tags, |last, bytes| Packet::PackTags { last, bytes }, 8);
        assert!(!receiver.push(&tags_part[0]).unwrap());
        assert!(receiver.remote.tags.is_empty());
        let sets_part = parts_within(&sets, |last, bytes| Packet::PackSoundSets { last, bytes }, 8);
        assert!(!receiver.push(&sets_part[0]).unwrap());
        assert!(receiver.remote.sound_sets.is_null());
        for part in parts(&old, |last, bytes| Packet::PackRecipes { last, bytes }) {
            assert!(!receiver.push(&part).unwrap());
        }
        let adv_part = parts_within(&advancements, |last, bytes| Packet::PackAdvancements { last, bytes }, 8);
        assert!(!receiver.push(&adv_part[0]).unwrap());
        assert!(receiver.remote.advancements.is_empty());
        assert_eq!(receiver.take_unsynced().len(), 3);
        // Dialogs fall back to the built-in registry.
        let part = parts_within(&dialogs, |last, bytes| Packet::DialogRegistryPart { last, bytes }, 8);
        assert!(receiver.push(&part[0]).unwrap());
        assert_eq!(receiver.dialogs, voxelcraft::dialog::Registry::builtin().to_lan());
    }
}
