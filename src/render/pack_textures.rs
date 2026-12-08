//! v1.6 Track 4 (DEF-05): resource packs' textures on the GPU. v1.7 Track
//! 4 adds their animations, played on the layers they replace each tick
//! as Java's `TextureAtlas.cycleAnimationFrames` draws them into the
//! atlas (`SpriteContents.AnimationState`), and their high-resolution
//! copies on the 32 × 32 page, which the UI draws in place of the
//! layers.

use std::time::{Duration, Instant};

use voxelcraft::resource_pack::animation::{Draw, Ticker, mix};
use voxelcraft::resource_pack::textures::{Override, Target};

use super::textures;
use super::ui::UiVertex;
use crate::world::block::tex;

/// A game tick.
const TICK: Duration = Duration::from_millis(50);

/// One animated target: each distinct frame's mip levels and the ticker.
struct Playing {
    target: Target,
    frames: Vec<Vec<Vec<u8>>>,
    ticker: Ticker,
}

/// The packs' animations and the UI's layer remap.
#[derive(Default)]
pub(super) struct PackArt {
    playing: Vec<Playing>,
    /// When the animations last ticked.
    clock: Option<Instant>,
    /// Per layer below `tex::BIG_BASE`, the 32 × 32 page layer the UI draws
    /// instead (0: none). Empty when no pack has a high-resolution texture.
    remap: Vec<u16>,
    /// The UI vertices with their layers remapped.
    scratch: Vec<UiVertex>,
}

/// Every mip level of `target` showing `pixels`, or the game's own art.
fn mips(target: Target, pixels: Option<&[[u8; 4]]>) -> Vec<Vec<u8>> {
    match target {
        Target::Layer(layer) => textures::layer_mips(layer, pixels),
        Target::Big { page, .. } => textures::big_layer_mips(page, pixels),
        Target::Entity(_) => Vec::new(),
    }
}

impl super::Renderer {
    /// v1.6 Track 4 (DEF-05): the resource packs' textures from now on:
    /// each replaced layer (block or item icon, with its mipmaps built as
    /// the game's are) and mob atlas texture is written, and the ones an
    /// earlier apply replaced that no pack replaces now get the game's art
    /// back. v1.7 Track 4: animated textures start playing from their
    /// first frame, and high-resolution copies go to the 32 × 32 page.
    pub fn set_pack_textures(&mut self, overrides: &[Override]) {
        let mut now: Vec<Target> = Vec::with_capacity(overrides.len());
        let mut playing = Vec::new();
        let mut remap = Vec::new();
        for o in overrides {
            if now.contains(&o.target) {
                continue;
            }
            now.push(o.target);
            match o.target {
                Target::Entity(t) => self.set_mob_texture(t, Some(&o.image.px)),
                target => {
                    let first = mips(target, Some(&o.image.px));
                    self.write_mips(target, &first);
                    if let Some(a) = &o.animation {
                        let frames = a.frames.iter().map(|f| mips(target, Some(&f.px))).collect();
                        playing.push(Playing { target, frames, ticker: a.ticker.clone() });
                    }
                }
            }
            if let Target::Big { page, layer } = o.target
                && layer < tex::BIG_BASE
            {
                remap.resize(usize::from(tex::BIG_BASE), 0);
                remap[usize::from(layer)] = tex::big_layer(page);
            }
        }
        // A 32 × 32 page is one GPU slot whichever layer it stands in for:
        // a page reused for another sprite keeps its new upload.
        let slot = |t: &Target| match *t {
            Target::Big { page, .. } => Target::Big { page, layer: 0 },
            t => t,
        };
        for old in std::mem::take(&mut self.pack_textures) {
            if !now.iter().any(|n| slot(n) == slot(&old)) {
                match old {
                    Target::Entity(t) => self.set_mob_texture(t, None),
                    target => self.write_mips(target, &mips(target, None)),
                }
            }
        }
        self.pack_textures = now;
        self.pack_art.playing = playing;
        self.pack_art.remap = remap;
        self.pack_art.clock = None;
    }

