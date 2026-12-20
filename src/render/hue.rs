//! The colour of nearby block light, for `hue.wgsl`.
//!
//! Light levels are the world's and stay as they are. This works out what
//! colour the light in each cell has: every lamp's colour spreads by the
//! rules of the light engine, so a wall stops it, and where two lamps meet
//! their light adds up. Each view keeps the result in a volume round its
//! eye, one texel a block.
//!
//! A cell's texel is its position modulo [`SPAN`], so a moving eye only
//! replaces the bricks that come into range. One worker thread solves them,
//! nearest first. The render thread compares section pointers and uploads
//! finished bricks, and never visits the cells.

use std::sync::{Arc, LazyLock};

use crossbeam_channel::{Receiver, Sender, unbounded};
use glam::{DVec3, IVec3, Vec3};
use rustc_hash::FxHashMap;
use voxelcraft::atmosphere::linear;

use super::{FrameParams, Globals, Renderer, submission::Uploads};
use crate::item::Item;
use crate::world::World;
use crate::world::block::{Block, STATE_CAPACITY};
use crate::world::chunk::{CHUNK_SIZE_I, ChunkData, index};

/// Blocks along a brick, the unit that is solved and uploaded.
const BRICK: i32 = 16;
/// Bricks along each axis of the volume.
const BRICKS: i32 = 6;
/// Blocks along each axis. `hue.wgsl` has the same number.
const SPAN: i32 = BRICK * BRICKS;
/// How far the eye strays from the volume's centre before it moves.
const SLACK: f64 = 10.0;
/// The farthest cell a level 15 lamp lights.
const REACH: i32 = 14;
/// Jobs a view may have waiting, which bounds a frame's uploads.
const JOBS: usize = 2;

/// Units per light level in a lane of [`Light`].
const UNITS: u8 = 10;
/// Units kept below level 0 for the weaker parts of a lamp's colour.
const FLOOR: u8 = 40;
/// The light left one level lower: about what Java's curve leaves, in
/// linear light.
const DECAY: f32 = 0.6;
/// Steps after which every lane has run out. Blocks this far round a brick
/// decide all of its colours.
const MARGIN: i32 = (15 * UNITS as i32 + FLOOR as i32) / UNITS as i32;

/// The colours a lamp's light is split into, one lane each. The strongest
/// lamp wins a lane, as it wins the light level, and the lanes are added up
/// at the end. A lamp uses three, and a warm and a cool one share only the
/// white, so their light comes out close to its true sum.
const HUES: [[f32; 3]; 7] =
    [[1., 1., 1.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.], [1., 1., 0.], [0., 1., 1.], [1., 0., 1.]];
/// How much of each of [`HUES`] a cell has, as a logarithm, so that a step
/// subtracts the same from each and the hue holds. The light level is last.
type Light = [u8; 8];
const LEVEL: usize = HUES.len();
const DARK: Light = [0; 8];

const TEXELS: usize = (BRICK * BRICK * BRICK) as usize * 4;
type Texels = Box<[u8; TEXELS]>;
static BLANK: [u8; TEXELS] = [0; TEXELS];

/// Lamp colours by a word in the block's name, as their light looks on a
/// white wall (sRGB). The first match counts, and the rest burn like a torch.
const COLORS: [(&str, u32); 31] = [
    ("soul", 0x86E2EE),
    ("sea lantern", 0xD0F3F2),
    ("conduit", 0xC6F0F4),
    ("sculk", 0x8CDDE4),
    ("copper torch", 0xBDEFC4),
    ("copper wall torch", 0xBDEFC4),
    ("copper lantern", 0xBDEFC4),
    ("redstone lamp", 0xFFCC98),
    ("redstone", 0xFF9A86),
    ("lava", 0xFFBA84),
    ("magma", 0xFFB07C),
    ("firefly", 0xE8F2A4),
    ("fire", 0xFFC88C),
    ("glowstone", 0xFFE09C),
    ("shroomlight", 0xFFC8A0),
    ("ochre", 0xFFE4A6),
    ("verdant", 0xCDF4BC),
    ("pearlescent", 0xEFD4F4),
    ("crying obsidian", 0xD2B0FF),
    ("nether portal", 0xD2B0FF),
    ("respawn anchor", 0xD2B0FF),
    ("dragon egg", 0xD2B0FF),
    ("enchanting", 0xDCCBFF),
    ("end portal", 0xB9C6F5),
    ("end gateway", 0xB9C6F5),
    ("end rod", 0xF4F1FF),
    ("beacon", 0xF1F6FF),
    ("amethyst", 0xD6BCFF),
    ("glow lichen", 0xB6E8D0),
    ("sea pickle", 0xC2EDB4),
    ("ice crystal", 0xCBE7FF),
];
const TORCH: u32 = 0xFFDB9E;
const ENDER_CHEST: u32 = 0xA6E2D4;

fn rgb(hex: u32) -> [f32; 3] {
    let [_, r, g, b] = hex.to_be_bytes();
    linear([r, g, b].map(|v| f32::from(v) / 255.0))
}

