//! Finds the mods, reads them and decides which load and in what order.
//! They are read once, at launch: their blocks and items must exist before
//! anything reads the block tables ([`Installed::load`]).
//!
//! A mod that can't load is refused with a reason the player can act on, and
//! so are the mods that need it. The rest load.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use super::Stopped;
use super::limits;
use super::manifest::{Manifest, valid_id};
use super::ops::key::Remembered;
use super::package::Package;
use super::runtime::Code;

/// A mod that loaded: its package and its compiled code.
#[derive(Debug)]
pub struct Mod {
    pub package: Package,
    pub(super) server: Option<Code>,
    pub(super) client: Option<Code>,
}

impl Mod {
    pub fn manifest(&self) -> &Manifest {
        &self.package.manifest
    }

    pub fn id(&self) -> &str {
        &self.package.manifest.id
    }

    /// The name of its folder or zip, as [`Refused::file`] has it.
    pub fn file(&self) -> String {
        file_name(self.package.path())
    }
}

/// A package that didn't load, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Refused {
    /// The folder or zip's name.
    pub file: String,
    pub manifest: Option<Manifest>,
    pub reason: String,
}

/// The mods of this launch.
#[derive(Clone, Debug, Default)]
pub struct Installed {
    dir: Option<PathBuf>,
    mods: Vec<Arc<Mod>>,
    refused: Vec<Refused>,
    off: Vec<Manifest>,
    /// The packages that opened and are off or refused, without their code,
    /// so the Mods screen can show what is in them.
    aside: Vec<Arc<Mod>>,
    warnings: Vec<(String, String)>,
    /// The keys the mods' client code registered when it last started.
    pub(super) keys: Remembered,
    /// What the open world stopped, or the last one. Clones share it.
    stopped: Arc<Mutex<Vec<Stopped>>>,
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().escape_debug().to_string()).unwrap_or_default()
}

/// The packages in `dir`, by file name. Hidden files and files that aren't
/// zips are left alone.
fn candidates(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(format!("can't read the mods folder {}: {e}", dir.display())),
    };
    let mut found: Vec<PathBuf> = entries
        .take(limits::FOLDER_ENTRIES)
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            !name.starts_with('.') && (name.ends_with(".zip") || !p.is_file())
        })
        .collect();
    found.sort();
    Ok(found)
}

impl Installed {
    /// No mods: `--no-mods`, scripted runs, tests.
    pub fn none() -> Installed {
        Installed::default()
    }

    /// Reads and compiles every mod in `dir` that isn't switched off. It
    /// logs nothing, since the log may not be open yet: see
    /// [`Installed::log`].
    pub fn load(dir: &Path) -> Installed {
        let mut installed = Installed { dir: Some(dir.to_path_buf()), ..Installed::default() };
        let switches = Switches::load(dir);
        if let Some(trouble) = &switches.trouble {
            installed.warn("", trouble.clone());
        }
        let files = candidates(dir).unwrap_or_else(|e| {
            installed.warn("", e);
            Vec::new()
        });
        installed.read(files, &switches);
        installed
    }

    /// Only these packages, wherever they are, as [`Installed::load`] would
    /// read them from a mods folder of their own ([`super::check`]).
    pub fn of(files: Vec<PathBuf>) -> Installed {
        let mut installed = Installed::default();
        installed.read(files, &Switches::default());
        installed
    }

    /// Just this mod, which loaded.
    pub(super) fn only(m: &Arc<Mod>) -> Installed {
        Installed { mods: vec![m.clone()], ..Installed::default() }
    }