    /// v1.7 Track 4: advances the packs' animations by one tick when at
    /// least one game tick (50 ms) passed since the last, as Java's
    /// `Minecraft.runTick` calls `TextureManager.tick` once a frame that
    /// ran any ticks, and draws the frames that changed.
    pub(super) fn tick_pack_animations(&mut self, now: Instant) {
        if self.pack_art.playing.is_empty() {
            return;
        }
        let clock = *self.pack_art.clock.get_or_insert(now);
        let due = now.saturating_duration_since(clock);
        if due < TICK {
            return;
        }
        // Whole ticks only, so the pace stays 20 a second; a long stall
        // doesn't replay the ticks it missed.
        let ticks = (due.as_millis() / TICK.as_millis()).min(10) as u32;
        self.pack_art.clock = Some(if ticks == 10 { now } else { clock + TICK * ticks });
        let mut writes = Vec::new();
        for p in &mut self.pack_art.playing {
            p.ticker.tick();
            match p.ticker.draw() {
                Some(Draw::Frame(i)) => writes.push((p.target, p.frames[i].clone())),
                // Two equal frames blend to themselves: nothing changes.
                Some(Draw::Blend { a, b, .. }) if a == b => {}
                Some(Draw::Blend { a, b, thousandths }) => writes.push((
                    p.target,
                    p.frames[a].iter().zip(&p.frames[b]).map(|(x, y)| mix(x, y, thousandths)).collect(),
                )),
                None => {}
            }
        }
        for (target, data) in writes {
            self.write_mips(target, &data);
        }
    }

    /// Writes `mips` (every level, as [`mips`] builds them) to a block or
    /// item icon layer or a 32 × 32 page layer.
    fn write_mips(&self, target: Target, mips: &[Vec<u8>]) {
        let blocks = &self.block_textures;
        let (texture, z, size) = match target {
            Target::Layer(layer) => match tex::item_index(layer) {
                Some(index) if u32::from(index) < textures::item_layers() => {
                    (&blocks.item_texture, u32::from(index), textures::SIZE as u32)
                }
                Some(_) => return,
                None if u32::from(layer) < tex::COUNT => {
                    let Some(t) = blocks.page_textures.get((u32::from(layer) / blocks.page_layers) as usize) else {
                        return;
                    };
                    (t, u32::from(layer) % blocks.page_layers, textures::SIZE as u32)
                }
                None => return,
            },
            Target::Big { page, .. } if u32::from(page) < voxelcraft::content::big_art::LAYERS => {
                (&blocks.big_texture, u32::from(page), voxelcraft::content::big_art::SIZE as u32)
            }
            _ => return,
        };
        for (level, data) in mips.iter().enumerate() {
            let s = size >> level;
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

    /// Writes the UI's vertices to its buffer; v1.7 Track 4: with the
    /// layers a pack gave a high-resolution texture drawn from the 32 × 32
    /// page.
    pub(super) fn write_ui(&mut self, ui: &[UiVertex]) {
        if self.pack_art.remap.is_empty() {
            self.queue.write_buffer(&self.ui_buf, 0, bytemuck::cast_slice(ui));
            return;
        }
        let mut scratch = std::mem::take(&mut self.pack_art.scratch);
        scratch.clear();
        scratch.extend(ui.iter().map(|v| remap_vertex(&self.pack_art.remap, *v)));
        self.queue.write_buffer(&self.ui_buf, 0, bytemuck::cast_slice(&scratch));
        self.pack_art.scratch = scratch;
    }
}

/// `v` with its layer moved to the 32 × 32 page when `remap` names one.
fn remap_vertex(remap: &[u16], mut v: UiVertex) -> UiVertex {
    if v.layer >= 0.0 {
        let layer = (v.layer + 0.5) as usize;
        if let Some(&to) = remap.get(layer)
            && to != 0
        {
            v.layer = f32::from(to);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_layers_move_to_the_page_only_where_remapped() {
        let mut remap = vec![0u16; usize::from(tex::BIG_BASE)];
        remap[usize::from(tex::STONE)] = tex::big_layer(42);
        let v = |layer: f32| UiVertex { pos: [0.0; 2], uv: [0.0; 2], layer, color: [1.0; 4] };
        assert_eq!(remap_vertex(&remap, v(f32::from(tex::STONE))).layer, f32::from(tex::big_layer(42)));
        assert_eq!(remap_vertex(&remap, v(f32::from(tex::DIRT))).layer, f32::from(tex::DIRT));
        // Text, flat colour and images keep their negative layers.
        assert_eq!(remap_vertex(&remap, v(super::super::ui::GLYPH)).layer, super::super::ui::GLYPH);
        assert_eq!(remap_vertex(&remap, v(f32::from(tex::big_layer(3)))).layer, f32::from(tex::big_layer(3)));
    }
}
