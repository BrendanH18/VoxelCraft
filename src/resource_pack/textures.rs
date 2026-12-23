//! Which of the game's textures a pack's `assets/minecraft/textures/...`
//! file replaces. The game draws its own art into texture array layers
//! (16 × 16 block layers, the item icon array) and a mob texture atlas laid
//! out as Java's entity textures, so each Java texture name is matched to
//! the layers or atlas region that draw it:
//!
//! - **blocks**: each block state's six face layers against the faces of
//!   its Java blockstate variants: its own where its faces repeat the same
//!   way the layers do (faces sharing a texture share a layer), else the
//!   first of the block's that do (`resource_packs.json`'s `blocks`, taken
//!   from the jar's models), of which only textures the state's own model
//!   has count. They name each layer's texture. A layer that holds its
//!   texture turned ([`Lay`]) gets the pack's turned too. A face Java
//!   tints (`tintindex`) on a block the game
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

use crate::mesh::material::Coverage;
use crate::world::biome_tint::{BlockTint, TintKind, block_tint};
use crate::world::block::{Block, STATE_CAPACITY, tex};
use crate::world::overworld_blocks::t as ob;
use crate::world::{biome_plants, creaking, frog_blocks, ice_calcite, stone_blocks, turned_blocks::t as turned, wood};

/// Where a texture goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    /// A layer: a block layer, or an item icon (from [`tex::ITEM_BASE`]).
    /// 16 × 16, or (v1.8 Track 4) [`HIRES`] square for art larger than
    /// that. The renderer sizes each texture page independently.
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

/// Block textures no face of a cell names: still water and lava, which are
/// drawn from their own layers, and the beds of flowers and leaves, which
/// are Java's models on these layers (`mesh::java_uv`).
const EXTRA_BLOCKS: &[(&str, u16, Option<TintKind>)] = &[
    ("block/water_still", tex::WATER, Some(TintKind::Water)),
    ("block/lava_still", tex::LAVA, None),
    // v1.14 Track 1: the blooms of the flower beds and the stems they stand on.
    ("block/pink_petals", ob::PINK_PETALS, None),
    ("block/pink_petals_stem", turned::PINK_PETALS_STEM, Some(TintKind::Grass)),
    ("block/wildflowers", biome_plants::t::WILDFLOWERS + 3, None),
    ("block/wildflowers_stem", turned::WILDFLOWERS_STEM, Some(TintKind::Grass)),
    ("block/leaf_litter", biome_plants::t::LEAF_LITTER + 3, Some(TintKind::DryFoliage)),
];

/// v1.14: how a layer holds its texture where the terrain draws a turned
/// block with a layer of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lay {
    Upright,
    /// Its axes swapped, for the sides of a pillar or barrel lying down
    /// (`pillar_tex`).
    Across,
    /// Upside down, for what grows from a ceiling.
    Hanging,
    /// Turned this many quarters clockwise, as Java's `y` turns a rail.
    Quarters(u8),
}

impl Lay {
    pub fn of(layer: u16) -> Lay {
        use Lay::*;
        const SPECIAL_RAILS: u16 = crate::world::rails::TEXTURE;
        let nth = |first: u16, count: u16| layer.checked_sub(first).filter(|&i| i < count);
        match layer {
            turned::DEEPSLATE_TURNED | turned::MUDDY_ROOTS_TURNED | turned::BARREL_TURNED => Across,
            stone_blocks::t::QUARTZ_PILLAR_SIDE_TURNED | ice_calcite::t::CALCITE_PILLAR_SIDE_TURNED => Across,
            wood::poplar::t::LOG_SIDE_TURNED | wood::poplar::t::STRIPPED_SIDE_TURNED => Across,
            _ if nth(wood::tex::LOG_SIDE_TURNED, 20).is_some() => Across,
            // A side, an end and a turned side for each heart and froglight.
            _ if nth(creaking::TEX, 9).or(nth(frog_blocks::tex::BASE + 1, 9)).is_some_and(|i| i % 3 == 2) => Across,
            // The amethyst buds and cluster of a floor, then of a ceiling.
            _ if nth(ob::BUDS + 4, 4).is_some() => Hanging,
            tex::RAIL_EW | tex::RAIL_SW => Quarters(1),
            tex::RAIL_NW => Quarters(2),
            tex::RAIL_NE => Quarters(3),
            _ if nth(SPECIAL_RAILS, 12).is_some_and(|i| i % 2 == 1) => Quarters(1),
            _ => Upright,
        }
    }

