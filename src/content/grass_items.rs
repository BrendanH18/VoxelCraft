//! v1.8 Track 4 (DEF-05): the items Java 26.3 tints with the grass colour
//! map. Their item definitions (`items/<id>.json`) give the first tint
//! index the `minecraft:grass` tint source (`GrassColorSource`), which
//! returns `GrassColor.get(temperature, downfall)`: the grass colour map's
//! pixel for temperature 0.5 and downfall 1, whatever biome the player is
//! in. They are the bush, the fern, the grass block, the large fern, short
//! grass and tall grass (`grass_items` of
//! `tests/fixtures/java/26.3/resource_packs.json`, with the colour the
//! game's own map gives, `#7CBD6B`).
//!
//! The game paints its tinted art in the plains' colours
//! ([`TintKind::reference`]) and the chunk shader moves each grass texel
//! to its biome's colour. Items aren't drawn by that shader, so each art
//! layer these items show has a second layer in the items' colour
//! ([`TEX`], from this track's reserved row): the flat ones draw it
//! ([`flat_layer`]), and the grass block's item model draws its top and
//! sides from theirs ([`faces`]). A resource pack's grass colour map
//! changes the colour, and its textures the art
//! (`render::pack_textures`).

use std::sync::LazyLock;

use crate::item::Item;
use crate::world::biome_tint::{self, TintKind};
use crate::world::block::{Block, tex};

/// The first item layer; this track's reserved row is 5329..5457.
pub const TEX: u16 = 5329;
/// One layer for each flat item and two for the grass block.
pub const TEX_END: u16 = TEX + 7;

struct Table {
    /// The block layer whose art item layer `TEX + i` shows.
    sources: Vec<u16>,
    /// The flat items and their layers.
    flat: Vec<(Item, u16)>,
    /// The item layer of the grass block's top; its side's follows.
    grass: Option<u16>,
    /// Java's colour for these items from its own grass colour map.
    colour: u32,
}

static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let fixture = crate::resource_pack::fixture();
    let registry = crate::java_registry::registry_names();
    let mut ids: Vec<(&String, &serde_json::Value)> = fixture["grass_items"].as_object().unwrap().iter().collect();
    ids.sort_by_key(|(id, _)| *id);
    let mut table = Table { sources: Vec::new(), flat: Vec::new(), grass: None, colour: 0 };
    for (id, tint) in ids {
        table.colour = tint[2].as_u64().unwrap() as u32;
        let english =
            registry["items"][id.as_str()].as_str().or_else(|| registry["blocks"][id.as_str()].as_str()).unwrap_or("");
        let item = crate::java_registry::item(id, english);
        let layer = TEX + table.sources.len() as u16;
        match item.and_then(Item::block) {
            Some(Block::GRASS) => {
                table.sources.extend([tex::GRASS_TOP, tex::GRASS_SIDE]);
                table.grass = Some(layer);
            }
            Some(block) => {
                table.sources.push(crate::item::flat_block(block).info().tex[0]);
                table.flat.push((item.unwrap(), layer));
            }
            // An item the game lacks keeps its place in the row.
            None => table.sources.push(tex::GRASS_TOP),
        }
    }
    assert_eq!(table.sources.len(), usize::from(TEX_END - TEX), "the grass items' layers");
    table
});

/// Java's `GrassColor.get(0.5, 1.0)` from its own grass colour map
/// (0xRRGGBB): these items' colour with no resource pack's map.
pub fn default_colour() -> u32 {
    TABLE.colour
}

/// The temperature and downfall these items read the grass colour map at.
pub const CLIMATE: (f64, f64) = (0.5, 1.0);

/// The items' colour from a resource pack's grass colour map (`pixels` as
/// `resource_pack::colormap` reads them), or Java's own without one.
pub fn colour(map: Option<&[u32]>) -> u32 {
    match map {
        Some(pixels) => {
            biome_tint::colormap_get(CLIMATE.0, CLIMATE.1, pixels, biome_tint::COLORMAP_DEFAULTS[0]) & 0xFF_FFFF
        }
        None => default_colour(),
    }
}

/// The layer a flat grass-tinted item shows.
pub fn flat_layer(item: Item) -> Option<u16> {
    TABLE.flat.iter().find(|(i, _)| *i == item).map(|&(_, layer)| layer)
}

/// Whether `item` is the grass block, whose item model draws [`faces`].
pub fn is_block(item: Item) -> bool {
    item.block() == Some(Block::GRASS)
}

/// The grass block's faces (+X, -X, +Y, -Y, +Z, -Z) as its item shows
/// them: the top and the sides from their item layers.
pub fn faces() -> [u16; 6] {
    Block::GRASS.info().tex.map(|layer| match (TABLE.grass, layer) {
        (Some(top), tex::GRASS_TOP) => top,
        (Some(top), tex::GRASS_SIDE) => top + 1,
        _ => layer,
    })
}

/// Each item layer with the block layer whose art it shows.
pub fn layers() -> impl Iterator<Item = (u16, u16)> {
    TABLE.sources.iter().enumerate().map(|(i, &source)| (TEX + i as u16, source))
}

/// The block layer whose art item layer `layer` shows.
pub fn source(layer: u16) -> Option<u16> {
    TABLE.sources.get(usize::from(layer.checked_sub(TEX)?)).copied()
}

