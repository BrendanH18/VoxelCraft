//! Which of the game's textures a pack's `assets/minecraft/textures/...`
//! file replaces. The game draws its own art into texture array layers
//! (16 × 16 block layers, the item icon array) and a mob texture atlas laid
//! out as Java's entity textures, so each Java texture name is matched to
//! the layers or atlas region that draw it:
//!
//! - **blocks**: each block state's six face layers against the faces of
//!   its Java blockstate variants (`resource_packs.json`'s `blocks`, taken
//!   from the jar's models): the first variant whose faces repeat the same
//!   way the layers do (faces sharing a texture share a layer) names each
//!   layer's texture. A face Java tints (`tintindex`) on a block the game
//!   tints by biome is marked with its [`TintKind`], so a pack's grey art
//!   is coloured as the game's tinted art is painted;
//! - **items**: each item whose Java model is a plain `item/generated`
//!   with a `layer0` texture, on the item's icon layer;
//! - **entities**: the textured mobs' atlas textures (`entity/<path>`);
//! - **GUI**: the HUD sprites the game draws from layers (hearts, hunger,
//!   air).
//!
//! A layer is claimed by the first texture to reach it; [`Map::conflicts`]
//! counts the later claims.

use std::collections::HashMap;
use std::sync::LazyLock;

use crate::world::biome_tint::{BlockTint, TintKind, block_tint};
use crate::world::block::{Block, STATE_CAPACITY, tex};

/// Where a texture goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// A layer: a block layer, or an item icon (from [`tex::ITEM_BASE`]).
    /// 16 × 16, or (v1.8 Track 4) [`HIRES`] square for art larger than
    /// that: the renderer then holds every layer at that size.
    Layer(u16),
    /// A mob atlas texture ([`crate::entity::model::skins::Tex`]).
    Entity(u16),
}

/// The game's own layer size.
pub const LAYER: usize = 16;
/// v1.8 Track 4: the size a layer holds high-resolution pack art at.
/// Larger art is averaged down to it.
pub const HIRES: usize = 32;

/// The size a layer holds a `w` × `h` sprite at: [`LAYER`], or [`HIRES`]
/// when the sprite is larger than a layer either way.
pub fn layer_size(w: usize, h: usize) -> usize {
    if w > LAYER || h > LAYER { HIRES } else { LAYER }
}

/// One Java texture's targets.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Targets {
    pub targets: Vec<Target>,
    /// The biome colour Java multiplies this texture by on the faces that
    /// carry it, if the game tints them too.
    pub tint: Option<TintKind>,
}

/// Every texture the game can take from a pack, by Java name
/// (`block/stone`, `item/diamond`, `entity/villager/villager`).
#[derive(Debug, Default)]
pub struct Map {
    pub textures: HashMap<String, Targets>,
    /// Later claims of a layer another texture claimed first.
    pub conflicts: usize,
    /// Java blocks whose faces matched no variant.
    pub unmatched: Vec<String>,
}

/// The Java HUD sprites the game draws from layers
/// (`textures/gui/sprites/hud/...`).
pub const GUI: &[(&str, u16)] = &[
    ("gui/sprites/hud/heart/full", tex::HEART_FULL),
    ("gui/sprites/hud/heart/half", tex::HEART_HALF),
    ("gui/sprites/hud/heart/container", tex::HEART_EMPTY),
    ("gui/sprites/hud/heart/absorbing_full", tex::HEART_ABSORBING_FULL),
    ("gui/sprites/hud/heart/absorbing_half", tex::HEART_ABSORBING_HALF),
    ("gui/sprites/hud/heart/frozen_full", tex::HEART_FROZEN_FULL),
    ("gui/sprites/hud/heart/frozen_half", tex::HEART_FROZEN_HALF),
    ("gui/sprites/hud/food_full", tex::FOOD_FULL),
    ("gui/sprites/hud/food_half", tex::FOOD_HALF),
    ("gui/sprites/hud/food_empty", tex::FOOD_EMPTY),
    ("gui/sprites/hud/air", tex::BUBBLE),
];

/// Block textures no model face names (fluids are drawn from their own
/// layers): Java's still water and lava.
const EXTRA_BLOCKS: &[(&str, u16, Option<TintKind>)] =
    &[("block/water_still", tex::WATER, Some(TintKind::Water)), ("block/lava_still", tex::LAVA, None)];

