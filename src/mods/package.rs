//! A mod's package: a folder or a zip with `mod.json` at its root. Every
//! path in it is checked when it opens, and nothing outside it is ever read:
//! symbolic links, `..`, absolute paths, special files and packages past
//! [`limits`] are refused with the reason. Files are read when asked for.

use std::collections::BTreeMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use super::limits;
use super::manifest::Manifest;
use crate::resource_pack::zip::Zip;

pub const MANIFEST: &str = "mod.json";
pub const ICON: &str = "icon.png";

#[derive(Debug)]
enum Source {
    Folder,
    Zip(Zip),
}

/// An opened package. The paths of its files use `/` on every system.
#[derive(Debug)]
pub struct Package {
    pub manifest: Manifest,
    path: PathBuf,
    source: Source,
    files: BTreeMap<String, u64>,
}

/// Why a package can't be used, with its manifest if that much was read.
pub type Failure = (Option<Box<Manifest>>, String);

/// Whether `path` stays inside a package on every system: relative, with
/// plain names between the slashes. The error completes "`path` …".
pub fn safe_path(path: &str) -> Result<(), String> {
    if path.is_empty() {
        return Err("is an empty path".into());
    }
    if path.len() > limits::PATH_BYTES {
        return Err(format!("is a path longer than {} bytes", limits::PATH_BYTES));
    }
    // A colon names a drive or a hidden stream on Windows.
    if path.chars().any(|c| c.is_control() || matches!(c, '\\' | ':')) {
        return Err("is a path with characters that aren't allowed".into());
    }
    if path.starts_with('/') {
        return Err("is an absolute path".into());
    }
    let mut depth = 0;
    for part in path.split('/') {
        match part {
            ".." => return Err("leaves the package".into()),
            "" | "." => return Err("isn't a plain path".into()),
            _ => depth += 1,
        }
    }
    if depth > limits::PACKAGE_DEPTH {
        return Err(format!("is more than {} folders deep", limits::PACKAGE_DEPTH));
    }
    Ok(())
}

/// Whether a file is left out: `.git`, `.DS_Store`, macOS's archive extras.
fn hidden(path: &str) -> bool {
    path.split('/').any(|p| p.starts_with('.') || p == "__MACOSX")
}

fn folder_files(root: &Path) -> Result<BTreeMap<String, u64>, String> {
    let mut files = BTreeMap::new();
    let mut folders = vec![(root.to_path_buf(), String::new())];
    // Folders count too, so a tree of empty ones ends as well.
    let mut seen = 0;
    while let Some((folder, prefix)) = folders.pop() {
        let entries = fs::read_dir(&folder).map_err(|e| format!("can't read the folder \"{prefix}\": {e}"))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("can't read the folder \"{prefix}\": {e}"))?;
            let name = entry.file_name();
            let Some(name) = name.to_str() else { return Err(format!("a file in \"{prefix}\" has a broken name")) };
            if hidden(name) {
                continue;
            }
            seen += 1;
            if seen > limits::PACKAGE_FILES {
                return Err(format!("it has more than {} files", limits::PACKAGE_FILES));
            }
            let path = format!("{prefix}{name}");
            safe_path(&path).map_err(|e| format!("\"{}\" {e}", path.escape_debug()))?;
            let meta = fs::symlink_metadata(entry.path()).map_err(|e| format!("can't read \"{path}\": {e}"))?;
            if meta.file_type().is_symlink() {
                return Err(format!("\"{path}\" is a symbolic link"));
            } else if meta.is_dir() {
                folders.push((entry.path(), format!("{path}/")));
            } else if meta.is_file() {
                files.insert(path, meta.len());
            } else {
                return Err(format!("\"{path}\" isn't a plain file"));
            }
        }
    }
    Ok(files)
}

fn zip_files(zip: &Zip) -> Result<BTreeMap<String, u64>, String> {
    let mut files = BTreeMap::new();
    for name in zip.names() {
        safe_path(name).map_err(|e| format!("\"{}\" {e}", name.escape_debug()))?;
        if zip.is_link(name) {
            return Err(format!("\"{name}\" is a symbolic link"));
        }
        if !hidden(name) {
            files.insert(name.to_owned(), zip.size(name).unwrap_or(0) as u64);
        }
    }
    if files.len() > limits::PACKAGE_FILES {
        return Err(format!("it has more than {} files", limits::PACKAGE_FILES));
    }
    Ok(files)
}

