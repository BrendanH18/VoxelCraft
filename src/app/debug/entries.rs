//! v1.14 Track 9: which entries the debug screen shows and when, Java
//! 26.4.1's `DebugScreenEntries` and `DebugScreenEntryList`. Each entry is
//! off, in the F3 overlay or always on; the choice is kept in
//! `debug-profile.json` in the data folder, in Java's own form, so ids this
//! game has no entry for are kept as they are.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Value, json};

/// An entry of the table, by its place in [`ENTRIES`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) struct Entry(u8);

struct Spec {
    /// The id's path; the namespace is `minecraft` unless one is given.
    id: &'static str,
    /// `DebugScreenEntry.isAllowed(true)`: still shown under reduced debug
    /// info.
    reduced: bool,
    /// `DebugEntryCategory.RENDERER`: drawn in the world, not as text.
    renderer: bool,
}

const fn text(id: &'static str) -> Spec {
    Spec { id, reduced: false, renderer: false }
}

const fn open(id: &'static str) -> Spec {
    Spec { id, reduced: true, renderer: false }
}

const fn world(id: &'static str) -> Spec {
    Spec { id, reduced: false, renderer: true }
}

/// Java's entries that this game has the data for, in id order (the order
/// `DebugScreenEntryList.rebuildCurrentList` sorts them in), then the
/// game's own lines, which Java's screen has no place for.
const ENTRIES: [Spec; 31] = [
    world("3d_crosshair"),
    text("biome"),
    world("chunk_borders"),
    open("chunk_render_stats"),
    open("chunk_source_stats"),
    text("day_count"),
    world("entity_hitboxes"),
    open("entity_render_stats"),
    text("entity_spawn_counts"),
    open("fps"),
    open("game_version"),
    text("heightmap"),
    text("light_levels"),
    text("local_difficulty"),
    text("looking_at_block_state"),
    text("looking_at_block_tags"),
    text("looking_at_entity"),
    text("looking_at_entity_tags"),
    text("looking_at_fluid_state"),
    text("looking_at_fluid_tags"),
    open("memory"),
    text("particle_render_stats"),
    text("player_position"),
    open("player_section_position"),
    text("player_speed"),
    text("post_effects"),
    open("simple_performance_impactors"),
    open("system_specs"),
    open("tps"),
    text("voxelcraft:player_state"),
    text("voxelcraft:world_state"),
];

/// The entries the rest of the game asks about by name.
impl Entry {
    pub const CROSSHAIR_3D: Entry = Entry(0);
    pub const CHUNK_BORDERS: Entry = Entry(2);
    pub const HITBOXES: Entry = Entry(6);
    pub const FPS: Entry = Entry(9);

    pub fn all() -> impl Iterator<Item = Entry> {
        (0..ENTRIES.len() as u8).map(Entry)
    }

    fn spec(self) -> &'static Spec {
        &ENTRIES[usize::from(self.0)]
    }

    /// The id's path, which the Debug Options screen shows.
    pub fn name(self) -> &'static str {
        self.spec().id.rsplit(':').next().unwrap_or_default()
    }

    pub fn id(self) -> String {
        let id = self.spec().id;
        if id.contains(':') { id.to_owned() } else { format!("minecraft:{id}") }
    }

    fn find(id: &str) -> Option<Entry> {
        let path = id.strip_prefix("minecraft:").unwrap_or(id);
        ENTRIES.iter().position(|e| e.id == path).map(|i| Entry(i as u8))
    }

    pub fn renderer(self) -> bool {
        self.spec().renderer
    }

    /// `DebugScreenEntry.isAllowed`.
    pub fn allowed(self, reduced: bool) -> bool {
        !reduced || self.spec().reduced
    }
}

/// `DebugScreenEntryStatus`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(in crate::app) enum Status {
    AlwaysOn,
    InOverlay,
    #[default]
    Never,
}

impl Status {
    fn name(self) -> &'static str {
        match self {
            Self::AlwaysOn => "alwaysOn",
            Self::InOverlay => "inOverlay",
            Self::Never => "never",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [Self::AlwaysOn, Self::InOverlay, Self::Never].into_iter().find(|s| s.name() == name)
    }
}

