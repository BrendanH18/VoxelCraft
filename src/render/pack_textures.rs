//! v1.6 Track 4 (DEF-05): resource packs' textures on the GPU. v1.7 Track
//! 4 adds their animations, played on the layers they replace as Java's
//! `TextureAtlas.cycleAnimationFrames` draws them into the atlas
//! (`SpriteContents.AnimationState`).
//!
//! v1.8 Track 4: high-resolution art. While any selected pack has a
//! texture larger than 16 × 16, the block pages and the item icons are
//! rebuilt 32 texels a side, with the game's own art repeated to fill
//! them, so every pass that samples a layer (chunks, the block-model
//! pass, held and dropped items, particles, entities' block materials and
//! the UI) shows the pack's art with the shaders, vertices and samples it
//! always had. With no such pack the arrays are the 16 × 16 ones the
//! game starts with. Animations tick on the client's tick count
//! ([`TextureClock`]), and what the CPU copies from a layer follows the
//! pack's art: the sides of a held or dropped icon ([`SpriteMask`]) and
//! the average colour tinted particles are scaled by.

use std::time::{Duration, Instant};

use rustc_hash::FxHashMap;
use voxelcraft::resource_pack::animation::{Draw, Ticker, mix};
use voxelcraft::resource_pack::textures::{HIRES, Image, Override, Target};

use super::hand::SpriteMask;
use super::textures;
use crate::world::block::tex;

/// A game tick at Java's normal rate.
pub const TICK: Duration = Duration::from_millis(50);

/// v1.8 Track 4: Java's client tick timer, as far as textures need it.
/// `Minecraft.runTick` asks its `DeltaTracker.Timer` how many ticks are due
/// this frame (each `getTickTargetMillis` long) and, when any are and
/// `isLevelRunningNormally`, calls `TextureManager.tick` once.
#[derive(Default)]
pub(super) struct TextureClock {
    last: Option<Instant>,
    /// The part of a tick that has passed.
    due: Duration,
}

impl TextureClock {
    /// Whether textures tick in the frame at `now`: `length` is the tick's
    /// length, or `None` while the level isn't running normally (`/tick
    /// freeze`), when the timer counts 50 ms ticks and textures hold.
    pub(super) fn advance(&mut self, now: Instant, length: Option<Duration>) -> bool {
        let Some(last) = self.last.replace(now) else { return false };
        let tick = length.unwrap_or(TICK).max(Duration::from_millis(1));
        self.due += now.saturating_duration_since(last);
        if self.due < tick {
            return false;
        }
        // Whole ticks leave the count, however many: a frame ticks
        // textures once, so a long stall doesn't replay what it missed.
        self.due = Duration::from_nanos((self.due.as_nanos() % tick.as_nanos()) as u64);
        length.is_some()
    }
}

/// One animated layer: each distinct frame's mip levels and the ticker.
struct Playing {
    layer: u16,
    frames: Vec<Vec<Vec<u8>>>,
    ticker: Ticker,
}

/// The packs' animations and what the CPU knows of their art.
pub(super) struct PackArt {
    playing: Vec<Playing>,
    clock: TextureClock,
    /// How long a client tick is (`None`: the level is frozen).
    tick: Option<Duration>,
    /// The average sRGB colour of each replaced layer's opaque texels, as
    /// the layer shows now.
    averages: FxHashMap<u16, [f32; 3]>,
}

impl Default for PackArt {
    fn default() -> Self {
        PackArt {
            playing: Vec::new(),
            clock: TextureClock::default(),
            tick: Some(TICK),
            averages: FxHashMap::default(),
        }
    }
}

impl PackArt {
    /// v1.8 Track 4: the average colour of `layer`'s opaque texels (sRGB)
    /// in the frame it shows now, when a pack replaced it.
    pub(super) fn average(&self, layer: u16) -> Option<[f32; 3]> {
        self.averages.get(&layer).copied()
    }
}

