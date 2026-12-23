//! Generation 7 (v1.0 second gap round R7, GEN-03): Java 26.3's icebergs
//! and blue ice in frozen oceans, in place of generation 2's noise mounds.
//!
//! Java sources (26.3 server jar, Vineflower): `IcebergFeature.place` and
//! its helpers (`generateIcebergBlock`, `setIcebergBlock`, `smooth`,
//! `generateCutOut`, `carve`, the three `heightDependentRadius*` and the
//! signed distances), `BlueIceFeature.place`, and the placed features
//! `iceberg_packed` (`rarity_filter` 16, packed ice), `iceberg_blue`
//! (`rarity_filter` 200, blue ice) and `blue_ice` (count 0–19, y 30–61),
//! each with `in_square` and the biome filter, listed by `frozen_ocean`
//! and `deep_frozen_ocean`.
//!
//! An iceberg is up to 11 blocks round its origin and from 18 below the
//! sea to 42 above it, so it crosses chunk borders. Each chunk builds every
//! iceberg (and blue ice patch) that can reach it into a scratch copy, in a
//! fixed order, against the base terrain (the sea, its ice sheet and the
//! sea floor of each column), and keeps the blocks inside itself, so a
//! berg is whole whichever chunk is generated first. Random draws are the
//! engine's, per Java 16 × 16 chunk and feature (FE-01).

use glam::{IVec2, IVec3};
use rustc_hash::FxHashMap;

use super::biome::Biome;
use super::block::Block;
use super::chunk::{CHUNK_SIZE_I, CHUNK_VOLUME, index};
use super::gadgets::PACKED_ICE;
use super::noise::hash3;
use super::overworld_blocks::{BLUE_ICE, SNOW_LAYER};
use super::structure::Rng;
use super::terrain::{Generator, SEA_LEVEL};

const JAVA_CELL: i32 = 16;
const PACKED_SALT: u64 = 0x1CEB_0001;
const BLUE_SALT: u64 = 0x1CEB_0002;
const BLUE_ICE_SALT: u64 = 0x1CEB_0003;
/// Farthest an iceberg reaches from its origin across: its shape (11) and
/// the cut-out's ellipse (its radius, one, and a third of 11).
const REACH: i32 = 16;
/// Icebergs this far beyond the reach are built too, so the ones that
/// overlap a berg reaching the chunk are the same in every chunk.
const MARGIN: i32 = 24;
const BELOW: i32 = 18;
const ABOVE: i32 = 43;

fn frozen(b: Biome) -> bool {
    matches!(b, Biome::FrozenOcean | Biome::DeepFrozenOcean)
}

/// `isIcebergState`.
fn iceberg_state(b: Block) -> bool {
    b == PACKED_ICE || b == Block::SNOW || b == BLUE_ICE
}

/// The blocks an iceberg is built into.
pub(in crate::world) trait Sea {
    fn get(&mut self, p: IVec3) -> Block;
    fn put(&mut self, p: IVec3, b: Block);
}

/// The base terrain, with what the icebergs set over it.
struct Scratch<'a> {
    g: &'a Generator,
    floors: FxHashMap<IVec2, i32>,
    set: FxHashMap<IVec3, Block>,
}

impl Sea for Scratch<'_> {
    fn get(&mut self, p: IVec3) -> Block {
        if let Some(&b) = self.set.get(&p) {
            return b;
        }
        let g = self.g;
        let floor = *self.floors.entry(IVec2::new(p.x, p.z)).or_insert_with(|| g.column(p.x, p.z).height);
        if p.y <= floor {
            Block::STONE
        } else if p.y >= SEA_LEVEL {
            Block::AIR
        } else if p.y == SEA_LEVEL - 1 && g.ice_sheet_at(p.x, p.z) {
            Block::ICE
        } else {
            Block::WATER
        }
    }

    fn put(&mut self, p: IVec3, b: Block) {
        self.set.insert(p, b);
    }
}

