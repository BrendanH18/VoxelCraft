//! HumanoidArmorLayer: one procedural texture per material, shared by players,
//! zombies and skeletons. Outer pieces (helmet, chest, boots) inflate by 1
//! model pixel; leggings inflate by 0.5. Chainmail is a monster material;
//! players wear the craftable materials, including Netherite once that item
//! exists.

use crate::inventory::Stack;
use crate::item::{ArmorMaterial, ArmorPiece};

/// Materials with a generated 64×64 armor sheet. Indexed like Java's
/// equipment table: leather, gold, chain, iron, diamond, plus netherite and turtle.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ArmorKind {
    Leather = 0,
    Chain = 1,
    Iron = 2,
    Gold = 3,
    Diamond = 4,
    Netherite = 5,
    Turtle = 6,
    Copper = 7,
}

impl ArmorKind {
    pub const ALL: [ArmorKind; 8] = [
        ArmorKind::Leather,
        ArmorKind::Chain,
        ArmorKind::Iron,
        ArmorKind::Gold,
        ArmorKind::Diamond,
        ArmorKind::Netherite,
        ArmorKind::Turtle,
        ArmorKind::Copper,
    ];

    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "leather" => Self::Leather,
            "chain" | "chainmail" => Self::Chain,
            "iron" => Self::Iron,
            "gold" | "golden" => Self::Gold,
            "diamond" => Self::Diamond,
            "netherite" => Self::Netherite,
            "turtle" => Self::Turtle,
            "copper" => Self::Copper,
            _ => return None,
        })
    }

    /// The material an `equippable`'s `asset_id` names (`EquipmentAssets`).
    pub fn from_asset(id: &str) -> Option<Self> {
        Some(match id.strip_prefix("minecraft:").unwrap_or(id) {
            "turtle_scute" => Self::Turtle,
            name @ ("leather" | "chainmail" | "iron" | "gold" | "diamond" | "netherite" | "copper") => {
                Self::from_name(name)?
            }
            _ => return None,
        })
    }

    pub fn of(material: ArmorMaterial) -> Self {
        match material {
            ArmorMaterial::Leather => Self::Leather,
            ArmorMaterial::Iron => Self::Iron,
            ArmorMaterial::Gold => Self::Gold,
            ArmorMaterial::Diamond => Self::Diamond,
            ArmorMaterial::Netherite => Self::Netherite,
            ArmorMaterial::Turtle => Self::Turtle,
            ArmorMaterial::Copper => Self::Copper,
            ArmorMaterial::Chainmail => Self::Chain,
        }
    }
}

/// One worn piece. `glint` is Java's enchantment sheen; `dye` is the
/// stack's `dyed_color` (leather only: other materials have no dyeable
/// layer in their equipment asset).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Worn {
    pub kind: ArmorKind,
    pub glint: bool,
    pub dye: Option<[u8; 3]>,
    /// v0.15 Track D: the stack's armor trim, as its pattern and the
    /// colour its material draws in on this armor.
    pub trim: Option<(crate::inventory::components::TrimPattern, [u8; 3])>,
}

impl Worn {
    /// What `HumanoidArmorLayer` draws of `stack` on `piece`: an armor
    /// piece in its own slot. A stack's own `equippable` names the slot and
    /// the material (`asset_id`) in the item's place.
    pub fn on(stack: &Stack, piece: ArmorPiece) -> Option<Self> {
        let armor = stack.item.as_armor();
        let kind = match stack.equippable() {
            Some(own) => {
                let asset = own.asset_id.as_deref()?;
                (own.slot.piece() == Some(piece)).then(|| ArmorKind::from_asset(asset))??
            }
            None if stack.removes("equippable") => return None,
            None => ArmorKind::of(armor.filter(|(own, _)| *own == piece)?.1),
        };
        Some(Worn {
            kind,
            glint: !stack.enchants.is_empty(),
            dye: crate::inventory::components::dyed_color(stack),
            trim: stack
                .trim
                .zip(armor)
                .map(|(t, (_, material))| (t.pattern, crate::content::trim::layer_colour(t, material))),
        })
    }
}

/// Armor forced onto a spawned zombie or skeleton (`--spawn`).
#[derive(Clone, Copy, Debug)]
pub struct Equipped {
    pub kind: ArmorKind,
    pub glint: bool,
}