/// The average sRGB colour of the opaque texels of `rgba` (as
/// `particles::layer_average` takes the game's own).
fn average(rgba: &[u8]) -> [f32; 3] {
    let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
    for p in rgba.as_chunks::<4>().0 {
        if p[3] > 0 {
            for (total, c) in sum.iter_mut().zip(p) {
                *total += f32::from(*c) / 255.0;
            }
            n += 1.0;
        }
    }
    sum.map(|v| v / n.max(1.0))
}

/// How many texels a side the layers must hold for `overrides`: 32 when
/// any layer's art is larger than the game's 16 × 16.
pub(super) fn layer_size(overrides: &[Override]) -> usize {
    let hires = overrides.iter().any(|o| matches!(o.target, Target::Layer(_)) && o.image.w > textures::SIZE);
    if hires { HIRES } else { textures::SIZE }
}

/// Java's `ItemModelGenerator.getSideFaces` for a pack's sprite: the side
/// faces of every distinct frame (a texel is clear when its alpha is 0).
fn sprite_mask(image: &Image, frames: &[Image]) -> SpriteMask {
    let mut mask = SpriteMask::new(image.w);
    let mut add = |i: &Image| {
        mask.add(|x, y| {
            x >= 0 && y >= 0 && (x as usize) < i.w && (y as usize) < i.h && i.px[y as usize * i.w + x as usize][3] != 0
        });
    };
    if frames.is_empty() {
        add(image);
    }
    for f in frames.iter().filter(|f| f.w == image.w) {
        add(f);
    }
    mask
}

/// v1.8 Track 4: the grass-tinted items' layers (`content::grass_items`)
/// under `overrides`: each shows its block layer's art (a pack's, with its
/// animation, or the game's from `own`) in `colour`, Java's
/// `minecraft:grass` item tint. Nothing when no pack changes the art or
/// the colour: the layers then hold the game's own.
fn grass_item_overrides(overrides: &[Override], colour: u32, own: impl Fn(u16) -> Image) -> Vec<Override> {
    use voxelcraft::content::grass_items;
    use voxelcraft::resource_pack::textures::Animation;
    let retint =
        |i: &Image| Image { w: i.w, h: i.h, px: i.px.iter().map(|&p| grass_items::retint(p, colour)).collect() };
    grass_items::layers()
        .filter_map(|(layer, source)| {
            let target = Target::Layer(layer);
            match overrides.iter().find(|o| o.target == Target::Layer(source)) {
                Some(o) => Some(Override {
                    target,
                    pack: o.pack.clone(),
                    image: retint(&o.image),
                    animation: o.animation.as_ref().map(|a| Animation {
                        frames: a.frames.iter().map(&retint).collect(),
                        ticker: a.ticker.clone(),
                    }),
                }),
                None if colour != grass_items::default_colour() => {
                    Some(Override { target, pack: String::new(), image: retint(&own(source)), animation: None })
                }
                None => None,
            }
        })
        .collect()
}