/// A texel of the game's grass-tinted art (painted in the plains' grass
/// colour) as an item in `colour` shows it. As `chunk.wgsl`'s `apply_tint`
/// does for a biome's colour: a texel that isn't green (the dirt of the
/// grass block's side) stays, and a green one becomes `colour` times its
/// grey ([`biome_tint::tinted`]), which is Java's grey texel times the
/// tint.
pub fn retint(texel: [u8; 4], colour: u32) -> [u8; 4] {
    let [r, g, b, a] = texel;
    if !(g > r && g >= b) {
        return texel;
    }
    let to = biome_tint::tinted(TintKind::Grass, colour, [r, g, b].map(|v| f32::from(v) / 255.0));
    let byte = |v: f32| (v * 255.0).round().clamp(0.0, 255.0) as u8;
    [byte(to[0]), byte(to[1]), byte(to[2]), a]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Java's six grass-tinted items read the map at (0.5, 1): its own
    /// gives `#7CBD6B`.
    #[test]
    fn the_items_are_javas_and_read_the_map_where_java_does() {
        let fixture = crate::resource_pack::fixture();
        let items = fixture["grass_items"].as_object().unwrap();
        let ids: Vec<&str> = items.keys().map(String::as_str).collect();
        assert_eq!(ids, ["bush", "fern", "grass_block", "large_fern", "short_grass", "tall_grass"]);
        for tint in items.values() {
            assert_eq!((tint[0].as_f64(), tint[1].as_f64()), (Some(CLIMATE.0), Some(CLIMATE.1)));
        }
        assert_eq!(default_colour(), 0x7C_BD6B);
        assert_eq!(colour(None), 0x7C_BD6B);
        // `ColorMapColorUtil.get`: x = (1 - 0.5) * 255 = 127, y = (1 - 1 * 0.5) * 255 = 127.
        let mut map = vec![0xFF11_2233u32; 256 * 256];
        map[(127 << 8) | 127] = 0xFF44_5566;
        assert_eq!(colour(Some(&map)), 0x44_5566);
        // A map too small to hold the pixel gives Java's default.
        assert_eq!(colour(Some(&map[..100])), 0xFF_00FF);
    }

    #[test]
    fn each_item_has_its_layer() {
        let registry = crate::java_registry::registry_names();
        let item = |id: &str| {
            let english = registry["items"][id].as_str().or_else(|| registry["blocks"][id].as_str()).unwrap();
            crate::java_registry::item(id, english).unwrap_or_else(|| panic!("{id}"))
        };
        let mut seen = Vec::new();
        for id in ["bush", "fern", "large_fern", "short_grass", "tall_grass"] {
            let i = item(id);
            let layer = flat_layer(i).unwrap_or_else(|| panic!("{id}"));
            assert!((TEX..TEX_END).contains(&layer));
            assert_eq!(i.flat_layer(), Some(layer), "{id} draws its item layer");
            assert_eq!(source(layer), Some(crate::item::flat_block(i.block().unwrap()).info().tex[0]));
            assert!(!seen.contains(&layer));
            seen.push(layer);
        }
        let grass = item("grass_block");
        assert!(is_block(grass) && flat_layer(grass).is_none());
        let f = faces();
        assert_eq!(source(f[2]), Some(tex::GRASS_TOP));
        assert_eq!(source(f[0]), Some(tex::GRASS_SIDE));
        assert_eq!(f[3], tex::DIRT, "the bottom is the block's");
        assert!(!seen.contains(&f[2]) && !seen.contains(&f[0]) && f[2] != f[0]);
        assert_eq!(layers().count(), 7);
        assert!(u32::from(TEX_END) <= tex::COUNT);
        assert!(source(TEX_END).is_none() && source(TEX - 1).is_none());
        // Other items keep their own layers.
        assert_eq!(flat_layer(Item::from_block(Block::DIRT)), None);
        let mesh = crate::content::item_models::mesh(&crate::inventory::Stack::new(grass, 1)).expect("a mesh");
        assert_eq!(mesh.quads.len(), 6);
        assert!(crate::content::item_models::has_mesh(grass));
    }

    #[test]
    fn green_texels_take_the_colour_and_the_rest_stay() {
        let r = TintKind::Grass.reference();
        let reference = [(r >> 16) as u8, (r >> 8) as u8, r as u8, 255];
        // A texel of the reference colour is drawn in exactly the colour.
        assert_eq!(retint(reference, 0x7C_BD6B), [0x7C, 0xBD, 0x6B, 255]);
        assert_eq!(retint(reference, r), reference);
        // Dirt and clear texels stay.
        assert_eq!(retint([134, 96, 67, 255], 0x7C_BD6B), [134, 96, 67, 255]);
        assert_eq!(retint([0, 0, 0, 0], 0x7C_BD6B), [0, 0, 0, 0]);
        // A darker green keeps its share of the colour.
        let half = [reference[0] / 2, reference[1] / 2, reference[2] / 2, 200];
        let out = retint(half, 0x7C_BD6B);
        assert!((i32::from(out[1]) - 0xBD / 2).abs() <= 2 && out[3] == 200, "{out:?}");
    }
}