/// Java's undyed leather colour (`#A06540`, `DyedItemColor.LEATHER_COLOR`).
pub const LEATHER_DYE: [u8; 3] = crate::inventory::components::LEATHER_COLOR;

/// Skin occupies array layer 0. Two sheets per material, then leather
/// overlays, then (v0.15 Track D) an outer and inner sheet per trim
/// pattern, then (v1.0 second gap round R6c) one `humanoid_baby` sheet per
/// material and the baby leather overlay.
pub const ARRAY_LAYERS: u32 = BABY_LAYERS + ArmorKind::ALL.len() as u32 + 1;
/// The first trim sheet.
const TRIM_LAYERS: u32 = 19;
/// R6c: the first baby sheet, after the trims.
const BABY_LAYERS: u32 = TRIM_LAYERS + 2 * 18;

/// v1.0 second gap round R6c: a material's `humanoid_baby` sheet (Java's
/// `equipment/<material>.json` layer of that type: one 64 x 64 texture for
/// every slot of the baby armor mesh).
pub fn baby_layer(kind: ArmorKind) -> u16 {
    BABY_LAYERS as u16 + kind as u16
}

/// R6c: the baby leather overlay (`humanoid_baby/leather_overlay`).
pub fn baby_leather_overlay() -> u16 {
    BABY_LAYERS as u16 + ArmorKind::ALL.len() as u16
}

/// The armor-sheet layer of a trim pattern's mask: the outer sheet (helmet,
/// chestplate, boots) or the inner one (leggings).
pub fn trim_layer(pattern: crate::inventory::components::TrimPattern, inner: bool) -> u16 {
    TRIM_LAYERS as u16 + pattern as u16 * 2 + u16::from(inner)
}

/// The vertex colour of a trim layer: its material's colour, without glint.
pub fn trim_tint(colour: [u8; 3]) -> [u8; 4] {
    [colour[0], colour[1], colour[2], 0]
}

pub fn layer(kind: ArmorKind, inner: bool) -> u16 {
    match kind {
        ArmorKind::Turtle => 15 + u16::from(inner),
        ArmorKind::Copper => 17 + u16::from(inner),
        _ => 1 + kind as u16 * 2 + u16::from(inner),
    }
}

pub fn leather_overlay(inner: bool) -> u16 {
    13 + u16::from(inner)
}

/// The vertex colour of a worn layer: `equipment/leather.json`'s first
/// layer is `dyeable` (the stack's `dyed_color`, else `color_when_undyed`);
/// the overlay and every other material are drawn as they are.
pub fn tint(worn: &Worn, overlay: bool) -> [u8; 4] {
    let rgb =
        if worn.kind == ArmorKind::Leather && !overlay { worn.dye.unwrap_or(LEATHER_DYE) } else { [255, 255, 255] };
    [rgb[0], rgb[1], rgb[2], if worn.glint && !overlay { 255 } else { 0 }]
}

pub fn from_stacks(armor: &[Option<Stack>; 4]) -> [Option<Worn>; 4] {
    std::array::from_fn(|i| {
        let stack = armor[i]?;
        Worn::on(&stack, ArmorPiece::ALL[i])
    })
}

/// Java 26.3 `Mob.populateDefaultEquipmentSlots`: the 15% roll scales with
/// the local difficulty's special multiplier `special`. The tier starts at
/// leather, copper or gold and climbs toward diamond (three 0.1087 rolls).
/// Pieces go on in `EQUIPMENT_POPULATION_ORDER` (head, chest, legs, feet);
/// after the helmet each further piece is skipped, ending the set, 25% of
/// the time, or 10% on Hard (Java reads `Level.getDifficulty()`).
/// Enchanting is a separate step ([`super::equipment::Equipment::enchant_spawned`]).
pub fn roll_monster_armor(rng: &mut super::Rng, hard: bool, special: f32) -> [Option<ArmorKind>; 4] {
    let mut armor = [None; 4];
    if !rng.chance(0.15 * special) {
        return armor;
    }
    let mut tier = rng.next_int(3) as usize;
    for _ in 0..3 {
        if rng.chance(0.1087) {
            tier += 1;
        }
    }
    let kind = MONSTER_TIERS[tier.min(MONSTER_TIERS.len() - 1)];
    let skip = if hard { 0.1 } else { 0.25 };
    let mut first = true;
    for slot in POPULATION_ORDER {
        if !first && rng.chance(skip) {
            break;
        }
        first = false;
        armor[slot as usize] = Some(kind);
    }
    armor
}