    /// The upright image as this layer holds it. Layers are square.
    #[cfg(feature = "client")]
    fn turned(self, image: &Image) -> Image {
        let last = image.w - 1;
        let from = |x: usize, y: usize| match self {
            Lay::Upright | Lay::Quarters(0 | 4..) => (x, y),
            Lay::Across => (y, x),
            Lay::Hanging => (x, last - y),
            Lay::Quarters(1) => (y, last - x),
            Lay::Quarters(2) => (last - x, last - y),
            Lay::Quarters(3) => (last - y, x),
        };
        let px = (0..image.px.len()).map(|i| from(i % image.w, i / image.w)).map(|(x, y)| image.at(x, y)).collect();
        Image { w: image.w, h: image.h, px }
    }
}

/// v1.14 Track 19: `TridentModel`'s sheet, and the layer it is laid out
/// again in for a hand ([`held_trident`]).
const TRIDENT: (&str, u16) = ("entity/trident/trident", crate::content::item_models::TRIDENT_MODEL);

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
        crate::mods::content::seal();
        for &(name, layer, tint) in EXTRA_BLOCKS {
            map.claim(&mut claimed, name, Target::Layer(layer), tint);
        }
        // What a state's own model says goes first, and an upright layer
        // before a turned one: a texture's first layer is the one a pack's
        // model and a mod's picture take ([`super::models`]).
        let mut own = super::models::JavaFaces::new();
        let mut claims: Vec<(u8, String, u16, Option<TintKind>)> = Vec::new();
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
            let mut face = |rank: u8, face: usize, name: &str, tints: i64| {
                let tint = if tints & (1 << face) != 0 { tinted } else { None };
                let rank = rank * 2 + u8::from(Lay::of(layers[face]) != Lay::Upright);
                claims.push((rank, name.to_string(), layers[face], tint));
            };
            let entry = matched.entry(id.as_str()).or_insert(false);
            let mine = own.of(b);
            if let Some((faces, tints)) = &mine
                && same_pattern(faces, &layers)
            {
                *entry = true;
                for (i, name) in faces.iter().enumerate() {
                    if let Some(name) = name {
                        face(0, i, name, i64::from(*tints));
                    }
                }
                continue;
            }
            let found = variants.iter().find_map(|v| {
                let row: Vec<i64> = v.as_array()?.iter().filter_map(|n| n.as_i64()).collect();
                let name = |t: i64| usize::try_from(t).ok().map(|t| names[t]);
                let faces: [Option<&str>; 6] = std::array::from_fn(|i| row.get(i).and_then(|&t| name(t)));
                (row.len() == 7 && same_pattern(&faces, &layers)).then(|| (faces, row[6]))
            });
            let Some((faces, tints)) = found else { continue };
            *entry = true;
            // Another state's picture is nothing to this one.
            let has = |name: &str| mine.as_ref().is_none_or(|(own, _)| own.iter().flatten().any(|n| n == name));
            let rank = u8::from(variants.len() > 1);
            for (i, name) in faces.iter().enumerate() {
                if let Some(name) = name.filter(|n| has(n)) {
                    face(rank, i, name, tints);
                }
            }
        }
        claims.sort_by_key(|c| c.0);
        for (_, name, layer, tint) in claims {
            map.claim(&mut claimed, &name, Target::Layer(layer), tint);
        }
        map.unmatched = matched.into_iter().filter(|(_, m)| !m).map(|(id, _)| id.to_string()).collect();
        map.unmatched.sort();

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
            map.claim(&mut claimed, &crate::entity::model::skins::pack_path(t), Target::Entity(t), None);
        }
        // v1.14 Track 19: the trident in a hand shows the thrown one's sheet.
        map.claim(&mut claimed, TRIDENT.0, Target::Layer(TRIDENT.1), None);
        // And the rod whose line is out has a sprite of its own.
        map.claim(&mut claimed, "item/fishing_rod_cast", Target::Layer(crate::item::cast_rod_layer()), None);
        // v1.12 Track 4: the mount screen's empty-slot sprites.
        // v1.14 Track 7: the water before the eyes.
        let water = [("misc/underwater", crate::content::screen_art::UNDERWATER)];
        // v1.14 Track 19: the beams that repeat up the sky.
        let beams = [
            ("entity/beacon/beacon_beam", crate::entity::model::BEACON_BEAM_TEX),
            ("entity/end_portal/end_gateway_beam", crate::world::end_blocks::GATEWAY_BEAM_TEX),
        ];
        for &(name, layer) in GUI.iter().chain(&crate::content::mount_slots::NAMES).chain(&water).chain(&beams) {
            map.claim(&mut claimed, name, Target::Layer(layer), None);
        }
        map
    }
}

