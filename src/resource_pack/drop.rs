//! v1.7 Track 4 (DEF-05): files dropped on the window while a pack screen
//! is open (`PackSelectionScreen.onFilesDrop`, for resource and data packs
//! alike). After the player confirms (`pack.dropConfirm`, the files' names
//! joined by ", "), each path is checked as `PackDetector.detectPackResources`
//! checks it: a folder holding a `pack.mcmeta` file, or a file whose name
//! ends in `.zip` (its contents aren't read yet). A symbolic link, or a
//! folder with one inside, stops the whole drop (Java's default
//! `DirectoryValidator` allows none) with `symlink_warning.*.pack`. The packs
//! are copied into the screen's folder as `copyPacks` copies them
//! (`Util.copyBetweenDirs`: every file and folder, never replacing one
//! already there, which fails that entry and shows `pack.copyFailure`),
//! the lists are read again, and the entries that weren't packs are named
//! in `pack.dropRejected.*`.

use std::path::{Path, PathBuf};

/// What one dropped path is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Pack,
    NotPack,
    /// A symbolic link, or a folder with one inside.
    Symlink,
}

/// Whether `dir` or anything under it is a symbolic link
/// (`DirectoryValidator.validateKnownDirectory`).
fn has_symlink(dir: &Path) -> bool {
    let Ok(entries) = std::fs::read_dir(dir) else { return false };
    entries.flatten().any(|e| match std::fs::symlink_metadata(e.path()) {
        Ok(m) if m.file_type().is_symlink() => true,
        Ok(m) if m.is_dir() => has_symlink(&e.path()),
        _ => false,
    })
}

/// `PackDetector.detectPackResources` for a dropped path.
pub fn shape(path: &Path) -> Shape {
    let Ok(meta) = std::fs::symlink_metadata(path) else { return Shape::NotPack };
    if meta.file_type().is_symlink() {
        return Shape::Symlink;
    }
    if meta.is_dir() {
        if has_symlink(path) {
            return Shape::Symlink;
        }
        return if path.join("pack.mcmeta").is_file() { Shape::Pack } else { Shape::NotPack };
    }
    let zip = path.file_name().is_some_and(|n| n.to_string_lossy().ends_with(".zip"));
    if meta.is_file() && zip { Shape::Pack } else { Shape::NotPack }
}

/// `extractPackNames`: the paths' file names joined by ", ".
pub fn names<'a>(paths: impl IntoIterator<Item = &'a PathBuf>) -> String {
    paths
        .into_iter()
        .map(|p| p.file_name().map_or_else(|| p.to_string_lossy(), |n| n.to_string_lossy()).into_owned())
        .collect::<Vec<_>>()
        .join(", ")
}

/// What a confirmed drop did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// A symbolic link stopped it: nothing was copied.
    pub symlinks: bool,
    /// How many packs were copied (wholly or in part).
    pub copied: usize,
    /// Some file or folder couldn't be copied (`SystemToast.onPackCopyFailure`).
    pub failed: bool,
    /// The paths that weren't packs, in the order dropped.
    pub rejected: Vec<PathBuf>,
}

/// Copies `pack` (a folder or file) into `dir`, entry by entry as
/// `Files.walk` visits them, without replacing anything; `false` when an
/// entry failed.
fn copy_pack(pack: &Path, dir: &Path) -> bool {
    let Some(name) = pack.file_name() else { return false };
    copy_entry(pack, &dir.join(name))
}

fn copy_entry(from: &Path, to: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(from) else { return false };
    if meta.is_dir() {
        // `Files.copy` of a folder makes an empty one, failing when it exists.
        let mut ok = match std::fs::create_dir(to) {
            Ok(()) => true,
            Err(e) => {
                log::warn!("Failed to copy datapack file from {} to {}: {e}", from.display(), to.display());
                false
            }
        };
        let mut entries: Vec<PathBuf> =
            std::fs::read_dir(from).into_iter().flatten().flatten().map(|e| e.path()).collect();
        entries.sort();
        for entry in entries {
            if let Some(name) = entry.file_name() {
                ok &= copy_entry(&entry, &to.join(name));
            }
        }
        return ok;
    }
    let copied = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(to)
        .and_then(|mut out| std::io::copy(&mut std::fs::File::open(from)?, &mut out));
    match copied {
        Ok(_) => true,
        Err(e) => {
            log::warn!("Failed to copy datapack file from {} to {}: {e}", from.display(), to.display());
            false
        }
    }
}

/// The confirmed drop of `paths` into the packs folder `dir`.
pub fn add_packs(paths: &[PathBuf], dir: &Path) -> Outcome {
    let shapes: Vec<Shape> = paths.iter().map(|p| shape(p)).collect();
    if shapes.contains(&Shape::Symlink) {
        return Outcome { symlinks: true, ..Outcome::default() };
    }
    let mut out = Outcome::default();
    let _ = std::fs::create_dir_all(dir);
    for (path, shape) in paths.iter().zip(shapes) {
        if shape == Shape::Pack {
            out.copied += 1;
            out.failed |= !copy_pack(path, dir);
        } else {
            log::warn!("Path {} does not seem like pack", path.display());
            out.rejected.push(path.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dropped_packs_are_copied_and_the_rest_named() {
        let root = std::env::temp_dir().join(format!("vc-drop-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (from, to) = (root.join("desktop"), root.join("resourcepacks"));
        std::fs::create_dir_all(from.join("folder_pack/assets/minecraft")).unwrap();
        std::fs::write(from.join("folder_pack/pack.mcmeta"), b"{}").unwrap();
        std::fs::write(from.join("folder_pack/assets/minecraft/x.txt"), b"x").unwrap();
        std::fs::write(from.join("zipped.zip"), b"not even a zip").unwrap();
        std::fs::write(from.join("notes.txt"), b"hello").unwrap();
        std::fs::create_dir_all(from.join("empty")).unwrap();
        let paths: Vec<PathBuf> =
            ["folder_pack", "zipped.zip", "notes.txt", "empty"].iter().map(|n| from.join(n)).collect();
        assert_eq!(names(&paths), "folder_pack, zipped.zip, notes.txt, empty");
        assert_eq!(shape(&paths[0]), Shape::Pack);
        assert_eq!(shape(&paths[1]), Shape::Pack, "a .zip name is enough");
        assert_eq!(shape(&paths[2]), Shape::NotPack);
        let out = add_packs(&paths, &to);
        assert_eq!((out.copied, out.failed, out.symlinks), (2, false, false));
        assert_eq!(out.rejected, vec![paths[2].clone(), paths[3].clone()]);
        assert_eq!(std::fs::read(to.join("folder_pack/assets/minecraft/x.txt")).unwrap(), b"x");
        assert!(to.join("zipped.zip").is_file());
        // Again: everything is there already, so the copy fails.
        let again = add_packs(&paths[..1], &to);
        assert_eq!((again.copied, again.failed), (1, true));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(unix)]
    #[test]
    fn a_symbolic_link_stops_the_drop() {
        let root = std::env::temp_dir().join(format!("vc-drop-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("pack")).unwrap();
        std::fs::write(root.join("pack/pack.mcmeta"), b"{}").unwrap();
        std::os::unix::fs::symlink(root.join("pack/pack.mcmeta"), root.join("pack/link")).unwrap();
        let out = add_packs(&[root.join("pack")], &root.join("to"));
        assert!(out.symlinks && out.copied == 0);
        assert!(!root.join("to/pack").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
