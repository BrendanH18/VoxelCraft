//! Java 26.4 SetLoreFunction and the ListOperation used by ItemLore.

use std::sync::Arc;

use serde_json::Value;

use super::{Ctx, EntityView, Who, field, string};
use crate::commands::data::CommandStorage;
use crate::commands::reader::{At, Position};
use crate::commands::selector::Selector;
use crate::commands::text::item::{self, Failure, Lookup, Resolver};
use crate::inventory::Stack;
use crate::inventory::components::MAX_FIELD;
use crate::inventory::extra::MAX_LORE;
use crate::nbt::Compound;
use crate::scoreboard::Scoreboard;
use crate::text::Text;

/// Server data used by gameplay rolls while a level is mutably borrowed.
/// Player views carry identity even for block interactions whose session
/// knows only its numeric player id. Scores are copied only on a change.
#[derive(Debug)]
pub struct GameText {
    pub(crate) board: Arc<Scoreboard>,
    pub(crate) storage: CommandStorage,
    pub(crate) players: Vec<EntityView>,
    pub(crate) entities: Vec<EntityView>,
}

impl GameText {
    pub fn new(
        previous: Option<&Self>,
        board: &Scoreboard,
        storage: &CommandStorage,
        mut players: Vec<EntityView>,
    ) -> Self {
        let board = previous
            .filter(|old| old.board.revision == board.revision)
            .map_or_else(|| Arc::new(board.clone()), |old| old.board.clone());
        for player in &mut players {
            player.team = player.holder.as_deref().and_then(|h| board.team_of(h)).map(|team| team.name.clone());
        }
        Self { board, storage: storage.clone(), players, entities: Vec::new() }
    }

    pub(crate) fn player(&self, handle: u64) -> Option<&EntityView> {
        self.players.iter().find(|p| p.handle == handle)
    }

    /// Only tables that can select beyond their participants and players
    /// need these targets. Keep the same order that command selectors use.
    pub fn add_level(&mut self, dimension: crate::world::terrain::Dimension, entities: &crate::entity::Entities) {
        use crate::entity::targets::Key;
        let dimension = crate::commands::parse::dimension_id(dimension);
        for key in entities.targets() {
            let Some(at) = entities.target_placement(key) else { continue };
            let mut view = if let Key::Mob(i) = key {
                entities.mobs[i].loot_view()
            } else {
                EntityView {
                    kind: super::full_id(&entities.target_type(key)),
                    custom_name: Some(entities.target_name(key)),
                    holder: entities.target_uuid(key).filter(|uuid| uuid.is_some()).map(|u| u.to_string()),
                    tags: entities.target_tags(key).unwrap_or_default().iter().map(String::from).collect(),
                    ..Default::default()
                }
            };
            view.dimension = dimension.into();
            view.pos = at.pos;
            view.rotation = at.rotation;
            view.bounds = Some(at.aabb);
            view.team = view.holder.as_deref().and_then(|h| self.board.team_of(h)).map(|team| team.name.clone());
            self.entities.push(view);
        }
    }
}

