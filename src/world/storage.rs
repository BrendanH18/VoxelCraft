//! On-disk persistence for player-modified chunks.
//!
//! Only chunks the player changed are stored; everything else regenerates
//! from the seed. Chunks are run-length encoded into a single file.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use glam::{DVec3, IVec3};
use rustc_hash::FxHashMap;

use super::block::Block;
use super::chunk::{CHUNK_VOLUME, ChunkData};

/// `VXC4` files hold state ids from 16,384 up (`STATE_CAPACITY` 32,768) and
/// `VXC3` files ids from 4096 up, so builds from before each raise refuse
/// them; `VXC2` has the same records. A save takes the oldest header whose
/// capacity holds every id it stores, so older builds can still open worlds
/// that use no states newer than they know.
const MAGIC: &[u8; 4] = b"VXC4";
const V3_MAGIC: &[u8; 4] = b"VXC3";
/// v1.13 Track 1: written only when a chunk holds blocks of mods. A chunk's
/// record is a `u8` 0 and VXC4's runs, or a `u8` 1 and the names and runs of
/// a version 2 region record.
const NAMED_MAGIC: &[u8; 4] = b"VXC5";
/// Every header this build reads.
const KNOWN: [&[u8]; 5] = [MAGIC, V3_MAGIC, V2_MAGIC, LEGACY_MAGIC, NAMED_MAGIC];
const V3_CAPACITY: u16 = 16384;
const V2_MAGIC: &[u8; 4] = b"VXC2";
const V2_CAPACITY: u16 = 4096;
const LEGACY_MAGIC: &[u8; 4] = b"VXC1";

/// The `level.txt` key holding the game version that last saved the world
/// (Cargo's form, `0.11.0`), added in v0.11. Worlds saved before it have no
/// such key; the world list shows their version as unknown.
pub const VERSION_KEY: &str = "version";

/// The level file, and the copy of it each save keeps (Java's `level.dat`
/// and `level.dat_old`, `LevelResource.OLD_LEVEL_DATA_FILE`). A save moves
/// the file it replaces to `level.txt_old` first (`Util.safeReplaceFile`),
/// so a level file that is cut off or lost can be restored from it.
pub const LEVEL_FILE: &str = "level.txt";
pub const LEVEL_OLD: &str = "level.txt_old";
/// The modified chunks of one dimension, before region storage.
pub const CHUNKS_FILE: &str = "chunks.bin";
/// `chunks.bin` once its chunks moved into region files (v1.0 Track 3b).
pub const CHUNKS_OLD: &str = "chunks.bin_old";

/// Saved chunks by chunk position.
pub type SavedChunks = FxHashMap<IVec3, Arc<ChunkData>>;

/// What [`Storage::load_chunks_recovering`] couldn't read from a damaged
/// `chunks.bin`, and where the damaged file was kept.
#[derive(Debug)]
pub struct ChunkDamage {
    /// Chunk records the file's header promised.
    pub saved: usize,
    /// Chunk records read intact; the rest regenerate from the seed.
    pub recovered: usize,
    /// The untouched copy of the damaged file, `chunks.bin.damaged-<secs>`.
    pub kept_as: Option<PathBuf>,
    pub reason: String,
}

pub struct LevelInfo {
    pub seed: u64,
    pub player: Option<(DVec3, f32, f32)>,
    /// Other `key=value` lines (game mode, inventory, ...).
    pub props: std::collections::BTreeMap<String, String>,
}

#[derive(Clone)]
pub struct Storage {
    dir: PathBuf,
    /// Only a pack dimension needs to recheck a path below the world.
    /// The world folder and everything above it may themselves be links.
    custom_root: Option<PathBuf>,
}

/// A save's exclusive claim, from [`Storage::lock`].
#[derive(Debug)]
pub struct SessionLock(fs::File);

impl Drop for SessionLock {
    /// Closing the file isn't enough on Unix. The lock belongs to every copy
    /// of the descriptor, and a process being launched on another thread
    /// holds one until its exec, so the world would stay claimed until then.
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

impl Storage {
    /// An unqualified path, which may be a nested save. Check from the
    /// outermost possible marker since a dimension ID may itself contain
    /// "dimensions", even before the root level file exists. Game code
    /// knows the world and uses `for_world` or `for_dimension` instead.
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        let dir = dir.into();
        let custom_root = dir
            .ancestors()
            .skip(2)
            .filter(|p| p.file_name().is_some_and(|n| n == CUSTOM_DIMENSIONS_DIR))
            .last()
            .and_then(Path::parent)
            .map(Path::to_owned);
        Self { dir, custom_root }
    }

