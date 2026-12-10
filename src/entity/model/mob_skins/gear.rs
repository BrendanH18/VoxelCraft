//! v1.10 Track 4: the nautilus's saddle (`NautilusSaddleModel`, texture
//! `nautilus_saddle`) and armor (`NautilusArmorModel`,
//! `equipment/nautilus_body/<material>`), drawn on the adult's rig
//! (`new_mobs::adult`). Only which faces Java's textures leave clear was
//! measured: the saddle covers 61% of the grown shell's top and a tenth
//! of its sides; the armor covers the upper shell (a quarter of its
//! underside, the rim), the lower shell's underside but a hole, its
//! front, three quarters of its sides, and the plane's front.

use super::super::new_mobs::adult::{ARMOR_PART, BONES, SADDLE_PART};
use super::*;

const LEATHER: Rgb = [116, 66, 34];
const LEATHER_DARK: Rgb = [78, 42, 22];
const KELP: Rgb = [58, 112, 64];
const BRASS: Rgb = [206, 172, 92];

/// The saddle: a leather seat over the shell's crown with a kelp-woven
/// pad, and a girth strap down each side.
fn saddle(at: &At) -> Option<Rgba> {
    if at.bone != SADDLE_PART {
        return None;
    }
    let (side, depth) = (at.inset(), at.depth());
    if at.top() {
        if side < 2 || !(1..=14).contains(&depth) {
            return None;
        }
        let rim = side == 2 || depth == 1 || depth == 14;
        return Some(if rim {
            speckle(LEATHER_DARK, at, 0.05)
        } else if (4..=11).contains(&depth) && side >= 4 {
            // The pad, woven.
            let weave = (at.texel[0] + at.texel[1]) % 2 == 0;
            shade(KELP, if weave { 1.05 } else { 0.9 })
        } else {
            speckle(LEATHER, at, 0.07)
        });
    }
    if at.side() && (7..=8).contains(&depth) && at.row() < 8 {
        let buckle = at.row() == 6;
        return Some(if buckle { shade(BRASS, 1.0) } else { speckle(LEATHER, at, 0.06) });
    }
    None
}

/// Each material's plate colour, its trim and its shadow.
fn palette(t: Tex) -> (Rgb, Rgb, Rgb) {
    match t - skins::NAUTILUS_ARMOR {
        0 => ([198, 112, 70], [120, 186, 150], [140, 74, 46]),
        1 => ([206, 208, 212], [246, 246, 246], [140, 142, 150]),
        2 => ([236, 196, 64], [255, 240, 150], [176, 124, 30]),
        3 => ([92, 214, 204], [214, 255, 248], [36, 140, 136]),
        _ => ([74, 66, 70], [124, 104, 96], [44, 38, 42]),
    }
}

/// The armor: overlapping plates following the shell's coil, riveted,
/// with a trimmed rim; clear where Java's is.
fn armor(t: Tex, at: &At) -> Option<Rgba> {
    if at.bone != ARMOR_PART {
        return None;
    }
    let (plate, trim, dark) = palette(t);
    let copper = t == skins::NAUTILUS_ARMOR;
    let metal = |c: Rgb, at: &At| {
        if copper && at.noise(0xC0) > 0.9 {
            // Verdigris creeping into copper.
            return speckle(trim, at, 0.05);
        }
        speckle(c, at, 0.05)
    };
    let (side, depth, row) = (at.inset(), at.depth(), at.row());
    let banded = |i: i32| {
        // A plate edge every four texels, a rivet in each.
        if i % 4 == 3 {
            Some(dark)
        } else if i % 4 == 1 && side % 4 == 2 {
            Some(trim)
        } else {
            None
        }
    };
    match at.cube {
        0 => {
            if at.bottom() {
                // Only its rim under the upper shell.
                let rim = side == 0 || depth == 0 || depth == 15;
                return rim.then(|| shade(dark, 1.0));
            }
            if at.top() && side == 0 || at.side() && row == 0 || (at.front() || at.back()) && row == 0 {
                return Some(metal(trim, at));
            }
            let i = if at.top() { depth } else { row + depth };
            Some(banded(i).map_or_else(|| metal(plate, at), |c| shade(c, 1.0)))
        }
        1 => {
            if at.top() || at.back() {
                return None;
            }
            if at.bottom() {
                // Open in the middle, round the body.
                let hole = side >= 4 && (6..=12).contains(&depth);
                return (!hole).then(|| metal(plate, at));
            }
            if at.side() && row < 2 {
                return None;
            }
            if at.front() && row == 0 || at.side() && row == 2 {
                return Some(metal(trim, at));
            }
            Some(banded(depth + row).map_or_else(|| metal(plate, at), |c| shade(c, 1.0)))
        }
        _ => {
            // The plane over the shell's mouth: its front only.
            if !at.front() {
                return None;
            }
            Some(if row == 0 || side == 0 { metal(trim, at) } else { metal(dark, at) })
        }
    }
}