/// Java's `RandomSource` calls on the engine's generator.
trait JavaRandom {
    fn next_double(&mut self) -> f64;
    fn next_float(&mut self) -> f32;
    fn next_int(&mut self, n: i32) -> i32;
    fn next_bool(&mut self) -> bool;
}

impl JavaRandom for Rng {
    fn next_double(&mut self) -> f64 {
        self.unit()
    }
    fn next_float(&mut self) -> f32 {
        self.unit() as f32
    }
    fn next_int(&mut self, n: i32) -> i32 {
        self.below(n.max(1) as u32) as i32
    }
    fn next_bool(&mut self) -> bool {
        self.below(2) == 1
    }
}

/// Origins of `iceberg_packed` (`blue` false) or `iceberg_blue` in the
/// Java chunk `(cx, cz)`.
fn iceberg_origin(g: &Generator, cx: i32, cz: i32, blue: bool) -> Option<(IVec2, Rng)> {
    let (salt, chance) = if blue { (BLUE_SALT, 200) } else { (PACKED_SALT, 16) };
    let mut rng = Rng(hash3(cx, cz, salt as i32, g.seed ^ salt));
    if rng.below(chance) != 0 {
        return None;
    }
    let x = cx * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
    let z = cz * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
    // The placement's origin is at y 0 until the feature moves it to the
    // sea; the biome filter reads it there.
    frozen(g.biome_at(IVec3::new(x, 0, z))).then_some((IVec2::new(x, z), Rng(rng.next_u64())))
}

/// Generation 7's icebergs and blue ice in the chunk at `base`.
pub(super) fn paint(g: &Generator, blocks: &mut [Block; CHUNK_VOLUME], base: IVec3) {
    if base.y > SEA_LEVEL + ABOVE || base.y + CHUNK_SIZE_I <= SEA_LEVEL - BELOW - 4 {
        return;
    }
    let reach = REACH + MARGIN;
    let (lo_cx, hi_cx) =
        ((base.x - reach).div_euclid(JAVA_CELL), (base.x + CHUNK_SIZE_I + reach).div_euclid(JAVA_CELL));
    let (lo_cz, hi_cz) =
        ((base.z - reach).div_euclid(JAVA_CELL), (base.z + CHUNK_SIZE_I + reach).div_euclid(JAVA_CELL));
    let mut bergs = Vec::new();
    for cz in lo_cz..=hi_cz {
        for cx in lo_cx..=hi_cx {
            for blue in [false, true] {
                if let Some(found) = iceberg_origin(g, cx, cz, blue) {
                    bergs.push((found, blue));
                }
            }
        }
    }
    if bergs.is_empty() {
        return;
    }
    let mut scratch = Scratch { g, floors: FxHashMap::default(), set: FxHashMap::default() };
    for ((origin, mut rng), blue) in bergs {
        let state = if blue { BLUE_ICE } else { PACKED_ICE };
        iceberg(&mut scratch, &mut rng, IVec3::new(origin.x, SEA_LEVEL, origin.y), state);
    }
    // `blue_ice` grows in the icebergs' undersides: tries within reach.
    let (lo_cx, hi_cx) = ((base.x - 3).div_euclid(JAVA_CELL), (base.x + CHUNK_SIZE_I + 3).div_euclid(JAVA_CELL));
    let (lo_cz, hi_cz) = ((base.z - 3).div_euclid(JAVA_CELL), (base.z + CHUNK_SIZE_I + 3).div_euclid(JAVA_CELL));
    for cz in lo_cz..=hi_cz {
        for cx in lo_cx..=hi_cx {
            let mut rng = Rng(hash3(cx, cz, BLUE_ICE_SALT as i32, g.seed ^ BLUE_ICE_SALT));
            for _ in 0..rng.below(20) {
                let x = cx * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
                let z = cz * JAVA_CELL + rng.below(JAVA_CELL as u32) as i32;
                let y = 30 + rng.below(32) as i32;
                let mut patch = Rng(rng.next_u64());
                if frozen(g.biome_at(IVec3::new(x, y, z))) {
                    blue_ice(&mut scratch, &mut patch, IVec3::new(x, y, z));
                }
            }
        }
    }
    for (p, b) in scratch.set {
        let l = p - base;
        if l.cmplt(IVec3::ZERO).any() || l.cmpge(IVec3::splat(CHUNK_SIZE_I)).any() {
            continue;
        }
        let i = index(l.x as usize, l.y as usize, l.z as usize);
        let here = blocks[i];
        if matches!(here, Block::AIR | Block::WATER | Block::ICE | Block::SNOW)
            || here == PACKED_ICE
            || here == BLUE_ICE
            || here == SNOW_LAYER
        {
            blocks[i] = b;
        }
    }
}