impl Map {
    fn claim(&mut self, claimed: &mut HashMap<Target, String>, name: &str, target: Target, tint: Option<TintKind>) {
        match claimed.get(&target) {
            Some(owner) if owner == name => return,
            Some(_) => {
                self.conflicts += 1;
                return;
            }
            None => {}
        }
        claimed.insert(target, name.to_string());
        let t = self.textures.entry(name.to_string()).or_default();
        t.targets.push(target);
        if tint.is_some() {
            t.tint = tint;
        }
    }

    fn build() -> Map {
        let fixture = super::fixture();
        let names: Vec<&str> = fixture["textures"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
        let mut map = Map::default();
        let mut claimed: HashMap<Target, String> = HashMap::new();

        // Each game state's Java id.
        let registry = crate::java_registry::registry_names();
        let blocks = registry["blocks"].as_object();
        let ids = crate::java_registry::state_java_ids(
            blocks.into_iter().flatten().map(|(id, n)| (id.as_str(), n.as_str().unwrap_or(""))),
        );
        let java = fixture["blocks"].as_object().unwrap();
        let mut matched: HashMap<&str, bool> = HashMap::new();
        for state in 1..STATE_CAPACITY as u16 {
            let b = Block(state);
            let Some(id) = ids.get(b.name()) else { continue };
            let Some(variants) = java.get(id).and_then(|v| v.as_array()) else { continue };
            let layers = b.info().tex;
            let tinted = match block_tint(b) {
                BlockTint::Kind(k) => Some(k),
                BlockTint::WaterLayer => Some(TintKind::Water),
                BlockTint::None => None,
            };
            let found = variants.iter().find_map(|v| {
                let row: Vec<i64> = v.as_array()?.iter().filter_map(|n| n.as_i64()).collect();
                (row.len() == 7 && same_pattern(&row[..6], &layers)).then_some(row)
            });
            let entry = matched.entry(id.as_str()).or_insert(false);
            let Some(row) = found else { continue };
            *entry = true;
            for (face, &t) in row[..6].iter().enumerate() {
                if t < 0 {
                    continue;
                }
                let tint = if row[6] & (1 << face) != 0 { tinted } else { None };
                map.claim(&mut claimed, names[t as usize], Target::Layer(layers[face]), tint);
            }
        }
        map.unmatched = matched.into_iter().filter(|(_, m)| !m).map(|(id, _)| id.to_string()).collect();
        map.unmatched.sort();
        for &(name, layer, tint) in EXTRA_BLOCKS {
            map.claim(&mut claimed, name, Target::Layer(layer), tint);
        }

        // Items drawn from their own icon layer.
        let english = &registry["items"];
        for (id, texture) in fixture["items"].as_object().unwrap() {
            let english =
                english[id.as_str()].as_str().or_else(|| registry["blocks"][id.as_str()].as_str()).unwrap_or("");
            let Some(item) = crate::java_registry::item(id, english) else { continue };
            if let Some(layer) = item.icon_layer() {
                map.claim(&mut claimed, texture.as_str().unwrap(), Target::Layer(layer), None);
            }
        }

        // The mob atlas.
        for t in 0..crate::entity::model::skins::COUNT as u16 {
            map.claim(
                &mut claimed,
                &format!("entity/{}", crate::entity::model::skins::java_path(t)),
                Target::Entity(t),
                None,
            );
        }
        for &(name, layer) in GUI {
            map.claim(&mut claimed, name, Target::Layer(layer), None);
        }
        map
    }
}

/// Whether Java's faces `java` (texture indices, -1 for none) repeat as the
/// game's `layers` do: two faces Java draws share a texture exactly when
/// they share a layer.
fn same_pattern(java: &[i64], layers: &[u16; 6]) -> bool {
    let mut any = false;
    for i in 0..6 {
        if java[i] < 0 {
            continue;
        }
        any = true;
        for j in 0..6 {
            if java[j] >= 0 && (java[i] == java[j]) != (layers[i] == layers[j]) {
                return false;
            }
        }
    }
    any
}

/// The map, built once.
pub fn map() -> &'static Map {
    static MAP: LazyLock<Map> = LazyLock::new(Map::build);
    &MAP
}

/// An RGBA8 image.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 4]>,
}

