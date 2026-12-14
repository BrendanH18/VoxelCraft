//! v1.12 Track 2: Tab completion at a player's permission level, for the
//! host's chat and a LAN guest's, which asks its host
//! ([verification record](../../docs/verification/2026-12-14-v1.12-track-2-server-leftovers.md)).
//!
//! Java's client completes from the command tree its server sent it
//! (`Commands.sendCommands`: only the commands the player's level reaches)
//! and asks the server (`ServerboundCommandSuggestionPacket`) for the
//! arguments only the server can suggest (`SuggestionProviders.serverOnly`,
//! sent as `AskServer`): the online players who aren't operators for `/op`,
//! the operators for `/deop`, the banned players and addresses for
//! `/pardon` and `/pardon-ip`, and the whitelist for `/whitelist remove`
//! and the online players not on it for `/whitelist add`. A guest here has
//! no copy of the tree, so it asks its host for every completion, and the
//! host answers as its own chat completes, at the guest's level
//! ([`Game::complete_command`]). A dedicated server's console completes
//! nothing, as Java's (`DedicatedServer`'s console thread reads plain lines).

use voxelcraft::agent::PermissionLevel;
use voxelcraft::lan::Packet;

use super::Game;
use super::server_admin::DEDICATED;

/// `EntitySelectorParser`'s selectors for an argument of players.
const PLAYER_SELECTORS: [&str; 4] = ["@a", "@p", "@r", "@s"];

impl Game {
    /// The Tab key in the open chat: the host completes the line itself; a
    /// guest asks its host and completes when the answer comes
    /// ([`Game::receive_completion`]).
    pub(super) fn console_tab(&mut self) {
        let input = self.console.input.clone();
        if self.lan.client.is_some() {
            if input.starts_with('/') {
                self.console.suggestion_id = self.console.suggestion_id.wrapping_add(1);
                let id = self.console.suggestion_id;
                self.console.pending_suggestion = Some((id, input.clone()));
                self.lan_send(Packet::CommandSuggestion { id, command: input });
            }
            return;
        }
        if let Some(completed) = self.complete_command(self.host_level(), &input) {
            self.console.input = completed;
        }
    }

    /// `ClientPacketListener.handleCommandSuggestions`: the host's answer
    /// to the guest's latest request, used while the line is still the one
    /// asked about (`CommandSuggestions` drops an answer to an older one).
    pub(super) fn receive_completion(&mut self, id: u32, completed: Option<String>) {
        let Some((_, line)) = self.console.pending_suggestion.take_if(|(asked, _)| *asked == id) else {
            return;
        };
        if let Some(completed) = completed
            && self.console.open
            && self.console.input == line
            && completed.len() <= 1024
        {
            self.console.input = completed;
        }
    }

    /// A guest's request (`ServerGamePacketListenerImpl
    /// .handleCustomCommandSuggestions`): the answer for `name`'s line, at
    /// their level.
    pub(super) fn answer_completion(&self, name: &str, id: u32, command: &str) -> Packet {
        Packet::CommandSuggestions { id, completed: self.complete_command(self.player_level(name), command) }
    }

    /// The line `input` completed for a player at `level`, as far as every
    /// suggestion that fits agrees, or `None`. Only the commands `level`
    /// may run are suggested, as Java's command tree for the player has
    /// only those.
    pub(super) fn complete_command(&self, level: PermissionLevel, input: &str) -> Option<String> {
        let line = input.strip_prefix('/')?;
        let Some((root, _)) = line.split_once(' ') else {
            let roots = self.root_words(level);
            return complete_word("/", line, roots.iter().map(|w| w.to_string()), false)
                .or_else(|| voxelcraft::agent::tab_complete(input).filter(|c| self.may_run(level, c)));
        };
        if self.admin_here(root) {
            return self.may_run(level, root).then(|| self.admin_completion(line)).flatten();
        }
        let players = self.command_players();
        let completed = voxelcraft::commands::complete_with(input, &players, &self.command_ids())
            .or_else(|| voxelcraft::agent::tab_complete(input))?;
        self.may_run(level, &completed).then_some(completed)
    }