/// Only pay for these views when a game table can apply a contextual
/// set_lore, directly or via a named modifier. References are scanned
/// once in their own registry, so cycles need no special treatment.
pub(crate) fn game_text_scope(data: &super::Registries) -> Scope {
    use super::HolderSet;
    use super::function::{Function, Kind};
    use super::table::{Entry, EntryKind, Table, TableRef};
    fn function(f: &Function) -> Scope {
        match &f.kind {
            Kind::SetLore(l) if l.entity.is_some() && !l.lines.is_empty() => {
                if l.lines.iter().any(selects_entities) {
                    Scope::Entities
                } else {
                    Scope::Players
                }
            }
            Kind::Sequence(HolderSet::List(fs)) => fs.iter().map(function).max().unwrap_or_default(),
            Kind::Filtered(_, yes, no) => {
                yes.as_deref().map(function).max(no.as_deref().map(function)).unwrap_or_default()
            }
            _ => Scope::None,
        }
    }
    fn entry(e: &Entry) -> Scope {
        let nested = match &e.kind {
            EntryKind::Alternatives(children) | EntryKind::Group(children) | EntryKind::Sequence(children) => {
                children.iter().map(entry).max()
            }
            EntryKind::Table(HolderSet::List(refs), _) => refs
                .iter()
                .filter_map(|t| match t {
                    TableRef::Inline(t) => Some(table(t)),
                    TableRef::Id(_) => None,
                })
                .max(),
            _ => None,
        };
        nested.max(e.modifier.as_ref().map(function)).unwrap_or_default()
    }
    fn table(t: &Table) -> Scope {
        let pools = t
            .pools
            .iter()
            .map(|p| p.modifier.as_ref().map(function).max(p.entries.iter().map(entry).max()).unwrap_or_default());
        pools.max().max(t.modifier.as_ref().map(function)).unwrap_or_default()
    }
    if data.loot_tables.is_empty() {
        return Scope::None;
    }
    data.loot_tables
        .values()
        .map(|t| table(t))
        .chain(data.item_modifiers.values().map(function))
        .max()
        .unwrap_or_default()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Scope {
    #[default]
    None,
    Players,
    Entities,
}

/// A selector nested in interpreted NBT isn't known until the roll.
fn selects_entities(value: &Value) -> bool {
    match value {
        Value::Array(a) => a.iter().any(selects_entities),
        Value::Object(o) => {
            o.get("interpret") == Some(&Value::Bool(true))
                || o.iter().any(|(key, v)| {
                    (matches!(key.as_str(), "selector" | "entity" | "name")
                        && v.as_str().is_some_and(|s| s.starts_with("@e") || s.starts_with("@n") || s.len() == 36))
                        || selects_entities(v)
                })
        }
        _ => false,
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SetLore {
    pub(super) entity: Option<Who>,
    lines: Vec<Value>,
    mode: Mode,
}

#[derive(Clone, Debug, PartialEq)]
enum Mode {
    ReplaceAll,
    Append,
    Insert(usize),
    ReplaceSection { offset: usize, size: Option<usize> },
}

impl SetLore {
    pub(super) fn parse(v: &Value) -> Result<Self, String> {
        let entity = v.get("entity").map(Who::parse).transpose()?;
        let list = field(v, "lore")?.as_array().ok_or("lore must be a list")?;
        if list.len() > MAX_LORE {
            return Err(format!("lore: list too long: {} > {MAX_LORE}", list.len()));
        }
        let lines = list.iter().cloned().map(item::component).collect::<Result<_, _>>()?;
        let index = |key: &str, max: usize| {
            v.get(key)
                .map(|n| {
                    n.as_u64()
                        .filter(|n| *n <= max as u64)
                        .map(|n| n as usize)
                        .ok_or_else(|| format!("Expected {key} in range [0;{max}]"))
                })
                .transpose()
        };
        let offset = || index("offset", i32::MAX as usize).map(Option::unwrap_or_default);
        let mode = match string(v, "mode")? {
            "replace_all" => Mode::ReplaceAll,
            "append" => Mode::Append,
            "insert" => Mode::Insert(offset()?),
            "replace_section" => Mode::ReplaceSection { offset: offset()?, size: index("size", MAX_LORE)? },
            other => return Err(format!("Unknown list operation: {other}")),
        };
        Ok(Self { entity, lines, mode })
    }

    pub(super) fn apply(&self, stack: &mut Stack, ctx: &mut Ctx) {
        let len = stack.extra.map_or(0, |e| e.lore.len());
        let (start, remove) = match self.mode {
            Mode::ReplaceAll => (0, len),
            Mode::Append => (len, 0),
            Mode::Insert(offset) => (offset, 0),
            Mode::ReplaceSection { offset, size } => (offset, size.unwrap_or(self.lines.len())),
        };
        let end = (start + remove).min(len);
        // An impossible operation keeps the old list whole.
        if start > len || len - (end - start) + self.lines.len() > MAX_LORE {
            return;
        }
        let lines = match self.entity.and_then(|who| ctx.entity(who)) {
            None => self.lines.iter().map(Value::to_string).collect(),
            Some(entity) => ctx.env.resolve_item_text(entity, &self.lines).unwrap_or_else(|| {
                let source = ctx.env.loot_text().and_then(|data| data.player(entity.handle)).unwrap_or(entity);
                Resolver::new(Views { ctx, source }).lines(&self.lines)
            }),
        };
        let mut extra = stack.extra.map(|e| e.get().clone()).unwrap_or_default();
        extra.lore.splice(start..end, lines);
        if let Ok(updated) = extra.intern_with_limit(MAX_FIELD) {
            stack.extra = updated;
        }
    }
}

/// A table rolled by the simulation has the entities of its loot
/// context, with the environment supplying additional world data.
struct Views<'s, 'a> {
    ctx: &'s mut Ctx<'a>,
    source: &'a EntityView,
}

impl<'a> Lookup for Views<'_, 'a> {
    type Entity = &'a EntityView;

    fn current(&self) -> Option<Self::Entity> {
        Some(self.source)
    }

    fn select(&mut self, selector: &Selector, work: &mut u64) -> Result<Vec<Self::Entity>, Failure> {
        Ok(selector.find_loot(self.ctx, self.source, work))
    }

    fn display(&self, entity: Self::Entity) -> Text {
        let board = self.ctx.env.loot_text().map(|data| data.board.as_ref());
        if super::short_id(&entity.kind) == "player" {
            return match (board, &entity.holder) {
                (Some(board), Some(name)) => crate::commands::player_display(board, name),
                _ => entity.display_name(),
            };
        }
        crate::commands::entity_display(board, &entity.kind, entity.holder.as_deref(), entity.display_name())
    }

    fn holder(&self, entity: Self::Entity) -> Option<String> {
        entity.holder.clone()
    }

    fn score(&self, holder: &str, objective: &str) -> Text {
        if let Some(data) = self.ctx.env.loot_text() {
            return item::formatted_score(&data.board, holder, objective);
        }
        self.ctx.env.score(holder, objective).map_or_else(Text::new, |n| Text::plain(n.to_string()))
    }

    fn entity(&self, entity: Self::Entity) -> Option<Compound> {
        Some(entity.text_data(self.ctx.env))
    }

    fn block(&self, pos: Position) -> Option<Compound> {
        let at = At { pos: self.source.pos, rotation: self.source.rotation, anchor: 0.0 };
        self.ctx.env.block_entity_nbt(pos.block(&at))
    }

    fn storage(&self, id: &str) -> Option<Compound> {
        self.ctx.env.storage(id).or_else(|| self.ctx.env.loot_text().map(|data| data.storage.get(id)))
    }
}

impl EntityView {
    /// Selectors and NBT text use the same data. A command-backed roll
    /// supplies full entity NBT. A simulation roll retains the common
    /// fields in its entity view without copying inventories every tick.
    pub(crate) fn text_data(&self, env: &dyn super::Env) -> Compound {
        env.entity_nbt(self).unwrap_or_else(|| self.snapshot_data())
    }

    pub(super) fn snapshot_data(&self) -> Compound {
        use crate::nbt::Tag;
        let mut data = Compound::new();
        data.put("Pos", Tag::doubles(self.pos.to_array()));
        data.put("Motion", Tag::doubles((self.velocity / 20.0).to_array()));
        data.put("Rotation", Tag::List(self.rotation.map(|a| Tag::Float(a as f32)).to_vec()));
        data.put("OnGround", Tag::bool(self.flags.on_ground));
        if let Some(mob) = self.mob_flags {
            crate::commands::entity_nbt::write_mob_flags(&mut data, mob);
        }
        if !self.tags.is_empty() {
            data.put("Tags", Tag::List(self.tags.iter().cloned().map(Tag::String).collect()));
        }
        if let Some(player) = &self.player {
            data.put("XpLevel", Tag::Int(player.level));
            data.put("foodLevel", Tag::Int(player.food));
            data.put("foodSaturationLevel", Tag::Float(player.saturation));
            if let Some(item) = self.equipment[0] {
                data.put("SelectedItem", Tag::Compound(crate::commands::entity_nbt::stack_tag(&item)));
            }
        } else if self.custom_name.is_some() || self.styled_name.text().is_some() {
            data.put("CustomName", crate::text::to_tag(&self.display_name()));
        }
        data
    }

    pub(crate) fn display_name(&self) -> Text {
        if let Some(text) = self.styled_name.text() {
            return text;
        }
        if let Some(name) = &self.custom_name {
            return Text::plain(name);
        }
        if super::short_id(&self.kind) == "player"
            && let Some(name) = &self.holder
        {
            return Text::plain(name);
        }
        Text::plain(crate::entity::targets::title_case(super::short_id(&self.kind)))
    }
}
