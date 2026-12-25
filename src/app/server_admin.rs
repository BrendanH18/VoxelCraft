//! v1.11 Track 2: the operator commands of Java 26.4
//! ([verification record](../../docs/verification/2026-12-11-v1.11-track-2-players-permissions.md)).
//!
//! Registered where `Commands` registers them: a dedicated server has
//! `/op`, `/deop`, `/whitelist`, `/ban`, `/ban-ip`, `/banlist`, `/pardon`,
//! `/pardon-ip`, `/save-all`, `/save-on`, `/save-off`, `/setidletimeout` and
//! `/stop` (`CommandSelection.DEDICATED`); `/kick` is everywhere (on the
//! desktop the host kicks LAN guests). `/list` is the commands library's.
//! Each command's required level is [`PermissionLevel::required`]'s,
//! checked before it gets here.
//!
//! Feedback is Java's `sendSuccess`: to the player who ran it while
//! `send_command_feedback` is on (always to the console), and, for the
//! changes Java broadcasts, to every other online operator as
//! `[Name: message]` in grey italics, and to the server's log.

use voxelcraft::text::{GRAY, RED, Style, Text};

use super::Game;
use super::server_lists::{Ban, Entry, Kind, Lists, Refusal, ip_text, now_secs};

/// Who runs an operator command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Caller<'a> {
    /// The dedicated server's console (`DedicatedServer.createCommandSourceStack`).
    Server,
    /// The desktop game's host.
    Host,
    /// A LAN guest, by profile name.
    Guest(&'a str),
}

/// Java's dedicated-only command roots (`CommandSelection.includeDedicated`).
pub(super) const DEDICATED: [&str; 13] = [
    "ban",
    "ban-ip",
    "banlist",
    "deop",
    "op",
    "pardon",
    "pardon-ip",
    "save-all",
    "save-off",
    "save-on",
    "setidletimeout",
    "stop",
    "whitelist",
];

/// A command's success lines (`sendSuccess`, and whether it broadcasts)
/// and its failure.
#[derive(Default)]
struct Said {
    lines: Vec<(String, bool)>,
}

impl Said {
    fn say(&mut self, line: impl Into<String>, broadcast: bool) {
        self.lines.push((line.into(), broadcast));
    }
}

/// Brigadier's failures for a line that doesn't fit the command's syntax.
fn incomplete(input: &str) -> Vec<String> {
    voxelcraft::agent::unknown_command(input).to_vec()
}

fn incorrect(input: &str) -> Vec<String> {
    let start = input.char_indices().rev().nth(9).map_or(0, |(i, _)| i);
    let dots = if start > 0 { "..." } else { "" };
    vec!["Incorrect argument for command".into(), format!("{dots}{}<--[HERE]", &input[start..])]
}

fn fail(message: &str) -> Vec<String> {
    vec![message.to_string()]
}

