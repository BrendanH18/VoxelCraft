//! Java 26.4 SignBlockEntity.executeClickCommandsIfPresent. The caller
//! supplies only a player index. The sign and its actions come from that
//! player's one-use, authoritative block interaction.

use glam::DVec3;
use serde_json::Value;
use std::sync::Arc;

use super::dialog::Shown;
use super::{Output, Server, Source, Target, TitleChange};
use crate::agent::PermissionLevel;
use crate::dialog;
use crate::text::{ClickEvent, RED, Text};

impl Server<'_> {
    /// Process all four roots in line order. Keep the original side even
    /// if an earlier line moves the player or replaces the sign.
    pub fn run_sign_click(&mut self, player: usize) {
        let Some(p) = self.players.get(player) else { return };
        let id = p.session.id;
        let target = Target::Player(player);
        let world = self.player_level(player).map(|level| &*self.levels[level].world);
        let Some(click) = self.players[player].session.take_sign_click(world) else { return };
        if !self.in_level(target, click.dimension) {
            return;
        }
        if !click.enabled {
            let text = Text::colored("Click actions are disabled for this sign", RED);
            self.outputs.push(Output::Title(id, TitleChange::ActionBar(text)));
            return;
        }
        let name = self.players[player].name.clone();
        let source = Source {
            entity: Some(target),
            pos: click.pos.as_dvec3() + DVec3::splat(0.5),
            rotation: [0.0; 2],
            eyes: false,
            dimension: click.dimension,
            caller: player,
            level: PermissionLevel::Gamemasters,
        };
        for action in click.actions.into_iter().flatten() {
            match action.event() {
                Some(ClickEvent::RunCommand(command)) => self.sign_command(&source, &name, command),
                Some(ClickEvent::ShowDialog(_)) => {
                    if let Some(shown) = action.argument("dialog").and_then(|v| self.sign_dialog(v)) {
                        self.outputs.push(Output::Dialog(id, Some(shown)));
                    }
                }
                Some(ClickEvent::Custom(key, _)) => {
                    let Ok(id) = dialog::identifier(key) else { continue };
                    let payload = action.argument("payload").cloned();
                    self.outputs.push(Output::SignCustom(name.clone(), id, payload));
                }
                _ => {}
            }
        }
    }

    fn sign_dialog(&self, value: &Value) -> Option<Shown> {
        if let Some(key) = value.as_str() {
            let id = dialog::identifier(key).ok()?;
            let current;
            let registry = match self.dialogs {
                Some(r) => r,
                None => {
                    current = dialog::Registry::current();
                    &current
                }
            };
            let dialog = registry.get(&id)?.clone();
            Some(Shown { id: Some(id), inline: None, dialog, owner: None })
        } else {
            Some(Shown {
                id: None,
                inline: Some(value.clone()),
                dialog: Arc::new(dialog::parse(value).ok()?),
                owner: None,
            })
        }
    }
}
