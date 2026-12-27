//! Procedural 16x16 inventory icons for non-block items.
//!
//! Each sprite is built from simple shapes (diagonal handles, arcs, blobs)
//! and shaded like Minecraft's item art: light from the top left, a dark rim
//! on the bottom right.

use crate::item::{ArmorMaterial, ArmorPiece, Sprite, Tier, ToolKind};
use crate::simulation::effects::Effect;
use crate::world::block::tex;
use crate::world::noise::hash_f;

type Rgba = [u8; 4];

const CLEAR: Rgba = [0, 0, 0, 0];
const HANDLE: [u8; 3] = [137, 103, 39];
const HANDLE_DARK: [u8; 3] = [86, 64, 26];

/// Pixel centre, so shapes are symmetric on the 16x16 grid.
pub(super) fn centre(x: i32, y: i32) -> (f32, f32) {
    (x as f32 + 0.5, y as f32 + 0.5)
}

/// Deterministic sprite noise; `variation` picks an independent pattern.
/// A procedural graphics helper with no cryptographic purpose.
pub(super) fn noise(x: i32, y: i32, variation: u64) -> f32 {
    hash_f(x, y, 0, 0x17E3 ^ variation)
}

pub(super) fn tint(c: [u8; 3], f: f32) -> Rgba {
    let s = |v: u8| (v as f32 * f).clamp(0.0, 255.0) as u8;
    [s(c[0]), s(c[1]), s(c[2]), 255]
}

/// Shades a pixel of a filled shape: a highlight where the shape's top or
/// left edge is, a dark rim on its bottom and right edges.
pub(super) fn shaded(inside: &dyn Fn(i32, i32) -> bool, x: i32, y: i32, c: [u8; 3], grain: f32) -> Option<Rgba> {
    if !inside(x, y) {
        return None;
    }
    let f = if !inside(x + 1, y) || !inside(x, y + 1) {
        0.62
    } else if !inside(x - 1, y) || !inside(x, y - 1) {
        1.22
    } else {
        1.0
    };
    Some(tint(c, f * (1.0 - grain + noise(x, y, c[0] as u64) * grain * 2.0)))
}

/// Tool material colour.
fn tier_colour(tier: Tier) -> [u8; 3] {
    match tier {
        Tier::Wood => [160, 128, 76],
        Tier::Stone => [128, 128, 128],
        Tier::Iron => [212, 212, 212],
        Tier::Gold => [246, 208, 62],
        Tier::Diamond => [70, 222, 210],
        Tier::Netherite => [104, 94, 102],
        Tier::Copper => [200, 118, 86],
    }
}

/// Two-pixel diagonal stick from the bottom left up to column `top`.
fn handle(x: i32, y: i32, from: i32, top: i32) -> Option<Rgba> {
    if !(from..=top).contains(&x) {
        return None;
    }
    match x + y {
        15 => Some(tint(HANDLE, 0.95 + noise(x, y, 1) * 0.1)),
        16 => Some(tint(HANDLE_DARK, 1.0)),
        _ => None,
    }
}

/// Original v0.16 weapon icons on the same diagonal as the tools: `u`
/// across the shaft (15–16 on it), `v` along it (towards the top right).
fn weapon(i: u8, x: i32, y: i32) -> Option<Rgba> {
    let (u, v) = (x + y, x - y);
    match i {
        // Trident: a teal shaft, a crossbar and three prongs.
        0 => {
            let fork = |x: i32, y: i32| {
                let (u, v) = (x + y, x - y);
                (15..=16).contains(&u) && (5..=14).contains(&v)
                    || ((11..=12).contains(&u) || (19..=20).contains(&u)) && (5..=11).contains(&v)
                    || (5..=6).contains(&v) && (11..=20).contains(&u)
            };
            shaded(&fork, x, y, [96, 190, 176], 0.06).or_else(|| {
                ((15..=16).contains(&u) && (-15..=4).contains(&v))
                    .then(|| tint(if u == 15 { [66, 132, 124] } else { [38, 82, 78] }, 0.95 + noise(x, y, 41) * 0.1))
            })
        }
        // Mace: a heavy, ridged iron head on a short pale grip.
        1 => {
            let head = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                let r = (px - 11.0).powi(2) + (py - 5.0).powi(2);
                r <= 12.5 || (r <= 20.0 && ((x - 11).abs() <= 0 || (y - 5).abs() <= 0))
            };
            if let Some(p) = shaded(&head, x, y, [86, 86, 96], 0.08) {
                let ridge = (x + y - 16).abs() <= 0 && head(x - 1, y) && head(x + 1, y);
                return Some(if ridge { tint([150, 150, 162], 1.0) } else { p });
            }
            ((1..=8).contains(&x) && (15..=16).contains(&u))
                .then(|| tint(if u == 15 { [176, 190, 214] } else { [104, 112, 140] }, 0.95 + noise(x, y, 43) * 0.1))
        }
        // Spears: a long shaft with a leaf-shaped head in the tier's colour.
        n => {
            let tier = crate::weapons::SPEAR_TIERS[usize::from(n - 2).min(6)];
            let c = tier_colour(tier);
            let blade = |x: i32, y: i32| {
                let (u, v) = (x + y, x - y);
                let half = if v >= 11 { (14 - v) as f32 * 0.5 + 0.5 } else { (v - 6) as f32 * 0.55 + 0.5 };
                (7..=14).contains(&v) && ((u as f32) - 15.5).abs() <= half
            };
            if let Some(p) = shaded(&blade, x, y, c, 0.05) {
                return Some(if u == 15 && (8..=13).contains(&v) { tint(c, 1.25) } else { p });
            }
            // v1.0 gap track 6: the shaft runs into the head (it stopped
            // six pixels short, leaving the head floating).
            handle(x, y, 0, 11)
        }
    }
}

fn tool(kind: ToolKind, tier: Tier, x: i32, y: i32) -> Option<Rgba> {
    let c = tier_colour(tier);
    // Coordinates along the handle: `u` across it (15..16 on the handle,
    // smaller towards the top left), `v` along it (grows towards the top right).
    let head: Box<dyn Fn(i32, i32) -> bool> = match kind {
        ToolKind::Pickaxe => Box::new(|x, y| {
            // An arc around the grip, tapering to points at both ends.
            let (px, py) = centre(x, y);
            let (dx, dy) = (px - 0.5, 15.5 - py);
            let (r, a) = ((dx * dx + dy * dy).sqrt(), dy.atan2(dx).to_degrees());
            let taper = ((a - 45.0).abs() - 20.0).max(0.0) * 0.1;
            (4.0..=86.0).contains(&a) && r >= 10.6 + taper && r <= 13.6 - taper * 0.4
        }),
        ToolKind::Axe => Box::new(|x, y| {
            let (u, v) = (x + y, x - y);
            let half = 1.6 + (14 - u) as f32 * 0.5;
            (7..=14).contains(&u) && (v as f32 - 4.5).abs() <= half
        }),
        ToolKind::Shovel => Box::new(|x, y| {
            let (u, v) = ((x + y) as f32 - 15.5, (x - y) as f32 - 7.5);
            (u / 3.6).powi(2) + (v / 5.2).powi(2) <= 1.0 && v >= -4.0
        }),
        ToolKind::Hoe => Box::new(|x, y| {
            let (u, v) = (x + y, x - y);
            (8..=16).contains(&u) && (6..=9).contains(&v)
        }),
        ToolKind::Sword => Box::new(|x, y| {
            let (u, v) = (x + y, x - y);
            let blade = (-4..=11).contains(&v) && (14..=16).contains(&u) || v == 12 && u == 15;
            let guard = (-7..=-5).contains(&v) && (11..=19).contains(&u) && (v == -6 || (12..=18).contains(&u));
            blade || guard
        }),
    };
    if let Some(p) = shaded(&*head, x, y, c, 0.05) {
        // A bright ridge down the middle of sword blades.
        if kind == ToolKind::Sword && x + y == 15 && (-4..=10).contains(&(x - y)) {
            return Some(tint(c, 1.3));
        }
        return Some(p);
    }
    let top = match kind {
        ToolKind::Sword => -1,
        // v1.0 gap track 6: up into the blade (a pixel short before).
        ToolKind::Shovel => 9,
        ToolKind::Pickaxe => 9,
        ToolKind::Hoe | ToolKind::Axe => 11,
    };
    if kind == ToolKind::Sword {
        // Short grip and pommel below the guard.
        return handle(x, y, 1, 4);
    }
    handle(x, y, 1, top)
}

/// Leather is drawn pale grey: like Java's leather textures it is multiplied
/// by the `minecraft:dye` tint (`components::dye_tint`), which is the dyed
/// colour or `#A06540` undyed.
const LEATHER_BASE: [u8; 3] = [236, 236, 236];

fn armor_colour(material: ArmorMaterial) -> [u8; 3] {
    match material {
        ArmorMaterial::Leather => LEATHER_BASE,
        ArmorMaterial::Iron => [206, 206, 206],
        ArmorMaterial::Gold => [246, 208, 62],
        ArmorMaterial::Diamond => [70, 222, 210],
        ArmorMaterial::Netherite => [96, 88, 94],
        ArmorMaterial::Turtle => [58, 140, 83],
        ArmorMaterial::Copper => [200, 118, 86],
        ArmorMaterial::Chainmail => [168, 168, 174],
    }
}

/// Armor icons, symmetric about the vertical centre line.
fn armor(piece: ArmorPiece, material: ArmorMaterial, x: i32, y: i32) -> Option<Rgba> {
    let shape = |x: i32, y: i32| {
        // Distance from the centre line: 0 for the middle two columns.
        let d = if x < 8 { 7 - x } else { x - 8 };
        match piece {
            // A dome, open at the bottom for the face.
            ArmorPiece::Helmet => (3..=11).contains(&y) && d <= if y == 3 { 3 } else { 5 } && !(y >= 8 && d <= 2),
            // Wide shoulders, a neck cutout and a narrower body.
            ArmorPiece::Chestplate => {
                ((2..=5).contains(&y) && d <= 6 && !(y <= 3 && d <= 1)) || ((6..=13).contains(&y) && d <= 4)
            }
            // A waistband over two legs.
            ArmorPiece::Leggings => ((2..=4).contains(&y) && d <= 5) || ((5..=13).contains(&y) && (2..=5).contains(&d)),
            // Two boots, toes pointing out.
            ArmorPiece::Boots => {
                ((7..=10).contains(&y) && (2..=4).contains(&d)) || ((11..=13).contains(&y) && (2..=6).contains(&d))
            }
        }
    };
    let p = shaded(&shape, x, y, armor_colour(material), 0.06)?;
    // Chainmail: open links on every other pixel inside the rim.
    if material == ArmorMaterial::Chainmail && (x + y) % 2 == 0 && shape(x + 1, y) && shape(x, y + 1) {
        return Some(tint(armor_colour(material), 0.48));
    }
    Some(p)
}

/// Horse armor seen from the side: a body plate with a neck guard rising to
/// the right and a trim along its lower edge.
fn horse_armor(material: ArmorMaterial, x: i32, y: i32) -> Option<Rgba> {
    let shape = |x: i32, y: i32| {
        let body = (2..=11).contains(&x) && (7..=12).contains(&y) && !(x == 2 && (y == 7 || y == 12));
        let neck = (9..=13).contains(&x) && (2..=7).contains(&y) && x + y >= 13 && x - y <= 8;
        body || neck
    };
    let c = armor_colour(material);
    let p = shaded(&shape, x, y, c, 0.06)?;
    if y == 11 && (3..=10).contains(&x) {
        return Some(tint(c, 0.7));
    }
    Some(p)
}