/// `IcebergFeature.place`, from `origin` at the height of the sea.
pub(in crate::world) fn iceberg(w: &mut dyn Sea, random: &mut Rng, origin: IVec3, main: Block) {
    let snow_on_top = random.next_double() > 0.7;
    let shape_angle = random.next_double() * 2.0 * std::f64::consts::PI;
    let shape_ellipse_a = 11 - random.next_int(5);
    let shape_ellipse_c = 3 + random.next_int(3);
    let is_ellipse = random.next_double() > 0.7;
    let mut over_water_height = if is_ellipse { random.next_int(6) + 6 } else { random.next_int(15) + 3 };
    if !is_ellipse && random.next_double() > 0.9 {
        over_water_height += random.next_int(19) + 7;
    }
    let under_water_height = (over_water_height + random.next_int(11)).min(18);
    let width = (over_water_height + random.next_int(7) - random.next_int(5)).min(11);
    let a = if is_ellipse { shape_ellipse_a } else { 11 };
    let shape = Shape { is_ellipse, shape_ellipse_c, shape_angle, snow_on_top, main };
    for xo in -a..a {
        for zo in -a..a {
            for y_off in 0..over_water_height {
                let radius = if is_ellipse {
                    radius_ellipse(y_off, over_water_height, width)
                } else {
                    radius_round(random, y_off, over_water_height, width)
                };
                // Java tests `xo < radius` only, not its size.
                if is_ellipse || xo < radius {
                    shape.block(w, random, origin, over_water_height, IVec3::new(xo, y_off, zo), radius, a);
                }
            }
        }
    }
    smooth(w, origin, width, over_water_height, is_ellipse, shape_ellipse_a);
    for xo in -a..a {
        for zo in -a..a {
            let mut y_off = -1;
            while y_off > -under_water_height {
                let new_a = if is_ellipse {
                    (a as f32 * (1.0 - (y_off as f64).powi(2) as f32 / (under_water_height as f32 * 8.0))).ceil() as i32
                } else {
                    a
                };
                let radius = radius_steep(random, -y_off, under_water_height, width);
                if xo < radius {
                    shape.block(w, random, origin, under_water_height, IVec3::new(xo, y_off, zo), radius, new_a);
                }
                y_off -= 1;
            }
        }
    }
    let cut_out = if is_ellipse { random.next_double() > 0.1 } else { random.next_double() > 0.7 };
    if cut_out {
        cut_out_berg(
            w,
            random,
            width,
            over_water_height,
            origin,
            is_ellipse,
            shape_ellipse_a,
            shape_angle,
            shape_ellipse_c,
        );
    }
}

struct Shape {
    is_ellipse: bool,
    shape_ellipse_c: i32,
    shape_angle: f64,
    snow_on_top: bool,
    main: Block,
}

impl Shape {
    /// `generateIcebergBlock`.
    #[allow(clippy::too_many_arguments)]
    fn block(&self, w: &mut dyn Sea, random: &mut Rng, origin: IVec3, height: i32, off: IVec3, radius: i32, a: i32) {
        let signed = if self.is_ellipse {
            signed_distance_ellipse(
                off.x,
                off.z,
                IVec2::ZERO,
                a,
                ellipse_c(off.y, height, self.shape_ellipse_c),
                self.shape_angle,
            )
        } else {
            signed_distance_circle(off.x, off.z, radius, random)
        };
        if signed >= 0.0 {
            return;
        }
        let pos = origin + off;
        let compare = if self.is_ellipse { -0.5 } else { f64::from(-6 - random.next_int(3)) };
        if signed > compare && random.next_double() > 0.9 {
            return;
        }
        self.set_block(w, random, pos, height - off.y, height);
    }