/// `DebugScreenProfile`, a ready-made choice of entries.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(in crate::app) enum Profile {
    Default,
    Performance,
}

impl Profile {
    pub const ALL: [Profile; 2] = [Profile::Default, Profile::Performance];

    fn name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Performance => "performance",
        }
    }

    /// `debug.options.profile.*`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Default => "Default profile",
            Self::Performance => "Performance profile",
        }
    }

    /// `DebugScreenEntries.PROFILES`.
    fn statuses(self) -> &'static [(&'static str, Status)] {
        use Status::{AlwaysOn, InOverlay};
        match self {
            Self::Default => &[
                ("3d_crosshair", InOverlay),
                ("game_version", InOverlay),
                ("tps", InOverlay),
                ("fps", InOverlay),
                ("memory", InOverlay),
                ("system_specs", InOverlay),
                ("player_position", InOverlay),
                ("player_section_position", InOverlay),
                ("simple_performance_impactors", InOverlay),
            ],
            Self::Performance => &[
                ("tps", InOverlay),
                ("fps", AlwaysOn),
                ("gpu_utilization", InOverlay),
                ("memory", InOverlay),
                ("simple_performance_impactors", InOverlay),
            ],
        }
    }
}

/// More entries than this in the file are not Java's, and are left out.
const MOST_KEPT: usize = 256;

/// The player's choice, `DebugScreenEntryList`.
pub(in crate::app) struct Entries {
    /// `None` for one the profile or the file has no word of, which is off
    /// but which [`Entries::toggle`] treats differently.
    status: [Option<Status>; ENTRIES.len()],
    /// The profile in use, until an entry is changed.
    profile: Option<Profile>,
    /// Counts the changes, for what is laid out from the entries.
    version: u32,
    /// Java's entries that this game doesn't have, as the file gave them.
    others: BTreeMap<String, Status>,
    /// `debug-profile.json`; `None` in scripted runs, which save nothing.
    path: Option<PathBuf>,
}

impl Default for Entries {
    fn default() -> Self {
        let mut out =
            Self { status: Default::default(), profile: None, version: 0, others: BTreeMap::new(), path: None };
        out.use_profile(Profile::Default);
        out
    }
}

impl Entries {
    /// Reads `path`. A file that can't be read is replaced with the default
    /// profile, as in Java.
    pub fn load(path: Option<PathBuf>) -> Self {
        let mut out = Self { path, ..Self::default() };
        let Some(text) = out.path.as_deref().and_then(|p| std::fs::read_to_string(p).ok()) else { return out };
        if let Err(reason) = out.read(&text) {
            log::error!("Couldn't read the debug profile file, resetting to default: {reason}");
            out.use_profile(Profile::Default);
            out.save();
        }
        out
    }

    fn read(&mut self, text: &str) -> Result<(), String> {
        let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
        let v = v.as_object().ok_or("not an object")?;
        if let Some(profile) = v.get("profile") {
            let name = profile.as_str().ok_or("the profile isn't a name")?;
            let profile =
                Profile::ALL.into_iter().find(|p| p.name() == name).ok_or_else(|| format!("no profile {name}"))?;
            self.use_profile(profile);
            return Ok(());
        }
        self.status = Default::default();
        self.others.clear();
        self.profile = None;
        let Some(custom) = v.get("custom") else { return Ok(()) };
        for (id, status) in custom.as_object().ok_or("custom isn't an object")?.iter().take(MOST_KEPT) {
            let status = status.as_str().and_then(Status::from_name).ok_or_else(|| format!("{id} has no status"))?;
            match Entry::find(id) {
                Some(e) => self.status[usize::from(e.0)] = Some(status),
                None => {
                    self.others.insert(id.clone(), status);
                }
            }
        }
        Ok(())
    }