impl Game {
    /// v1.11 Track 2: runs `input` when it is one of the operator commands
    /// available here, returning the lines the caller sees; `None` leaves
    /// it to the other command systems. Disconnects, notices to operators
    /// and saves wait for [`Game::apply_admin_outputs`].
    pub(super) fn admin_command(&mut self, caller: Caller, input: &str) -> Option<Vec<Text>> {
        let line = input.trim().trim_start_matches('/');
        let (root, rest) = line.split_once(char::is_whitespace).map_or((line, ""), |(r, a)| (r, a.trim()));
        let here = root == "kick" || (self.server.is_some() && DEDICATED.contains(&root));
        if !here {
            return None;
        }
        let mut said = Said::default();
        let result = match root {
            "op" | "deop" | "pardon" => self.profile_command(caller, root, line, rest, &mut said),
            "ban" => self.ban(caller, line, rest, &mut said),
            "ban-ip" => self.ban_ip(caller, line, rest, &mut said),
            "pardon-ip" => self.pardon_ip(line, rest, &mut said),
            "banlist" => self.banlist(line, rest, &mut said),
            "whitelist" => self.whitelist(caller, line, rest, &mut said),
            "kick" => self.kick(caller, line, rest, &mut said),
            "save-all" => self.save_all_command(caller, line, rest, &mut said),
            "save-on" | "save-off" if !rest.is_empty() => Err(incorrect(line)),
            "save-on" | "save-off" => {
                let off = root == "save-off";
                if self.server_saving_off == off {
                    Err(fail(if off { "Saving is already turned off" } else { "Saving is already turned on" }))
                } else {
                    self.server_saving_off = off;
                    let text = if off { "Automatic saving is now disabled" } else { "Automatic saving is now enabled" };
                    said.say(text, true);
                    Ok(())
                }
            }
            "setidletimeout" => self.set_idle_timeout(line, rest, &mut said),
            "stop" if !rest.is_empty() => Err(incorrect(line)),
            "stop" => {
                said.say("Stopping the server", true);
                if let Some(server) = self.server.as_mut() {
                    server.stopping = true;
                }
                Ok(())
            }
            _ => return None,
        };
        let told = matches!(caller, Caller::Server) || self.gamerules.bool("send_command_feedback");
        let mut lines: Vec<Text> = Vec::new();
        for (text, broadcast) in &said.lines {
            if told {
                lines.push(Text::from(text.clone()));
            }
            if *broadcast {
                self.inform_admins(caller, text);
            }
        }
        if let Err(errors) = result {
            let red = Style::color(RED);
            lines.extend(errors.into_iter().map(|e| Text::plain(e).under(&red)));
        }
        Some(lines)
    }

    /// `CommandSourceStack.broadcastToAdmins`: `[Name: message]` in grey
    /// italics to every other online operator while `send_command_feedback`
    /// is on, and to the server's log (`log_admin_commands`) when a player
    /// ran it. Only a dedicated server has operators other than the host.
    fn inform_admins(&mut self, caller: Caller, message: &str) {
        let Some(server) = &self.server else { return };
        let name = match caller {
            Caller::Server => "Server".to_string(),
            Caller::Host => self.lan.profile.clone(),
            Caller::Guest(name) => name.to_string(),
        };
        let line = Text::styled(&format!("[{name}: {message}]"), Style::color(GRAY).with_italic(true));
        if self.gamerules.bool("send_command_feedback") {
            let ops: Vec<String> = self
                .online_guests()
                .into_iter()
                .filter(|n| Caller::Guest(n) != caller && server.lists.is_op(n))
                .collect();
            for op in ops {
                self.lan.notices.push((op, line.clone()));
            }
        }
        if caller != Caller::Server && self.gamerules.bool("log_admin_commands") {
            self.console.push(line);
        }
    }

    /// The names of the LAN guests online, in every level.
    pub(super) fn online_guests(&self) -> Vec<String> {
        self.all_profiles().into_iter().filter(|(_, b)| b.active && b.lan_guest).map(|(n, _)| n.clone()).collect()
    }

    fn lists(&mut self) -> &mut Lists {
        &mut self.server.as_mut().expect("a dedicated server's command").lists
    }

    /// `GameProfileArgument`: a player name (anyone's, online or not, by
    /// the offline UUID of the name; an online or saved player's own
    /// spelling when the case differs), or a selector of online players
    /// (`@a`, `@p`, `@r`, `@s`).
    fn profiles(&self, caller: Caller, arg: &str) -> Result<Vec<String>, Vec<String>> {
        if arg.starts_with('@') {
            return self.selected_players(caller, arg);
        }
        if !voxelcraft::control::valid_name(arg) {
            return Err(fail("That player does not exist"));
        }
        let known = self
            .online_guests()
            .into_iter()
            .chain(self.agents.offline.keys().cloned())
            .chain(self.all_profiles().into_iter().map(|(n, _)| n.clone()));
        let name = known.into_iter().find(|n| n.eq_ignore_ascii_case(arg)).unwrap_or_else(|| arg.to_string());
        Ok(vec![name])
    }

