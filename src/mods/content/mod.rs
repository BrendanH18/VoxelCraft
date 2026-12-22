//! v1.13 Track 1 (DEF-06): custom blocks and items (docs/mods.md, "Custom
//! blocks and items").
//!
//! - [`define`] reads and checks the definitions;
//! - [`registry`] numbers them and fills the block tables, once at launch;
//! - [`saved`] names them in saves, and keeps what a missing mod left;
//! - the rest of the game asks this module about a block or item of the
//!   mods' ranges, after one range check ([`owns_state`], [`owns_item`]).
//!
//! The game calls [`register`] first thing, mods or not.

pub mod define;
pub mod registry;
pub mod saved;
mod shapes;
mod sounds;

pub use sounds::NAMES as SOUND_TYPES;

pub use registry::{
    BlockType, ContentMod, ContentPack, ItemType, ModReport, RegisterError, Report, block_type, blocks,
    definitions_hash, examine, find_block, find_item, item_type, items, mods, properties, property, register,
    registered, seal, spare_layers, textures, with_property,
};

use crate::item::{Item, ItemInfo, ItemKind, Sprite};
use crate::session::placement::PlaceContext;
use crate::world::World;
use crate::world::block::{Block, tex};
use crate::world::shape::{Box16, Boxes};

/// The block states of mods and of placeholders (docs/architecture.md,
/// "v1.13 track reservations"). Handed out at launch and never saved.
pub const FIRST_STATE: u16 = 23373;
pub const LAST_STATE: u16 = 24575;
pub const STATES: usize = (LAST_STATE - FIRST_STATE) as usize + 1;
/// States kept from mods, so that placeholders are never without any.
pub const STATES_FOR_MISSING: usize = 64;

/// The item ids of mods, the last of them [`MISSING_ITEM`].
pub const FIRST_ITEM: u16 = 4096;
pub const LAST_ITEM: u16 = 8191;
pub const ITEMS: usize = (LAST_ITEM - FIRST_ITEM) as usize + 1;
/// An item of a mod that isn't installed. Its stack's components hold the
/// name ([`crate::inventory::Stack::missing`]).
pub const MISSING_ITEM: Item = Item(LAST_ITEM);

/// The texture layers of mods; the first is the purple and black one.
pub const MISSING_LAYER: u16 = 5747;
pub const LAST_LAYER: u16 = 6770;
pub const LAYERS: usize = (LAST_LAYER - MISSING_LAYER) as usize + 1;
const _: () = assert!(LAST_LAYER as u32 + 1 == tex::COUNT);

/// Whether a block state number is a mod's or a placeholder's.
#[inline(always)]
pub const fn owns_state(id: u16) -> bool {
    id.wrapping_sub(FIRST_STATE) < STATES as u16
}

/// Whether an item number is a mod's or the placeholder's. Block items have
/// numbers of their own ([`owns_block_item`]).
#[inline(always)]
pub const fn owns_item(id: u16) -> bool {
    id.wrapping_sub(FIRST_ITEM) < ITEMS as u16
}

/// Whether `item` is the block item of a mod's block or placeholder.
#[inline]
pub const fn owns_block_item(item: Item) -> bool {
    item.0 >= crate::item::BLOCK_ITEM_BASE && owns_state(item.0 - crate::item::BLOCK_ITEM_BASE)
}

/// The definition of the block an item places, for a mod's block item.
pub fn block_item_type(item: Item) -> Option<&'static BlockType> {
    if !owns_block_item(item) {
        return None;
    }
    block_type(Block(item.0 - crate::item::BLOCK_ITEM_BASE))
}

/// The registered block with id `gems:ruby_ore` in its default state.
pub fn find_state(id: &str) -> Option<Block> {
    find_block(id).map(BlockType::default_state)
}

