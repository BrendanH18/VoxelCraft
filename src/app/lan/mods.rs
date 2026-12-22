//! v1.13 Track 11: mods over the network, on the game's side: which mods it
//! tells the other side, and the messages between the halves of a mod
//! ([`voxelcraft::mods::ops::net`]). A guest's messages go through its
//! [`Peer`]; those of the host and of split-screen players never leave the
//! game. Without mods each step is one check.

use super::*;
use std::collections::HashMap;
use voxelcraft::lan::mods::{ModList, channel_mod};
use voxelcraft::mods::events::player_uuid;
use voxelcraft::mods::guests::Acting;
use voxelcraft::mods::ops::net::{self, Client};
use voxelcraft::mods::{Mods, Side, limits};

/// The `message` event, for a mod whose other half runs in this game too.
fn hand_over(to: &Mods, player: &str, m: &net::Sent) {
    let Some(id) = channel_mod(&m.channel) else { return };
    to.post_message(id, || {
        let data: Value = serde_json::from_str(&m.data).unwrap_or_default();
        json!({"player": player, "channel": m.channel, "data": data})
    });
}

/// Sends a mod's message, unless the other side is far behind: then the
/// world's own packets go first.
fn send(connection: &mut Connection, m: net::Sent) -> std::io::Result<()> {
    if connection.queued_bytes() > limits::NET_WAITING_BYTES {
        return Ok(());
    }
    connection.send(Packet::ModMessage { channel: m.channel, data: String::from(&*m.data) })
}

impl Game {
    /// While the answer lives, what happens is this guest's doing
    /// ([`voxelcraft::mods::guests`]).
    pub(super) fn mods_act_for(&self, peer: &Peer) -> Acting {
        let mods = &self.mods.server;
        let name = peer.profile.as_ref().filter(|_| mods.is_on());
        mods.acting(name.and_then(|name| self.online_bots().find(|(n, _)| *n == name)).map(|(_, b)| b.id))
    }

    /// Tells a guest whose line was refused because they do too much, once a
    /// second at most.
    pub(super) fn tell_too_much(&self, peer: &mut Peer) {
        if self.mods.server.was_too_much() && peer.slowed.is_none_or(|at| at.elapsed() >= Duration::from_secs(1)) {
            peer.slowed = Some(Instant::now());
            peer.chat_text(&crate::app::mods::red("You're doing too much at once; try again soon"));
        }
    }

    /// What this host tells guests, status pings and the LAN about its
    /// mods.
    pub(in crate::app) fn hosted_mods(&self) -> ModList {
        ModList::of(&self.mods.installed, Side::Server, self.mods.server.is_on())
    }

    /// Notes whose games run which mods' client code, for `net`.
    pub(in crate::app) fn see_mod_clients(&mut self) {
        if !self.mods.server.is_on() {
            return;
        }
        let host = self.has_host().then_some(self.lan.profile.as_str());
        let here = host.into_iter().chain(self.pads.names()).map(|n| (n, &self.mods.local));
        let guests = self.lan.peers.iter().filter_map(|p| Some((p.profile.as_deref()?, &p.mods)));
        let now: Vec<_> = here.chain(guests).collect();
        let known = &self.mods.clients;
        let same = known.len() == now.len()
            && known.iter().zip(&now).all(|(c, (name, mods))| c.name == *name && Arc::ptr_eq(&c.mods, mods));
        if !same {
            let client = |(name, mods): (&str, &Arc<_>)| Client {
                uuid: player_uuid(name),
                name: name.to_owned(),
                mods: Arc::clone(mods),
            };
            self.mods.clients = Arc::new(now.into_iter().map(client).collect());
        }
    }

    /// Hands on what the mods' server code sent.
    pub(in crate::app) fn send_mod_messages(&mut self) {
        if !self.mods.server.is_on() {
            return;
        }
        let messages = net::take(&self.mods.server);
        if messages.is_empty() {
            return;
        }
        let mut guests: HashMap<&str, &mut Connection> = HashMap::new();
        for peer in &mut self.lan.peers {
            if let Some(name) = &peer.profile {
                guests.insert(name, &mut peer.connection);
            }
        }
        for m in messages {
            if let Some(connection) = guests.get_mut(m.player.as_str()) {
                // A connection that failed ends at the next poll.
                let _ = send(connection, m);
            } else {
                hand_over(&self.mods.client, &player_uuid(&m.player), &m);
            }
        }
    }

    /// Tells the mods' client code whom it can reach.
    pub(in crate::app) fn link_client_mods(&mut self) {
        let mut players = vec![player_uuid(&self.lan.profile)];
        match &self.lan.client {
            Some(c) => {
                let theirs = c.host_mods().filter(|_| self.lan.welcomed);
                net::link(&self.mods.client, &players, |id| {
                    theirs.is_some_and(|l| l.mods().iter().any(|m| m.code && m.id == id))
                });
            }
            None => {
                players.extend(self.pads.names().map(player_uuid));
                net::link(&self.mods.client, &players, |id| self.mods.server.has(id));
            }
        }
    }

    /// Hands on what the mods' client code sent.
    pub(in crate::app) fn send_client_mod_messages(&mut self) {
        for m in net::take(&self.mods.client) {
            match &mut self.lan.client {
                Some(connection) => {
                    if let Err(e) = send(connection, m) {
                        self.lan.lost = Some(format!("Connection lost: {e}"));
                        return;
                    }
                }
                None => hand_over(&self.mods.server, &m.player, &m),
            }
        }
    }

    /// A message from a guest's game. The host says who it is from.
    pub(super) fn guest_mod_message(&mut self, peer: &mut Peer, channel: &str, data: &str) {
        if let Some(name) = &peer.profile {
            peer.inbox.receive(&self.mods.server, name, &player_uuid(name), channel, data);
        }
    }

    /// A message from the host, for this guest's own mods.
    pub(super) fn host_mod_message(&mut self, channel: &str, data: &str) {
        let player = player_uuid(&self.lan.profile);
        self.mods.inbox.receive(&self.mods.client, "the server", &player, channel, data);
    }
}
