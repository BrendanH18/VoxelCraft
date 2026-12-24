//! Map entities in commands. Both forms of summon use the same position,
//! identity and NBT rules. Only a direct /summon prints feedback.

use glam::DVec3;

use super::reader::Position;
use super::{SERVER_CALLER, Server, Source, Target};
use crate::agent::PermissionLevel;
use crate::entity::display::{self, Body, Kind, Picture};
use crate::entity::targets::Key;
use crate::nbt::{Compound, Tag};

pub(super) fn ids() -> impl Iterator<Item = String> {
    Kind::ALL.into_iter().map(|kind| kind.id().into())
}

impl Server<'_> {
    pub(super) fn summon_display(
        &mut self,
        source: &Source,
        kind: Kind,
        pos: Position,
        nbt: Option<&Compound>,
    ) -> Result<i32, String> {
        let target = self.new_display(source, kind, pos.resolve(&self.at(source)), nbt)?;
        self.say(format!("Summoned new {}", self.name(target)));
        Ok(1)
    }

    pub(super) fn new_display(
        &mut self,
        source: &Source,
        kind: Kind,
        pos: DVec3,
        nbt: Option<&Compound>,
    ) -> Result<Target, String> {
        let l = self.source_level(source)?;
        self.summonable_at(l, pos)?;
        let id = nbt.and_then(|n| n.get("UUID")).and_then(display::uuid).filter(|u| u.is_some());
        if let Some(id) = id
            && (self.levels.iter().any(|level| level.entities.find_uuid(id).is_some())
                || self.players.iter().any(|p| p.session.profile_uuid == id))
        {
            return Err("Unable to summon entity due to duplicate UUIDs".into());
        }
        let entities = &mut *self.levels[l].entities;
        let i = entities.displays.len();
        let key = entities.spawn_display(kind, pos);
        if let Some(id) = id {
            entities.displays[i].uuid = id;
        }
        // /summon places the entity at the command's coordinates even
        // when its tag contains Pos. The command can supply Rotation.
        let mut data = nbt.cloned().unwrap_or_default();
        data.put("Pos", Tag::doubles(pos.to_array()));
        self.apply_display(l, i, &data, true);
        Ok(Target::Entity(l, key))
    }

    pub(super) fn apply_display(&mut self, l: usize, i: usize, data: &Compound, fresh: bool) {
        // Entity.load installs the name, tags and position first. Text
        // can refer to those fields through @s on the very same summon.
        let level = &mut self.levels[l];
        let e = &mut level.entities.displays[i];
        let previous = match e.display().map(|d| &d.picture) {
            Some(Picture::Text(t)) => Some(t.text.clone()),
            _ => None,
        };
        e.apply(data, previous, fresh);
        if e.kind() != Kind::Text {
            return;
        }
        // Display.TextDisplay resolves scores, selectors and NBT once,
        // keeping the previous component if the read fails.
        let Some(tag) = data.get("text") else { return };
        let target = Target::Entity(l, Key::Display(i));
        let source = Source {
            entity: Some(target),
            pos: e.pos,
            rotation: e.rotation,
            eyes: false,
            dimension: level.dimension,
            caller: SERVER_CALLER,
            level: PermissionLevel::Gamemasters,
        };
        let value = super::stack_nbt::tag_json(tag);
        if let Ok(c) = super::text::from_value(&value, &[], 0)
            && let Ok(text) = self.resolve_component(&c, &source, Some(target))
            && let Body::Display(d) = &mut self.levels[l].entities.displays[i].body
            && let Picture::Text(t) = &mut d.picture
        {
            t.text = text;
        }
    }
}