    fn text(&self) -> String {
        if let Some(profile) = self.profile {
            return json!({"profile": profile.name()}).to_string();
        }
        let own = Entry::all().filter_map(|e| Some((e.id(), self.status[usize::from(e.0)]?)));
        let others = self.others.iter().map(|(id, s)| (id.clone(), *s));
        let custom: serde_json::Map<String, Value> = own.chain(others).map(|(id, s)| (id, json!(s.name()))).collect();
        json!({"custom": custom}).to_string()
    }

    fn save(&self) {
        let Some(path) = &self.path else { return };
        let written =
            path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(path, self.text()));
        if let Err(e) = written {
            log::error!("Failed to save {}: {e}", path.display());
        }
    }

    fn use_profile(&mut self, profile: Profile) {
        self.status = Default::default();
        self.others.clear();
        for &(id, status) in profile.statuses() {
            match Entry::find(id) {
                Some(e) => self.status[usize::from(e.0)] = Some(status),
                None => {
                    self.others.insert(format!("minecraft:{id}"), status);
                }
            }
        }
        self.profile = Some(profile);
        self.version += 1;
    }

    /// `loadProfile`, saved.
    pub fn choose(&mut self, profile: Profile) {
        self.use_profile(profile);
        self.save();
    }

    pub fn using(&self, profile: Profile) -> bool {
        self.profile == Some(profile)
    }

    /// `getStatus`.
    pub fn get(&self, entry: Entry) -> Status {
        self.status[usize::from(entry.0)].unwrap_or_default()
    }

    /// `getCurrentlyEnabledVersion`.
    pub fn version(&self) -> u32 {
        self.version
    }

    pub fn set(&mut self, entry: Entry, status: Status) {
        self.profile = None;
        self.version += 1;
        self.status[usize::from(entry.0)] = Some(status);
        self.save();
    }

    /// `toggleStatus`, F3+B's and F3+G's: what is on goes off, and what was
    /// turned off comes back with the overlay when that is open, else for
    /// good, as does what was never set. Returns whether it is on now.
    pub fn toggle(&mut self, entry: Entry, overlay: bool) -> bool {
        let status = match self.status[usize::from(entry.0)] {
            Some(Status::AlwaysOn) => Status::Never,
            Some(Status::InOverlay) if overlay => Status::Never,
            Some(Status::Never) if overlay => Status::InOverlay,
            Some(Status::InOverlay | Status::Never) | None => Status::AlwaysOn,
        };
        self.set(entry, status);
        status != Status::Never
    }

    /// `isCurrentlyEnabled`.
    pub fn shows(&self, entry: Entry, overlay: bool, reduced: bool) -> bool {
        let on = match self.get(entry) {
            Status::AlwaysOn => true,
            Status::InOverlay => overlay,
            Status::Never => false,
        };
        on && entry.allowed(reduced)
    }

    /// The text entries showing now, in Java's order.
    pub fn shown(&self, overlay: bool, reduced: bool) -> impl Iterator<Item = Entry> + '_ {
        Entry::all().filter(move |&e| !e.renderer() && self.shows(e, overlay, reduced))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str) -> Entry {
        Entry::find(id).unwrap()
    }

    /// `DebugScreenEntries`: the ids, sorted, and `isAllowed` of each.
    #[test]
    fn the_table_is_javas() {
        let java: Vec<&str> = ENTRIES.iter().map(|e| e.id).filter(|id| !id.contains(':')).collect();
        assert!(java.is_sorted(), "{java:?}");
        assert_eq!(java.len() + 2, ENTRIES.len(), "the game's own entries come last");
        assert_eq!(entry("minecraft:3d_crosshair"), Entry::CROSSHAIR_3D);
        assert_eq!(entry("minecraft:chunk_borders"), Entry::CHUNK_BORDERS);
        assert_eq!(entry("minecraft:entity_hitboxes"), Entry::HITBOXES);
        assert_eq!(entry("minecraft:fps"), Entry::FPS);
        let reduced: Vec<&str> = Entry::all().filter(|e| e.allowed(true)).map(Entry::name).collect();
        assert_eq!(
            reduced,
            [
                "chunk_render_stats",
                "chunk_source_stats",
                "entity_render_stats",
                "fps",
                "game_version",
                "memory",
                "player_section_position",
                "simple_performance_impactors",
                "system_specs",
                "tps",
            ]
        );
        assert!(Entry::all().all(|e| e.allowed(false)));
    }

    /// `DebugScreenEntries.PROFILES`: what F3 shows before anything is
    /// changed, and nothing at all without F3.
    #[test]
    fn f3_starts_with_javas_default_entries() {
        let entries = Entries::default();
        let names = |overlay, reduced| entries.shown(overlay, reduced).map(Entry::name).collect::<Vec<_>>();
        assert_eq!(
            names(true, false),
            [
                "fps",
                "game_version",
                "memory",
                "player_position",
                "player_section_position",
                "simple_performance_impactors",
                "system_specs",
                "tps",
            ]
        );
        assert!(entries.shows(Entry::CROSSHAIR_3D, true, false));
        assert!(names(false, false).is_empty());
        // `reducedDebugInfo` takes the position and the 3D crosshair away.
        assert!(!names(true, true).contains(&"player_position"));
        assert!(names(true, true).contains(&"player_section_position"));
        assert!(!entries.shows(Entry::CROSSHAIR_3D, true, true));
        let mut entries = entries;
        entries.choose(Profile::Performance);
        assert_eq!(entries.shown(false, false).map(Entry::name).collect::<Vec<_>>(), ["fps"]);
    }

    /// `DebugScreenEntryList.toggleStatus`.
    #[test]
    fn a_key_turns_an_entry_on_and_off_as_java_does() {
        let mut e = Entries::default();
        let boxes = Entry::HITBOXES;
        assert!(e.toggle(boxes, true), "no word of it yet: on for good, whatever shows");
        assert_eq!(e.get(boxes), Status::AlwaysOn);
        assert!(!e.toggle(boxes, true));
        assert_eq!(e.get(boxes), Status::Never);
        assert!(e.toggle(boxes, true));
        assert_eq!(e.get(boxes), Status::InOverlay);
        assert!(e.shows(boxes, true, false) && !e.shows(boxes, false, false));
        // In the overlay while that is closed: the key brings it out for good.
        assert!(e.toggle(boxes, false));
        assert_eq!(e.get(boxes), Status::AlwaysOn);
        e.set(boxes, Status::InOverlay);
        assert!(!e.toggle(boxes, true));
        assert!(!e.using(Profile::Default), "a change leaves the profile");
    }

    /// `debug-profile.json` in Java's form, read back, with the entries
    /// only Java has kept.
    #[test]
    fn choices_are_saved_in_javas_file() {
        let dir = std::env::temp_dir().join(format!("voxelcraft-debug-profile-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("debug-profile.json");
        let mut e = Entries::load(Some(path.clone()));
        assert!(e.using(Profile::Default) && !path.exists(), "nothing is written before a change");
        e.choose(Profile::Performance);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"profile":"performance"}"#);
        assert!(Entries::load(Some(path.clone())).using(Profile::Performance));

        std::fs::write(
            &path,
            r#"{"custom":{"minecraft:biome":"alwaysOn","minecraft:fps":"never","minecraft:lightmap_texture":"inOverlay"}}"#,
        )
        .unwrap();
        let mut e = Entries::load(Some(path.clone()));
        assert_eq!(e.shown(false, false).map(Entry::name).collect::<Vec<_>>(), ["biome"]);
        e.set(entry("light_levels"), Status::InOverlay);
        let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(
            v,
            json!({"custom": {
                "minecraft:biome": "alwaysOn",
                "minecraft:fps": "never",
                "minecraft:light_levels": "inOverlay",
                "minecraft:lightmap_texture": "inOverlay",
            }})
        );
        // A broken file starts over with the default profile.
        for broken in ["{", "[]", r#"{"profile":"mine"}"#, r#"{"custom":{"minecraft:fps":"maybe"}}"#] {
            std::fs::write(&path, broken).unwrap();
            assert!(Entries::load(Some(path.clone())).using(Profile::Default), "{broken}");
            assert_eq!(std::fs::read_to_string(&path).unwrap(), r#"{"profile":"default"}"#);
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