/// The colour of a block's light, linear, its brightest channel 1.
fn color(block: Block) -> [f32; 3] {
    use crate::color::DyeColor;
    use crate::world::{colour_blocks::candle, trial};
    let block = block.canonical();
    let dye = candle::decode(block.0).map(|c| c.colour).or_else(|| candle::decode_cake(block.0).map(|c| c.0));
    let ominous = trial::spawner(block).is_some_and(|s| s.1) || trial::vault(block).is_some_and(|v| v.2);
    let name = block.name();
    let [r, g, b] = match dye.filter(|&c| c > 0) {
        // A flame behind coloured wax: half of each.
        Some(i) => {
            let wax = linear(DyeColor::ALL[usize::from(i) - 1].rgb().map(|v| f32::from(v) / 255.0));
            let top = wax.into_iter().fold(0.05, f32::max);
            let flame = rgb(TORCH);
            std::array::from_fn(|c| 0.5 * flame[c] + 0.5 * wax[c] / top)
        }
        None if ominous => rgb(COLORS[0].1),
        None if name == "ender chest" => rgb(ENDER_CHEST),
        None => rgb(COLORS.iter().find(|(word, _)| name.contains(word)).map_or(TORCH, |c| c.1)),
    };
    let top = r.max(g).max(b);
    [r / top, g / top, b / top]
}

/// A colour in [`HUES`]: its white, what two channels share over that and
/// what is left of one.
fn split(c: [f32; 3]) -> [f32; HUES.len()] {
    let white = c[0].min(c[1]).min(c[2]);
    let [r, g, b] = c.map(|v| v - white);
    let (yellow, cyan, magenta) = (r.min(g), g.min(b), b.min(r));
    [white, r - yellow - magenta, g - yellow - cyan, b - cyan - magenta, yellow, cyan, magenta]
}

/// The light a block's own cell starts with.
fn seed(block: Block) -> Light {
    let level = block.emission();
    if level == 0 {
        return DARK;
    }
    let full = level * UNITS;
    let mut light = [full; 8];
    for (lane, part) in light.iter_mut().zip(split(color(block))) {
        let below = f32::from(UNITS) * part.max(1e-4).ln() / DECAY.ln();
        // The weakest parts are a trace either way.
        *lane = if part < 0.07 { 0 } else { full + FLOOR - below.round().min(f32::from(FLOOR)) as u8 };
    }
    light
}

static SEEDS: LazyLock<Box<[Light]>> = LazyLock::new(|| (0..STATE_CAPACITY as u16).map(|id| seed(Block(id))).collect());

/// What is left of a lane `i` units under the strongest.
static FADE: LazyLock<[f32; 256]> = LazyLock::new(|| std::array::from_fn(|i| DECAY.powf(i as f32 / f32::from(UNITS))));

/// Alpha of a lamp's own cell, for a solid lamp and for one light passes.
/// They filter like 0 and 255, and tell the shader that a surface in the
/// cell gives its own light.
const LAMP: [u8; 2] = [1, 254];

/// A cell's hue with its brightest channel at 1, and alpha for known. Dark
/// and solid cells are all zero, so filtering passes over them.
fn texel(light: &Light) -> [u8; 4] {
    if light[LEVEL] == 0 {
        return [0; 4];
    }
    let lanes = &light[..LEVEL];
    let top = lanes.iter().fold(0, |a, &b| a.max(b));
    let mut sum = [0.0f32; 3];
    for (&lane, hue) in lanes.iter().zip(&HUES).filter(|l| *l.0 > 0) {
        let part = FADE[usize::from(top - lane)];
        sum = std::array::from_fn(|c| sum[c] + part * hue[c]);
    }
    let scale = 255.0 / sum[0].max(sum[1]).max(sum[2]);
    let [r, g, b] = sum.map(|v| (v * scale).round() as u8);
    [r, g, b, 255]
}

type Sections = FxHashMap<IVec3, Arc<ChunkData>>;

/// A box of bricks to solve, with the blocks that decide it.
struct Job {
    view: usize,
    lease: u64,
    /// The box's first brick and how many it has along each axis.
    lo: IVec3,
    size: IVec3,
    sections: Sections,
}

struct Solved {
    view: usize,
    lease: u64,
    /// `None` for a brick without any light.
    bricks: Vec<(IVec3, Option<Texels>)>,
}

/// The worker's arrays, kept between jobs.
#[derive(Default)]
struct Scratch {
    blocks: Vec<Block>,
    light: Vec<Light>,
    queued: Vec<bool>,
    levels: [Vec<u32>; 16],
}

/// The sections that overlap the cells `lo..hi`.
fn sections_of(lo: IVec3, hi: IVec3) -> impl Iterator<Item = IVec3> {
    cells(lo >> 5, ((hi - 1) >> 5) + 1)
}

fn cells(lo: IVec3, hi: IVec3) -> impl Iterator<Item = IVec3> {
    (lo.z..hi.z).flat_map(move |z| (lo.y..hi.y).flat_map(move |y| (lo.x..hi.x).map(move |x| IVec3::new(x, y, z))))
}