    /// v1.7 Tracks 6 and v1.8 Track 7: the world's ids completion suggests
    /// (functions, function tags, stopwatches and dialogs).
    pub(super) fn command_ids(&self) -> voxelcraft::commands::Known {
        let library = &self.functions.library;
        voxelcraft::commands::Known {
            functions: library.function_ids().map(str::to_string).collect(),
            function_tags: library.tag_ids().map(str::to_string).collect(),
            stopwatches: self.stopwatches.ids().map(str::to_string).collect(),
            dialogs: self.dialogs.registry.ids().map(str::to_string).collect(),
        }
    }

    /// Whether a player at `level` has the command `line` here: its level
    /// is enough, and on a dedicated server `/seed` needs level 2
    /// (`SeedCommand`'s `requires`, `LEVEL_ALL` only on an integrated one).
    fn may_run(&self, level: PermissionLevel, line: &str) -> bool {
        let root = line.trim().trim_start_matches('/').split_whitespace().next().unwrap_or("");
        level.allows(line) && !(self.server.is_some() && root == "seed" && level < PermissionLevel::Gamemasters)
    }

    /// Whether `root` is one of the operator commands this game has
    /// (`/kick` everywhere, the rest on a dedicated server).
    fn admin_here(&self, root: &str) -> bool {
        root == "kick" || (self.server.is_some() && DEDICATED.contains(&root))
    }

    /// The command words a player at `level` has here.
    fn root_words(&self, level: PermissionLevel) -> Vec<&'static str> {
        let admin = DEDICATED.iter().filter(|_| self.server.is_some()).copied().chain(["kick"]);
        let mut words: Vec<&'static str> = voxelcraft::commands::roots()
            .iter()
            .copied()
            .chain(voxelcraft::agent::command::command_names().iter().copied())
            .chain(admin)
            .filter(|w| self.may_run(level, w))
            .collect();
        words.sort_unstable();
        words.dedup();
        words
    }

    /// The operator commands' arguments (`OpCommand`, `DeOpCommands`,
    /// `WhitelistCommand`, `BanPlayerCommands`, `PardonCommand`,
    /// `PardonIpCommand`, `KickCommand`, `BanListCommands`,
    /// `SaveAllCommand`): literals by their start, names wherever a word of
    /// them starts (`SuggestionContext.suggest`). `/ban-ip`'s address,
    /// `/setidletimeout`'s minutes and the reasons suggest nothing.
    fn admin_completion(&self, line: &str) -> Option<String> {
        let words: Vec<&str> = line.split(' ').collect();
        let (typed, before) = words.split_last()?;
        let head = format!("/{} ", before.join(" "));
        let lists = self.server.as_ref().map(|s| &s.lists);
        let online = || {
            let host = self.has_host().then(|| self.lan.profile.clone());
            host.into_iter().chain(self.online_guests())
        };
        let (names, literal): (Vec<String>, bool) = match before {
            [root] => match *root {
                "op" => (online().filter(|n| !lists.is_some_and(|l| l.is_op(n))).collect(), false),
                "deop" => (lists?.ops.names(), false),
                "pardon" => (lists?.bans.names(), false),
                "pardon-ip" => (lists?.ip_bans.names(), false),
                "ban" | "kick" => (online().chain(PLAYER_SELECTORS.map(String::from)).collect(), false),
                "whitelist" => (["add", "list", "off", "on", "reload", "remove"].map(String::from).into(), true),
                "banlist" => (["ips", "players"].map(String::from).into(), true),
                "save-all" => (vec!["flush".to_string()], true),
                _ => return None,
            },
            ["whitelist", "add"] => (online().filter(|n| !lists.is_some_and(|l| l.whitelisted(n))).collect(), false),
            ["whitelist", "remove"] => (lists?.whitelist.names(), false),
            _ => return None,
        };
        complete_word(&head, typed, names.into_iter(), !literal)
    }
}