/// Whether Java's faces `java` (their textures, if any) repeat as the
/// game's `layers` do: two faces Java draws share a texture exactly when
/// they share a layer.
fn same_pattern<T: PartialEq>(java: &[Option<T>; 6], layers: &[u16; 6]) -> bool {
    let drawn = |i: &usize| java[*i].is_some();
    let same = |i: usize, j: usize| (java[i] == java[j]) == (layers[i] == layers[j]);
    (0..6).any(|i| drawn(&i)) && (0..6).filter(drawn).all(|i| (0..6).filter(drawn).all(|j| same(i, j)))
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
        self.fit_layer(Coverage::pixels(&self.px))
    }

    fn fit_layer(&self, coverage: Coverage) -> Image {
        let size = layer_size(self.w, self.h);
        if coverage == Coverage::Cutout && (self.w > size || self.h > size) {
            return self.fit_cutout(size);
        }
        self.resized(size, size)
    }

    /// Integrate the binary mask before quantising alpha. For example, one
    /// opaque pixel in each 17 × 17 cell rounds to zero in every cell if
    /// fitted independently. Carry the remainder into the next cell instead.
    fn fit_cutout(&self, size: usize) -> Image {
        // In units of 1/size of a source pixel each output footprint has
        // exactly this area, including for non-integral reductions.
        let area = (self.w * self.h) as u64;
        // Truncate only the final remainder. Rounding here could turn a
        // little less than half a texel into a whole one at the alpha test.
        let mut remainder = 0;
        let mut px = Vec::with_capacity(size * size);
        let overlaps = |i: usize, span: usize| {
            let (start, end) = (i * span, (i + 1) * span);
            (start / size..end.div_ceil(size)).map(move |j| {
                let length = end.min((j + 1) * size) - start.max(j * size);
                (j, length as u64)
            })
        };
        for y in 0..size {
            for x in 0..size {
                let mut covered = 0;
                let mut rgb = [0u64; 3];
                for (sy, dy) in overlaps(y, self.h) {
                    for (sx, dx) in overlaps(x, self.w) {
                        let p = self.at(sx, sy);
                        if p[3] != 0 {
                            covered += dx * dy;
                            for (c, v) in rgb.iter_mut().zip(p) {
                                *c += dx * dy * u64::from(v);
                            }
                        }
                    }
                }
                // Odd alpha codes 1..255 represent 1..128 occupied parts.
                // Zero stays empty. A half-full cell still encodes as 127.
                let total = covered * 128 + remainder;
                let parts = total / area;
                remainder = total % area;
                let [r, g, b] = rgb.map(|c| (c / covered.max(1)) as u8);
                px.push([r, g, b, (2 * parts).saturating_sub(1) as u8]);
            }
        }
        Image { w: size, h: size, px }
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
        self.tint(kind);
        self
    }

    fn tint(&mut self, kind: TintKind) {
        let r = kind.reference();
        let c = [(r >> 16) & 0xFF, (r >> 8) & 0xFF, r & 0xFF];
        for p in &mut self.px {
            for i in 0..3 {
                p[i] = (u32::from(p[i]) * c[i] / 255) as u8;
            }
        }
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
    /// Alpha of the source sheet. Downsampling a binary mask can
    /// introduce fractional alpha without making the material translucent.
    pub coverage: Coverage,
    /// v1.7 Track 4: the frames, at the target's size, of a texture that
    /// plays.
    pub animation: Option<Animation>,
}

impl Override {
    /// A single image with no separate source sheet, such as a HUD tile.
    pub fn still(target: Target, pack: String, image: Image) -> Self {
        Self { target, pack, coverage: Coverage::pixels(&image.px), image, animation: None }
    }

    /// Its upright pictures as a layer that lies this way holds them.
    #[cfg(feature = "client")]
    fn laid(mut self, lay: Lay) -> Self {
        if lay != Lay::Upright {
            self.image = lay.turned(&self.image);
            let frames = self.animation.iter_mut().flat_map(|a| &mut a.frames);
            frames.for_each(|f| *f = lay.turned(f));
        }
        self
    }
}

/// v1.7 Track 4: an animated texture's distinct frames at its target's
/// size (in [`super::animation::Layout::unique`] order) and its ticker.
#[derive(Clone, Debug, PartialEq)]
pub struct Animation {
    pub frames: Vec<Image>,
    pub ticker: super::animation::Ticker,
}