impl Job {
    fn solve(&self, scratch: &mut Scratch) -> Solved {
        // One layer of rock round the blocks keeps the flood in the arrays.
        let pad = MARGIN + 1;
        let base = self.lo * BRICK - pad;
        let dims = self.size * BRICK + 2 * pad;
        let at = |p: IVec3| (p.x + dims.x * (p.z + dims.z * p.y)) as usize;
        let volume = (dims.x * dims.y * dims.z) as usize;
        let Scratch { blocks, light, queued, levels } = scratch;
        blocks.clear();
        blocks.resize(volume, Block::STONE);
        light.clear();
        light.resize(volume, DARK);
        queued.clear();
        queued.resize(volume, false);
        let (inner_lo, inner_hi) = (base + 1, base + dims - 1);
        for pos in sections_of(inner_lo, inner_hi) {
            let Some(data) = self.sections.get(&pos) else { continue };
            let origin = pos * CHUNK_SIZE_I;
            let lo = inner_lo.max(origin);
            let hi = inner_hi.min(origin + CHUNK_SIZE_I);
            let n = (hi.x - lo.x) as usize;
            for y in lo.y..hi.y {
                for z in lo.z..hi.z {
                    let from = (IVec3::new(lo.x, y, z) - origin).as_usizevec3();
                    let to = at(IVec3::new(lo.x, y, z) - base);
                    data.copy_row(index(from.x, from.y, from.z), &mut blocks[to..to + n]);
                }
            }
        }
        let seeds = &*SEEDS;
        for (i, b) in blocks.iter().enumerate() {
            if b.emission() > 0 {
                light[i] = seeds[usize::from(b.0)];
                queued[i] = true;
                levels[usize::from(b.emission())].push(i as u32);
            }
        }

        // Brightest first, so one lamp settles a cell in one visit. A dimmer
        // lamp that raises a lane sends the cell back to its own level.
        let steps = [1, -1, dims.x * dims.z, -dims.x * dims.z, dims.x, -dims.x];
        let mut level = levels.len() - 1;
        while level > 0 {
            let Some(i) = levels[level].pop() else {
                level -= 1;
                continue;
            };
            let i = i as usize;
            queued[i] = false;
            let here = light[i];
            for (face, step) in steps.into_iter().enumerate() {
                let n = (i as i32 + step) as usize;
                let Some(cost) = blocks[i].light_step(blocks[n], face) else { continue };
                let cost = cost * UNITS;
                if here[LEVEL] <= cost {
                    continue;
                }
                let old = light[n];
                let new: Light = std::array::from_fn(|c| old[c].max(here[c].saturating_sub(cost)));
                if new != old {
                    light[n] = new;
                    if !queued[n] {
                        queued[n] = true;
                        let its = usize::from(new[LEVEL] / UNITS);
                        levels[its].push(n as u32);
                        level = level.max(its);
                    }
                }
            }
        }

        let brick = |brick: IVec3| {
            let origin = brick * BRICK - base;
            let mut texels: Texels = vec![0; TEXELS].into_boxed_slice().try_into().unwrap();
            let mut lit = false;
            for (p, out) in cells(IVec3::ZERO, IVec3::splat(BRICK)).zip(texels.as_chunks_mut::<4>().0) {
                let i = at(origin + p);
                if blocks[i].light_opacity() < 15 {
                    *out = texel(&light[i]);
                }
                if blocks[i].emission() > 0 {
                    out[3] = LAMP[usize::from(out[3] != 0)];
                }
                lit |= out[3] != 0;
            }
            (brick, lit.then_some(texels))
        };
        let bricks = cells(self.lo, self.lo + self.size).map(brick).collect();
        Solved { view: self.view, lease: self.lease, bricks }
    }
}

/// Which bricks a view's volume holds and which of them are out of date.
struct Field {
    /// The volume's first brick, once it has a place.
    origin: Option<IVec3>,
    /// The blocks the bricks were last marked from. Holding these makes the
    /// world copy a section before it edits it, so a pointer names one state.
    known: Sections,
    /// The first and last sections that decide the volume's colours.
    range: Option<(IVec3, IVec3)>,
    stale: Vec<bool>,
    /// Bricks whose texels aren't all zero.
    shown: Vec<IVec3>,
    waiting: usize,
}

/// Where a brick sits in the wrapped volume.
fn slot(brick: IVec3) -> IVec3 {
    brick.rem_euclid(IVec3::splat(BRICKS))
}

fn place(brick: IVec3) -> usize {
    let s = slot(brick);
    (s.x + BRICKS * (s.y + BRICKS * s.z)) as usize
}

/// The volume's first brick for an eye, given the one it has.
fn origin_for(eye: DVec3, old: Option<IVec3>) -> IVec3 {
    let axis = |eye: f64, old: Option<i32>| match old {
        Some(o) if (eye - f64::from((o + BRICKS / 2) * BRICK)).abs() <= SLACK => o,
        _ => (eye / f64::from(BRICK)).round() as i32 - BRICKS / 2,
    };
    IVec3::new(axis(eye.x, old.map(|o| o.x)), axis(eye.y, old.map(|o| o.y)), axis(eye.z, old.map(|o| o.z)))
}

/// Whether changing `old` to `new` at `p` can change a colour. In the dark
/// only a lamp does.
fn recolors(world: &World, p: IVec3, old: Block, new: Block) -> bool {
    let seeds = &*SEEDS;
    if seeds[usize::from(old.0)] != seeds[usize::from(new.0)] {
        return true;
    }
    let shaped = old.uses_shape_for_light_occlusion() || new.uses_shape_for_light_occlusion();
    (shaped || old.light_opacity() != new.light_opacity())
        && [IVec3::ZERO, IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z]
            .iter()
            .any(|&d| world.block_light(p + d) > 0)
}

impl Field {
    fn new() -> Self {
        let stale = vec![false; (BRICKS * BRICKS * BRICKS) as usize];
        Self { origin: None, known: Sections::default(), range: None, stale, shown: Vec::new(), waiting: 0 }
    }

    /// Marks the bricks that light from the cells `lo..=hi` can reach.
    fn mark(&mut self, lo: IVec3, hi: IVec3) {
        let Some(origin) = self.origin else { return };
        let brick = IVec3::splat(BRICK);
        let lo = (lo - REACH).div_euclid(brick).max(origin);
        let hi = ((hi + REACH).div_euclid(brick) + 1).min(origin + BRICKS);
        for brick in cells(lo, hi) {
            self.stale[place(brick)] = true;
        }
    }