/// Nautilus armor: a curled shell plate with a spiral groove.
fn nautilus_armor(material: ArmorMaterial, x: i32, y: i32) -> Option<Rgba> {
    let shape = |x: i32, y: i32| {
        let (px, py) = centre(x, y);
        let (dx, dy) = (px - 8.0, py - 8.5);
        dx * dx + dy * dy <= 6.2 * 6.2 && !(dy > 3.5 && dx < -2.0)
    };
    let c = armor_colour(material);
    let p = shaded(&shape, x, y, c, 0.06)?;
    let (px, py) = centre(x, y);
    let (dx, dy) = (px - 8.0, py - 8.5);
    let r = (dx * dx + dy * dy).sqrt();
    let a = dy.atan2(dx).rem_euclid(std::f32::consts::TAU);
    // Groove radius grows by 2 px a turn.
    let groove = (r - a / std::f32::consts::PI).rem_euclid(2.0);
    if r > 0.8 && groove < 0.55 {
        return Some(tint(c, 0.62));
    }
    Some(p)
}

/// v1.14 Track 6: of a white potion or tipped arrow `sprite`, the texels
/// its potion colours (`tinted`), or the others: those that would differ
/// were it black.
pub fn potion_part(sprite: Sprite, tinted: bool, x: usize, y: usize) -> Rgba {
    let black = match sprite {
        Sprite::Bottle(_) => Sprite::Bottle(Some([0; 3])),
        Sprite::SplashBottle(_) => Sprite::SplashBottle([0; 3]),
        Sprite::LingeringBottle(_) => Sprite::LingeringBottle([0; 3]),
        _ => Sprite::TintedArrow([0; 3]),
    };
    let texel = pixel(sprite, x, y);
    if (texel != pixel(black, x, y)) == tinted { texel } else { CLEAR }
}

