//! How the game's things look to a mod, in events and in operations alike.
//! Every operation that takes or returns one of these goes through here, so
//! what one hands out another takes back.
//!
//! - A block is `{"id": "minecraft:oak_stairs", "properties": {"facing":
//!   "north"}}`. Where a mod gives one, `"minecraft:oak_stairs"` and
//!   `"minecraft:oak_stairs[facing=north]"` do too.
//! - An item is `{"id": "minecraft:diamond_sword", "count": 1, "components":
//!   {"minecraft:damage": 5}}`, with the components `/data` shows; an empty
//!   slot is null. Where a mod gives one, `"minecraft:diamond_sword"` does too.
//! - A player or an entity is its UUID.

use serde_json::{Map, Value, json};

use super::{events, limits};
use crate::commands::blocks::{BlockArg, BlockTest};
use crate::commands::reader::Reader;
use crate::commands::{Server, Target, entity_nbt, offline_uuid, stack_nbt};
use crate::entity::holder::Uuid;
use crate::inventory::Stack;
use crate::world::block::Block;

pub use super::events::{block_json, level_name, level_named, place_json, player_uuid, pos_json};

/// The longest text that can name a block with its properties, or an item.
const MAX_NAME: usize = 1024;

/// An item, or null for an empty slot.
pub fn item_json(stack: Option<&Stack>) -> Value {
    let Some(stack) = stack.filter(|s| s.count > 0) else { return Value::Null };
    let tag = entity_nbt::stack_tag(stack);
    let mut out = Map::new();
    out.insert("id".into(), tag.string("id").unwrap_or_default().into());
    out.insert("count".into(), stack.count.into());
    let components = stack_nbt::components_json(stack);
    if !components.is_empty() {
        out.insert("components".into(), components.into());
    }
    Value::Object(out)
}

/// The item a mod named: null and a count of 0 are an empty slot. A count
/// over what the item stacks to is refused. A component the game doesn't
/// keep is left off, as a save's is.
pub fn read_item(v: &Value) -> Result<Option<Stack>, String> {
    let (id, count, components) = match v {
        Value::Null => return Ok(None),
        Value::String(id) => (id.as_str(), 1, None),
        Value::Object(o) => {
            let id = o.get("id").and_then(Value::as_str).ok_or("an item needs an \"id\"")?;
            let count = match o.get("count") {
                None | Some(Value::Null) => 1,
                Some(n) => n.as_u64().ok_or("an item's \"count\" must be a whole number, 0 or more")?,
            };
            let components = match o.get("components") {
                None | Some(Value::Null) => None,
                Some(c @ Value::Object(_)) => Some(c),
                Some(_) => return Err("an item's \"components\" must be an object".into()),
            };
            (id, count, components)
        }
        _ => return Err("an item must be an id, an object or null".into()),
    };
    if id.len() > MAX_NAME {
        return Err("an item's id is too long".into());
    }
    if count == 0 {
        return Ok(None);
    }
    let mut tag = crate::nbt::Compound::new();
    tag.put("id", stack_nbt::json_tag(&json!(id)));
    if let Some(components) = components {
        room()?;
        tag.put("components", stack_nbt::json_tag(components));
    }
    let mut stack = entity_nbt::stack_from_tag(&tag).ok_or_else(|| format!("there is no item \"{id}\""))?;
    let most = stack.item.max_stack();
    if count > u64::from(most) {
        return Err(format!("{id} stacks to {most}, not {count}"));
    }
    stack.count = count as u8;
    Ok(Some(stack))
}

/// How much there is in a mod's JSON, counted as
/// [`Tag::weight`](crate::nbt::Tag::weight) counts the NBT it becomes.
pub fn weight(v: &Value) -> u64 {
    1 + match v {
        Value::Array(list) => list.iter().map(weight).sum(),
        Value::Object(map) => map.iter().map(|(k, v)| k.len() as u64 / 16 + weight(v)).sum(),
        Value::String(text) => text.len() as u64 / 16,
        _ => 0,
    }
}