    /// `EntityArgument.players()`: online players by name or selector.
    fn online_targets(&self, caller: Caller, arg: &str) -> Result<Vec<String>, Vec<String>> {
        if arg.starts_with('@') {
            return self.selected_players(caller, arg);
        }
        let host = self.has_host().then(|| self.lan.profile.clone());
        let found = host.into_iter().chain(self.online_guests()).find(|n| n.eq_ignore_ascii_case(arg));
        found.map(|n| vec![n]).ok_or_else(|| fail("No player was found"))
    }

    /// The selectors these commands take, without arguments: every online
    /// player (`@a`), the caller (`@s`), the nearest to the caller (`@p`;
    /// the console is at the world spawn) or a random one (`@r`).
    fn selected_players(&self, caller: Caller, arg: &str) -> Result<Vec<String>, Vec<String>> {
        let host = self.has_host().then(|| self.lan.profile.clone());
        let online: Vec<String> = host.into_iter().chain(self.online_guests()).collect();
        let caller_name = match caller {
            Caller::Server => None,
            Caller::Host => Some(self.lan.profile.clone()),
            Caller::Guest(n) => Some(n.to_string()),
        };
        let picked: Vec<String> = match arg {
            "@a" => online,
            "@s" => caller_name.into_iter().collect(),
            "@p" => match caller_name {
                Some(name) => vec![name],
                None => {
                    let spawn = self.world_spawn.as_dvec3();
                    let at = |n: &String| {
                        self.all_profiles()
                            .into_iter()
                            .find(|(p, _)| *p == n)
                            .map_or(f64::MAX, |(_, b)| b.agent.session.player.pos.distance_squared(spawn))
                    };
                    online.iter().min_by(|a, b| at(a).total_cmp(&at(b))).cloned().into_iter().collect()
                }
            },
            "@r" => {
                let i = (now_secs() as usize).wrapping_mul(2_654_435_761) % online.len().max(1);
                online.get(i).cloned().into_iter().collect()
            }
            "@e" | "@n" => {
                return Err(fail(
                    "Only players may be affected by this command, but the provided selector includes entities",
                ));
            }
            _ => return Err(fail("Selector arguments aren't supported by this command")),
        };
        if picked.is_empty() { Err(fail("No player was found")) } else { Ok(picked) }
    }

    /// The first word of `rest` and what follows it (`MessageArgument`).
    fn split_target(rest: &str) -> (&str, Option<String>) {
        let (target, message) = rest.split_once(char::is_whitespace).map_or((rest, ""), |(t, m)| (t, m.trim()));
        (target, (!message.is_empty()).then(|| message.to_string()))
    }

    /// `OpCommand`, `DeOpCommands` and `PardonCommand`.
    fn profile_command(
        &mut self,
        caller: Caller,
        root: &str,
        line: &str,
        rest: &str,
        said: &mut Said,
    ) -> Result<(), Vec<String>> {
        if rest.is_empty() {
            return Err(incomplete(line));
        }
        if rest.contains(char::is_whitespace) {
            return Err(incorrect(line));
        }
        let names = self.profiles(caller, rest)?;
        let level = self.server.as_ref().map_or(4, |s| s.config.op_permission_level.min(4));
        let mut count = 0;
        for name in names {
            let key = voxelcraft::commands::offline_uuid(&name);
            let lists = self.lists();
            match root {
                "op" if !lists.is_op(&name) => {
                    let mut entry = Entry::player(&name);
                    entry.level = level;
                    lists.ops.add(entry);
                    said.say(format!("Made {name} a server operator"), true);
                    count += 1;
                }
                "deop" if lists.is_op(&name) => {
                    lists.ops.remove(&key);
                    said.say(format!("Made {name} no longer a server operator"), true);
                    count += 1;
                }
                "pardon" if lists.bans.get(&key).is_some() => {
                    lists.bans.remove(&key);
                    said.say(format!("Unbanned {name}"), true);
                    count += 1;
                }
                _ => {}
            }
        }
        if count == 0 {
            return Err(fail(match root {
                "op" => "Nothing changed. The player is already an operator",
                "deop" => "Nothing changed. The player is not an operator",
                _ => "Nothing changed. The player isn't banned",
            }));
        }
        if root == "deop" {
            self.kick_unlisted();
        }
        Ok(())
    }