impl super::Renderer {
    /// v1.6 Track 4 (DEF-05): the resource packs' textures from now on:
    /// each replaced layer (block or item icon, with its mipmaps built as
    /// the game's are) and mob atlas texture is written, and the ones an
    /// earlier apply replaced that no pack replaces now get the game's art
    /// back. v1.7 Track 4: animated textures start playing from their
    /// first frame. v1.8 Track 4: the layers hold 32 × 32 texels while any
    /// pack's art needs them.
    ///
    /// `grass_item` is the grass-tinted items' colour
    /// (`content::grass_items::colour`): their layers follow the packs'
    /// art and grass colour map ([`grass_item_overrides`]).
    pub fn set_pack_textures(&mut self, overrides: &[Override], grass_item: u32) {
        let derived = grass_item_overrides(overrides, grass_item, |source| Image {
            w: textures::SIZE,
            h: textures::SIZE,
            px: (0..textures::SIZE * textures::SIZE)
                .map(|i| textures::texel(source, i % textures::SIZE, i / textures::SIZE))
                .collect(),
        });
        let size = layer_size(overrides);
        let rebuilt = size != self.block_textures.size;
        if rebuilt {
            self.block_textures.resize(&self.device, &self.queue, size);
            self.blocks_bg = self.block_textures.bind_group(&self.device, self.mipmap_levels);
            // The new arrays hold the default skin's tiles.
            self.hand_skin = 0;
        }
        let mut now: Vec<Target> = Vec::with_capacity(overrides.len());
        let mut playing = Vec::new();
        let mut averages = FxHashMap::default();
        let mut masks = FxHashMap::default();
        for o in overrides.iter().chain(&derived) {
            if now.contains(&o.target) {
                continue;
            }
            now.push(o.target);
            match o.target {
                Target::Entity(t) => self.set_mob_texture(t, Some(&o.image.px)),
                Target::Layer(layer) => {
                    let first = textures::layer_mips(layer, Some(&o.image.px), size);
                    self.write_mips(layer, &first);
                    averages.insert(layer, average(&first[0]));
                    let frames = o.animation.as_ref().map_or(&[][..], |a| &a.frames);
                    masks.insert(layer, sprite_mask(&o.image, frames));
                    if let Some(a) = &o.animation {
                        let frames = a.frames.iter().map(|f| textures::layer_mips(layer, Some(&f.px), size)).collect();
                        playing.push(Playing { layer, frames, ticker: a.ticker.clone() });
                    }
                }
            }
        }
        for old in std::mem::take(&mut self.pack_textures) {
            if !now.contains(&old) {
                match old {
                    Target::Entity(t) => self.set_mob_texture(t, None),
                    // New arrays already hold the game's art.
                    Target::Layer(_) if rebuilt => {}
                    Target::Layer(layer) => self.write_mips(layer, &textures::layer_mips(layer, None, size)),
                }
            }
        }
        self.pack_textures = now;
        self.pack_art.playing = playing;
        self.pack_art.averages = averages;
        self.block_models.set_pack_sprites(masks);
    }

    /// v1.8 Track 4: how long a client tick is from now on (Java's
    /// `getTickTargetMillis`), or `None` while the level isn't running
    /// normally (`/tick freeze`), which holds the packs' animations.
    pub fn set_texture_tick(&mut self, tick: Option<Duration>) {
        self.pack_art.tick = tick;
    }

    /// v1.7 Track 4: advances the packs' animations by one tick in a frame
    /// that had any client tick, as Java's `Minecraft.runTick` calls
    /// `TextureManager.tick` once a frame that ran any ticks, and draws
    /// the frames that changed. v1.8 Track 4: on the client's tick count
    /// ([`TextureClock`]), so `/tick freeze` and `/tick rate` hold and
    /// slow them.
    pub(super) fn tick_pack_animations(&mut self, now: Instant) {
        let art = &mut self.pack_art;
        if !art.clock.advance(now, art.tick) || art.playing.is_empty() {
            return;
        }
        let mut writes = Vec::new();
        for p in &mut art.playing {
            p.ticker.tick();
            match p.ticker.draw() {
                Some(Draw::Frame(i)) => writes.push((p.layer, p.frames[i].clone())),
                // Two equal frames blend to themselves: nothing changes.
                Some(Draw::Blend { a, b, .. }) if a == b => {}
                Some(Draw::Blend { a, b, thousandths }) => writes.push((
                    p.layer,
                    p.frames[a].iter().zip(&p.frames[b]).map(|(x, y)| mix(x, y, thousandths)).collect(),
                )),
                None => {}
            }
        }
        for (layer, data) in writes {
            self.pack_art.averages.insert(layer, average(&data[0]));
            self.write_mips(layer, &data);
        }
    }

