//! A mod's `data/` and `assets/` folders as packs. They are the lowest of the
//! data and resource packs, right above the game's own, in the mods' load
//! order: [`data`] is what [`datapack`](crate::datapack) reads and
//! [`Assets`] what [`resource_pack`](crate::resource_pack) does. Neither
//! needs a `pack.mcmeta`.
//!
//! The lists of mods are handed over by the game
//! ([`Repository::set_mods`](crate::datapack::Repository::set_mods) and
//! [`Repository::mods`](crate::resource_pack::Repository::mods)), so a world
//! opened without them is one where no mod's files count.
//!
//! A package is the work of a stranger: every file is read through
//! [`Package`] within [`limits`], and one that is over them is refused by
//! name rather than read in part.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use super::limits;
use super::package::Package;
use super::{Installed, Mod};

/// The id of a mod's pack: `mod/<id>`.
pub fn pack_id(m: &Mod) -> String {
    format!("mod/{}", m.id())
}

/// Two mods are the same when they are one loaded package.
impl PartialEq for Mod {
    fn eq(&self, other: &Mod) -> bool {
        std::ptr::eq(self, other)
    }
}

impl Eq for Mod {}

/// The installed mods' names by id, for tooltips. They are the same for the
/// whole run, as the blocks and items are.
static TITLES: OnceLock<BTreeMap<String, String>> = OnceLock::new();

/// The name of the mod whose namespace `id` is.
pub fn title_of(id: &str) -> Option<&'static str> {
    TITLES.get()?.get(id).map(String::as_str)
}

impl Installed {
    /// Notes the names [`title_of`] gives, once the launch has settled which
    /// mods are in.
    pub(super) fn note_titles(&self) {
        let _ = TITLES.set(self.mods().iter().map(|m| (m.id().to_owned(), m.manifest().name.clone())).collect());
    }

    /// Whether any mod has a file under `folder` (`data/`, `assets/`).
    pub fn has_files(&self, folder: &str) -> bool {
        self.mods().iter().any(|m| m.package.files(folder).next().is_some())
    }
}

/// A mod's package as it is on disk now. Its files are listed again, so
/// `/reload` and applying the resource packs see what its author changed; if
/// it can't be opened any more, the files it had at launch count.
#[derive(Debug)]
enum Opened {
    Now(Box<Package>),
    Launch(Arc<Mod>),
}

impl Opened {
    fn new(m: &Arc<Mod>) -> Opened {
        match Package::open(m.package.path()) {
            Ok(p) if p.id() == m.id() => Opened::Now(Box::new(p)),
            _ => Opened::Launch(m.clone()),
        }
    }

    fn package(&self) -> &Package {
        match self {
            Opened::Now(p) => p,
            Opened::Launch(m) => &m.package,
        }
    }
}

/// Inspect names in the current package without inflating the data files.
pub(crate) fn has_data_path(m: &Arc<Mod>, mut matches: impl FnMut(&str) -> bool) -> bool {
    Opened::new(m).package().files("data/").any(|(path, _)| matches(path))
}

/// The name of the mod a data pack problem names something of, so the player
/// isn't sent looking through the world's own packs.
pub fn blame<'a>(mods: &'a [Arc<Mod>], problem: &str) -> Option<&'a str> {
    let names = |m: &&Arc<Mod>| {
        let id = m.id();
        problem.split(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | '#' | '(')).any(|word| {
            word.strip_prefix("mod/").unwrap_or(word).strip_prefix(id).is_some_and(|rest| rest.starts_with(':'))
        })
    };
    mods.iter().find(names).map(|m| m.manifest().name.as_str())
}

/// How large a file of a pack may be, by what it is.
fn most(path: &str) -> usize {
    match path.rsplit_once('.') {
        Some((_, "json" | "mcmeta" | "mcfunction" | "txt")) => limits::PACK_TEXT_BYTES,
        _ => limits::PACK_FILE_BYTES,
    }
}

/// The files of a mod's `data/` folder by their path in the package, and why
/// each of the others can't be read.
pub fn data(m: &Arc<Mod>) -> (BTreeMap<String, Vec<u8>>, Vec<String>) {
    let opened = Opened::new(m);
    let package = opened.package();
    let (mut files, mut problems) = (BTreeMap::new(), Vec::new());
    if package.files("data/").map(|(_, size)| size).sum::<u64>() > limits::DATA_BYTES {
        problems.push(format!("its data/ is larger than {} MiB together", limits::DATA_BYTES >> 20));
        return (files, problems);
    }
    for (path, _) in package.files("data/") {
        match package.read(path, most(path)) {
            Ok(bytes) => drop(files.insert(path.to_owned(), bytes)),
            Err(e) => problems.push(e),
        }
    }
    (files, problems)
}

/// What all mods' assets may still take while the packs are applied once.
#[derive(Debug)]
pub struct Budget {
    text: AtomicU64,
    pixels: AtomicU64,
    frames: AtomicU64,
}

