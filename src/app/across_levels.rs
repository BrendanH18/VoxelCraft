//! v1.12 Track 1: the players of every level as one server's, as Java's
//! `PlayerList` holds them ([verification record](../../docs/verification/2026-12-14-v1.12-track-1-players-across-levels.md)).
//!
//! v1.10 gave each LAN guest its own level ([`super::guest_travel`]), but
//! commands, the Tab list and a few tick parts still saw only the players
//! of the level swapped in. Java's server keeps one `PlayerList` beside its
//! levels: `EntitySelector.findPlayers` reads it unless a selector is
//! limited to the source's level (`isWorldLimited`), `/msg` and `/tp` reach
//! any player in it, and every client's Tab list names everyone on it
//! (`ClientboundPlayerInfoUpdatePacket`).
//!
//! Here the commands' view ([`Game::with_command_server`]) lends every
//! online player: those of the level swapped in, of each background level,
//! of the levels [`Game::with_level`] holds aside while it runs another
//! (kept in [`Across::held`] so they stay reachable), and those between
//! levels. Effects for a player's screen or for another level wait in
//! [`Across::deferred`] until the top level, where every level is in place
//! and every guest among the peers.

use std::collections::BTreeMap;

use glam::DVec3;
use voxelcraft::commands::Output;
use voxelcraft::entity::PlayerId;
use voxelcraft::rules::GameMode;

use crate::world::terrain::Dimension;

use super::Game;
use super::agents::Bot;
use super::guest_travel::TripRoute;
use super::levels::Level;

/// What the game keeps for players across levels.
#[derive(Default)]
pub(super) struct Across {
    /// The levels [`Game::with_level`] holds aside while another is swapped
    /// in (the host's first), with their players.
    pub held: Vec<Level>,
    /// A command can open a save during a background tick. Notify the
    /// host when their own level and UI are back in place.
    pub load_notices: Vec<String>,
    /// Command effects for players' screens and for players of other
    /// levels, from a level swapped in: applied at the top level.
    pub deferred: Vec<Output>,
    /// This tick's game time has gone forward (`ServerLevel.tickTime`,
    /// which only the Overworld runs).
    pub time_counted: bool,
    /// On a LAN guest: the host's player list (`Packet::PlayerList`), once
    /// it sends one.
    pub tab: Option<Vec<(String, GameMode)>>,
    /// v1.14 Track 7: the latencies the Tab list shows.
    pub latency: super::tab_list::Latencies,
}

/// Where a player other than the host is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Spot {
    /// In the level swapped in.
    Here,
    /// In background level `i`.
    Level(usize),
    /// In level `i` [`Game::with_level`] holds aside.
    Held(usize),
    /// On trip `i`, between levels.
    Trip(usize),
}

fn by_id(players: &BTreeMap<String, Bot>, id: PlayerId) -> Option<&str> {
    players.iter().find(|(_, b)| b.id == id).map(|(n, _)| n.as_str())
}

impl Game {
    /// Where player `id` (not the host) is, and its name.
    pub(super) fn spot_of(&self, id: PlayerId) -> Option<(Spot, &str)> {
        if let Some(name) = by_id(&self.agents.players, id) {
            return Some((Spot::Here, name));
        }
        for (i, l) in self.levels.iter().enumerate() {
            if let Some(name) = by_id(&l.players, id) {
                return Some((Spot::Level(i), name));
            }
        }
        for (i, l) in self.across.held.iter().enumerate() {
            if let Some(name) = by_id(&l.players, id) {
                return Some((Spot::Held(i), name));
            }
        }
        let trip = self.player_trips.iter().position(|t| t.bot.id == id)?;
        Some((Spot::Trip(trip), self.player_trips[trip].name.as_str()))
    }

    /// Player `id` (not the host), wherever it is.
    pub(super) fn bot_anywhere(&self, id: PlayerId) -> Option<&Bot> {
        let (spot, name) = self.spot_of(id)?;
        match spot {
            Spot::Here => self.agents.players.get(name),
            Spot::Level(i) => self.levels[i].players.get(name),
            Spot::Held(i) => self.across.held[i].players.get(name),
            Spot::Trip(i) => Some(&self.player_trips[i].bot),
        }
    }