/// `SuggestionContext.matchesSubStr`: `pattern` starts `input`, or a part
/// of it after a `.`, `_` or `/`.
fn matches_sub_str(pattern: &str, input: &str) -> bool {
    let mut at = 0;
    while !input[at..].starts_with(pattern) {
        match input[at..].find(['.', '_', '/']) {
            Some(i) => at += i + 1,
            None => return false,
        }
    }
    true
}

/// `typed` after `head` completed from `words` (lower case compared, as
/// `SuggestionContext.suggest` and Brigadier's literals compare): one
/// word that fits is put in, a whole word steps on to the next argument,
/// and several are completed as far as they agree. `names` matches
/// wherever a part of a word starts ([`matches_sub_str`]), else only at
/// its start.
fn complete_word(head: &str, typed: &str, words: impl Iterator<Item = String>, names: bool) -> Option<String> {
    let lower = typed.to_lowercase();
    let mut fits: Vec<String> = words
        .filter(|w| {
            let w = w.to_lowercase();
            if names { matches_sub_str(&lower, &w) } else { w.starts_with(&lower) }
        })
        .collect();
    fits.sort_unstable();
    fits.dedup();
    match fits.as_slice() {
        [] => None,
        [one] if one == typed => Some(format!("{head}{typed} ")),
        [one] => Some(format!("{head}{one}")),
        [first, rest @ ..] => {
            let mut common = first.clone();
            for w in rest {
                let same = common.char_indices().zip(w.chars()).take_while(|((_, a), b)| a == b).last();
                common.truncate(same.map_or(0, |((i, c), _)| i + c.len_utf8()));
            }
            let longer = common.len() > typed.len() && common.to_lowercase().starts_with(&lower);
            longer.then(|| format!("{head}{common}"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `SuggestionContext.matchesSubStr`.
    #[test]
    fn names_match_at_any_part_as_javas_do() {
        assert!(matches_sub_str("st", "steve"));
        assert!(matches_sub_str("ve", "ste_ve"));
        assert!(matches_sub_str("", "alex"));
        assert!(matches_sub_str("b", "a.b/c"));
        assert!(!matches_sub_str("te", "steve"));
        assert!(!matches_sub_str("x", "alex"), "only where a part starts");
    }

    #[test]
    fn a_word_completes_as_far_as_its_suggestions_agree() {
        let words = |w: &[&str]| w.iter().map(|w| w.to_string()).collect::<Vec<_>>().into_iter();
        assert_eq!(complete_word("/op ", "st", words(&["Steve", "Alex"]), true).as_deref(), Some("/op Steve"));
        assert_eq!(complete_word("/op ", "Steve", words(&["Steve"]), true).as_deref(), Some("/op Steve "));
        assert_eq!(complete_word("/op ", "", words(&["Steve", "Stella"]), true).as_deref(), Some("/op Ste"));
        assert_eq!(complete_word("/op ", "Ste", words(&["Steve", "Stella"]), true), None, "no further");
        assert_eq!(complete_word("/op ", "x", words(&["Steve"]), true), None);
        // A name matched inside it is put in whole when it is the only one.
        assert_eq!(complete_word("/op ", "al", words(&["big_alex"]), true).as_deref(), Some("/op big_alex"));
        // Literals match only at their start.
        assert_eq!(complete_word("/whitelist ", "re", words(&["reload", "remove"]), false), None);
        assert_eq!(
            complete_word("/whitelist ", "rel", words(&["reload", "remove"]), false).as_deref(),
            Some("/whitelist reload")
        );
        assert_eq!(
            complete_word("/banlist ", "ip", words(&["ips", "players"]), false).as_deref(),
            Some("/banlist ips")
        );
        assert_eq!(complete_word("/banlist ", "s", words(&["ips", "players"]), false), None);
    }
}
