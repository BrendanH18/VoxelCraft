//! The selected packs opened for reading, bottom first: Java's
//! `MultiPackResourceManager` over each pack's `PackResources` (overlays
//! above their pack's root, `OverlayedPackResources`). The built-in
//! `vanilla` pack holds no files here; a lookup that reaches it means the
//! game's own resource wins.

use std::path::PathBuf;

use super::repository::{Repository, Source};
use super::zip::Zip;

enum Files {
    Vanilla,
    Folder(PathBuf),
    Zip(Zip),
}

/// One opened pack.
pub struct Opened {
    pub id: String,
    files: Files,
    /// The overlay folders, top first, then `""` (the root).
    roots: Vec<String>,
}

/// Where a resource was found.
#[derive(Debug, PartialEq)]
pub enum Found {
    /// The built-in pack: the game's own resource.
    Vanilla,
    /// A pack's file.
    Pack { id: String, bytes: Vec<u8> },
}

/// `Identifier`'s rules for a namespace (`[a-z0-9_.-]`) and path
/// (`[a-z0-9_./-]`, no `..` segment here so nothing leaves a pack).
pub fn valid_location(namespace: &str, path: &str) -> bool {
    let ns =
        !namespace.is_empty() && namespace.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-'));
    let p = !path.is_empty()
        && path.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'.' | b'-' | b'/'))
        && !path.split('/').any(|s| s == ".." || s == "." || s.is_empty());
    ns && p
}

impl Opened {
    fn file(&self, name: &str) -> Option<Vec<u8>> {
        for root in &self.roots {
            let full = if root.is_empty() { name.to_string() } else { format!("{root}/{name}") };
            let bytes = match &self.files {
                Files::Vanilla => None,
                Files::Folder(dir) => {
                    let path = dir.join(&full);
                    if path.is_file() { std::fs::read(path).ok() } else { None }
                }
                Files::Zip(zip) => zip.read(&full),
            };
            if bytes.is_some() {
                return bytes;
            }
        }
        None
    }

    fn list(&self, dir: &str, suffix: &str, into: &mut std::collections::BTreeSet<(String, String)>) {
        let mut add = |ns: &str, rest: &str| {
            if let Some(path) = rest.strip_suffix(suffix)
                && valid_location(ns, path)
            {
                into.insert((ns.to_string(), path.to_string()));
            }
        };
        for root in &self.roots {
            let assets = if root.is_empty() { "assets".to_string() } else { format!("{root}/assets") };
            match &self.files {
                Files::Vanilla => {}
                Files::Folder(base) => {
                    for ns in std::fs::read_dir(base.join(&assets)).into_iter().flatten().flatten() {
                        let ns_name = ns.file_name().to_string_lossy().into_owned();
                        let top = ns.path().join(dir);
                        let mut pending = vec![top.clone()];
                        while let Some(folder) = pending.pop() {
                            for e in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                                let path = e.path();
                                if path.is_dir() {
                                    pending.push(path);
                                } else if let Ok(rest) = path.strip_prefix(&top) {
                                    let rest: Vec<_> = rest.iter().map(|p| p.to_string_lossy()).collect();
                                    add(&ns_name, &rest.join("/"));
                                }
                            }
                        }
                    }
                }
                Files::Zip(zip) => {
                    let prefix = format!("{assets}/");
                    for name in zip.names() {
                        if let Some(rest) = name.strip_prefix(&prefix)
                            && let Some((ns, rest)) = rest.split_once('/')
                            && let Some(rest) = rest.strip_prefix(dir).and_then(|r| r.strip_prefix('/'))
                        {
                            add(ns, rest);
                        }
                    }
                }
            }
        }
    }

    /// v1.8 Track 4: the names (without `.json`) of the language files
    /// under `assets/<namespace>/lang/`, in any root.
    fn lang_codes(&self, into: &mut Vec<String>) {
        let mut add = |file: &str| {
            if let Some(code) = file.strip_suffix(".json")
                && super::lang::valid_code(code)
                && !into.iter().any(|c| c == code)
            {
                into.push(code.to_string());
            }
        };
        let mut namespaces = Vec::new();
        self.namespaces(&mut namespaces);
        for root in &self.roots {
            for ns in &namespaces {
                let dir =
                    if root.is_empty() { format!("assets/{ns}/lang") } else { format!("{root}/assets/{ns}/lang") };
                match &self.files {
                    Files::Vanilla => {}
                    Files::Folder(folder) => {
                        for e in std::fs::read_dir(folder.join(&dir)).into_iter().flatten().flatten() {
                            if e.path().is_file() {
                                add(&e.file_name().to_string_lossy());
                            }
                        }
                    }
                    Files::Zip(zip) => {
                        let prefix = format!("{dir}/");
                        for name in zip.names() {
                            if let Some(rest) = name.strip_prefix(&prefix)
                                && !rest.contains('/')
                            {
                                add(rest);
                            }
                        }
                    }
                }
            }
        }
    }

    fn namespaces(&self, into: &mut Vec<String>) {
        let mut add = |ns: &str| {
            if !ns.is_empty() && !into.iter().any(|n| n == ns) && valid_location(ns, "x") {
                into.push(ns.to_string());
            }
        };
        for root in &self.roots {
            let assets = if root.is_empty() { "assets".to_string() } else { format!("{root}/assets") };
            match &self.files {
                Files::Vanilla => {}
                Files::Folder(dir) => {
                    for e in std::fs::read_dir(dir.join(&assets)).into_iter().flatten().flatten() {
                        if e.path().is_dir() {
                            add(&e.file_name().to_string_lossy());
                        }
                    }
                }
                Files::Zip(zip) => {
                    let prefix = format!("{assets}/");
                    for name in zip.names() {
                        if let Some(rest) = name.strip_prefix(&prefix)
                            && let Some((ns, _)) = rest.split_once('/')
                        {
                            add(ns);
                        }
                    }
                }
            }
        }
    }
}

