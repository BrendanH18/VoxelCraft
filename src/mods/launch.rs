//! Puts what the mods define into the game's tables, once, at launch: the
//! step between the [`loader`](super::loader) and the block, item and mob
//! registries, which take a run's content only once.
//!
//! A mod whose blocks or items are wrong is refused, and so are the mods
//! that need it. All of that is settled first, so nothing of a refused mod
//! is ever registered. A custom mob that is wrong is left out alone, with a
//! warning, since nothing else depends on it.

use std::collections::BTreeMap;

use serde_json::json;

use super::content::define::valid_name;
use super::content::{self, ContentPack, RegisterError, Report};
use super::mobs::{self, Definition};
use super::{Installed, Mod, limits};

/// What one mod defines, read from its package.
#[derive(Default)]
struct Read {
    pack: ContentPack,
    mobs: Vec<Mob>,
    warnings: Vec<String>,
}

struct Mob {
    name: String,
    json: String,
    /// The id of the item that is its egg.
    egg: Option<String>,
}

/// Registers the content of every installed mod. Called with no mods too,
/// before anything reads the block and item tables. What is refused leaves
/// `installed`, and what is ignored is noted there.
///
/// An error is a mistake in the game, not in a mod: it came too late or ran
/// twice. No mod with blocks or items stays installed then.
pub fn register(installed: &mut Installed) -> Result<(), RegisterError> {
    let (mut all, mut broken) = (BTreeMap::new(), Vec::new());
    let mut mobs_left = mobs::MAX_MOBS;
    for m in installed.mods() {
        match read(m, &mut mobs_left) {
            Ok(read) => drop(all.insert(m.id().to_owned(), read)),
            Err(reason) => broken.push((m.id().to_owned(), reason)),
        }
    }
    for (id, reason) in broken {
        installed.refuse(&id, reason);
    }
    let report = loop {
        let report = content::examine(&packs(installed, &all));
        let refused = refusals(&report);
        if refused.is_empty() {
            break report;
        }
        for (id, reason) in refused {
            installed.refuse(&id, reason);
        }
    };
    let packs = packs(installed, &all);
    if let Err(e) = content::register(&packs) {
        for pack in &packs {
            installed.refuse(&pack.id, e.to_string());
        }
        return Err(e);
    }
    for m in &report.mods {
        for w in &m.warnings {
            installed.warn(&m.id, w.to_string());
        }
    }
    installed.note_titles();
    all.retain(|id, _| installed.mods().iter().any(|m| m.id() == id));
    for (id, read) in all {
        for w in read.warnings {
            installed.warn(&id, w);
        }
        for mob in read.mobs {
            let done = mobs::register(&id, &mob.name, &mob.json).map_err(|e| e.reason).and_then(|def| {
                let Some(egg) = &mob.egg else { return Ok(()) };
                let connected = content::find_item(egg).is_some_and(|item| mobs::eggs::connect(&def.id, item));
                connected.then_some(()).ok_or_else(|| format!("{egg} can't be its egg"))
            });
            if let Err(reason) = done {
                installed.warn(&id, format!("content/mobs/{}.json: {reason}", mob.name));
            }
        }
    }
    Ok(())
}

/// The mods that are still installed and have blocks or items.
fn packs(installed: &Installed, all: &BTreeMap<String, Read>) -> Vec<ContentPack> {
    let packs = installed.mods().iter().filter_map(|m| Some(&all.get(m.id())?.pack));
    packs.filter(|p| !p.blocks.is_empty() || !p.items.is_empty()).cloned().collect()
}

/// The mods a report refuses, each with everything that is wrong with it.
fn refusals(report: &Report) -> Vec<(String, String)> {
    let refused = report.mods.iter().filter(|m| m.refused());
    refused.map(|m| (m.id.clone(), m.problems.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))).collect()
}

/// The `.json` files of one of a mod's content folders: names without the
/// ending, and their text.
fn files(m: &Mod, folder: &str, warnings: &mut Vec<String>) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    for (path, _) in m.package.files(folder) {
        let Some(name) = path[folder.len()..].strip_suffix(".json") else {
            warnings.push(format!("{path} isn't a .json file, so it is ignored"));
            continue;
        };
        let text = m.package.read(path, limits::CONTENT_BYTES)?;
        let text = String::from_utf8(text).map_err(|_| format!("\"{path}\" isn't UTF-8 text"))?;
        out.push((name.to_owned(), text.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(text)));
    }
    Ok(out)
}

/// Reads a mod's content. `mobs_left` is how many more custom mobs fit.
fn read(m: &Mod, mobs_left: &mut usize) -> Result<Read, String> {
    let mut read = Read::default();
    let warnings = &mut read.warnings;
    let mut pack = ContentPack {
        id: m.id().to_owned(),
        version: m.manifest().version.to_string(),
        blocks: files(m, "content/blocks/", warnings)?,
        items: files(m, "content/items/", warnings)?,
    };
    for (name, json) in files(m, "content/mobs/", warnings)? {
        let def = match Definition::parse(m.id(), &name, &json) {
            Ok(_) if *mobs_left == 0 => Err(format!("there are already {} custom mobs", mobs::MAX_MOBS)),
            Ok(def) => Ok(def),
            Err(e) => Err(e.reason),
        };
        match def {
            Ok(def) => {
                *mobs_left -= 1;
                let egg = egg(&def, &name, &mut pack, warnings);
                read.mobs.push(Mob { name, json, egg });
            }
            Err(reason) => {
                let name: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
                warnings.push(format!("content/mobs/{name}.json: {reason}, so this mob is left out"));
            }
        }
    }
    read.pack = pack;
    Ok(read)
}

/// Adds the item a mob's egg needs, unless the mod defines one of that name
/// itself, and returns its id.
fn egg(def: &Definition, mob: &str, pack: &mut ContentPack, warnings: &mut Vec<String>) -> Option<String> {
    let tab = def.egg.as_ref()?.tab;
    let name = format!("{mob}_spawn_egg");
    if !valid_name(&name) {
        warnings.push(format!("content/mobs/{mob}.json: its name is too long for a spawn egg, so it has none"));
        return None;
    }
    if pack.blocks.iter().any(|(n, _)| *n == name) {
        warnings.push(format!("content/mobs/{mob}.json: {name} is a block, so this mob has no spawn egg"));
        return None;
    }
    let id = format!("{}_spawn_egg", def.id);
    if !pack.items.iter().any(|(n, _)| *n == name) {
        let item = json!({
            "name": format!("{} Spawn Egg", def.name),
            "texture": format!("{}:item/{name}", pack.id),
            "max_stack": crate::content::spawn_egg::MAX_STACK,
            "tab": tab,
        });
        pack.items.push((name, item.to_string()));
    }
    Some(id)
}