    pub(super) fn bot_anywhere_mut(&mut self, id: PlayerId) -> Option<&mut Bot> {
        let (spot, name) = self.spot_of(id)?;
        let name = name.to_owned();
        match spot {
            Spot::Here => self.agents.players.get_mut(&name),
            Spot::Level(i) => self.levels[i].players.get_mut(&name),
            Spot::Held(i) => self.across.held[i].players.get_mut(&name),
            Spot::Trip(i) => Some(&mut self.player_trips[i].bot),
        }
    }

    /// Every player in the game other than the host, wherever it is: those
    /// of the level swapped in, each background level's, those of the
    /// levels held aside, then those between levels.
    pub(super) fn online_bots(&self) -> impl Iterator<Item = (&String, &Bot)> {
        self.agents
            .players
            .iter()
            .chain(self.levels.iter().flat_map(|l| l.players.iter()))
            .chain(self.across.held.iter().flat_map(|l| l.players.iter()))
            .chain(self.player_trips.iter().map(|t| (&t.name, &t.bot)))
            .filter(|(_, b)| b.active)
    }

    /// The server's `PlayerList`: the host (none on a dedicated server),
    /// then every other player in the game by name, each with its game
    /// mode. [`Game::with_command_server`] lends them in this order.
    pub(super) fn player_list(&self) -> Vec<(PlayerId, String, GameMode)> {
        let mut others: Vec<_> = self.online_bots().map(|(n, b)| (b.id, n.clone(), b.agent.session.mode)).collect();
        others.sort_by(|a, b| a.1.cmp(&b.1));
        let host = self.has_host().then(|| (PlayerId::HOST, self.lan.profile.clone(), self.session.mode));
        host.into_iter().chain(others).collect()
    }

    /// Each joined LAN guest's copy of the server's player list (LAN tag
    /// 53), sent as it changes, so its Tab list names the players of
    /// every level.
    pub(super) fn send_player_lists(&mut self) {
        if self.lan.peers.is_empty() {
            return;
        }
        let list: Vec<(String, GameMode)> = self.player_list().into_iter().map(|(_, n, m)| (n, m)).collect();
        let key = {
            use std::hash::{Hash, Hasher};
            let mut h = std::hash::DefaultHasher::new();
            for (name, mode) in &list {
                (name, mode.name()).hash(&mut h);
            }
            h.finish()
        };
        for peer in &mut self.lan.peers {
            peer.send_player_list(&list, key);
        }
    }

    /// `ServerLevel.tick`'s border, then `tickTime`: in the level that
    /// counts the game time, once a tick, the time goes forward and
    /// `/schedule`'s due functions run (`TimerQueue.tick`). That is the
    /// Overworld (`MinecraftServer.createLevels` gives it alone
    /// `tickTime`), whichever level the host is in; with no Overworld
    /// loaded, the host's level.
    pub(super) fn tick_border_and_time(&mut self) {
        crate::simulation::tick_world_border(&mut self.world);
        let counts = self.dimension == Dimension::Overworld
            || (!self.unattended && self.level_index(Dimension::Overworld).is_none());
        if !counts || std::mem::replace(&mut self.across.time_counted, true) {
            return;
        }
        self.world.maps.game_ticks = self.world.maps.game_ticks.wrapping_add(1);
        self.run_scheduled();
    }

    /// The command effects that waited for the top level
    /// ([`Game::applies_in_level`]) and the host's party's trips, once the
    /// levels have ticked.
    pub(super) fn flush_deferred_commands(&mut self) {
        if !self.across.deferred.is_empty() || !self.deferred_travels.is_empty() {
            self.apply_command_outputs();
        }
    }

