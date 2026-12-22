//! What the `player`, `menu` and `dialog` operations share: which players
//! an operation is for, what kind each one is, the text they read and how
//! much is sent to them.
//!
//! Every player in the game can be named: the host, split-screen players,
//! LAN guests and a dedicated server's players, in every loaded level, dead
//! or between levels too. An operation that needs a living player, or one
//! that is in a level, checks for itself ([`alive`], [`here`]).

use glam::IVec3;

use super::prelude::*;
use crate::commands::players::{TextLimits, TextWork};
use crate::commands::{Server, Target, offline_uuid};
use crate::entity::PlayerId;
use crate::entity::holder::Uuid;
use crate::inventory::Stack;
use crate::mods::limits;
use crate::mods::values;
use crate::text::{ClickEvent, HoverEvent, Text};

/// How a player plays, which decides what they can be shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The player whose computer runs the world.
    Host,
    /// A split-screen player at the same computer.
    Seat,
    /// Over the network: a LAN guest, or a dedicated server's player.
    Guest,
    /// A command-line agent, which has no screen.
    Agent,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::Host => "host",
            Kind::Seat => "seat",
            Kind::Guest => "guest",
            Kind::Agent => "agent",
        }
    }

    pub fn has_screen(self) -> bool {
        self != Kind::Agent
    }
}

/// What the game knows about a player that commands don't see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Person {
    pub id: PlayerId,
    pub name: String,
    pub kind: Kind,
    /// The permission level, 0 to 4.
    pub permission: u8,
}

/// Player `i`'s name.
pub fn name(server: &Server, i: usize) -> String {
    server.players[i].name.clone()
}

fn unknown(uuid: &str) -> OpError {
    let uuid: String = uuid.chars().take(64).collect();
    format!("there is no player \"{uuid}\"").into()
}

/// The player `"player"` names.
pub fn one(ctx: &mut Ctx, args: &Args) -> Result<usize, OpError> {
    find(ctx, &[args.str("player")?]).map(|found| found[0])
}

/// The players an operation is for: one of `"player"`, `"players"` (a list)
/// and, with `all`, `"all": true`. Each player once, in the order given.
pub fn some(ctx: &mut Ctx, args: &Args, all: bool) -> Result<Vec<usize>, OpError> {
    let everyone = all && args.bool_or("all", false)?;
    let ways = [args.get("player").is_some(), args.get("players").is_some(), everyone];
    let wanted = if all { "one of \"player\", \"players\" and \"all\"" } else { "one of \"player\" and \"players\"" };
    if ways.into_iter().filter(|w| *w).count() != 1 {
        return Err(format!("say who it is for with {wanted}").into());
    }
    if everyone {
        return Ok((0..ctx.server()?.players.len()).collect());
    }
    if args.get("player").is_some() {
        return Ok(vec![one(ctx, args)?]);
    }
    let list = args.strs("players")?;
    if list.len() > limits::TARGETS {
        return Err(format!("\"players\" can name {} at most", limits::TARGETS).into());
    }
    find(ctx, &list)
}

/// Where the player with a UUID is among the server's.
fn place(ctx: &mut Ctx, uuid: Uuid) -> Result<Option<usize>, OpError> {
    if ctx.view()?.uuids.is_none() {
        // A UUID is a hash of the name: once for all that a batch asks.
        let n = ctx.server()?.players.len() as u64;
        ctx.charge(3 * limits::PLAYER_FUEL * n)?;
        let known = ctx.server()?.players.iter().enumerate();
        let known = known.filter_map(|(i, p)| Some((Uuid::parse(&offline_uuid(&p.name))?, i))).collect();
        ctx.view()?.uuids = Some(known);
    }
    ctx.charge(limits::PLAYER_FUEL)?;
    Ok(ctx.view()?.uuids.as_ref().and_then(|k| k.get(&uuid).copied()))
}

/// The online player with a UUID or a name (in any case).
pub fn online(ctx: &mut Ctx, who: &str) -> Result<Option<usize>, OpError> {
    if let Some(uuid) = Uuid::parse(&who.to_ascii_lowercase()) {
        return place(ctx, uuid);
    }
    let n = ctx.server()?.players.len() as u64;
    ctx.charge(limits::LOOK_FUEL * n)?;
    Ok(ctx.server()?.players.iter().position(|p| p.name.eq_ignore_ascii_case(who)))
}

