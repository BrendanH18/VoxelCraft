//! v1.6 Track 4 (DEF-05): resource packs' textures on the GPU. v1.7 Track
//! 4 adds their animations, played on the layers they replace as Java's
//! `TextureAtlas.cycleAnimationFrames` draws them into the atlas
//! (`SpriteContents.AnimationState`).
//!
//! Only pages with active replacements larger than 16 × 16 grow to
//! 32 texels a side, with the game's own art repeated to fill
//! them, so every pass that samples a layer (chunks, the block-model
//! pass, held and dropped items, particles, entities' block materials and
//! the UI) shows the pack's art with the shaders, vertices and samples it
//! always had. With no such pack the arrays are the 16 × 16 ones the
//! game starts with. Animations tick on the client's tick count
//! ([`TextureClock`]), and what the CPU copies from a layer follows the
//! pack's art: the sides of a held or dropped icon ([`SpriteMask`]) and
//! the average colour tinted particles are scaled by.

use std::time::{Duration, Instant};

use rustc_hash::{FxHashMap, FxHashSet};
use voxelcraft::resource_pack::animation::{Draw, Ticker, mix_into};
use voxelcraft::resource_pack::textures::{Image, Override, Target};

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
    shadow: Option<ShadowAlpha>,
}

/// The packs' animations and what the CPU knows of their art.
pub(super) struct PackArt {
    playing: Vec<Playing>,
    scratch: Vec<Vec<u8>>,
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
            scratch: Vec::new(),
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

/// Earlier entries have precedence. A shadowed replacement cannot
/// promote an entire page. Mobs have their own atlas.
fn selected<'a>(
    overrides: impl Iterator<Item = &'a Override>,
    targets: &mut FxHashSet<Target>,
) -> (Vec<&'a Override>, Vec<u16>) {
    let mut large = Vec::new();
    let mut active = Vec::new();
    for o in overrides {
        if !targets.insert(o.target) {
            continue;
        }
        if let Target::Layer(layer) = o.target
            && o.image.w > textures::SIZE
        {
            large.push(layer);
        }
        active.push(o);
    }
    (active, large)
}

/// Colour-only animation leaves the cutout silhouette unchanged. Item
/// layers cannot enter the cached terrain shadow pass at all.
fn changes_shadow(layer: u16, frames: &[Image]) -> bool {
    u32::from(layer) < tex::COUNT
        && frames.windows(2).any(|pair| pair[0].px.iter().zip(&pair[1].px).any(|(a, b)| a[3] != b[3]))
}

/// Keep the last uploaded alpha pyramid only for animated block masks.
/// Texels use nearest sampling, with linear interpolation between levels.
/// A changed alpha on either side of a mixed mip pair can move the 0.5
/// crossing even if neither texel changes sides on its own.
struct ShadowAlpha(Vec<u8>);

impl ShadowAlpha {
    fn new(data: &[Vec<u8>]) -> Self {
        Self(data.iter().flat_map(|v| v.iter().skip(3).step_by(4).copied()).collect())
    }

    fn update(&mut self, data: &[Vec<u8>], max_level: u32) -> bool {
        let mut changed = false;
        let mut offset = 0;
        for (level, rgba) in data.iter().enumerate() {
            let n = rgba.len() / 4;
            let side = n.isqrt();
            for (i, alpha) in rgba[3..].iter().step_by(4).copied().enumerate() {
                let previous = std::mem::replace(&mut self.0[offset + i], alpha);
                if changed || level > max_level as usize {
                    continue;
                }
                if (alpha >= 128) != (previous >= 128) {
                    changed = true;
                } else if level < max_level as usize && level + 1 < data.len() {
                    let j = (i / side / 2) * (side / 2) + (i % side / 2);
                    let parent = data[level + 1][4 * j + 3];
                    let old_parent = self.0[offset + n + j];
                    changed = (alpha >= 128) != (parent >= 128) && (alpha != previous || parent != old_parent);
                }
            }
            offset += n;
        }
        changed
    }
}

