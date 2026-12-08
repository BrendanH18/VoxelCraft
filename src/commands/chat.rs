//! v1.7 Track 6: the chat commands (`MsgCommand` and its `/tell` and `/w`,
//! `EmoteCommands`, `TeamMsgCommand` and its `/tm`, `ListPlayersCommand`,
//! `TellRawCommand`) and `/stopsound` (`StopSoundCommand`).
//!
//! Chat lines go out as [`Output::Chat`] and [`Output::Broadcast`], which
//! reach the host's chat, split-screen seats (who share it) and LAN guests
//! (`Packet::Chat`) as `/say`'s do; CLI agents read none. Java's chat
//! signing, filtering and narration have no counterpart here.

use super::reader::{Parse, Reader};
use super::selector::{PLAYERS, Selector};
use super::text::Component;
use super::{Output, SOUND_SOURCES, Server, Source, Target};
use crate::agent::PermissionLevel;

/// `MessageArgument`'s most characters.
const MESSAGE_LIMIT: usize = 256;
/// `IntegratedServer`'s `MAX_PLAYERS`.
const MAX_PLAYERS: usize = 8;

#[derive(Clone, Debug)]
pub enum ChatCmd {
    /// `/msg`, `/tell`, `/w`.
    Msg(Selector, String),
    /// `/me`.
    Me(String),
    /// `/teammsg`, `/tm`.
    TeamMsg(String),
    /// `/list [uuids]`.
    List(bool),
    /// `/tellraw`.
    TellRaw(Selector, Box<Component>),
    /// `/stopsound <targets> [<source>|*] [<sound>]`.
    StopSound(Selector, Option<usize>, Option<String>),
}

impl ChatCmd {
    /// `/tellraw` and `/stopsound` need `LEVEL_GAMEMASTERS`; the chat
    /// commands are everyone's.
    pub fn needs_gamemaster(&self) -> bool {
        matches!(self, ChatCmd::TellRaw(..) | ChatCmd::StopSound(..))
    }
}

/// `MessageArgument.message`: the rest of the line.
fn message(r: &mut Reader) -> Parse<String> {
    if r.done() {
        return r.incomplete();
    }
    let text = r.rest().to_string();
    let length = text.encode_utf16().count();
    if length > MESSAGE_LIMIT {
        return r.error(format!("Chat message was too long ({length} > maximum {MESSAGE_LIMIT} characters)"));
    }
    r.at = r.text.len();
    Ok(text)
}

/// The commands of this module, after their word.
pub(super) fn parse(word: &str, r: &mut Reader) -> Parse<ChatCmd> {
    match word {
        "msg" | "tell" | "w" => {
            r.space()?;
            let targets = Selector::parse(r, PLAYERS)?;
            r.space()?;
            Ok(ChatCmd::Msg(targets, message(r)?))
        }
        "me" => {
            r.space()?;
            Ok(ChatCmd::Me(message(r)?))
        }
        "teammsg" | "tm" => {
            r.space()?;
            Ok(ChatCmd::TeamMsg(message(r)?))
        }
        "list" => {
            if r.more()? {
                r.literal(&["uuids"])?;
                return Ok(ChatCmd::List(true));
            }
            Ok(ChatCmd::List(false))
        }
        "tellraw" => {
            r.space()?;
            let targets = Selector::parse(r, PLAYERS)?;
            r.space()?;
            Ok(ChatCmd::TellRaw(targets, Box::new(super::text::parse_argument(r)?)))
        }
        _ => {
            r.space()?;
            let targets = Selector::parse(r, PLAYERS)?;
            if !r.more()? {
                return Ok(ChatCmd::StopSound(targets, None, None));
            }
            let mut words = vec!["*"];
            words.extend(SOUND_SOURCES);
            let word = r.literal(&words)?;
            let source = SOUND_SOURCES.iter().position(|s| *s == word);
            if !r.more()? {
                if source.is_none() {
                    // `*` alone isn't a command in Java's tree.
                    return r.incomplete();
                }
                return Ok(ChatCmd::StopSound(targets, source, None));
            }
            r.suggest(r.at, super::display::sounds());
            let sound = super::function::read_id(r)?;
            Ok(ChatCmd::StopSound(targets, source, Some(sound)))
        }
    }
}