    /// Writes `mips` (every level, as [`textures::layer_mips`] builds
    /// them) to a block or item icon layer.
    fn write_mips(&self, layer: u16, mips: &[Vec<u8>]) {
        let blocks = &self.block_textures;
        let (texture, z) = match tex::item_index(layer) {
            Some(index) if u32::from(index) < textures::item_layers() => (&blocks.item_texture, u32::from(index)),
            Some(_) => return,
            None if u32::from(layer) < tex::COUNT => {
                let Some(t) = blocks.page_textures.get((u32::from(layer) / blocks.page_layers) as usize) else {
                    return;
                };
                (t, u32::from(layer) % blocks.page_layers)
            }
            None => return,
        };
        for (level, data) in mips.iter().enumerate() {
            let s = blocks.size as u32 >> level;
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d { x: 0, y: 0, z },
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(s * 4), rows_per_image: Some(s) },
                wgpu::Extent3d { width: s, height: s, depth_or_array_layers: 1 },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(n: usize, pixel: impl Fn(usize, usize) -> [u8; 4]) -> Image {
        Image { w: n, h: n, px: (0..n * n).map(|i| pixel(i % n, i / n)).collect() }
    }

    fn layer(target: u16, image: Image) -> Override {
        Override { target: Target::Layer(target), pack: "file/test".into(), image, animation: None }
    }

    /// Java's `Minecraft.runTick`: one `TextureManager.tick` in a frame
    /// with any client tick due, at `getTickTargetMillis` a tick, and none
    /// while `isLevelRunningNormally` is false.
    #[test]
    fn textures_tick_on_the_clients_tick_count() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let ticks = |length: Option<Duration>, frame_ms: u64, frames: u64| {
            let mut clock = TextureClock::default();
            clock.advance(start, length);
            (1..=frames).filter(|f| clock.advance(at(f * frame_ms), length)).count()
        };
        // 20 a second at the normal rate, whatever the frame rate above it.
        assert_eq!(ticks(Some(TICK), 10, 100), 20);
        assert_eq!(ticks(Some(TICK), 5, 200), 20);
        // `/tick rate 10`: 100 ms a tick.
        assert_eq!(ticks(Some(Duration::from_millis(100)), 10, 100), 10);
        // `/tick freeze`: the timer runs, textures hold.
        assert_eq!(ticks(None, 10, 100), 0);
        // Slower frames than ticks: one texture tick a frame, none replayed.
        assert_eq!(ticks(Some(TICK), 200, 5), 5);
        // A thaw doesn't owe the frozen time.
        let mut clock = TextureClock::default();
        clock.advance(start, None);
        assert!(!clock.advance(at(1000), None));
        assert!(!clock.advance(at(1010), Some(TICK)));
        assert!(clock.advance(at(1050), Some(TICK)));
    }

    #[test]
    fn the_layers_grow_only_for_art_larger_than_the_games() {
        let stone = || layer(tex::STONE, image(16, |_, _| [9, 9, 9, 255]));
        assert_eq!(layer_size(&[]), 16);
        assert_eq!(layer_size(&[stone()]), 16);
        assert_eq!(layer_size(&[stone(), layer(tex::DIRT, image(32, |_, _| [1, 2, 3, 255]))]), 32);
        // A mob's texture has its own size in the mob atlas.
        let mob = Override { target: Target::Entity(0), ..layer(0, image(64, |_, _| [0; 4])) };
        assert_eq!(layer_size(&[mob]), 16);
    }

    #[test]
    fn a_packs_sprite_gives_its_sides_and_average() {
        // One solid texel of a 32 × 32 sprite: four side faces on it.
        let dot = image(32, |x, y| if (x, y) == (20, 7) { [255, 0, 0, 255] } else { [0; 4] });
        let mask = sprite_mask(&dot, &[]);
        let mut sides = Vec::new();
        super::super::hand::extrude(&mask, |c, uv| sides.push((c, uv)));
        assert_eq!(sides.len(), 2 + 4);
        assert!(sides[2..].iter().all(|(_, uv)| uv[0] == [20.5 / 32.0, 7.5 / 32.0]));
        // The front face spans the model whatever the sprite's size.
        assert_eq!(sides[0].0[0], glam::Vec3::new(0.0, 0.0, 1.0 / 16.0));
        assert_eq!(sides[0].0[2], glam::Vec3::new(1.0, 1.0, 1.0 / 16.0));
        // An animation's sides are every frame's: two texels, eight faces.
        let other = image(32, |x, y| if (x, y) == (3, 3) { [0, 255, 0, 1] } else { [0; 4] });
        let mut n = 0;
        super::super::hand::extrude(&sprite_mask(&dot, &[dot.clone(), other.clone()]), |_, _| n += 1);
        assert_eq!(n, 2 + 8);
        let rgba: Vec<u8> = dot.px.concat();
        assert_eq!(average(&rgba), [1.0, 0.0, 0.0]);
        assert_eq!(average(&other.px.concat()), [0.0, 1.0, 0.0]);
    }