pub fn pixel(sprite: Sprite, x: usize, y: usize) -> Rgba {
    let (x, y) = (x as i32, y as i32);
    let (px, py) = centre(x, y);
    let disc = |cx: f32, cy: f32, r: f32| {
        move |x: i32, y: i32| {
            let (px, py) = centre(x, y);
            (px - cx).powi(2) + (py - cy).powi(2) <= r * r
        }
    };
    let out = match sprite {
        Sprite::Egg | Sprite::TintedEgg(_) => {
            let egg = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                let nx = (px - 8.0) / 3.2;
                let ny = (py - 8.2) / 4.4;
                nx * nx + ny * ny <= 1.0
            };
            // v0.15 Track D: blue and brown eggs share the white egg's shape,
            // speckled in a deeper shade of their shell.
            let (shell, speck) = match sprite {
                Sprite::TintedEgg(c) => (c, c.map(|v| (u16::from(v) * 7 / 10) as u8)),
                _ => ([244, 236, 214], [214, 168, 92]),
            };
            shaded(&egg, x, y, shell, 0.04).map(|p| if (x + y) % 5 == 0 { tint(speck, 0.9) } else { p })
        }
        Sprite::SpawnEgg(base, spots) => {
            // Original v0.18 icon: an upright egg, taller and rounder than the
            // chicken egg, with irregular spots of the second colour and a
            // small highlight at the top left.
            let egg = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                let nx = (px - 8.0) / if py < 8.5 { 4.6 - (8.5 - py) * 0.12 } else { 4.6 };
                let ny = (py - 8.5) / 6.2;
                nx * nx + ny * ny <= 1.0
            };
            shaded(&egg, x, y, base, 0.05).map(|p| {
                let spot = |cx: f32, cy: f32, r: f32| (px - cx).powi(2) + (py - cy).powi(2) <= r * r;
                if (x, y) == (6, 4) || (x, y) == (6, 5) {
                    tint(base, 1.35)
                } else if spot(10.0, 6.0, 1.6) || spot(6.5, 10.5, 1.9) || spot(10.5, 12.0, 1.2) || spot(5.0, 7.5, 0.8) {
                    let edge = !egg(x + 1, y) || !egg(x, y + 1);
                    tint(spots, if edge { 0.7 } else { 1.0 })
                } else {
                    p
                }
            })
        }
        Sprite::TrimTemplate(pattern) => trim_template(pattern, x, y),
        Sprite::Bowl(soup) => {
            let bowl = |x: i32, y: i32| (3..=12).contains(&x) && (8..=13).contains(&y) && y < 17 - (x - 7).abs();
            if (4..=11).contains(&x)
                && (8..=9).contains(&y)
                && let Some(c) = soup
            {
                Some(tint(c, 0.9 + noise(x, y, 41) * 0.2))
            } else {
                shaded(&bowl, x, y, [137, 94, 51], 0.04)
            }
        }
        Sprite::Shears => {
            let blade = |x: i32, y: i32| (3..=10).contains(&y) && ((x - y).abs() <= 1 || (x + y - 15).abs() <= 1);
            let ring = |x: i32, y: i32| {
                let a = (x - 4).pow(2) + (y - 12).pow(2);
                let b = (x - 11).pow(2) + (y - 12).pow(2);
                (2..=9).contains(&a) || (2..=9).contains(&b)
            };
            shaded(&blade, x, y, [210, 215, 217], 0.02).or_else(|| shaded(&ring, x, y, [106, 110, 116], 0.03))
        }
        Sprite::Stick => handle(x, y, 2, 13),
        Sprite::Tool(kind, tier) => tool(kind, tier, x, y),
        Sprite::Weapon(i) => weapon(i, x, y),
        Sprite::Armor(piece, material) => armor(piece, material, x, y),
        Sprite::HorseArmor(material) => horse_armor(material, x, y),
        Sprite::NautilusArmor(material) => nautilus_armor(material, x, y),
        Sprite::Minecart(c) => {
            let body = |x: i32, y: i32| (2..=13).contains(&x) && (6..=11).contains(&y);
            let wheel = |x: i32, y: i32| {
                let a = (x - 5).pow(2) + (y - 13).pow(2);
                let b = (x - 10).pow(2) + (y - 13).pow(2);
                a <= 4 || b <= 4
            };
            shaded(&body, x, y, c, 0.04).or_else(|| shaded(&wheel, x, y, [40, 40, 44], 0.02))
        }
        Sprite::Lump(c) => {
            let lump = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                let d = ((px - 8.0).powi(2) + (py - 8.5).powi(2)).sqrt();
                d < 4.6 + noise(x / 2, y / 2, 3) * 1.8
            };
            let fleck = noise(x, y, 4) < 0.12;
            shaded(&lump, x, y, if fleck { c.map(|channel| channel.saturating_add(40)) } else { c }, 0.1)
        }
        Sprite::Ingot(c) => {
            // A bar seen from above at an angle: a lighter top face and a
            // darker front face.
            let bar = |x: i32, y: i32| {
                let skew = x as f32 - (11 - y) as f32 * 0.5;
                (5..=11).contains(&y) && (1.5..=11.5).contains(&skew)
            };
            let face = if y <= 7 { 1.1 } else { 0.86 };
            shaded(&bar, x, y, c, 0.03).map(|p| tint([p[0], p[1], p[2]], face))
        }
        Sprite::Gem(c) => {
            let gem = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                (px - 8.0).abs() / 6.5 + (py - 8.0).abs() / 7.0 <= 1.0 && py >= 2.5
            };
            let facet = if py < 5.0 {
                1.25
            } else if px + py > 17.0 {
                0.8
            } else {
                1.0
            };
            shaded(&gem, x, y, c, 0.03).map(|p| tint([p[0], p[1], p[2]], facet))
        }
        Sprite::Apple => {
            let stem = (x == 8 && (2..=4).contains(&y)).then_some(tint([90, 60, 25], 1.0));
            let leaf = ((x == 9 || x == 10) && y == 3 || x == 10 && y == 2).then_some(tint([70, 150, 40], 1.0));
            let body = |x: i32, y: i32| disc(6.5, 9.5, 4.6)(x, y) || disc(9.5, 9.5, 4.6)(x, y);
            let shine = (5..=6).contains(&x) && (7..=8).contains(&y);
            stem.or(leaf).or_else(|| {
                shaded(&body, x, y, [210, 30, 35], 0.06).map(|p| if shine { [255, 200, 200, 255] } else { p })
            })
        }
        Sprite::GoldenApple => {
            let stem = (x == 8 && (2..=4).contains(&y)).then_some(tint([90, 60, 25], 1.0));
            let body = |x: i32, y: i32| disc(6.5, 9.5, 4.6)(x, y) || disc(9.5, 9.5, 4.6)(x, y);
            let shine = (5..=6).contains(&x) && (7..=8).contains(&y);
            stem.or_else(|| {
                shaded(&body, x, y, [248, 200, 40], 0.06).map(|p| if shine { [255, 250, 190, 255] } else { p })
            })
        }
        Sprite::EnchantedGoldenApple => {
            let stem = (x == 8 && (2..=4).contains(&y)).then_some(tint([90, 60, 25], 1.0));
            let body = |x: i32, y: i32| disc(6.5, 9.5, 4.6)(x, y) || disc(9.5, 9.5, 4.6)(x, y);
            let shine = (5..=6).contains(&x) && (7..=8).contains(&y);
            let sparkle = matches!((x, y), (11, 7) | (12, 8) | (11, 9) | (10, 8) | (4, 11) | (5, 12) | (9, 12));
            stem.or_else(|| {
                shaded(&body, x, y, [248, 200, 40], 0.06).map(|p| {
                    if shine {
                        [255, 250, 190, 255]
                    } else if sparkle {
                        [226, 170, 255, 255]
                    } else {
                        p
                    }
                })
            })
        }
        Sprite::Bread => {
            let loaf = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                let (u, v) = ((px + py - 16.0) / 1.414, (px - py) / 1.414);
                (u / 3.2).powi(2) + (v / 7.0).powi(2) <= 1.0
            };
            let score = (x - y).rem_euclid(4) == 0 && (x + y - 15).abs() <= 1;
            shaded(&loaf, x, y, if score { [230, 190, 110] } else { [190, 125, 50] }, 0.06)
        }
        Sprite::Meat(flesh, fat) => {
            let cut = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                let (u, v) = ((px + py - 16.0) / 1.414, (px - py) / 1.414);
                (u / 4.6).powi(2) + (v / 6.6).powi(2) <= 1.0
            };
            // Fat along the upper-right rim.
            let rim = !cut(x + 1, y - 1) || !cut(x + 2, y - 2);
            shaded(&cut, x, y, if rim { fat } else { flesh }, 0.08)
        }
        Sprite::Drumstick(c) => {
            let meat = disc(6.5, 6.5, 4.6);
            let bone = |x: i32, y: i32| {
                (x - y).abs() <= 1 && (8..=12).contains(&x) && (8..=12).contains(&y)
                    || disc(13.0, 12.0, 1.3)(x, y)
                    || disc(12.0, 13.0, 1.3)(x, y)
            };
            shaded(&meat, x, y, c, 0.08).or_else(|| shaded(&bone, x, y, [235, 230, 215], 0.02))
        }
        Sprite::Bone => {
            let bone = |x: i32, y: i32| {
                let shaft = (x + y == 15 || x + y == 16) && (4..=11).contains(&x);
                let knob = |cx: i32, cy: i32| (x - cx).abs() <= 1 && (y - cy).abs() <= 1 && (x - cx) + (y - cy) != 2;
                shaft || knob(3, 12) || knob(12, 3) || (x, y) == (2, 11) || (x, y) == (4, 13) || (x, y) == (11, 2)
            };
            shaded(&bone, x, y, [232, 228, 210], 0.03)
        }
        Sprite::String => {
            let wave = 7.5 + (px * 0.9).sin() * 3.0 + (px - 8.0) * 0.3;
            ((py - wave).abs() < 0.8 && (1..=14).contains(&x))
                .then_some(tint([235, 235, 235], 0.9 + noise(x, y, 5) * 0.2))
        }
        Sprite::Feather => {
            let quill = (x + y == 15) && (2..=13).contains(&x);
            let vane = |x: i32, y: i32| {
                let (u, v) = ((x + y) as f32 - 15.0, (x - y) as f32 - 1.0);
                u <= 0.0 && (u / 3.8).powi(2) + (v / 10.0).powi(2) <= 1.0
            };
            if quill { Some(tint([200, 200, 200], 1.0)) } else { shaded(&vane, x, y, [245, 245, 245], 0.04) }
        }
        Sprite::Powder(c) => {
            let pile = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                py >= 6.5 + (px - 8.0).abs() * 0.7 && py <= 13.5 && (1..=14).contains(&x)
            };
            let grain = if noise(x, y, 6) < 0.3 { 0.6 } else { 1.0 };
            shaded(&pile, x, y, c, 0.15).map(|p| tint([p[0], p[1], p[2]], grain))
        }
        Sprite::Leather => {
            let hide = |x: i32, y: i32| {
                let notch = noise(x / 3, y / 3, 7) < 0.25 && (x == 3 || x == 12 || y == 3 || y == 12);
                (3..=12).contains(&x) && (3..=12).contains(&y) && !notch
            };
            shaded(&hide, x, y, [150, 82, 42], 0.1)
        }
        Sprite::Seeds => {
            // A scatter of small grains, lit from the top left.
            const GRAINS: [(i32, i32); 7] = [(4, 4), (9, 3), (12, 7), (6, 8), (10, 11), (3, 12), (7, 13)];
            GRAINS.iter().find_map(|&(gx, gy)| {
                let shade = match (x - gx, y - gy) {
                    (0, 0) => 1.3,
                    (1, 0) => 1.0,
                    (1, 1) => 0.7,
                    _ => return None,
                };
                Some(tint([110, 140, 48], shade))
            })
        }
        Sprite::Wheat => {
            // Three stalks fanning up from a tied base, with grain heads.
            (-1..=1).find_map(|k: i32| {
                let sx = 8.0 + k as f32 * (15 - y) as f32 / 3.0;
                let col = sx.round() as i32;
                let head = (2..=7).contains(&y);
                let on = (2..=15).contains(&y) && (x == col || head && x == col + 1);
                on.then(|| match y {
                    11 => tint([120, 82, 40], 1.0),
                    _ if head => tint([226, 184, 72], if (x + y) % 2 == 0 { 1.1 } else { 0.85 }),
                    _ => tint([196, 168, 84], 0.95 + noise(x, y, 8) * 0.1),
                })
            })
        }
        Sprite::Bed | Sprite::ColoredBed(_) => {
            // Side view: pillow on the left, red blanket, wooden frame, legs.
            let bed = |x: i32, y: i32| {
                ((5..=11).contains(&y) && (1..=14).contains(&x))
                    || ((12..=13).contains(&y) && ((1..=2).contains(&x) || (13..=14).contains(&x)))
            };
            let c = match (x, y) {
                (_, 10..) => [137, 103, 39],
                (1..=4, _) => [236, 236, 230],
                _ => {
                    if let Sprite::ColoredBed(c) = sprite {
                        c
                    } else {
                        [178, 34, 34]
                    }
                }
            };
            shaded(&bed, x, y, c, 0.05)
        }
        Sprite::MelonSlice => {
            // A half-disc wedge: green rind on the curve, red flesh with seeds.
            let wedge = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                py >= 5.0 && (px - 8.0).powi(2) + (py - 5.0).powi(2) <= 7.0 * 7.0
            };
            let (px, py) = centre(x, y);
            let r = ((px - 8.0).powi(2) + (py - 5.0).powi(2)).sqrt();
            let seed = (x + 2 * y) % 5 == 0 && r < 4.5 && py > 6.0;
            let c = if r > 5.6 {
                [70, 140, 40]
            } else if r > 4.9 {
                [210, 230, 150]
            } else if seed {
                [40, 30, 20]
            } else {
                [220, 60, 50]
            };
            shaded(&wedge, x, y, c, 0.04)
        }
        Sprite::Bow => {
            // A wooden limb bowed toward the top left, strung corner to
            // corner along the other diagonal.
            let bend = |s: i32| 7.5 * (1.0 - (s as f32 / 11.0).powi(2));
            let limb = |x: i32, y: i32| {
                let (s, k) = (x - y, 15 - (x + y));
                s.abs() <= 11 && (k as f32 - bend(s)).abs() <= 1.0
            };
            let (s, k) = (x - y, 15 - (x + y));
            let grip = s.abs() <= 1 && (k as f32 - bend(s)).abs() <= 1.0;
            if grip {
                Some(tint(HANDLE_DARK, 1.0))
            } else if limb(x, y) {
                shaded(&limb, x, y, HANDLE, 0.05)
            } else {
                (k == 0 && s.abs() <= 11).then_some(tint([225, 225, 225], 0.95))
            }
        }
        Sprite::BowPulling(stage) => {
            // v1.1 Track 7: the bow drawn back (`bow_pulling_0` to `_2`):
            // the limbs bend further and the string is pulled from the
            // grip's side toward the bottom right, an arrow nocked on it
            // along the diagonal, its head past the grip.
            let pull = [3.0, 4.0, 5.0][usize::from(stage.min(2))];
            let reach = 11.0 - f32::from(stage);
            let bend = |s: f32| (7.5 + f32::from(stage) * 0.5) * (1.0 - (s / reach).powi(2));
            let limb = |x: i32, y: i32| {
                let (s, k) = ((x - y) as f32, (15 - (x + y)) as f32);
                s.abs() <= reach && (k - bend(s)).abs() <= 1.0
            };
            let (s, k) = ((x - y) as f32, (15 - (x + y)) as f32);
            let grip = s.abs() <= 1.0 && (k - bend(s)).abs() <= 1.0;
            let string = s.abs() <= reach && (k + pull * (1.0 - s.abs() / reach)).abs() <= 0.5;
            let shaft = s == 0.0 && (-pull..=10.0).contains(&k);
            let head = (10.0..=13.0).contains(&k) && s.abs() <= (13.0 - k) / 2.0 + 0.1;
            let fletch = s.abs() == 1.0 && (-pull..=-pull + 3.0).contains(&k);
            if head {
                Some(tint([160, 160, 166], if s < 0.0 { 1.1 } else { 0.9 }))
            } else if shaft {
                Some(tint(HANDLE, if k < 7.0 { 1.0 } else { 1.1 }))
            } else if fletch {
                Some(tint([235, 235, 235], if (x + y) % 2 == 0 { 1.0 } else { 0.8 }))
            } else if grip {
                Some(tint(HANDLE_DARK, 1.0))
            } else if limb(x, y) {
                shaded(&limb, x, y, HANDLE, 0.05)
            } else {
                string.then_some(tint([225, 225, 225], 0.95))
            }
        }
        Sprite::Cushion(c) => {
            // A plump square seen slightly from above: rounded corners, a
            // button in the middle and a seam round the edge.
            let cushion = |x: i32, y: i32| {
                let (dx, dy) = ((2 * x - 15).abs(), (2 * y - 17).abs());
                dx <= 13 && dy <= 9 && dx + dy <= 19
            };
            let seam = cushion(x, y) && !cushion(x + 1, y + 1) || !cushion(x - 1, y - 1) && cushion(x, y);
            if (x, y) == (7, 8) || (x, y) == (8, 8) {
                Some(tint(c, 0.65))
            } else if seam {
                shaded(&cushion, x, y, c, 0.03).map(|_| tint(c, 0.78))
            } else {
                shaded(&cushion, x, y, c, 0.05)
            }
        }
        Sprite::Decor(kind) => decor(kind, x, y),
        Sprite::Shield => {
            // A heater shield: planks face with an iron rim and boss.
            let inside = |x: i32, y: i32| (2..=14).contains(&y) && (x - 8).abs() <= 6 - (y - 4).max(0) * 6 / 10;
            if !inside(x, y) {
                None
            } else if !inside(x - 1, y) || !inside(x + 1, y) || !inside(x, y - 1) || !inside(x, y + 1) {
                Some(tint([176, 180, 188], 1.0))
            } else if (x - 8).abs() <= 1 && (6..=8).contains(&y) {
                Some(tint([210, 214, 220], 1.0))
            } else if (x - 8).abs() <= 1 || y == 8 {
                Some(tint([128, 98, 58], 1.0))
            } else {
                Some(tint([156, 124, 76], 1.0))
            }
        }
        Sprite::Totem => {
            // A gold totem with a green face.
            let body = |x: i32, y: i32| {
                ((2..=13).contains(&y) && (x - 8).abs() <= 3 && !(y >= 11 && (x - 8).abs() == 3))
                    || ((x - 8).abs() <= 5 && (5..=7).contains(&y))
            };
            if !body(x, y) {
                None
            } else if (4..=5).contains(&y) && ((x - 8).abs() == 1) {
                Some(tint([20, 30, 20], 1.0))
            } else if (8..=9).contains(&y) && (x - 8).abs() <= 1 {
                Some(tint([53, 133, 62], 1.0))
            } else {
                Some(tint([232, 188, 52], 1.0))
            }
        }
        Sprite::Crossbow { .. } | Sprite::CrossbowFirework | Sprite::CrossbowPulling(_) => {
            // A stock along the diagonal with a bowed limb across its top end.
            // `s` runs along the stock toward the top left, `k` across it.
            // v1.14 Track 7: the top left, as Java's lies, so that the hand's
            // transform points it ahead.
            let rocket = sprite == Sprite::CrossbowFirework;
            let loaded = rocket || matches!(sprite, Sprite::Crossbow { loaded: true });
            let (s, k) = ((15 - x - y) as f32, (y - x) as f32);
            let limb = |x: i32, y: i32| {
                let (s, k) = ((15 - x - y) as f32, (y - x) as f32);
                k.abs() <= 7.0 && (s - (4.0 + 0.07 * k * k)).abs() <= 0.8
            };
            let stock = |x: i32, y: i32| (y - x).abs() <= 1 && (15 - x - y).abs() <= 9;
            let string = if let Sprite::CrossbowPulling(stage) = sprite {
                // v1.1 Track 7: `crossbow_pulling_0` to `_2`: the string
                // drawn back down the stock a stage at a time, unloaded.
                let apex = [1.5, -0.5, -2.5][usize::from(stage.min(2))];
                k.abs() <= 6.0 && (s - (apex + (4.0 - apex) / 6.0 * k.abs())).abs() <= 0.6
            } else if loaded {
                k.abs() <= 6.0 && (s - (-3.0 + 1.17 * k.abs())).abs() <= 0.6
            } else {
                k.abs() <= 6.0 && (s - 3.0).abs() <= 0.5
            };
            let bolt = loaded && !rocket && k == 0.0 && (-3.0..=9.0).contains(&s);
            // v1.0 second gap round R3: `crossbow_firework` holds a rocket
            // instead: a red paper tube with a white band and a pointed
            // nose, wider than an arrow, along the stock.
            let nose = s >= 7.0;
            let tube = rocket && k.abs() <= 1.0 && (-3.0..=9.0).contains(&s) && (!nose || k == 0.0);
            if tube {
                Some(if nose {
                    tint([214, 214, 220], 1.0)
                } else if (2.0..=3.0).contains(&s) {
                    tint([236, 236, 236], 1.0)
                } else {
                    tint([186, 40, 36], if k == 0.0 { 1.05 } else { 0.85 })
                })
            } else if bolt {
                Some(if s >= 7.0 { tint([190, 190, 196], 1.0) } else { tint([150, 112, 60], 1.05) })
            } else if limb(x, y) {
                shaded(&limb, x, y, [96, 96, 104], 0.05)
            } else if string {
                Some(tint([225, 225, 225], 0.95))
            } else {
                shaded(&stock, x, y, HANDLE, 0.05)
            }
        }
        Sprite::FlintAndSteel => {
            // A curled steel striker (top right) and a flint chip (bottom left).
            let ring = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                let d = ((px - 10.0).powi(2) + (py - 6.0).powi(2)).sqrt();
                (2.2..=4.2).contains(&d) && !(px < 9.0 && py > 7.0)
            };
            let flint = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                (px - 5.0).abs() / 3.8 + (py - 11.0).abs() / 3.0 <= 1.0
            };
            shaded(&ring, x, y, [200, 200, 205], 0.04).or_else(|| shaded(&flint, x, y, [70, 70, 74], 0.08))
        }
        Sprite::Nugget(c) => {
            let nugget = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                ((px - 8.0) / 4.2).powi(2) + ((py - 9.0) / 3.4).powi(2) <= 1.0
            };
            shaded(&nugget, x, y, c, 0.08)
        }
        Sprite::Rod(c) => {
            // A diagonal rod, bright down the middle and hot orange at the edges.
            let on = (x + y - 15).abs() <= 1 && (2..=13).contains(&x);
            on.then(|| if x + y == 15 { tint(c, 1.15) } else { tint([240, 120, 20], 0.95 + noise(x, y, 6) * 0.1) })
        }
        Sprite::IceBall => {
            // v1.9 Track 3 (original): a lumpy ball of packed ice, its rim
            // chipped into facets, pale blue with darker seams where the
            // facets meet and a frosty highlight up and to the left.
            let ball = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                let (dx, dy) = (px - 8.0, py - 8.5);
                let a = dy.atan2(dx);
                let r = 5.3 + 0.45 * (a * 3.0).sin() + 0.3 * (a * 5.0 + 1.0).cos();
                dx * dx + dy * dy <= r * r
            };
            shaded(&ball, x, y, [170, 214, 242], 0.06).map(|p| {
                let seam = ((px - 0.6 * py - 2.6).abs() < 0.55 && py > 7.0)
                    || ((0.5 * px + py - 15.0).abs() < 0.5 && px > 8.5)
                    || ((py - 10.0).abs() < 0.5 && px < 7.0 && px > 4.0);
                let shine = (px - 6.0).powi(2) + (py - 6.0).powi(2) <= 2.1;
                if shine {
                    [242, 251, 255, 255]
                } else if seam {
                    tint([104, 158, 206], 0.95 + noise(x, y, 41) * 0.1)
                } else {
                    p
                }
            })
        }
        Sprite::Pearl(body, glint) => {
            // A dark sphere with a bright glint up and to the left, lighter
            // toward the rim like Java's pearl.
            let ball = disc(8.0, 8.5, 5.6);
            let (px, py) = centre(x, y);
            let shine = (px - 6.3).powi(2) + (py - 6.3).powi(2) <= 2.2;
            let rim = ((px - 8.0).powi(2) + (py - 8.5).powi(2)).sqrt() / 5.6;
            shaded(&ball, x, y, body, 0.05)
                .map(|p| if shine { tint(glint, 1.0) } else { tint([p[0], p[1], p[2]], 0.8 + rim * 0.6) })
        }
        Sprite::Wart => {
            // Three knobbly red bulbs clumped on a short stalk.
            let bulbs = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                [(5.5, 7.0, 3.4), (10.5, 6.0, 3.2), (8.0, 10.5, 3.6)]
                    .iter()
                    .any(|&(cx, cy, r)| (px - cx).powi(2) + (py - cy).powi(2) <= r * r)
            };
            let stalk = (7..=8).contains(&x) && (13..=15).contains(&y);
            if stalk {
                Some(tint([96, 18, 26], 1.0))
            } else {
                let spot = noise(x, y, 13) < 0.18;
                shaded(&bulbs, x, y, [168, 34, 42], 0.1).map(|p| if spot { tint([p[0], p[1], p[2]], 0.7) } else { p })
            }
        }
        Sprite::Paper => {
            // A pale sheet, slightly skewed, with faint ruled lines.
            let sheet =
                |x: i32, y: i32| (2..=13).contains(&y) && (3 + (y > 7) as i32..=12 + (y > 7) as i32).contains(&x);
            shaded(&sheet, x, y, [236, 234, 222], 0.03)
                .map(|p| if y % 3 == 0 && (5..=11).contains(&x) { tint([p[0], p[1], p[2]], 0.85) } else { p })
        }
        Sprite::Elytra => {
            // Original v0.16 icon: two folded wings side by side, grey-violet
            // membrane over darker ribs, the leading edges lighter.
            let wing = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                let side = if px < 8.0 { 8.0 - px } else { px - 8.0 };
                (1.0..=6.5).contains(&side) && py >= 2.0 + side * 0.3 && py <= 14.0 - (side - 3.0).abs() * 0.8
            };
            shaded(&wing, x, y, [146, 140, 168], 0.05).map(|p| {
                let (px, _) = centre(x, y);
                let side = if px < 8.0 { 8.0 - px } else { px - 8.0 };
                if (side - 2.5).abs() < 0.5 || (side - 4.5).abs() < 0.5 && y > 6 {
                    tint([96, 88, 120], 0.95)
                } else if side < 1.6 {
                    tint([196, 190, 214], 1.0)
                } else {
                    p
                }
            })
        }
        Sprite::FireworkRocket => {
            // Original v0.16 icon: a red-banded paper tube on a diagonal with
            // a grey cap and a short fuse.
            let along = (px - py) / std::f32::consts::SQRT_2;
            let across = (px + py - 16.0) / std::f32::consts::SQRT_2;
            let t = (along + 6.5) / 13.0;
            if (0.0..=0.82).contains(&t) && across.abs() <= 1.6 {
                let base = if (0.25..0.35).contains(&t) || (0.55..0.65).contains(&t) {
                    [196, 52, 44]
                } else if t > 0.7 {
                    [120, 120, 128]
                } else {
                    [232, 226, 210]
                };
                Some(tint(base, if across < 0.0 { 1.1 } else { 0.82 }))
            } else if (0.82..=1.0).contains(&t) && across.abs() <= 0.6 {
                Some(tint([70, 58, 44], 1.0))
            } else {
                None
            }
        }
        Sprite::FireworkStar => {
            // Original v0.16 icon: a pale ball of powder with lighter
            // flecks; the icon is tinted by the star's colours.
            let ball = disc(8.0, 8.5, 4.6);
            shaded(&ball, x, y, [232, 232, 232], 0.06)
                .map(|p| if (x * 3 + y * 5) % 7 == 0 { tint([255, 255, 255], 1.0) } else { p })
        }
        Sprite::Spyglass => {
            // Original v0.15 icon: a brass tube lying corner to corner, a
            // copper eyepiece ring and a violet lens at the far end, the
            // top right (v1.14 Track 7), as Java's lies.
            let along = (px - py) / std::f32::consts::SQRT_2;
            let across = (px + py - 16.0) / std::f32::consts::SQRT_2;
            let t = (along + 7.0) / 14.0;
            let radius = 1.3 + 0.6 * t;
            if !(0.0..=1.0).contains(&t) || across.abs() > radius {
                None
            } else if t > 0.88 {
                Some(tint([168, 112, 220], if across < 0.0 { 1.15 } else { 0.85 }))
            } else if (0.3..0.38).contains(&t) || t < 0.1 {
                Some(tint([196, 104, 62], if across < 0.0 { 1.1 } else { 0.8 }))
            } else {
                Some(tint(
                    [214, 170, 76],
                    if across < -0.4 {
                        1.12
                    } else if across > 0.6 {
                        0.72
                    } else {
                        0.95
                    },
                ))
            }
        }
        Sprite::WritableBook | Sprite::WrittenBook => {
            // Original v0.15 icons: the book's cover (brown for the book and
            // quill, deep red for a signed book with a gold clasp), with a
            // white quill across the book and quill.
            let written = sprite == Sprite::WrittenBook;
            let cover_rgb = if written { [128, 36, 34] } else { [122, 78, 46] };
            let quill = !written && ((x - 3) - (12 - y)).abs() <= 0 && (5..=14).contains(&x);
            let nib = !written && (x, y) == (4, 13);
            if nib {
                return [40, 40, 48, 255];
            }
            if quill {
                return tint([240, 240, 236], if x > 10 { 1.0 } else { 0.92 });
            }
            if written && (5..=6).contains(&x) && (7..=8).contains(&y) {
                return tint([236, 196, 72], 1.0);
            }
            let cover = |x: i32, y: i32| (3..=12).contains(&x) && (2..=13).contains(&y);
            if (11..=12).contains(&x) && (3..=12).contains(&y) {
                Some(tint([232, 226, 206], if y % 2 == 0 { 1.0 } else { 0.9 }))
            } else {
                shaded(&cover, x, y, cover_rgb, 0.06).map(|p| if x == 4 { tint([p[0], p[1], p[2]], 0.75) } else { p })
            }
        }
        Sprite::BannerPattern(i) => {
            // Original v0.15 icon: a parchment sheet with the pattern's
            // design pressed into it, as the item gives it to a loom.
            let sheet = |x: i32, y: i32| (3..=12).contains(&x) && (1..=14).contains(&y);
            if !sheet(x, y) {
                None
            } else {
                let item = voxelcraft::content::banner_patterns::item(i as usize);
                let design = voxelcraft::content::banner_patterns::provides(item).is_some_and(|p| {
                    let fx = (px - 3.0) / 10.0 * voxelcraft::content::banner_patterns::FLAG_W;
                    let fy = (py - 1.0) / 14.0 * voxelcraft::content::banner_patterns::FLAG_H;
                    voxelcraft::content::banner_patterns::mask(p, fx, fy) > 0.5
                });
                if design {
                    Some(tint([92, 70, 48], 0.95 + noise(x, y, 913) * 0.1))
                } else {
                    shaded(&sheet, x, y, [226, 214, 182], 0.05)
                }
            }
        }
        Sprite::Book(colour) => {
            // A leather cover with pale page edges on the right.
            let cover = |x: i32, y: i32| (3..=12).contains(&x) && (2..=13).contains(&y);
            if (11..=12).contains(&x) && (3..=12).contains(&y) {
                Some(tint([232, 226, 206], if y % 2 == 0 { 1.0 } else { 0.9 }))
            } else {
                shaded(&cover, x, y, colour, 0.06).map(|p| if x == 4 { tint([p[0], p[1], p[2]], 0.75) } else { p })
            }
        }
        Sprite::Template => {
            // Java's upgrade template: a chipped red-brown tablet, darker
            // at the rim, with a diamond-blue gem set in the middle.
            let tablet = |x: i32, y: i32| match y {
                1 | 13 => (4..=12).contains(&x),
                2..=12 => (3..=13).contains(&x),
                14 => (5..=9).contains(&x),
                _ => false,
            };
            let gem = |x: i32, y: i32| (x as f32 - 7.5).abs() + (y as f32 - 7.5).abs() <= 2.6;
            if gem(x, y) {
                let lit = if x + y <= 15 { 1.2 } else { 0.85 };
                Some(tint([75, 201, 201], lit * (0.95 + noise(x, y, 41) * 0.1)))
            } else if gem(x - 1, y) || gem(x + 1, y) || gem(x, y - 1) || gem(x, y + 1) {
                Some(tint([81, 21, 21], 1.0))
            } else {
                let rim = !tablet(x - 1, y) || !tablet(x + 1, y) || !tablet(x, y - 1) || !tablet(x, y + 1);
                let body = || tint([120, 54, 54], 0.9 + noise(x, y, 42) * 0.22);
                tablet(x, y).then(|| if rim { tint([52, 14, 14], 1.0) } else { body() })
            }
        }
        Sprite::EnderEye => {
            // A green pearl with a dark slit pupil.
            let ball = disc(8.0, 8.5, 5.6);
            let pupil = (7..=8).contains(&x) && (5..=11).contains(&y);
            shaded(&ball, x, y, [70, 160, 110], 0.06).map(|p| if pupil { [16, 36, 26, 255] } else { p })
        }
        Sprite::GlisteringMelon => {
            // The melon slice, its rind turned to gold, with sparkles.
            let sparkle = [(3, 3), (12, 2), (13, 9), (2, 9)]
                .iter()
                .any(|&(sx, sy)| (x == sx && (y - sy).abs() <= 1) || (y == sy && (x - sx).abs() <= 1));
            let p = pixel(Sprite::MelonSlice, x as usize, y as usize);
            if sparkle {
                Some([255, 250, 190, 255])
            } else if p[3] == 0 {
                None
            } else if u16::from(p[1]) > u16::from(p[0]) + 30 {
                Some(tint([246, 206, 60], p[1] as f32 / 140.0))
            } else {
                Some(p)
            }
        }
        Sprite::FermentedSpiderEye => {
            let eye = disc(8.0, 8.5, 5.5);
            let spot = (x + 2 * y) % 7 < 2;
            shaded(&eye, x, y, if spot { [92, 43, 29] } else { [151, 82, 48] }, 0.15)
        }
        Sprite::SpiderEye => {
            // A round red eye with darker spots and a glint.
            let eye = disc(8.0, 8.5, 5.5);
            let (px, py) = centre(x, y);
            let glint = (px - 6.0).powi(2) + (py - 6.0).powi(2) <= 1.5;
            let spot = [(9.5, 10.0), (6.5, 11.0), (10.5, 6.5)]
                .iter()
                .any(|&(sx, sy)| (px - sx).powi(2) + (py - sy).powi(2) <= 1.2);
            shaded(&eye, x, y, [170, 30, 40], 0.08).map(|p| {
                if glint {
                    [255, 220, 220, 255]
                } else if spot {
                    tint([p[0], p[1], p[2]], 0.55)
                } else {
                    p
                }
            })
        }
        Sprite::Bottle(liquid) => {
            // Java's bottle: a round flask with a neck and cork, glass
            // showing the liquid's colour, a highlight at the top left.
            let (px, py) = centre(x, y);
            let d = (px - 8.0).powi(2) + (py - 10.0).powi(2);
            let body = d <= 30.0;
            let neck = (6..=9).contains(&x) && (2..=4).contains(&y);
            let cork = (6..=9).contains(&x) && y <= 1;
            let rim = body && d > 21.0;
            let glint = (5..=6).contains(&x) && (8..=10).contains(&y);
            if cork {
                Some(tint([150, 104, 60], if x == 6 { 1.15 } else { 0.95 }))
            } else if neck || rim {
                Some(tint([210, 225, 240], if x + y < 14 { 1.1 } else { 0.8 }))
            } else if body && glint {
                Some([245, 250, 255, 255])
            } else if body {
                match liquid {
                    Some(c) => Some(tint(c, 1.15 - (py - 7.0) / 14.0)),
                    None => Some([200, 220, 240, 90]),
                }
            } else {
                None
            }
        }
        Sprite::SplashBottle(liquid) => {
            // A wider flask than the drinkable bottle, with a short neck and
            // a grey rim for the gunpowder.
            let (px, py) = centre(x, y);
            let d = (px - 8.0).powi(2) + (py - 10.0).powi(2);
            let body = d <= 38.0;
            let neck = (6..=9).contains(&x) && (3..=4).contains(&y);
            let cork = (6..=9).contains(&x) && (1..=2).contains(&y);
            let rim = body && d > 28.0;
            let glint = (4..=5).contains(&x) && (8..=10).contains(&y);
            if cork {
                Some(tint([150, 104, 60], if x == 6 { 1.15 } else { 0.95 }))
            } else if neck {
                Some(tint([150, 150, 156], 1.0))
            } else if rim {
                Some(tint([142, 142, 150], if x + y < 14 { 1.2 } else { 0.8 }))
            } else if body && glint {
                Some([245, 250, 255, 255])
            } else if body {
                Some(tint(liquid, 1.15 - (py - 7.0) / 14.0))
            } else {
                None
            }
        }
        Sprite::LingeringBottle(liquid) => {
            // v1.1 Track 7: a squat flask under a flared lip, banded round
            // its shoulder, the liquid (Java's tinted `potion_overlay`)
            // filling its round body.
            let (px, py) = centre(x, y);
            let d = (px - 8.0).powi(2) + (py - 10.5).powi(2);
            let body = d <= 32.0;
            let lip = (5..=10).contains(&x) && y == 2;
            let neck = (6..=9).contains(&x) && (3..=4).contains(&y);
            let rim = body && d > 22.0;
            let band = body && y == 7;
            let glint = (5..=6).contains(&x) && (9..=11).contains(&y);
            if lip {
                Some(tint([196, 208, 222], if x == 5 { 1.15 } else { 0.9 }))
            } else if neck {
                Some(tint([210, 225, 240], if x == 6 { 1.1 } else { 0.85 }))
            } else if rim || band {
                Some(tint([182, 196, 214], if x + y < 15 { 1.12 } else { 0.78 }))
            } else if body && glint {
                Some([245, 250, 255, 255])
            } else if body {
                Some(tint(liquid, 1.15 - (py - 7.5) / 14.0))
            } else {
                None
            }
        }
        Sprite::Door => {
            // The door's own two textures, squeezed to half width.
            let (layer, ty) = if y < 8 { (tex::DOOR_TOP, y * 2) } else { (tex::DOOR_BOTTOM, (y - 8) * 2) };
            (4..12).contains(&x).then(|| super::textures::pixel(layer, ((x - 4) * 2) as usize, ty as usize))
        }
        Sprite::ArmadilloScute => {
            let (dx, dy) = (x - 8, y - 8);
            (dx * dx * 2 + dy * dy < 58).then(|| {
                tint(if (y - 3) % 4 == 0 { [132, 87, 78] } else { [190, 137, 118] }, 0.9 + noise(x, y, 503) * 0.2)
            })
        }
        Sprite::WolfArmor => {
            let panel = (3..=12).contains(&x) && (4..=10).contains(&y)
                || (2..=5).contains(&x) && (9..=14).contains(&y)
                || (10..=13).contains(&x) && (9..=14).contains(&y);
            panel.then(|| {
                tint(if y == 6 || y == 9 { [144, 103, 94] } else { [215, 185, 164] }, 0.94 + noise(x, y, 507) * 0.12)
            })
        }
        Sprite::PotterySherd(i) => super::textures::pottery::icon(i as usize, x, y),
        // v0.16 Track C: original key, rod, gust and bottle icons.
        Sprite::TrialKey(ominous) => {
            let c = if ominous { [54, 168, 176] } else { [214, 138, 70] };
            let ring = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                let d = ((px - 5.0).powi(2) + (py - 5.0).powi(2)).sqrt();
                (1.6..=3.4).contains(&d)
            };
            let shaft = |x: i32, y: i32| (x - y).abs() <= 0 && (7..=13).contains(&x);
            let teeth = |x: i32, y: i32| (x == 11 && y == 13) || (x == 13 && y == 11) || (x == 12 && y == 13);
            let key = |x: i32, y: i32| ring(x, y) || shaft(x, y) || teeth(x, y);
            shaded(&key, x, y, c, 0.06)
        }
        Sprite::NetherStar => {
            // v0.16 Track C: an original pale four-pointed star with a
            // warm core and shorter diagonal rays.
            let (px, py) = centre(x, y);
            let (dx, dy) = ((px - 8.0).abs(), (py - 8.0).abs());
            let axis = dx * dy <= 1.2 && dx + dy <= 7.0;
            let diagonal = (dx - dy).abs() <= 0.8 && dx + dy <= 5.0;
            let core = dx + dy <= 2.5;
            if core {
                Some(tint([255, 252, 214], 1.0))
            } else if axis {
                Some(tint([236, 240, 228], 0.92 + noise(x, y, 31) * 0.1))
            } else if diagonal {
                Some(tint([214, 220, 236], 0.85))
            } else {
                None
            }
        }
        Sprite::BreezeRod => {
            // A pale, twisting rod with a cyan core.
            let on = (x + y - 15).abs() <= 1 && (2..=13).contains(&x);
            on.then(|| {
                if (x + y) == 15 && x % 3 != 0 {
                    tint([150, 230, 240], 1.0)
                } else {
                    tint([206, 214, 232], 0.9 + noise(x, y, 77) * 0.15)
                }
            })
        }
        Sprite::WindCharge => {
            // A swirling ball of air.
            let (px, py) = centre(x, y);
            let r = ((px - 8.0).powi(2) + (py - 8.0).powi(2)).sqrt();
            let a = (py - 8.0).atan2(px - 8.0);
            let swirl = ((a * 2.0 + r * 0.9).sin() > 0.2) as u8;
            (r <= 5.8).then(|| if swirl == 1 { tint([196, 222, 236], 1.0) } else { tint([150, 176, 210], 0.95) })
        }
        Sprite::Bundle(c) => {
            // Original v0.14 icon: a round leather pouch in the bundle's
            // colour, cinched at the neck by a pale string tie, its frilled
            // mouth open at the top with the dark inside showing.
            let pouch = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                ((px - 8.0) / 6.4).powi(2) + ((py - 10.6) / 4.9).powi(2) <= 1.0
            };
            let neck = |x: i32, y: i32| (5..=10).contains(&x) && (4..=6).contains(&y);
            let mouth =
                |x: i32, y: i32| (4..=11).contains(&x) && (2..=3).contains(&y) && !(y == 2 && (x == 4 || x == 11));
            if (y == 6 && (5..=10).contains(&x)) || (x == 11 && (6..=8).contains(&y)) || (x == 12 && y == 9) {
                Some(tint([214, 196, 150], if x == 5 { 1.1 } else { 0.95 }))
            } else if mouth(x, y) {
                let inside = y == 3 && (6..=9).contains(&x);
                Some(if inside { tint(c, 0.38) } else { tint(c, if y == 2 { 1.18 } else { 0.9 }) })
            } else if neck(x, y) {
                Some(tint(
                    c,
                    if x == 5 {
                        1.12
                    } else if x == 10 {
                        0.66
                    } else {
                        0.9
                    },
                ))
            } else if pouch(x, y) {
                let seam = x == 8 && (9..=14).contains(&y);
                shaded(&pouch, x, y, c, 0.06).map(|p| if seam { tint(c, 0.74) } else { p })
            } else {
                None
            }
        }
        Sprite::BundleOpenBack(c) => {
            // Original v1.0 icon: the open pouch's far rim and its dark
            // inside, drawn behind the stack the bundle holds up.
            let (px, py) = centre(x, y);
            let mouth = ((px - 8.0) / 6.2).powi(2) + ((py - 8.4) / 3.4).powi(2);
            if mouth > 1.0 || py > 10.5 {
                None
            } else if mouth > 0.62 && py < 8.4 {
                Some(tint(c, if x <= 7 { 1.12 } else { 0.98 }))
            } else {
                Some(tint(c, 0.34))
            }
        }
        Sprite::BundleOpenFront(c) => {
            // Original v1.0 icon: the pouch's front, rounded below a pale
            // frilled near rim, with the string tie hanging at its side;
            // it covers the lower part of the stack held up in it.
            let body = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                ((px - 8.0) / 6.6).powi(2) + ((py - 10.9) / 4.6).powi(2) <= 1.0 && y >= 9
            };
            if (x == 13 && (9..=11).contains(&y)) || (x == 14 && y == 12) {
                Some(tint([214, 196, 150], 0.95))
            } else if body(x, y) && y == 9 {
                Some(tint(c, if (x + y) % 3 == 0 { 1.25 } else { 1.12 }))
            } else if body(x, y) {
                let seam = x == 8 && (11..=14).contains(&y);
                shaded(&body, x, y, c, 0.06).map(|p| if seam { tint(c, 0.74) } else { p })
            } else {
                None
            }
        }
        Sprite::Harness(c) => {
            // Original v0.14 icon: a quilted pad of the dye's colour under a
            // leather strap carrying two round glass goggles.
            let pad = |x: i32, y: i32| {
                let (dx, dy) = ((2 * x - 15).abs(), (2 * y - 19).abs());
                dx <= 13 && dy <= 9 && dx + dy <= 20
            };
            let lens = |x: i32, y: i32, cx: f32| {
                let (px, py) = centre(x, y);
                ((px - cx).powi(2) + (py - 3.5).powi(2)).sqrt()
            };
            let (left, right) = (lens(x, y, 4.5), lens(x, y, 11.5));
            let near = left.min(right);
            if near <= 1.6 {
                let glint = (x, y) == (4, 3) || (x, y) == (11, 3);
                Some(if glint { tint([236, 250, 255], 1.0) } else { tint([150, 206, 226], 0.95) })
            } else if near <= 2.6 {
                Some(tint([58, 56, 62], 1.0))
            } else if y == 3 && (1..=14).contains(&x) {
                Some(tint([128, 78, 44], 0.92 + noise(x, y, 811) * 0.12))
            } else if pad(x, y) {
                let quilt = (x == 5 || x == 10) && pad(x, y - 1) && pad(x, y + 1);
                shaded(&pad, x, y, c, 0.05).map(|p| if quilt { tint(c, 0.8) } else { p })
            } else {
                None
            }
        }
        Sprite::OminousBottle(level) => {
            let flask = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                ((px - 8.0) / 4.6).powi(2) + ((py - 10.0) / 4.4).powi(2) <= 1.0
                    || ((6..=9).contains(&x) && (2..=6).contains(&y))
            };
            // A single row of five spaced dots would run through the rim.
            let pips: &[(i32, i32)] = match level {
                0 => &[(7, 10)],
                1 => &[(6, 10), (9, 10)],
                2 => &[(5, 10), (7, 10), (9, 10)],
                3 => &[(6, 8), (9, 8), (6, 11), (9, 11)],
                _ => &[(5, 8), (9, 8), (7, 10), (5, 12), (9, 12)],
            };
            if pips.contains(&(x, y)) {
                Some(tint([230, 230, 230], 1.0))
            } else if (6..=9).contains(&x) && y == 2 {
                Some(tint([80, 70, 60], 1.0))
            } else {
                shaded(&flask, x, y, [38, 120, 92], 0.07)
            }
        }
        Sprite::ExperienceBottle => {
            // The drinkable bottle's flask holding swirls of green and sky
            // blue, with pale sparkles in the liquid.
            let (px, py) = centre(x, y);
            let swirl = ((px - 8.0) * 0.9 + (py - 10.0) * 0.6).sin() + ((py - 8.0) * 1.3).cos() * 0.5 > 0.2;
            let liquid = if swirl { [116, 214, 92] } else { [86, 170, 226] };
            let sparkle = [(9, 8), (6, 12), (10, 12)].contains(&(x, y));
            let p = pixel(Sprite::Bottle(Some(liquid)), x as usize, y as usize);
            if sparkle && p[3] == 255 { Some([236, 255, 214, 255]) } else { (p[3] > 0).then_some(p) }
        }
        Sprite::Brush => {
            // v1.14 Track 7: bristles at the top right, as Java's has them:
            // the hand's transform puts that end on what is brushed.
            let across = (15 - x - y).abs();
            if across <= 1 && (5..=14).contains(&y) {
                Some(tint([132, 92, 51], 1.0))
            } else if across <= 3 && (3..=6).contains(&y) {
                Some(tint([179, 105, 68], 1.0))
            } else if across <= 3 && (0..=3).contains(&y) {
                Some(tint(if x % 2 == 0 { [232, 220, 185] } else { [189, 174, 139] }, 1.0))
            } else {
                None
            }
        }
        Sprite::Horn => {
            // v1.14 Track 7: a curled horn: its open end at the top left,
            // down and round to a thin mouthpiece at the right, where Java's
            // blown pose has the player's mouth.
            let along = |t: f32| {
                let (a, b, c) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
                (a * 4.2 + b * 5.0 + c * 14.2, a * 6.9 + b * 16.7 + c * 9.9)
            };
            // How far along the horn a texel lies, from its open end.
            let place = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                (0..=32).map(|i| i as f32 / 32.0).find(|&t| {
                    let (cx, cy) = along(t);
                    (px - cx).hypot(py - cy) <= 3.2 - 2.5 * t
                })
            };
            let horn = |x: i32, y: i32| place(x, y).is_some();
            let inside = ((px - 4.2) / 2.2).powi(2) + ((py - 6.1) / 1.3).powi(2) <= 1.0;
            place(x, y).and_then(|t| {
                if inside {
                    return Some(tint([74, 60, 48], 1.0));
                }
                let growth = (t * 9.0).fract() < 0.3;
                let c = match t {
                    t if t > 0.93 => [116, 84, 54],
                    _ if growth => [150, 140, 122],
                    _ => [199, 191, 172],
                };
                shaded(&horn, x, y, c, 0.05)
            })
        }
        Sprite::TadpoleBucket => {
            if (6..=10).contains(&x) && (7..=9).contains(&y) || (4..=6).contains(&x) && y == 9 {
                Some(tint(if x == 9 && y == 7 { [231, 218, 166] } else { [78, 65, 43] }, 1.0))
            } else {
                Some(pixel(Sprite::Bucket(Some([56, 109, 184])), x as usize, y as usize))
            }
        }
        Sprite::Bucket(fluid) => {
            // A tapered pail seen from slightly above: rim, inside, handle.
            let pail = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                let half = 5.8 - (py - 6.0) * 0.18;
                (6.0..=14.0).contains(&py) && (px - 8.0).abs() <= half
            };
            let (px, py) = centre(x, y);
            let inside = (5.0..7.5).contains(&py) && (px - 8.0).abs() <= 4.6;
            let handle = py < 6.0 && ((px - 8.0).powi(2) / 36.0 + (py - 6.0).powi(2) / 20.0 - 1.0).abs() < 0.18;
            if inside {
                Some(match fluid {
                    Some(c) => tint(c, 0.9 + noise(x, y, 9) * 0.2),
                    None => tint([70, 70, 74], 1.0),
                })
            } else if handle {
                Some(tint([150, 150, 155], 1.0))
            } else {
                shaded(&pail, x, y, [200, 200, 205], 0.03)
            }
        }
        Sprite::Carrot => {
            let body = |x: i32, y: i32| (4..=12).contains(&y) && (x - 8).abs() <= (14 - y) / 3;
            shaded(&body, x, y, [214, 112, 28], 0.05).map(|p| if y <= 5 { tint([70, 150, 40], 1.0) } else { p })
        }
        Sprite::Potato { baked, poison } => {
            let colour = if poison {
                [120, 150, 60]
            } else if baked {
                [150, 96, 42]
            } else {
                [196, 164, 92]
            };
            let lump = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                (px - 8.0).powi(2) / 18.0 + (py - 8.5).powi(2) / 14.0 <= 1.0
            };
            shaded(&lump, x, y, colour, 0.08)
        }
        Sprite::Pie => {
            let wedge = |x: i32, y: i32| (3..=13).contains(&y) && (x - 8).abs() <= (y - 2) / 2;
            shaded(&wedge, x, y, [214, 126, 42], 0.05).map(|p| if y <= 5 { tint([232, 176, 72], 1.0) } else { p })
        }
        Sprite::Cake => {
            let slice = |x: i32, y: i32| (4..=13).contains(&y) && (3..=12).contains(&x);
            shaded(&slice, x, y, [150, 96, 52], 0.04).map(|p| if y <= 7 { tint([248, 248, 244], 1.0) } else { p })
        }
        Sprite::Boat(c, chest) => {
            let hull = |x: i32, y: i32| (7..=12).contains(&y) && (x - 8).abs() <= (15 - y);
            shaded(&hull, x, y, c, 0.06).or_else(|| {
                if chest && (5..=10).contains(&x) && (3..=7).contains(&y) {
                    Some(tint([135, 88, 40], 1.0))
                } else if x + y == 15 && (2..=7).contains(&x) {
                    Some(tint(c, 0.85))
                } else {
                    None
                }
            })
        }
        Sprite::Saddle => {
            let leather =
                |x: i32, y: i32| (4..=11).contains(&y) && (3..=12).contains(&x) && (y >= 7 || x <= 5 || x >= 10);
            shaded(&leather, x, y, [145, 80, 40], 0.04)
                .or_else(|| ((x == 3 || x == 12) && (11..=14).contains(&y)).then_some(tint([185, 185, 185], 1.0)))
        }
        // v1.14 Track 7: what these rods dangle hangs from their tip, on the
        // side the hand turns away from the player, as Java's does.
        Sprite::SteeringStick(c) => {
            if x + y == 16 && (2..=13).contains(&x) {
                Some(tint([128, 94, 55], if x % 3 == 0 { 0.85 } else { 1.0 }))
            } else if x == 13 && (4..=7).contains(&y) {
                Some(tint([214, 214, 208], 1.0))
            } else {
                let lure = |x: i32, y: i32| {
                    (11..=14).contains(&x) && (8..=12).contains(&y) && !(y == 12 && (x == 11 || x == 14))
                };
                shaded(&lure, x, y, c, 0.08)
            }
        }
        // v1.14 Track 19: cast, the rod alone: its line runs to the hook.
        Sprite::FishingRod | Sprite::FishingRodCast => {
            let cast = sprite == Sprite::FishingRodCast;
            // To the texel `FishingHookRenderer.getPlayerHandPos` ties the
            // line to in first person. A wrapped grip, a pale tip and a
            // reel tell it from a stick.
            let stick = (x + y).abs_diff(16) <= 1 && (2..=14).contains(&x);
            let line = !cast && x == 14 && (3..=11).contains(&y);
            let hook = !cast && ((x, y) == (13, 12) || (x, y) == (12, 11));
            let reel = matches!((x, y), (7, 11) | (6, 12) | (7, 12));
            if stick {
                let wood = match x {
                    2..=5 => [98, 66, 46],
                    14 => [206, 198, 178],
                    _ => [158, 110, 64],
                };
                // Lit along its upper edge.
                Some(tint(wood, [1.12, 1.0, 0.8][(x + y - 15) as usize]))
            } else if reel {
                Some(tint([140, 144, 150], if (x, y) == (7, 12) { 0.7 } else { 1.0 }))
            } else if line {
                Some(tint([220, 220, 216], 1.0))
            } else if hook {
                Some(tint([128, 130, 134], 1.0))
            } else {
                None
            }
        }
        Sprite::Fish { salmon, cooked } => {
            let body = |x: i32, y: i32| {
                let (px, py) = centre(x, y);
                (px - 8.0).powi(2) / 22.0 + (py - 8.0).powi(2) / 10.0 <= 1.0
            };
            let colour = match (salmon, cooked) {
                (false, false) => [150, 160, 130],
                (false, true) => [196, 168, 110],
                (true, false) => [214, 112, 92],
                (true, true) => [176, 82, 64],
            };
            shaded(&body, x, y, colour, 0.06)
        }
        Sprite::Compass => compass_face(0, 32, x, y, [62, 86, 112], [176, 40, 36]),
        Sprite::RecoveryCompass => compass_face(0, 32, x, y, [38, 52, 58], [78, 214, 196]),
        // Original record: a dark grooved platter with a coloured label.
        Sprite::MusicDisc(i) => {
            let (dx, dy) = (px - 8.0, py - 8.0);
            let r = dx.hypot(dy);
            if r > 7.0 {
                None
            } else if r < 0.9 {
                Some(tint([20, 20, 22], 1.0))
            } else if r < 2.6 {
                let h = i as f32 * 0.618_034;
                let hue = |o: f32| ((((h + o).fract() * std::f32::consts::TAU).sin() * 0.5 + 0.5) * 200.0 + 40.0) as u8;
                Some(tint([hue(0.0), hue(0.33), hue(0.67)], 1.0))
            } else {
                let groove = (r * 2.0) as i32 % 2 == 0;
                let shine = dx - dy > 3.0 && dx - dy < 5.0;
                Some(tint(if shine { [92, 92, 100] } else { [34, 32, 38] }, if groove { 0.85 } else { 1.0 }))
            }
        }
        // A broken wedge of a record.
        Sprite::DiscFragment => {
            let (dx, dy) = (px - 4.0, py - 12.0);
            let r = dx.hypot(dy);
            let wedge = r < 10.0 && dx > 0.0 && dy < 0.0 && dx + (y % 3) as f32 > -dy * 0.4;
            wedge.then(|| tint([40, 38, 44], if (r * 2.0) as i32 % 2 == 0 { 0.85 } else { 1.05 }))
        }
        // A glinting dark crystal shard.
        Sprite::EchoShard => {
            let shard = |x: i32, y: i32| {
                let (u, v) = (x + y, x - y);
                (8..=22).contains(&u) && v.abs() <= 3 - (u - 15).abs() / 3
            };
            shaded(&shard, x, y, [22, 74, 88], 0.08)
                .map(|p| if (x + 2 * y) % 7 == 0 { tint([108, 230, 220], 1.0) } else { p })
        }
        Sprite::Map(explorer) => {
            if (2..14).contains(&x) && (2..14).contains(&y) {
                let rgb = if x == 2 || x == 13 || y == 2 || y == 13 {
                    [112, 76, 42]
                } else if explorer && (x - y).abs() < 2 && (5..11).contains(&x) {
                    [174, 48, 37]
                } else if (x == 6 || x == 10) && y > 4 {
                    [190, 165, 111]
                } else {
                    [229, 213, 164]
                };
                Some([rgb[0], rgb[1], rgb[2], 255])
            } else {
                None
            }
        }
        Sprite::Clock => compass_face(0, 64, x, y, [236, 214, 150], [250, 196, 48]),
        // v1.1 Track 7: a tipped arrow's head takes its potion's colour.
        Sprite::Arrow | Sprite::TintedArrow(_) | Sprite::SpectralArrow => {
            let head = |x: i32, y: i32| {
                let (u, v) = (x + y, x - y);
                (6..=11).contains(&v) && (u - 15).abs() <= (12 - v) / 2
            };
            let fletch = |x: i32, y: i32| {
                let (u, v) = (x + y, x - y);
                (-12..=-7).contains(&v) && (13..=17).contains(&u) && u != 15
            };
            shaded(
                &head,
                x,
                y,
                match sprite {
                    Sprite::TintedArrow(c) => c,
                    Sprite::SpectralArrow => [246, 206, 72],
                    _ => [160, 160, 160],
                },
                0.02,
            )
            .or_else(|| {
                (x + y == 15 && (1..=10).contains(&x)).then_some(if matches!(sprite, Sprite::SpectralArrow) {
                    // Glowstone-dusted shaft.
                    tint([226, 186, 82], if x % 3 == 0 { 1.15 } else { 0.95 })
                } else {
                    tint(HANDLE, 1.0)
                })
            })
            .or_else(|| {
                let feather = if matches!(sprite, Sprite::SpectralArrow) { [250, 228, 140] } else { [235, 235, 235] };
                fletch(x, y).then_some(tint(feather, if (x + y) % 2 == 0 { 1.0 } else { 0.8 }))
            })
        }
    };
    out.unwrap_or(CLEAR)
}