/// The selected packs, bottom first.
pub struct Stack {
    pub packs: Vec<Opened>,
}

impl Stack {
    /// Opens `repo`'s selected packs (a zip that can't be opened is left
    /// out, with a warning).
    pub fn open(repo: &Repository) -> Stack {
        let mut packs = Vec::new();
        for pack in repo.selected_packs() {
            let files = match &pack.source {
                Source::Vanilla => Files::Vanilla,
                Source::Folder(dir) => Files::Folder(dir.clone()),
                Source::Zip(path) => match Zip::open(path) {
                    Ok(zip) => Files::Zip(zip),
                    Err(e) => {
                        log::warn!("Failed to open pack {}: {e}", pack.id);
                        continue;
                    }
                },
            };
            let mut roots: Vec<String> = pack.overlays.iter().rev().cloned().collect();
            roots.push(String::new());
            packs.push(Opened { id: pack.id.clone(), files, roots });
        }
        Stack { packs }
    }

    /// Only the built-in pack: the game as it ships.
    pub fn vanilla() -> Stack {
        Stack {
            packs: vec![Opened {
                id: super::repository::VANILLA.into(),
                files: Files::Vanilla,
                roots: vec![String::new()],
            }],
        }
    }

    /// Whether any pack but the built-in one is selected.
    pub fn has_packs(&self) -> bool {
        self.packs.iter().any(|p| !matches!(p.files, Files::Vanilla))
    }

    /// `ResourceManager.getResource`: the top-most pack holding
    /// `assets/<namespace>/<path>`, or the built-in pack when it comes
    /// first (or nothing has it: `None`).
    pub fn get(&self, namespace: &str, path: &str) -> Option<Found> {
        if !valid_location(namespace, path) {
            return None;
        }
        let name = format!("assets/{namespace}/{path}");
        for pack in self.packs.iter().rev() {
            if matches!(pack.files, Files::Vanilla) {
                return Some(Found::Vanilla);
            }
            if let Some(bytes) = pack.file(&name) {
                return Some(Found::Pack { id: pack.id.clone(), bytes });
            }
        }
        None
    }

    /// The pack's bytes when a pack (not the built-in one) wins.
    pub fn get_bytes(&self, namespace: &str, path: &str) -> Option<Vec<u8>> {
        match self.get(namespace, path)? {
            Found::Pack { bytes, .. } => Some(bytes),
            Found::Vanilla => None,
        }
    }

    /// The top-most pack's copy of a file the game has no copy of (a
    /// pack's own `.ogg`): the built-in pack holds none of those, so a
    /// lookup passes it, as Java's passes a vanilla pack lacking the file.
    pub fn get_pack_file(&self, namespace: &str, path: &str) -> Option<Vec<u8>> {
        if !valid_location(namespace, path) {
            return None;
        }
        let name = format!("assets/{namespace}/{path}");
        self.packs.iter().rev().find_map(|pack| pack.file(&name))
    }

    /// `ResourceManager.getResourceStack`: every pack's copy, bottom first;
    /// the built-in pack appears as [`Found::Vanilla`] in its place.
    pub fn stack(&self, namespace: &str, path: &str) -> Vec<Found> {
        if !valid_location(namespace, path) {
            return Vec::new();
        }
        let name = format!("assets/{namespace}/{path}");
        self.packs
            .iter()
            .filter_map(|pack| match pack.files {
                Files::Vanilla => Some(Found::Vanilla),
                _ => pack.file(&name).map(|bytes| Found::Pack { id: pack.id.clone(), bytes }),
            })
            .collect()
    }

    /// `ResourceManager.listResources` for one folder of every namespace:
    /// the `(namespace, path)` of each `assets/<namespace>/<dir>/<path><suffix>`
    /// the packs hold, sorted, each once. `path` has no `dir` or suffix.
    pub fn list(&self, dir: &str, suffix: &str) -> Vec<(String, String)> {
        let mut out = std::collections::BTreeSet::new();
        for pack in &self.packs {
            pack.list(dir, suffix, &mut out);
        }
        out.into_iter().collect()
    }

    /// v1.8 Track 4: each pack's `pack.mcmeta` as JSON, bottom first
    /// (`ResourceManager.listPacks` with `getMetadataSection`); `None` for
    /// the built-in pack and for a file that isn't JSON.
    pub fn metadata(&self) -> Vec<(&str, Option<serde_json::Value>)> {
        self.packs
            .iter()
            .map(|pack| {
                let json = match &pack.files {
                    Files::Vanilla => None,
                    Files::Folder(dir) => std::fs::read(dir.join("pack.mcmeta")).ok(),
                    Files::Zip(zip) => zip.read("pack.mcmeta"),
                }
                .and_then(|bytes| serde_json::from_slice(&bytes).ok());
                (pack.id.as_str(), json)
            })
            .collect()
    }

    /// v1.8 Track 4: the codes of every language file the packs hold
    /// (`assets/*/lang/<code>.json`), in pack order.
    pub fn lang_codes(&self) -> Vec<String> {
        let mut out = Vec::new();
        for pack in &self.packs {
            pack.lang_codes(&mut out);
        }
        out
    }

    /// `ResourceManager.getNamespaces`, `minecraft` first.
    pub fn namespaces(&self) -> Vec<String> {
        let mut out = vec!["minecraft".to_string()];
        for pack in &self.packs {
            pack.namespaces(&mut out);
        }
        out
    }
}