/// Whether mods may make more different item names, components and tags,
/// which stay until the game closes ([`crate::interned`]). Every operation
/// that can make one asks first. What players make isn't counted.
pub fn room() -> Result<(), String> {
    if crate::interned::kept_by_mods() < super::limits::INTERNED_BYTES {
        return Ok(());
    }
    Err("mods have made too many different item names, components and tags to make more before the game restarts"
        .into())
}

/// The block state a mod named, with the block's defaults for the
/// properties left out. An unknown block, property or value is an error.
pub fn read_block(v: &Value) -> Result<Block, String> {
    let text = block_text(v)?;
    let mut r = Reader::quiet(&text);
    let block = BlockArg::parse(&mut r).map_err(|e| e.message)?;
    if !r.rest().is_empty() {
        return Err(format!("\"{text}\" isn't a block"));
    }
    Ok(block.0)
}

/// Which blocks a mod means: a block, whose properties count only where they
/// are given, or a tag's (`"#minecraft:logs"`, `"#minecraft:logs[axis=y]"`).
pub fn read_block_test(v: &Value) -> Result<BlockTest, String> {
    let text = block_text(v)?;
    let mut r = Reader::quiet(&text);
    let test = BlockTest::parse(&mut r).map_err(|e| e.message)?;
    if !r.rest().is_empty() {
        return Err(format!("\"{text}\" isn't a block or a block tag"));
    }
    Ok(test)
}

/// `id[key=value,…]` for either form a mod writes a block in.
fn block_text(v: &Value) -> Result<String, String> {
    let text = match v {
        Value::String(text) => text.clone(),
        Value::Object(o) => {
            let id = o.get("id").and_then(Value::as_str).ok_or("a block needs an \"id\"")?;
            match o.get("properties") {
                None | Some(Value::Null) => id.to_owned(),
                Some(Value::Object(p)) => {
                    let mut pairs = Vec::with_capacity(p.len());
                    for (key, value) in p {
                        let value = match value {
                            Value::String(s) => s.clone(),
                            Value::Bool(_) | Value::Number(_) => value.to_string(),
                            _ => return Err(format!("the property \"{key}\" must be text")),
                        };
                        pairs.push(format!("{key}={value}"));
                    }
                    format!("{id}[{}]", pairs.join(","))
                }
                Some(_) => return Err("a block's \"properties\" must be an object".into()),
            }
        }
        _ => return Err("a block must be an id or an object".into()),
    };
    if text.len() > MAX_NAME {
        return Err("a block's name is too long".into());
    }
    Ok(text)
}

/// What [`find_target`] costs a mod: it looks at everyone and everything.
pub fn look_fuel(server: &Server) -> u64 {
    let entities = server.levels.iter().map(|l| l.entities.targets().size_hint().0).sum::<usize>();
    // A player's UUID is made from their name each time.
    (entities + 64 * server.players.len()) as u64 * limits::LOOK_FUEL
}

/// The player or loaded entity with a UUID, in any level. A player between
/// levels isn't found, nor an entity that this command took out already
/// ([`Server::exists`]). A mod pays [`look_fuel`] first.
pub fn find_target(server: &Server, uuid: &str) -> Option<Target> {
    let wanted = Uuid::parse(&uuid.to_ascii_lowercase())?;
    let player = server.players.iter().position(|p| Uuid::parse(&offline_uuid(&p.name)) == Some(wanted));
    if let Some(i) = player {
        let here = server.levels.iter().any(|l| server.in_level(Target::Player(i), l.dimension));
        return here.then_some(Target::Player(i));
    }
    let mut levels = server.levels.iter().enumerate();
    levels.find_map(|(l, level)| {
        level.entities.find_uuid(wanted).map(|k| Target::Entity(l, k)).filter(|t| server.exists(*t))
    })
}

