//! v1.7 Track 4 (DEF-05): the colour maps Java 26.3 reads from resource
//! packs, `textures/colormap/grass.png`, `foliage.png` and
//! `dry_foliage.png` (`GrassColorReloadListener`,
//! `FoliageColorReloadListener`, `DryFoliageColorReloadListener`, each
//! through `LegacyStuffWrapper.getPixels`). The top-most pack's map gives
//! every biome that doesn't name its own colour its grass, foliage or dry
//! foliage colour ([`crate::world::biome_tint::set_colormaps`]); without
//! one the game keeps Java's own colours. Java has no other colour map
//! (water colours are each biome's own).

/// The three maps' paths in the `minecraft` namespace: grass, foliage and
/// dry foliage, [`crate::world::biome_tint::pack_colours`]' order.
pub const PATHS: [&str; 3] =
    ["textures/colormap/grass.png", "textures/colormap/foliage.png", "textures/colormap/dry_foliage.png"];

/// The packs' maps as ARGB pixels in rows (`NativeImage.makePixelArray`),
/// `None` where no pack has one above the built-in pack (or it can't be
/// read: the game's own colours then stay).
#[cfg(feature = "client")]
pub fn load(stack: &super::stack::Stack) -> [Option<Vec<u32>>; 3] {
    std::array::from_fn(|k| {
        let super::stack::Found::Pack { id, bytes } = stack.get("minecraft", PATHS[k])? else { return None };
        match super::textures::decode_png(&bytes) {
            Ok(image) => Some(pixels(&image)),
            Err(e) => {
                log::warn!("Pack {id}: failed to load color texture {}: {e}", PATHS[k]);
                None
            }
        }
    })
}

/// An image's pixels as Java's ARGB ints.
pub fn pixels(image: &super::textures::Image) -> Vec<u32> {
    image.px.iter().map(|&[r, g, b, a]| u32::from_be_bytes([a, r, g, b])).collect()
}

/// Makes `maps` the biomes' colour maps; returns whether a colour changed
/// (worlds then mesh again).
pub fn apply(maps: &[Option<Vec<u32>>; 3]) -> bool {
    crate::world::biome_tint::set_colormaps(std::array::from_fn(|k| maps[k].as_deref()))
}