/// `Mob.getEquipmentForSlot`'s materials by armor type 0–5.
pub const MONSTER_TIERS: [ArmorKind; 6] =
    [ArmorKind::Leather, ArmorKind::Copper, ArmorKind::Gold, ArmorKind::Chain, ArmorKind::Iron, ArmorKind::Diamond];

/// `Mob.EQUIPMENT_POPULATION_ORDER`.
pub const POPULATION_ORDER: [ArmorPiece; 4] =
    [ArmorPiece::Helmet, ArmorPiece::Chestplate, ArmorPiece::Leggings, ArmorPiece::Boots];

/// Armor sheets packed after the skin layer: 16 × 64 × 64 RGBA.
pub fn layer_pixels() -> Vec<u8> {
    let mut pixels = vec![0u8; (ARRAY_LAYERS as usize - 1) * 64 * 64 * 4];
    for kind in ArmorKind::ALL {
        paint(&mut pixels, layer(kind, false), kind, false, false);
        paint(&mut pixels, layer(kind, true), kind, true, false);
    }
    paint(&mut pixels, leather_overlay(false), ArmorKind::Leather, false, true);
    paint(&mut pixels, leather_overlay(true), ArmorKind::Leather, true, true);
    for pattern in crate::inventory::components::TrimPattern::ALL {
        for inner in [false, true] {
            paint_trim(&mut pixels, pattern, inner);
        }
    }
    for kind in ArmorKind::ALL {
        paint_baby(&mut pixels, baby_layer(kind), kind, false);
    }
    paint_baby(&mut pixels, baby_leather_overlay(), ArmorKind::Leather, true);
    pixels
}

/// v1.0 second gap round R6c: the cuboids of `HumanoidModel.createBabyArmorMesh`
/// on its 64 x 64 `humanoid_baby` texture: each part's texture offset,
/// size (Java's floats; the waist is 5.9 x 2 x 2.9) and which of this
/// sheet's materials draws it (the head as a helmet, the body and arms as
/// a chestplate, the waist and legs as leggings, the feet as boots).
pub const BABY_NETS: [([f32; 2], [f32; 3], BabyPart); 9] = [
    ([0.0, 0.0], [9.0, 8.0, 8.0], BabyPart::Head),
    ([0.0, 17.0], [6.0, 5.0, 3.0], BabyPart::Body),
    ([30.0, 25.0], [2.0, 5.0, 3.0], BabyPart::Arm),
    ([30.0, 17.0], [2.0, 5.0, 3.0], BabyPart::Arm),
    ([0.0, 36.0], [5.9, 2.0, 2.9], BabyPart::Waist),
    ([18.0, 24.0], [3.0, 4.0, 3.0], BabyPart::Leg),
    ([18.0, 17.0], [3.0, 4.0, 3.0], BabyPart::Leg),
    ([0.0, 25.0], [3.0, 1.0, 3.0], BabyPart::Foot),
    ([0.0, 29.0], [3.0, 1.0, 3.0], BabyPart::Foot),
];

/// R6c: the parts of the baby armor mesh, by the slot whose piece draws them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BabyPart {
    Head,
    Body,
    Arm,
    Waist,
    Leg,
    Foot,
}

/// R6c: a baby sheet in Java's `humanoid_baby` layout, the material's own
/// original look (the adult sheets' colours, edges and helmet visor) over
/// every texel a face of the nets samples (the waist's fractional faces
/// rounded out to whole texels). The leather overlay is its stitched
/// seams. Every face's art is symmetric left to right, so Java's mirrored
/// left foot looks the same.
fn paint_baby(pixels: &mut [u8], layer: u16, kind: ArmorKind, overlay: bool) {
    let base = (layer as usize - 1) * 64 * 64 * 4;
    for (uv, size, part) in BABY_NETS {
        let [w, h, d] = size.map(|v| v.ceil() as usize);
        let [u, v] = uv.map(|c| c as usize);
        let faces = [
            [u + d, v, w, d],
            [u + d + w, v, w, d],
            [u, v + d, d, h],
            [u + d, v + d, w, h],
            [u + d + w, v + d, d, h],
            [u + 2 * d + w, v + d, w, h],
        ];
        for (face, [fu, fv, width, height]) in faces.into_iter().enumerate() {
            for y in 0..height {
                for x in 0..width {
                    let Some(mut color) = baby_texel(kind, part, overlay, face, [x, y], [width, height]) else {
                        continue;
                    };
                    if !overlay && part == BabyPart::Waist && face >= 2 && y == 0 {
                        // The leggings' belt.
                        color = color.map(|c| (u16::from(c) * 3 / 4) as u8);
                    }
                    let i = base + ((fv + y) * 64 + fu + x) * 4;
                    pixels[i..i + 3].copy_from_slice(&color);
                    pixels[i + 3] = 255;
                }
            }
        }
    }
}

