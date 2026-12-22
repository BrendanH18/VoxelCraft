//! `key`: keys of a mod's own. They are registered in `vc_init`, appear in
//! Options → Controls under the mod's name, and their events go to that mod
//! alone (`src/app/mods/keys.rs` sends them).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError};

use super::hud;
use super::prelude::*;
use crate::mods::runtime::Me;
use crate::mods::{Installed, Mods, Side, WorldInfo, limits};

pub static GROUP: Group = Group { name: "key", ops: &[op("register", register).client()] };

/// A controller's directions that do nothing while playing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pad {
    Up,
    Left,
    Right,
}

impl Pad {
    const ALL: [(&'static str, Pad); 3] = [("up", Pad::Up), ("left", Pad::Left), ("right", Pad::Right)];
}

/// A key a mod registered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub id: String,
    /// What the Key Binds screen calls it.
    pub name: String,
    /// Java's name of the key it starts on (`key.keyboard.k`).
    pub default: Option<String>,
    pub pad: Option<Pad>,
}

/// The keys of one mod, in the order it registered them.
#[derive(Debug, Default)]
pub struct Keys(pub Vec<Key>);

/// Whether `id` can name a key: `[a-z0-9_.-]{1,64}`, so that it fits a line
/// of the options file.
pub fn valid_id(id: &str) -> bool {
    (1..=limits::KEY_ID_CHARS).contains(&id.len())
        && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_.-".contains(&b))
}

/// Whether `name` looks like a key's name in Java. Which ones there are is
/// up to the window.
fn valid_input(name: &str) -> bool {
    let rest = name.strip_prefix("key.keyboard.").or_else(|| name.strip_prefix("key.mouse."));
    rest.is_some_and(valid_id)
}

/// `key.register {id, name, default?, pad?}`, in `vc_init`.
fn register(ctx: &mut Ctx, args: &Args) -> OpResult {
    ctx.charge(limits::HUD_ELEMENT_FUEL)?;
    if !ctx.starting() {
        return Err("keys can only be registered in vc_init".into());
    }
    let id = args.str("id")?;
    if !valid_id(id) {
        let most = limits::KEY_ID_CHARS;
        return Err(format!("\"id\" must be 1 to {most} of a to z, 0 to 9, \"_\", \".\" and \"-\"").into());
    }
    let id = id.to_owned();
    let name = hud::read_text(ctx, args, "name")?.text.words().into_owned();
    if name.trim().is_empty() || name.chars().count() > limits::KEY_NAME_CHARS || name.chars().any(char::is_control) {
        return Err(format!("\"name\" must be 1 to {} characters on one line", limits::KEY_NAME_CHARS).into());
    }
    let default = args.opt_str("default")?.map(str::to_owned);
    if default.as_deref().is_some_and(|d| !valid_input(d)) {
        return Err("\"default\" must be a key's name such as \"key.keyboard.k\" or \"key.mouse.4\"".into());
    }
    let pad = match args.opt_str("pad")? {
        None => None,
        Some(name) => {
            let found = Pad::ALL.iter().find(|(n, _)| *n == name);
            Some(found.ok_or("\"pad\" must be \"up\", \"left\" or \"right\"")?.1)
        }
    };
    let keys = &mut ctx.me.ext.get::<Keys>().0;
    if keys.iter().any(|k| k.id == id) {
        return Err(format!("the key \"{id}\" is registered already").into());
    }
    if keys.len() >= limits::KEYS {
        return Err(format!("a mod can have {} keys at most", limits::KEYS).into());
    }
    keys.push(Key { id, name, default, pad });
    Ok(Value::Null)
}

/// The keys the mods registered when their client code last started, by the
/// mod's id, so the Key Binds screen can list them without a world. `None`
/// until client code has run. Clones share it.
#[derive(Clone, Debug, Default)]
pub struct Remembered(Arc<Mutex<Option<ByMod>>>);

type ByMod = BTreeMap<String, Vec<Key>>;

/// A mod's keys for the Key Binds screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModKeys {
    pub id: String,
    /// The mod's name.
    pub name: String,
    pub keys: Vec<Key>,
}

impl Installed {
    /// Notes the keys of the mods that just started.
    pub(in crate::mods) fn remember_keys<'a>(&self, started: impl Iterator<Item = &'a Me>) {
        let mut known = self.keys.0.lock().unwrap_or_else(PoisonError::into_inner);
        let known = known.get_or_insert_default();
        for me in started {
            let keys = me.ext.peek::<Keys>().map(|k| k.0.clone()).unwrap_or_default();
            known.insert(me.id().to_owned(), keys);
        }
    }

    /// The keys of every mod that has some, in load order. The first time,
    /// if no world was opened yet, it runs the client code's `vc_init` to
    /// learn them and ends it again.
    pub fn client_keys(&self) -> Vec<ModKeys> {
        let known = |r: &Remembered| r.0.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let keys = known(&self.keys).unwrap_or_else(|| {
            Mods::start(self, Side::Client, WorldInfo::default()).close();
            // Not again if no mod has client code.
            self.remember_keys(std::iter::empty());
            known(&self.keys).unwrap_or_default()
        });
        let mods = self.mods().iter().filter_map(|m| {
            let keys = keys.get(m.id()).filter(|k| !k.is_empty())?.clone();
            Some(ModKeys { id: m.id().to_owned(), name: m.manifest().name.clone(), keys })
        });
        mods.collect()
    }
}
