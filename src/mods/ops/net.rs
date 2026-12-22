//! `net`: messages between the two halves of a mod, and what bounds them.
//!
//! A message goes from server code to the client code of some players' games
//! or from client code to the server. An operation only puts it in the mod's
//! [`Net`]; the game takes it out after the mods ran ([`take`]) and hands it
//! on: over the network ([`Packet::ModMessage`](crate::lan::Packet)), or
//! straight to the other half when that runs in the same game (the host's,
//! and split-screen players'). There it passes an [`Inbox`] and becomes a
//! `message` event for that mod alone.
//!
//! Nobody can flood anybody: a mod's messages to one player and from one
//! player are counted by [`Budget`]s on both sides, and
//! [`Mods::deliver`](crate::mods::Mods::deliver) drops a message for a mod
//! that is low on fuel. What is dropped is dropped, with one line in the log.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

use super::prelude::*;
use crate::lan::mods::channel_mod;
use crate::mods::{Mods, Side, limits};

pub static GROUP: Group = Group { name: "net", ops: &[op("send", send).both(), op("has", has).both()] };

/// A player's game, as server code sees it ([`View::clients`](super::View)).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Client {
    pub uuid: String,
    pub name: String,
    /// The mods whose client code runs there.
    pub mods: Arc<BTreeSet<String>>,
}

/// A message on its way out of a mod.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    /// From server code, the name of the player whose game gets it. From
    /// client code, the UUID of the player who sends it.
    pub player: String,
    pub channel: String,
    /// JSON.
    pub data: Arc<str>,
}

/// What `net` keeps for a mod while it runs.
#[derive(Default)]
struct Net {
    out: Vec<Sent>,
    budgets: Budgets,
    warned: bool,
    link: Link,
}

/// What client code can reach.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Link {
    /// The UUIDs of the players at this computer, its own first.
    players: Arc<[String]>,
    /// The server has the mod's other half.
    server: bool,
}

/// How much a mod may still send one player, or get from one.
#[derive(Clone, Copy, Debug)]
struct Budget {
    messages: u32,
    bytes: u32,
    tick: u64,
}

/// Ticks after which a budget nobody used is full again.
const FULL_AFTER: u64 = {
    let messages = limits::NET_MESSAGES.div_ceil(limits::NET_MESSAGES_PER_TICK);
    let bytes = limits::NET_BYTES_AT_ONCE.div_ceil(limits::NET_BYTES_PER_TICK);
    if messages > bytes { messages as u64 } else { bytes as u64 }
};

/// A budget for each player or mod named.
#[derive(Debug, Default)]
struct Budgets {
    of: BTreeMap<String, Budget>,
    pruned: u64,
}

impl Budgets {
    /// Takes one message of `bytes` out of `key`'s budget, or says there is
    /// no room. `room` 2 is for the side that receives: it gets what was
    /// sent over some ticks at once when the network stalls.
    fn take(&mut self, key: &str, tick: u64, bytes: usize, room: u32) -> bool {
        // Bounds the map: a full budget needs no entry.
        if self.pruned != tick {
            self.pruned = tick;
            self.of.retain(|_, b| tick.saturating_sub(b.tick) < FULL_AFTER * u64::from(room));
        }
        let (most, most_bytes) = (limits::NET_MESSAGES * room, limits::NET_BYTES_AT_ONCE * room);
        let full = Budget { messages: most, bytes: most_bytes, tick };
        let b = match self.of.get_mut(key) {
            Some(b) => b,
            None => self.of.entry(key.to_owned()).or_insert(full),
        };
        let ticks = u32::try_from(tick.saturating_sub(b.tick)).unwrap_or(u32::MAX);
        b.messages = b.messages.saturating_add(ticks.saturating_mul(limits::NET_MESSAGES_PER_TICK)).min(most);
        b.bytes = b.bytes.saturating_add(ticks.saturating_mul(limits::NET_BYTES_PER_TICK)).min(most_bytes);
        b.tick = tick;
        let bytes = u32::try_from(bytes).unwrap_or(u32::MAX);
        if b.messages == 0 || b.bytes < bytes {
            return false;
        }
        b.messages -= 1;
        b.bytes -= bytes;
        true
    }
}

