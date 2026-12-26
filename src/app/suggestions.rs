//! In-game command discovery. The host chooses the available commands and
//! arguments, even for guests. A match replaces just the end of the line.
//! The picker owns navigation and drawing, never command execution.

mod picker;

use super::Game;
use super::console::Console;
use super::server_admin::{Caller, DEDICATED};
use super::settings::ChatVisibility;
pub(super) use picker::Picker;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::lan::{self, Packet};

/// Player selectors accepted by /ban and /kick.
const PLAYER_SELECTORS: [&str; 4] = ["@a", "@p", "@r", "@s"];

pub(super) struct Pending {
    id: u32,
    input: String,
    tab: bool,
}

/// Never send ordinary chat or the body of a message to the host while
/// the player is still composing it. Only the target can have matches.
fn wants_suggestions(input: &str) -> bool {
    if !input.starts_with('/') || input.len() > lan::MAX_COMMAND_BYTES {
        return false;
    }
    // Check the root and every possible "run" boundary in execute and
    // return. Stop at the message command: its text can itself say "run".
    let mut words = input.split(char::is_whitespace);
    let mut at_root = true;
    while let Some(word) = words.next() {
        let word = word.trim_start_matches('/');
        if at_root {
            match word {
                "" => continue,
                "me" | "say" | "teammsg" | "tm" => return words.next().is_none(),
                "msg" | "tell" | "w" | "tellraw" | "ban" | "kick" | "ban-ip" => return words.nth(1).is_none(),
                _ => {}
            }
        }
        at_root = word == "run";
    }
    true
}

impl Console {
    pub(super) fn clear_suggestions(&mut self) {
        self.pending_suggestion = None;
        self.suggestions = None;
    }

    /// Ignore late replies even if the player has closed and reopened
    /// chat or has gone back to an earlier line.
    pub(super) fn receive_suggestions(&mut self, id: u32, start: usize, words: Vec<String>) {
        if let Some(pending) = self.pending_suggestion.take_if(|p| p.id == id)
            && self.open
            && self.input == pending.input
        {
            self.show_suggestions(start, words, pending.tab);
        }
    }

    fn show_suggestions(&mut self, start: usize, words: Vec<String>, tab: bool) {
        // The host supplies a byte offset. It must be within the last
        // token, on a character boundary, and leave the slash in place.
        if start == 0 || self.input.get(start..).is_none_or(|s| s.contains(char::is_whitespace)) || words.is_empty() {
            return;
        }
        // A fully typed choice doesn't need a popup. Tab on a complete
        // word still steps on to the next argument.
        if let [word] = words.as_slice()
            && self.input[start..] == *word
        {
            if tab && self.input.len() < lan::MAX_COMMAND_BYTES && !word.ends_with(['=', '[', '~', '^']) {
                self.input.push(' ');
            }
            return;
        }
        let mut picker = Picker::new(start, words);
        if tab && picker.len() == 1 {
            picker.apply(&mut self.input);
        } else {
            self.suggestions = Some(picker);
        }
    }
}

impl Game {
    /// Refresh on edits and on an explicit Tab. Merely opening chat or
    /// browsing history keeps the list closed.
    pub(super) fn request_suggestions(&mut self, tab: bool) {
        self.console.clear_suggestions();
        let input = &self.console.input;
        // v1.14 Track 9: with Command Suggestions off, only Tab asks.
        let asked = tab || self.settings.chat.suggestions;
        if !asked || !wants_suggestions(input) || self.settings.chat.visibility == ChatVisibility::Hidden {
            return;
        }
        if self.lan.client.is_some() {
            self.console.suggestion_id = self.console.suggestion_id.wrapping_add(1);
            let id = self.console.suggestion_id;
            self.console.pending_suggestion = Some(Pending { id, input: input.clone(), tab });
            self.lan_send(Packet::CommandSuggestion { id, command: input.clone() });
        } else if let Some((start, words)) = self.command_options(self.host_level(), Caller::Host, input) {
            self.console.show_suggestions(start, words, tab);
        }
    }

    pub(super) fn answer_completion(&self, name: &str, id: u32, command: &str) -> Packet {
        let (start, words) =
            self.command_options(self.player_level(name), Caller::Guest(name), command).unwrap_or_default();
        Packet::CommandSuggestions { id, start: start as u16, words }
    }

    /// Keep the same choices, order and limits locally and on the wire.
    fn command_options(&self, level: PermissionLevel, caller: Caller<'_>, input: &str) -> Option<(usize, Vec<String>)> {
        let line = input.strip_prefix('/')?;
        if input.len() > lan::MAX_COMMAND_BYTES {
            return None;
        }
        let roots = self.available_commands(level, caller);
        let root_options = |typed: &str| {
            let lower = typed.to_ascii_lowercase();
            // v1.13 Track 7: the mods' among them.
            let words = self.command_words(level, caller, typed);
            (input.len() - typed.len(), words.into_iter().filter(|w| w.starts_with(&lower)).collect())
        };
        let (start, mut words) = match line.split_once(' ') {
            None => root_options(line),
            Some((root, _)) if !roots.contains(&root) && voxelcraft::commands::modded::find(root).is_none() => {
                return None;
            }
            Some(("help", rest)) => {
                let typed = rest.trim_start();
                root_options(typed.strip_prefix('/').unwrap_or(typed))
            }
            Some((root, _)) if root == "kick" || (self.server.is_some() && DEDICATED.contains(&root)) => {
                self.admin_options(line)?
            }
            Some((root, _)) => {
                let mut known =
                    if matches!(root, "function" | "schedule" | "stopwatch" | "dialog" | "execute" | "return") {
                        self.command_ids()
                    } else {
                        Default::default()
                    };
                if matches!(root, "place" | "execute" | "return") && line.split_whitespace().any(|w| w == "template") {
                    known.generated_templates = self.data_packs.generated_templates();
                }
                let lan_guest = self.server.is_none() && matches!(caller, Caller::Guest(_));
                let mut options =
                    voxelcraft::commands::suggestions_with(input, &self.command_players(), &known, level, lan_guest)
                        .or_else(|| voxelcraft::agent::command::tab_options(input))?;
                options.1.sort_unstable();
                options
            }
        };
        words.dedup();
        words.retain(|w| lan::valid_suggestion(start, w));
        words.truncate(lan::MAX_SUGGESTIONS);
        let mut bytes = 0;
        if let Some(end) = words.iter().position(|w| {
            bytes += w.len();
            bytes > lan::MAX_SUGGESTION_TEXT
        }) {
            words.truncate(end);
        }
        (!words.is_empty()).then_some((start, words))
    }

