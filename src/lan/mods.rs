//! v1.13 Track 11: a host and a guest agree about their mods before the
//! guest joins ([the design](../../docs/mods.md#multiplayer)).
//!
//! Chunks and inventories travel as numbers, and the numbers of mod blocks
//! and items are given at launch ([`crate::mods::content`]). So both games
//! need the same mods with blocks or items, and both check it:
//!
//! 1. The guest says [`Packet::Hello`]. The host answers another protocol or
//!    version as it always has, before a word about mods.
//! 2. The host sends its list ([`Packet::HostMods`]) and keeps the `Hello`
//!    ([`Gate`]).
//! 3. The guest compares, and answers with its own list
//!    ([`Packet::GuestMods`]). When the two differ it also leaves, and tells
//!    its player why ([`Connection::take_refusal`]).
//! 4. The host compares too. It lets the guest in or refuses it with the
//!    reason. Only now is anything about the world sent.
//!
//! [`Connection`] does the guest's part by itself, so the game,
//! `voxelcraft-lan` and the tests share it.
//!
//! What the other side says is untrusted: a list has at most
//! [`limits::MODS`] entries of bounded length, and [`clean`] takes control
//! characters and formatting codes out of every name.

use std::collections::BTreeSet;
use std::fmt;
use std::io;

use serde_json::{Value, json};

use super::{Connection, Packet, Reader, bad, handshake, string};
use crate::mods::{Installed, Side, content, limits, manifest::valid_id};

/// Characters shown of a mod's name or version.
const SHOWN_CHARS: usize = limits::NAME_CHARS;
/// The same on the wire, in UTF-8.
const SHOWN_BYTES: usize = SHOWN_CHARS * 4;
/// Mods named in a line of the log or a reason sent to the other side.
const NAMED: usize = 8;
/// Bytes of a reason: it travels as a [`Packet::Disconnect`].
const REASON_BYTES: usize = 1000;

const ADDS_CONTENT: u8 = 1;
const HAS_CODE: u8 = 2;

/// Text from the other side, fit for a screen and one line of the log.
pub fn clean(text: &str) -> String {
    let kept = text.chars().filter(|&c| {
        !c.is_control()
            && c != '§'
            // Marks that hide text, turn it around or end the line.
            && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
    });
    kept.take(SHOWN_CHARS).collect::<String>().trim().to_owned()
}

/// One mod of a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub version: String,
    /// The hash of its blocks and items ([`content::definitions_hash`]);
    /// `None` when it adds none.
    pub content: Option<u128>,
    /// It has code for the side that sent the list: a host's server half, a
    /// guest's client half. [`Packet::ModMessage`] goes to it.
    pub code: bool,
}

impl fmt::Display for Entry {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if self.name == self.id {
            write!(f, "{} {}", self.id, self.version)
        } else {
            write!(f, "{} {} ({})", self.name, self.version, self.id)
        }
    }
}

/// A game's mods, as it tells the other side.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ModList {
    mods: Vec<Entry>,
    /// A hash of the numbers its mod blocks and items have
    /// ([`content::registry::numbering_hash`]), 0 without any.
    numbering: u128,
}

impl ModList {
    /// The mods whose blocks and items are registered in this process, for a
    /// program that loads no packages.
    pub fn registered() -> ModList {
        let mods = content::mods().iter().map(|m| Entry {
            id: m.id.clone(),
            name: m.id.clone(),
            version: clean(&m.version),
            content: u128::from_str_radix(&m.hash, 16).ok(),
            code: false,
        });
        ModList { mods: mods.take(limits::MODS).collect(), numbering: content::registry::numbering_hash() }
    }

    /// The installed mods, as a host (`Side::Server`) or a guest
    /// (`Side::Client`) lists them. `run` is false in Safe Mode, where their
    /// blocks and items are there and their code isn't.
    pub fn of(installed: &Installed, side: Side, run: bool) -> ModList {
        let mut list = Self::registered();
        for m in installed.mods() {
            let of = m.manifest();
            let code = run
                && match side {
                    Side::Server => of.server.is_some(),
                    Side::Client => of.client.is_some(),
                };
            let name = Some(clean(&of.name)).filter(|n| !n.is_empty()).unwrap_or_else(|| of.id.clone());
            if let Some(e) = list.mods.iter_mut().find(|e| e.id == of.id) {
                (e.name, e.code) = (name, code);
            } else if list.mods.len() < limits::MODS {
                let version = of.version.to_string();
                list.mods.push(Entry { id: of.id.clone(), name, version, content: None, code });
            }
        }
        list.mods.sort_by(|a, b| a.id.cmp(&b.id));
        list
    }