    /// A world selected by the player. Its name and ancestors are
    /// unrelated to any dimension names in the save.
    pub fn for_world(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into(), custom_root: None }
    }

    /// An individual level under a known world. Preserve this boundary
    /// when the writer or a region worker opens files again later.
    pub fn for_dimension(world: &Path, dim: super::terrain::Dimension) -> Self {
        let dir = dimension_dir(world, dim);
        let custom_root = dim.builtin_code().is_none().then(|| world.to_owned());
        Self { dir, custom_root }
    }

    /// A level discovered by Optimize World, even without its pack.
    pub(crate) fn scanned_dimension(world: &Path, dir: PathBuf) -> Self {
        Self { dir, custom_root: Some(world.to_owned()) }
    }

    fn check_custom_save(&self) -> io::Result<()> {
        if let Some(world) = &self.custom_root {
            check_custom_dir(world, &self.dir)?;
        }
        Ok(())
    }

    pub(super) fn refuse_linked(&self) -> io::Result<()> {
        self.check_custom_save()?;
        let region = self.dir.join(super::region::REGION_DIR);
        if is_linked_dimension(&self.dir) {
            return Err(link_error(&self.dir));
        }
        if is_link(&region) {
            return Err(link_error(&region));
        }
        Ok(())
    }

    /// Claims this save for one process (Java's `session.lock`): the returned lock is
    /// exclusive until dropped, or until the process exits, even after a crash.
    pub fn lock(&self) -> io::Result<SessionLock> {
        self.refuse_linked()?;
        fs::create_dir_all(&self.dir)?;
        let path = self.dir.join("session.lock");
        if is_link(&path) {
            fs::remove_file(&path)?;
        }
        let file = fs::OpenOptions::new().create(true).truncate(false).write(true).open(path)?;
        match file.try_lock() {
            Ok(()) => Ok(SessionLock(file)),
            Err(fs::TryLockError::WouldBlock) => {
                Err(io::Error::new(io::ErrorKind::WouldBlock, "this world is open in another VoxelCraft window"))
            }
            Err(fs::TryLockError::Error(e)) => Err(e),
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Whether this folder holds a world: Java's `hasWorldData`, a level
    /// file or the copy a save keeps of it.
    pub fn exists(&self) -> bool {
        self.dir.join(LEVEL_FILE).is_file() || self.dir.join(LEVEL_OLD).is_file()
    }

    /// The root level holds the seed for every dimension. The first chunk
    /// to reach disk need not belong to the Overworld. Don't start over
    /// surviving saves, even from a pack that is no longer installed.
    pub fn has_chunks_without_level(&self) -> bool {
        !self.exists()
            && self.has_orphaned_data().unwrap_or_else(|e| {
                log::error!("couldn't check for saved data in {}: {e}", self.dir.display());
                true
            })
    }

    fn has_orphaned_data(&self) -> io::Result<bool> {
        if check_entry(&self.dir.join(CHUNKS_FILE), fs::Metadata::is_file)? || self.region_files_present()? {
            return Ok(true);
        }
        for name in DIMENSION_DIRS {
            let dir = self.dir.join(name);
            if check_entry(&dir, fs::Metadata::is_dir)?
                && (check_entry(&dir.join(LEVEL_FILE), fs::Metadata::is_file)?
                    || check_entry(&dir.join(LEVEL_OLD), fs::Metadata::is_file)?
                    || check_entry(&dir.join(CHUNKS_FILE), fs::Metadata::is_file)?
                    || Self::new(dir).region_files_present()?)
            {
                return Ok(true);
            }
        }
        let mut found = false;
        let link = inspect_save_folders(&self.dir, |_, dir, entry| {
            found |= entry != super::region::REGION_DIR || Self::new(dir).region_files_present()?;
            Ok(())
        })?;
        Ok(found || link.is_some())
    }

    /// Whether this folder has region files (v1.0 Track 3b).
    pub fn has_regions(&self) -> bool {
        self.region_files_present().unwrap_or(false)
    }

    fn region_files_present(&self) -> io::Result<bool> {
        let dir = self.dir.join(super::region::REGION_DIR);
        if check_entry(&dir, fs::Metadata::is_dir)? {
            for entry in fs::read_dir(dir)? {
                if entry?.file_name().to_string_lossy().ends_with(".vxr") {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// v1.0 Track 3b: once every chunk of `chunks.bin` is in the region
    /// files, it moves to `chunks.bin_old` (a newer build's file to
    /// `chunks.bin.unknown-<secs>`), so later loads read only the regions.
    /// The game never deletes either.
    pub fn retire_chunks_file(&self) -> io::Result<()> {
        self.refuse_linked()?;
        self.keep_unknown_format()?;
        let from = self.dir.join(CHUNKS_FILE);
        if !from.is_file() {
            return Ok(());
        }
        let to = self.unused_name(CHUNKS_OLD);
        fs::rename(from, to)
    }

    /// Whether another process holds this save's session lock. Unlike
    /// [`Storage::lock`] it never creates the lock file.
    pub fn locked_elsewhere(&self) -> bool {
        let path = self.dir.join("session.lock");
        if is_link(&path) {
            return false;
        }
        let Ok(file) = fs::OpenOptions::new().write(true).open(path) else { return false };
        match file.try_lock() {
            Ok(()) => {
                drop(SessionLock(file));
                false
            }
            Err(e) => matches!(e, fs::TryLockError::WouldBlock),
        }
    }

    /// Reads `level.txt`. A missing, empty or cut-off file is an error, so
    /// the caller offers the restore instead of starting a fresh world.
    pub fn load_level(&self) -> io::Result<LevelInfo> {
        self.check_custom_save()?;
        Self::read_level(&self.dir.join(LEVEL_FILE), LEVEL_FILE)
    }

    /// Reads `level.txt_old`, the level file the last save replaced.
    pub fn load_level_old(&self) -> io::Result<LevelInfo> {
        self.check_custom_save()?;
        Self::read_level(&self.dir.join(LEVEL_OLD), LEVEL_OLD)
    }

    /// When the level file (or with `old`, its kept copy) was last written.
    pub fn level_modified(&self, old: bool) -> Option<std::time::SystemTime> {
        fs::metadata(self.dir.join(if old { LEVEL_OLD } else { LEVEL_FILE })).and_then(|m| m.modified()).ok()
    }

    fn read_level(path: &Path, name: &str) -> io::Result<LevelInfo> {
        let text = fs::read_to_string(path).map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => io::Error::new(io::ErrorKind::NotFound, format!("{name} is missing")),
            _ => e,
        })?;
        // Every writer ends each line with a newline, so a file without a
        // final one stopped partway through a write.
        if text.is_empty() {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{name} is empty")));
        }
        if !text.ends_with('\n') {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{name} is cut off")));
        }
        let mut info = LevelInfo { seed: 0, player: None, props: Default::default() };
        for line in text.lines() {
            match line.split_once('=') {
                Some(("seed", v)) => info.seed = v.trim().parse().map_err(|_| io::Error::other("bad seed"))?,
                Some(("player", v)) => {
                    let n: Vec<f64> = v.split(',').filter_map(|s| s.trim().parse().ok()).collect();
                    if n.len() == 5 {
                        info.player = Some((DVec3::new(n[0], n[1], n[2]), n[3] as f32, n[4] as f32));
                    }
                }
                Some((k, v)) => {
                    info.props.insert(k.to_string(), v.to_string());
                }
                None => {}
            }
        }
        Ok(info)
    }

    pub fn save(&self, level: &LevelInfo, chunks: &[(IVec3, Arc<ChunkData>)]) -> io::Result<()> {
        self.refuse_linked()?;
        fs::create_dir_all(&self.dir)?;

        let mut buf = Vec::with_capacity(chunks.len() * 256);
        buf.extend_from_slice(V2_MAGIC);
        buf.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
        let mut max_id = 0;
        let mut mods = false;
        for (pos, data) in chunks {
            for c in pos.to_array() {
                buf.extend_from_slice(&c.to_le_bytes());
            }
            let rle = encode(data);
            let ids = || rle.as_chunks::<4>().0.iter().map(|run| u16::from_le_bytes([run[2], run[3]]));
            max_id = ids().fold(max_id, u16::max);
            mods |= ids().any(crate::mods::content::owns_state);
            buf.extend_from_slice(&(rle.len() as u32).to_le_bytes());
            buf.extend_from_slice(&rle);
        }

        if max_id >= V3_CAPACITY {
            buf[..4].copy_from_slice(MAGIC);
        } else if max_id >= V2_CAPACITY {
            buf[..4].copy_from_slice(V3_MAGIC);
        }
        if mods {
            buf = named_chunks(chunks);
        }

        // Write to temp files then rename so a crash never leaves a torn save.
        let tmp = self.dir.join("chunks.bin.tmp");
        create_replacing(&tmp)?.write_all(&buf)?;
        self.keep_unknown_format()?;
        fs::rename(&tmp, self.dir.join("chunks.bin"))?;
        self.save_level(level)
    }

    /// Moves a `chunks.bin` of a format this build can't read (a newer
    /// build's) to `chunks.bin.unknown-<unix seconds>` instead of letting a
    /// save replace it. Loading such a file fails and play continues on
    /// regenerated terrain, so without this the first save would destroy it.
    fn keep_unknown_format(&self) -> io::Result<()> {
        let path = self.dir.join("chunks.bin");
        let mut header = Vec::with_capacity(4);
        match fs::File::open(&path) {
            Ok(f) => f.take(4).read_to_end(&mut header)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e),
        };
        // Only another build's format is kept here; a damaged file of a
        // known format was copied aside when it was loaded.
        if KNOWN.contains(&header.as_slice()) || !header.starts_with(b"VXC") {
            return Ok(());
        }
        let to = self.unused_name(&format!("chunks.bin.unknown-{}", unix_secs()));
        log::error!("keeping {} in an unknown format as {}", path.display(), to.display());
        fs::rename(path, to)
    }

    /// `base`, or with `-1`, `-2`… appended if that is taken, so an earlier
    /// kept file is never replaced. The world's lock keeps other processes
    /// from racing for the name.
    fn unused_name(&self, base: &str) -> PathBuf {
        let base = base.to_string();
        std::iter::once(base.clone())
            .chain((1..).map(|n| format!("{base}-{n}")))
            .map(|name| self.dir.join(name))
            .find(|p| !taken(p))
            .expect("unbounded names")
    }

    /// Writes only `level.txt`, leaving the stored chunks alone. The game
    /// saves through here, so it records this version as the last to save.
    pub fn save_level(&self, level: &LevelInfo) -> io::Result<()> {
        self.refuse_linked()?;
        fs::create_dir_all(&self.dir)?;
        let mut text = format!("seed={}\n", level.seed);
        if let Some((p, yaw, pitch)) = level.player {
            text += &format!("player={},{},{},{},{}\n", p.x, p.y, p.z, yaw, pitch);
        }
        for (k, v) in level.props.iter().filter(|(k, _)| *k != VERSION_KEY) {
            text += &format!("{k}={v}\n");
        }
        text += &format!("{VERSION_KEY}={}\n", env!("CARGO_PKG_VERSION"));
        self.write_level(&text)
    }

    /// Sets `key=value` lines in `level.txt` without otherwise touching it:
    /// other lines, their order and the saving version stay as they were,
    /// as Java's rename leaves the world's version alone.
    pub fn set_props(&self, changes: &[(&str, &str)]) -> io::Result<()> {
        self.refuse_linked()?;
        let old = fs::read_to_string(self.dir.join("level.txt"))?;
        let mut pending: Vec<(&str, &str)> = changes.to_vec();
        let mut text = String::with_capacity(old.len() + 64);
        for line in old.lines() {
            let key = line.split_once('=').map(|(k, _)| k);
            match pending.iter().position(|(k, _)| Some(*k) == key) {
                Some(i) => {
                    let (k, v) = pending.remove(i);
                    text += &format!("{k}={v}\n");
                }
                None => {
                    text += line;
                    text.push('\n');
                }
            }
        }
        for (k, v) in pending {
            text += &format!("{k}={v}\n");
        }
        self.write_level(&text)
    }

    /// Java's `saveLevelData`: the new text goes to a temporary file, then
    /// `Util.safeReplaceFile` moves the current level file to `level.txt_old`
    /// and the new one into place, moving the old one back if that fails.
    /// A crash at any point leaves a readable level file or its kept copy.
    fn write_level(&self, text: &str) -> io::Result<()> {
        self.refuse_linked()?;
        let tmp = self.dir.join("level.txt.tmp");
        create_replacing(&tmp)?.write_all(text.as_bytes())?;
        let (level, old) = (self.dir.join(LEVEL_FILE), self.dir.join(LEVEL_OLD));
        let moved = level.exists();
        if moved {
            match fs::remove_file(&old) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
            fs::rename(&level, &old)?;
        }
        fs::rename(&tmp, &level).inspect_err(|_| {
            if moved {
                let _ = fs::rename(&old, &level);
            }
        })
    }

    /// Java's `restoreLevelDataFromOld`: the unreadable level file (if any)
    /// moves to `level.txt_corrupted_<stamp>` and `level.txt_old` takes its
    /// place. Returns where the unreadable file went.
    pub fn restore_level_from_old(&self, stamp: &str) -> io::Result<Option<PathBuf>> {
        self.refuse_linked()?;
        self.load_level_old()?;
        let (level, old) = (self.dir.join(LEVEL_FILE), self.dir.join(LEVEL_OLD));
        let kept = if level.exists() {
            let to = self.unused_name(&format!("{LEVEL_FILE}_corrupted_{stamp}"));
            fs::rename(&level, &to)?;
            Some(to)
        } else {
            None
        };
        fs::rename(old, level)?;
        Ok(kept)
    }

    /// Every chunk in `chunks.bin`, or an error if any of it can't be read.
    pub fn load_chunks(&self) -> io::Result<SavedChunks> {
        let Some(buf) = self.read_chunks_file()? else { return Ok(FxHashMap::default()) };
        match parse_chunks(&buf) {
            Ok(map) => Ok(map),
            Err(_) => Err(io::Error::new(io::ErrorKind::InvalidData, "corrupt chunks.bin")),
        }
    }

    /// Loads `chunks.bin` the way the game opens a world: Java's `ChunkMap`
    /// and `IOWorker` log a chunk they can't read ("Failed to read chunk")
    /// and generate it again, and so does this, keeping every intact record. A damaged file is
    /// first copied to `chunks.bin.damaged-<secs>`, untouched, and the
    /// damage is returned for the game to tell the player. A file in
    /// another build's format (`VXC` and an unknown version) is an error;
    /// the next save keeps it as `chunks.bin.unknown-<secs>`.
    pub fn load_chunks_recovering(&self) -> io::Result<(SavedChunks, Option<ChunkDamage>)> {
        let Some(buf) = self.read_chunks_file()? else { return Ok(Default::default()) };
        let partial = match parse_chunks(&buf) {
            Ok(map) => return Ok((map, None)),
            Err(partial) => partial,
        };
        if buf.len() >= 4 && buf.starts_with(b"VXC") && !partial.known_format {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "chunks.bin is from a newer version"));
        }
        let kept_as = self.keep_damaged(CHUNKS_FILE);
        log::error!(
            "{} is damaged ({}): kept {} of {} chunks; the rest regenerate",
            self.dir.join(CHUNKS_FILE).display(),
            partial.reason,
            partial.chunks.len(),
            partial.saved
        );
        let damage = ChunkDamage {
            saved: partial.saved,
            recovered: partial.chunks.len(),
            kept_as,
            reason: partial.reason.to_string(),
        };
        Ok((partial.chunks, Some(damage)))
    }

    /// Copies `file` in this folder to `<file>.damaged-<secs>`, untouched,
    /// before the game replaces it, so the damaged original can still be
    /// looked at or repaired by hand. Logs and returns `None` if it can't.
    pub fn keep_damaged(&self, file: &str) -> Option<PathBuf> {
        if let Err(e) = self.refuse_linked() {
            log::error!("couldn't keep a copy of the damaged {file}: {e}");
            return None;
        }
        let to = self.unused_name(&format!("{file}.damaged-{}", unix_secs()));
        match copy_to_new(&self.dir.join(file), &to) {
            Ok(_) => Some(to),
            Err(e) => {
                log::error!("couldn't keep a copy of the damaged {}: {e}", self.dir.join(file).display());
                None
            }
        }
    }

    fn read_chunks_file(&self) -> io::Result<Option<Vec<u8>>> {
        self.check_custom_save()?;
        let mut buf = Vec::new();
        match fs::File::open(self.dir.join(CHUNKS_FILE)) {
            Ok(mut f) => f.read_to_end(&mut buf)?,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        Ok(Some(buf))
    }
}

/// Opens a new, empty file at `path` for writing, first removing whatever
/// is there. A link at `path` is removed, never followed: a world folder
/// someone shared may hold one pointing outside it.
pub fn create_replacing(path: &Path) -> io::Result<fs::File> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
        _ => {}
    }
    fs::OpenOptions::new().write(true).create_new(true).open(path)
}

