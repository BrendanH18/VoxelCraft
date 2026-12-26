//! The generated source of a world's structure templates. Only a game
//! master can request a disk save. Never follow links inside a shared
//! world, and leave an existing structure intact if writing fails.

use std::fs;
use std::io::{self, Read, Write};
use std::path::PathBuf;

use crate::datapack::PackManager;
use crate::nbt::binary::STRUCTURE_BYTES;
use crate::world::structure_block::template_id;

// Windows directory junctions can redirect access without reporting a
// symbolic link. Keep reparse points out of the generated tree as well.
fn ordinary(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return false;
        }
    }
    !meta.is_symlink()
}

fn directory_ok(path: &std::path::Path) -> io::Result<bool> {
    let meta = fs::symlink_metadata(path)?;
    Ok(meta.is_dir() && ordinary(&meta))
}

fn path(manager: &PackManager, id: &str, create: bool) -> io::Result<PathBuf> {
    let invalid = || io::Error::other("Invalid structure path");
    let id = template_id(id).ok_or_else(invalid)?;
    let (ns, path) = id.split_once(':').ok_or_else(invalid)?;
    let mut directory = manager.dir().ok_or_else(invalid)?;
    if !directory.pop() || !directory_ok(&directory)? {
        return Err(invalid());
    }
    let mut parts = path.split('/');
    let file = parts.next_back().ok_or_else(invalid)?;
    for part in ["generated", ns, "structure"].into_iter().chain(parts) {
        directory.push(part);
        if create
            && let Err(e) = fs::create_dir(&directory)
            && e.kind() != io::ErrorKind::AlreadyExists
        {
            return Err(e);
        }
        if !directory_ok(&directory)? {
            return Err(invalid());
        }
    }
    let file = directory.join(format!("{file}.nbt"));
    match fs::symlink_metadata(&file) {
        Ok(meta) if meta.is_file() && ordinary(&meta) => Ok(file),
        Err(e) if create && e.kind() == io::ErrorKind::NotFound => Ok(file),
        _ => Err(invalid()),
    }
}

/// The world's generated source for SUGGEST_TEMPLATES. Only record
/// names. Reading template contents here would make typing in chat
/// decompress an entire world's saved builds. Cap directory work as
/// well as output, including inaccessible and irrelevant entries.
pub(super) fn list(manager: &PackManager) -> Vec<String> {
    let Some(world) = manager.dir().and_then(|p| p.parent().map(PathBuf::from)) else { return Vec::new() };
    let generated = world.join("generated");
    if !directory_ok(&world).unwrap_or(false) || !directory_ok(&generated).unwrap_or(false) {
        return Vec::new();
    }
    let mut pending = vec![(generated, String::new())];
    let mut budget = 8192usize;
    let mut ids = Vec::new();
    while let Some((dir, prefix)) = pending.pop() {
        if budget == 0 {
            break;
        }
        let Ok(entries) = fs::read_dir(dir) else { continue };
        for entry in entries.take(budget) {
            budget -= 1;
            let Ok(entry) = entry else { continue };
            let Ok(name) = entry.file_name().into_string() else { continue };
            let Ok(meta) = fs::symlink_metadata(entry.path()) else { continue };
            if !ordinary(&meta) {
                continue;
            }
            if prefix.is_empty() {
                let subdir = entry.path().join("structure");
                if meta.is_dir()
                    && !name.is_empty()
                    && template_id(&format!("{name}:a")).is_some()
                    && directory_ok(&subdir).unwrap_or(false)
                {
                    pending.push((subdir, format!("{name}:")));
                }
            } else if meta.is_dir() {
                let next = format!("{prefix}{name}/");
                if template_id(&format!("{next}a")).is_some() {
                    pending.push((entry.path(), next));
                }
            } else if meta.is_file()
                && let Some(stem) = name.strip_suffix(".nbt")
                && let Some(id) = template_id(&format!("{prefix}{stem}"))
            {
                ids.push(id);
            }
        }
    }
    ids.sort_unstable();
    ids
}

pub(super) fn read(manager: &PackManager, id: &str) -> Option<Vec<u8>> {
    let path = path(manager, id, false).ok()?;
    let file = fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > STRUCTURE_BYTES as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(STRUCTURE_BYTES as u64 + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() <= STRUCTURE_BYTES).then_some(bytes)
}

pub(super) fn write(manager: &PackManager, id: &str, bytes: &[u8]) -> io::Result<()> {
    if bytes.len() > STRUCTURE_BYTES {
        return Err(io::Error::other("Structure file too large"));
    }
    let file = path(manager, id, true)?;
    // A previous process may have died mid-write, including one with
    // the same PID. Never overwrite, follow or unlink a leftover file.
    let pid = std::process::id();
    let mut attempt = 0;
    let (temp, mut output) = loop {
        let temp = file.with_file_name(format!(".structure-{pid}-{attempt}.tmp"));
        match fs::File::create_new(&temp) {
            Ok(output) => break (temp, output),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && attempt < 63 => attempt += 1,
            Err(e) => return Err(e),
        }
    };
    let written = output.write_all(bytes).and_then(|()| output.sync_all());
    drop(output);
    let result = written.and_then(|()| fs::rename(&temp, file));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