/// R6c: one texel of a baby sheet: the adult sheet's [`texel`] for the
/// matching piece; boots are capped with the sole's edge colour.
fn baby_texel(
    kind: ArmorKind,
    part: BabyPart,
    overlay: bool,
    face: usize,
    at: [usize; 2],
    size: [usize; 2],
) -> Option<[u8; 3]> {
    let adult = match part {
        BabyPart::Head => Part::Head,
        BabyPart::Body => Part::Body,
        BabyPart::Arm => Part::Arm,
        BabyPart::Waist | BabyPart::Leg | BabyPart::Foot => Part::Leg,
    };
    if overlay && part == BabyPart::Foot {
        // The overlay's sole: one stitched row round the boot.
        return (face >= 2 && at[0].is_multiple_of(2)).then_some([214, 198, 176]);
    }
    texel(kind, adult, overlay, face, at, size)
}

/// A trim pattern's grey mask over the parts its sheet covers; the
/// material's colour tints it when drawn.
fn paint_trim(pixels: &mut [u8], pattern: crate::inventory::components::TrimPattern, inner: bool) {
    let base = (trim_layer(pattern, inner) as usize - 1) * 64 * 64 * 4;
    for_each_texel(inner, |part, face, [x, y], [u, v], h| {
        let _ = (part, face, h);
        if let Some(grey) = crate::content::trim::mask(pattern, inner, [u + x, v + y]) {
            let i = base + ((v + y) * 64 + u + x) * 4;
            pixels[i..i + 3].copy_from_slice(&[grey; 3]);
            pixels[i + 3] = 255;
        }
    });
}

