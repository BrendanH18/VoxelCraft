//! `voxelcraft --check-mod <folder or zip>...`: reads packages as a launch
//! does and says what is in them and what is wrong, for authors and CI. It
//! opens no window and no world and writes no file.
//!
//! Everything goes through the code the game itself runs
//! ([`Installed::of`], [`launch::register`], [`Mods::start`]), so what passes
//! here loads there. Only one check can run in a process, as only one launch
//! can.

use std::collections::BTreeSet;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::Arc;

use super::runtime::Code;
use super::{Event, Installed, Mod, Mods, Side, State, WorldInfo, content, launch, limits, mobs};

/// The missing textures, or damaged files, named for one mod.
const MOST_NAMED: usize = 20;

/// Reports on the packages at `paths`, read together, so that a mod can be
/// checked with the ones it requires. False when any of them, or a part of
/// one, wouldn't work.
pub fn run(paths: Vec<PathBuf>, out: &mut impl Write) -> io::Result<bool> {
    let mut installed = Installed::of(paths);
    if let Err(e) = launch::register(&mut installed) {
        writeln!(out, "error: {e}")?;
        return Ok(false);
    }
    let mut good = installed.refused().is_empty();
    for m in installed.mods() {
        good &= describe(&installed, m, out)?;
    }
    for r in installed.refused() {
        let who = r.manifest.as_ref().map(|m| format!(" ({} {})", m.id, m.version)).unwrap_or_default();
        writeln!(out, "{}{who} can't be loaded", r.file)?;
        // Everything wrong with its content is one text.
        for reason in r.reason.split("; ") {
            writeln!(out, "  error: {reason}")?;
        }
    }
    writeln!(out, "{}", if good { "No errors." } else { "There are errors." })?;
    Ok(good)
}

fn describe(installed: &Installed, m: &Arc<Mod>, out: &mut impl Write) -> io::Result<bool> {
    let about = m.manifest();
    let kind = if m.package.is_zip() { "zip" } else { "folder" };
    writeln!(out, "{} {} ({}), a {kind}", about.name, about.version, about.id)?;
    let mut good = contents(m, out)?;
    for (side, code, file) in [(Side::Server, &m.server, &about.server), (Side::Client, &m.client, &about.client)] {
        if let (Some(code), Some(file)) = (code, file) {
            good &= start(m, side, code, file, out)?;
        }
    }
    if m.server.is_none() && m.client.is_none() {
        writeln!(out, "  no code")?;
    }
    for (_, warning) in installed.warnings().iter().filter(|(id, _)| id == m.id()) {
        writeln!(out, "  warning: {warning}")?;
    }
    for warning in files(m) {
        writeln!(out, "  warning: {warning}")?;
    }
    Ok(good)
}

/// What the mod adds. False when one of its mobs was left out, which the
/// game only warns about.
fn contents(m: &Mod, out: &mut impl Write) -> io::Result<bool> {
    let own = |id: &str| id.split_once(':').is_some_and(|(ns, _)| ns == m.id());
    for b in content::blocks().iter().filter(|b| own(b.id)) {
        let states = b.states().count();
        writeln!(
            out,
            "  block {} \"{}\"{}",
            b.id,
            b.title,
            if states > 1 { format!(", {states} states") } else { String::new() }
        )?;
    }
    for i in content::items().iter().filter(|i| own(i.id)) {
        writeln!(out, "  item {} \"{}\"", i.id, i.title)?;
    }
    let mut good = true;
    for (path, _) in m.package.files("content/mobs/") {
        let Some(name) = path.strip_prefix("content/mobs/").and_then(|p| p.strip_suffix(".json")) else { continue };
        match mobs::find(&format!("{}:{name}", m.id())) {
            Some(mob) => writeln!(out, "  mob {} \"{}\"", mob.id, mob.name)?,
            None => {
                writeln!(out, "  error: {path} is left out; the warning below says why")?;
                good = false;
            }
        }
    }
    for (folder, what) in [("data/", "data pack"), ("assets/", "resource pack")] {
        let names = m.package.files(folder).filter_map(|(path, _)| path[folder.len()..].split_once('/'));
        let (mut count, mut spaces) = (0, BTreeSet::new());
        for (space, _) in names {
            count += 1;
            spaces.insert(space);
        }
        if count > 0 {
            let spaces: Vec<String> = spaces.iter().take(MOST_NAMED).map(|s| s.escape_debug().to_string()).collect();
            let files = if count == 1 { "file" } else { "files" };
            writeln!(out, "  {what}: {count} {files} for {}", spaces.join(", "))?;
        }
    }
    Ok(good)
}

