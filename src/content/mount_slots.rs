//! v1.12 Track 4: the mount screen's empty-slot sprites, Java's
//! `container/slot/saddle`, `container/slot/horse_armor` and
//! `container/slot/llama_armor` (`HorseInventoryMenu`'s saddle and body
//! slots, which `HorseInventoryScreen` draws with `blitSprite`), as
//! original 16 × 16 pixel art on the track's reserved texture layers
//! (5667..5682, `docs/architecture.md`). They are pale, half-clear
//! silhouettes the screen draws as they are; a resource pack replaces them
//! by those names. The nautilus's body slot keeps its armor icon's shape.

/// The first reserved layer, and the end of the layers used.
pub const TEX: u16 = 5667;
pub const SADDLE: u16 = TEX;
pub const HORSE_ARMOR: u16 = TEX + 1;
pub const LLAMA_ARMOR: u16 = TEX + 2;
pub const TEX_END: u16 = TEX + 3;

const _: () = assert!(TEX == 5667 && TEX_END <= 5683);

/// Java's sprite paths (under `textures/`), for resource packs.
pub const NAMES: [(&str, u16); 3] = [
    ("gui/sprites/container/slot/saddle", SADDLE),
    ("gui/sprites/container/slot/horse_armor", HORSE_ARMOR),
    ("gui/sprites/container/slot/llama_armor", LLAMA_ARMOR),
];

/// Whether `layer` is one of these sprites.
pub fn is_sprite(layer: u16) -> bool {
    (TEX..TEX_END).contains(&layer)
}

/// A side view of a saddle: the cantle and pommel, the seat, the flap and
/// a stirrup on its leather.
const SADDLE_ROWS: [&str; 16] = [
    "................",
    "................",
    "................",
    "..WW........WW..",
    "..WWW......WWW..",
    "...WWWWWWWWWWw..",
    "...WwwwwwwwwWw..",
    "...WwwwwwwwwW...",
    "....WWWWWWWWg...",
    ".......Wg.......",
    ".......Wg.......",
    ".......Wg.......",
    "......WWWW......",
    "......W..W......",
    "......WggW......",
    "................",
];

/// A side view of horse barding: the crinet up the neck, the body plate
/// with its rivets, the skirt's lappets.
const HORSE_ARMOR_ROWS: [&str; 16] = [
    "................",
    "..WW............",
    ".WWWW...........",
    ".WwwW...........",
    "..WwW...........",
    "..WwWWWWWWWWW...",
    "..WwwwwwwwwwWW..",
    "..WwgwwgwwgwwW..",
    "..WwwwwwwwwwwW..",
    "..WWwwwwwwwwWW..",
    "...WWWWWWWWWW...",
    "...Wg.Wg.Wg.Wg..",
    "................",
    "................",
    "................",
    "................",
];

/// A llama's carpet laid out flat: a bordered blanket with a lozenge
/// down its middle and a fringe along its hem.
const LLAMA_ARMOR_ROWS: [&str; 16] = [
    "................",
    "................",
    "..WWWWWWWWWWWW..",
    "..WwwwwwwwwwwW..",
    "..WwwwwggwwwwW..",
    "..WwwwgwwgwwwW..",
    "..WwwgwwwwgwwW..",
    "..WwwwgwwgwwwW..",
    "..WwwwwggwwwwW..",
    "..WwwwwwwwwwwW..",
    "..WWWWWWWWWWWW..",
    "..W.W.W.W.W.W...",
    "..g.g.g.g.g.g...",
    "................",
    "................",
    "................",
];

/// The sprite's texel at (x, y), clear outside its 16 × 16.
pub fn pixel(layer: u16, x: usize, y: usize) -> [u8; 4] {
    let rows = match layer {
        SADDLE => &SADDLE_ROWS,
        HORSE_ARMOR => &HORSE_ARMOR_ROWS,
        LLAMA_ARMOR => &LLAMA_ARMOR_ROWS,
        _ => return [0; 4],
    };
    match rows.get(y).and_then(|r| r.as_bytes().get(x)) {
        // The outline, light and half clear; the fill a little darker and
        // clearer; the shading darker still.
        Some(b'W') => [236, 236, 236, 150],
        Some(b'w') => [208, 208, 208, 110],
        Some(b'g') => [176, 176, 176, 130],
        _ => [0; 4],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each sprite is its own 16 × 16 drawing, half clear and pale.
    #[test]
    fn mount_slot_sprites_are_pale_silhouettes() {
        let mut seen = Vec::new();
        for (name, layer) in NAMES {
            assert!(is_sprite(layer) && name.starts_with("gui/sprites/container/slot/"));
            let texels: Vec<[u8; 4]> = (0..16).flat_map(|y| (0..16).map(move |x| pixel(layer, x, y))).collect();
            let drawn = texels.iter().filter(|p| p[3] != 0).count();
            assert!((40..160).contains(&drawn), "{name}: {drawn}");
            assert!(texels.iter().all(|p| p[3] == 0 || (p[3] < 200 && p[0] > 150)), "{name}");
            assert!(!seen.contains(&texels), "{name} repeats another");
            seen.push(texels);
        }
        assert!(!is_sprite(TEX_END) && !is_sprite(TEX - 1));
        assert_eq!(pixel(SADDLE, 16, 0), [0; 4]);
    }
}