    /// While a level is swapped in: whether a command's effect can be
    /// made now. Those for the level itself are (what the console prints,
    /// its own players' deaths and trips, the world commands its players,
    /// command blocks and functions ran); what reaches a player's screen
    /// or a player of another level waits for the top level, as does a
    /// world command a guest of the host's level ran in the same poll.
    pub(super) fn applies_in_level(&self, output: &Output) -> bool {
        match output {
            Output::Broadcast(_) | Output::BroadcastText(_) => true,
            Output::World(id, _) | Output::SilentWorld(id, _) => {
                *id == PlayerId::HOST || by_id(&self.agents.players, *id).is_some()
            }
            Output::Hurt(id, _) | Output::Travel(id, ..) => {
                *id != PlayerId::HOST && by_id(&self.agents.players, *id).is_some()
            }
            _ => false,
        }
    }

    /// A player a command killed drops what it carries into its own level.
    pub(super) fn command_death(&mut self, id: PlayerId) {
        if let Some((Spot::Trip(i), _)) = self.spot_of(id) {
            self.rollback_ride(i);
        }
        let keep = self.gamerules.bool("keep_inventory");
        let vanish = self.gamerules.bool("ender_pearls_vanish_on_death");
        let Some((spot, name)) = self.spot_of(id) else { return };
        let name = name.to_owned();
        let (bot, entities) = match spot {
            Spot::Here => (self.agents.players.get_mut(&name), &mut self.mobs.entities),
            Spot::Level(i) => {
                let l = &mut self.levels[i];
                (l.players.get_mut(&name), &mut l.entities)
            }
            Spot::Held(i) => {
                let l = &mut self.across.held[i];
                (l.players.get_mut(&name), &mut l.entities)
            }
            Spot::Trip(i) => {
                // The level it is bound for.
                let to = self.player_trips[i].to;
                let level = if to == self.dimension { None } else { Some(self.open_level(to)) };
                let entities = match level {
                    Some(l) => &mut self.levels[l].entities,
                    None => &mut self.mobs.entities,
                };
                (Some(&mut self.player_trips[i].bot), entities)
            }
        };
        if let Some(bot) = bot {
            bot.agent.died(entities, keep, vanish);
            bot.agent.close_menu(entities);
            if bot.lan_guest {
                self.lan.forget_menu(&name);
            } else {
                self.pads.forget_menu(&name);
            }
        }
    }