/// Java's `ItemModelGenerator.getSideFaces` for a pack's sprite: the side
/// faces of every distinct frame (a texel is clear when its alpha is 0).
fn sprite_mask(sprite: &Override) -> SpriteMask {
    let mut mask = SpriteMask::new(sprite.image.w);
    mask.coverage = sprite.coverage;
    let frames = sprite.animation.as_ref().map_or(std::slice::from_ref(&sprite.image), |a| a.frames.as_slice());
    for i in frames.iter().filter(|i| i.w == sprite.image.w) {
        mask.add(|x, y| {
            x >= 0 && y >= 0 && (x as usize) < i.w && (y as usize) < i.h && i.px[y as usize * i.w + x as usize][3] != 0
        });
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
                    coverage: o.coverage,
                    image: retint(&o.image),
                    animation: o.animation.as_ref().map(|a| Animation {
                        frames: a.frames.iter().map(&retint).collect(),
                        ticker: a.ticker.clone(),
                    }),
                }),
                None if colour != grass_items::default_colour() => {
                    Some(Override::still(target, String::new(), retint(&own(source))))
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
    /// first frame. A page returns to 16 × 16 when the last large
    /// replacement on that page is removed.
    ///
    /// `grass_item` is the grass-tinted items' colour
    /// (`content::grass_items::colour`): their layers follow the packs'
    /// art and grass colour map ([`grass_item_overrides`]).
    pub fn set_pack_textures(&mut self, overrides: &[Override], grass_item: u32) {
        self.portrait = None;
        self.sun.invalidate();
        let derived = grass_item_overrides(overrides, grass_item, |source| Image {
            w: textures::SIZE,
            h: textures::SIZE,
            px: (0..textures::SIZE * textures::SIZE)
                .map(|i| textures::texel(source, i % textures::SIZE, i / textures::SIZE))
                .collect(),
        });
        let mut now = FxHashSet::default();
        let (active, large) = selected(overrides.iter().chain(&derived), &mut now);
        let old_bytes = self.block_textures.bytes();
        let rebuilt = self.block_textures.resize(&self.device, &self.queue, &large);
        if !rebuilt.ranges.is_empty() {
            self.blocks_bg = self.block_textures.bind_group(&self.device, self.mipmap_levels);
            use crate::entity::player_model::{SKIN_TILES, SKIN_TILES_END};
            if (SKIN_TILES..SKIN_TILES_END).any(|layer| rebuilt.contains(layer)) {
                self.hand_skin = None;
            }
        }
        let mut playing = Vec::new();
        let mut averages = FxHashMap::default();
        let mut masks = FxHashMap::default();
        for o in active {
            match o.target {
                Target::Entity(t) => self.set_mob_texture(t, Some(&o.image.px)),
                Target::Layer(layer) => {
                    let size = self.block_textures.side(layer);
                    let first = textures::layer_mips(layer, Some((&o.image.px, o.coverage)), size);
                    self.block_textures.write(&self.queue, layer, 1, &first);
                    averages.insert(layer, average(&first[0]));
                    masks.insert(layer, sprite_mask(o));
                    if let Some(a) = &o.animation {
                        let frames = a
                            .frames
                            .iter()
                            .map(|f| textures::layer_mips(layer, Some((&f.px, o.coverage)), size))
                            .collect();
                        playing.push(Playing {
                            layer,
                            frames,
                            ticker: a.ticker.clone(),
                            shadow: changes_shadow(layer, &a.frames).then(|| ShadowAlpha::new(&first)),
                        });
                    }
                }
            }
        }
        let mut restored = 0;
        for old in std::mem::take(&mut self.pack_textures) {
            if !now.contains(&old) {
                restored += 1;
                match old {
                    Target::Entity(t) => self.set_mob_texture(t, None),
                    Target::Layer(layer) if rebuilt.contains(layer) => {}
                    Target::Layer(layer) => {
                        let mips = textures::layer_mips(layer, None, self.block_textures.side(layer));
                        self.block_textures.write(&self.queue, layer, 1, &mips);
                    }
                }
            }
        }
        log::info!(
            "Pack textures: selected={} conflicts={} restored={} large={} animations={} rebuilt_pages={} block_icon_bytes={} transition_payload={}",
            now.len(),
            overrides.len() + derived.len() - now.len(),
            restored,
            large.len(),
            playing.len(),
            rebuilt.ranges.len(),
            self.block_textures.bytes(),
            old_bytes + rebuilt.bytes,
        );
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
    pub(super) fn tick_pack_animations(&mut self, now: Instant) -> u64 {
        let art = &mut self.pack_art;
        if !art.clock.advance(now, art.tick) || art.playing.is_empty() {
            return 0;
        }
        let mut bytes = 0;
        let scratch = &mut art.scratch;
        for p in &mut art.playing {
            p.ticker.tick();
            let data = match p.ticker.draw() {
                None => continue,
                Some(Draw::Frame(i)) => &p.frames[i],
                Some(Draw::Blend { a, b, thousandths }) => {
                    scratch.resize_with(p.frames[a].len(), Vec::new);
                    for ((out, x), y) in scratch.iter_mut().zip(&p.frames[a]).zip(&p.frames[b]) {
                        mix_into(x, y, thousandths, out);
                    }
                    &*scratch
                }
            };
            if let Some(mask) = &mut p.shadow
                && mask.update(data, self.mipmap_levels)
            {
                self.sun.changed_cutout(p.layer);
            }
            if let Some(portrait) = &mut self.portrait {
                portrait.changed_layers(std::iter::once(p.layer));
            }
            bytes += data.iter().map(|level| level.len() as u64).sum::<u64>();
            art.averages.insert(p.layer, average(&data[0]));
            self.block_textures.write(&self.queue, p.layer, 1, data);
        }
        bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(n: usize, pixel: impl Fn(usize, usize) -> [u8; 4]) -> Image {
        Image { w: n, h: n, px: (0..n * n).map(|i| pixel(i % n, i / n)).collect() }
    }

    fn layer(target: u16, image: Image) -> Override {
        Override::still(Target::Layer(target), "file/test".into(), image)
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
        let large = |items: &[Override]| selected(items.iter(), &mut FxHashSet::default()).1;
        let big = |t| layer(t, image(32, |_, _| [1, 2, 3, 255]));
        assert!(large(&[]).is_empty());
        assert!(large(&[stone()]).is_empty());
        assert_eq!(large(&[stone(), big(tex::DIRT)]), [tex::DIRT]);
        assert!(large(&[stone(), big(tex::STONE)]).is_empty());
        let mob = Override { target: Target::Entity(0), ..layer(0, image(64, |_, _| [0; 4])) };
        assert!(large(&[mob]).is_empty());

        let mut paints = [image(16, |_, _| [0, 0, 0, 255]), image(16, |_, _| [128, 192, 255, 255])];
        assert!(!changes_shadow(tex::LEAVES, &paints));
        paints[1].px[15][3] = 0;
        assert!(changes_shadow(tex::LEAVES, &paints));
        assert!(!changes_shadow(tex::item_layer(1), &paints));
    }

    #[test]
    fn a_packs_sprite_gives_its_sides_and_average() {
        // One solid texel of a 32 × 32 sprite: four side faces on it.
        let dot = image(32, |x, y| if (x, y) == (20, 7) { [255, 0, 0, 255] } else { [0; 4] });
        let mut art = layer(tex::STONE, dot.clone());
        let mask = sprite_mask(&art);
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
        let layout = voxelcraft::resource_pack::animation::Layout {
            w: 32,
            h: 32,
            per_row: 1,
            frames: vec![(0, 1), (1, 1)],
            interpolate: false,
        };
        art.animation = Some(voxelcraft::resource_pack::textures::Animation {
            frames: vec![dot.clone(), other.clone()],
            ticker: Ticker::new(&layout),
        });
        art.coverage = crate::mesh::material::Coverage::Blend;
        let mask = sprite_mask(&art);
        assert_eq!(mask.coverage, art.coverage);
        super::super::hand::extrude(&mask, |_, _| n += 1);
        assert_eq!(n, 2 + 8);
        let rgba: Vec<u8> = dot.px.concat();
        assert_eq!(average(&rgba), [1.0, 0.0, 0.0]);
        assert_eq!(average(&other.px.concat()), [0.0, 1.0, 0.0]);
    }

    #[test]
    fn reduced_cutouts_keep_the_source_material_for_items_and_grass_tints() {
        use crate::mesh::material::Coverage;
        let sheet = image(64, |x, y| [95, 95, 95, if x % 2 == 0 && y % 2 == 0 { 255 } else { 0 }]);
        let mut art = layer(tex::GRASS_TOP, sheet.layer_sized());
        assert_eq!(Coverage::pixels(&art.image.px), Coverage::Blend);
        art.coverage = Coverage::pixels(&sheet.px);
        assert_eq!(sprite_mask(&art).coverage, Coverage::Cutout);
        let items =
            grass_item_overrides(&[art], voxelcraft::content::grass_items::default_colour(), |_| unreachable!());
        assert_eq!(sprite_mask(&items[0]).coverage, Coverage::Cutout);
    }

    #[test]
    fn shadows_follow_threshold_crossings_including_between_mip_levels() {
        let levels = |a, b| vec![[0u8, 0, 0, a].repeat(4), vec![0, 0, 0, b]];
        let mut alpha = ShadowAlpha::new(&levels(255, 255));
        assert!(!alpha.update(&levels(128, 160), 4));
        assert!(alpha.update(&levels(127, 160), 4));
        assert!(!alpha.update(&levels(127, 160), 4));
        // The full-size pixel still fails and the smaller mip still
        // passes. The threshold along the blend between them moved.
        assert!(alpha.update(&levels(100, 160), 4));
        assert!(!alpha.update(&levels(100, 130), 0));
        assert!(alpha.update(&levels(145, 130), 0));
        assert!(!alpha.update(&levels(255, 175), 4));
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
        use crate::mesh::material::Coverage;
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
        assert_eq!(textures::layer_mips(tex::STONE, Some((&flat, Coverage::Opaque)), 32)[0].len(), 32 * 32 * 4);
        let art: Vec<[u8; 4]> = (0..1024u32).map(|i| [(i % 251) as u8, (i / 4) as u8, 3, 255]).collect();
        let mips = textures::layer_mips(tex::STONE, Some((&art, Coverage::Opaque)), 32);
        assert_eq!(mips[0], art.concat());
        assert_eq!(mips.len(), 6);
        // Art larger than the array can't be written: the game's shows.
        assert_eq!(textures::layer_mips(tex::STONE, Some((&art, Coverage::Opaque)), 16), small);
        assert_eq!(textures::page_mips(tex::STONE, 1, 16).len(), 5);
    }
}
