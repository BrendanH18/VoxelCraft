//! v1.14 Track 9: a spectator's click and teleport menu, on the game's own
//! players and levels. `/spectate` shares the camera's rules.

use super::riding::Camera;
use super::{Server, Target};
use crate::entity::mounts::MOB_VEHICLE;
use crate::entity::targets::Key;
use crate::rules::GameMode;
use crate::spectating::{Seen, placement, seen};

impl Server<'_> {
    /// `ServerPlayer.setCamera`'s way to follow `t` from here on.
    pub(super) fn camera_on(&mut self, t: Target) -> Option<Camera> {
        let (l, key) = match t {
            Target::Player(i) => return Some(Camera::Player(self.players[i].session.id)),
            Target::Entity(l, key) => (l, key),
        };
        self.levels[l].entities.ensure_mob_ids();
        match key {
            Key::Mob(i) => Some(Camera::Entity(MOB_VEHICLE | self.levels[l].entities.mobs[i].uid)),
            Key::Cart(i) => Some(Camera::Entity(self.levels[l].entities.minecarts[i].id)),
            // v1.8 Track 6: any other entity, by UUID where it keeps one
            // (given one now, as Java's always have), else by the number it
            // was made with.
            _ => {
                self.holder_name_given(t);
                let level = &self.levels[l];
                match level.entities.target_uuid(key).filter(|u| u.is_some()) {
                    Some(id) => Some(Camera::Holder(id)),
                    None => level.entities.watch_of(level.world.falling_blocks(), key).map(Camera::Watch),
                }
            }
        }
    }

    /// `handleSpectatorAction`: player `i` sees through the entity
    /// its crosshair is on. True if there was one.
    pub fn spectator_click(&mut self, i: usize) -> bool {
        let Some(level) = self.player_level(i) else { return false };
        let me = &*self.players[i].session;
        if me.mode != GameMode::Spectator || me.vitals.is_dead() {
            return false;
        }
        let others = (0..self.players.len()).filter(|&j| {
            j != i && self.player_level(j) == Some(level) && self.player_levels.get(j).is_none_or(|p| p.1)
        });
        let others = others.map(|j| (j, &*self.players[j].session));
        let here = &self.levels[level];
        let Some(found) = seen(here.world, here.entities, me, others) else { return false };
        let (target, pos) = match found {
            Seen::Player(j) => (Target::Player(j), self.players[j].session.player.pos),
            Seen::Entity(key) => {
                let Some(at) = placement(here.world, here.entities, key) else { return false };
                (Target::Entity(level, key), at.pos)
            }
            Seen::TooFar => return false,
        };
        // `isWithinBounds`: nothing beyond the world border.
        if !here.world.border.contains_block(pos.floor().as_ivec3()) {
            return false;
        }
        self.players[i].session.camera = self.camera_on(target);
        true
    }

    /// `handleTeleportToEntityPacket`: a spectator goes to the player
    /// called `name`, in whichever level, looking the way that player looks.
    pub fn spectator_teleport(&mut self, i: usize, name: &str) -> bool {
        let me = &*self.players[i].session;
        if me.mode != GameMode::Spectator || me.vitals.is_dead() {
            return false;
        }
        let Some(j) = self.players.iter().position(|p| p.name == name) else { return false };
        if i == j {
            return false;
        }
        let at = self.placement(Target::Player(j));
        let to = self.dimension_of(Target::Player(j));
        self.players[i].session.camera = None;
        self.players[i].session.player.spectated_eye = None;
        self.move_to(Target::Player(i), to, at.pos, Some(at.rotation)).is_ok()
    }
}