    /// The source's text name a ban records (`getTextName`).
    fn source_name(&self, caller: Caller) -> String {
        match caller {
            Caller::Server => "Server".into(),
            Caller::Host => self.lan.profile.clone(),
            Caller::Guest(name) => name.into(),
        }
    }

    /// `BanPlayerCommands`: the online ones are disconnected with
    /// `multiplayer.disconnect.banned`.
    fn ban(&mut self, caller: Caller, line: &str, rest: &str, said: &mut Said) -> Result<(), Vec<String>> {
        if rest.is_empty() {
            return Err(incomplete(line));
        }
        let (target, reason) = Self::split_target(rest);
        let names = self.profiles(caller, target)?;
        let source = self.source_name(caller);
        let online = self.online_guests();
        let mut count = 0;
        for name in names {
            let key = voxelcraft::commands::offline_uuid(&name);
            if self.lists().bans.get(&key).is_some() {
                continue;
            }
            let ban = Ban::new(now_secs(), &source, reason.clone());
            said.say(format!("Banned {name}: {}", ban.reason_text()), true);
            let mut entry = Entry::player(&name);
            entry.ban = Some(ban);
            self.lists().bans.add(entry);
            count += 1;
            if online.contains(&name) {
                self.lan.kicks.push((name, "You are banned from this server".into()));
            }
        }
        if count == 0 {
            return Err(fail("Nothing changed. The player is already banned"));
        }
        Ok(())
    }

    /// `BanIpCommands`: an IP address, or an online player's.
    fn ban_ip(&mut self, caller: Caller, line: &str, rest: &str, said: &mut Said) -> Result<(), Vec<String>> {
        if rest.is_empty() {
            return Err(incomplete(line));
        }
        let (target, reason) = Self::split_target(rest);
        let ip = match target.parse::<std::net::IpAddr>() {
            Ok(ip) => ip_text(ip),
            Err(_) => {
                let player = self.online_guests().into_iter().find(|n| n.eq_ignore_ascii_case(target));
                match player.and_then(|n| self.lan.addresses.get(&n).copied()) {
                    Some(ip) => ip_text(ip),
                    None => return Err(fail("Invalid IP address or unknown player")),
                }
            }
        };
        if self.lists().ip_bans.get(&ip).is_some() {
            return Err(fail("Nothing changed. That IP is already banned"));
        }
        let players: Vec<String> = self
            .online_guests()
            .into_iter()
            .filter(|n| self.lan.addresses.get(n).is_some_and(|a| ip_text(*a) == ip))
            .collect();
        let ban = Ban::new(now_secs(), &self.source_name(caller), reason);
        said.say(format!("Banned IP {ip}: {}", ban.reason_text()), true);
        self.lists().ip_bans.add(Entry::ip(&ip, ban));
        if !players.is_empty() {
            said.say(format!("This ban affects {} player(s): {}", players.len(), players.join(", ")), true);
        }
        for name in players {
            self.lan.kicks.push((name, "You have been IP banned from this server".into()));
        }
        Ok(())
    }

    /// `PardonIpCommand`.
    fn pardon_ip(&mut self, line: &str, rest: &str, said: &mut Said) -> Result<(), Vec<String>> {
        if rest.is_empty() {
            return Err(incomplete(line));
        }
        if rest.contains(char::is_whitespace) {
            return Err(incorrect(line));
        }
        let Ok(ip) = rest.parse::<std::net::IpAddr>() else { return Err(fail("Invalid IP address")) };
        let ip = ip_text(ip);
        if self.lists().ip_bans.get(&ip).is_none() {
            return Err(fail("Nothing changed. That IP isn't banned"));
        }
        self.lists().ip_bans.remove(&ip);
        said.say(format!("Unbanned IP {ip}"), true);
        Ok(())
    }