/// Every registered item with its id, the blocks' items first.
pub fn item_ids() -> impl Iterator<Item = (&'static str, Item)> {
    let blocks = blocks().iter().map(|b| (b.id, Item::from_block(b.default_state())));
    blocks.chain(items().iter().map(|i| (i.id, i.item)))
}

/// What the rest of the game calls a block of the mods' range: its id,
/// never its English name, so nothing that goes by an English name takes it
/// for one of the game's own. Without an id it is "unknown", as every number
/// without a block is.
pub fn block_name(b: Block) -> &'static str {
    saved::block_id(b).unwrap_or("unknown")
}

/// The English name players see for a block or item of the mods' ranges.
/// `None` for the game's own.
pub fn title(item: Item) -> Option<&'static str> {
    if let Some(ty) = item_type(item) {
        return Some(ty.title);
    }
    if let Some(ty) = block_item_type(item) {
        return Some(ty.title);
    }
    if owns_block_item(item) {
        return Some(saved::block_id(Block(item.0 - crate::item::BLOCK_ITEM_BASE)).unwrap_or("missing block"));
    }
    owns_item(item.0).then_some("missing item")
}

/// What `Item::info` says of an item of the mods' range.
pub(crate) fn item_info(item: Item) -> ItemInfo {
    let plain = |name| ItemInfo { name, kind: ItemKind::Material, max_stack: 64, sprite: Sprite::Stick };
    let Some(ty) = item_type(item) else {
        return plain(if item == MISSING_ITEM { "missing item" } else { "unknown" });
    };
    let kind = match (&ty.def.tool, &ty.def.food) {
        (Some(tool), _) => ItemKind::Tool(tool.kind, tool.tier),
        (None, Some(food)) => ItemKind::Food { hunger: food.nutrition, saturation: food.saturation },
        (None, None) => ItemKind::Material,
    };
    ItemInfo { kind, max_stack: ty.def.max_stack, ..plain(ty.id) }
}

/// The rarity a mod gave its item.
pub fn rarity(item: Item) -> Option<define::Rarity> {
    item_type(item).map(|t| t.def.rarity)
}

/// The loot table a mod's block drops by, when its definition says so.
pub fn loot_table(b: Block) -> Option<String> {
    let ty = block_type(b).filter(|t| t.def.drops == define::Drops::Loot)?;
    ty.id.split_once(':').map(|(space, name)| format!("{space}:blocks/{name}"))
}

/// The state of a mod's block a player places: an axis along the clicked
/// face, and a front towards the player, as Java's logs, furnaces and
/// dispensers have them. `None` for the game's own blocks.
pub fn placed(raw: Block, at: &PlaceContext) -> Option<Block> {
    if !owns_state(raw.0) {
        return None;
    }
    let Some(ty) = block_type(raw) else { return Some(raw) };
    let name = |d: glam::IVec3| match d.to_array() {
        [1, ..] => "east",
        [-1, ..] => "west",
        [_, 1, _] => "up",
        [_, -1, _] => "down",
        [_, _, 1] => "south",
        _ => "north",
    };
    let (property, value) = match ty.def.facing {
        define::FacingMode::None => return Some(raw),
        define::FacingMode::Axis if at.face.x != 0 => ("axis", "x"),
        define::FacingMode::Axis if at.face.z != 0 => ("axis", "z"),
        define::FacingMode::Axis => ("axis", "y"),
        define::FacingMode::Horizontal => ("facing", name(at.facing.opposite().offset())),
        define::FacingMode::All => ("facing", name(towards(at.look))),
    };
    Some(with_property(raw, property, value).unwrap_or(raw))
}

/// The direction back from where `look` mostly points.
fn towards(look: glam::Vec3) -> glam::IVec3 {
    let size = look.abs();
    if size.y >= size.x && size.y >= size.z {
        glam::IVec3::new(0, if look.y > 0.0 { -1 } else { 1 }, 0)
    } else if size.x >= size.z {
        glam::IVec3::new(if look.x > 0.0 { -1 } else { 1 }, 0, 0)
    } else {
        glam::IVec3::new(0, 0, if look.z > 0.0 { -1 } else { 1 })
    }
}