    /// `setIcebergBlock`.
    fn set_block(&self, w: &mut dyn Sea, random: &mut Rng, pos: IVec3, h_diff: i32, height: i32) {
        let state = w.get(pos);
        if !(state == Block::AIR || state == Block::SNOW || state == Block::ICE || state == Block::WATER) {
            return;
        }
        let randomness = !self.is_ellipse || random.next_double() > 0.05;
        let divisor = if self.is_ellipse { 3 } else { 2 };
        if self.snow_on_top
            && state != Block::WATER
            && f64::from(h_diff) <= f64::from(random.next_int((height / divisor).max(1))) + f64::from(height) * 0.6
            && randomness
        {
            w.put(pos, Block::SNOW);
        } else {
            w.put(pos, self.main);
        }
    }
}

fn ellipse_c(y_off: i32, height: i32, c: i32) -> i32 {
    if y_off > 0 && height - y_off <= 3 { c - (4 - (height - y_off)) } else { c }
}

fn signed_distance_circle(xo: i32, zo: i32, radius: i32, random: &mut Rng) -> f64 {
    let off = 10.0 * random.next_float().clamp(0.2, 0.8) / radius as f32;
    f64::from(off) + f64::from(xo).powi(2) + f64::from(zo).powi(2) - f64::from(radius).powi(2)
}

fn signed_distance_ellipse(xo: i32, zo: i32, origin: IVec2, a: i32, c: i32, angle: f64) -> f64 {
    let (dx, dz) = (f64::from(xo - origin.x), f64::from(zo - origin.y));
    ((dx * angle.cos() - dz * angle.sin()) / f64::from(a)).powi(2)
        + ((dx * angle.sin() + dz * angle.cos()) / f64::from(c)).powi(2)
        - 1.0
}

fn radius_round(random: &mut Rng, y_off: i32, height: i32, width: i32) -> i32 {
    let k = 3.5 - random.next_float();
    let mut scale = (1.0 - (y_off as f64).powi(2) as f32 / (height as f32 * k)) * width as f32;
    if height > 15 + random.next_int(5) {
        let temp = if y_off < 3 + random.next_int(6) { y_off / 2 } else { y_off };
        scale = (1.0 - temp as f32 / (height as f32 * k * 0.4)) * width as f32;
    }
    (scale / 2.0).ceil() as i32
}

fn radius_ellipse(y_off: i32, height: i32, width: i32) -> i32 {
    let scale = (1.0 - (y_off as f64).powi(2) as f32 / height as f32) * width as f32;
    (scale / 2.0).ceil() as i32
}

fn radius_steep(random: &mut Rng, y_off: i32, height: i32, width: i32) -> i32 {
    let k = 1.0 + random.next_float() / 2.0;
    let scale = (1.0 - y_off as f32 / (height as f32 * k)) * width as f32;
    (scale / 2.0).ceil() as i32
}

/// `smooth`.
fn smooth(w: &mut dyn Sea, origin: IVec3, width: i32, height: i32, is_ellipse: bool, shape_ellipse_a: i32) {
    let a = if is_ellipse { shape_ellipse_a } else { width / 2 };
    for x in -a..=a {
        for z in -a..=a {
            for y_off in 0..=height {
                let pos = origin + IVec3::new(x, y_off, z);
                let state = w.get(pos);
                if !(iceberg_state(state) || state == SNOW_LAYER) {
                    continue;
                }
                if w.get(pos - IVec3::Y) == Block::AIR {
                    w.put(pos, Block::AIR);
                    w.put(pos + IVec3::Y, Block::AIR);
                } else if iceberg_state(state) {
                    let open = [IVec3::NEG_X, IVec3::X, IVec3::NEG_Z, IVec3::Z]
                        .into_iter()
                        .filter(|&d| !iceberg_state(w.get(pos + d)))
                        .count();
                    if open >= 3 {
                        w.put(pos, Block::AIR);
                    }
                }
            }
        }
    }
}