/// Copies `from` to `to`, which must not exist yet (not even as a link),
/// with `from`'s permissions, as `fs::copy` would. A link at `from` is
/// refused, so nothing outside the world is copied into it.
pub fn copy_to_new(from: &Path, to: &Path) -> io::Result<u64> {
    if is_link(from) {
        return Err(io::Error::other("it is a link"));
    }
    let mut src = fs::File::open(from)?;
    let mut dst = fs::OpenOptions::new().write(true).create_new(true).open(to)?;
    dst.set_permissions(src.metadata()?.permissions())?;
    io::copy(&mut src, &mut dst)
}

/// Whether `path` is a symbolic link (or a Windows junction).
pub fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|m| link_metadata(&m))
}

fn link_metadata(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Junctions and other directory reparse points can redirect a save.
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    meta.file_type().is_symlink()
}

/// Whether anything is at `path`, a dangling link included.
pub fn taken(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok()
}

/// The built-in dimensions other than the Overworld, whose save is the world folder itself.
pub const DIMENSION_DIRS: [&str; 2] = ["nether", "end"];
/// Java 26.4.1's `DimensionType.getStorageFolder` for pack dimensions.
pub const CUSTOM_DIMENSIONS_DIR: &str = "dimensions";

/// A portable resource location component (Java's `FileUtil`). Check the
/// spelling before constructing a Path, which would hide empty and dot parts.
fn portable_part(part: &str) -> bool {
    if part.is_empty()
        || part.len() > 255
        || part.ends_with('.')
        || !part.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-'))
    {
        return false;
    }
    let stem = part.split('.').next().unwrap_or_default();
    !matches!(stem, "con" | "prn" | "aux" | "nul" | "com")
        && !matches!(stem.as_bytes(), [b'c', b'o', b'm', b'1'..=b'9'] | [b'l', b'p', b't', b'1'..=b'9'])
}