    /// A list made by hand, for tests.
    pub fn new(mods: Vec<Entry>, numbering: u128) -> ModList {
        ModList { mods, numbering }
    }

    pub fn mods(&self) -> &[Entry] {
        &self.mods
    }

    pub fn is_empty(&self) -> bool {
        self.mods.is_empty()
    }

    /// The mods with code on the side the list is from.
    pub fn halves(&self) -> BTreeSet<String> {
        self.mods.iter().filter(|m| m.code).map(|m| m.id.clone()).collect()
    }

    /// One number for all that has to be equal on both sides: the ids,
    /// versions and hashes of the mods with blocks or items, and the
    /// numbering. `None` without any such mod. The server list compares it,
    /// so a server that hides its mods can still say who may join.
    pub fn content_key(&self) -> Option<u128> {
        let mut with: Vec<&Entry> = self.mods.iter().filter(|m| m.content.is_some()).collect();
        if with.is_empty() {
            return None;
        }
        with.sort_by(|a, b| a.id.cmp(&b.id));
        let mut text = format!("{:032x}\n", self.numbering);
        for m in with {
            text.push_str(&format!("{} {} {:032x}\n", m.id, m.version, m.content.unwrap_or_default()));
        }
        Some(content::registry::hash(&text))
    }

    pub(super) fn write(&self, out: &mut Vec<u8>) -> io::Result<()> {
        if self.mods.len() > limits::MODS {
            return Err(bad("too many mods"));
        }
        out.push(self.mods.len() as u8);
        out.extend_from_slice(&self.numbering.to_le_bytes());
        for m in &self.mods {
            if !valid_id(&m.id) || m.name.len() > SHOWN_BYTES || m.version.len() > SHOWN_BYTES {
                return Err(bad("invalid mod"));
            }
            out.push(if m.content.is_some() { ADDS_CONTENT } else { 0 } | if m.code { HAS_CODE } else { 0 });
            string(out, &m.id);
            string(out, &m.name);
            string(out, &m.version);
            if let Some(hash) = m.content {
                out.extend_from_slice(&hash.to_le_bytes());
            }
        }
        Ok(())
    }

    pub(super) fn read(r: &mut Reader) -> io::Result<ModList> {
        let count = usize::from(r.u8()?);
        if count > limits::MODS {
            return Err(bad("too many mods"));
        }
        let numbering = u128::from_le_bytes(r.take()?);
        let mut mods: Vec<Entry> = Vec::with_capacity(count);
        for _ in 0..count {
            let flags = r.u8()?;
            if flags & !(ADDS_CONTENT | HAS_CODE) != 0 {
                return Err(bad("invalid mod flags"));
            }
            let id = r.text(32)?;
            if !valid_id(&id) || mods.iter().any(|m| m.id == id) {
                return Err(bad("invalid mod id"));
            }
            let name = Some(clean(&r.text(SHOWN_BYTES)?)).filter(|n| !n.is_empty()).unwrap_or_else(|| id.clone());
            let version = clean(&r.text(SHOWN_BYTES)?);
            let content = if flags & ADDS_CONTENT != 0 { Some(u128::from_le_bytes(r.take()?)) } else { None };
            mods.push(Entry { id, name, version, content, code: flags & HAS_CODE != 0 });
        }
        Ok(ModList { mods, numbering })
    }
}

/// How a guest's mods differ from its host's: only mods with blocks or
/// items count.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Mismatch {
    /// The host's, which the guest lacks.
    pub missing: Vec<Entry>,
    /// In another version: the host's and the guest's.
    pub versions: Vec<(Entry, Entry)>,
    /// In the same version, with other blocks or items.
    pub different: Vec<Entry>,
    /// The guest's, which the host lacks.
    pub extra: Vec<Entry>,
    /// The mods are equal and their numbers aren't.
    pub numbering: bool,
}

/// What a guest needs to do about a [`Mismatch`], one heading with its mods.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub heading: &'static str,
    pub mods: Vec<String>,
    pub advice: &'static str,
}