/// One decoded layer, shared by the built-in texture map and pack-only
/// model sprites. Colour can vary with the target but alpha does not.
#[cfg(feature = "client")]
#[derive(Clone)]
pub(super) struct Sprite {
    pub image: Image,
    pub animation: Option<Animation>,
    coverage: Coverage,
    regions: std::cell::OnceCell<Box<[[u32; 2]; HIRES]>>,
}

#[cfg(feature = "client")]
impl Sprite {
    /// The prepared RGBA strip must fit the same limit as a pack entry.
    /// A tiny frame can expand to a full tile. Check an implicit sequence
    /// before allocating one entry for every cell of the source image.
    fn layout(meta: &super::animation::Meta, w: u32, h: u32) -> Result<super::animation::Layout, String> {
        let (fw, fh) = meta.frame_size(w, h);
        let size = layer_size(fw as usize, fh as usize);
        let max = super::zip::MAX_ENTRY / (size * size * 4);
        let message = || format!("animation exceeds {max} distinct {size}px frames");
        if meta.frames.is_none() && fw != 0 && fh != 0 && u64::from(w / fw) * u64::from(h / fh) > max as u64 {
            return Err(message());
        }
        let layout = super::animation::Layout::new(meta, w, h)?;
        if layout.frames.len() > max && layout.unique().len() > max {
            return Err(message());
        }
        Ok(layout)
    }

    pub fn new(image: &Image, metadata: Option<&[u8]>, tint: Option<TintKind>) -> Result<Self, String> {
        use super::animation::{self, Layout, Ticker};
        // Java 26.4 SpriteContents records NativeImage.computeTransparency
        // on the source sheet. Neither resizing nor intermediate colours
        // generated during playback can move a face between draw passes.
        let coverage = Coverage::pixels(&image.px);
        let meta = metadata.map(animation::parse).transpose()?.flatten();
        let layout = meta.as_ref().map(|meta| Self::layout(meta, image.w as u32, image.h as u32)).transpose()?;
        let prepare = |frame: Image| match tint {
            Some(kind) => frame.tinted(kind).fit_layer(coverage),
            None => frame.fit_layer(coverage),
        };
        let frame = |l: &Layout, i| {
            let (x, y) = l.origin(i);
            prepare(image.crop(x as usize, y as usize, l.w as usize, l.h as usize))
        };
        let (image, animation) = match layout {
            Some(l) if l.animated() => {
                let (ids, ticker) = Ticker::with_frames(&l);
                let frames: Vec<_> = ids.into_iter().map(|i| frame(&l, i)).collect();
                (frames[0].clone(), Some(Animation { frames, ticker }))
            }
            Some(l) => (frame(&l, 0), None),
            None if tint.is_none() => (image.fit_layer(coverage), None),
            None => (prepare(image.clone()), None),
        };
        Ok(Self { image, animation, coverage, regions: Default::default() })
    }

    /// Java's SpriteContents.computeTransparency checks just the UV
    /// rectangle for a partial face. Keep two row masks on demand, so
    /// repeated faces never walk the animation again. The coordinates
    /// refer to the uploaded tile (16 or 32 texels after size conversion).
    pub fn face_coverage(&self, uv: Option<&[[f32; 2]; 4]>) -> Coverage {
        let Some(uv) = uv.filter(|_| self.coverage != Coverage::Opaque) else { return self.coverage };
        let side = self.image.w;
        let bounds = |axis: usize| {
            let coords = uv.iter().map(|point| point[axis].clamp(0., 1.) * side as f32);
            let start = coords.clone().fold(side as f32, f32::min).floor() as usize;
            let end = coords.fold(0., f32::max).ceil() as usize;
            start..end
        };
        let (x, y) = (bounds(0), bounds(1));
        if x.is_empty() || y.is_empty() || (x.len() == side && y.len() == side) {
            return self.coverage;
        }
        let rows = self.regions.get_or_init(|| {
            let mut rows = Box::new([[0; 2]; HIRES]);
            let frames = self.animation.as_ref().map_or(std::slice::from_ref(&self.image), |a| a.frames.as_slice());
            for f in frames {
                for (row, pixels) in rows.iter_mut().zip(f.px.chunks_exact(side)) {
                    for (i, p) in pixels.iter().enumerate() {
                        if p[3] != 255 {
                            // A resized binary mask can acquire intermediate
                            // alpha. It must still use the cutout test.
                            let mixed = p[3] > 0 && self.coverage == Coverage::Blend;
                            row[usize::from(mixed)] |= 1 << i;
                        }
                    }
                }
            }
            rows
        });
        let columns = (u32::MAX >> (32 - x.len())) << x.start;
        let mut result = Coverage::Opaque;
        for &[cutout, blend] in &rows[y] {
            if blend & columns != 0 {
                return Coverage::Blend;
            }
            if cutout & columns != 0 {
                result = Coverage::Cutout;
            }
        }
        result
    }

