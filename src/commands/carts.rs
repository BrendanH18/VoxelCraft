//! Minecart commands share the native display, engine, hopper, TNT,
//! command block and spawner fields between `/summon` and `/data`.

use super::blocks::{from_java_state, properties, state_codec, state_java_id};
use super::entity_nbt::changed;
use super::reader::Position;
use super::{Server, Source, Target};
use crate::entity::custom::full_id;
use crate::entity::minecart::{CartKind, Minecart};
use crate::entity::targets::Key;
use crate::nbt::{Compound, Tag};
use crate::world::block::Block;

/// The minecarts' entity ids and kinds.
pub(super) const KINDS: [(&str, CartKind); 7] = [
    ("minecart", CartKind::Rideable),
    ("chest_minecart", CartKind::Chest),
    ("command_block_minecart", CartKind::CommandBlock),
    ("furnace_minecart", CartKind::Furnace),
    ("hopper_minecart", CartKind::Hopper),
    ("spawner_minecart", CartKind::Spawner),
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

/// `AbstractMinecart.addAdditionalSaveData` and the moving block's own fields.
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
    out.put("FlippedRotation", Tag::bool(cart.flipped));
    match cart.kind {
        CartKind::Furnace => {
            out.put("Fuel", Tag::Short(cart.fuel as i16));
            out.put("PushX", Tag::Double(cart.push.x));
            out.put("PushZ", Tag::Double(cart.push.z));
        }
        CartKind::Hopper => {
            out.put("Enabled", Tag::bool(!cart.disabled));
        }
        CartKind::Tnt => {
            out.put("fuse", Tag::Int(cart.fuse.map_or(-1, i32::from)));
            if cart.explosion_power != 4. {
                out.put("explosion_power", Tag::Float(cart.explosion_power));
            }
            if cart.explosion_speed_factor != 1. {
                out.put("explosion_speed_factor", Tag::Float(cart.explosion_speed_factor));
            }
        }
        CartKind::CommandBlock => {
            let mut map = serde_json::Map::new();
            cart.command_block.save(&mut map);
            super::block_nbt::CommandBlocks::write_fields(out, map);
        }
        _ => {}
    }
    if let Some(c) = cart.cage.as_deref() {
        if let Some(kind) = c.mob {
            super::spawner_nbt::put_spawn_data(out, kind);
        }
        for (key, value) in [
            ("Delay", c.delay),
            ("MinSpawnDelay", c.min_delay),
            ("MaxSpawnDelay", c.max_delay),
            ("SpawnCount", c.spawn_count),
            ("MaxNearbyEntities", c.max_nearby),
            ("RequiredPlayerRange", c.player_range),
            ("SpawnRange", c.spawn_range),
        ] {
            out.put(key, Tag::Short(value));
        }
    }
}

/// `AbstractMinecart.readAdditionalSaveData`.
pub(super) fn apply_cart(cart: &mut Minecart, old: &Compound, new: &Compound) {
    if !cart.kind.is_minecart() {
        return;
    }
    if changed(old, new, "DisplayState") || changed(old, new, "DisplayOffset") {
        cart.set_display(new.get("DisplayState").and_then(state_from_tag), new.int("DisplayOffset"));
    }
    cart.flipped = new.boolean("FlippedRotation").unwrap_or(false);
    let number = |key, default| new.number(key).filter(|v| v.is_finite()).unwrap_or(default);
    match cart.kind {
        CartKind::Furnace => {
            cart.fuel = new.get("Fuel").and_then(Tag::as_i16).unwrap_or(0).max(0) as u16;
            cart.fuel = cart.fuel.min(crate::entity::minecart::MAX_FUEL);
            cart.push = glam::DVec3::new(number("PushX", 0.), 0., number("PushZ", 0.));
        }
        CartKind::Hopper => cart.disabled = !new.boolean("Enabled").unwrap_or(true),
        CartKind::Tnt => {
            cart.fuse = new.int("fuse").filter(|&n| n >= 0).map(|n| n.min(i32::from(u16::MAX)) as u16);
            cart.explosion_power = number("explosion_power", 4.).clamp(0., 128.) as f32;
            cart.explosion_speed_factor = number("explosion_speed_factor", 1.).clamp(0., 128.) as f32;
        }
        CartKind::CommandBlock => {
            cart.command_block =
                crate::world::command_block::Base::load(&super::block_nbt::CommandBlocks::read_fields(new));
        }
        _ => {}
    }
}

pub(super) fn apply_cage(cart: &mut Minecart, new: &Compound) -> Result<(), String> {
    if let Some(c) = cart.cage.as_deref_mut() {
        c.mob = super::spawner_nbt::wanted(new)?;
        let read = |k, fallback| new.get(k).and_then(Tag::as_i16).unwrap_or(fallback);
        c.delay = read("Delay", 20);
        c.min_delay = read("MinSpawnDelay", 200);
        c.max_delay = read("MaxSpawnDelay", 800);
        c.spawn_count = read("SpawnCount", 4);
        c.max_nearby = read("MaxNearbyEntities", 6);
        c.player_range = read("RequiredPlayerRange", 16);
        c.spawn_range = read("SpawnRange", 4);
    }
    Ok(())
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
        let uuid = self.summon_uuid(level, nbt)?;
        if kind == CartKind::Spawner
            && let Some(nbt) = nbt
        {
            super::spawner_nbt::wanted(nbt)?;
        }
        let entities = &mut *self.levels[level].entities;
        entities.spawn_cart(kind, pos);
        let key = Key::Cart(entities.minecarts.len() - 1);
        if let Some(id) = uuid {
            *entities.target_uuid_mut(key).expect("the new cart") = id;
        }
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