    /// Follows the eye and the world's edits. Returns the bricks that left
    /// the volume with light in them, whose texels have to be cleared.
    fn follow(&mut self, eye: DVec3, world: &World) -> Vec<IVec3> {
        let origin = origin_for(eye, self.origin);
        let mut left = Vec::new();
        if self.origin != Some(origin) {
            let held = |o: IVec3, b: IVec3| b.cmpge(o).all() && b.cmplt(o + BRICKS).all();
            for brick in cells(origin, origin + BRICKS) {
                if self.origin.is_none_or(|old| !held(old, brick)) {
                    self.stale[place(brick)] = true;
                }
            }
            self.shown.retain(|&brick| {
                let stays = held(origin, brick);
                if !stays {
                    left.push(brick);
                }
                stays
            });
            self.origin = Some(origin);
        }
        let (lo, hi) = (origin * BRICK - MARGIN, (origin + BRICKS) * BRICK + MARGIN);
        let range = (lo >> 5, (hi - 1) >> 5);
        let old = self.range.replace(range);
        let within = |(first, last): (IVec3, IVec3), p: IVec3| p.cmpge(first).all() && p.cmple(last).all();
        if old != Some(range) {
            self.known.retain(|&p, _| within(range, p));
        }
        for pos in sections_of(lo, hi) {
            if old.is_some_and(|old| within(old, pos)) {
                self.section(pos, world);
            } else if let Some(data) = world.section_blocks(pos) {
                // Only the bricks that have just come in are near it, and
                // those are stale already.
                self.known.insert(pos, data.clone());
            }
        }
        left
    }

    /// Marks what an edit to a section, or its arrival, can recolour.
    fn section(&mut self, pos: IVec3, world: &World) {
        let Some(data) = world.section_blocks(pos) else {
            self.known.remove(&pos);
            return;
        };
        let old = match self.known.get(&pos) {
            Some(old) if Arc::ptr_eq(old, data) => return,
            _ => self.known.insert(pos, data.clone()),
        };
        let origin = pos * CHUNK_SIZE_I;
        let Some(old) = old else {
            // An unloaded section counts as rock.
            if data.uniform().is_none_or(|b| b.light_opacity() < 15 || b.emission() > 0) {
                self.mark(origin, origin + CHUNK_SIZE_I - 1);
            }
            return;
        };
        let Some(edits) = ChunkData::diff(&old, data, 512) else {
            self.mark(origin, origin + CHUNK_SIZE_I - 1);
            return;
        };
        for (i, new) in edits {
            let i = i32::from(i);
            let local = IVec3::new(i & 31, i >> 10, (i >> 5) & 31);
            let was = old.get(local.x as usize, local.y as usize, local.z as usize);
            if recolors(world, origin + local, was, new) {
                self.mark(origin + local, origin + local);
            }
        }
    }

    /// The stale bricks nearest the eye, up to three along each axis.
    fn job(&mut self, eye: DVec3) -> Option<Job> {
        let origin = self.origin.filter(|_| self.waiting < JOBS)?;
        let all = || cells(origin, origin + BRICKS);
        let here = (eye / f64::from(BRICK)).floor().as_ivec3();
        let near = all().filter(|&b| self.stale[place(b)]).min_by_key(|&b| (b - here).length_squared())?;
        let around = |b: &IVec3| self.stale[place(*b)] && (*b - near).abs().max_element() <= 1;
        let (lo, hi) = all().filter(around).fold((near, near), |(lo, hi), b| (lo.min(b), hi.max(b)));
        for brick in cells(lo, hi + 1) {
            self.stale[place(brick)] = false;
        }
        self.waiting += 1;
        let sections = sections_of(lo * BRICK - MARGIN, (hi + 1) * BRICK + MARGIN)
            .filter_map(|p| Some((p, self.known.get(&p)?.clone())))
            .collect();
        Some(Job { view: 0, lease: 0, lo, size: hi + 1 - lo, sections })
    }

    /// What a finished job changes: its bricks that are still in the
    /// volume, less those that were and stay dark.
    fn accept(&mut self, bricks: Vec<(IVec3, Option<Texels>)>) -> Vec<(IVec3, Option<Texels>)> {
        self.waiting -= 1;
        let Some(origin) = self.origin else { return Vec::new() };
        bricks
            .into_iter()
            .filter(|(brick, texels)| {
                if !(brick.cmpge(origin).all() && brick.cmplt(origin + BRICKS).all()) {
                    return false;
                }
                let was = self.shown.iter().position(|b| b == brick);
                match (was, texels) {
                    (None, None) => return false,
                    (None, Some(_)) => self.shown.push(*brick),
                    (Some(i), None) => drop(self.shown.swap_remove(i)),
                    (Some(_), Some(_)) => {}
                }
                true
            })
            .collect()
    }
}

struct View {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    field: Field,
    /// Tells this volume's jobs from those of one dropped before it.
    lease: u64,
}

/// The volume's texture has a border that repeats the far side, so a
/// clamped sampler can filter across the wrap. These are the parts of a
/// brick along one axis: the first texel, the first cell and how many.
fn parts(slot: i32) -> impl Iterator<Item = [u32; 3]> + Clone {
    let body = Some([1 + (slot * BRICK) as u32, 0, BRICK as u32]);
    let after = (slot == 0).then_some([SPAN as u32 + 1, 0, 1]);
    let before = (slot == BRICKS - 1).then_some([0, BRICK as u32 - 1, 1]);
    [body, after, before].into_iter().flatten()
}