/// A player's or an entity's UUID. An entity that has none gets one, as
/// when a command first asks for it.
pub fn target_uuid(server: &mut Server, target: Target) -> Option<String> {
    match target {
        Target::Player(i) => server.players.get(i).map(|p| events::player_uuid(&p.name)),
        entity => server.holder_name_given(entity),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;
    use crate::mods::content::saved::{self, Keep};

    #[test]
    fn items_come_back_as_they_were_handed_out() {
        let mut sword = Stack::new(Item::from_name("diamond_sword").unwrap(), 1);
        sword.damage = 5;
        sword.enchants.set(crate::enchant::Enchantment::from_name("sharpness").unwrap(), 3);
        sword.repair_cost = 2;
        let shown = item_json(Some(&sword));
        assert_eq!(shown["id"], "minecraft:diamond_sword");
        assert_eq!(shown["components"]["minecraft:damage"], 5);
        assert_eq!(shown["components"]["minecraft:enchantments"]["minecraft:sharpness"], 3);
        assert_eq!(read_item(&shown), Ok(Some(sword)));
        let stone = Stack::new(Item::from_name("cobblestone").unwrap(), 64);
        assert_eq!(item_json(Some(&stone)), json!({"id": "minecraft:cobblestone", "count": 64}));
        assert_eq!(read_item(&item_json(Some(&stone))), Ok(Some(stone)));
        assert_eq!(item_json(None), Value::Null);
        assert_eq!(read_item(&Value::Null), Ok(None));
        assert_eq!(read_item(&json!({"id": "stone", "count": 0})), Ok(None));
        assert_eq!(read_item(&json!("minecraft:stone")).unwrap().unwrap().count, 1);
    }

    #[test]
    fn a_wrong_item_is_refused_with_the_reason() {
        for (bad, says) in [
            (json!({"count": 1}), "needs an \"id\""),
            (json!({"id": "minecraft:no_such_item"}), "there is no item"),
            (json!({"id": "minecraft:stone", "count": 65}), "stacks to 64"),
            (json!({"id": "minecraft:diamond_sword", "count": 2}), "stacks to 1"),
            (json!({"id": "minecraft:stone", "count": -1}), "whole number"),
            (json!({"id": "minecraft:stone", "count": 1.5}), "whole number"),
            (json!({"id": "minecraft:stone", "count": u64::MAX}), "stacks to 64"),
            (json!({"id": "minecraft:stone", "components": []}), "must be an object"),
            (json!({"id": "x".repeat(5000)}), "too long"),
            (json!([1]), "must be an id"),
        ] {
            let error = read_item(&bad).unwrap_err();
            assert!(error.contains(says), "{bad}: {error}");
        }
    }

    #[test]
    fn blocks_come_back_as_they_were_handed_out() {
        let stairs = read_block(&json!("minecraft:oak_stairs[facing=north,half=top]")).unwrap();
        let shown = block_json(stairs);
        assert_eq!(shown["id"], "minecraft:oak_stairs");
        assert_eq!(shown["properties"]["half"], "top");
        assert_eq!(read_block(&shown), Ok(stairs));
        assert_eq!(read_block(&json!("air")), Ok(Block::AIR));
        assert_eq!(read_block(&json!({"id": "minecraft:stone"})), Ok(Block::STONE));
        let lit = json!({"id": "furnace", "properties": {"lit": true}});
        assert_eq!(block_json(read_block(&lit).unwrap())["properties"]["lit"], "true");
    }

    #[test]
    fn a_wrong_block_is_refused() {
        for bad in [
            json!("minecraft:no_such_block"),
            json!("#minecraft:logs"),
            json!("stone and more"),
            json!("stone{a:1}"),
            json!({"id": "stone", "properties": {"lit": "true"}}),
            json!({"id": "furnace", "properties": {"lit": "perhaps"}}),
            json!({"id": "furnace", "properties": {"lit": {}}}),
            json!({"id": "furnace", "properties": 3}),
            json!({"properties": {}}),
            json!("s".repeat(5000)),
            json!(""),
            json!(5),
            Value::Null,
        ] {
            assert!(read_block(&bad).is_err(), "{bad}");
        }
    }

    /// A mod sees a missing mod's block by its id, but can't make more.
    #[test]
    fn a_missing_mods_block_can_be_seen_and_not_made() {
        let lamp = saved::state_from_name("gone_mod:lamp", Keep::Loose).unwrap();
        assert_eq!(block_json(lamp)["id"], "gone_mod:lamp");
        assert!(read_block(&json!("gone_mod:lamp")).is_err());
    }
}