    /// A command's trip for a player of another level or between levels,
    /// at the top level: `ServerPlayer.teleport` to `to`. `false` when the
    /// player is in the level swapped in or the host's party.
    pub(super) fn command_trip_elsewhere(&mut self, id: PlayerId, to: Dimension, pos: DVec3) -> bool {
        if id == PlayerId::HOST {
            return false;
        }
        match self.spot_of(id).map(|s| s.0) {
            Some(Spot::Level(i)) => {
                self.with_level(i, |g| g.send_player(id, to, TripRoute::At { pos }));
                true
            }
            Some(Spot::Trip(i)) => {
                let name = self.player_trips[i].name.clone();
                if self.rollback_ride(i) {
                    // A teleport dismounts this player in the original
                    // level. Leave the rest of the party aboard there.
                    self.with_player_level(&name, |g| g.depart_player(&name, to, TripRoute::At { pos }));
                    return true;
                }
                let trip = &mut self.player_trips[i];
                // A player watching the End credits is in no level, and
                // isn't moved (`ServerPlayer.teleport` on a removed player).
                if trip.credits.is_none() {
                    trip.to = to;
                    trip.route = TripRoute::At { pos };
                    trip.bot.dimension = Some(to);
                    trip.bot.agent.session.player.pos = pos;
                    trip.bot.agent.previous_pos = pos;
                }
                true
            }
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use voxelcraft::agent::Agent;
    use voxelcraft::lan::{Connection, Packet};

    use super::*;
    use crate::app::guest_travel::Place;
    use crate::app::server::tests::{join_player as join, open_test_server as open_server};

    /// Polls until `client` gets a packet `want` accepts.
    #[track_caller]
    fn wait_for<T>(game: &mut Game, client: &mut Connection, mut want: impl FnMut(Packet) -> Option<T>) -> T {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            game.poll_lan();
            client.flush().unwrap();
            for packet in client.poll().unwrap() {
                if let Some(found) = want(packet) {
                    return found;
                }
            }
            assert!(Instant::now() < deadline, "the client gets what it waits for");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// v1.14 Track 7: a guest's round trip reaches its line of everyone's
    /// Tab list (LAN tag 37), and a number it wasn't sent does nothing.
    #[test]
    fn a_guests_latency_reaches_the_tab_list() {
        use voxelcraft::lan::latency::{RoundTrip, SEND_TICKS};
        let (mut game, dir) = open_server("latency");
        let mut alex = join(&mut game, "Alex");
        game.send_lan_state();
        let list = wait_for(&mut game, &mut alex, |p| match p {
            Packet::Latencies(list) => Some(list),
            _ => None,
        });
        assert!(list.is_empty(), "nothing is measured yet: {list:?}");
        // As if Alex had joined 15 seconds ago.
        game.lan.peers[0].round_trip = Some(RoundTrip::new(Instant::now() - Duration::from_secs(15)));
        game.send_lan_state();
        let id = wait_for(&mut game, &mut alex, |p| match p {
            Packet::KeepAlive(id) => Some(id),
            _ => None,
        });
        // As if that had been 800 ms ago.
        let sent = Instant::now() - Duration::from_millis(800);
        let mut trip = RoundTrip::new(sent - Duration::from_secs(15));
        assert_eq!(trip.due(sent), Some(id));
        game.lan.peers[0].round_trip = Some(trip);
        alex.send(Packet::KeepAlive(id + 1)).unwrap();
        alex.send(Packet::KeepAlive(id)).unwrap();
        alex.flush().unwrap();
        let latency = |game: &Game| game.lan.peers[0].round_trip.as_ref().unwrap().latency();
        while latency(&game) == 0 {
            game.poll_lan();
            assert!(sent.elapsed() < Duration::from_secs(20), "the host hears it");
        }
        let measured = latency(&game);
        assert!((200..=sent.elapsed().as_millis() as u32 / 4 + 1).contains(&measured), "{measured}");
        // Everyone hears of it within 600 ticks.
        for _ in 0..=SEND_TICKS {
            game.tick_latency();
        }
        assert_eq!(game.tab_entries()[0].latency, measured);
        let list = wait_for(&mut game, &mut alex, |p| match p {
            Packet::Latencies(list) => Some(list),
            _ => None,
        });
        assert_eq!(list, [("Alex".to_string(), measured)]);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    fn chat(packet: Packet) -> Option<String> {
        match packet {
            Packet::Chat(line) => Some(line),
            Packet::StyledChat(json) => Some(voxelcraft::text::decode(&json).into_string()),
            _ => None,
        }
    }

    fn console(game: &mut Game, line: &str) -> Vec<String> {
        game.run_console_command(line).iter().map(|t| t.to_string()).collect()
    }

    fn trip_of<'a>(game: &'a Game, name: &str) -> &'a super::super::guest_travel::PlayerTrip {
        game.player_trips.iter().find(|t| t.name == name).unwrap_or_else(|| panic!("{name} is between levels"))
    }

    /// Alex plays in the Nether, Bo in the Overworld: commands, chat and the
    /// Tab list reach each from the other's level and from the console.
    #[test]
    fn guests_in_two_levels_reach_each_other() {
        let (mut game, dir) = open_server("across-levels");
        game.agents.insert("Alex".into(), Agent::new(game.session.player.pos));
        game.agents.players.get_mut("Alex").unwrap().dimension = Some(Dimension::Nether);
        let mut alex = join(&mut game, "Alex");
        let mut bo = join(&mut game, "Bo");
        let Some(Place::Level(nether)) = game.place_of("Alex") else { panic!("Alex is in the Nether") };
        assert_eq!(game.levels[nether].dimension, Dimension::Nether);
        assert_eq!(game.place_of("Bo"), Some(Place::Here));
        assert_eq!(game.command_players(), ["Alex", "Bo"]);

        // Every guest's Tab list names both (LAN tag 53).
        game.send_lan_state();
        let list = wait_for(&mut game, &mut bo, |p| match p {
            Packet::PlayerList(list) => Some(list),
            _ => None,
        });
        assert_eq!(list.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>(), ["Alex", "Bo"]);

        // `/msg` both ways, from each guest's own level.
        alex.send(Packet::Command("/msg Bo from the Nether".into())).unwrap();
        alex.flush().unwrap();
        let line = wait_for(&mut game, &mut bo, |p| chat(p).filter(|l| l.contains("from the Nether")));
        assert_eq!(line, "Alex whispers to you: from the Nether");
        bo.send(Packet::Command("/w Alex from the Overworld".into())).unwrap();
        bo.flush().unwrap();
        let line = wait_for(&mut game, &mut alex, |p| chat(p).filter(|l| l.contains("from the Overworld")));
        assert_eq!(line, "Bo whispers to you: from the Overworld");

        // The console's selectors read the whole list; `distance` keeps to
        // the console's level, the Overworld.
        assert_eq!(console(&mut game, "execute if entity @a"), ["Test passed. Count: 2"]);
        assert_eq!(console(&mut game, "execute if entity @a[distance=0..]"), ["Test passed. Count: 1"]);
        console(&mut game, "give Alex minecraft:diamond 2");
        assert_eq!(console(&mut game, "clear Alex diamond 0"), ["Found 2 matching item(s) on player Alex"]);

        // A guest's own command, from the Nether, sends Bo there.
        console(&mut game, "op Alex");
        let alex_pos = game.levels[nether].players["Alex"].agent.session.player.pos;
        alex.send(Packet::Command("/tp Bo @s".into())).unwrap();
        alex.flush().unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        while game.place_of("Bo") == Some(Place::Here) {
            game.poll_lan();
            assert!(Instant::now() < deadline, "Bo leaves");
            std::thread::sleep(Duration::from_millis(5));
        }
        let trip = trip_of(&game, "Bo");
        assert_eq!((trip.to, trip.route), (Dimension::Nether, TripRoute::At { pos: alex_pos }));
        // On its way, the console sends it on to the End instead.
        console(&mut game, "execute in the_end run tp Bo 0 80 0");
        let trip = trip_of(&game, "Bo");
        assert_eq!((trip.to, trip.route), (Dimension::End, TripRoute::At { pos: DVec3::new(0.5, 80.0, 0.5) }));
        // And the console sends Alex out of the Nether to the Overworld.
        console(&mut game, "execute in overworld run tp Alex 4 90 4");
        let trip = trip_of(&game, "Alex");
        assert_eq!((trip.to, trip.route), (Dimension::Overworld, TripRoute::At { pos: DVec3::new(4.5, 90.0, 4.5) }));
        drop((alex, bo, game));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A world command an operator runs in the Nether answers it there and
    /// tells the operators of the Overworld (`broadcastToAdmins`), though
    /// the other guests are out of the peers while its packets run.
    #[test]
    fn a_world_command_in_another_level_reaches_its_caller_and_the_operators() {
        let (mut game, dir) = open_server("across-world-command");
        game.agents.insert("Alex".into(), Agent::new(game.session.player.pos));
        game.agents.players.get_mut("Alex").unwrap().dimension = Some(Dimension::Nether);
        let mut alex = join(&mut game, "Alex");
        let mut bo = join(&mut game, "Bo");
        assert!(matches!(game.place_of("Alex"), Some(Place::Level(_))));
        console(&mut game, "op Alex");
        console(&mut game, "op Bo");
        // The tick tells each player it is an operator.
        game.tick();
        alex.send(Packet::Command("/time set day".into())).unwrap();
        // Both read what the host sends, so neither falls behind; the wait
        // ends before the host's 15 s read timeout drops a quiet guest.
        let (mut told, mut informed) = (None, None);
        let deadline = Instant::now() + Duration::from_secs(10);
        while told.is_none() || informed.is_none() {
            game.poll_lan();
            for (client, heard) in [(&mut alex, &mut told), (&mut bo, &mut informed)] {
                client.flush().unwrap();
                let line = client.poll().unwrap().into_iter().find_map(|p| chat(p).filter(|l| l.contains("time")));
                if heard.is_none() {
                    *heard = line;
                }
            }
            assert!(Instant::now() < deadline, "both hear of the change");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(told.as_deref(), Some("Set time to 1000"));
        assert_eq!(informed.as_deref(), Some("[Alex: Set time to 1000]"));
        drop((alex, bo, game));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A guest of the host's level runs `/time` in the poll an End guest's
    /// packet runs in: the command waits for the Overworld, whose clock it
    /// sets, rather than running in the End's turn.
    #[test]
    fn a_world_command_runs_in_its_callers_level() {
        let (mut game, dir) = open_server("across-world-level");
        game.agents.insert("Alex".into(), Agent::new(game.session.player.pos));
        game.agents.players.get_mut("Alex").unwrap().dimension = Some(Dimension::End);
        // Bo first among the peers, so its command waits while Alex's runs.
        let mut bo = join(&mut game, "Bo");
        let mut alex = join(&mut game, "Alex");
        assert!(matches!(game.place_of("Alex"), Some(Place::Level(_))));
        console(&mut game, "op Alex");
        console(&mut game, "op Bo");
        game.tick();
        bo.send(Packet::Command("/time set 1234".into())).unwrap();
        alex.send(Packet::Chat("hi".into())).unwrap();
        bo.flush().unwrap();
        alex.flush().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let (mut told, mut informed) = (None, None);
        let deadline = Instant::now() + Duration::from_secs(10);
        while told.is_none() || informed.is_none() {
            game.poll_lan();
            for (client, heard) in [(&mut bo, &mut told), (&mut alex, &mut informed)] {
                client.flush().unwrap();
                let line = client.poll().unwrap().into_iter().find_map(|p| chat(p).filter(|l| l.contains("time")));
                if heard.is_none() {
                    *heard = line;
                }
            }
            assert!(Instant::now() < deadline, "both hear of the change");
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(told.as_deref(), Some("Set time to 1234"));
        assert_eq!(informed.as_deref(), Some("[Bo: Set time to 1234]"));
        assert_eq!((game.day_time * 24_000.0).round() as i64, 1234, "the Overworld's clock");
        drop((alex, bo, game));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A background level's guests are the ones its raids and block cues
    /// serve: their omens and heroes tick there (never the host's), and
    /// they hear its dispensers.
    #[test]
    fn a_background_levels_guests_get_its_raid_and_block_ticks() {
        let (mut game, dir) = open_server("across-ticks");
        game.agents.insert("Alex".into(), Agent::new(game.session.player.pos));
        game.agents.players.get_mut("Alex").unwrap().dimension = Some(Dimension::Nether);
        let alex = join(&mut game, "Alex");
        let Some(Place::Level(nether)) = game.place_of("Alex") else { panic!("Alex is in the Nether") };
        let id = game.levels[nether].players["Alex"].id;
        console(&mut game, "effect give Alex minecraft:hero_of_the_village 100");
        game.tick();
        game.send_lan_state();
        assert_eq!(game.levels[nether].entities.raids.heroes, [(id, 0)]);
        // A dispenser's click in the Nether goes to the guests there.
        let at = game.levels[nether].players["Alex"].agent.session.player.pos.floor().as_ivec3();
        game.levels[nether].world.block_cue_sound(at, voxelcraft::event_cues::Cue::DispenserDispense);
        game.tick();
        let centre = at.as_dvec3() + DVec3::splat(0.5);
        let heard = game.levels[nether].tap.as_ref().is_some_and(|tap| tap.iter().any(|t| t.1 == Some(centre)));
        assert!(heard, "the guest in the Nether hears its dispenser");
        drop((alex, game));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// v1.14 Track 3: `ServerPlayer.isFallDamageResettingPortal`: an End
    /// portal forgets a guest's fall and `/tp` to another level keeps it.
    /// Either way the next move is measured from where they arrive.
    #[test]
    fn a_guests_fall_ends_at_an_end_portal_and_not_with_a_teleport() {
        use crate::app::guest_travel::TripRoute;
        use crate::app::portal_travel::Route;
        use voxelcraft::simulation::survival::Env;
        let (mut game, dir) = open_server("across-falls");
        let alex = join(&mut game, "Alex");
        let end = game.open_level(Dimension::End);
        let platform = glam::IVec3::new(100, 49, 0);
        let deadline = Instant::now() + Duration::from_secs(60);
        while !game.with_level(end, |g| {
            g.hold_ground(platform, 32);
            // The columns the trip asks for lie between those of the wide look.
            g.ground_loaded(platform, 32) && g.ground_loaded(platform, 2)
        }) {
            game.tick();
            assert!(Instant::now() < deadline, "the End loads");
            std::thread::sleep(Duration::from_millis(5));
        }
        for (route, kept) in [
            (TripRoute::Portal(Route::EndSpawn { vel: DVec3::ZERO }), 0.0),
            (TripRoute::At { pos: DVec3::new(100.5, 60.0, 0.5) }, 9.0),
        ] {
            if game.place_of("Alex") != Some(Place::Here) {
                game.bring_home("Alex");
            }
            let bot = game.agents.players.get_mut("Alex").unwrap();
            bot.dimension = None;
            let vitals = &mut bot.agent.session.vitals;
            vitals.arrive_at(99.0);
            vitals.tick(0.05, &Env { y: 90.0, ..Env::default() }, false);
            assert_eq!(vitals.fall_distance(90.0), 9.0);
            // The ground is there, so the trip takes no tick of its own.
            game.depart_player("Alex", Dimension::End, route);
            game.resolve_player_trips();
            assert!(game.player_trips.is_empty(), "Alex arrives at once");
            let Some(Place::Level(end)) = game.place_of("Alex") else { panic!("Alex is in the End") };
            let s = &game.levels[end].players["Alex"].agent.session;
            let y = s.player.pos.y;
            assert_eq!((s.vitals.fall_distance(y), s.vitals.fall_distance(y - 2.0)), (kept, kept + 2.0));
        }
        drop((alex, game));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// `ServerLevel.tickTime` runs in the Overworld alone: with the Nether
    /// swapped in and the Overworld in the background, the game time goes
    /// forward once a tick and `/schedule` runs once, from the Overworld's
    /// tick.
    #[test]
    fn the_overworld_counts_the_time_from_the_background() {
        let (mut game, dir) = open_server("across-clock");
        let i = game.open_level(Dimension::Nether);
        let mut level = game.levels.remove(i);
        game.swap_level(&mut level);
        game.levels.insert(i, level);
        assert_eq!((game.dimension, game.levels[i].dimension), (Dimension::Nether, Dimension::Overworld));
        game.functions.replace_library(voxelcraft::commands::function::FunctionLibrary::from_sources(
            [("t:mark".to_string(), "scoreboard players add #ran n 1".to_string())],
            Vec::<(String, String)>::new(),
        ));
        console(&mut game, "scoreboard objectives add n dummy");
        let start = game.world.maps.game_ticks;
        assert_eq!(
            console(&mut game, "schedule function t:mark 2t"),
            [format!("Scheduled function 't:mark' in 2 tick(s) at gametime {}", start + 2)]
        );
        let ran = |g: &Game| g.scoreboard.score("#ran", "n").map(|s| s.value);
        game.tick();
        assert_eq!((game.world.maps.game_ticks, ran(&game)), (start + 1, None));
        game.tick();
        assert_eq!((game.world.maps.game_ticks, ran(&game)), (start + 2, Some(1)));
        for _ in 0..3 {
            game.tick();
        }
        assert_eq!((game.world.maps.game_ticks, ran(&game)), (start + 5, Some(1)));
        drop(game);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