/// An offline player's UUID (`UUIDUtil.createOfflinePlayerUUID`): the
/// name-based (version 3) UUID of `OfflinePlayer:<name>`.
pub fn offline_uuid(name: &str) -> String {
    let mut b = crate::world::loot::md5(format!("OfflinePlayer:{name}").as_bytes());
    b[6] = (b[6] & 0x0f) | 0x30;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

impl Server<'_> {
    /// `Entity.getDisplayName`: a holder on a team shows its prefix and
    /// suffix.
    pub(super) fn display_name(&self, t: Target) -> String {
        let name = self.name(t);
        match self.holder_name(t).and_then(|h| self.board().team_of(&h).cloned()) {
            Some(team) => team.format_name(&name),
            None => name,
        }
    }

    /// `CommandSourceStack.getDisplayName`.
    fn source_display(&self, source: &Source) -> String {
        match source.entity.filter(|&t| self.exists(t)) {
            Some(t) => self.display_name(t),
            None => self.source_name.clone().unwrap_or_else(|| "Server".into()),
        }
    }

    /// `MessageArgument.resolveComponent`: selectors in the text become
    /// the names they find when the source may use selectors.
    fn message_text(&mut self, source: &Source, text: &str) -> Result<String, String> {
        if source.level < PermissionLevel::Gamemasters || !text.contains('@') {
            return Ok(text.to_string());
        }
        let names: Vec<String> = self.players.iter().map(|p| p.name.clone()).collect();
        let mut out = String::new();
        let mut at = 0;
        while let Some(i) = text[at..].find('@').map(|i| i + at) {
            out += &text[at..i];
            let mut r = Reader::new(&text[i..], &names);
            match Selector::parse(&mut r, super::selector::ENTITIES) {
                Ok(s) => {
                    let found = self.optional(&s, source)?;
                    out += &found.iter().map(|t| self.display_name(*t)).collect::<Vec<_>>().join(", ");
                    at = i + r.at;
                }
                // `ERROR_MISSING_SELECTOR_TYPE`, `ERROR_UNKNOWN_SELECTOR_TYPE`:
                // the `@` is text.
                Err(e) if e.message == "Missing selector type" || e.message.starts_with("Unknown selector type") => {
                    out.push('@');
                    at = i + 1;
                }
                Err(e) => return Err(e.message),
            }
        }
        out += &text[at..];
        Ok(out)
    }

    fn player_of(&self, source: &Source) -> Option<usize> {
        match source.entity {
            Some(Target::Player(i)) if i < self.players.len() => Some(i),
            _ => None,
        }
    }

    pub(super) fn chat(&mut self, source: &Source, cmd: &ChatCmd) -> Result<i32, String> {
        match cmd {
            ChatCmd::Msg(targets, text) => {
                let players = self.players(targets, source)?;
                let text = self.message_text(source, text)?;
                let sender = self.source_display(source);
                let from = self.player_of(source);
                for &i in &players {
                    // `MSG_COMMAND_OUTGOING` to the sender, `…_INCOMING` to them.
                    if let Some(me) = from {
                        let to = self.display_name(Target::Player(i));
                        self.outputs
                            .push(Output::Chat(self.players[me].session.id, format!("You whisper to {to}: {text}")));
                    }
                    let line = format!("{sender} whispers to you: {text}");
                    self.outputs.push(Output::Chat(self.players[i].session.id, line));
                }
                Ok(players.len() as i32)
            }
            ChatCmd::Me(text) => {
                let text = self.message_text(source, text)?;
                let name = self.source_display(source);
                self.outputs.push(Output::Broadcast(format!("* {name} {text}")));
                Ok(1)
            }
            ChatCmd::TeamMsg(text) => {
                let Some(entity) = source.entity.filter(|&t| self.exists(t)) else {
                    return Err("An entity is required to run this command here".into());
                };
                let team = self.holder_name(entity).and_then(|h| self.board().team_of(&h).cloned());
                let Some(team) = team else {
                    return Err("You must be on a team to message your team".into());
                };
                let receivers: Vec<usize> = (0..self.players.len())
                    .filter(|&i| {
                        Target::Player(i) == entity
                            || self.board().team_of(&self.players[i].name).is_some_and(|t| t.name == team.name)
                    })
                    .collect();
                let text = self.message_text(source, text)?;
                let sender = self.source_display(source);
                let shown = team.formatted();
                for &i in &receivers {
                    let line = if Target::Player(i) == entity {
                        format!("-> {shown} <{sender}> {text}")
                    } else {
                        format!("{shown} <{sender}> {text}")
                    };
                    self.outputs.push(Output::Chat(self.players[i].session.id, line));
                }
                Ok(receivers.len() as i32)
            }
            ChatCmd::List(uuids) => {
                let names: Vec<String> = (0..self.players.len())
                    .map(|i| {
                        if *uuids {
                            let name = &self.players[i].name;
                            format!("{name} ({})", offline_uuid(name))
                        } else {
                            self.display_name(Target::Player(i))
                        }
                    })
                    .collect();
                let n = names.len();
                self.say(format!("There are {n} of a max of {MAX_PLAYERS} players online: {}", names.join(", ")));
                Ok(n as i32)
            }
            ChatCmd::TellRaw(targets, component) => {
                let players = self.players(targets, source)?;
                for &i in &players {
                    let line = self.resolve_text(component, source, Some(Target::Player(i)))?;
                    self.outputs.push(Output::Chat(self.players[i].session.id, line));
                }
                Ok(players.len() as i32)
            }
            ChatCmd::StopSound(targets, kind, sound) => {
                let players = self.players(targets, source)?;
                for &i in &players {
                    self.outputs.push(Output::StopSound(self.players[i].session.id, *kind, sound.clone()));
                }
                self.say(match (kind, sound) {
                    (Some(k), Some(s)) => format!("Stopped sound '{s}' on source '{}'", SOUND_SOURCES[*k]),
                    (Some(k), None) => format!("Stopped all '{}' sounds", SOUND_SOURCES[*k]),
                    (None, Some(s)) => format!("Stopped sound '{s}'"),
                    (None, None) => "Stopped all sounds".into(),
                });
                Ok(players.len() as i32)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn offline_uuids_are_javas() {
        // `UUID.nameUUIDFromBytes("OfflinePlayer:Notch")`.
        assert_eq!(super::offline_uuid("Notch"), "b50ad385-829d-3141-a216-7e7d7539ba7f");
    }
}