    /// `BanListCommands`: players' bans then IPs', or one kind.
    fn banlist(&mut self, line: &str, rest: &str, said: &mut Said) -> Result<(), Vec<String>> {
        let lists = self.lists();
        lists.bans.remove_expired();
        lists.ip_bans.remove_expired();
        let kinds: &[Kind] = match rest {
            "" => &[Kind::Bans, Kind::IpBans],
            "players" => &[Kind::Bans],
            "ips" => &[Kind::IpBans],
            _ => return Err(incorrect(line)),
        };
        let entries: Vec<Entry> = kinds
            .iter()
            .flat_map(|k| if *k == Kind::Bans { lists.bans.entries.clone() } else { lists.ip_bans.entries.clone() })
            .collect();
        if entries.is_empty() {
            said.say("There are no bans", false);
            return Ok(());
        }
        said.say(format!("There are {} ban(s):", entries.len()), false);
        for e in &entries {
            let ban = e.ban.clone().unwrap_or_else(|| Ban::new(0, "(Unknown)", None));
            said.say(format!("{} was banned by {}: {}", e.display_name(), ban.source, ban.reason_text()), false);
        }
        Ok(())
    }

    /// `WhitelistCommand`.
    fn whitelist(&mut self, caller: Caller, line: &str, rest: &str, said: &mut Said) -> Result<(), Vec<String>> {
        let (sub, arg) = rest.split_once(char::is_whitespace).map_or((rest, ""), |(s, a)| (s, a.trim()));
        if matches!(sub, "on" | "off" | "list" | "reload") && !arg.is_empty() {
            return Err(incorrect(line));
        }
        match sub {
            "" => Err(incomplete(line)),
            "on" | "off" => {
                let on = sub == "on";
                let server = self.server.as_mut().expect("a dedicated server's command");
                if server.config.white_list == on {
                    return Err(fail(if on {
                        "Whitelist is already turned on"
                    } else {
                        "Whitelist is already turned off"
                    }));
                }
                // `DedicatedServer.setUsingWhitelist`: also written to
                // `server.properties`.
                server.config.white_list = on;
                server.config.store_key("white-list", on);
                if on {
                    said.say("Whitelist is now turned on", true);
                    self.kick_unlisted();
                } else {
                    said.say("Whitelist is now turned off", true);
                }
                Ok(())
            }
            "list" => {
                let names = self.lists().whitelist.names();
                if names.is_empty() {
                    said.say("There are no whitelisted players", false);
                } else {
                    said.say(format!("There are {} whitelisted player(s): {}", names.len(), names.join(", ")), false);
                }
                Ok(())
            }
            "reload" => {
                // `DedicatedPlayerList.reloadWhiteList`.
                let dir = self.server.as_ref().map(|s| s.config.dir.clone()).unwrap_or_default();
                self.lists().whitelist = super::server_lists::StoredList::load(Kind::Whitelist, &dir);
                said.say("Reloaded the whitelist", true);
                self.kick_unlisted();
                Ok(())
            }
            "add" | "remove" => {
                if arg.is_empty() {
                    return Err(incomplete(line));
                }
                if arg.contains(char::is_whitespace) {
                    return Err(incorrect(line));
                }
                let add = sub == "add";
                let mut count = 0;
                for name in self.profiles(caller, arg)? {
                    let lists = self.lists();
                    if add && !lists.whitelisted(&name) {
                        lists.whitelist.add(Entry::player(&name));
                        said.say(format!("Added {name} to the whitelist"), true);
                        count += 1;
                    } else if !add && lists.whitelisted(&name) {
                        lists.whitelist.remove(&voxelcraft::commands::offline_uuid(&name));
                        said.say(format!("Removed {name} from the whitelist"), true);
                        count += 1;
                    }
                }
                if count == 0 {
                    return Err(fail(if add { "Player is already whitelisted" } else { "Player is not whitelisted" }));
                }
                if !add {
                    self.kick_unlisted();
                }
                Ok(())
            }
            _ => Err(incorrect(line)),
        }
    }