fn find(ctx: &mut Ctx, uuids: &[&str]) -> Result<Vec<usize>, OpError> {
    let mut found = Vec::with_capacity(uuids.len());
    for uuid in uuids {
        let known = match Uuid::parse(&uuid.to_ascii_lowercase()) {
            Some(uuid) => place(ctx, uuid)?,
            None => None,
        };
        let i = known.ok_or_else(|| unknown(uuid))?;
        if !found.contains(&i) {
            found.push(i);
        }
    }
    Ok(found)
}

/// How player `i` plays.
pub fn person(ctx: &mut Ctx, i: usize) -> Result<Person, OpError> {
    let p = &ctx.server()?.players[i];
    let (id, name) = (p.session.id, p.name.clone());
    // The game lists the people in the order it lends them.
    let people = &ctx.view()?.people;
    let known = people.get(i).filter(|p| p.id == id).or_else(|| people.iter().find(|p| p.id == id));
    Ok(known.cloned().unwrap_or(Person { id, name, kind: Kind::Agent, permission: 0 }))
}

/// Refuses a dead player.
pub fn alive(ctx: &mut Ctx, i: usize) -> Result<(), OpError> {
    let server = ctx.server()?;
    if server.alive(Target::Player(i)) { Ok(()) } else { Err(format!("{} is dead", name(server, i)).into()) }
}

/// Whether player `i` is in a loaded level, not on the way to one.
pub fn in_level(server: &Server, i: usize) -> bool {
    let level = server.dimension_of(Target::Player(i));
    server.in_level(Target::Player(i), level) && server.level_of(level).is_some()
}

/// Refuses a player who is between levels.
pub fn here(ctx: &mut Ctx, i: usize) -> Result<(), OpError> {
    let server = ctx.server()?;
    if in_level(server, i) { Ok(()) } else { Err(format!("{} is between levels", name(server, i)).into()) }
}

/// Counts what is about to be sent to these players against what all mods
/// may send each of them in a tick. All of them, or none and an error.
pub fn send(ctx: &mut Ctx, to: &[usize], bytes: usize) -> Result<(), OpError> {
    // Copying it, writing it and handing it to the network.
    ctx.charge(20 * bytes as u64 * to.len() as u64)?;
    let ids: Vec<PlayerId> = {
        let server = ctx.server()?;
        to.iter().map(|&i| server.players[i].session.id).collect()
    };
    let sent = &mut ctx.view()?.sent;
    let full = ids.iter().position(|id| sent.get(id).copied().unwrap_or(0) + bytes > limits::SENT_BYTES);
    if let Some(at) = full {
        let who = name(ctx.server()?, to[at]);
        return Err(format!("too much was sent to {who} in this tick").into());
    }
    for id in ids {
        *sent.entry(id).or_default() += bytes;
    }
    Ok(())
}

/// About how many bytes a JSON value is.
pub fn weight(v: &Value) -> usize {
    match v {
        Value::String(s) => s.len() + 2,
        Value::Array(list) => list.iter().fold(2, |n, v| n + weight(v)),
        Value::Object(o) => o.iter().fold(2, |n, (k, v)| n + k.len() + 4 + weight(v)),
        _ => 5,
    }
}

/// A text for each reader: one for all of them when they'd all read the
/// same.
pub struct Texts(Vec<Text>);

impl Texts {
    pub fn get(&self, n: usize) -> &Text {
        self.0.get(n).unwrap_or(&self.0[0])
    }

    /// The bytes of the longest, as the network sends it.
    pub fn longest(&self) -> usize {
        self.0.iter().map(|t| text_weight(t) + 32).max().unwrap_or(0)
    }
}

/// Reads the text argument `name`, a string or a component, and fills it in
/// for each reader (scores, selectors and NBT). `most` is how long it may
/// be as JSON.
pub fn texts(ctx: &mut Ctx, args: &Args, name: &str, readers: &[usize], most: usize) -> Result<Texts, OpError> {
    let v = args.get(name).ok_or_else(|| format!("\"{name}\" must be text or a text component"))?;
    let too_long = || OpError::Message(format!("\"{name}\" is longer than {} KiB", most >> 10));
    let given = weight(v);
    if given > most + 64 {
        return Err(too_long());
    }
    let spawn: IVec3 = ctx.view()?.spawn;
    ctx.charge(40 * given as u64)?;
    let read = ctx.server()?.mod_text(v)?;
    let each: Vec<Option<usize>> = match readers {
        [first, rest @ ..] if read.differs && !rest.is_empty() => {
            std::iter::once(first).chain(rest).map(|i| Some(*i)).collect()
        }
        _ => vec![readers.first().copied()],
    };
    let mut out = Vec::with_capacity(each.len());
    for reader in each {
        let limits = TextLimits { tests: limits::TEXT_TESTS, reads: limits::TEXT_READS, bytes: 4 * most };
        let (text, work) = ctx.server()?.resolve_mod_text(&read, reader, spawn, &limits);
        let TextWork { tests, reads } = work;
        ctx.charge(tests * limits::SELECTOR_TEST_FUEL + reads * limits::READ_FUEL)?;
        let text = text.map_err(|e| format!("\"{name}\": {e}"))?;
        // A selector's names each carry the player's UUID.
        ctx.charge(10 * text.len() as u64 + limits::PART_FUEL * text.spans().count() as u64)?;
        // The first is quick to find and never more than the second.
        if text_weight(&text) > most || crate::text::encode(&text).len() > most {
            return Err(too_long());
        }
        out.push(text);
    }
    Ok(Texts(out))
}

