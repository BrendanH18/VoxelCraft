//! Custom mobs (v1.13 Track 3, docs/mods.md): named variants of the game's
//! own mobs, read from a mod's `content/mobs/<name>.json`.
//!
//! - [`definition`]: the file, checked field by field.
//! - This file: the registry every definition goes into once, at launch, and
//!   [`Custom`], what a mob carries of it.
//! - [`spawning`]: which custom mobs spawn by themselves in a biome.
//! - [`eggs`]: what the item table needs of their spawn eggs.
//! - [`textures`]: their textures, for the mob atlas.
//!
//! What a definition changes about a living mob is in `entity::custom`, how
//! mod code steers one in `entity::intent`, and natural spawning in
//! `entity::custom::spawning`.
//!
//! The registry is the process's, like the block tables: mods are read once,
//! at launch. Until something is registered every question here is one
//! relaxed load.

use std::sync::atomic::{AtomicUsize, Ordering};

pub mod definition;
pub mod eggs;
pub mod spawning;
pub mod textures;

pub use definition::{BiomeRef, Definition, Egg, Refused, Spawn, valid_mod_id, valid_name};

use crate::entity::MobKind;

/// The most custom mobs all mods may define together.
pub const MAX_MOBS: usize = 256;

/// How many are registered, for [`any`] and as the registry's version (it
/// only grows).
#[cfg(not(test))]
static COUNT: AtomicUsize = AtomicUsize::new(0);
#[cfg(not(test))]
static REGISTRY: std::sync::RwLock<Vec<&'static Definition>> = std::sync::RwLock::new(Vec::new());

// The library's unit tests run side by side in one process, and many check
// Java's spawning to the entity. Each thread has its own registry there, so a
// test's custom mobs are its own.
#[cfg(test)]
thread_local! {
    static COUNT: AtomicUsize = const { AtomicUsize::new(0) };
    static REGISTRY: std::sync::RwLock<Vec<&'static Definition>> = const { std::sync::RwLock::new(Vec::new()) };
}

#[cfg(not(test))]
fn read<T>(f: impl FnOnce(&[&'static Definition]) -> T) -> T {
    f(&REGISTRY.read().unwrap_or_else(|e| e.into_inner()))
}
#[cfg(test)]
fn read<T>(f: impl FnOnce(&[&'static Definition]) -> T) -> T {
    REGISTRY.with(|r| f(&r.read().unwrap_or_else(|e| e.into_inner())))
}

/// How many custom mobs are registered.
#[inline]
#[cfg(not(test))]
pub fn count() -> usize {
    COUNT.load(Ordering::Relaxed)
}
#[cfg(test)]
pub fn count() -> usize {
    COUNT.with(|c| c.load(Ordering::Relaxed))
}

/// Whether any custom mob is registered: the check a hook starts with.
#[inline]
pub fn any() -> bool {
    count() != 0
}

/// Registers the custom mob `name` of the mod `mod_id` from its file's text,
/// or says what is wrong with it. Called once for each file, at launch and
/// before a world is opened; the definition stays for the life of the game.
///
/// A refused file changes nothing, so the loader can go on with the next.
pub fn register(mod_id: &str, name: &str, json: &str) -> Result<&'static Definition, Refused> {
    let def = Definition::parse(mod_id, name, json)?;
    let refuse = |reason: String| Err(Refused { id: def.id.clone(), reason });
    let add = |all: &mut Vec<&'static Definition>| {
        if all.iter().any(|d| d.id == def.id) {
            return refuse("this mob is already defined".into());
        }
        if all.len() >= MAX_MOBS {
            return refuse(format!("there are already {MAX_MOBS} custom mobs"));
        }
        let def: &'static Definition = Box::leak(Box::new(def.clone()));
        all.push(def);
        Ok((def, all.len()))
    };
    #[cfg(not(test))]
    let (def, n) = add(&mut REGISTRY.write().unwrap_or_else(|e| e.into_inner()))?;
    #[cfg(test)]
    let (def, n) = REGISTRY.with(|r| add(&mut r.write().unwrap_or_else(|e| e.into_inner())))?;
    #[cfg(not(test))]
    COUNT.store(n, Ordering::Release);
    #[cfg(test)]
    COUNT.with(|c| c.store(n, Ordering::Release));
    Ok(def)
}

/// The custom mob with the id `mod_id:name`.
pub fn find(id: &str) -> Option<&'static Definition> {
    if !any() {
        return None;
    }
    read(|all| all.iter().find(|d| d.id == id).copied())
}

/// Every registered custom mob, in the order they were registered.
pub fn all() -> Vec<&'static Definition> {
    if any() { read(<[_]>::to_vec) } else { Vec::new() }
}

/// The place `def` has in [`all`].
pub fn index_of(def: &'static Definition) -> Option<usize> {
    read(|all| all.iter().position(|d| std::ptr::eq(*d, def)))
}

/// What a mob carries of the custom mob it is: the id, which is what is
/// saved, and the definition when its mod is installed.
///
/// It holds while the mob is of the kind it was given to. A conversion (a
/// zombie that drowns, a piglin that zombifies, a tadpole that grows up)
/// makes a mob of another kind with another body, so the custom mob ends
/// there and what comes out is Java's.
#[derive(Clone, Debug)]
pub struct Custom {
    id: Box<str>,
    kind: MobKind,
    def: Option<&'static Definition>,
    /// The name a LAN host sent, for a guest that lacks the mod.
    shown: Option<Box<str>>,
}

impl PartialEq for Custom {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.kind == other.kind && self.shown == other.shown
    }
}

impl Custom {
    /// A mob of `def`'s base that is this custom mob.
    pub fn new(def: &'static Definition) -> Self {
        Self { id: def.id.as_str().into(), kind: def.base, def: Some(def), shown: None }
    }

    /// The custom mob a save or a LAN host names on a mob of `kind`. An id
    /// no installed mod defines is kept, and the mob is its base meanwhile.
    /// The same goes for one whose definition has another base now. `None`
    /// for text that can't be an id.
    pub fn named(id: &str, kind: MobKind) -> Option<Self> {
        let (mod_id, name) = id.split_once(':')?;
        if !valid_mod_id(mod_id) || !valid_name(name) {
            return None;
        }
        Some(Self { id: id.into(), kind, def: find(id).filter(|d| d.base == kind), shown: None })
    }

    /// [`Self::named`] with the name a LAN host shows for it.
    pub fn from_host(id: &str, name: Option<&str>, kind: MobKind) -> Option<Self> {
        let ok = |n: &&str| !n.is_empty() && n.chars().count() <= definition::MAX_NAME && !n.contains('§');
        let shown = name.filter(ok).filter(|n| !n.chars().any(char::is_control)).map(Into::into);
        Self::named(id, kind).map(|c| Self { shown, ..c })
    }

    /// `mod_id:name`.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// Whether it still holds for a mob of `kind`.
    pub fn holds(&self, kind: MobKind) -> bool {
        self.kind == kind
    }

    /// The definition, when its mod is installed.
    pub fn definition(&self) -> Option<&'static Definition> {
        self.def
    }

    /// The name players see: its definition's, or the one its host sent.
    pub fn name(&self) -> Option<&str> {
        match self.def {
            Some(d) => Some(&d.name),
            None => self.shown.as_deref(),
        }
    }
}

#[cfg(test)]
mod tests;
