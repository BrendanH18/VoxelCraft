//! v1.14 Track 9: F3+I (`KeyboardHandler.copyRecreateCommand`): the command
//! that puts the block or entity under the crosshair back, on the
//! clipboard, with its data for a player who may use such commands.

use glam::DVec3;

use super::facts::{block_id, fixed};
use crate::app::Game;
use crate::app::gui::{Clipboard, SystemClipboard};
use crate::world::block::Block;
use voxelcraft::agent::PermissionLevel;
use voxelcraft::entity::PlayerId;
use voxelcraft::nbt::{Compound, Tag};
use voxelcraft::spectating::{self, Seen, seen};

/// `BlockStateParser.serialize`: the id and every property, by name.
fn state_text(id: &str, properties: &[(&str, String)]) -> String {
    if properties.is_empty() {
        return id.to_owned();
    }
    let list: Vec<String> = properties.iter().map(|(name, value)| format!("{name}={value}")).collect();
    format!("{id}[{}]", list.join(","))
}

/// `copyCreateEntityCommand`.
fn summon_command(id: &str, at: DVec3, data: Option<Compound>) -> String {
    let command = format!("/summon {id} {}", at.to_array().map(|v| fixed(v, 2)).join(" "));
    let Some(mut data) = data else { return command };
    data.remove("UUID");
    data.remove("Pos");
    format!("{command} {}", Tag::Compound(data).pretty())
}

impl Game {
    /// `Minecraft.crosshairPickEntity`, for the player at this screen.
    pub(in crate::app) fn crosshair_seen(&self) -> Option<Seen<PlayerId>> {
        let others = self.agents.players.values().filter(|b| b.active).map(|b| (b.id, &b.agent.session));
        seen(&self.world, &self.mobs.entities, &self.session, others)
    }

    /// The type and place of the entity under the crosshair.
    pub(in crate::app) fn crosshair_entity(&self) -> Option<(String, DVec3)> {
        self.seen_place(&self.crosshair_seen()?)
    }

    fn seen_place(&self, seen: &Seen<PlayerId>) -> Option<(String, DVec3)> {
        match *seen {
            Seen::Player(id) => {
                let bot = self.agents.players.values().find(|b| b.id == id)?;
                Some(("minecraft:player".into(), bot.agent.session.player.pos))
            }
            Seen::Entity(key) => {
                let e = &self.mobs.entities;
                let kind = spectating::kind(&self.world, e, key);
                Some((format!("minecraft:{kind}"), spectating::placement(&self.world, e, key)?.pos))
            }
            Seen::TooFar => None,
        }
    }

    /// The command, and what the chat says of it. The game's own level
    /// holds the server's data, a guest only what its host sent; Shift asks
    /// for the player's own side, which here is the same.
    fn recreate_command(&mut self) -> Option<(String, &'static str)> {
        let data = self.own_level() >= PermissionLevel::Gamemasters;
        let server = data && self.lan.client.is_none() && !self.modifiers.shift_key();
        if let Some(seen) = self.crosshair_seen() {
            let (id, at) = self.seen_place(&seen)?;
            let dimension = self.dimension;
            let data = data.then(|| self.with_command_server(None, |server, _| server.seen_data(dimension, &seen)));
            let command = summon_command(&id, at, data.flatten().flatten());
            let side = if server { "server-side entity" } else { "client-side entity" };
            return Some((command, side));
        }
        let (at, _) = self.session.block_target(&self.world)?;
        let block = self.world.get_block(at)?;
        let beside = |d| self.world.get_block(at + d).unwrap_or(Block::AIR);
        let mut state = state_text(&block_id(block), &voxelcraft::commands::blocks::properties_at(block, &beside));
        if data && let Some(mut nbt) = voxelcraft::commands::block_nbt::block_data(&self.world, at) {
            // `saveWithoutMetadata`.
            for key in ["id", "x", "y", "z"] {
                nbt.remove(key);
            }
            state.push_str(&Tag::Compound(nbt).to_snbt());
        }
        let command = format!("/setblock {} {} {} {state}", at.x, at.y, at.z);
        Some((command, if server { "server-side block" } else { "client-side block" }))
    }

    pub(super) fn copy_recreate_command(&mut self) {
        let Some((command, what)) = self.recreate_command() else { return };
        SystemClipboard.set(&command);
        self.debug_say(format!("Copied {what} data to clipboard"));
    }

    #[cfg(test)]
    pub(in crate::app) fn recreate_for_test(&mut self) -> Option<(String, &'static str)> {
        self.recreate_command()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `/setblock` and `/summon` as `KeyboardHandler` formats them.
    #[test]
    fn the_commands_read_as_javas() {
        assert_eq!(state_text("minecraft:stone", &[]), "minecraft:stone");
        let properties = [("facing", "north".to_owned()), ("half", "top".to_owned())];
        assert_eq!(state_text("minecraft:oak_stairs", &properties), "minecraft:oak_stairs[facing=north,half=top]");
        let at = DVec3::new(1.0, 64.125, -3.5);
        assert_eq!(summon_command("minecraft:cow", at, None), "/summon minecraft:cow 1.00 64.13 -3.50");
        let mut data = Compound::new();
        data.put("Pos", Tag::doubles([1.0, 64.0, -3.5]));
        data.put("UUID", Tag::Int(1));
        data.put("Health", Tag::Float(10.0));
        let command = summon_command("minecraft:cow", at, Some(data));
        assert_eq!(command, "/summon minecraft:cow 1.00 64.13 -3.50 {Health: 10.0f}");
    }
}