/// The bytes of a text's words and of what its styles carry: at most what
/// its JSON has, however often a translation repeats a part of it.
fn text_weight(t: &Text) -> usize {
    let mut n = 0usize;
    for s in t.spans() {
        n += s.text.len();
        n += s.style.insertion.as_ref().map_or(0, |i| i.len());
        n += s.style.font.as_ref().map_or(0, |f| f.len());
        n += s.style.click.as_deref().map_or(0, |c| match c {
            ClickEvent::OpenUrl(s)
            | ClickEvent::RunCommand(s)
            | ClickEvent::SuggestCommand(s)
            | ClickEvent::CopyToClipboard(s) => s.len(),
            // Written out again, not copied as it is.
            ClickEvent::ShowDialog(s) => s.len() / 2,
            ClickEvent::Custom(id, payload) => id.len() + payload.as_ref().map_or(0, String::len),
            ClickEvent::ChangePage(_) => 0,
            // Only the game's own lines have one; no mod reads the path.
            ClickEvent::OpenFile(_) => 0,
        });
        n += s.style.hover.as_deref().map_or(0, |h| match h {
            HoverEvent::ShowText(t) => text_weight(t),
            HoverEvent::ShowItem { id, .. } => id.len(),
            HoverEvent::ShowEntity { name, .. } => name.as_ref().map_or(0, text_weight),
        });
        if n > limits::MESSAGE_BYTES {
            break;
        }
    }
    n
}

/// An item a mod gave ([`values::read_item`]).
pub fn item(ctx: &mut Ctx, v: &Value) -> Result<Option<Stack>, OpError> {
    ctx.charge(limits::ITEM_FUEL + 50 * weight(v) as u64)?;
    Ok(values::read_item(v)?)
}

/// An item for a reply. `size` counts the reply's bytes so far, so a list
/// of large items ends in an error before it is all built.
pub fn item_json(ctx: &mut Ctx, stack: Option<&Stack>, size: &mut usize) -> OpResult {
    if stack.is_none() {
        *size += 5;
        return Ok(Value::Null);
    }
    ctx.charge(limits::ITEM_FUEL)?;
    let v = values::item_json(stack);
    let bytes = weight(&v);
    ctx.charge(20 * bytes as u64)?;
    *size += bytes;
    if *size > limits::MESSAGE_BYTES {
        return Err("the items are too large for one reply; ask for fewer slots".into());
    }
    Ok(v)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text;

    #[test]
    fn a_texts_weight_is_never_more_than_its_json() {
        for v in [
            json!("plain"),
            json!({"text": "a", "color": "red", "click_event": {"action": "run_command", "command": "/say hi"}}),
            json!({"text": "b", "insertion": "xyz", "hover_event": {"action": "show_text", "value": {"text": "over", "bold": true}}}),
            json!({"text": "c", "click_event": {"action": "custom", "id": "a:b", "payload": "{n:1}"}, "font": "minecraft:alt"}),
            json!({"text": "d", "click_event": {"action": "show_dialog", "dialog":
                {"type": "minecraft:notice", "title": "Hello"}}}),
            json!(["e", {"keybind": "key.jump"}, {"text": "\"quoted\"\n", "italic": true}]),
        ] {
            let t = text::from_json(&v).unwrap();
            assert!(text_weight(&t) <= text::encode(&t).len(), "{v}");
            assert!(text_weight(&t) > 0, "{v}");
        }
    }

    #[test]
    fn a_values_weight_is_about_its_length() {
        let v = json!({"id": "minecraft:stone", "count": 3, "components": {"minecraft:lore": ["a", "b"]}});
        let (about, exact) = (weight(&v), v.to_string().len());
        assert!(about.abs_diff(exact) < exact / 3, "{about} for {exact}");
    }
}