impl View {
    fn new(device: &wgpu::Device, lease: u64) -> Self {
        let side = SPAN as u32 + 2;
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("block light hue"),
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: side },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        // wgpu clears it before its first use, which is neutral.
        Self { view: texture.create_view(&Default::default()), texture, field: Field::new(), lease }
    }

    fn write(&self, queue: &Uploads, brick: IVec3, texels: &[u8; TEXELS]) {
        let s = slot(brick);
        for [z, from_z, depth] in parts(s.z) {
            for [y, from_y, height] in parts(s.y) {
                for [x, from_x, width] in parts(s.x) {
                    let side = BRICK as u32;
                    queue.write_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: &self.texture,
                            mip_level: 0,
                            origin: wgpu::Origin3d { x, y, z },
                            aspect: wgpu::TextureAspect::All,
                        },
                        texels,
                        wgpu::TexelCopyBufferLayout {
                            offset: u64::from(4 * (from_x + side * (from_y + side * from_z))),
                            bytes_per_row: Some(4 * side),
                            rows_per_image: Some(side),
                        },
                        wgpu::Extent3d { width, height, depth_or_array_layers: depth },
                    );
                }
            }
        }
    }
}

struct Worker {
    jobs: Sender<Job>,
    solved: Receiver<Solved>,
}

impl Worker {
    fn start() -> Option<Self> {
        let (jobs, queue) = unbounded::<Job>();
        let (results, solved) = unbounded();
        let run = move || {
            let mut scratch = Scratch::default();
            for job in queue {
                if results.send(job.solve(&mut scratch)).is_err() {
                    break;
                }
            }
        };
        match std::thread::Builder::new().name("light colour".into()).spawn(run) {
            Ok(_) => Some(Self { jobs, solved }),
            Err(e) => {
                log::warn!("Coloured light is off: cannot start its thread: {e}");
                None
            }
        }
    }
}

/// Every view's volume. They're dropped with the world, so one that has
/// just been made is neutral.
#[derive(Default)]
pub(super) struct Hue {
    views: Vec<View>,
    worker: Option<Worker>,
    failed: bool,
    leases: u64,
}

impl Hue {
    pub fn retain_views(&mut self, count: usize) {
        self.views.truncate(count);
    }

    fn receive(&mut self, queue: &Uploads, solved: Solved) {
        let Some(view) = self.views.get_mut(solved.view).filter(|v| v.lease == solved.lease) else { return };
        for (brick, texels) in view.field.accept(solved.bricks) {
            view.write(queue, brick, texels.as_deref().unwrap_or(&BLANK));
        }
    }

    /// Brings view `slot` up to date. With `finish`, waits for all of it.
    fn update(
        &mut self,
        device: &wgpu::Device,
        queue: &Uploads,
        slot: usize,
        eye: DVec3,
        world: &World,
        finish: bool,
    ) -> Option<wgpu::TextureView> {
        if self.worker.is_none() && !self.failed {
            self.worker = Worker::start();
            self.failed = self.worker.is_none();
        }
        let (jobs, solved) = self.worker.as_ref().map(|w| (w.jobs.clone(), w.solved.clone()))?;
        while self.views.len() <= slot {
            self.leases += 1;
            self.views.push(View::new(device, self.leases));
        }
        for done in solved.try_iter() {
            self.receive(queue, done);
        }
        let view = &mut self.views[slot];
        for brick in view.field.follow(eye, world) {
            // The brick that takes this place hasn't been solved yet.
            view.write(queue, brick, &BLANK);
        }
        loop {
            let view = &mut self.views[slot];
            while let Some(job) = view.field.job(eye) {
                jobs.send(Job { view: slot, lease: view.lease, ..job }).ok()?;
            }
            if !finish || view.field.waiting == 0 {
                break;
            }
            let done = solved.recv().ok()?;
            self.receive(queue, done);
        }
        Some(self.views[slot].view.clone())
    }
}

/// A lit item in the player's hand, for [`FrameParams`]. Its light is drawn
/// and never reaches the world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HeldLight {
    pub at: DVec3,
    /// 1 to 15, as the block would give off.
    level: u8,
    color: [f32; 3],
}

impl HeldLight {
    /// The brighter of the main and off hand's items, for a player whose eye
    /// is at `eye`.
    pub fn carried(eye: DVec3, yaw: f32, left_handed: bool, hands: [Option<Item>; 2]) -> Option<Self> {
        let [main, off] = hands.map(|item| item.map_or((0, [1.0; 3]), item_light));
        let in_off = off.0 > main.0;
        let (level, color) = if in_off { off } else { main };
        if level == 0 {
            return None;
        }
        let side = if in_off == left_handed { 1.0 } else { -1.0 };
        let (sin, cos) = yaw.sin_cos();
        let ahead = Vec3::new(cos, 0.0, sin);
        let offset = ahead * 0.35 + ahead.cross(Vec3::Y) * 0.35 * side - Vec3::Y * 0.35;
        Some(Self { at: eye + offset.as_dvec3(), level, color })
    }

    /// Level and colour in one number a float holds exactly: 4, 7, 7 and 6
    /// bits from the lowest. `hue.wgsl` takes them apart.
    fn code(self) -> f32 {
        let [r, g, b] = self.color;
        let part = |v: f32, top: f32| (v.clamp(0.0, 1.0) * top).round() as u32;
        (u32::from(self.level) | part(r, 127.0) << 4 | part(g, 127.0) << 11 | part(b, 63.0) << 18) as f32
    }
}

/// The light an item gives in the hand: its block's, or that of what it is
/// made of.
fn item_light(item: Item) -> (u8, [f32; 3]) {
    let like = |block: Block, level| (level, color(block));
    match item {
        Item::LAVA_BUCKET => like(Block::LAVA, 15),
        Item::GLOW_BERRIES => like(Block::GLOWSTONE, 8),
        Item::GLOWSTONE_DUST => like(Block::GLOWSTONE, 8),
        Item::BLAZE_ROD => like(Block::LAVA, 8),
        _ => match item.places() {
            Some(block) if block.emission() > 0 => like(block, block.emission()),
            _ => (0, [1.0; 3]),
        },
    }
}