/// Every texel of the sheet's covered faces: its part, face, offset in the
/// face, the face's corner in the 64x64 net and the part's height.
fn for_each_texel(inner: bool, mut f: impl FnMut(Part, usize, [usize; 2], [usize; 2], usize)) {
    let parts = [
        ([0usize, 0], [8usize, 8, 8], Part::Head),
        ([16, 16], [8, 12, 4], Part::Body),
        ([40, 16], [4, 12, 4], Part::Arm),
        ([32, 48], [4, 12, 4], Part::Arm),
        ([0, 16], [4, 12, 4], Part::Leg),
        ([16, 48], [4, 12, 4], Part::Leg),
    ];
    for (uv, size, part) in parts {
        let [w, h, d] = size;
        let faces = [
            [uv[0] + d, uv[1], w, d],
            [uv[0] + d + w, uv[1], w, d],
            [uv[0], uv[1] + d, d, h],
            [uv[0] + d, uv[1] + d, w, h],
            [uv[0] + d + w, uv[1] + d, d, h],
            [uv[0] + 2 * d + w, uv[1] + d, w, h],
        ];
        for (face, [u, v, width, height]) in faces.into_iter().enumerate() {
            for y in 0..height {
                for x in 0..width {
                    if covered(part, inner, face, y, h) {
                        f(part, face, [x, y], [u, v], h);
                    }
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Head,
    Body,
    Arm,
    Leg,
}

fn paint(pixels: &mut [u8], layer: u16, kind: ArmorKind, inner: bool, overlay: bool) {
    let parts = [
        ([0usize, 0], [8usize, 8, 8], Part::Head),
        ([16, 16], [8, 12, 4], Part::Body),
        ([40, 16], [4, 12, 4], Part::Arm),
        ([32, 48], [4, 12, 4], Part::Arm),
        ([0, 16], [4, 12, 4], Part::Leg),
        ([16, 48], [4, 12, 4], Part::Leg),
    ];
    let base = (layer as usize - 1) * 64 * 64 * 4;
    for (uv, size, part) in parts {
        let [w, h, d] = size;
        // Same net as the player skin: up/down strip, then the four sides.
        let faces = [
            [uv[0] + d, uv[1], w, d],
            [uv[0] + d + w, uv[1], w, d],
            [uv[0], uv[1] + d, d, h],
            [uv[0] + d, uv[1] + d, w, h],
            [uv[0] + d + w, uv[1] + d, d, h],
            [uv[0] + 2 * d + w, uv[1] + d, w, h],
        ];
        for (face, [u, v, width, height]) in faces.into_iter().enumerate() {
            for y in 0..height {
                for x in 0..width {
                    if !covered(part, inner, face, y, h) {
                        continue;
                    }
                    let Some(color) = texel(kind, part, overlay, face, [x, y], [width, height]) else { continue };
                    let i = base + ((v + y) * 64 + u + x) * 4;
                    pixels[i..i + 3].copy_from_slice(&color);
                    pixels[i + 3] = 255;
                }
            }
        }
    }
}

/// Outer sheet keeps the helmet, sleeves, chest and boots. The inner sheet
/// keeps the leggings (hips and upper legs). Caps follow the same split.
fn covered(part: Part, inner: bool, face: usize, y: usize, limb_h: usize) -> bool {
    let side = face >= 2;
    match part {
        Part::Head | Part::Arm => !inner,
        Part::Body => {
            if !side {
                return if inner { face == 1 } else { face == 0 };
            }
            if inner { y + 5 >= limb_h } else { y + 4 < limb_h }
        }
        Part::Leg => {
            if !side {
                return if inner { face == 0 } else { face == 1 };
            }
            let boot = y + 4 >= limb_h;
            if inner { !boot } else { boot }
        }
    }
}

fn texel(kind: ArmorKind, part: Part, overlay: bool, face: usize, at: [usize; 2], size: [usize; 2]) -> Option<[u8; 3]> {
    let [x, y] = at;
    let [width, height] = size;
    if overlay {
        let seam = face >= 2 && (x == 0 || x + 1 == width || x == width / 2);
        return seam.then_some([214, 198, 176]);
    }
    // The helmet's front face is open so the skin shows through, like the
    // visor cutout on Java's layer_1 helmet.
    if part == Part::Head && face == 3 && y >= height / 3 && x > 0 && x + 1 < width {
        return None;
    }
    let edge = x == 0 || x + 1 == width || y == 0 || y + 1 == height;
    Some(match kind {
        ArmorKind::Leather => {
            if edge {
                [176, 176, 176]
            } else {
                [226, 226, 226]
            }
        }
        ArmorKind::Chain => {
            if edge {
                [58, 60, 68]
            } else if (x / 2 + y / 2).is_multiple_of(2) {
                [158, 160, 168]
            } else {
                [92, 94, 102]
            }
        }
        ArmorKind::Iron => plate([206, 206, 210], [148, 148, 156], [236, 236, 240], edge, face),
        ArmorKind::Gold => plate([236, 196, 60], [168, 124, 28], [252, 228, 140], edge, face),
        ArmorKind::Diamond => {
            let facet = (x / 2 + y / 2).is_multiple_of(2);
            plate(if facet { [56, 206, 198] } else { [132, 232, 224] }, [24, 120, 118], [168, 244, 236], edge, face)
        }
        ArmorKind::Turtle => plate([58, 140, 83], [32, 82, 51], [101, 172, 94], edge, face),
        ArmorKind::Netherite => plate([48, 40, 44], [24, 18, 22], [96, 52, 56], edge, face),
        ArmorKind::Copper => plate([196, 112, 76], [128, 64, 40], [232, 156, 112], edge, face),
    })
}

fn plate(body: [u8; 3], edge_c: [u8; 3], hi: [u8; 3], edge: bool, face: usize) -> [u8; 3] {
    if edge {
        edge_c
    } else if face == 0 {
        hi
    } else {
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enchant::Enchantment;
    use crate::item::{ArmorPiece, Item};

    fn rgba(layer: u16, x: usize, y: usize) -> [u8; 4] {
        let pixels = layer_pixels();
        let i = ((layer as usize - 1) * 64 * 64 + y * 64 + x) * 4;
        [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
    }

    #[test]
    fn layers_are_unique_and_fill_the_atlas() {
        let mut seen = [false; ARRAY_LAYERS as usize];
        seen[0] = true;
        for kind in ArmorKind::ALL {
            for inner in [false, true] {
                let i = layer(kind, inner) as usize;
                assert!(!seen[i], "{kind:?} {inner}");
                seen[i] = true;
            }
        }
        for inner in [false, true] {
            let i = leather_overlay(inner) as usize;
            assert!(!seen[i]);
            seen[i] = true;
        }
        for pattern in crate::inventory::components::TrimPattern::ALL {
            for inner in [false, true] {
                let i = trim_layer(pattern, inner) as usize;
                assert!(!seen[i], "{pattern:?} {inner}");
                seen[i] = true;
            }
        }
        // R6c: the baby sheets.
        for i in ArmorKind::ALL.map(baby_layer).into_iter().chain([baby_leather_overlay()]) {
            assert!(!seen[i as usize], "{i}");
            seen[i as usize] = true;
        }
        assert!(seen.iter().all(|s| *s));
        assert_eq!(layer_pixels().len(), (ARRAY_LAYERS as usize - 1) * 64 * 64 * 4);
        assert_eq!((leather_overlay(false), leather_overlay(true)), (13, 14));
        assert_eq!((layer(ArmorKind::Turtle, false), layer(ArmorKind::Turtle, true)), (15, 16));
    }

    /// R6c: the baby sheets follow the trims, one per material and the
    /// overlay, and paint every texel a face of the baby nets samples
    /// (helmets keep their visor; the overlay only its seams).
    #[test]
    fn baby_sheets_cover_javas_baby_nets() {
        let mut seen = vec![false; ARRAY_LAYERS as usize];
        for kind in ArmorKind::ALL {
            let i = baby_layer(kind) as usize;
            assert!(!seen[i] && i >= BABY_LAYERS as usize, "{kind:?}");
            seen[i] = true;
        }
        assert_eq!(baby_leather_overlay() as u32, ARRAY_LAYERS - 1);
        assert_eq!(ARRAY_LAYERS, 64);
        let pixels = layer_pixels();
        let at = |layer: u16, x: usize, y: usize| {
            let i = ((layer as usize - 1) * 64 * 64 + y * 64 + x) * 4;
            [pixels[i], pixels[i + 1], pixels[i + 2], pixels[i + 3]]
        };
        for kind in ArmorKind::ALL {
            let l = baby_layer(kind);
            // Every net's top face and a side texel of each part.
            for (uv, size, part) in BABY_NETS {
                let [u, v] = uv.map(|c| c as usize);
                let d = size[2].ceil() as usize;
                assert_eq!(at(l, u + d, v)[3], 255, "{kind:?} {part:?} top");
                assert_eq!(at(l, u, v + d)[3], 255, "{kind:?} {part:?} side");
            }
            // The helmet's visor is open; nothing outside the nets.
            assert_eq!(at(l, 8 + 4, 8 + 5)[3], 0, "{kind:?} visor");
            assert_eq!(at(l, 50, 50)[3], 0);
            assert_eq!(at(l, 40, 0)[3], 0);
        }
        assert_ne!(at(baby_layer(ArmorKind::Iron), 20, 21), at(baby_layer(ArmorKind::Gold), 20, 21));
        let overlay = baby_leather_overlay();
        assert_eq!(at(overlay, 8 + 4, 3)[3], 0, "the overlay leaves the helmet's top to the dye");
        assert!((0..64).any(|x| at(overlay, x, 20)[3] == 255), "seams");
    }

    #[test]
    fn boots_and_leggings_split_the_leg_texture() {
        // Right-leg front face, top and bottom rows (see `paint`).
        let iron_outer = layer(ArmorKind::Iron, false);
        let iron_inner = layer(ArmorKind::Iron, true);
        assert_eq!(rgba(iron_outer, 4, 20)[3], 0, "thigh is not a boot");
        assert_eq!(rgba(iron_outer, 4, 31)[3], 255);
        assert_eq!(rgba(iron_inner, 4, 20)[3], 255);
        assert_eq!(rgba(iron_inner, 4, 31)[3], 0, "leggings stop above the boot");
        assert_ne!(rgba(layer(ArmorKind::Chain, false), 4, 31)[..3], rgba(iron_outer, 4, 31)[..3]);
        assert_eq!(rgba(iron_inner, 8, 8)[3], 0, "helmet lives on the outer sheet");
        assert!(rgba(leather_overlay(false), 44, 22)[3] == 255 || rgba(leather_overlay(false), 40, 22)[3] == 255);
    }

    #[test]
    fn worn_stacks_keep_slot_material_and_glint() {
        let mut helmet = Stack::new(Item::armor(ArmorPiece::Helmet, ArmorMaterial::Diamond), 1);
        helmet.enchants = helmet.enchants.with(Enchantment::Protection, 1);
        let boots = Stack::new(Item::armor(ArmorPiece::Boots, ArmorMaterial::Leather), 1);
        let plate = Stack::new(Item::armor(ArmorPiece::Chestplate, ArmorMaterial::Netherite), 1);
        let worn = from_stacks(&[Some(helmet), Some(plate), None, Some(boots)]);
        assert_eq!(worn[0], Some(Worn { kind: ArmorKind::Diamond, glint: true, dye: None, trim: None }));
        assert_eq!(worn[1], Some(Worn { kind: ArmorKind::Netherite, glint: false, dye: None, trim: None }));
        assert_eq!(worn[3], Some(Worn { kind: ArmorKind::Leather, glint: false, dye: None, trim: None }));
        assert!(worn[2].is_none());
    }

    /// `Mob.EQUIPMENT_POPULATION_ORDER` is head, chest, legs, feet: a
    /// partial set always has its helmet (VoxelCraft started at the boots
    /// before v0.14).
    #[test]
    fn monster_rolls_match_java_slot_order() {
        let mut any = 0;
        let mut counts = [0; ArmorKind::ALL.len()];
        for seed in 0..2000 {
            let mut rng = super::super::Rng::new(seed);
            let armor = roll_monster_armor(&mut rng, false, 1.0);
            let equipped: Vec<_> = armor.iter().enumerate().filter_map(|(i, k)| k.map(|k| (i, k))).collect();
            if equipped.is_empty() {
                continue;
            }
            any += 1;
            assert!(armor[ArmorPiece::Helmet as usize].is_some(), "the head is first");
            // Each later piece needs every earlier one.
            let order = POPULATION_ORDER.map(|p| armor[p as usize].is_some());
            assert!(order.windows(2).all(|w| w[0] || !w[1]), "{armor:?}");
            let kind = equipped[0].1;
            assert!(equipped.iter().all(|(_, k)| *k == kind));
            counts[kind as usize] += 1;
        }
        assert!((200..450).contains(&any), "{any}");
        assert!(counts[ArmorKind::Chain as usize] > 0);
        assert!(counts[ArmorKind::Copper as usize] > 0, "26.3 monsters roll copper armor");
        assert_eq!(counts[ArmorKind::Netherite as usize], 0);
    }

    /// `Mob.populateDefaultEquipmentSlots`: after the helmet, each further piece is
    /// skipped with probability 0.25, or 0.1 when the level difficulty is Hard.
    #[test]
    fn hard_difficulty_skips_later_pieces_one_time_in_ten() {
        let full_sets = |hard: bool| {
            let (mut armored, mut full) = (0u32, 0u32);
            for seed in 0..60000 {
                let armor = roll_monster_armor(&mut super::super::Rng::new(seed), hard, 1.0);
                let pieces = armor.iter().flatten().count();
                armored += u32::from(pieces > 0);
                full += u32::from(pieces == 4);
            }
            f64::from(full) / f64::from(armored)
        };
        // Four pieces need three passed checks: 0.75^3 = 0.422 against 0.9^3 = 0.729.
        assert!((full_sets(false) - 0.422).abs() < 0.05, "{}", full_sets(false));
        assert!((full_sets(true) - 0.729).abs() < 0.05, "{}", full_sets(true));
    }

    /// The 15% roll scales with the special multiplier.
    #[test]
    fn local_difficulty_scales_spawn_gear() {
        let rate = |special: f32| {
            let armored = (0..40000)
                .filter(|&seed| {
                    roll_monster_armor(&mut super::super::Rng::new(seed), false, special).iter().any(Option::is_some)
                })
                .count();
            armored as f64 / 40000.0
        };
        assert_eq!(rate(0.0), 0.0, "a new Normal world spawns plain mobs");
        assert!((rate(0.5) - 0.075).abs() < 0.01, "{}", rate(0.5));
    }
}