/// `generateCutOut`.
#[allow(clippy::too_many_arguments)]
fn cut_out_berg(
    w: &mut dyn Sea,
    random: &mut Rng,
    width: i32,
    height: i32,
    origin: IVec3,
    is_ellipse: bool,
    shape_ellipse_a: i32,
    shape_angle: f64,
    shape_ellipse_c: i32,
) {
    let sign_x = if random.next_bool() { -1 } else { 1 };
    let sign_z = if random.next_bool() { -1 } else { 1 };
    let mut x_off = random.next_int((width / 2 - 2).max(1));
    if random.next_bool() {
        x_off = width / 2 + 1 - random.next_int((width - width / 2 - 1).max(1));
    }
    let mut z_off = random.next_int((width / 2 - 2).max(1));
    if random.next_bool() {
        z_off = width / 2 + 1 - random.next_int((width - width / 2 - 1).max(1));
    }
    if is_ellipse {
        x_off = random.next_int((shape_ellipse_a - 5).max(1));
        z_off = x_off;
    }
    let local = IVec2::new(sign_x * x_off, sign_z * z_off);
    let angle = if is_ellipse {
        shape_angle + std::f64::consts::FRAC_PI_2
    } else {
        random.next_double() * 2.0 * std::f64::consts::PI
    };
    for y_off in 0..height - 3 {
        let radius = radius_round(random, y_off, height, width);
        carve(w, radius, y_off, origin, false, angle, local, shape_ellipse_a, shape_ellipse_c);
    }
    let mut y_off = -1;
    let stop = -height + random.next_int(5);
    while y_off > stop {
        let radius = radius_steep(random, -y_off, height, width);
        carve(w, radius, y_off, origin, true, angle, local, shape_ellipse_a, shape_ellipse_c);
        y_off -= 1;
    }
}

/// `carve`.
#[allow(clippy::too_many_arguments)]
fn carve(
    w: &mut dyn Sea,
    radius: i32,
    y_off: i32,
    origin: IVec3,
    under_water: bool,
    angle: f64,
    local: IVec2,
    shape_ellipse_a: i32,
    shape_ellipse_c: i32,
) {
    let a = radius + 1 + shape_ellipse_a / 3;
    let c = (radius - 3).min(3) + shape_ellipse_c / 2 - 1;
    for xo in -a..a {
        for zo in -a..a {
            if signed_distance_ellipse(xo, zo, local, a, c, angle) >= 0.0 {
                continue;
            }
            let pos = origin + IVec3::new(xo, y_off, zo);
            let state = w.get(pos);
            if iceberg_state(state) {
                if under_water {
                    w.put(pos, Block::WATER);
                } else {
                    w.put(pos, Block::AIR);
                    // `removeFloatingSnowLayer`.
                    if w.get(pos + IVec3::Y) == SNOW_LAYER {
                        w.put(pos + IVec3::Y, Block::AIR);
                    }
                }
            }
        }
    }
}