impl Image {
    pub fn at(&self, x: usize, y: usize) -> [u8; 4] {
        self.px[y * self.w + x]
    }

    /// v1.8 Track 4: the image at the size a layer holds it
    /// ([`layer_size`]): 16 × 16, or 32 × 32 for larger art.
    pub fn layer_sized(&self) -> Image {
        let size = layer_size(self.w, self.h);
        self.resized(size, size)
    }

    /// v1.7 Track 3: what a texture with this `.mcmeta` shows first, as
    /// [`load`] makes it: the sequence's first frame when it plays, else
    /// the top-left frame; the whole image without an animation or when
    /// the metadata doesn't fit it.
    pub fn first_frame(self, mcmeta: Option<&[u8]>) -> Image {
        use super::animation::{Layout, parse};
        let Some(meta) = mcmeta.and_then(|m| parse(m).ok().flatten()) else { return self };
        let Ok(l) = Layout::new(&meta, self.w as u32, self.h as u32) else { return self };
        let index = l.frames.first().map_or(0, |&(i, _)| i);
        let (x, y) = l.origin(index);
        self.crop(x as usize, y as usize, l.w as usize, l.h as usize)
    }

    /// The `w` × `h` region at `(x, y)`.
    pub fn crop(&self, x: usize, y: usize, w: usize, h: usize) -> Image {
        let px = (0..h).flat_map(|dy| (0..w).map(move |dx| (dx, dy))).map(|(dx, dy)| self.at(x + dx, y + dy)).collect();
        Image { w, h, px }
    }

    /// The image at `w` × `h`: averaged over whole blocks of texels when it
    /// shrinks by a whole factor (alpha-weighted, as the game's mipmaps
    /// are), nearest texel otherwise.
    pub fn resized(&self, w: usize, h: usize) -> Image {
        if (self.w, self.h) == (w, h) {
            return self.clone();
        }
        let (kx, ky) = (self.w / w.max(1), self.h / h.max(1));
        let whole = kx >= 1 && ky >= 1 && self.w == kx * w && self.h == ky * h;
        let px = (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .map(|(x, y)| {
                if !whole {
                    return self.at(x * self.w / w, y * self.h / h);
                }
                let (mut a, mut c) = (0u32, [0u32; 3]);
                for dy in 0..ky {
                    for dx in 0..kx {
                        let p = self.at(x * kx + dx, y * ky + dy);
                        a += u32::from(p[3]);
                        for i in 0..3 {
                            c[i] += u32::from(p[i]) * u32::from(p[3]);
                        }
                    }
                }
                let n = (kx * ky) as u32;
                let ch = |i: usize| c[i].checked_div(a).unwrap_or(0) as u8;
                [ch(0), ch(1), ch(2), (a / n) as u8]
            })
            .collect();
        Image { w, h, px }
    }

    /// Java's tinted texels as the game paints its own tinted art: each
    /// colour channel times the tint's reference colour (the plains'
    /// grass, foliage or dry foliage, or the default water).
    pub fn tinted(mut self, kind: TintKind) -> Image {
        let r = kind.reference();
        let c = [(r >> 16) & 0xFF, (r >> 8) & 0xFF, r & 0xFF];
        for p in &mut self.px {
            for i in 0..3 {
                p[i] = (u32::from(p[i]) * c[i] / 255) as u8;
            }
        }
        self
    }
}

/// Decodes a PNG to RGBA8 (palette, grey and 16-bit images expanded).
#[cfg(feature = "client")]
pub fn decode_png(bytes: &[u8]) -> Result<Image, String> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|e| e.to_string())?;
    let (w, h) = (reader.info().width as usize, reader.info().height as usize);
    if w == 0 || h == 0 || w > 8192 || h > 8192 {
        return Err(format!("unsupported size {w} x {h}"));
    }
    let mut buf = vec![0; reader.output_buffer_size().ok_or("too large")?];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let bytes = &buf[..info.buffer_size()];
    let px = match info.color_type {
        png::ColorType::Rgba => bytes.as_chunks::<4>().0.to_vec(),
        png::ColorType::Rgb => bytes.as_chunks::<3>().0.iter().map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => bytes.as_chunks::<2>().0.iter().map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => bytes.iter().map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return Err("unexpanded palette".into()),
    };
    if px.len() != w * h {
        return Err("short image data".into());
    }
    Ok(Image { w, h, px })
}

