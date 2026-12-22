//! v1.13 Track 8: the pictures of the mods' blocks, items and mobs.
//!
//! Each texture a definition names has a layer of its own
//! ([`content::textures`]). [`load`] finds its picture as any pack's is
//! found, `assets/<namespace>/textures/<path>.png` in the top-most pack that
//! has it, so a mod may use another mod's pictures and a resource pack may
//! replace them. An id of the game's (`minecraft:block/stone`) shows the
//! game's own art, or the pack's in its place. A spawn egg without a picture
//! is drawn in its colours. Anything else keeps the missing texture the layer
//! starts with, and the log names the file.
//!
//! Custom mobs' pictures go into the mob atlas, which is made once with the
//! renderer: [`load_mobs`] comes before it.

use std::collections::HashMap;
use std::sync::Arc;

use super::models::Layers;
use super::repository::Repository;
use super::stack::{Found, Stack};
use super::textures::{Image, Override, Sprite, Target, decode_png, map};
use crate::mods::{Mod, content, mobs};

/// Draws the game's own art, which the renderer has.
pub struct Own<'a> {
    /// The 16 x 16 art of one of the game's layers.
    pub layer: &'a dyn Fn(u16) -> Image,
    /// A spawn egg in these colours, its shell's and its spots'.
    pub egg: &'a dyn Fn([[u8; 3]; 2]) -> Image,
}

/// A texture id's namespace and its file under `assets/<namespace>/`.
fn file(id: &str) -> (&str, String) {
    let (ns, path) = super::sounds::split(id);
    (ns, format!("textures/{path}.png"))
}

/// The picture on top for texture `id`, as it is put on a layer. `Ok(None)`
/// when no pack has it.
fn sprite(stack: &Stack, id: &str) -> Result<Option<(String, Sprite)>, String> {
    let (ns, path) = file(id);
    let Some(Found::Pack { id: pack, bytes }) = stack.get(ns, &path) else { return Ok(None) };
    let named = |e| format!("assets/{ns}/{path}: {e}");
    let image = decode_png(&bytes).map_err(named)?;
    let metadata = stack.get_bytes(ns, &format!("{path}.mcmeta"));
    // The grey art of a pack's grass or leaves is coloured as the game's is.
    let games = id.strip_prefix("minecraft:").and_then(|name| map().textures.get(name));
    let tint = games.and_then(|t| t.tint);
    Ok(Some((pack, Sprite::new(&image, metadata.as_deref(), tint).map_err(named)?)))
}

/// What to put on the layers of the mods' blocks and items. Nothing without
/// them.
pub fn load(stack: &Stack, own: &Own) -> Vec<Override> {
    let mut out = Vec::new();
    if mobs::any() {
        load_mob_overrides(stack, &mut out);
    }
    let mut textures = content::textures().peekable();
    if textures.peek().is_none() {
        return out;
    }
    let eggs: HashMap<String, [[u8; 3]; 2]> =
        mobs::eggs::wanted().into_iter().map(|egg| (egg.id.replacen(':', ":item/", 1), egg.colors)).collect();
    // A world opened without the mods' assets misses them all.
    let told = stack.has_mods();
    for (layer, id) in textures {
        let still = |image| Override::still(Target::Layer(layer), String::new(), image);
        match sprite(stack, id) {
            Ok(Some((pack, sprite))) => out.push(sprite.at(layer, pack, None)),
            Err(e) => log::warn!("mods: {e}, so {id} shows the missing texture"),
            Ok(None) => {
                let games = id.strip_prefix("minecraft:");
                if let Some(from) = games.and_then(|name| Layers::game_layer(name, name.starts_with("block/"))) {
                    out.push(still((own.layer)(from)));
                } else if let Some(&colors) = eggs.get(id) {
                    out.push(still((own.egg)(colors)));
                } else if told {
                    let (ns, path) = file(id);
                    log::warn!("mods: there is no assets/{ns}/{path}, so {id} shows the missing texture");
                }
            }
        }
    }
    out
}

