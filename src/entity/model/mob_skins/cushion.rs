//! v1.14 Track 13: the cushion on Java 26.4's `CushionModel` (64 × 64), one
//! texture a dye: a padded square with piped edges, stitched down in the
//! middle.

use super::super::rig::{Bone, ROOT, bone, jtexg};
use super::*;

static PAD: &[Cuboid] = &[jtexg([-31.0, -4.0, -1.0], [16.0, 4.0, 16.0], -0.005, [0, 0])];

/// `CushionRenderer.submit` turns the model over a quarter of a block up,
/// which leaves its top at 4 pixels.
pub(in crate::entity::model) static CUSHION_BONES: &[Bone] = &[bone(PAD, ROOT, [23.0, 24.0, -7.0], [0.0; 3])];

/// The cloth: its dye, softened like wool.
fn texel(at: &At, cloth: Rgb) -> Option<Rgba> {
    let [x, y, z] = at.cell;
    let dark = cloth.map(|c| (f32::from(c) * 0.7) as u8);
    let light = mix(cloth, [255; 3], 0.14);
    let piping = |lit: bool| if lit { mix(cloth, dark, 0.2) } else { mix(cloth, dark, 0.75) };
    let c = if at.on == TOP || at.on == BOTTOM {
        let (dx, dz) = (x.min(15 - x), z.min(15 - z));
        let edge = dx.min(dz);
        if edge == 0 {
            // The piping round the edge, twisted.
            piping((x + z) % 2 == 0)
        } else if edge == 1 {
            mix(cloth, dark, 0.35)
        } else if dx == 7 && dz == 7 {
            dark
        } else if dx == dz || dx == 7 && dz == 6 || dz == 7 && dx == 6 {
            // Folds run from the button to the corners.
            mix(cloth, dark, 0.45)
        } else if edge >= 3 && (dx - dz).abs() > 1 {
            light
        } else {
            cloth
        }
    } else {
        let along = if at.on < 2 { z } else { x };
        match y {
            0 | 3 => piping(along % 2 == 0),
            1 => cloth,
            _ => mix(cloth, dark, 0.3),
        }
    };
    Some(speckle(c, at, 0.05))
}

/// Paints one of the cushions' textures.
pub(super) fn paint(t: Tex, img: &mut Image) {
    let dye = crate::color::DyeColor::ALL[usize::from(t - skins::CUSHION)].rgb();
    // (Black keeps enough light for its seams to show.)
    let cloth = mix(dye, [128, 124, 120], 0.12);
    paint_bones(img, CUSHION_BONES, |at| texel(at, cloth));
}