/// `net.send {channel, data, to?}` from server code: to the player `to`, to a
/// list of them, or to everyone. `net.send {channel, data, player?}` from
/// client code: to the server, as this computer's player or the split-screen
/// player named. Returns how many games it went to.
fn send(ctx: &mut Ctx, args: &Args) -> OpResult {
    let channel = args.str("channel")?;
    if channel_mod(channel) != Some(ctx.me.id()) {
        return Err(format!(
            "\"channel\" must be \"{}:name\", with a name of 1 to {} of a-z, 0-9, _, -, . and /",
            ctx.me.id(),
            limits::NET_CHANNEL_CHARS
        )
        .into());
    }
    let data = args.get("data").map_or_else(|| "null".to_owned(), Value::to_string);
    if data.len() > limits::NET_BYTES {
        return Err(format!("\"data\" is longer than {} KiB", limits::NET_BYTES >> 10).into());
    }
    match ctx.me.side() {
        Side::Server => send_to_players(ctx, args, channel, data.into()),
        Side::Client => send_to_server(ctx, args, channel, data.into()),
    }
}

fn send_to_players(ctx: &mut Ctx, args: &Args, channel: &str, data: Arc<str>) -> OpResult {
    if args.get("player").is_some() {
        return Err("\"player\" is for client code; server code says \"to\"".into());
    }
    let to: Option<BTreeSet<String>> = match args.get("to") {
        None => None,
        Some(Value::String(one)) => Some([one.to_ascii_lowercase()].into()),
        Some(Value::Array(_)) => Some(args.strs("to")?.into_iter().map(str::to_ascii_lowercase).collect()),
        Some(_) => return Err("\"to\" must be a player's UUID or a list of them".into()),
    };
    let clients = ctx.view()?.clients.clone();
    ctx.charge(100 * (clients.len() + to.as_ref().map_or(0, BTreeSet::len)) as u64)?;
    let mut count = 0;
    for client in clients.iter() {
        if !client.mods.contains(ctx.me.id()) || to.as_ref().is_some_and(|to| !to.contains(&client.uuid)) {
            continue;
        }
        // A copy into the player's connection.
        ctx.charge(1_000 + data.len() as u64 / 4)?;
        count += u32::from(put(ctx, &client.uuid, &client.name, channel, &data));
    }
    Ok(json!(count))
}

fn send_to_server(ctx: &mut Ctx, args: &Args, channel: &str, data: Arc<str>) -> OpResult {
    if args.get("to").is_some() {
        return Err("\"to\" is for server code; client code sends to the server".into());
    }
    let link = ctx.me.ext.get::<Net>().link.clone();
    let player = match args.opt_str("player")? {
        None => link.players.first(),
        Some(p) => {
            let found = link.players.iter().find(|q| q.eq_ignore_ascii_case(p));
            Some(found.ok_or("\"player\" isn't a player at this computer")?)
        }
    };
    let Some(player) = player.filter(|_| link.server) else { return Ok(json!(0)) };
    ctx.charge(1_000 + data.len() as u64 / 4)?;
    Ok(json!(u32::from(put(ctx, player, player, channel, &data))))
}

/// Puts a message out, unless `key`'s budget is used up.
fn put(ctx: &mut Ctx, key: &str, player: &str, channel: &str, data: &Arc<str>) -> bool {
    let tick = ctx.tick();
    let net = ctx.me.ext.get::<Net>();
    if net.budgets.take(key, tick, data.len(), 1) {
        net.out.push(Sent { player: player.to_owned(), channel: channel.to_owned(), data: data.clone() });
        return true;
    }
    if !std::mem::replace(&mut net.warned, true) {
        let id = ctx.me.id();
        log::warn!(target: "voxelcraft::mods", "mod {id} sends too many messages; some are dropped");
    }
    false
}

/// `net.has {player}` in server code: whether that player's game runs the
/// mod's client code. `net.has {}` in client code: whether the server runs
/// its server code.
fn has(ctx: &mut Ctx, args: &Args) -> OpResult {
    if ctx.me.side() == Side::Client {
        return Ok(json!(ctx.me.ext.get::<Net>().link.server));
    }
    let player = args.str("player")?;
    let clients = ctx.view()?.clients.clone();
    ctx.charge(20 * clients.len() as u64)?;
    let found = clients.iter().find(|c| c.uuid.eq_ignore_ascii_case(player));
    Ok(json!(found.is_some_and(|c| c.mods.contains(ctx.me.id()))))
}