/// v0.15 Track D: an armor trim smithing template. Each pattern has its own
/// original tablet colour, chipped at the rim, with a glyph sampled from the
/// pattern's armor mask in a lighter shade.
fn trim_template(pattern: u8, x: i32, y: i32) -> Option<Rgba> {
    const BODY: [[u8; 3]; 18] = [
        [176, 104, 70],  // bolt: copper
        [92, 112, 128],  // coast: slate
        [204, 180, 120], // dune: sand
        [96, 156, 132],  // eye: teal
        [120, 160, 200], // flow: sky
        [150, 92, 70],   // host: clay
        [168, 108, 80],  // raiser
        [112, 44, 44],   // rib: nether red
        [104, 104, 112], // sentry: cobble
        [140, 96, 64],   // shaper
        [44, 60, 72],    // silence: deep dark
        [64, 52, 56],    // snout: blackstone
        [150, 110, 160], // spire: purpur
        [72, 150, 140],  // tide: prismarine
        [132, 140, 150], // vex
        [36, 72, 84],    // ward
        [176, 128, 92],  // wayfinder
        [86, 120, 70],   // wild: moss
    ];
    let body = BODY[usize::from(pattern) % 18];
    let tablet = |x: i32, y: i32| match y {
        1 | 13 => (4..=12).contains(&x),
        2..=12 => (3..=13).contains(&x),
        14 => (6..=10).contains(&x),
        _ => false,
    };
    if !tablet(x, y) {
        return None;
    }
    let rim = !tablet(x - 1, y) || !tablet(x + 1, y) || !tablet(x, y - 1) || !tablet(x, y + 1);
    if rim {
        return Some(tint(body, 0.45));
    }
    let p = crate::inventory::components::TrimPattern::ALL[usize::from(pattern) % 18];
    // A 7x7 window of the pattern's mask, from the chestplate front.
    let glyph = (5..=11).contains(&x)
        && (4..=10).contains(&y)
        && voxelcraft::content::trim::mask(p, false, [20 + (x - 5) as usize, 20 + (y - 4) as usize]).is_some();
    Some(if glyph { tint(body, 1.45) } else { tint(body, 0.88 + noise(x, y, 43) * 0.2) })
}