    fn read(&mut self, files: Vec<PathBuf>, switches: &Switches) {
        let mut found: BTreeMap<String, Vec<Package>> = BTreeMap::new();
        for path in files {
            match Package::open(&path) {
                Ok(p) if switches.is_off(p.id()) => {
                    self.off.push(p.manifest.clone());
                    self.put_aside(p);
                }
                Ok(p) => found.entry(p.id().to_owned()).or_default().push(p),
                Err((manifest, reason)) => {
                    self.refused.push(Refused { file: file_name(&path), manifest: manifest.map(|m| *m), reason });
                }
            }
        }
        let mut refuse = |p: Package, reason: String| {
            self.refused.push(Refused { file: file_name(p.path()), manifest: Some(p.manifest.clone()), reason });
            self.put_aside(p);
        };
        let mut mods = BTreeMap::new();
        for (id, mut copies) in found {
            if copies.len() > 1 {
                let files: Vec<String> = copies.iter().map(|p| file_name(p.path())).collect();
                for p in copies {
                    refuse(p, format!("{} have the same id, \"{id}\"; keep one", files.join(" and ")));
                }
                continue;
            }
            let Some(package) = copies.pop() else { continue };
            if mods.len() >= limits::MODS {
                refuse(package, format!("only {} mods can be loaded at once", limits::MODS));
                continue;
            }
            let m = &package.manifest;
            let code = |path: &Option<String>| match path {
                Some(path) => package
                    .read(path, limits::MODULE_BYTES)
                    .and_then(|bytes| Code::compile(&bytes).map_err(|e| format!("\"{path}\" {e}")))
                    .map(Some),
                None => Ok(None),
            };
            // One file may be both halves; it is compiled once.
            let server = code(&m.server);
            let client = if m.client == m.server { server.clone() } else { code(&m.client) };
            match (server, client) {
                (Ok(server), Ok(client)) => {
                    mods.insert(id, Arc::new(Mod { package, server, client }));
                }
                (Err(e), _) | (_, Err(e)) => refuse(package, e),
            }
        }
        self.settle(mods);
    }

    /// The loaded mods in load order.
    pub fn mods(&self) -> &[Arc<Mod>] {
        &self.mods
    }

    pub fn refused(&self) -> &[Refused] {
        &self.refused
    }

    /// The mods switched off in `mods.json`.
    pub fn off(&self) -> &[Manifest] {
        &self.off
    }

    /// Notes something about a mod, or about the folder (an empty id), that
    /// didn't stop it from loading.
    pub fn warn(&mut self, id: &str, text: impl Into<String>) {
        self.warnings.push((id.to_owned(), text.into()));
    }

    /// What [`Installed::warn`] noted: a mod's id, or nothing, and the text.
    pub fn warnings(&self) -> &[(String, String)] {
        &self.warnings
    }

    /// The mods folder, if this launch has one.
    pub fn dir(&self) -> Option<&Path> {
        self.dir.as_deref()
    }

    pub fn is_empty(&self) -> bool {
        self.mods.is_empty()
    }

    /// Refuses a mod that loaded, and the mods that need it, because of
    /// something read later (a broken block definition). Only during launch:
    /// a world that is open keeps the mods it started with.
    pub fn refuse(&mut self, id: &str, reason: impl Into<String>) {
        let Some(at) = self.mods.iter().position(|m| m.id() == id) else { return };
        let gone = self.mods.remove(at);
        self.refuse_mod(gone, reason.into());
        let rest = std::mem::take(&mut self.mods).into_iter().map(|m| (m.id().to_owned(), m)).collect();
        self.settle(rest);
    }

    fn refuse_mod(&mut self, m: Arc<Mod>, reason: String) {
        self.refused.push(Refused { file: file_name(m.package.path()), manifest: Some(m.manifest().clone()), reason });
        match Arc::try_unwrap(m) {
            Ok(m) => self.put_aside(m.package),
            Err(shared) => self.aside.push(shared),
        }
    }

    fn put_aside(&mut self, package: Package) {
        self.aside.push(Arc::new(Mod { package, server: None, client: None }));
    }

    /// The package of a mod that is off or was refused, by the name of its
    /// folder or zip, if it opened.
    pub fn aside(&self, file: &str) -> Option<&Arc<Mod>> {
        self.aside.iter().find(|m| m.file() == file)
    }

    /// Every package that is off or was refused and opened.
    pub(super) fn all_aside(&self) -> &[Arc<Mod>] {
        &self.aside
    }