impl Mismatch {
    /// `None` when a guest with these mods can play on this host.
    pub fn between(host: &ModList, guest: &ModList) -> Option<Box<Mismatch>> {
        let mut found = Mismatch::default();
        for h in &host.mods {
            match guest.mods.iter().find(|g| g.id == h.id) {
                Some(g) if h.content.is_none() && g.content.is_none() => {}
                Some(g) if g.version != h.version => found.versions.push((h.clone(), g.clone())),
                Some(g) if g.content != h.content => found.different.push(h.clone()),
                None if h.content.is_some() => found.missing.push(h.clone()),
                _ => {}
            }
        }
        let extra = guest.mods.iter().filter(|g| g.content.is_some() && !host.mods.iter().any(|h| h.id == g.id));
        found.extra = extra.cloned().collect();
        if found == Mismatch::default() {
            // Nothing should be left to differ. If it does, blocks would
            // turn into others.
            found.numbering = host.numbering != guest.numbering;
        }
        (found != Mismatch::default()).then(|| Box::new(found))
    }

    /// What to show the guest's player, in full.
    pub fn sections(&self) -> Vec<Section> {
        let names = |mods: &[Entry]| mods.iter().map(Entry::to_string).collect::<Vec<_>>();
        let versions = self.versions.iter().map(|(h, g)| {
            let id = if h.name == h.id { String::new() } else { format!(" ({})", h.id) };
            format!("{}{id}: the server has {}, you have {}", h.name, h.version, g.version)
        });
        let mut out = vec![
            Section {
                heading: "You don't have:",
                mods: names(&self.missing),
                advice: "Install them, in these versions.",
            },
            Section {
                heading: "In another version:",
                mods: versions.collect(),
                advice: "Install the server's versions.",
            },
            Section {
                heading: "In the same version with other blocks or items:",
                mods: names(&self.different),
                advice: "Get the server's own copies of them.",
            },
            Section {
                heading: "The server doesn't have:",
                mods: names(&self.extra),
                advice: "Turn them off or remove them.",
            },
        ];
        out.retain(|s| !s.mods.is_empty());
        if self.numbering {
            out.push(Section {
                heading: "The mods are the same, but their blocks and items got other numbers.",
                mods: Vec::new(),
                advice: "Both games need the same version of VoxelCraft and of every mod.",
            });
        }
        out
    }

    /// The same in one line, for a log, with a few mods of each kind.
    pub fn line(&self) -> String {
        let list = |mods: Vec<String>| {
            let more = mods.len().saturating_sub(NAMED);
            let mut text = mods.into_iter().take(NAMED).collect::<Vec<_>>().join(", ");
            if more > 0 {
                text.push_str(&format!(" and {more} more"));
            }
            text
        };
        let names = |mods: &[Entry]| list(mods.iter().map(|m| format!("{} {}", m.id, m.version)).collect());
        let versions = self.versions.iter().map(|(h, g)| format!("{} {} instead of {}", h.id, g.version, h.version));
        let mut parts = Vec::new();
        if !self.missing.is_empty() {
            parts.push(format!("missing {}", names(&self.missing)));
        }
        if !self.versions.is_empty() {
            parts.push(format!("another version: {}", list(versions.collect())));
        }
        if !self.different.is_empty() {
            parts.push(format!("other blocks or items in {}", names(&self.different)));
        }
        if !self.extra.is_empty() {
            parts.push(format!("not on the server: {}", names(&self.extra)));
        }
        if self.numbering {
            parts.push("blocks and items have other numbers".into());
        }
        parts.join("; ")
    }

    /// Why the guest can't join, for the guest, short enough to send.
    pub fn reason(&self) -> String {
        let mut text = format!("Your mods don't match the server's: {}", self.line());
        if text.len() > REASON_BYTES {
            text.truncate(text.floor_char_boundary(REASON_BYTES));
            text.push_str("...");
        }
        text
    }
}

/// A connection's way into a host's game: what the host keeps from a
/// guest's [`Packet::Hello`] until the guest's mods are known.
#[derive(Default)]
pub struct Gate {
    hello: Option<Packet>,
    passed: bool,
    /// The guest's mods, once it was let in.
    pub mods: ModList,
}

/// What the host does with a packet of a connection that hasn't joined.
pub enum Gated {
    /// Nothing yet.
    Wait,
    /// The guest may join: this is its `Hello`.
    Join(Packet),
    /// It can't, for this reason. `line` is for the host's log, when the
    /// mods are the reason.
    Refused { reason: String, line: Option<String> },
}