/// Takes what the mods want sent, in load order.
pub fn take(mods: &Mods) -> Vec<Sent> {
    let mut out = Vec::new();
    mods.each_me(|me| {
        if me.ext.peek::<Net>().is_some_and(|n| !n.out.is_empty()) {
            out.append(&mut me.ext.get::<Net>().out);
        }
    });
    out
}

/// Tells client code who is at this computer, by UUID and its own player
/// first, and which mods the server has the other half of.
pub fn link(mods: &Mods, players: &[String], server: impl Fn(&str) -> bool) {
    let mut shared: Option<Arc<[String]>> = None;
    mods.each_me(|me| {
        let server = server(me.id());
        let link = &mut me.ext.get::<Net>().link;
        link.server = server;
        if *link.players != *players {
            link.players = shared.get_or_insert_with(|| players.into()).clone();
        }
    });
}

/// Where messages from one player (or from the server) come in. They are
/// untrusted: whatever one holds, the worst that happens is that it is
/// dropped.
#[derive(Debug, Default)]
pub struct Inbox {
    budgets: Budgets,
    warned: bool,
    since: Option<Instant>,
}

impl Inbox {
    /// Hands a message to its mod. `player` is the UUID the event names: on
    /// the server who sent it, on a client whom it is for. `who` is for the
    /// log.
    pub fn receive(&mut self, mods: &Mods, who: &str, player: &str, channel: &str, data: &str) {
        // Real time: when this side's ticks are slow, the other's aren't.
        let since = *self.since.get_or_insert_with(Instant::now);
        let tick = (since.elapsed().as_millis() / 50) as u64;
        self.receive_at(tick, mods, who, player, channel, data);
    }

    fn receive_at(&mut self, tick: u64, mods: &Mods, who: &str, player: &str, channel: &str, data: &str) {
        // Without the mod here it is dropped silently, as the design says.
        let Some(id) = channel_mod(channel).filter(|id| mods.has(id)) else { return };
        let dropped = if data.len() > limits::NET_BYTES || !self.budgets.take(id, tick, data.len(), 2) {
            "too many messages"
        } else if let Ok(data) = serde_json::from_str::<Value>(data) {
            if mods.post_message(id, || json!({"player": player, "channel": channel, "data": data})) {
                return;
            }
            "too many messages at once"
        } else {
            "a message that isn't valid JSON"
        };
        if !std::mem::replace(&mut self.warned, true) {
            log::warn!(target: "voxelcraft::mods", "{who} sent mod {id} {dropped}; such messages are dropped");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_budget_runs_out_and_comes_back_with_the_ticks() {
        let mut b = Budgets::default();
        let taken = |b: &mut Budgets, tick, bytes, room| (0..1_000).filter(|_| b.take("a", tick, bytes, room)).count();
        assert_eq!(taken(&mut b, 5, 10, 1), 64);
        assert_eq!(taken(&mut b, 5, 10, 1), 0);
        assert_eq!(taken(&mut b, 6, 10, 1), 16);
        assert_eq!(taken(&mut b, 8, 10, 1), 32);
        assert_eq!(taken(&mut b, 1_000, 10, 1), 64, "no more is saved up");
        // Another player's is its own.
        assert!(b.take("b", 1_000, 10, 1));
        // Bytes run out first with long messages.
        assert_eq!(taken(&mut b, 2_000, limits::NET_BYTES, 1), 8);
        assert_eq!(taken(&mut b, 2_001, limits::NET_BYTES, 1), 2);
        assert_eq!(taken(&mut b, 3_000, 10, 2), 128, "the receiver takes a burst of twice as many");
        // A clock that jumps back or overflows is no trouble.
        assert!(!b.take("a", 0, usize::MAX, 1));
        assert!(b.take("a", u64::MAX, 1, 1));
    }

    #[test]
    fn budgets_are_forgotten_once_they_are_full() {
        let mut b = Budgets::default();
        for tick in 0..1_000u64 {
            for i in 0..5 {
                assert!(b.take(&format!("{tick}-{i}"), tick, 10, 1));
            }
            assert!(b.of.len() <= 5 * (FULL_AFTER as usize + 1), "{}", b.of.len());
        }
    }
}