    /// Keeps why a mod was stopped, for as long as the player may ask.
    /// Whether this is news: the two halves of a mod often stop alike.
    pub fn note_stopped(&self, stopped: &Stopped) -> bool {
        let mut all = self.stopped.lock().unwrap_or_else(PoisonError::into_inner);
        let new = !all.contains(stopped);
        if new {
            all.push(stopped.clone());
        }
        new
    }

    /// The mods stopped in the open world, or in the last one, in order.
    pub fn stopped(&self) -> Vec<Stopped> {
        self.stopped.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// Another world opens, where they all run again.
    pub fn forget_stopped(&self) {
        self.stopped.lock().unwrap_or_else(PoisonError::into_inner).clear();
    }

    /// Drops the mods whose requirements aren't met or that wait for each
    /// other, until none is left, and puts the rest in load order.
    fn settle(&mut self, mut mods: BTreeMap<String, Arc<Mod>>) {
        loop {
            let unmet = mods.values().find_map(|m| Some((m.id().to_owned(), self.unmet(m, &mods)?)));
            if let Some((id, reason)) = unmet {
                if let Some(m) = mods.remove(&id) {
                    self.refuse_mod(m, reason);
                }
                continue;
            }
            match order(&mods) {
                Ok(order) => {
                    self.mods = order.iter().filter_map(|id| mods.remove(id)).collect();
                    return;
                }
                Err(cycle) => {
                    let mut round = cycle.clone();
                    round.push(cycle[0].clone());
                    for id in &cycle {
                        if let Some(m) = mods.remove(id) {
                            self.refuse_mod(m, format!("these mods wait for each other: {}", round.join(" → ")));
                        }
                    }
                }
            }
        }
    }

    /// Why a requirement of `m` isn't met.
    fn unmet(&self, m: &Mod, mods: &BTreeMap<String, Arc<Mod>>) -> Option<String> {
        m.manifest().requires.iter().find_map(|(id, least)| {
            let needs = format!("it needs \"{id}\" {least} or a later {}.x", least.major);
            match mods.get(id) {
                Some(other) if other.manifest().version.satisfies(*least) => None,
                Some(other) => Some(format!("{needs}, and {} is installed", other.manifest().version)),
                None if self.off.iter().any(|o| o.id == *id) => Some(format!("{needs}, which is turned off")),
                None if self.refused.iter().any(|r| r.manifest.as_ref().is_some_and(|o| o.id == *id)) => {
                    Some(format!("{needs}, which couldn't be loaded"))
                }
                None => Some(format!("{needs}, which isn't installed")),
            }
        })
    }

    /// One line in the log for each mod, and for each warning.
    pub fn log(&self) {
        for m in &self.mods {
            let m = m.manifest();
            let parts: Vec<&str> = [("server code", &m.server), ("client code", &m.client)]
                .into_iter()
                .filter(|(_, code)| code.is_some())
                .map(|(what, _)| what)
                .collect();
            let parts = if parts.is_empty() { "no code".to_owned() } else { parts.join(" and ") };
            log::info!("mod {} {} ({}) loaded, with {parts}", m.id, m.version, m.name);
        }
        for m in &self.off {
            log::info!("mod {} {} is turned off", m.id, m.version);
        }
        for (id, text) in &self.warnings {
            match id.as_str() {
                "" => log::warn!("mods: {text}"),
                id => log::warn!("mod {id}: {text}"),
            }
        }
        for r in &self.refused {
            log::error!("mod {} not loaded: {}", r.file, r.reason);
        }
    }
}

/// The ids in load order: what a mod requires or loads after first, then by
/// id. Or one round of mods that wait for each other.
fn order(mods: &BTreeMap<String, Arc<Mod>>) -> Result<Vec<String>, Vec<String>> {
    let mut waits: BTreeMap<&str, BTreeSet<&str>> = mods
        .iter()
        .map(|(id, m)| {
            let m = m.manifest();
            let before = m.requires.keys().chain(&m.after).map(String::as_str);
            (id.as_str(), before.filter(|b| mods.contains_key(*b)).collect())
        })
        .collect();
    let mut order = Vec::with_capacity(mods.len());
    while let Some(next) = waits.iter().find(|(_, w)| w.is_empty()).map(|(id, _)| *id) {
        waits.remove(next);
        for w in waits.values_mut() {
            w.remove(next);
        }
        order.push(next.to_owned());
    }
    // Each one left waits for another left, so following them comes round.
    let Some(mut at) = waits.keys().next().copied() else { return Ok(order) };
    let mut path: Vec<&str> = Vec::new();
    loop {
        if let Some(start) = path.iter().position(|p| *p == at) {
            return Err(path[start..].iter().map(|p| (*p).to_owned()).collect());
        }
        path.push(at);
        match waits.get(at).and_then(|w| w.iter().next()) {
            Some(next) => at = next,
            None => return Err(path.iter().map(|p| (*p).to_owned()).collect()),
        }
    }
}

/// `mods.json` beside the mods folder: the mods the player turned off, as
/// `{"off": ["some_mod"]}`. It takes effect at the next launch.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Switches {
    file: Option<PathBuf>,
    off: BTreeSet<String>,
    /// Why the file couldn't be read, when that is so.
    trouble: Option<String>,
}