/// The target of a custom mob's picture, or its baby's: past the mob atlas's
/// own textures.
fn mob_target(index: usize, baby: bool) -> Option<Target> {
    let n = crate::entity::model::skins::COUNT + index * 2 + usize::from(baby);
    u16::try_from(n).ok().map(Target::Entity)
}

/// Where the picture [`mob_target`] numbered `t` lies in the mob atlas.
pub fn mob_sheet(t: u16) -> Option<([usize; 2], &'static mobs::textures::Sheet)> {
    let n = usize::from(t).checked_sub(crate::entity::model::skins::COUNT)?;
    mobs::textures::sheet(n / 2, n % 2 == 1)
}

/// The picture of a custom mob or its baby's, as its id and file.
fn mob_file(mob: &mobs::Definition, baby: bool) -> Option<(String, String)> {
    let id = format!("{}{}", mob.texture.as_ref()?, if baby { "_baby" } else { "" });
    let (ns, path) = file(&id);
    Some((ns.to_owned(), path))
}

/// `image` at the size of the base's texture when it has its shape, as a
/// resource pack's mob textures are fitted; else as it is, to be refused.
fn fitted(image: Image, mob: &mobs::Definition, baby: bool) -> Image {
    match mobs::textures::size(mob.base, baby) {
        Some([w, h]) if image.w * h == image.h * w => image.resized(w, h),
        _ => image,
    }
}

/// The resource packs' pictures in place of custom mobs' own.
fn load_mob_overrides(stack: &Stack, out: &mut Vec<Override>) {
    for (index, mob) in mobs::all().into_iter().enumerate() {
        for baby in [false, true] {
            let Some((ns, path)) = mob_file(mob, baby).filter(|(ns, path)| !stack.is_mods(ns, path)) else { continue };
            let Some(target) = mob_target(index, baby).filter(|_| mobs::textures::sheet(index, baby).is_some()) else {
                continue;
            };
            let Some(Found::Pack { id: pack, bytes }) = stack.get(&ns, &path) else { continue };
            match decode_png(&bytes).map(|i| fitted(i, mob, baby)) {
                Ok(i) if mobs::textures::size(mob.base, baby) == Some([i.w, i.h]) => {
                    out.push(Override::still(target, pack, i));
                }
                Ok(i) => log::warn!("Pack {pack}: assets/{ns}/{path} is {} by {}, not its mob's shape", i.w, i.h),
                Err(e) => log::warn!("Pack {pack}: can't read assets/{ns}/{path}: {e}"),
            }
        }
    }
}

/// Gives every custom mob its picture and its baby's, before the renderer
/// makes the mob atlas. Without one a mob looks like its base. Only at
/// launch: the atlas takes each picture once. The player's packs are put
/// over them later, when they are applied.
pub fn load_mobs(mods: &[Arc<Mod>]) {
    if !mobs::any() {
        return;
    }
    let mut repo = Repository::new(None);
    repo.mods = mods.to_vec();
    let stack = Stack::open(&repo);
    for mob in mobs::all() {
        for baby in [false, true] {
            let Some((ns, path)) = mob_file(mob, baby) else { continue };
            let bytes = match stack.get(&ns, &path) {
                Some(Found::Pack { bytes, .. }) => bytes,
                // A baby without its own picture is drawn as the base's is.
                _ if baby => continue,
                _ => {
                    log::warn!("mods: there is no assets/{ns}/{path}, so {} looks like its base", mob.id);
                    continue;
                }
            };
            let done = decode_png(&bytes)
                .map(|i| fitted(i, mob, baby))
                .and_then(|i| mobs::textures::supply(mob, baby, [i.w, i.h], i.px.concat()));
            if let Err(e) = done {
                log::warn!("mods: assets/{ns}/{path}: {e}, so {} looks like its base", mob.id);
            }
        }
    }
}
