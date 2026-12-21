//! v1.7 Track 6: the chat commands (`MsgCommand` and its `/tell` and `/w`,
//! `EmoteCommands`, `TeamMsgCommand` and its `/tm`, `ListPlayersCommand`,
//! `TellRawCommand`) and `/stopsound` (`StopSoundCommand`).
//!
//! Chat lines go out as [`Output::Chat`] and [`Output::Broadcast`], or
//! (v1.8 Track 5) as [`Output::ChatText`] and [`Output::BroadcastText`]
//! when they carry styles, which reach the host's chat, split-screen seats
//! (who share it) and LAN guests (`Packet::Chat`, `Packet::StyledChat`) as
//! `/say`'s do; CLI agents read none. Java's chat signing, filtering and
//! narration have no counterpart here.

use super::reader::{Parse, Reader};
use super::selector::{PLAYERS, Selector};
use super::text::Component;
use super::{Output, SOUND_SOURCES, Server, Source, Target};
use crate::agent::PermissionLevel;
use crate::text::{ClickEvent, HoverEvent, Style, Text};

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

/// v1.8 Track 5: a player's `getDisplayName` with its styles: the team's
/// prefix, suffix and colour, hovering to show the player, Shift-click to
/// insert their name, a click to suggest `/tell` to them
/// (`Player.decorateDisplayNameComponent`).
pub fn player_display(board: &crate::scoreboard::Scoreboard, name: &str) -> Text {
    let hover = HoverEvent::ShowEntity {
        kind: "minecraft:player".into(),
        uuid: offline_uuid(name),
        name: Some(Text::plain(name)),
    };
    let style = Style::default()
        .with_hover(hover)
        .with_click(ClickEvent::SuggestCommand(format!("/tell {name} ")))
        .with_insertion(name);
    board.decorated_text(name).under(&style)
}