/// Starts one half as a world does, without a world.
fn start(m: &Arc<Mod>, side: Side, code: &Code, file: &str, out: &mut impl Write) -> io::Result<bool> {
    let half = if side == Side::Server { "server" } else { "client" };
    let size = m.package.files(file).find(|(path, _)| *path == file).map_or(0, |(_, size)| size);
    let uses: BTreeSet<&str> = code.imports().into_iter().collect();
    let uses = if uses.is_empty() { "nothing".into() } else { uses.into_iter().collect::<Vec<_>>().join(", ") };
    writeln!(out, "  {half} code {file}, {} KiB, uses {uses}", size.div_ceil(1024))?;
    // What the mod logs comes between these lines.
    out.flush()?;
    let world = WorldInfo { name: "check".into(), ..WorldInfo::default() };
    let mods = Mods::start(&Installed::only(m), side, world);
    if let Some(stopped) = mods.take_stopped().first() {
        writeln!(out, "  error: vc_init in the {half} code: {}", stopped.reason)?;
        return Ok(false);
    }
    let running = mods.0.as_ref().and_then(|s| s.running());
    let Some(State::On(instance)) = running.as_ref().and_then(|r| r.slots.first()).map(|s| &s.state) else {
        writeln!(out, "  error: the {half} code didn't start")?;
        return Ok(false);
    };
    let used = limits::EVENT_FUEL.saturating_sub(instance.fuel_left());
    let memory = instance.memory_size().div_ceil(1024);
    writeln!(
        out,
        "    vc_init ran, with {used} of {} fuel and {memory} of {} KiB of memory",
        limits::EVENT_FUEL,
        u64::from(m.manifest().memory_mib) << 10
    )?;
    let heard = &instance.me().subscriptions;
    let mut names: Vec<String> = Vec::new();
    for e in Event::ALL {
        names.extend(heard.before.has(*e).then(|| format!("before.{}", e.name())));
        names.extend(heard.after.has(*e).then(|| e.name().to_owned()));
    }
    if !names.is_empty() {
        writeln!(out, "    listens to {}", names.join(", "))?;
    }
    Ok(true)
}

/// Files that are named and missing, and JSON that can't be read, in the
/// mod's packs. The game shows a placeholder or skips the file.
fn files(m: &Mod) -> Vec<String> {
    let mut named: BTreeSet<&str> = content::textures().map(|(_, texture)| texture).collect();
    let all = mobs::all();
    named.extend(all.iter().filter_map(|mob| mob.texture.as_deref()));
    let mut found = Vec::new();
    for texture in named {
        // A texture of the game's own, or of another mod, isn't its to have.
        let Some((space, path)) = texture.split_once(':').filter(|(space, _)| *space == m.id()) else { continue };
        let file = format!("assets/{space}/textures/{path}.png");
        if !m.package.contains(&file) {
            found.push(format!("{file} isn't in it, so {texture} shows as a placeholder"));
        }
    }
    for folder in ["data/", "assets/"] {
        for (path, _) in m.package.files(folder).filter(|(path, _)| path.ends_with(".json")) {
            if let Err(e) = m.package.json(path, limits::ICON_BYTES) {
                found.push(e);
            }
            if found.len() > MOST_NAMED {
                break;
            }
        }
    }
    if found.len() > MOST_NAMED {
        found.truncate(MOST_NAMED);
        found.push("and more like these".into());
    }
    found
}