impl Gate {
    /// Whether the next packet is the connection's first word.
    pub fn is_fresh(&self) -> bool {
        self.hello.is_none() && !self.passed
    }

    /// The name the waiting guest gave.
    pub fn name(&self) -> Option<&str> {
        self.hello.as_ref().and_then(|h| handshake(h).ok())
    }

    /// Takes a packet of a connection that hasn't joined. `ours` is the
    /// host's list. Once the mods fit, everything passes: a host may keep a
    /// `Hello` for later.
    pub fn answer(&mut self, connection: &mut Connection, packet: Packet, ours: &ModList) -> Gated {
        let refused = |reason: String| Gated::Refused { reason, line: None };
        if self.passed {
            return Gated::Join(packet);
        }
        match (packet, &self.hello) {
            (hello, None) => {
                if let Err(reason) = handshake(&hello) {
                    return refused(reason);
                }
                self.hello = Some(hello);
                match connection.send(Packet::HostMods(ours.clone())) {
                    Ok(()) => Gated::Wait,
                    Err(e) => refused(e.to_string()),
                }
            }
            (Packet::GuestMods(theirs), Some(_)) => match Mismatch::between(ours, &theirs) {
                Some(found) => Gated::Refused { reason: found.reason(), line: Some(found.line()) },
                None => {
                    self.mods = theirs;
                    self.passed = true;
                    self.hello.take().map_or(Gated::Wait, Gated::Join)
                }
            },
            (_, Some(_)) => refused("Expected the guest's mods".into()),
        }
    }
}

/// The guest's half, inside its [`Connection`].
pub(super) struct Joining {
    ours: ModList,
    host: Option<ModList>,
    /// The host's list was looked at, so everything else goes to the game.
    done: bool,
    refusal: Option<Box<Mismatch>>,
    /// Frames the game sent early (its input goes out every tick), for
    /// after the list. They count towards what the connection may queue.
    pub(super) held: Vec<Vec<u8>>,
}

impl Joining {
    pub(super) fn new(ours: ModList) -> Joining {
        Joining { ours, host: None, done: false, refusal: None, held: Vec::new() }
    }

    /// Whether `packet` has to wait until the host has this guest's mods.
    pub(super) fn holds(&self, packet: &Packet) -> bool {
        !self.done && !matches!(packet, Packet::Hello { .. } | Packet::Disconnect(_))
    }
}

impl Connection {
    /// The guest's part of the exchange: looks for the host's list in what
    /// arrived and answers it. The game sees neither.
    pub(super) fn join(&mut self, packets: Vec<Packet>) -> io::Result<Vec<Packet>> {
        let Some(joining) = self.joining.as_mut().filter(|j| !j.done) else { return Ok(packets) };
        let mut out = Vec::with_capacity(packets.len());
        let mut packets = packets.into_iter();
        for packet in packets.by_ref() {
            let (host, rest) = match packet {
                Packet::HostMods(host) => (host, None),
                // A host that names no mods has none.
                Packet::Welcome { .. } => (ModList::default(), Some(packet)),
                other => {
                    out.push(other);
                    continue;
                }
            };
            joining.done = true;
            let found = Mismatch::between(&host, &joining.ours);
            let ours = joining.ours.clone();
            joining.host = Some(host);
            if rest.is_none() {
                self.send(Packet::GuestMods(ours))?;
            }
            if let Some(found) = found {
                let reason = found.reason();
                self.close(&reason);
                if let Some(joining) = &mut self.joining {
                    joining.refusal = Some(found);
                }
                // As if the host had said it, and nothing after it.
                out.push(Packet::Disconnect(reason));
                return Ok(out);
            }
            if let Some(joining) = &mut self.joining {
                self.write.extend(joining.held.drain(..));
            }
            // A failure shows in the next poll, after what was read.
            let _ = self.flush();
            out.extend(rest);
            break;
        }
        out.extend(packets);
        Ok(out)
    }

    /// The host's mods, once a guest was told them.
    pub fn host_mods(&self) -> Option<&ModList> {
        self.joining.as_ref()?.host.as_ref()
    }

    /// Why this guest left by itself: its mods aren't the host's.
    pub fn take_refusal(&mut self) -> Option<Box<Mismatch>> {
        self.joining.as_mut()?.refusal.take()
    }
}

/// What a server says about its mods in its status.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listed {
    pub count: usize,
    /// [`ModList::content_key`].
    pub content: Option<u128>,
    /// Its mods, unless it hides them.
    pub list: Option<ModList>,
}