/// A random tick reached a mod's block that asked for them. The block does
/// nothing by itself; its mod is told.
pub(crate) fn random_tick(world: &mut World, p: glam::IVec3, b: Block) {
    world.mods.post_own(super::Event::BlockRandomTick, world.generator.dimension, p, b);
}

/// The Java `SoundType` of a block of the mods' range.
pub fn sound(b: Block) -> &'static str {
    block_type(b).map_or("STONE", |t| t.def.sound)
}

/// The boxes a block of the mods' range is drawn with; empty for a cube, a
/// cross and `none`. Only for [`owns_state`].
pub(crate) fn shape(b: Block) -> Boxes {
    block_type(b).and_then(|t| t.boxes(b)).copied().unwrap_or(Boxes::new())
}

/// The boxes the crosshair meets: the shape, or the whole cell of a block
/// with nothing to draw, which could otherwise never be broken.
pub(crate) fn outline(b: Block) -> Boxes {
    match shape(b) {
        boxes if boxes.is_empty() => Boxes::from_box(Box16::FULL),
        boxes => boxes,
    }
}

/// The boxes entities meet.
pub(crate) fn collision(b: Block) -> Boxes {
    match block_type(b).map(|t| &t.def.shape) {
        Some(define::Shape::Boxes(_)) => shape(b),
        Some(define::Shape::Cross | define::Shape::None) => Boxes::new(),
        Some(define::Shape::Cube) | None => Boxes::from_box(Box16::FULL),
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    /// A table over every block state that is built on first use must call
    /// [`super::seal`] first, or a mod registered later would be missing
    /// from it. This reads the source for the loops that build one.
    #[test]
    fn every_table_over_all_states_seals_the_registry_first() {
        // Loops that aren't a kept table, or whose caller sealed.
        const FINE: [(&str, &str); 6] = [
            ("session/advancements.rs", "Ok((0..STATE_CAPACITY)"),
            ("world/block.rs", "self.get_unchecked(i)"),
            ("world/java_feature/mod.rs", "(0..crate::world::block::STATE_CAPACITY as u16)"),
            ("world/piston/moving.rs", ".contains(&block)"),
            ("datapack/game_tags.rs", "let table: Vec<u8> = (0..STATE_CAPACITY)"),
            // The blocks a running mod watches: mods run after they are registered.
            ("mods/events.rs", "for i in 0..STATE_CAPACITY as u16"),
        ];
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        sources(&root, &mut files);
        assert!(files.len() > 300);
        let (mut found, mut wrong) = (0, Vec::new());
        for path in files {
            let name = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
            // `render/surfaces.rs` is tests only.
            if name.contains("test") || name == "render/surfaces.rs" || name == "mods/content/mod.rs" {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
            let code = text.split("\n#[cfg(test)]\nmod ").next().unwrap();
            let lines: Vec<&str> = code.lines().collect();
            for (i, line) in lines.iter().enumerate() {
                let looped = line.split("STATE_CAPACITY").next().unwrap();
                let looped = looped.trim_end_matches(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == ':');
                if !line.contains("STATE_CAPACITY") || !(looped.ends_with("0..") || line.contains("1..STATE_CAPACITY"))
                {
                    continue;
                }
                found += 1;
                let sealed = lines[i.saturating_sub(20)..=i].iter().any(|l| l.contains("seal()"));
                if !sealed && !FINE.iter().any(|(file, text)| *file == name && line.contains(text)) {
                    wrong.push(format!("src/{name}:{}: {}", i + 1, line.trim()));
                }
            }
        }
        assert!(found >= 25, "the loops are written another way now: {found} found");
        assert!(wrong.is_empty(), "call `crate::mods::content::seal()` before these:\n{}", wrong.join("\n"));
    }
}