/// The v0.12 decoration items: a frame (golden for the glow frame) round
/// leather or a glowing backing, a small landscape painting, and an armor
/// stand's posts on a stone slab.
fn decor(kind: u8, x: i32, y: i32) -> Option<Rgba> {
    let border = |x: i32, y: i32| {
        (1..=14).contains(&x) && (1..=14).contains(&y) && !((3..=12).contains(&x) && (3..=12).contains(&y))
    };
    match kind {
        0 | 1 => {
            let wood = if kind == 1 { [222, 176, 84] } else { [150, 106, 58] };
            let back = if kind == 1 { [84, 196, 178] } else { [128, 84, 50] };
            shaded(&border, x, y, wood, 0.08).or_else(|| {
                ((3..=12).contains(&x) && (3..=12).contains(&y)).then(|| tint(back, 0.85 + noise(x, y, 61) * 0.2))
            })
        }
        2 => shaded(&border, x, y, [124, 86, 50], 0.08).or_else(|| {
            ((3..=12).contains(&x) && (3..=12).contains(&y)).then(|| {
                let hill = 9 - ((x as f32 * 0.9).sin() * 1.5) as i32;
                if (x - 9).pow(2) + (y - 5).pow(2) <= 2 {
                    tint([240, 214, 110], 1.0)
                } else if y >= hill {
                    tint([84, 140, 64], 0.85 + noise(x, y, 62) * 0.2)
                } else {
                    tint([120, 170, 230], 0.9 + y as f32 * 0.015)
                }
            })
        }),
        _ => {
            let posts = |x: i32, y: i32| {
                (x == 7 || x == 8) && (1..=13).contains(&y)
                    || (4..=11).contains(&x) && (4..=5).contains(&y)
                    || (5..=10).contains(&x) && y == 9
                    || (x == 6 || x == 9) && (10..=13).contains(&y)
            };
            let slab = |x: i32, y: i32| (3..=12).contains(&x) && (14..=15).contains(&y);
            shaded(&posts, x, y, [176, 138, 84], 0.05).or_else(|| shaded(&slab, x, y, [150, 150, 150], 0.08))
        }
    }
}