/// Both `pack:isles` and `pack:isles/sky` may exist. A child may never
/// claim the parent's records, temporary files or recovery copies.
fn dimension_part(part: &str) -> bool {
    portable_part(part)
        && !matches!(
            part,
            super::region::REGION_DIR
                | LEVEL_FILE
                | LEVEL_OLD
                | CHUNKS_FILE
                | CHUNKS_OLD
                | "level.txt.tmp"
                | "chunks.bin.tmp"
                | "session.lock"
        )
        && ![
            "region.unsaved-",
            "level.txt_corrupted_",
            "level.txt.damaged-",
            "chunks.bin_old-",
            "chunks.bin.damaged-",
            "chunks.bin.unknown-",
        ]
        .iter()
        .any(|prefix| part.starts_with(prefix))
}

/// Checks a fully qualified custom dimension ID without consulting the
/// filesystem or the installed packs.
pub fn valid_custom_dimension_id(id: &str) -> bool {
    id.split_once(':').is_some_and(|(namespace, path)| portable_part(namespace) && path.split('/').all(dimension_part))
}

/// The lexical save path. Validate the actual folders with
/// [`custom_dimension_dir`] before opening a world.
pub fn custom_dimension_path(world: &Path, id: &str) -> Option<PathBuf> {
    if !valid_custom_dimension_id(id) {
        return None;
    }
    let (namespace, path) = id.split_once(':')?;
    let mut dir = world.join(CUSTOM_DIMENSIONS_DIR).join(namespace);
    dir.extend(path.split('/'));
    Some(dir)
}

/// A pack dimension's folder, including one not created yet. The world
/// folder is trusted (it may itself be a link), nothing below it is.
pub fn custom_dimension_dir(world: &Path, id: &str) -> Option<PathBuf> {
    let dir = custom_dimension_path(world, id)?;
    check_custom_dir(world, &dir).ok()?;
    Some(dir)
}

fn link_error(path: &Path) -> io::Error {
    io::Error::other(format!("{} is a symbolic link, so nothing is saved through it", path.display()))
}

/// Check from the outside in. Looking only at the last directory misses
/// links in the namespace or any prefix, including dangling links.
fn check_custom_dir(world: &Path, dir: &Path) -> io::Result<()> {
    let mut path = world.to_owned();
    let relative = dir.strip_prefix(world).map_err(io::Error::other)?;
    for part in relative {
        path.push(part);
        if !check_entry(&path, fs::Metadata::is_dir)? {
            return Ok(());
        }
    }
    check_entry(&path.join(super::region::REGION_DIR), fs::Metadata::is_dir)?;
    for file in [LEVEL_FILE, LEVEL_OLD, CHUNKS_FILE, "level.txt.tmp", "chunks.bin.tmp"] {
        check_entry(&path.join(file), fs::Metadata::is_file)?;
    }
    Ok(())
}

/// A missing entry can be created. An occupied name must already have the
/// expected type, including for files we may read or replace on a save.
fn check_entry(path: &Path, valid: fn(&fs::Metadata) -> bool) -> io::Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) if link_metadata(&meta) => Err(link_error(path)),
        Ok(meta) if valid(&meta) => Ok(true),
        Ok(_) => Err(io::Error::other(format!("{} has the wrong file type", path.display()))),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

/// The first save folder of the world in `world` that is a symbolic link:
/// a dimension folder or a `region` folder. Saves would write level, chunk
/// and region files through it, outside the world, so a world with one is
/// refused, as a pack with a link is (`resource_pack::drop`).
pub fn linked_folder(world: &Path) -> Option<PathBuf> {
    scan_save_folders(world, |_, _| {}).unwrap_or_else(|e| {
        log::error!("couldn't inspect the dimension folders in {}: {e}", world.display());
        None
    })
}

/// Checks the save folders once, also reporting custom dimensions with
/// region storage to Optimize World. No registry or level file is required.
/// Don't recurse on the call stack or descend into the region files.
pub(crate) fn scan_save_folders(world: &Path, mut found: impl FnMut(&str, &Path)) -> io::Result<Option<PathBuf>> {
    inspect_save_folders(world, |id, dir, entry| {
        if entry == super::region::REGION_DIR {
            found(id, dir);
        }
        Ok(())
    })
}

/// A pack level may have just a level file, just a region folder, or both.
/// Optimize World is only interested in the latter two cases.
fn inspect_save_folders(
    world: &Path,
    mut found: impl FnMut(&str, &Path, &str) -> io::Result<()>,
) -> io::Result<Option<PathBuf>> {
    if let Some(link) = std::iter::once(world.join(super::region::REGION_DIR))
        .chain(DIMENSION_DIRS.iter().flat_map(|d| [world.join(d), world.join(d).join(super::region::REGION_DIR)]))
        .find(|p| is_link(p))
    {
        return Ok(Some(link));
    }
    let base = world.join(CUSTOM_DIMENSIONS_DIR);
    match fs::symlink_metadata(&base) {
        Ok(meta) if link_metadata(&meta) => return Ok(Some(base)),
        Ok(meta) if !meta.is_dir() => return Ok(None),
        Ok(_) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    }
    let mut pending = vec![(base, String::new())];
    while let Some((dir, id)) = pending.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let meta = entry.metadata()?;
            if link_metadata(&meta) {
                return Ok(Some(entry.path()));
            }
            let Ok(part) = entry.file_name().into_string() else { continue };
            if !meta.is_dir() {
                if id.contains(':') && matches!(part.as_str(), LEVEL_FILE | LEVEL_OLD) {
                    found(&id, &dir, &part)?;
                }
                continue;
            }
            let child = if id.is_empty() && portable_part(&part) {
                part
            } else if part == super::region::REGION_DIR && id.contains(':') {
                found(&id, &dir, &part)?;
                continue;
            } else if !id.is_empty() && dimension_part(&part) {
                let separator = if id.contains(':') { '/' } else { ':' };
                format!("{id}{separator}{part}")
            } else {
                continue;
            };
            pending.push((entry.path(), child));
        }
    }
    Ok(None)
}