/// Encodes RGBA8 as a PNG: the tests' packs.
#[cfg(feature = "client")]
pub fn encode_png(img: &Image) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut e = png::Encoder::new(&mut out, img.w as u32, img.h as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header().expect("png header");
        w.write_image_data(&img.px.concat()).expect("png data");
    }
    out
}

/// A resolved override: what goes where.
#[derive(Clone, Debug, PartialEq)]
pub struct Override {
    pub target: Target,
    /// The pack that supplied it.
    pub pack: String,
    /// What the target shows first (an animation's first frame).
    pub image: Image,
    /// v1.7 Track 4: the frames, at the target's size, of a texture that
    /// plays.
    pub animation: Option<Animation>,
}

/// v1.7 Track 4: an animated texture's distinct frames at its target's
/// size (in [`super::animation::Layout::unique`] order) and its ticker.
#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    pub frames: Vec<Image>,
    pub ticker: super::animation::Ticker,
}

/// Every texture the selected packs replace, at each target's size (a
/// layer's, the atlas texture's own size). The built-in pack placed
/// above a pack keeps the game's art for what that pack would replace.
/// v1.7 Track 4: a block, item or GUI texture plays its `.mcmeta`
/// animation ([`super::animation`]). v1.8 Track 4: one whose frames are
/// larger than 16 × 16 is kept at [`HIRES`] square ([`layer_size`]), and
/// the renderer then holds every block layer and item icon at that size,
/// so the world, held and dropped items and the UI all show it.
/// Entity textures aren't sprites in Java, so they take the whole image.
#[cfg(feature = "client")]
pub fn load(stack: &super::stack::Stack) -> Vec<Override> {
    use super::animation::{self, Layout, Ticker};
    let mut out = Vec::new();
    if !stack.has_packs() {
        return out;
    }
    let mut names: Vec<(&String, &Targets)> = map().textures.iter().collect();
    names.sort_by(|a, b| a.0.cmp(b.0));
    for (name, targets) in names {
        let path = format!("textures/{name}.png");
        let Some(super::stack::Found::Pack { id, bytes }) = stack.get("minecraft", &path) else { continue };
        let image = match decode_png(&bytes) {
            Ok(i) => i,
            Err(e) => {
                log::warn!("Pack {id}: can't read {path}: {e}");
                continue;
            }
        };
        let meta = match stack.get_bytes("minecraft", &format!("{path}.mcmeta")).map(|m| animation::parse(&m)) {
            None => None,
            Some(Ok(m)) => m,
            Some(Err(e)) => {
                log::warn!("Pack {id}: unable to parse metadata from {path}: {e}");
                continue;
            }
        };
        let layout = match meta.as_ref().map(|m| Layout::new(m, image.w as u32, image.h as u32)) {
            None => None,
            Some(Ok(l)) => Some(l),
            Some(Err(e)) => {
                log::warn!("Pack {id}: image {path} {e}");
                continue;
            }
        };
        let tint = |i: Image| match targets.tint {
            Some(kind) => i.tinted(kind),
            None => i,
        };
        let frame = |index: u32| {
            let l = layout.as_ref().expect("a layout");
            let (x, y) = l.origin(index);
            tint(image.crop(x as usize, y as usize, l.w as usize, l.h as usize))
        };
        // The sprite: the top-left frame, or the whole image.
        let still = match &layout {
            Some(_) => frame(0),
            None => tint(image.clone()),
        };
        let frames: Option<(Vec<Image>, Ticker)> = layout
            .as_ref()
            .filter(|l| l.animated())
            .map(|l| (l.unique().into_iter().map(frame).collect(), Ticker::new(l)));
        let at = |w: usize, h: usize, target: Target| {
            let animation = frames.as_ref().map(|(f, ticker)| Animation {
                frames: f.iter().map(|i| i.resized(w, h)).collect(),
                ticker: ticker.clone(),
            });
            // What shows first: the sequence's first frame.
            let image = match &animation {
                Some(a) => a.frames[a.ticker.sequence[0].0].clone(),
                None => still.resized(w, h),
            };
            Override { target, pack: id.clone(), image, animation }
        };
        for &target in &targets.targets {
            match target {
                Target::Layer(_) => {
                    let size = layer_size(still.w, still.h);
                    out.push(at(size, size, target));
                }
                Target::Entity(t) => {
                    let [w, h] = crate::entity::model::skins::size(t);
                    out.push(Override {
                        target,
                        pack: id.clone(),
                        image: tint(image.clone()).resized(w, h),
                        animation: None,
                    });
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_textures_reach_the_game_layers() {
        let m = map();
        let layers = |name: &str| m.textures.get(name).map(|t| t.targets.clone()).unwrap_or_default();
        assert!(layers("block/stone").contains(&Target::Layer(tex::STONE)), "{:?}", layers("block/stone"));
        assert!(layers("block/dirt").contains(&Target::Layer(tex::DIRT)));
        assert!(layers("block/oak_planks").contains(&Target::Layer(tex::PLANKS)));
        assert!(layers("block/grass_block_top").contains(&Target::Layer(tex::GRASS_TOP)));
        assert_eq!(m.textures["block/grass_block_top"].tint, Some(TintKind::Grass));
        assert!(layers("block/oak_log_top").contains(&Target::Layer(tex::LOG_TOP)));
        assert!(layers("block/oak_log").contains(&Target::Layer(tex::LOG_SIDE)));
        assert!(layers("gui/sprites/hud/heart/full").contains(&Target::Layer(tex::HEART_FULL)));
        assert!(layers("entity/villager/villager").contains(&Target::Entity(0)));
        let diamond = crate::item::Item::from_name("diamond").and_then(|i| i.icon_layer()).unwrap();
        assert!(layers("item/diamond").contains(&Target::Layer(diamond)));
        let blocks = m.textures.keys().filter(|k| k.starts_with("block/")).count();
        let items = m.textures.keys().filter(|k| k.starts_with("item/")).count();
        println!(
            "resource pack coverage: {} textures ({blocks} block, {items} item), {} conflicts, {} unmatched Java blocks",
            m.textures.len(),
            m.conflicts,
            m.unmatched.len()
        );
        assert!(blocks > 600 && items > 400, "{blocks} block and {items} item textures");
    }

    #[test]
    fn images_scale_to_the_target() {
        let img = Image {
            w: 2,
            h: 4,
            px: vec![[255, 0, 0, 255], [0, 0, 255, 255], [0; 4], [0; 4], [1; 4], [1; 4], [1; 4], [1; 4]],
        };
        // A strip's frames.
        assert_eq!(img.crop(0, 0, 2, 2).px, img.px[..4]);
        assert_eq!(img.crop(0, 2, 2, 2).px, img.px[4..]);
        let big = Image { w: 32, h: 32, px: vec![[200, 100, 50, 255]; 1024] };
        let small = big.resized(16, 16);
        assert_eq!((small.w, small.h, small.px[0]), (16, 16, [200, 100, 50, 255]));
        let tiny = Image { w: 8, h: 8, px: (0..64).map(|i| [i as u8, 0, 0, 255]).collect() }.resized(16, 16);
        assert_eq!((tiny.at(0, 0), tiny.at(15, 15)), ([0, 0, 0, 255], [63, 0, 0, 255]));
        // v1.8 Track 4: a layer keeps art up to 16 x 16 at 16, larger at 32.
        assert_eq!((layer_size(16, 16), layer_size(8, 8), layer_size(17, 16), layer_size(64, 128)), (16, 16, 32, 32));
        let huge = Image { w: 64, h: 64, px: vec![[9, 8, 7, 255]; 64 * 64] }.layer_sized();
        assert_eq!((huge.w, huge.h, huge.px[1023]), (32, 32, [9, 8, 7, 255]));
        assert_eq!(small.layer_sized().w, 16);
        // 16 to 32 doubles every texel.
        let doubled = tiny.resized(32, 32);
        assert_eq!(
            (doubled.at(0, 0), doubled.at(1, 1), doubled.at(2, 0)),
            (tiny.at(0, 0), tiny.at(0, 0), tiny.at(1, 0))
        );
        let grey = Image { w: 1, h: 1, px: vec![[255, 255, 255, 255]] }.tinted(TintKind::Grass);
        let r = TintKind::Grass.reference();
        assert_eq!(grey.px[0], [(r >> 16) as u8, (r >> 8) as u8, r as u8, 255]);
    }
}