/// One compass or clock frame. `frame` 0 points the marker up; later frames turn clockwise.
pub fn compass_face(frame: u16, frames: u16, x: i32, y: i32, face: [u8; 3], marker: [u8; 3]) -> Option<Rgba> {
    let (px, py) = centre(x, y);
    let (dx, dy) = (px - 8.0, py - 8.0);
    let radius = dx.hypot(dy);
    if !(2.2..7.2).contains(&radius) {
        return None;
    }
    let angle = frame as f32 / frames as f32 * std::f32::consts::TAU;
    let (nx, ny) = (angle.sin(), -angle.cos());
    let along = dx * nx + dy * ny;
    let side = (dx * ny - dy * nx).abs();
    if along > 0.4 && along < 4.8 && side < 0.7 {
        Some(tint(marker, 1.0))
    } else if along < -0.4 && along > -3.2 && side < 0.55 {
        Some(tint([230, 230, 226], 1.0))
    } else if radius > 5.4 {
        Some(tint([168, 132, 62], 0.85 + (7.2 - radius) * 0.08))
    } else {
        Some(tint(face, 0.92 + noise(x, y, 6) * 0.12))
    }
}

/// 8x8 glyphs of the status effect icons, drawn at double size.
fn effect_glyph(effect: Effect) -> [&'static str; 8] {
    match effect {
        Effect::Speed => {
            ["........", "##..##..", ".##..##.", "..##..##", "..##..##", ".##..##.", "##..##..", "........"]
        }
        Effect::Slowness => {
            ["........", "..##..##", ".##..##.", "##..##..", "##..##..", ".##..##.", "..##..##", "........"]
        }
        Effect::Strength => {
            ["......##", ".....###", "....###.", "#..###..", ".####...", "..##....", ".#.##...", "#...#..."]
        }
        Effect::Weakness => {
            ["......##", ".....###", "....#.#.", "#.......", ".##.#...", "..##....", ".#.##...", "#...#..."]
        }
        Effect::InstantHealth => {
            [".##..##.", "########", "########", "########", ".######.", "..####..", "...##...", "........"]
        }
        Effect::InstantDamage => {
            ["#......#", ".#....#.", "..#..#..", "...##...", "...##...", "..#..#..", ".#....#.", "#......#"]
        }
        Effect::Regeneration => {
            [".##..##.", "#..##..#", "#......#", "#......#", ".#....#.", "..#..#..", "...##...", "........"]
        }
        Effect::Poison => {
            ["...##...", "...##...", "..####..", ".######.", ".######.", "########", ".######.", "..####.."]
        }
        Effect::Resistance => {
            ["########", "#......#", "#..##..#", "#..##..#", ".#....#.", "..#..#..", "...##...", "........"]
        }
        Effect::FireResistance => {
            ["...#....", "..##..#.", "..###.#.", ".#####..", ".######.", "########", "########", ".######."]
        }
        Effect::NightVision => {
            ["........", "..####..", ".#....#.", "#..##..#", "#..##..#", ".#....#.", "..####..", "........"]
        }
        Effect::WaterBreathing => {
            [".....##.", "....#..#", "....#..#", ".##..##.", "#..#....", "#..#.##.", ".##.#..#", ".....##."]
        }
        Effect::JumpBoost => {
            ["...##...", "..####..", ".##..##.", "##....##", "...##...", "..####..", ".##..##.", "##....##"]
        }
        Effect::Wither => {
            ["..####..", ".######.", "##.##.##", "########", ".######.", "..#..#..", "..####..", "...##..."]
        }
        Effect::Hunger => {
            ["........", "..###...", ".#####..", "..###.#.", "...#.##.", "..#.##..", ".#.##...", "##......"]
        }
        Effect::MiningFatigue => {
            ["##....##", ".##..##.", "..####..", "...##...", "..####..", ".##..##.", "##....##", "........"]
        }
        Effect::DolphinsGrace => {
            ["....##..", "..#####.", ".######.", "#######.", "....####", "...##...", "..##....", ".##....."]
        }
        Effect::SlowFalling => {
            ["......##", ".....###", "....###.", "...###..", "..###...", ".###....", "##......", "#......."]
        }
        Effect::Blindness => {
            ["........", "..####..", ".######.", "########", "###..###", ".######.", "..####..", "........"]
        }
        Effect::Nausea => {
            ["..####..", ".#....#.", "#..##..#", "#.#..#.#", "#.#..#.#", "#..##.##", ".#....#.", "..####.."]
        }
        Effect::Luck | Effect::BadLuck => {
            [".##..##.", "########", "########", "########", ".######.", "..####..", "...##...", "........"]
        }
        Effect::Haste => {
            ["...###..", "..###...", ".#######", "######..", "...##...", "..##....", ".##.....", "##......"]
        }
        // A heart with a highlight cut out of its upper left lobe, like the golden hearts.
        Effect::Absorption | Effect::Saturation => {
            [".##..##.", "#.######", "########", "########", ".######.", "..####..", "...##...", "........"]
        }
        // An eye closing behind a dark veil.
        Effect::Darkness => {
            ["########", "#......#", "#.####.#", "##.##.##", "#.####.#", "#......#", "#.#..#.#", "########"]
        }
        // A broken outline of a person: the skin fades, equipment stays.
        Effect::Invisibility => {
            ["..####..", ".#....#.", ".#......", "..#..#..", "...##...", ".##..##.", "#.......", "#.#..#.#"]
        }
        // An original banner-like pennant for both omens.
        Effect::BadOmen | Effect::TrialOmen => {
            ["########", "#.####.#", "##.##.##", "###..###", "###..###", "##.##.##", ".######.", "...##..."]
        }
        // A heart with a plus cut out of it.
        Effect::HealthBoost => {
            [".##..##.", "###.####", "##...###", "###.####", ".######.", "..####..", "...##...", "........"]
        }
        // A ring with rays: an outline that shines.
        Effect::Glowing => {
            ["#..##..#", "..####..", ".##..##.", "##....##", "##....##", ".##..##.", "..####..", "#..##..#"]
        }
        // An arrow rising off a ledge.
        Effect::Levitation => {
            ["...##...", "..####..", ".##..##.", "##.##.##", "...##...", "...##...", "........", "########"]
        }
        // A frame around a lit core.
        Effect::ConduitPower => {
            ["#.####.#", "........", "#.#..#.#", "#..##..#", "#..##..#", "#.#..#.#", "........", "#.####.#"]
        }
        // A cut gem.
        Effect::HeroOfTheVillage => {
            ["...##...", "..####..", ".##.###.", "##.#####", "########", ".######.", "..####..", "...##..."]
        }
        // The omen pennant, crossed.
        Effect::RaidOmen => {
            ["########", "##.##.##", "###..###", "###..###", "##.##.##", "#.####.#", ".######.", "...##..."]
        }
        // A gust curling in on itself.
        Effect::WindCharged => {
            [".#####..", "#.....#.", "#.###..#", "#.#..#.#", "#.#.##.#", "#..#...#", ".#....#.", "..####.."]
        }
        // A web.
        Effect::Weaving => {
            ["#..##..#", ".#.##.#.", "..####..", "########", "########", "..####..", ".#.##.#.", "#..##..#"]
        }
        // A dripping cube with a face.
        Effect::Oozing => {
            ["########", "#......#", "#.##.#.#", "#......#", "#...##.#", "#......#", "########", "..#..#.."]
        }
        // A segmented crawling bug.
        Effect::Infested => {
            ["........", ".#.#.#..", "######..", "########", "######.#", ".#.#.#..", "........", "........"]
        }
        // A spiral shell trailing a bubble.
        Effect::BreathOfTheNautilus => {
            ["......#.", ".####...", "#....#.#", "#.##..#.", "#.#.#.#.", "#..#..#.", ".#...#..", "..###..."]
        }
        // v1.9 Track 3: a six-armed frost crystal with a hollow heart.
        Effect::Freezing => {
            ["#..##..#", ".#.##.#.", "..#..#..", "###..###", "###..###", "..#..#..", ".#.##.#.", "#..##..#"]
        }
    }
}