/// A non-player display name, shared with gameplay loot contexts.
pub(crate) fn entity_display(
    board: Option<&crate::scoreboard::Scoreboard>,
    kind: &str,
    holder: Option<&str>,
    text: Text,
) -> Text {
    let uuid = holder.unwrap_or("00000000-0000-0000-0000-000000000000");
    let hover =
        HoverEvent::ShowEntity { kind: crate::loot_data::full_id(kind), uuid: uuid.into(), name: Some(text.clone()) };
    let style = Style::default().with_hover(hover).with_insertion(uuid);
    let shown = match holder.and_then(|h| board?.team_of(h)) {
        Some(team) => team.format_name_text(&text),
        None => text,
    };
    shown.under(&style)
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

    /// v1.8 Track 5: `Entity.getDisplayName` with its styles: the team's
    /// prefix, suffix and colour (`PlayerTeam.formatNameForTeam`), the
    /// entity's hover text and its insertion (a player's name, another
    /// entity's UUID), and for a player the click that suggests `/tell`
    /// (`Player.decorateDisplayNameComponent`).
    pub fn display_text(&self, t: Target) -> Text {
        let name = self.name(t);
        let text = match t {
            Target::Player(_) => return player_display(self.board(), &name),
            Target::Entity(level, crate::entity::targets::Key::Mob(index)) => {
                self.levels[level].entities.mobs.get(index).and_then(|m| m.name.text())
            }
            _ => None,
        }
        .unwrap_or_else(|| Text::plain(name.as_str()));
        entity_display(Some(self.board()), &self.type_of(t), self.holder_name(t).as_deref(), text)
    }

    /// `CommandSourceStack.getDisplayName`.
    pub(super) fn source_display(&self, source: &Source) -> Text {
        match source.entity.filter(|&t| self.exists(t)) {
            Some(t) => self.display_text(t),
            None => Text::plain(self.source_name.clone().unwrap_or_else(|| "Server".into())),
        }
    }

    /// `MessageArgument.resolveComponent`: selectors in the text become
    /// the names they find when the source may use selectors
    /// (`ComponentUtils.formatList`: display names with grey commas).
    pub(super) fn message_text(&mut self, source: &Source, text: &str) -> Result<Text, String> {
        if source.level < PermissionLevel::Gamemasters || !text.contains('@') {
            return Ok(Text::plain(text));
        }
        let names: Vec<String> = self.players.iter().map(|p| p.name.clone()).collect();
        let mut out = Text::new();
        let mut at = 0;
        while let Some(i) = text[at..].find('@').map(|i| i + at) {
            out.append(&Text::plain(&text[at..i]));
            let mut r = Reader::new(&text[i..], &names);
            match Selector::parse(&mut r, super::selector::ENTITIES) {
                Ok(s) => {
                    let found = self.optional(&s, source)?;
                    out.append(&self.name_list(&found));
                    at = i + r.at;
                }
                // `ERROR_MISSING_SELECTOR_TYPE`, `ERROR_UNKNOWN_SELECTOR_TYPE`:
                // the `@` is text.
                Err(e) if e.message == "Missing selector type" || e.message.starts_with("Unknown selector type") => {
                    out.append(&Text::plain("@"));
                    at = i + 1;
                }
                Err(e) => return Err(e.message),
            }
        }
        out.append(&Text::plain(&text[at..]));
        Ok(out)
    }

    /// `ComponentUtils.formatList(entities, Entity::getDisplayName)`:
    /// display names joined by `DEFAULT_SEPARATOR`, a grey comma.
    pub(super) fn name_list(&self, found: &[Target]) -> Text {
        let mut out = Text::new();
        for (n, t) in found.iter().enumerate() {
            if n > 0 {
                out.push(", ", &Style::color(crate::text::GRAY));
            }
            out.append(&self.display_text(*t));
        }
        out
    }

    /// A chat line for one player.
    pub(super) fn tell(&mut self, player: usize, line: Text) {
        let id = self.players[player].session.id;
        self.outputs.push(if line.is_styled() {
            Output::ChatText(id, line)
        } else {
            Output::Chat(id, line.into_string())
        });
    }

    /// A chat line for everyone.
    pub(super) fn tell_all(&mut self, line: Text) {
        self.outputs.push(if line.is_styled() {
            Output::BroadcastText(line)
        } else {
            Output::Broadcast(line.into_string())
        });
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
                // `ChatTypeDecoration.incomingDirectMessage` and
                // `outgoingDirectMessage`: grey and italic.
                let whisper = Style::color(crate::text::GRAY).with_italic(true);
                for &i in &players {
                    // `MSG_COMMAND_OUTGOING` to the sender, `…_INCOMING` to them.
                    if let Some(me) = from {
                        let to = self.display_text(Target::Player(i));
                        self.tell(me, Text::translate("You whisper to %s: %s", &[to, text.clone()], &whisper));
                    }
                    let line = Text::translate("%s whispers to you: %s", &[sender.clone(), text.clone()], &whisper);
                    self.tell(i, line);
                }
                Ok(players.len() as i32)
            }
            ChatCmd::Me(text) => {
                let text = self.message_text(source, text)?;
                let name = self.source_display(source);
                // `chat.type.emote`.
                self.tell_all(Text::translate("* %s %s", &[name, text], &crate::text::EMPTY));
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
                // `TeamMsgCommand.SUGGEST_STYLE` over the team's name.
                let suggest = Style::default()
                    .with_hover(HoverEvent::ShowText(Text::plain("Message Team")))
                    .with_click(ClickEvent::SuggestCommand("/teammsg ".into()));
                let shown = team.formatted_text().under(&suggest);
                for &i in &receivers {
                    // `chat.type.team.sent` and `chat.type.team.text`.
                    let template = if Target::Player(i) == entity { "-> %s <%s> %s" } else { "%s <%s> %s" };
                    let line =
                        Text::translate(template, &[shown.clone(), sender.clone(), text.clone()], &crate::text::EMPTY);
                    self.tell(i, line);
                }
                Ok(receivers.len() as i32)
            }
            ChatCmd::List(uuids) => {
                // `ListPlayersCommand` uses the whole server's PlayerList.
                // Keep the game's host-first, then name order across levels.
                let mut online: Vec<_> = self.players.iter().map(|p| p.name.as_str()).collect();
                if !self.list_elsewhere.is_empty() {
                    online.extend_from_slice(&self.list_elsewhere);
                    online[usize::from(!self.no_host)..].sort_unstable();
                }
                let names: Vec<String> = online
                    .into_iter()
                    .map(|name| {
                        if *uuids { format!("{name} ({})", offline_uuid(name)) } else { self.board().decorated(name).0 }
                    })
                    .collect();
                let n = names.len();
                let max = self.max_players.unwrap_or(MAX_PLAYERS);
                self.answer(format!("There are {n} of a max of {max} players online: {}", names.join(", ")));
                Ok(n as i32)
            }
            ChatCmd::TellRaw(targets, component) => {
                let players = self.players(targets, source)?;
                for &i in &players {
                    let line = self.resolve_component(component, source, Some(Target::Player(i)))?;
                    self.tell(i, line);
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