/// `globals.hue` without a held light: where the eye is in the wrapped
/// volume. Occlusion finds the block grid by it too, so every view has it.
pub(super) fn eye(camera: DVec3) -> [f32; 4] {
    let [x, y, z] = camera.to_array().map(|v| v.rem_euclid(f64::from(SPAN)) as f32);
    [x, y, z, 0.0]
}

impl Renderer {
    /// Binds the view's volume and fills in a held light: `globals.hue.w`
    /// and `grade.yzw`, the way to it.
    pub(super) fn prepare_hue(&mut self, slot: usize, p: &FrameParams, globals: &mut Globals, world: Option<&World>) {
        let on = globals.detail[3] > 0.5;
        // A capture shows the finished volume, however fast it was reached.
        let finish = self.capture_pending();
        let volume = world
            .filter(|_| on)
            .and_then(|world| self.hue.update(&self.device, &self.queue, slot, p.camera, world, finish));
        if volume.is_none() {
            self.hue.retain_views(slot);
        }
        self.views.set_hue(&self.device, volume.as_ref());
        if !on {
            return;
        }
        globals.hue[3] = p.held_light.map_or(0.0, HeldLight::code);
        if let Some(held) = p.held_light {
            globals.grade[1..].copy_from_slice(&(held.at - p.camera).as_vec3().to_array());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(name: &str) -> Block {
        Block::from_name(name).unwrap_or_else(|| panic!("{name}"))
    }

    /// One section of air holding these blocks.
    fn room(blocks: &[(IVec3, Block)]) -> Sections {
        let mut data = ChunkData::Uniform(Block::AIR);
        for &(p, b) in blocks {
            data.set(p.x as usize, p.y as usize, p.z as usize, b);
        }
        Sections::from_iter([(IVec3::ZERO, Arc::new(data))])
    }

    fn solve(sections: &Sections, lo: IVec3, size: IVec3) -> FxHashMap<IVec3, [u8; 4]> {
        let job = Job { view: 0, lease: 0, lo, size, sections: sections.clone() };
        let mut out = FxHashMap::default();
        for (brick, texels) in job.solve(&mut Scratch::default()).bricks {
            let texels = texels.map_or(vec![BLACK; TEXELS / 4], |t| t.as_chunks::<4>().0.to_vec());
            out.extend(cells(brick * BRICK, (brick + 1) * BRICK).zip(texels));
        }
        out
    }

    /// The whole section at `IVec3::ZERO`.
    fn section(blocks: &[(IVec3, Block)]) -> FxHashMap<IVec3, [u8; 4]> {
        solve(&room(blocks), IVec3::ZERO, IVec3::splat(2))
    }

    fn wall(x: i32) -> Vec<(IVec3, Block)> {
        cells(IVec3::new(x, 0, 0), IVec3::new(x + 1, 32, 32)).map(|p| (p, Block::STONE)).collect()
    }

    const BLACK: [u8; 4] = [0; 4];
    const WARM: IVec3 = IVec3::new(10, 16, 16);
    const COLD: IVec3 = IVec3::new(20, 16, 16);

    #[test]
    fn every_lamp_has_a_colour_and_its_names_still_exist() {
        let mut seen = [false; COLORS.len()];
        for b in (0..STATE_CAPACITY as u16).map(Block) {
            let light = seed(b);
            assert_eq!(light[LEVEL], b.emission() * UNITS, "{}", b.name());
            if b.emission() == 0 {
                continue;
            }
            for (texel, channel) in texel(&light).into_iter().zip(color(b)) {
                assert!((f32::from(texel) / 255.0 - channel).abs() < 0.07, "{}", b.name());
            }
            if let Some(i) = COLORS.iter().position(|(word, _)| b.name().contains(word)) {
                seen[i] = true;
            }
        }
        for ((word, _), seen) in COLORS.iter().zip(seen) {
            assert!(seen, "no lamp is called {word:?}");
        }
        let warm = |name| {
            let [r, g, b] = color(block(name));
            r > g && g > b
        };
        assert!(warm("torch") && warm("lava") && warm("glowstone") && warm("shroomlight"));
        assert!(!warm("soul torch") && !warm("sea lantern") && !warm("nether portal"));
        let [r, g, b] = color(block("soul lantern"));
        assert!(b > g && g > 2.0 * r);
        // A candle takes its wax's colour, and the plain one is a flame.
        let candle = |colour| color(crate::world::colour_blocks::candle::candle(colour, 1, true, false));
        assert_eq!(candle(0), color(Block::TORCH));
        let blue = candle(1 + crate::color::DyeColor::Blue as u8);
        assert!(blue[2] > blue[0]);
    }

    #[test]
    fn one_lamp_keeps_its_hue_at_every_distance() {
        let soul = block("soul lantern");
        let out = section(&[(WARM, soul)]);
        let own = texel(&seed(soul));
        for (p, t) in out {
            let steps = (p - WARM).abs().element_sum();
            let lit = steps < i32::from(soul.emission());
            let expect = match lit {
                _ if p == WARM => [own[0], own[1], own[2], LAMP[1]],
                true => own,
                false => BLACK,
            };
            assert_eq!(t, expect, "{p}");
        }
    }

    /// Taking the larger of each channel alone would turn a torch and a soul
    /// torch pink between them.
    #[test]
    fn the_light_of_two_lamps_adds_up() {
        let lamps = ["torch", "soul lantern", "sea lantern", "crying obsidian", "lava"].map(block);
        for a in lamps {
            for b in lamps {
                // Both as bright as each other.
                let [x, y] = [a, b].map(|lamp| seed(lamp).map(|v| v.saturating_sub((lamp.emission() - 6) * UNITS)));
                let mixed = texel(&std::array::from_fn(|i| x[i].max(y[i]))).map(f32::from);
                let sum: [f32; 3] = std::array::from_fn(|c| color(a)[c] + color(b)[c]);
                let top = sum[0].max(sum[1]).max(sum[2]);
                for c in 0..3 {
                    assert!(
                        (mixed[c] / 255.0 - sum[c] / top).abs() < 0.16,
                        "{} {} {mixed:?} {sum:?}",
                        a.name(),
                        b.name()
                    );
                }
            }
        }
    }

    #[test]
    fn a_wall_keeps_two_lamps_apart_and_a_door_lets_them_blend() {
        let (torch, soul) = (block("torch"), block("soul lantern"));
        let mut blocks = wall(15);
        blocks.extend([(WARM, torch), (COLD, soul)]);
        let closed = section(&blocks);
        let own = |b| texel(&seed(b));
        for (&p, &t) in closed.iter().filter(|(p, _)| ![&WARM, &COLD].contains(p)) {
            let expect = match p.x {
                15 => BLACK,
                _ if t == BLACK => BLACK,
                ..15 => own(torch),
                _ => own(soul),
            };
            assert_eq!(t, expect, "{p}");
        }
        assert_ne!(closed[&IVec3::new(14, 16, 16)], BLACK);
        assert_ne!(closed[&IVec3::new(16, 16, 16)], BLACK);

        blocks.retain(|&(p, _)| p != IVec3::new(15, 16, 16));
        let open = section(&blocks);
        let door = open[&IVec3::new(15, 16, 16)];
        assert!(door != own(torch) && door != own(soul) && door[3] == 255, "{door:?}");
        // Near each lamp the other has no say.
        assert_eq!(open[&IVec3::new(8, 16, 16)], own(torch));
        assert_eq!(open[&IVec3::new(22, 16, 16)][2], 255);
    }

    #[test]
    fn slabs_stop_light_only_through_their_flat_side() {
        let slab = Block::slab_of(Block::STONE).unwrap();
        let mut blocks: Vec<_> = cells(IVec3::new(0, 10, 0), IVec3::new(32, 11, 32)).map(|p| (p, slab)).collect();
        blocks.push((IVec3::new(16, 12, 16), Block::TORCH));
        let out = section(&blocks);
        assert_ne!(out[&IVec3::new(16, 10, 16)], BLACK);
        assert_eq!(out[&IVec3::new(16, 9, 16)], BLACK);
    }

    /// The shader leaves a lamp's own art alone by the alpha of its cell.
    #[test]
    fn a_lamps_own_cell_is_marked() {
        let out = section(&[(WARM, Block::LAVA), (COLD, Block::GLOWSTONE)]);
        assert_eq!(out[&WARM][3], LAMP[1]);
        assert_eq!(out[&COLD], [0, 0, 0, LAMP[0]]);
        assert_eq!(out.values().filter(|t| LAMP.contains(&t[3])).count(), 2);
        let test = format!("code == {}u || code == {}u", LAMP[0], LAMP[1]);
        assert!(include_str!("shaders/hue.wgsl").contains(&test));
    }

    /// Bricks are solved in boxes of any shape, so a brick must not depend
    /// on what else was in the box.
    #[test]
    fn a_brick_is_the_same_alone_as_in_a_larger_box() {
        let mut blocks = Vec::new();
        let lamps = ["torch", "soul lantern", "sea lantern", "lava", "crying obsidian"].map(block);
        let mut n = 7u32;
        let mut next = |top: u32| {
            n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (n >> 16) % top
        };
        for _ in 0..4000 {
            let p = IVec3::new(next(32) as i32, next(32) as i32, next(32) as i32);
            blocks.push((p, Block::STONE));
        }
        for lamp in lamps.repeat(3) {
            blocks.push((IVec3::new(next(32) as i32, next(32) as i32, next(32) as i32), lamp));
        }
        let room = room(&blocks);
        let whole = solve(&room, IVec3::splat(-1), IVec3::splat(4));
        for brick in cells(IVec3::splat(-1), IVec3::splat(3)) {
            for (p, t) in solve(&room, brick, IVec3::ONE) {
                assert_eq!(whole[&p], t, "{p}");
            }
        }
    }

    #[test]
    fn the_volume_always_reaches_past_the_fade() {
        let shader = include_str!("shaders/hue.wgsl");
        let number = |name: &str| -> f64 {
            let line = shader.lines().find(|l| l.starts_with(&format!("const {name}: f32 = "))).unwrap();
            line.split("= ").nth(1).unwrap().split(';').next().unwrap().parse().unwrap()
        };
        assert_eq!(number("HUE_SPAN"), f64::from(SPAN));
        let mut origin = None;
        let mut moves = 0;
        for step in 0..4000 {
            // Walk out and back, swaying over each boundary on the way.
            let x = f64::from(2000 - (step - 2000i32).abs()) * 0.1 - 60.0 + f64::from(step % 3);
            let eye = DVec3::new(x, -x * 0.5, 7.0);
            let next = origin_for(eye, origin);
            moves += usize::from(origin.is_some_and(|o| o != next));
            origin = Some(next);
            let lo = eye - (next * BRICK).as_dvec3();
            let hi = ((next + BRICKS) * BRICK).as_dvec3() - eye;
            // The sample is half a block off the surface and filters one more.
            assert!(lo.min(hi).min_element() >= number("HUE_FAR") + 1.0, "{eye}");
        }
        assert!(moves <= 40, "{moves}");
    }

    /// Occlusion takes the block grid from the fraction of `hue.xyz`.
    #[test]
    fn the_wrapped_eye_keeps_its_place_in_its_block() {
        assert!(include_str!("shaders/occlusion.wgsl").contains("fract(rel + g.hue.xyz)"));
        for at in [-30_000_000.25, -96.0, -0.75, 0.0, 95.5, 1234.125] {
            let [x, .., w] = eye(DVec3::new(at, 64.0, 0.0));
            assert_eq!((f64::from(x.fract()), w), (at.rem_euclid(1.0), 0.0), "{at}");
            assert!((0.0..SPAN as f32).contains(&x));
        }
    }

    #[test]
    fn the_border_repeats_the_far_side_of_the_volume() {
        let side = SPAN as usize + 2;
        let mut texels = vec![None; side];
        for slot in 0..BRICKS {
            for [to, from, n] in parts(slot) {
                for i in 0..n {
                    let cell = slot as u32 * BRICK as u32 + from + i;
                    assert_eq!(texels[(to + i) as usize].replace(cell), None);
                }
            }
        }
        for (i, cell) in texels.into_iter().enumerate() {
            assert_eq!(cell, Some((i as i32 - 1).rem_euclid(SPAN) as u32), "{i}");
        }
    }

    /// Three sections of air each way, with the origin in the lowest.
    fn world() -> World {
        let generator = crate::world::terrain::Generator::new(7);
        let mut world = World::new_remote(Arc::new(generator), 2);
        for pos in cells(IVec3::new(-1, 0, -1), IVec3::new(2, 3, 2)) {
            world.receive_chunk(pos, Arc::new(ChunkData::Uniform(Block::AIR)));
        }
        world
    }

    fn settle(field: &mut Field, eye: DVec3, world: &World) -> usize {
        assert!(field.follow(eye, world).is_empty());
        let mut solved = 0;
        while let Some(job) = field.job(eye) {
            let done = job.solve(&mut Scratch::default());
            solved += done.bricks.len();
            field.accept(done.bricks);
        }
        solved
    }

    #[test]
    fn only_edits_that_matter_are_solved_again() {
        let mut world = world();
        let eye = DVec3::new(8.0, 40.0, 8.0);
        let mut field = Field::new();
        assert!(settle(&mut field, eye, &world) >= field.stale.len());
        assert!(field.shown.is_empty());
        assert_eq!(settle(&mut field, eye, &world), 0);

        // In the dark a wall changes nothing, and a torch reaches its own
        // surroundings.
        let at = IVec3::new(8, 40, 8);
        world.set_block(at + IVec3::X * 3, Block::STONE);
        assert_eq!(settle(&mut field, eye, &world), 0);
        world.set_block(at, Block::TORCH);
        let solved = settle(&mut field, eye, &world);
        assert!((1..=27).contains(&solved), "{solved}");
        assert!(!field.shown.is_empty());
        // Its colour comes with it even when the level stays.
        world.set_block(at, Block::GLOWSTONE);
        settle(&mut field, eye, &world);
        world.set_block(at, block("sea lantern"));
        assert!(settle(&mut field, eye, &world) > 0);
        world.set_block(at, Block::AIR);
        settle(&mut field, eye, &world);
        assert!(field.shown.is_empty());
    }

    #[test]
    fn bricks_that_leave_with_light_are_cleared() {
        let mut world = world();
        world.set_block(IVec3::new(8, 40, 8), Block::TORCH);
        let eye = DVec3::new(8.0, 40.0, 8.0);
        let mut field = Field::new();
        settle(&mut field, eye, &world);
        let shown = field.shown.len();
        assert!(shown > 0);
        assert!(field.follow(eye + DVec3::X * 4.0, &world).is_empty());
        // A step of one brick asks for that layer alone.
        assert!(field.follow(eye + DVec3::X * 20.0, &world).is_empty());
        let layer = (BRICKS * BRICKS) as usize;
        assert_eq!(field.stale.iter().filter(|&&s| s).count(), layer);
        let left = field.follow(eye + DVec3::X * 500.0, &world);
        assert_eq!((left.len(), field.shown.len()), (shown, 0));
        // A job sent before the move has nothing left to say.
        field.waiting = 1;
        assert!(field.accept(vec![(IVec3::ZERO, Some(Box::new(BLANK)))]).is_empty());
    }

    #[test]
    fn a_held_lamp_travels_as_one_exact_float() {
        let eye = DVec3::new(100.0, 64.0, -20.0);
        let lit = |hands| HeldLight::carried(eye, 0.0, false, hands);
        let torch = Item::from_name("torch");
        let soul = Item::from_name("soul lantern");
        assert!(torch.is_some() && soul.is_some());
        assert_eq!(lit([None, Item::from_name("stone")]), None);
        assert_eq!(lit([torch, soul]).unwrap().level, 14);
        // Facing +X, the right hand is on +Z.
        assert!(lit([torch, None]).unwrap().at.z > eye.z && lit([None, torch]).unwrap().at.z < eye.z);
        assert_eq!(HeldLight::carried(eye, 0.0, true, [None, torch]), lit([torch, None]));
        assert_eq!(lit([Some(Item::LAVA_BUCKET), None]).unwrap().level, 15);
        for held in [lit([torch, None]), lit([soul, None]), lit([Some(Item::LAVA_BUCKET), None])] {
            let held = held.unwrap();
            let code = held.code();
            let bits = code as u32;
            assert_eq!(bits as f32, code);
            assert_eq!(bits & 15, u32::from(held.level));
            for (c, (shift, top)) in held.color.into_iter().zip([(4, 127), (11, 127), (18, 63)]) {
                assert!((((bits >> shift) & top) as f32 / top as f32 - c).abs() < 0.01);
            }
        }
    }
}
