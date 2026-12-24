//! v1.14 Track 19: the textures of what rolls, hangs and stands: minecarts,
//! end crystals and their beam, armor stands, lead knots, the charged
//! creeper's armour, the open book, a guardian's beam, item frames' backs
//! and the paintings, one run after the last of the rounds before
//! ([`FIRST`]). The art is in `mob_skins`' `carts`, `crystal`, `stand`,
//! `paintings`, `guardian` and `hostile`, the book's in `lectern_book`.

use glam::Vec3;

use super::super::{EntityMesh, EntityVertex};
use super::{ORIGINS, SKIN_MATERIAL, Tex};
use crate::entity::decor::PAINTINGS;

// v1.14 Track 19: textures
/// The first texture of this run, spelled out: a longer chain of numbers
/// each one more than the last is past what the compiler follows.
pub const FIRST: Tex = 545;
const _: () = assert!(FIRST == super::flying::LAST + 1);
pub const MINECART: Tex = FIRST;
/// Drawn at twice its `LayerDefinition`'s 64 × 32, as Java's file is.
pub const END_CRYSTAL: Tex = FIRST + 1;
pub const END_CRYSTAL_BEAM: Tex = FIRST + 2;
pub const ARMOR_STAND: Tex = FIRST + 3;
pub const LEAD_KNOT: Tex = FIRST + 4;
/// `CreeperPowerLayer`'s, which slides over the whole sheet.
pub const CREEPER_ARMOR: Tex = FIRST + 5;
/// The book open on a lectern and over an enchanting table.
pub const ENCHANTING_TABLE_BOOK: Tex = FIRST + 6;
pub const GUARDIAN_BEAM: Tex = FIRST + 7;
/// The board an item frame's picture hangs on, and a glow frame's.
pub const ITEM_FRAME: Tex = FIRST + 8;
pub const GLOW_ITEM_FRAME: Tex = FIRST + 9;
/// Every painting's back and edges.
pub const PAINTING_BACK: Tex = FIRST + 10;
/// One for each of [`PAINTINGS`], 16 texels to the block.
pub const PAINTING: Tex = FIRST + 11;
/// The last texture of this run.
pub const LAST: Tex = PAINTING + PAINTINGS.len() as Tex - 1;
// end of Track 19

/// Whether `t` is one of this run's.
pub const fn has(t: Tex) -> bool {
    t >= FIRST && t <= LAST
}

/// Each texture's size: Java's file's.
pub const fn size_of(t: Tex) -> [usize; 2] {
    match t {
        MINECART | CREEPER_ARMOR | ENCHANTING_TABLE_BOOK => [64, 32],
        END_CRYSTAL => [128, 64],
        END_CRYSTAL_BEAM => [16, 256],
        ARMOR_STAND => [64, 64],
        LEAD_KNOT | GUARDIAN_BEAM => [32, 32],
        ITEM_FRAME | GLOW_ITEM_FRAME | PAINTING_BACK => [16, 16],
        _ => {
            let (_, w, h, _) = PAINTINGS[(t - PAINTING) as usize];
            [w as usize * 16, h as usize * 16]
        }
    }
}

/// Java's path of each: under `textures/entity/`, or for one that
/// [`outside_entity`] its whole path under `textures/`.
pub fn path_of(t: Tex) -> String {
    match t {
        MINECART => "minecart/minecart".into(),
        END_CRYSTAL => "end_crystal/end_crystal".into(),
        END_CRYSTAL_BEAM => "end_crystal/end_crystal_beam".into(),
        ARMOR_STAND => "armorstand/armorstand".into(),
        LEAD_KNOT => "lead_knot/lead_knot".into(),
        CREEPER_ARMOR => "creeper/creeper_armor".into(),
        ENCHANTING_TABLE_BOOK => "enchantment/enchanting_table_book".into(),
        GUARDIAN_BEAM => "guardian/guardian_beam".into(),
        ITEM_FRAME => "block/item_frame".into(),
        GLOW_ITEM_FRAME => "block/glow_item_frame".into(),
        PAINTING_BACK => "painting/back".into(),
        t => format!("painting/{}", PAINTINGS[usize::from(t - PAINTING)].0),
    }
}

/// Whether Java keeps `t` outside `textures/entity/`: the frames' backs
/// among the blocks, the paintings in a folder of their own.
pub const fn outside_entity(t: Tex) -> bool {
    t >= ITEM_FRAME && t <= LAST
}

/// One flat face with a picture on it, away from any box's net: a painting,
/// the end crystal's beam.
pub(in crate::entity) struct Face {
    pub tex: Tex,
    /// Counter-clockwise seen from its front, each with its texel.
    pub corners: [(Vec3, [f32; 2]); 4],
    /// Each corner's tint.
    pub colors: [[u8; 3]; 4],
    /// Which way it is lit from.
    pub normal: Vec3,
}

impl Face {
    /// Appends its triangles if its front shows to the camera (the origin),
    /// or from either side with `both`.
    pub fn push(&self, out: &mut EntityMesh, (light, torch): ([u8; 4], u8), both: bool) {
        let p = self.corners.map(|c| c.0);
        let away = (p[1] - p[0]).cross(p[2] - p[0]).dot(p[0]) >= 0.0;
        if away && !both {
            return;
        }
        let ([x, y], [w, h]) = (ORIGINS[usize::from(self.tex)].map(f32::from), super::size(self.tex));
        // Held off the sheet's far edges, whose texels are another's.
        let inside = |v: f32, size: usize| v.min(size as f32 - 1e-2);
        let shade = super::super::face_shade(self.normal);
        let vertex = |i: usize| {
            let (pos, [u, v]) = self.corners[i];
            let [r, g, b] = self.colors[i];
            EntityVertex {
                pos: pos.to_array(),
                uv: [x + inside(u, w), y + inside(v, h)],
                color: [r, g, b, 0],
                light: [light[0], shade, light[2], light[3]],
                torch: [torch, SKIN_MATERIAL, 0, (x / 16.0) as u8],
            }
        };
        let order = if away { [0, 2, 1, 0, 3, 2] } else { [0, 1, 2, 0, 2, 3] };
        out.extend(order.map(vertex));
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use super::*;

    /// Java 26.4.1's file names and sizes
    /// (`tests/fixtures/java/26.4.1/standing_sheets.txt`).
    #[test]
    fn standing_sheets_match_the_archive_metadata() {
        let mut ours = (FIRST..=LAST)
            .map(|t| {
                let [w, h] = size(t);
                format!("{} {w} {h}", pack_path(t))
            })
            .collect::<Vec<_>>();
        ours.sort();
        let metadata = include_str!("../../../../tests/fixtures/java/26.4.1/standing_sheets.txt");
        assert_eq!(ours, metadata.lines().collect::<Vec<_>>());
    }
}