/// A pixel of a status effect's HUD icon: its glyph in the effect's
/// colour, lit from the top, with a dark outline.
pub fn effect_pixel(effect: Effect, x: usize, y: usize) -> Rgba {
    let glyph = effect_glyph(effect);
    let on = |x: i32, y: i32| {
        (0..16).contains(&x) && (0..16).contains(&y) && glyph[y as usize / 2].as_bytes()[x as usize / 2] == b'#'
    };
    let (x, y) = (x as i32, y as i32);
    if on(x, y) {
        tint(effect.colour(), 1.25 - y as f32 / 30.0)
    } else if on(x - 1, y) || on(x + 1, y) || on(x, y - 1) || on(x, y + 1) {
        [24, 24, 28, 255]
    } else {
        CLEAR
    }
}

/// Original silhouettes for map destinations, independent of Minecraft art.
pub fn map_decoration_pixel(kind: u16, x: usize, y: usize) -> Rgba {
    let (x, y) = (x as i32, y as i32);
    let filled = match kind {
        0 => {
            (3..13).contains(&x) && (10..14).contains(&y)
                || (5..11).contains(&x) && (7..10).contains(&y)
                || (7..9).contains(&x) && (3..7).contains(&y)
        }
        1 => (4..14).contains(&y) && ((14 - y) / 2 + 1..=14 - (14 - y) / 2 - 1).contains(&x),
        2 => {
            (3..13).contains(&x) && (7..11).contains(&y)
                || (x == 5 || x == 10) && (11..15).contains(&y)
                || (3..7).contains(&y) && (x - 8).abs() <= y
        }
        _ => (4..12).contains(&x) && (8..14).contains(&y) || (4..9).contains(&y) && (x - 8).abs() <= y - 3,
    };
    if !filled {
        return [0; 4];
    }
    let c = match kind {
        0 => [41, 126, 132],
        1 => [88, 119, 49],
        2 => [111, 75, 42],
        _ => [180, 100, 45],
    };
    if x == 7 && y > 9 { [38, 35, 29, 255] } else { [c[0], c[1], c[2], 255] }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;

    #[test]
    fn ominous_bottle_pips_stay_inside_the_flask_at_every_level() {
        let bottle = |level| crate::world::trial::ominous_bottle(level).info().sprite;
        for level in 0..=4 {
            let mut pips = 0;
            for y in 0..16 {
                for x in 0..16 {
                    let p = pixel(bottle(level), x, y);
                    assert_eq!(p[3], pixel(bottle(0), x, y)[3], "level {level} at ({x}, {y})");
                    if p == [230, 230, 230, 255] {
                        pips += 1;
                        for (u, v) in [(x - 1, y), (x + 1, y), (x, y - 1), (x, y + 1)] {
                            assert_eq!(pixel(bottle(0), u, v)[3], 255, "pip on the rim at ({x}, {y})");
                        }
                    }
                }
            }
            assert_eq!(pips, level + 1);
        }
    }

    #[test]
    fn every_sprite_draws_something_and_leaves_a_border() {
        for item in Item::all_items() {
            let sprite = item.info().sprite;
            let opaque =
                (0..16).flat_map(|y| (0..16).map(move |x| (x, y))).filter(|&(x, y)| pixel(sprite, x, y)[3] > 0);
            let count = opaque.clone().count();
            assert!(count > 12, "{} draws only {count} pixels", item.name());
        }
    }

    /// v1.14 Track 7: the held items whose use turns a certain end to the
    /// mouth, the eye or the block lie in their square as Java's do (the
    /// ends in `textures/item/{crossbow_standby,brush,spyglass,goat_horn}`),
    /// or the display transforms would point them elsewhere.
    #[test]
    fn held_icons_lie_the_way_the_hands_turn_them() {
        let opaque = |s: Sprite, x: usize, y: usize| pixel(s, x, y)[3] > 0;
        let crossbow = Sprite::Crossbow { loaded: false };
        // The bow at the top left with its ends either way, the butt low
        // and right.
        for (x, y) in [(4, 4), (11, 11)] {
            assert!(opaque(crossbow, x, y), "crossbow ({x}, {y})");
        }
        assert!(!opaque(crossbow, 12, 3) && !opaque(crossbow, 3, 12));
        // Bristles, lens and point at the top right.
        for sprite in [Sprite::Brush, Sprite::Spyglass] {
            assert!(opaque(sprite, 12, 3) && opaque(sprite, 3, 12), "{sprite:?}");
            assert!(!opaque(sprite, 3, 3) && !opaque(sprite, 12, 12), "{sprite:?}");
        }
        let violet = pixel(Sprite::Spyglass, 12, 3);
        assert!(violet[2] > violet[0] && violet[0] > violet[1], "the lens: {violet:?}");
        // What a rod dangles hangs below its tip.
        for sprite in [Sprite::FishingRod, Sprite::SteeringStick([214, 112, 28])] {
            assert!(opaque(sprite, 12, 4) && !opaque(sprite, 4, 4), "{sprite:?}");
            assert!((11..=14).any(|x| opaque(sprite, x, 11)), "{sprite:?}");
        }
        // v1.14 Track 19: a rod's tip is where `getPlayerHandPos` ties the
        // line in first person: 14.4 texels along, 1.6 down (Java's reaches
        // the fourteenth column too).
        for sprite in [Sprite::FishingRod, Sprite::FishingRodCast] {
            assert!(opaque(sprite, 14, 1) && !opaque(sprite, 15, 0), "{sprite:?}");
        }
        // The horn's open end at the left, its mouthpiece at the right.
        let height = |x: usize| (0..16).filter(|&y| opaque(Sprite::Horn, x, y)).count();
        assert!(height(3) >= 5 && (1..=2).contains(&height(13)), "{} {}", height(3), height(13));
        assert_eq!(pixel(Sprite::Horn, 4, 5)[..3], tint([74, 60, 48], 1.0)[..3], "open");
    }

    /// Every registered effect has an icon, tinted with its own colour, and
    /// the effects registered in v0.14 each have a silhouette of their own.
    #[test]
    fn every_effect_icon_draws_in_its_colour() {
        let mask = |e: Effect| {
            (0..16)
                .flat_map(|y| (0..16).map(move |x| (x, y)))
                .filter(|&(x, y)| effect_glyph(e)[y / 2].as_bytes()[x / 2] == b'#')
                .collect::<Vec<_>>()
        };
        for effect in Effect::ALL {
            let lit: Vec<_> = mask(effect);
            assert!(lit.len() > 40, "{} draws only {} pixels", effect.id(), lit.len());
            let top = effect_pixel(effect, lit[0].0, lit[0].1);
            let c = effect.colour();
            assert!(top[3] == 255 && (0..3).all(|i| top[i] >= c[i]), "{} is not lit in its colour", effect.id());
        }
        let first_new = Effect::HealthBoost as usize;
        for &new in &Effect::ALL[first_new..] {
            for &other in Effect::ALL.iter().filter(|&&o| o != new) {
                assert_ne!(mask(new), mask(other), "{} reuses the icon of {}", new.id(), other.id());
            }
        }
    }

    /// `cargo test --release icon_sheet -- --ignored` writes every item icon,
    /// magnified, to target/item_icons.png for eyeballing.
    #[test]
    #[ignore]
    fn icon_sheet() {
        const K: usize = 8;
        let items: Vec<Item> = Item::all_items().collect();
        let cols = 8;
        let rows = items.len().div_ceil(cols);
        let (w, h) = (cols * 17 * K, rows * 17 * K);
        let mut img = vec![60u8; w * h * 4];
        for (i, item) in items.iter().enumerate() {
            let (ox, oy) = ((i % cols) * 17 * K, (i / cols) * 17 * K);
            for y in 0..16 * K {
                for x in 0..16 * K {
                    let p = pixel(item.info().sprite, x / K, y / K);
                    let o = ((oy + y) * w + ox + x) * 4;
                    let bg = if (x / K + y / K).is_multiple_of(2) { 90 } else { 110 };
                    for c in 0..3 {
                        img[o + c] = ((p[c] as u32 * p[3] as u32 + bg * (255 - p[3] as u32)) / 255) as u8;
                    }
                    img[o + 3] = 255;
                }
            }
        }
        let file = std::fs::File::create("target/item_icons.png").unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.write_header().unwrap().write_image_data(&img).unwrap();
    }
}