impl Switches {
    /// Reads the file beside `mods_dir`. Without one, or with one that can't
    /// be read, every mod is on.
    pub fn load(mods_dir: &Path) -> Switches {
        // Absolute, so `--mods-dir .` has a folder to be beside.
        let dir = std::path::absolute(mods_dir).unwrap_or_else(|_| mods_dir.to_path_buf());
        let file = dir.with_file_name("mods.json");
        let mut bytes = Vec::new();
        let read = fs::File::open(&file)
            .and_then(|f| f.take(limits::MANIFEST_BYTES as u64).read_to_end(&mut bytes))
            .map_err(|e| (e.kind() != io::ErrorKind::NotFound).then(|| e.to_string()));
        let mut trouble = None;
        let off = match read {
            Err(None) => BTreeSet::new(),
            Err(Some(e)) => {
                trouble = Some(format!("can't read {}, so every mod is on: {e}", file.display()));
                BTreeSet::new()
            }
            Ok(_) => match serde_json::from_slice::<serde_json::Value>(&bytes) {
                Ok(v) => {
                    let ids = v["off"].as_array().into_iter().flatten().filter_map(|id| id.as_str());
                    ids.filter(|id| valid_id(id)).map(str::to_owned).collect()
                }
                Err(e) => {
                    trouble = Some(format!("{} isn't valid JSON, so every mod is on: {e}", file.display()));
                    BTreeSet::new()
                }
            },
        };
        Switches { file: Some(file), off, trouble }
    }

    pub fn is_off(&self, id: &str) -> bool {
        self.off.contains(id)
    }

    /// Turns a mod on or off and writes the file. After an error nothing
    /// has changed, here or on disk. A file that couldn't be read isn't
    /// replaced, since what it says about other mods would be lost.
    pub fn set(&mut self, id: &str, on: bool) -> io::Result<()> {
        if let Some(trouble) = &self.trouble {
            return Err(io::Error::other(format!("{trouble}. Repair or delete that file first")));
        }
        let mut off = self.off.clone();
        if on {
            off.remove(id);
        } else {
            off.insert(id.to_owned());
        }
        if let Some(file) = &self.file {
            let tmp = file.with_extension("json.tmp");
            let text = serde_json::json!({"off": off}).to_string();
            crate::world::storage::create_replacing(&tmp)
                .and_then(|mut f| f.write_all(text.as_bytes()))
                .and_then(|()| fs::rename(&tmp, file))
                .map_err(|e| {
                    let _ = fs::remove_file(&tmp);
                    io::Error::new(e.kind(), format!("can't write {}: {e}", file.display()))
                })?;
        }
        self.off = off;
        Ok(())
    }
}