/// A dimension's folder under the world's.
pub fn dimension_dir(world: &Path, d: super::terrain::Dimension) -> PathBuf {
    use super::terrain::Dimension;
    match d {
        Dimension::Overworld => world.to_path_buf(),
        Dimension::Nether => world.join("nether"),
        Dimension::End => world.join("end"),
        Dimension::Custom(_) => custom_dimension_path(world, d.name()).expect("validated dimension id"),
    }
}

/// An error if writing this dimension's files would go through a link.
/// A linked world merely named like a built-in dimension is still allowed.
pub fn refuse_linked(dir: &Path) -> io::Result<()> {
    Storage::new(dir).refuse_linked()
}

/// Whether `dir` is a world's dimension folder and a symbolic link.
fn is_linked_dimension(dir: &Path) -> bool {
    dir.file_name().is_some_and(|n| DIMENSION_DIRS.iter().any(|d| n == *d))
        && dir.parent().is_some_and(|world| Storage::for_world(world).exists())
        && is_link(dir)
}

/// Seconds since the Unix epoch, for the names of kept files.
pub fn unix_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The chunks read before [`parse_chunks`] met damage, and what it was.
struct Partial {
    chunks: SavedChunks,
    saved: usize,
    /// Whether the header named a format this build reads.
    known_format: bool,
    reason: &'static str,
}

/// v1.13 Track 1: a `chunks.bin` for chunks with blocks of mods.
fn named_chunks(chunks: &[(IVec3, Arc<ChunkData>)]) -> Vec<u8> {
    let mut buf = NAMED_MAGIC.to_vec();
    buf.extend_from_slice(&(chunks.len() as u32).to_le_bytes());
    for (pos, data) in chunks {
        for c in pos.to_array() {
            buf.extend_from_slice(&c.to_le_bytes());
        }
        let named = super::region::encode_named(data);
        let kind = named.is_some() as u8;
        let body = named.unwrap_or_else(|| encode(data));
        buf.extend_from_slice(&(body.len() as u32 + 1).to_le_bytes());
        buf.push(kind);
        buf.extend_from_slice(&body);
    }
    buf
}

/// Every chunk record of a `chunks.bin`. On damage it returns the records
/// read intact: it stops where the file is cut off and skips a record whose
/// runs don't make a chunk, since the record's length still says where the
/// next one starts.
fn parse_chunks(buf: &[u8]) -> Result<SavedChunks, Partial> {
    let mut partial = Partial { chunks: FxHashMap::default(), saved: 0, known_format: false, reason: "" };
    let header = buf.get(0..4).unwrap_or(buf);
    partial.known_format = KNOWN.contains(&header);
    if !partial.known_format {
        partial.reason = "its header is unreadable";
        return Err(partial);
    }
    let legacy = header == LEGACY_MAGIC;
    let u32_at = |at: usize| buf.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()));
    let Some(count) = u32_at(4) else {
        partial.reason = "it ends inside its header";
        return Err(partial);
    };
    partial.saved = count as usize;
    let mut at = 8;
    for _ in 0..count {
        let (Some(x), Some(y), Some(z), Some(len)) = (u32_at(at), u32_at(at + 4), u32_at(at + 8), u32_at(at + 12))
        else {
            partial.reason = "it is cut off";
            return Err(partial);
        };
        at += 16;
        let Some(rle) = buf.get(at..at + len as usize) else {
            partial.reason = "it is cut off";
            return Err(partial);
        };
        at += len as usize;
        let chunk = match (header == NAMED_MAGIC, rle) {
            (false, _) | (true, [0, ..]) => decode(&rle[usize::from(header == NAMED_MAGIC)..], legacy),
            (true, [1, names @ ..]) => super::region::decode_named(names),
            (true, _) => None,
        };
        match chunk {
            Some(chunk) => {
                partial.chunks.insert(IVec3::new(x as i32, y as i32, z as i32), Arc::new(chunk));
            }
            None => partial.reason = "a chunk record is malformed",
        }
    }
    if partial.reason.is_empty() { Ok(partial.chunks) } else { Err(partial) }
}

/// VXC2 runs: (run length u16 LE, block state u16 LE). VXC1 used u8 states.
pub(super) fn encode(data: &ChunkData) -> Vec<u8> {
    let mut out = Vec::new();
    let mut run: Option<(Block, u16)> = None;
    data.for_each_block(|b| match &mut run {
        Some((cur, n)) if *cur == b && *n < u16::MAX => *n += 1,
        _ => {
            if let Some((cur, n)) = run {
                out.extend_from_slice(&n.to_le_bytes());
                out.extend_from_slice(&cur.0.to_le_bytes());
            }
            run = Some((b, 1));
        }
    });
    if let Some((cur, n)) = run {
        out.extend_from_slice(&n.to_le_bytes());
        out.extend_from_slice(&cur.0.to_le_bytes());
    }
    out
}

pub(super) fn decode(rle: &[u8], legacy: bool) -> Option<ChunkData> {
    let stride = if legacy { 3 } else { 4 };
    if !rle.len().is_multiple_of(stride) {
        return None;
    }
    let mut blocks = ChunkData::new_dense(Block::AIR);
    let mut i = 0;
    for run in rle.chunks_exact(stride) {
        let n = u16::from_le_bytes([run[0], run[1]]) as usize;
        let id = if legacy { run[2] as u16 } else { u16::from_le_bytes([run[2], run[3]]) };
        if n == 0 || id as usize >= super::block::STATE_CAPACITY {
            return None;
        }
        // v0.4.0's axis-less bone block becomes the upright axis state.
        let block = if Block(id) == super::gadgets::LEGACY_BONE_BLOCK {
            super::nether_biome_blocks::BONE_BLOCK
        } else {
            // v1.13 Track 1: no save has a mod's block by number.
            crate::mods::content::saved::block_from_number(id)
        };
        blocks.get_mut(i..i + n)?.fill(block);
        i += n;
    }
    (i == CHUNK_VOLUME).then(|| ChunkData::from_dense(blocks))
}