    /// `MinecraftServer.kickUnlistedPlayers`: with `enforce-whitelist` and
    /// the whitelist on, the online players not on `whitelist.json` (which
    /// operators needn't be on to join) are disconnected.
    pub(super) fn kick_unlisted(&mut self) {
        let Some(server) = &self.server else { return };
        if !(server.config.enforce_whitelist && server.config.white_list) {
            return;
        }
        let lists = &server.lists;
        let out: Vec<String> =
            self.online_guests().into_iter().filter(|n| !lists.whitelisted(n) && !lists.is_op(n)).collect();
        for name in out {
            self.lan.kicks.push((name, "You are not white-listed on this server!".into()));
        }
    }

    /// `KickCommand`: never the desktop's host (`isSingleplayerOwner`), and
    /// only while the world is open to LAN (`isPublished`).
    fn kick(&mut self, caller: Caller, line: &str, rest: &str, said: &mut Said) -> Result<(), Vec<String>> {
        if rest.is_empty() {
            return Err(incomplete(line));
        }
        let (target, reason) = Self::split_target(rest);
        let names = self.online_targets(caller, target)?;
        if self.lan.host.is_none() {
            return Err(fail("Cannot kick in an offline singleplayer game"));
        }
        let reason = reason.unwrap_or_else(|| "Kicked by an operator".into());
        let mut count = 0;
        for name in names {
            if self.has_host() && name == self.lan.profile {
                continue;
            }
            said.say(format!("Kicked {name}: {reason}"), true);
            self.lan.kicks.push((name, reason.clone()));
            count += 1;
        }
        if count == 0 {
            return Err(fail("Cannot kick the server owner in a LAN game"));
        }
        Ok(())
    }

    /// `SaveAllCommand`: everything saved, chunks waited for with `flush`
    /// (VoxelCraft's full save always waits). A guest's save waits until
    /// every level is back in place ([`Game::apply_admin_outputs`]).
    fn save_all_command(&mut self, caller: Caller, line: &str, rest: &str, said: &mut Said) -> Result<(), Vec<String>> {
        if !matches!(rest, "" | "flush") {
            return Err(incorrect(line));
        }
        said.say("Saving the game (this may take a moment!)", false);
        if let Caller::Guest(name) = caller {
            self.lan.pending_saves.push(name.to_string());
            return Ok(());
        }
        self.save_all();
        if let Some(e) = self.save_error.take() {
            log::error!("The world couldn't be saved: {e}");
            return Err(fail("Unable to save the game (is there enough disk space?)"));
        }
        said.say("Saved the game", true);
        Ok(())
    }

    /// `SetPlayerIdleTimeoutCommand` (`IntegerArgument.integer(0)`).
    fn set_idle_timeout(&mut self, line: &str, rest: &str, said: &mut Said) -> Result<(), Vec<String>> {
        if rest.is_empty() {
            return Err(incomplete(line));
        }
        let minutes = match rest.parse::<i64>() {
            Ok(m) if m < 0 => return Err(fail(&format!("Integer must not be less than 0, found {m}"))),
            Ok(m) => u32::try_from(m).map_err(|_| fail(&format!("Invalid integer '{rest}'")))?,
            Err(_) if rest.contains(char::is_whitespace) => return Err(incorrect(line)),
            Err(_) => return Err(fail("Expected integer")),
        };
        // `DedicatedServer.setPlayerIdleTimeout`: also written to
        // `server.properties`.
        if let Some(server) = self.server.as_mut() {
            server.config.player_idle_timeout = minutes;
            server.config.store_key("player-idle-timeout", minutes);
        }
        if minutes > 0 {
            said.say(format!("The player idle timeout is now {minutes} minute(s)"), true);
        } else {
            said.say("The player idle timeout is now disabled", true);
        }
        Ok(())
    }