    /// The world's pack ids are needed only by a few commands.
    fn command_ids(&self) -> voxelcraft::commands::Known {
        let library = &self.functions.library;
        voxelcraft::commands::Known {
            functions: library.function_ids().map(str::to_string).collect(),
            function_tags: library.tag_ids().map(str::to_string).collect(),
            stopwatches: self.stopwatches.ids().map(str::to_string).collect(),
            dialogs: self.dialogs.registry.ids().map(str::to_string).collect(),
            generated_templates: Default::default(),
        }
    }

    /// The operator commands' arguments (`OpCommand`, `DeOpCommands`,
    /// `WhitelistCommand`, `BanPlayerCommands`, `PardonCommand`,
    /// `PardonIpCommand`, `KickCommand`, `BanListCommands`,
    /// `SaveAllCommand`): literals by their start, names wherever a word of
    /// them starts (`SuggestionContext.suggest`). `/ban-ip`'s address,
    /// `/setidletimeout`'s minutes and the reasons suggest nothing.
    fn admin_options(&self, line: &str) -> Option<(usize, Vec<String>)> {
        let words: Vec<&str> = line.split(' ').collect();
        let (typed, before) = words.split_last()?;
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
        let lower = typed.to_lowercase();
        let mut matches: Vec<_> = names
            .into_iter()
            .filter(|name| {
                let name = name.to_lowercase();
                if literal { name.starts_with(&lower) } else { matches_sub_str(&lower, &name) }
            })
            .collect();
        // Prefer names that start with the typed text over later word matches.
        matches.sort_unstable();
        matches.sort_by_cached_key(|s| !s.to_lowercase().starts_with(&lower));
        Some((1 + line.len() - typed.len(), matches))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guests_request_names_but_keep_unsent_messages_local() {
        assert!(!wants_suggestions("hi"));
        assert!(wants_suggestions("/return run locate structure vi"));
        for prefix in [
            "/",
            "//",
            "/execute run ",
            "/execute run /",
            "/return run ",
            "/execute as @s run return run ",
            "/execute as run run ",
        ] {
            assert!(wants_suggestions(&format!("{prefix}msg St")));
            for draft in ["msg Bo hi", "tell @s run home", "w Alex hi", "say hi", "me waves", "tm hi"] {
                assert!(!wants_suggestions(&format!("{prefix}{draft}")), "{prefix}{draft}");
            }
        }
    }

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
    fn guest_ignores_old_or_unsafe_replacements_and_never_submits_a_reply() {
        let mut chat = Console { open: true, input: "/kick St".into(), ..Default::default() };
        let ask = |chat: &mut Console| {
            chat.pending_suggestion = Some(Pending { id: 9, input: chat.input.clone(), tab: true });
        };
        ask(&mut chat);
        chat.receive_suggestions(8, 6, vec!["Stale".into()]);
        assert_eq!(chat.input, "/kick St");
        chat.receive_suggestions(9, 6, vec!["Steve".into()]);
        assert_eq!(chat.input, "/kick Steve");
        assert!(chat.history.is_empty());
        ask(&mut chat);
        chat.input.push('é');
        chat.receive_suggestions(9, 6, vec!["Steve".into()]);
        for start in [0, 1, chat.input.len() - 1, chat.input.len() + 1] {
            ask(&mut chat);
            chat.receive_suggestions(9, start, vec!["Wrong".into()]);
        }
        ask(&mut chat);
        chat.clear_suggestions();
        chat.receive_suggestions(9, 6, vec!["Stale".into()]);
        assert_eq!(chat.input, "/kick Steveé");
        assert!(chat.suggestions.is_none());
    }

    /// v1.14 Track 9: `CommandSuggestions.updateCommandInfo` with Command
    /// Suggestions (`autoSuggestions`) off: typing shows no list, Tab does.
    #[test]
    fn only_tab_asks_with_command_suggestions_off() {
        let (mut game, dir) = crate::app::server::tests::open_test_server("auto-suggestions");
        game.server = None;
        for (on, tab, listed) in [(true, false, true), (false, false, false), (false, true, true)] {
            game.settings.chat.suggestions = on;
            game.console.open = true;
            game.console.input = "/gamer".into();
            game.request_suggestions(tab);
            assert_eq!(game.console.suggestions.is_some() || game.console.input != "/gamer", listed, "{on} {tab}");
        }
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}