    /// Only faces whose entire UV region is binary sample this layer.
    /// Exclude fractional pixels elsewhere from the cutout coverage budget.
    pub fn cutout_layer(&self, layer: u16, tint: Option<TintKind>) -> Override {
        let mut copy = self.clone().at(layer, String::new(), tint);
        copy.coverage = Coverage::Cutout;
        let frames = copy.animation.iter_mut().flat_map(|a| &mut a.frames);
        for frame in std::iter::once(&mut copy.image).chain(frames) {
            for p in &mut frame.px {
                if p[3] < 255 {
                    p[3] = 0;
                }
            }
        }
        copy
    }

    pub fn at(mut self, layer: u16, pack: String, tint: Option<TintKind>) -> Override {
        if let Some(kind) = tint {
            self.image = self.image.tinted(kind);
            if let Some(a) = &mut self.animation {
                for frame in &mut a.frames {
                    frame.tint(kind);
                }
            }
        }
        Override {
            target: Target::Layer(layer),
            pack,
            image: self.image,
            coverage: self.coverage,
            animation: self.animation,
        }
    }
}

/// v1.14 Track 19: a pack's trident sheet as the layer the held one takes.
#[cfg(feature = "client")]
fn held_trident(sheet: &Image) -> Image {
    let side = layer_size(sheet.w / 2, sheet.h / 2);
    let sheet = sheet.resized(side * 2, side * 2);
    let texel = |x: usize, y: usize| sheet.px[y * side * 2 + x];
    let at = |i: usize| crate::entity::model::flying::held_trident::moved(side, i % side, i / side, texel);
    Image { w: side, h: side, px: (0..side * side).map(|i| at(i).unwrap_or([0; 4])).collect() }
}

/// Every texture the selected packs replace, at each target's size (a
/// layer's, the atlas texture's own size). The built-in pack placed
/// above a pack keeps the game's art for what that pack would replace.
/// v1.7 Track 4: a block, item or GUI texture plays its `.mcmeta`
/// animation ([`super::animation`]). v1.8 Track 4: one whose frames are
/// larger than 16 × 16 is kept at [`HIRES`] square ([`layer_size`]), and
/// only the texture pages containing large replacements grow.
/// Entity textures aren't sprites in Java, so they take the whole image.
#[cfg(feature = "client")]
pub fn load(stack: &super::stack::Stack) -> Vec<Override> {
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
        let mut sprite = None;
        for &target in &targets.targets {
            match target {
                Target::Layer(layer) if layer == TRIDENT.1 => {
                    out.push(Override::still(target, id.clone(), held_trident(&image)));
                }
                Target::Layer(layer) => {
                    let decoded = sprite.get_or_insert_with(|| {
                        let metadata = stack.get_bytes("minecraft", &format!("{path}.mcmeta"));
                        match Sprite::new(&image, metadata.as_deref(), targets.tint) {
                            Ok(sprite) => Some(sprite),
                            Err(e) => {
                                log::warn!("Pack {id}: unable to load {path}: {e}");
                                None
                            }
                        }
                    });
                    // A failed tile animation does not affect entity sheets
                    // sharing the same PNG, whichever target came first.
                    if let Some(s) = decoded {
                        out.push(s.clone().at(layer, id.clone(), None).laid(Lay::of(layer)));
                    }
                }
                Target::Entity(t) => {
                    let [w, h] = crate::entity::model::skins::size(t);
                    let skin = match targets.tint {
                        Some(kind) => image.clone().tinted(kind),
                        None => image.clone(),
                    };
                    out.push(Override::still(target, id.clone(), skin.resized(w, h)));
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
    #[cfg(feature = "client")]
    fn animated_tiles_check_the_expanded_size_before_creating_frames() {
        use crate::resource_pack::animation;
        let parse = |s: &[u8]| animation::parse(s).unwrap().unwrap();
        let implicit = parse(br#"{"animation":{"width":1,"height":1}}"#);
        assert!(Sprite::layout(&implicit, 8192, 8192).is_err());
        let sparse = parse(br#"{"animation":{"width":1,"height":1,"frames":[0,67108863,0]}}"#);
        let layout = Sprite::layout(&sparse, 8192, 8192).unwrap();
        assert_eq!(layout.unique(), [0, 67_108_863]);
    }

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
        let saddle = crate::content::mount_slots::SADDLE;
        assert!(layers("gui/sprites/container/slot/saddle").contains(&Target::Layer(saddle)));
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