#[cfg(test)]
mod tests {
    #[test]
    fn custom_dimension_names_cannot_escape_or_claim_a_parent_save() {
        let root = Path::new("world");
        assert_eq!(
            custom_dimension_path(root, "my.pack-2:outer_isles/sky.3"),
            Some(root.join("dimensions/my.pack-2/outer_isles/sky.3"))
        );
        for id in ["x:y", "my-pack:nether", "my-pack:end", "pack:com10/lpt10", "dimensions:a/dimensions/b"] {
            assert!(valid_custom_dimension_id(id), "{id}");
        }
        for id in [
            "",
            "no_namespace",
            "ns:",
            ":empty",
            ":",
            "a:b:c",
            "ns:/abs",
            "ns:one//two",
            "ns:one/",
            "ns:.",
            "ns:..",
            "ns:one/../two",
            "ns:./one",
            "ns:one/./two",
            "..:x",
            ".:x",
            "a/b:c",
            r"ns:a\b",
            r"ns:c:\world",
            "ns:c:/world",
            "ns:abc\0x",
            "Upper:case",
            "ns:mIx",
            "ns:é",
            "prn:moon",
            "aux.test:moon",
            "nul:moon",
            "ns:con.bak",
            "ns:a/com1",
            "ns:lpt9.dat/x",
            "ns:com",
            "ns:clock$",
            "ns.:moon",
            "ns:moon.",
            "ns:moon /x",
            "ns:moon./x",
        ] {
            assert!(!valid_custom_dimension_id(id), "{id:?}");
            assert_eq!(custom_dimension_path(root, id), None, "{id:?}");
        }
        assert!(!valid_custom_dimension_id(&format!("ns:{}", "a".repeat(256))));
        for part in [
            "region",
            "region.unsaved-4",
            "level.txt",
            "level.txt_old",
            "level.txt.tmp",
            "level.txt.damaged-1",
            "level.txt_corrupted_2",
            "chunks.bin",
            "chunks.bin.tmp",
            "chunks.bin_old",
            "chunks.bin_old-1",
            "chunks.bin.damaged-7",
            "chunks.bin.unknown-5",
            "session.lock",
        ] {
            for id in [format!("ns:{part}"), format!("ns:sky/{part}"), format!("ns:sky/{part}/other")] {
                assert_eq!(custom_dimension_dir(root, &id), None, "{id}");
            }
        }
    }

