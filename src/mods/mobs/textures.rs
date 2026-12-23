//! Custom mobs' textures. The mob atlas is packed when the game is compiled
//! (`entity::model::skins`) and nearly full, so a custom mob's texture goes
//! in rows added below it when the renderer makes the texture. With no
//! custom texture the atlas is the size it always was.
//!
//! - [`supply`] takes a texture's pixels, once, before the renderer starts.
//! - [`layout`] places them under the atlas, as far as the GPU's largest
//!   texture reaches. One that doesn't fit has no place and its mob is drawn
//!   with the base's texture.
//! - `skins::Skin` asks [`origin`] while a custom mob is drawn.
//!
//! The texture takes the place of the base's coat: the one its body draws
//! with, in every climate, colour, mood or breed. What lies over the coat (a
//! collar, a saddle, armour, a villager's clothes, wool, glowing eyes) stays
//! as it is, but a horse's markings, which are part of its coat, go. Every
//! mob has a texture to replace (v1.14 Track 19 textured the last boxes),
//! and what is see-through of an allay's or a vex's is of its custom
//! texture too. A kind with no baby takes none for one.

use std::sync::atomic::{AtomicU32, Ordering};

use super::Definition;
use crate::entity::MobKind;
use crate::entity::model::skins::{self, ATLAS_H, ATLAS_W, NO_ORIGIN, Tex};

/// The most rows custom textures add to the atlas: 8 MiB for each 1024.
pub const MAX_ROWS: usize = 3072;

/// A custom mob's texture, or its baby's.
#[derive(Debug)]
pub struct Sheet {
    size: [usize; 2],
    rgba: Box<[u8]>,
    /// Its place in the atlas as the shader reads it (`x | y << 16`), or
    /// `NO_ORIGIN` before [`layout`] and when there was no room.
    origin: AtomicU32,
}

impl Sheet {
    pub fn size(&self) -> [usize; 2] {
        self.size
    }

    /// RGBA rows.
    pub fn pixels(&self) -> &[u8] {
        &self.rgba
    }
}

/// The size a texture for a custom mob of this base must have, or its
/// baby's; `None` for the baby of a kind that has none.
pub fn size(base: MobKind, baby: bool) -> Option<[usize; 2]> {
    skins::coat(base, baby).map(skins::size)
}

/// Gives a custom mob the pixels of its texture (`baby`: of the texture its
/// baby is drawn with, `<texture>_baby`), as RGBA rows from the top. Refuses
/// a wrong size, a baby of a kind that has none and a second texture.
pub fn supply(
    mob: &'static Definition,
    baby: bool,
    [w, h]: [usize; 2],
    rgba: impl Into<Box<[u8]>>,
) -> Result<(), String> {
    let of = if baby { "a baby " } else { "a " };
    let kind = mob.base.name().replace('_', " ");
    let Some(want) = size(mob.base, baby) else {
        return Err(format!("the game has no baby {kind}"));
    };
    if [w, h] != want {
        return Err(format!("the texture of {of}{kind} must be {} by {} pixels, not {w} by {h}", want[0], want[1]));
    }
    let rgba = rgba.into();
    if rgba.len() != w * h * 4 {
        return Err("the texture's pixels don't fill its size".into());
    }
    let sheet = Sheet { size: want, rgba, origin: AtomicU32::new(NO_ORIGIN) };
    mob.links.sheets[usize::from(baby)].set(sheet).map_err(|_| "this mob already has a texture".to_string())
}

/// Every supplied texture, adults' before babies'.
fn sheets() -> Vec<&'static Sheet> {
    let all = super::all();
    [0, 1]
        .into_iter()
        .flat_map(|i| all.iter().filter_map(move |d| d.links.sheets[i].get()).collect::<Vec<_>>())
        .collect()
}

/// Where the custom textures go: the atlas's height with them, and each
/// one's top left texel.
pub struct Layout {
    pub height: usize,
    pub placed: Vec<([usize; 2], &'static Sheet)>,
    /// How many found no room.
    pub left_out: usize,
}

/// Places every supplied texture in rows under the atlas, for a GPU whose
/// textures reach `max_side` texels, and notes the places for drawing.
/// Tallest first on shelves, as the atlas itself is packed.
pub fn layout(max_side: usize) -> Layout {
    // An origin's y has 16 bits.
    let limit = max_side.min(ATLAS_H + MAX_ROWS).min(1 << 16);
    let mut list = sheets();
    list.sort_by_key(|s| std::cmp::Reverse(s.size[1]));
    let mut out = Layout { height: ATLAS_H, placed: Vec::new(), left_out: 0 };
    let (mut x, mut y, mut shelf) = (0, ATLAS_H, 0);
    for sheet in list {
        let [w, h] = sheet.size;
        if x + w > ATLAS_W {
            (x, y, shelf) = (0, y + shelf, 0);
        }
        if y + h > limit {
            sheet.origin.store(NO_ORIGIN, Ordering::Relaxed);
            out.left_out += 1;
            continue;
        }
        sheet.origin.store(x as u32 | (y as u32) << 16, Ordering::Relaxed);
        out.placed.push(([x, y], sheet));
        x += w;
        shelf = shelf.max(h);
        out.height = out.height.max(y + h);
    }
    out
}

/// The picture the `index`th custom mob or its baby was given, and its place
/// in the atlas, where a resource pack's picture may go in its stead.
pub fn sheet(index: usize, baby: bool) -> Option<([usize; 2], &'static Sheet)> {
    let sheet = super::all().get(index)?.links.sheets[usize::from(baby)].get()?;
    let origin = sheet.origin.load(Ordering::Relaxed);
    (origin != NO_ORIGIN).then_some(([(origin & 0xffff) as usize, (origin >> 16) as usize], sheet))
}

/// The atlas origin a custom mob draws the base's texture `t` from: its own
/// texture for the coat, nothing for markings over it, and `None` where the
/// base's stays.
pub fn origin(mob: &Definition, t: Tex) -> Option<u32> {
    let baby = match skins::layer(t) {
        skins::Layer::Coat { baby } => baby,
        skins::Layer::Marking { baby } => return placed(mob, baby).map(|_| NO_ORIGIN),
        skins::Layer::Over => return None,
    };
    placed(mob, baby)
}

fn placed(mob: &Definition, baby: bool) -> Option<u32> {
    let sheet = mob.links.sheets[usize::from(baby)].get()?;
    Some(sheet.origin.load(Ordering::Relaxed)).filter(|&o| o != NO_ORIGIN)
}

/// The custom texel at `(x, y)` of the atlas, below its compiled part, for
/// the CPU's own drawing.
pub fn texel(x: i32, y: i32) -> [u8; 4] {
    let (Ok(x), Ok(y)) = (usize::try_from(x), usize::try_from(y)) else { return [0; 4] };
    for s in sheets() {
        let o = s.origin.load(Ordering::Relaxed);
        if o == NO_ORIGIN {
            continue;
        }
        let (ox, oy) = ((o & 0xffff) as usize, (o >> 16) as usize);
        if (ox..ox + s.size[0]).contains(&x) && (oy..oy + s.size[1]).contains(&y) {
            let i = ((y - oy) * s.size[0] + x - ox) * 4;
            return s.rgba[i..i + 4].try_into().expect("four bytes");
        }
    }
    [0; 4]
}