impl Listed {
    /// `None` without mods, so such a status is as it always was.
    pub fn of(mods: &ModList, named: bool) -> Option<Listed> {
        (!mods.is_empty()).then(|| Listed {
            count: mods.mods.len(),
            content: mods.content_key(),
            list: named.then(|| mods.clone()),
        })
    }

    /// Whether a guest with `ours` could join.
    pub fn joinable(&self, ours: &ModList) -> bool {
        self.content == ours.content_key()
    }

    pub(super) fn to_json(&self) -> Value {
        let mut out = json!({"count": self.count});
        if let Some(key) = self.content {
            out["content"] = format!("{key:032x}").into();
        }
        if let Some(list) = &self.list {
            let mods = list.mods.iter().map(|m| {
                let mut e = json!({"id": m.id, "name": m.name, "version": m.version});
                if let Some(hash) = m.content {
                    e["content"] = format!("{hash:032x}").into();
                }
                e
            });
            out["list"] = mods.collect();
        }
        out
    }

    /// As the rest of a status is read: what makes no sense is left out.
    pub(super) fn from_json(v: &Value) -> Option<Listed> {
        let hash = |v: &Value| v.as_str().filter(|s| s.len() == 32).and_then(|s| u128::from_str_radix(s, 16).ok());
        let count = usize::try_from(v.get("count")?.as_u64()?).ok()?.min(9999);
        let list = v.get("list").and_then(Value::as_array).map(|list| {
            let mut mods: Vec<Entry> = Vec::new();
            for m in list.iter().take(limits::MODS) {
                let text = |key: &str| m.get(key).and_then(Value::as_str);
                let Some(id) = text("id").filter(|id| valid_id(id) && !mods.iter().any(|m| m.id == *id)) else {
                    continue;
                };
                mods.push(Entry {
                    id: id.to_owned(),
                    name: text("name").map(clean).filter(|n| !n.is_empty()).unwrap_or_else(|| id.to_owned()),
                    version: text("version").map(clean).unwrap_or_default(),
                    content: m.get("content").and_then(hash),
                    code: false,
                });
            }
            ModList { mods, numbering: 0 }
        });
        Some(Listed { count, content: v.get("content").and_then(hash), list })
    }
}

impl Listed {
    /// The announcement's part, within its datagram: `[M]3[/M]`, or
    /// `[M]3/<content key>[/M]`.
    pub(super) fn to_tag(&self) -> String {
        let key = self.content.map(|k| format!("/{k:032x}")).unwrap_or_default();
        format!("[M]{}{key}[/M]", self.count)
    }

    pub(super) fn from_tag(tag: &str) -> Option<Listed> {
        let (count, key) = tag.split_once('/').map_or((tag, None), |(count, key)| (count, Some(key)));
        let content = match key {
            Some(key) if key.len() == 32 => Some(u128::from_str_radix(key, 16).ok()?),
            Some(_) => return None,
            None => None,
        };
        Some(Listed { count: count.parse::<usize>().ok()?.min(9999), content, list: None })
    }
}

/// Whether `channel` is `mod_id:name`, and the mod's id. A name is 1 to 64 of
/// `a-z`, `0-9`, `_`, `-`, `.` and `/`.
pub fn channel_mod(channel: &str) -> Option<&str> {
    let (id, name) = channel.split_once(':')?;
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-' | b'.' | b'/');
    (valid_id(id) && (1..=limits::NET_CHANNEL_CHARS).contains(&name.len()) && name.bytes().all(plain)).then_some(id)
}

pub(super) fn write_message(out: &mut Vec<u8>, channel: &str, data: &str) -> io::Result<()> {
    if channel_mod(channel).is_none() || data.len() > limits::NET_BYTES {
        return Err(bad("invalid mod message"));
    }
    string(out, channel);
    out.extend_from_slice(data.as_bytes());
    Ok(())
}

pub(super) fn read_message(r: &mut Reader) -> io::Result<Packet> {
    let channel = r.text(32 + 1 + limits::NET_CHANNEL_CHARS)?;
    if channel_mod(&channel).is_none() || r.0.len() > limits::NET_BYTES {
        return Err(bad("invalid mod message"));
    }
    let data = std::str::from_utf8(std::mem::take(&mut r.0)).map_err(|_| bad("invalid mod message"))?.to_owned();
    Ok(Packet::ModMessage { channel, data })
}

#[cfg(test)]
mod tests;