    #[test]
    fn nested_custom_dimensions_save_independently_and_refuse_file_collisions() {
        let root = std::env::temp_dir().join(format!("vx-custom-folders-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let ids = ["isles:sky", "isles:sky/small", "other:sky/small"];
        let dirs = ids.map(|id| custom_dimension_dir(&root, id).unwrap());
        assert!(!root.exists(), "validation creates nothing");
        for (i, dir) in dirs.iter().enumerate().rev() {
            let level = LevelInfo { seed: i as u64, player: None, props: Default::default() };
            Storage::new(dir).save_level(&level).unwrap();
        }
        for (i, id) in ids.iter().enumerate() {
            let dir = custom_dimension_dir(&root, id).unwrap();
            assert_eq!(Storage::new(dir).load_level().unwrap().seed, i as u64);
        }
        fs::write(dirs[0].join("occupied"), "keep").unwrap();
        assert!(custom_dimension_dir(&root, "isles:sky/occupied/child").is_none());
        fs::write(dirs[1].join("region"), "keep").unwrap();
        assert!(custom_dimension_dir(&root, ids[1]).is_none());
        assert_eq!(fs::read_to_string(dirs[1].join("region")).unwrap(), "keep");
        fs::create_dir(dirs[2].join(LEVEL_OLD)).unwrap();
        assert!(custom_dimension_dir(&root, ids[2]).is_none());
        assert!(
            Storage::new(&dirs[2]).save_level(&LevelInfo { seed: 8, player: None, props: Default::default() }).is_err()
        );
        assert_eq!(fs::read_to_string(dirs[2].join(LEVEL_FILE)).unwrap().lines().next(), Some("seed=2"));
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(any(unix, windows))]
    #[test]
    fn every_custom_save_directory_is_checked_for_links_again_on_write() {
        let root = std::env::temp_dir().join(format!("vx-custom-links-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let world = root.join("world");
        let target = root.join("outside");
        fs::create_dir_all(&target).unwrap();
        let id = "isles:sky/dimensions/high/moon";
        let dir = custom_dimension_dir(&world, id).unwrap();
        let storage = Storage::new(&dir);
        let level = LevelInfo { seed: 5, player: None, props: Default::default() };
        let mut link = world.clone();
        for part in ["dimensions", "isles", "sky", "dimensions", "high", "moon", "region"] {
            fs::create_dir_all(&link).unwrap();
            link.push(part);
            #[cfg(unix)]
            std::os::unix::fs::symlink(&target, &link).unwrap();
            #[cfg(windows)]
            assert!(
                std::process::Command::new("cmd.exe")
                    .args(["/d", "/c", "mklink", "/J"])
                    .arg(&link)
                    .arg(&target)
                    .status()
                    .unwrap()
                    .success()
            );
            assert!(is_link(&link), "{link:?}");
            assert_eq!(linked_folder(&world).as_ref(), Some(&link));
            assert_eq!(custom_dimension_path(&world, id).as_ref(), Some(&dir), "lexical only");
            assert!(custom_dimension_dir(&world, id).is_none());
            assert!(storage.save_level(&level).is_err());
            assert!(storage.lock().is_err());
            assert!(super::super::region::RegionStore::open(dir.join("region"), true).is_err());
            assert_eq!(fs::read_dir(&target).unwrap().count(), 0, "no write through {link:?}");
            #[cfg(unix)]
            fs::remove_file(&link).unwrap();
            #[cfg(windows)]
            fs::remove_dir(&link).unwrap();
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.join("absent"), &link).unwrap();
            assert_eq!(linked_folder(&world).as_ref(), Some(&link));
            assert!(custom_dimension_dir(&world, id).is_none(), "dangling link");
            fs::remove_file(&link).unwrap();
            let outside = target.join("outside");
            fs::write(&outside, "seed=77\n").unwrap();
            std::os::unix::fs::symlink(&outside, dir.join(LEVEL_FILE)).unwrap();
            assert!(custom_dimension_dir(&world, id).is_none());
            assert!(storage.load_level().is_err());
            assert!(storage.save_level(&level).is_err());
            assert_eq!(fs::read_to_string(outside).unwrap(), "seed=77\n");
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_save_can_only_be_claimed_once_at_a_time() {
        let dir = std::env::temp_dir().join(format!("vx-lock-{}", std::process::id()));
        let storage = Storage::new(&dir);
        let first = storage.lock().expect("first claim");
        let second = Storage::new(&dir).lock();
        assert_eq!(second.unwrap_err().kind(), io::ErrorKind::WouldBlock);
        drop(first);
        assert!(storage.lock().is_ok(), "released when the game closes");
        let _ = fs::remove_dir_all(dir);
    }
    /// A child process has copies of the open files between its fork and
    /// exec. They must not keep a closed world, or one only checked, claimed.
    #[test]
    fn a_copied_descriptor_does_not_keep_a_released_save_claimed() {
        let dir = std::env::temp_dir().join(format!("vx-lock-copy-{}", std::process::id()));
        let storage = Storage::new(&dir);
        let first = storage.lock().unwrap();
        let copy = first.0.try_clone().unwrap();
        assert!(storage.locked_elsewhere());
        drop(first);
        assert!(!storage.locked_elsewhere());
        assert!(storage.lock().is_ok(), "the copy is still open");
        drop(copy);
        let _ = fs::remove_dir_all(dir);
    }
    use super::*;

    #[test]
    fn legacy_runs_preserve_every_byte_id() {
        let mut legacy = Vec::new();
        for id in 0..=255u8 {
            legacy.extend_from_slice(&128u16.to_le_bytes());
            legacy.push(id);
        }
        let chunk = decode(&legacy, true).unwrap();
        let mut i = 0;
        chunk.for_each_block(|b| {
            assert_eq!(b, Block((i / 128) as u16));
            i += 1;
        });
        assert_eq!(i, CHUNK_VOLUME);
        let migrated = decode(&encode(&chunk), false).unwrap();
        for y in 0..32 {
            assert_eq!(migrated.get(31, y, 31), chunk.get(31, y, 31));
        }
    }

    #[test]
    fn v0_4_bone_blocks_load_upright() {
        let mut runs = Vec::new();
        runs.extend_from_slice(&(CHUNK_VOLUME as u16).to_le_bytes());
        runs.extend_from_slice(&super::super::gadgets::LEGACY_BONE_BLOCK.0.to_le_bytes());
        let chunk = decode(&runs, false).unwrap();
        assert_eq!(chunk.get(0, 0, 0), super::super::nether_biome_blocks::BONE_BLOCK);
        assert_eq!(chunk.get(0, 0, 0).info().tex[2], super::super::block::tex::BONE_BLOCK_TOP);
    }

    #[test]
    fn high_ids_roundtrip_and_malformed_runs_are_rejected() {
        let mut c = ChunkData::Uniform(Block(32767));
        c.set(3, 4, 5, Block(256));
        c.set(31, 31, 31, Block(1024));
        let encoded = encode(&c);
        let d = decode(&encoded, false).unwrap();
        assert_eq!(d.get(0, 0, 0), Block(32767));
        assert_eq!(d.get(3, 4, 5), Block(256));
        assert_eq!(d.get(31, 31, 31), Block(1024));
        let mut truncated = encoded.clone();
        truncated.pop();
        assert!(decode(&truncated, false).is_none());
        assert!(decode(&[0, 128, 0, 128], false).is_none(), "state outside registry");
        assert!(decode(&[0, 128, 0, 0, 0, 0, 1, 0], false).is_none(), "zero-length run");
        assert!(decode(&[1, 0, 1], true).is_none(), "underfilled chunk");
        assert!(decode(&[255, 255, 1], true).is_none(), "overfilled chunk");
        assert!(decode(&[0, 128, 1, 7], true).is_none(), "legacy trailing byte");
    }

    #[test]
    fn file_version_migrates_legacy_and_rejects_unknown_versions() {
        let dir = std::env::temp_dir().join(format!("voxelcraft-state-format-{}", std::process::id()));
        let storage = Storage::new(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut buf = Vec::from(&LEGACY_MAGIC[..]);
        buf.extend_from_slice(&1u32.to_le_bytes());
        for c in [-1i32, 4, 2] {
            buf.extend_from_slice(&c.to_le_bytes());
        }
        buf.extend_from_slice(&3u32.to_le_bytes());
        buf.extend_from_slice(&[0, 128, 222]);
        fs::write(dir.join("chunks.bin"), &buf).unwrap();
        let pos = IVec3::new(-1, 4, 2);
        let chunks = storage.load_chunks().unwrap();
        assert_eq!(chunks[&pos].uniform(), Some(Block::NETHERITE_BLOCK));
        let level = LevelInfo { seed: 42, player: None, props: Default::default() };
        let high = Block(super::super::block::STATE_CAPACITY as u16 - 1);
        storage.save(&level, &[(pos, Arc::new(ChunkData::Uniform(high)))]).unwrap();
        let saved = fs::read(dir.join("chunks.bin")).unwrap();
        assert_eq!(&saved[..4], MAGIC, "states from 16,384 up need VXC4");
        assert_eq!(storage.load_chunks().unwrap()[&pos].uniform(), Some(high));
        storage.save(&level, &[(pos, Arc::new(ChunkData::Uniform(Block(V3_CAPACITY - 1))))]).unwrap();
        assert_eq!(&fs::read(dir.join("chunks.bin")).unwrap()[..4], V3_MAGIC, "v0.9 to v0.11 builds keep reading VXC3");
        assert_eq!(storage.load_chunks().unwrap()[&pos].uniform(), Some(Block(V3_CAPACITY - 1)));
        storage.save(&level, &[(pos, Arc::new(ChunkData::Uniform(Block(4095))))]).unwrap();
        assert_eq!(&fs::read(dir.join("chunks.bin")).unwrap()[..4], V2_MAGIC, "older builds keep reading VXC2");
        let mut v2 = saved.clone();
        v2[..4].copy_from_slice(V2_MAGIC);
        let id_at = v2.len() - 2;
        v2[id_at..].copy_from_slice(&4095u16.to_le_bytes());
        fs::write(dir.join("chunks.bin"), &v2).unwrap();
        assert_eq!(storage.load_chunks().unwrap()[&pos].uniform(), Some(Block(4095)), "VXC2 loads unchanged");
        buf[..4].copy_from_slice(b"VXC9");
        fs::write(dir.join("chunks.bin"), &buf).unwrap();
        assert_eq!(storage.load_chunks().err().unwrap().kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read(dir.join("chunks.bin")).unwrap(), buf, "loading leaves an unknown format alone");
        storage.save(&level, &[(pos, Arc::new(ChunkData::Uniform(Block::STONE)))]).unwrap();
        let kept: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.unwrap().file_name().into_string().ok())
            .filter(|n| n.starts_with("chunks.bin.unknown-"))
            .collect();
        assert_eq!(kept.len(), 1, "saving keeps a newer build's chunks instead of replacing them");
        assert_eq!(fs::read(dir.join(&kept[0])).unwrap(), buf);
        assert_eq!(storage.load_chunks().unwrap()[&pos].uniform(), Some(Block::STONE));
        storage.save(&level, &[(pos, Arc::new(ChunkData::Uniform(Block::STONE)))]).unwrap();
        // level.txt, level.txt_old, chunks.bin and the kept file.
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 4, "a known format is replaced without another copy");
        // A second kept file in the same second takes a new name.
        fs::write(dir.join("chunks.bin.unknown-7"), b"A").unwrap();
        fs::write(dir.join("chunks.bin.unknown-7-1"), b"B").unwrap();
        assert_eq!(storage.unused_name("chunks.bin.unknown-7"), dir.join("chunks.bin.unknown-7-2"));
        assert_eq!(storage.unused_name("chunks.bin.unknown-8"), dir.join("chunks.bin.unknown-8"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn saves_record_their_version_and_edits_keep_it() {
        let dir = std::env::temp_dir().join(format!("voxelcraft-level-version-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let storage = Storage::new(&dir);
        let mut props = std::collections::BTreeMap::new();
        props.insert("name".to_string(), "Old".to_string());
        props.insert(VERSION_KEY.to_string(), "0.1.0".to_string());
        storage.save_level(&LevelInfo { seed: 7, player: None, props }).unwrap();
        let level = storage.load_level().unwrap();
        assert_eq!(level.props[VERSION_KEY], env!("CARGO_PKG_VERSION"), "every save records this version");
        assert_eq!(fs::read_to_string(dir.join("level.txt")).unwrap().matches("version=").count(), 1);
        // A newer build's save, then a rename here: the version stays.
        fs::write(dir.join("level.txt"), "seed=7\nname=Old\nunknown line\nversion=9.0.0\nfuture=1\n").unwrap();
        storage.set_props(&[("name", "New Name"), ("added", "x")]).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join("level.txt")).unwrap(),
            "seed=7\nname=New Name\nunknown line\nversion=9.0.0\nfuture=1\nadded=x\n"
        );
        let level = storage.load_level().unwrap();
        assert_eq!((level.seed, level.props["name"].as_str()), (7, "New Name"));
        // Worlds from before the key load as before.
        fs::write(dir.join("level.txt"), "seed=3\nname=Older\n").unwrap();
        assert!(!storage.load_level().unwrap().props.contains_key(VERSION_KEY));
        assert!(!storage.locked_elsewhere(), "no lock file: nobody has it open");
        let lock = storage.lock().unwrap();
        // This process holds it; a second handle sees it taken, as another process would.
        assert!(storage.locked_elsewhere());
        drop(lock);
        assert!(!storage.locked_elsewhere());
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn saving_never_writes_through_a_link_in_the_world_folder() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("vx-links-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let dir = root.join("world");
        fs::create_dir_all(&dir).unwrap();
        let outside = root.join("outside.txt");
        fs::write(&outside, "private").unwrap();
        symlink("../outside.txt", dir.join("level.txt.tmp")).unwrap();
        symlink("../outside.txt", dir.join("chunks.bin.tmp")).unwrap();
        symlink("../created-by-lock", dir.join("session.lock")).unwrap();
        let storage = Storage::new(&dir);
        let mut level = LevelInfo { seed: 5, player: None, props: Default::default() };
        level.props.insert("name".into(), "$(echo pwned)".into());

        storage.save_level(&level).unwrap();
        assert_eq!(fs::read_to_string(&outside).unwrap(), "private");
        assert!(!is_link(&dir.join(LEVEL_FILE)));
        assert_eq!(storage.load_level().unwrap().seed, 5);

        storage.save(&level, &[]).unwrap();
        assert_eq!(fs::read_to_string(&outside).unwrap(), "private");
        assert!(!is_link(&dir.join(CHUNKS_FILE)));

        let lock = storage.lock().unwrap();
        assert!(!root.join("created-by-lock").exists(), "the lock never follows a link");
        assert!(!is_link(&dir.join("session.lock")));
        drop(lock);

        // A dangling link takes a kept file's name, so the copy never goes through it.
        fs::write(dir.join("x"), "damaged").unwrap();
        let secs = unix_secs();
        for s in [secs, secs + 1] {
            symlink("../kept-outside", dir.join(format!("x.damaged-{s}"))).unwrap();
        }
        let kept = storage.keep_damaged("x").unwrap();
        assert!(!is_link(&kept));
        assert_eq!(fs::read_to_string(kept).unwrap(), "damaged");
        assert!(!root.join("kept-outside").exists());
        symlink("../outside.txt", dir.join("y")).unwrap();
        assert!(storage.keep_damaged("y").is_none(), "a linked file is never copied into the world");
        let _ = fs::remove_dir_all(root);
    }

    /// A world whose dimension or region folder is a link is refused, and
    /// nothing is written or removed where the link points.
    #[cfg(unix)]
    #[test]
    fn worlds_with_a_linked_save_folder_are_refused() {
        use std::os::unix::fs::symlink;
        let root = std::env::temp_dir().join(format!("vx-linked-folders-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let level = LevelInfo { seed: 3, player: None, props: Default::default() };
        let listing = |dir: &Path| {
            let mut names: Vec<_> =
                fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
            names.sort();
            names
        };

        // A linked dimension folder.
        let world = root.join("nether-world");
        let outside = root.join("outside-nether");
        fs::create_dir_all(&world).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join(LEVEL_FILE), "seed=99\n").unwrap();
        fs::write(outside.join(CHUNKS_FILE), "private").unwrap();
        Storage::new(&world).save_level(&level).unwrap();
        symlink("../outside-nether", world.join("nether")).unwrap();
        assert_eq!(linked_folder(&world), Some(world.join("nether")));
        let nether = Storage::new(world.join("nether"));
        assert!(nether.save(&level, &[]).is_err());
        assert!(nether.save_level(&level).is_err());
        assert!(nether.set_props(&[("name", "x")]).is_err());
        assert!(nether.keep_damaged(CHUNKS_FILE).is_none());
        assert!(nether.lock().is_err());
        assert!(super::super::region::RegionStore::open(world.join("nether").join("region"), true).is_err());
        assert_eq!(listing(&outside), [CHUNKS_FILE, LEVEL_FILE]);
        assert_eq!(fs::read_to_string(outside.join(LEVEL_FILE)).unwrap(), "seed=99\n");
        assert_eq!(fs::read_to_string(outside.join(CHUNKS_FILE)).unwrap(), "private");

        // A linked region folder, the overworld's or a dimension's.
        let world = root.join("region-world");
        let outside = root.join("outside-region");
        fs::create_dir_all(world.join("end")).unwrap();
        fs::create_dir_all(&outside).unwrap();
        fs::write(outside.join("r.0.0.vxr"), "private").unwrap();
        Storage::new(&world).save_level(&level).unwrap();
        symlink("../../outside-region", world.join("end").join("region")).unwrap();
        assert_eq!(linked_folder(&world), Some(world.join("end").join("region")));
        assert!(Storage::new(world.join("end")).save(&level, &[]).is_err());
        symlink("../outside-region", world.join("region")).unwrap();
        assert_eq!(linked_folder(&world), Some(world.join("region")));
        let storage = Storage::new(&world);
        assert!(storage.save(&level, &[]).is_err());
        assert!(storage.save_level(&level).is_err());
        assert!(super::super::region::RegionStore::open(world.join("region"), true).is_err());
        assert_eq!(listing(&outside), ["r.0.0.vxr"]);
        assert_eq!(fs::read_to_string(outside.join("r.0.0.vxr")).unwrap(), "private");
        assert_eq!(storage.load_level().unwrap().seed, 3, "the world's own files are untouched");

        // A linked world folder that is merely named like a dimension saves.
        fs::create_dir_all(root.join("saves")).unwrap();
        fs::create_dir_all(root.join("real-end")).unwrap();
        symlink("../real-end", root.join("saves").join("end")).unwrap();
        assert_eq!(linked_folder(&root.join("saves").join("end")), None);
        Storage::new(root.join("saves").join("end")).save(&level, &[]).unwrap();
        assert_eq!(Storage::new(root.join("real-end")).load_level().unwrap().seed, 3);

        assert_eq!(linked_folder(&root.join("missing")), None);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn rle_roundtrip() {
        let mut c = ChunkData::Uniform(Block::STONE);
        c.set(3, 4, 5, Block::GLASS);
        c.set(31, 31, 31, Block::AIR);
        let d = decode(&encode(&c), false).unwrap();
        assert_eq!(d.get(3, 4, 5), Block::GLASS);
        assert_eq!(d.get(31, 31, 31), Block::AIR);
        assert_eq!(d.get(0, 0, 0), Block::STONE);
    }
}