impl Default for Budget {
    fn default() -> Self {
        Budget {
            text: AtomicU64::new(limits::ASSET_TEXT_BYTES),
            pixels: AtomicU64::new(limits::ASSET_PIXELS),
            frames: AtomicU64::new(limits::ASSET_FRAME_BYTES),
        }
    }
}

impl Budget {
    /// Makes it whole again.
    pub fn refill(&self) {
        let full = Budget::default();
        for (left, full) in [(&self.text, full.text), (&self.pixels, full.pixels), (&self.frames, full.frames)] {
            left.store(full.into_inner(), Ordering::Relaxed);
        }
    }
}

/// Takes `n` from what is left, if that much is.
fn take(left: &AtomicU64, n: u64) -> bool {
    left.try_update(Ordering::Relaxed, Ordering::Relaxed, |l| l.checked_sub(n)).is_ok()
}

/// A mod's `assets/` folder, opened to be read as a resource pack.
#[derive(Debug)]
pub struct Assets {
    id: String,
    opened: Opened,
    budget: Arc<Budget>,
    /// What was said already, so a file many models name is named once.
    told: Mutex<BTreeSet<String>>,
}

impl Assets {
    /// `None` for a mod without assets.
    pub fn open(m: &Arc<Mod>, budget: &Arc<Budget>) -> Option<Assets> {
        let opened = Opened::new(m);
        opened.package().files("assets/").next()?;
        Some(Assets { id: m.id().to_owned(), opened, budget: budget.clone(), told: Mutex::default() })
    }

    /// Every path in the folder, `assets/` included, in order.
    pub fn paths<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = &'a str> {
        self.opened.package().files(prefix).map(|(path, _)| path)
    }

    /// Whether [`Assets::read`] would find the file, without reading it.
    pub fn has(&self, path: &str) -> bool {
        let mut at = self.opened.package().files(path);
        at.next().is_some_and(|(p, size)| p == path && size <= most(path) as u64)
    }

    /// The file's bytes. One that is too large or damaged is refused, with a
    /// warning that names it.
    pub fn read(&self, path: &str) -> Option<Vec<u8>> {
        if !self.opened.package().contains(path) {
            return None;
        }
        let read = self.opened.package().read(path, most(path)).and_then(|bytes| {
            self.charge(path, &bytes).map_err(|e| format!("\"{path}\" {e}"))?;
            Ok(bytes)
        });
        read.map_err(|e| self.warn(e)).ok()
    }

    fn charge(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
        if most(path) == limits::PACK_TEXT_BYTES && !take(&self.budget.text, bytes.len() as u64) {
            let most = limits::ASSET_TEXT_BYTES >> 20;
            return Err(format!("is left out: all mods' JSON files together are larger than {most} MiB"));
        }
        // A picture's size is in its first bytes; what isn't one is refused
        // where it is decoded.
        if let Some([w, h]) = png_size(bytes) {
            let pixels = w * h;
            if pixels > limits::PICTURE_PIXELS {
                return Err(format!("is {w} by {h} pixels, more than {} together", limits::PICTURE_PIXELS));
            }
            if !take(&self.budget.pixels, pixels) {
                return Err("is left out: all mods' pictures together have too many pixels".into());
            }
        }
        Ok(())
    }

    /// Whether the picture `png` may be animated as `metadata` (its
    /// `.mcmeta`) says: a small file can ask for a great many frames.
    pub fn animates(&self, path: &str, png: &[u8], metadata: &[u8]) -> bool {
        // Metadata that can't be read is reported where it is used.
        let Ok(Some(meta)) = crate::resource_pack::animation::parse(metadata) else { return true };
        let Some([w, h]) = png_size(png) else { return true };
        let (fw, fh) = meta.frame_size(w as u32, h as u32);
        let (fw, fh) = (u64::from(fw.max(1)), u64::from(fh.max(1)));
        let frames = meta.frames.as_ref().map_or((w / fw) * (h / fh), |f| f.len() as u64);
        let side = crate::resource_pack::textures::layer_size(fw as usize, fh as usize) as u64;
        let fits = take(&self.budget.frames, frames.saturating_mul(side * side * 4));
        if !fits {
            self.warn(format!("\"{path}\" is left out: its animation has {frames} frames, more than fit"));
        }
        fits
    }

    fn warn(&self, text: String) {
        let mut told = self.told.lock().unwrap_or_else(PoisonError::into_inner);
        // Enough to find a mistake by; a mod can have thousands.
        if told.len() <= limits::PACK_WARNINGS && !told.contains(&text) {
            match told.len() {
                limits::PACK_WARNINGS => log::warn!("mod {}: more of its assets have problems", self.id),
                _ => log::warn!("mod {}: {text}", self.id),
            }
            told.insert(text);
        }
    }
}

/// The width and height a PNG's header gives.
fn png_size(bytes: &[u8]) -> Option<[u64; 2]> {
    let header = bytes.get(..24)?;
    if !header.starts_with(b"\x89PNG\r\n\x1a\n") || &header[12..16] != b"IHDR" {
        return None;
    }
    let side = |at: usize| u64::from(u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]));
    Some([side(16), side(20)])
}