    /// v1.11 Track 2: what the operator commands left for when every guest
    /// is among the peers and every level in place: a guest's `/save-all`,
    /// the operators' notices, then the disconnects, each with the reason
    /// the player's screen shows.
    pub(super) fn apply_admin_outputs(&mut self) {
        for name in std::mem::take(&mut self.lan.pending_saves) {
            self.save_all();
            let line = match self.save_error.take() {
                Some(e) => {
                    log::error!("The world couldn't be saved: {e}");
                    Text::plain("Unable to save the game (is there enough disk space?)").under(&Style::color(RED))
                }
                None => {
                    self.inform_admins(Caller::Guest(&name), "Saved the game");
                    if !self.gamerules.bool("send_command_feedback") {
                        continue;
                    }
                    Text::from("Saved the game")
                }
            };
            self.lan.notices.push((name, line));
        }
        for (name, line) in std::mem::take(&mut self.lan.notices) {
            if let Some(peer) = self.lan.peers.iter_mut().find(|p| p.profile_name() == Some(name.as_str())) {
                peer.chat_text(&line);
            }
        }
        let kicks = std::mem::take(&mut self.lan.kicks);
        if kicks.is_empty() {
            return;
        }
        let mut peers = std::mem::take(&mut self.lan.peers);
        for (name, reason) in kicks {
            for peer in peers.iter_mut().filter(|p| !p.dead && p.profile_name() == Some(name.as_str())) {
                // `leave_lan` logs `onDisconnect`'s line.
                self.disconnect_peer(peer, &reason);
            }
        }
        peers.retain(|p| !p.dead);
        self.lan.peers.append(&mut peers);
    }

    /// `ServerGamePacketListenerImpl.tick`: a dedicated server disconnects
    /// a guest idle for `player-idle-timeout` minutes, but not one watching
    /// the End credits (`wonGame`).
    pub(super) fn kick_idle_guests(&mut self) {
        let Some(minutes) = self.server.as_ref().map(|s| s.config.player_idle_timeout) else { return };
        if minutes == 0 {
            return;
        }
        let idle: Vec<String> = self
            .lan
            .peers
            .iter()
            .filter(|p| super::server_lists::idle_too_long(p.idle(), minutes))
            .filter_map(|p| p.profile_name().map(str::to_string))
            .filter(|n| !matches!(self.place_of(n), Some(super::guest_travel::Place::Trip(_))))
            .collect();
        for name in idle {
            if !self.lan.kicks.iter().any(|(n, _)| *n == name) {
                self.lan.kicks.push((name, "You have been idle for too long!".into()));
            }
        }
    }

    /// v1.11 Track 2: a dedicated server's `canPlayerLogin` for `name`
    /// from `address`, with the players online now; nothing elsewhere.
    pub(super) fn server_admission(&mut self, name: &str, address: Option<std::net::IpAddr>) -> Result<(), String> {
        if self.server.is_none() {
            return Ok(());
        }
        let online = self.online_guests().len();
        let server = self.server.as_mut().expect("checked");
        let result = server.lists.can_login(name, address, online, &server.config);
        result.map_err(|r: Refusal| r.text())
    }

    /// v1.11 Track 2: the square round the world spawn that `name` may not
    /// build in (`isUnderSpawnProtection`), when there is one for them in
    /// the level swapped in: its centre and radius.
    pub(super) fn spawn_protection_for(&self, name: &str) -> Option<(glam::IVec3, u32)> {
        let cli = self.server.is_some()
            && self.online_bots().any(|(n, bot)| n == name && !bot.lan_guest && !self.pads.seated(n));
        self.spawn_protection_for_connection(name, cli)
    }

    /// The CLI listener must grant access as well as the server. Ticking
    /// takes the level's players out of the map, so pass the connection in.
    pub(super) fn spawn_protection_for_connection(&self, name: &str, cli: bool) -> Option<(glam::IVec3, u32)> {
        let server = self.server.as_ref()?;
        let level = self.dimension == self.world_spawn_dimension;
        let any_ops = !server.lists.ops.entries.is_empty();
        let op = server.lists.is_op(name) && (!cli || (self.allow_commands && self.agents.cheats));
        let radius = server.config.spawn_protection;
        (level && any_ops && !op && radius > 0).then_some((self.world_spawn, radius))
    }

    /// Makes guest `name`'s last action `ago` (for tests).
    #[cfg(test)]
    pub(super) fn set_idle_for_tests(&mut self, name: &str, ago: std::time::Duration) {
        if let Some(peer) = self.lan.peers.iter_mut().find(|p| p.profile_name() == Some(name)) {
            peer.acted_ago(ago);
        }
    }
}
