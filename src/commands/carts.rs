//! v1.14 Track 19: minecarts in commands: the block a command shows in one
//! (`AbstractMinecart`'s `DisplayState` and `DisplayOffset`, read and
//! written by `/data`), and `/summon` of the kinds the game has.

use super::blocks::{from_java_state, properties, state_codec, state_java_id};
use super::reader::Position;
use super::{Server, Source, Target};
use crate::entity::custom::full_id;
use crate::entity::minecart::{CartKind, Minecart};
use crate::entity::targets::Key;
use crate::nbt::{Compound, Tag};
use crate::world::block::Block;

/// The minecarts' entity ids and kinds (Java's `spawner_minecart` isn't in
/// the game).
pub(super) const KINDS: [(&str, CartKind); 6] = [
    ("minecart", CartKind::Rideable),
    ("chest_minecart", CartKind::Chest),
    ("command_block_minecart", CartKind::CommandBlock),
    ("furnace_minecart", CartKind::Furnace),
    ("hopper_minecart", CartKind::Hopper),
    ("tnt_minecart", CartKind::Tnt),
];

/// The minecart an entity id names, with or without `minecraft:`.
pub(super) fn from_id(id: &str) -> Option<CartKind> {
    let path = id.strip_prefix("minecraft:").unwrap_or(id);
    KINDS.iter().find(|(name, _)| *name == path).map(|(_, kind)| *kind)
}

/// `BlockState.CODEC`: a block in its default state is its id alone.
pub(crate) fn state_tag(b: Block) -> Tag {
    let id = full_id(state_java_id(b).unwrap_or("air"));
    if from_java_state(&id, &[]) == b {
        return Tag::String(id);
    }
    let mut out = Compound::new();
    out.put("id", Tag::String(id));
    let mut props = Compound::new();
    for (key, value) in properties(b) {
        props.put(key, Tag::String(value.into()));
    }
    out.put("properties", Tag::Compound(props));
    Tag::Compound(out)
}

/// Reads [`state_tag`]'s; `None` for what is no block state.
pub(crate) fn state_from_tag(tag: &Tag) -> Option<Block> {
    let json = match tag {
        Tag::String(id) => serde_json::Value::String(id.clone()),
        Tag::Compound(c) => {
            let named = c.compound("properties").into_iter().flat_map(|p| p.iter());
            let named = named.filter_map(|(k, v)| match v {
                Tag::String(v) => Some((k.to_string(), serde_json::Value::String(v.clone()))),
                _ => None,
            });
            serde_json::json!({"id": c.string("id")?, "properties": named.collect::<serde_json::Map<_, _>>()})
        }
        _ => return None,
    };
    state_codec(&json, "DisplayState").ok()
}

/// `AbstractMinecart.addAdditionalSaveData`, but for what the game doesn't
/// keep (`FlippedRotation`, `HasTicked`).
pub(super) fn cart_tag(cart: &Minecart, out: &mut Compound) {
    if !cart.kind.is_minecart() {
        return;
    }
    if let Some(block) = cart.display.block {
        out.put("DisplayState", state_tag(block));
    }
    if let Some(offset) = cart.display.offset {
        out.put("DisplayOffset", Tag::Int(offset));
    }
}

/// `AbstractMinecart.readAdditionalSaveData`.
pub(super) fn apply_cart(cart: &mut Minecart, new: &Compound) {
    cart.set_display(new.get("DisplayState").and_then(state_from_tag), new.int("DisplayOffset"));
}

impl Server<'_> {
    /// `/summon` of a minecart.
    pub(super) fn summon_cart(
        &mut self,
        source: &Source,
        kind: CartKind,
        pos: Position,
        nbt: Option<&Compound>,
    ) -> Result<i32, String> {
        let level = self.source_level(source)?;
        let pos = pos.resolve(&self.at(source));
        self.summonable_at(level, pos)?;
        let entities = &mut *self.levels[level].entities;
        entities.spawn_cart(kind, pos);
        let key = Key::Cart(entities.minecarts.len() - 1);
        // The NBT loads over the new cart, which stays where it was summoned.
        if let Some(nbt) = nbt {
            let mut nbt = nbt.clone();
            nbt.remove("Pos");
            let t = Target::Entity(level, key);
            let old = self.entity_data(t);
            let mut new = old.clone();
            new.merge(&nbt);
            self.set_entity_data(t, &old, &new)?;
        }
        let name = self.levels[level].entities.target_name(key);
        self.say(format!("Summoned new {name}"));
        Ok(1)
    }
}