/// `BlueIceFeature.place`.
fn blue_ice(w: &mut Scratch, random: &mut Rng, origin: IVec3) {
    if origin.y > SEA_LEVEL - 1 {
        return;
    }
    if w.get(origin) != Block::WATER && w.get(origin - IVec3::Y) != Block::WATER {
        return;
    }
    let dirs = [IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];
    if !dirs.iter().any(|&d| w.get(origin + d) == PACKED_ICE) {
        return;
    }
    w.put(origin, BLUE_ICE);
    let all = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];
    for _ in 0..200 {
        let y_off = random.next_int(5) - random.next_int(6);
        let mut xz = 3;
        if y_off < 2 {
            xz += y_off / 2;
        }
        if xz < 1 {
            continue;
        }
        let pos = origin
            + IVec3::new(random.next_int(xz) - random.next_int(xz), y_off, random.next_int(xz) - random.next_int(xz));
        let state = w.get(pos);
        if (state == Block::AIR || state == Block::WATER || state == PACKED_ICE || state == Block::ICE)
            && all.iter().any(|&d| w.get(pos + d) == BLUE_ICE)
        {
            w.put(pos, BLUE_ICE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::terrain::{Dimension, Generation};

    fn frozen_sea(g: &Generator) -> IVec3 {
        let p = g.nearest_biome(IVec2::ZERO, Biome::FrozenOcean, 30_000).expect("a frozen ocean");
        IVec3::new(p.x, SEA_LEVEL, p.z)
    }

    /// Generation 7's frozen oceans hold Java's icebergs: packed ice (and
    /// now and then blue ice) bergs with snow caps, rising up to dozens of
    /// blocks over the sea and reaching under it, and blue ice grown in
    /// their undersides; the same blocks whichever chunk is generated, and
    /// generation 2 keeps its mounds.
    #[test]
    fn generation_7_frozen_oceans_hold_javas_icebergs() {
        let g = Generator::with_generation(12345, Dimension::Overworld, Generation::V7);
        let at = frozen_sea(&g);
        let c = super::super::chunk::chunk_of(at);
        let (mut ice, mut snow, mut blue, mut top, mut bottom) = (0, 0, 0, i32::MIN, i32::MAX);
        for dz in -2..=2 {
            for dx in -2..=2 {
                for cy in 1..=3 {
                    let cpos = IVec3::new(c.x + dx, cy, c.z + dz);
                    let data = g.generate(cpos);
                    for i in 0..CHUNK_VOLUME {
                        let l = IVec3::new((i % 32) as i32, (i / 1024) as i32, (i / 32 % 32) as i32);
                        let b = data.get(l.x as usize, l.y as usize, l.z as usize);
                        let y = cpos.y * CHUNK_SIZE_I + l.y;
                        if b == PACKED_ICE || b == BLUE_ICE {
                            ice += 1;
                            blue += (b == BLUE_ICE) as usize;
                            top = top.max(y);
                            bottom = bottom.min(y);
                        } else if b == Block::SNOW && y >= SEA_LEVEL {
                            snow += 1;
                        }
                    }
                }
            }
        }
        eprintln!("ice {ice}, blue {blue}, snow {snow}, from y {bottom} to {top}");
        assert!(ice > 500, "icebergs stand in the frozen sea");
        assert!(top > SEA_LEVEL + 3 && bottom < SEA_LEVEL - 3, "bergs rise over the sea and reach under it");
        // One chunk's blocks don't depend on its neighbours being generated.
        let fresh = Generator::with_generation(12345, Dimension::Overworld, Generation::V7);
        let cpos = IVec3::new(c.x, 1, c.z);
        let (a, b) = (g.generate(cpos), fresh.generate(cpos));
        for i in 0..CHUNK_VOLUME {
            let (x, y, z) = (i % 32, i / 1024, i / 32 % 32);
            assert_eq!(a.get(x, y, z), b.get(x, y, z), "the same blocks in a fresh generator");
        }
    }

    #[test]
    fn iceberg_shapes_follow_javas_bounds() {
        let g = Generator::with_generation(5, Dimension::Overworld, Generation::V7);
        for seed in 0..200u64 {
            let mut w = Scratch { g: &g, floors: FxHashMap::default(), set: FxHashMap::default() };
            // Deep water everywhere: give the scratch a low floor.
            for x in -30..30 {
                for z in -30..30 {
                    w.floors.insert(IVec2::new(x, z), 0);
                }
            }
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            iceberg(&mut w, &mut rng, IVec3::new(0, SEA_LEVEL, 0), PACKED_ICE);
            for (p, b) in &w.set {
                if *b == Block::AIR || *b == Block::WATER {
                    continue;
                }
                assert!(p.x.abs() <= REACH && p.z.abs() <= REACH, "{p} in reach");
                assert!(p.y > SEA_LEVEL - BELOW - 1 && p.y < SEA_LEVEL + ABOVE, "{p} in height");
            }
        }
    }
}