/// Paints the saddle or one armor material.
pub(super) fn paint(t: Tex, img: &mut Image) {
    if t == skins::NAUTILUS_SADDLE {
        paint_bones(img, BONES, saddle);
    } else {
        paint_bones(img, BONES, |at| armor(t, at));
    }
}

#[cfg(test)]
mod tests {
    use super::super::super::new_mobs::adult::{ARMOR_BOXES, SADDLE_BOXES, armor_texture, pose};
    use super::super::tests::{assert_nets, opaque};
    use super::*;
    use crate::entity::model::skins::Face;
    use glam::DVec3;

    /// The saddle is `NautilusSaddleModel`'s grown shell and the armor
    /// `NautilusArmorModel`'s three boxes, with their nets; each draws
    /// its own texture, the armor its material's.
    #[test]
    fn nautilus_gear_is_java_s_textured_layers() {
        static GEAR: &[Bone] = &[
            super::super::super::rig::bone(SADDLE_BOXES, super::super::super::rig::ROOT, [0.0; 3], [0.0; 3]),
            super::super::super::rig::bone(ARMOR_BOXES, super::super::super::rig::ROOT, [0.0; 3], [0.0; 3]),
        ];
        assert_nets(
            GEAR,
            &[
                ([-7.0, -10.0, -7.0], [14.0, 10.0, 16.0], [0, 0]),
                ([-7.0, -10.0, -7.0], [14.0, 10.0, 16.0], [0, 0]),
                ([-7.0, 0.0, -7.0], [14.0, 8.0, 20.0], [0, 26]),
                ([-7.0, 0.0, 6.0], [14.0, 8.0, 0.0], [48, 26]),
            ],
        );
        // Grown by 0.2 and 0.01: the saddle sits outside the armor.
        assert!((SADDLE_BOXES[0].max[0] - 7.2).abs() < 1e-4 && (ARMOR_BOXES[0].max[0] - 7.01).abs() < 1e-4);
        let mut m = Mob::new(MobKind::Nautilus, DVec3::ZERO, 0.0);
        let s = m.mount.as_mut().unwrap();
        s.tame = true;
        s.slots[0] = Some(crate::inventory::Stack::new(crate::item::Item::SADDLE, 1));
        for (i, &material) in crate::equipment::NAUTILUS_MATERIALS.iter().enumerate() {
            let item = crate::equipment::nautilus_armor(material).unwrap();
            m.mount.as_mut().unwrap().slots[1] = Some(crate::inventory::Stack::new(item, 1));
            assert_eq!(armor_texture(&m), skins::NAUTILUS_ARMOR + i as Tex);
            let p = pose(&m, 0.0);
            let armor = find(&p, ARMOR_BOXES).expect("armor drawn");
            assert_eq!(p[armor].skin, skins::Skin::one(skins::NAUTILUS_ARMOR + i as Tex));
            let saddle = find(&p, SADDLE_BOXES).expect("saddle drawn");
            assert_eq!(p[saddle].skin, skins::Skin::one(skins::NAUTILUS_SADDLE));
        }
    }

    /// The cut-outs are where Java's are (measured fractions within a
    /// tenth or so).
    #[test]
    fn nautilus_gear_is_clear_where_java_s_is() {
        let top = opaque(skins::NAUTILUS_SADDLE, &SADDLE_BOXES[0], Face::Down);
        assert!((0.5..0.72).contains(&top), "{top}");
        let side = opaque(skins::NAUTILUS_SADDLE, &SADDLE_BOXES[0], Face::West);
        assert!((0.05..0.2).contains(&side), "{side}");
        assert_eq!(opaque(skins::NAUTILUS_SADDLE, &SADDLE_BOXES[0], Face::Up), 0.0);
        for t in skins::NAUTILUS_ARMOR..skins::NAUTILUS_ARMOR + 5 {
            let [upper, lower, plane] = [ARMOR_BOXES[0], ARMOR_BOXES[1], ARMOR_BOXES[2]];
            assert_eq!(opaque(t, &upper, Face::Down), 1.0);
            let rim = opaque(t, &upper, Face::Up);
            assert!((0.15..0.35).contains(&rim), "{rim}");
            assert_eq!(opaque(t, &lower, Face::Down), 0.0, "the lower shell's top is clear");
            let under = opaque(t, &lower, Face::Up);
            assert!((0.75..0.95).contains(&under), "{under}");
            let side = opaque(t, &lower, Face::East);
            assert!((0.65..0.85).contains(&side), "{side}");
            assert_eq!(opaque(t, &lower, Face::North), 1.0);
            assert_eq!(opaque(t, &lower, Face::South), 0.0);
            assert_eq!((opaque(t, &plane, Face::North), opaque(t, &plane, Face::South)), (1.0, 0.0));
        }
    }
}