    /// v1.8 Track 4: the grass-tinted items' layers take a pack's art and
    /// its grass colour map's colour, and stay the game's without either.
    #[test]
    fn grass_items_follow_the_packs_art_and_colour_map() {
        use voxelcraft::content::grass_items;
        use voxelcraft::world::biome_tint::TintKind;
        let own = |_: u16| image(16, |_, _| [0, 0, 0, 0]);
        let default = grass_items::default_colour();
        assert!(grass_item_overrides(&[], default, own).is_empty());
        // A pack's grass colour map alone: every item layer, the game's art.
        let all = grass_item_overrides(&[], 0x10_2030, own);
        assert_eq!(all.len(), grass_items::layers().count());
        // A pack's grass top (as the loader hands it over, painted in the
        // plains' grass colour): the grass block item's top in the colour.
        let r = TintKind::Grass.reference();
        let plains = [(r >> 16) as u8, (r >> 8) as u8, r as u8, 255];
        let top = layer(tex::GRASS_TOP, image(32, |_, _| plains));
        let out = grass_item_overrides(&[top], default, own);
        assert_eq!(out.len(), 1);
        let item_top = grass_items::faces()[2];
        assert_eq!(out[0].target, Target::Layer(item_top));
        assert_eq!((out[0].image.w, out[0].image.px[0]), (32, [0x7C, 0xBD, 0x6B, 255]));
        // The game's own layer is that art in Java's colour already.
        let own_top = textures::texel(tex::GRASS_TOP, 5, 5);
        assert_eq!(textures::texel(item_top, 5, 5), grass_items::retint(own_top, default));
        assert_ne!(textures::texel(item_top, 5, 5), own_top);
    }

    /// The game's own art in a 32 × 32 array is the 16 × 16 art with each
    /// texel repeated, over the 16 × 16 array's own levels.
    #[test]
    fn the_games_art_fills_larger_layers_unchanged() {
        let small = textures::layer_mips(tex::STONE, None, 16);
        let big = textures::layer_mips(tex::STONE, None, 32);
        assert_eq!(small.len() as u32, textures::MIP_LEVELS);
        assert_eq!(big.len() as u32, textures::mip_levels(32));
        assert_eq!(big[1..], small[..]);
        for y in 0..32 {
            for x in 0..32 {
                let (a, b) = ((y * 32 + x) * 4, ((y / 2) * 16 + x / 2) * 4);
                assert_eq!(big[0][a..a + 4], small[0][b..b + 4], "{x},{y}");
            }
        }
        // A pack's 16 × 16 art beside another's 32 × 32 is repeated too,
        // and 32 × 32 art is written as it is.
        let flat = vec![[7u8, 8, 9, 255]; 256];
        assert_eq!(textures::layer_mips(tex::STONE, Some(&flat), 32)[0].len(), 32 * 32 * 4);
        let art: Vec<[u8; 4]> = (0..1024u32).map(|i| [(i % 251) as u8, (i / 4) as u8, 3, 255]).collect();
        let mips = textures::layer_mips(tex::STONE, Some(&art), 32);
        assert_eq!(mips[0], art.concat());
        assert_eq!(mips.len(), 6);
        // Art larger than the array can't be written: the game's shows.
        assert_eq!(textures::layer_mips(tex::STONE, Some(&art), 16), small);
        assert_eq!(textures::generate_mips_at(16).len(), 5);
    }
}