impl Package {
    /// Opens the package at `path`, reading its list of files and its
    /// manifest.
    pub fn open(path: &Path) -> Result<Package, Failure> {
        let plain = |reason: String| (None, reason);
        let meta = fs::symlink_metadata(path).map_err(|e| plain(format!("it can't be read: {e}")))?;
        if meta.file_type().is_symlink() {
            return Err(plain("it is a symbolic link".into()));
        }
        let (source, files) = if meta.is_dir() {
            (Source::Folder, folder_files(path).map_err(plain)?)
        } else if meta.is_file() {
            let zip = Zip::open(path).map_err(|e| plain(format!("the zip can't be read: {e}")))?;
            let files = zip_files(&zip).map_err(plain)?;
            (Source::Zip(zip), files)
        } else {
            return Err(plain("it isn't a folder or a file".into()));
        };
        let total = files.values().try_fold(0u64, |sum, size| sum.checked_add(*size));
        if total.is_none_or(|t| t > limits::PACKAGE_BYTES) {
            return Err(plain(format!("its files are larger than {} MiB together", limits::PACKAGE_BYTES >> 20)));
        }
        if !files.contains_key(MANIFEST) {
            let nested = files.keys().find_map(|f| f.strip_suffix("/mod.json").filter(|dir| !dir.contains('/')));
            return Err(plain(match nested {
                Some(dir) => format!("its mod.json is inside \"{dir}\" and must be at the top"),
                None => "it has no mod.json".into(),
            }));
        }
        let bytes = read(path, &source, &files, MANIFEST, limits::MANIFEST_BYTES).map_err(plain)?;
        let manifest = Manifest::parse(&bytes).map_err(plain)?;
        let missing = |code: &Option<String>| code.clone().filter(|c| !files.contains_key(c));
        if let Some(code) = missing(&manifest.server).or_else(|| missing(&manifest.client)) {
            let reason = format!("mod.json names \"{code}\", which isn't in it");
            return Err((Some(Box::new(manifest)), reason));
        }
        Ok(Package { manifest, path: path.to_path_buf(), source, files })
    }

    pub fn id(&self) -> &str {
        &self.manifest.id
    }

    /// Where the package is, for a pack reader that opens it itself
    /// (`data/` and `assets/`).
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether [`Package::path`] is a zip rather than a folder.
    pub fn is_zip(&self) -> bool {
        matches!(self.source, Source::Zip(_))
    }

    /// Every file whose path starts with `prefix` (such as
    /// `content/blocks/`), in order of name, with its size.
    pub fn files<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = (&'a str, u64)> {
        self.files
            .range::<str, _>((std::ops::Bound::Included(prefix), std::ops::Bound::Unbounded))
            .take_while(move |(path, _)| path.starts_with(prefix))
            .map(|(path, size)| (path.as_str(), *size))
    }

    pub fn contains(&self, path: &str) -> bool {
        self.files.contains_key(path)
    }

    /// The bytes of one file, `most` of them at the most.
    pub fn read(&self, path: &str, most: usize) -> Result<Vec<u8>, String> {
        read(&self.path, &self.source, &self.files, path, most)
    }

    /// A JSON file of at most `most` bytes.
    pub fn json(&self, path: &str, most: usize) -> Result<serde_json::Value, String> {
        let bytes = self.read(path, most)?;
        let bytes = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes);
        serde_json::from_slice(bytes).map_err(|e| format!("\"{path}\" isn't valid JSON: {e}"))
    }
}

fn read(
    root: &Path,
    source: &Source,
    files: &BTreeMap<String, u64>,
    path: &str,
    most: usize,
) -> Result<Vec<u8>, String> {
    // Only what was listed, and so checked, when the package opened.
    let size = *files.get(path).ok_or_else(|| format!("it has no \"{path}\""))?;
    let large = || format!("\"{path}\" is larger than {} KiB", most >> 10);
    if size > most as u64 {
        return Err(large());
    }
    match source {
        Source::Zip(zip) => zip.read_data(path, most).ok_or_else(|| format!("\"{path}\" is damaged in the zip")),
        Source::Folder => {
            // The folder may have changed since.
            let mut at = root.to_path_buf();
            for part in path.split('/') {
                at.push(part);
                let meta = fs::symlink_metadata(&at).map_err(|e| format!("can't read \"{path}\": {e}"))?;
                if meta.file_type().is_symlink() || !(meta.is_dir() || meta.is_file()) {
                    return Err(format!("\"{path}\" isn't a plain file"));
                }
            }
            let mut bytes = Vec::new();
            fs::File::open(&at)
                .and_then(|f| f.take(most as u64 + 1).read_to_end(&mut bytes))
                .map_err(|e| format!("can't read \"{path}\": {e}"))?;
            if bytes.len() > most { Err(large()) } else { Ok(bytes) }
        }
    }
}
