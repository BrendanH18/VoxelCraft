//! Nether biomes: the existing preset and custom dimension sources.
//!
//! VoxelCraft's preset samples two climate values per 4-block
//! "quart" column (Nether biomes have no vertical variation since 1.18):
//! temperature and vegetation, each a `NormalNoise` at a quarter of the
//! block scale, domain-warped by the `offset` shift noise. The biome is
//! the parameter point closest to the sampled climate, with each point's
//! offset added to its squared distance (`Climate.ParameterPoint.fitness`).
//!
//! Octave layouts, amplitudes, input/value factors and the parameter points
//! follow Java's `NoiseData`, `NormalNoise`, `PerlinNoise`, `NoiseRouterData`
//! and `MultiNoiseBiomeSourceParameterList.Preset.NETHER`. The gradient noise
//! is the same Improved Perlin noise, so climate values have Java's scale and
//! spread; the permutation tables come from our own seed hashing, so worlds
//! are not copies of Java seeds. Explicit 26.4.1 parameter lists use
//! that release's Nether noise layout (see [`NetherBiomeSource::set_source`]).

use glam::{IVec2, IVec3};

use super::end_islands::Gradient;
use super::noise::{Perlin, hash3};
use crate::enchant::JavaRandom;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum NetherBiome {
    NetherWastes,
    SoulSandValley,
    CrimsonForest,
    WarpedForest,
    BasaltDeltas,
}

/// A mob with a Nether spawn cost ([`NetherBiome::spawn_cost`]), mapped from
/// its `MobKind` in `entity`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NetherMob {
    ZombifiedPiglin,
    Ghast,
    MagmaCube,
    Enderman,
    Skeleton,
    Piglin,
    Hoglin,
    Strider,
}

/// A biome's `spawn_costs` entry (Java `MobSpawnSettings.MobSpawnCost`): the
/// charge each mob of the type adds to the shared potential field, and the
/// energy budget a new mob of the type must stay within.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct SpawnCost {
    pub charge: f64,
    pub energy_budget: f64,
}

/// Java's `AmbientParticleSettings`: the particle and the chance each
/// animate-tick sample emits it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ambient {
    CrimsonSpore,
    WarpedSpore,
    Ash,
    WhiteAsh,
}

impl NetherBiome {
    pub const ALL: [NetherBiome; 5] = [
        NetherBiome::NetherWastes,
        NetherBiome::SoulSandValley,
        NetherBiome::CrimsonForest,
        NetherBiome::WarpedForest,
        NetherBiome::BasaltDeltas,
    ];

    pub fn name(self) -> &'static str {
        match self {
            NetherBiome::NetherWastes => "nether_wastes",
            NetherBiome::SoulSandValley => "soul_sand_valley",
            NetherBiome::CrimsonForest => "crimson_forest",
            NetherBiome::WarpedForest => "warped_forest",
            NetherBiome::BasaltDeltas => "basalt_deltas",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        Self::ALL.into_iter().find(|b| b.name() == name)
    }

    /// Java's parameter point: (temperature, humidity/vegetation, offset).
    /// Continentalness, erosion, depth and weirdness are zero for every
    /// Nether biome and in the Nether router, so they never contribute.
    pub const fn point(self) -> (f32, f32, f32) {
        match self {
            NetherBiome::NetherWastes => (0.0, 0.0, 0.0),
            NetherBiome::SoulSandValley => (0.0, -0.5, 0.0),
            NetherBiome::CrimsonForest => (0.4, 0.0, 0.0),
            NetherBiome::WarpedForest => (0.0, 0.5, 0.375),
            NetherBiome::BasaltDeltas => (-0.5, 0.0, 0.175),
        }
    }

    /// The biome whose parameter point is nearest the climate `(t, h)`.
    pub fn select(t: f32, h: f32) -> NetherBiome {
        let fitness = |b: NetherBiome| {
            let (pt, ph, offset) = b.point();
            (t - pt) * (t - pt) + (h - ph) * (h - ph) + offset * offset
        };
        let mut best = NetherBiome::NetherWastes;
        let mut score = f32::INFINITY;
        for b in Self::ALL {
            let f = fitness(b);
            if f < score {
                (best, score) = (b, f);
            }
        }
        best
    }

    /// Java's biome `fog_color` (and sky colour, which matches in the Nether).
    pub const fn fog_rgb(self) -> u32 {
        match self {
            NetherBiome::NetherWastes => 0x330808,
            NetherBiome::SoulSandValley => 0x1B4745,
            NetherBiome::CrimsonForest => 0x330303,
            NetherBiome::WarpedForest => 0x1A051A,
            NetherBiome::BasaltDeltas => 0x685F70,
        }
    }

    pub fn fog_color(self) -> [f32; 3] {
        let c = self.fog_rgb();
        [(c >> 16 & 255) as f32 / 255.0, (c >> 8 & 255) as f32 / 255.0, (c & 255) as f32 / 255.0]
    }

    /// Ambient particles and their per-sample probability (`NetherBiomes`).
    pub const fn ambient(self) -> Option<(Ambient, f32)> {
        match self {
            NetherBiome::NetherWastes => None,
            NetherBiome::SoulSandValley => Some((Ambient::Ash, 0.006_25)),
            NetherBiome::CrimsonForest => Some((Ambient::CrimsonSpore, 0.025)),
            NetherBiome::WarpedForest => Some((Ambient::WarpedSpore, 0.014_28)),
            NetherBiome::BasaltDeltas => Some((Ambient::WhiteAsh, 0.118_093_334)),
        }
    }

    /// Java's `spawn_costs` for the biome (`natural_mob_spawns` attribute):
    /// soul sand valleys charge 0.7 against a budget of 0.15 for endermen,
    /// ghasts, skeletons and striders, and warped forests charge endermen 1.0
    /// against 0.12. Other mobs and biomes have none.
    pub const fn spawn_cost(self, mob: NetherMob) -> Option<SpawnCost> {
        match (self, mob) {
            (
                NetherBiome::SoulSandValley,
                NetherMob::Enderman | NetherMob::Ghast | NetherMob::Skeleton | NetherMob::Strider,
            ) => Some(SpawnCost { charge: 0.7, energy_budget: 0.15 }),
            (NetherBiome::WarpedForest, NetherMob::Enderman) => Some(SpawnCost { charge: 1.0, energy_budget: 0.12 }),
            _ => None,
        }
    }

    /// Bastion remnants generate everywhere but basalt deltas
    /// (`#has_structure/bastion_remnant`). Fortresses generate in every
    /// Nether biome.
    pub const fn has_bastions(self) -> bool {
        !matches!(self, NetherBiome::BasaltDeltas)
    }
}

/// Java's `PerlinNoise`: octaves from `first_octave` with per-octave
/// amplitudes; zero-amplitude octaves are skipped.
struct Octaves {
    /// (noise, random lattice offset, input factor, amplitude * value factor)
    levels: Vec<(Perlin, [f64; 3], f64, f64)>,
}

impl Octaves {
    fn new(seed: u64, first_octave: i32, amplitudes: &[f64]) -> Self {
        let n = amplitudes.len() as i32;
        let mut input = 2f64.powi(first_octave);
        let mut value = 2f64.powi(n - 1) / (2f64.powi(n) - 1.0);
        let mut levels = Vec::new();
        for (i, &amp) in amplitudes.iter().enumerate() {
            if amp != 0.0 {
                let s = seed ^ (i as u64 + 1).wrapping_mul(0xA24B_AED4_963E_E407);
                let offset = |k: i32| (hash3(i as i32, k, 0, s) >> 11) as f64 / (1u64 << 53) as f64 * 256.0;
                levels.push((Perlin::new(s), [offset(0), offset(1), offset(2)], input, amp * value));
            }
            input *= 2.0;
            value /= 2.0;
        }
        Self { levels }
    }

    fn sample(&self, x: f64, y: f64, z: f64) -> f64 {
        // Our lattice repeats every 256 units, so wrapping keeps f32 precision
        // far from the origin without changing the value.
        let wrap = |v: f64| (v - (v * (1.0 / 256.0)).floor() * 256.0) as f32;
        self.levels
            .iter()
            .map(|(noise, o, input, weight)| {
                let n = noise.noise3(wrap(x * input + o[0]), wrap(y * input + o[1]), wrap(z * input + o[2]));
                n as f64 * weight
            })
            .sum()
    }
}

/// Java's `NormalNoise`: two octave sets, the second sampled at a slightly
/// different scale, normalised by the expected deviation of their span.
pub(super) struct NormalNoise {
    first: Octaves,
    second: Octaves,
    value_factor: f64,
}

impl NormalNoise {
    const INPUT_FACTOR: f64 = 1.018_126_888_217_522_7;

    pub(super) fn new(seed: u64, first_octave: i32, amplitudes: &[f64]) -> Self {
        let lo = amplitudes.iter().position(|&a| a != 0.0).unwrap_or(0);
        let hi = amplitudes.iter().rposition(|&a| a != 0.0).unwrap_or(0);
        let expected_deviation = 0.1 * (1.0 + 1.0 / (hi - lo + 1) as f64);
        Self {
            first: Octaves::new(seed, first_octave, amplitudes),
            second: Octaves::new(seed ^ 0x5DEE_CE66_D1CE_4E5B, first_octave, amplitudes),
            value_factor: 1.0 / 6.0 / expected_deviation,
        }
    }

    pub(super) fn sample(&self, x: f64, y: f64, z: f64) -> f64 {
        let f = Self::INPUT_FACTOR;
        (self.first.sample(x, y, z) + self.second.sample(x * f, y * f, z * f)) * self.value_factor
    }
}

/// One 26.4.1 Nether climate field. LegacyFbmInitializer still draws
/// octave zero, then skips five unused octaves on the way to -6 and -7.
/// Two such pairs, in ascending frequency order, form one NormalNoise.
struct NetherField([Gradient; 4]);

impl NetherField {
    fn new(seed: u64) -> Self {
        let mut rng = JavaRandom::new(seed as i64);
        let mut pair = || {
            let _ = Gradient::new(&mut rng, 256.);
            for _ in 0..5 * 262 {
                rng.next_int();
            }
            let high = Gradient::new(&mut rng, 256.);
            [Gradient::new(&mut rng, 256.), high]
        };
        let [a, b] = pair();
        let [c, d] = pair();
        Self([a, b, c, d])
    }

    fn sample(&self, x: f64, z: f64) -> f32 {
        // NormalNoise.createParity(-7, 1, 1) normalizes with octave span 1.
        const SCALE: f32 = (0.5_f64 / 3.0 / (0.1 * 1.5)) as f32;
        const F: f64 = NormalNoise::INPUT_FACTOR;
        let factors = [1. / 128., 1. / 64., F / 128., F / 64.];
        let mut out = 0.;
        for (i, f) in factors.into_iter().enumerate() {
            let weight = if i % 2 == 0 { 2. / 3. } else { 1. / 3. };
            out += (weight * SCALE) * self.0[i].horizontal(x * f, z * f);
        }
        out
    }
}

/// Entries in [`NetherBiomeSource::quart_memo`]'s per-thread memo: 64 × 64
/// quarts, a 256-block square of labels.
const QUART_MEMO: usize = 4096;

/// One memoised quart label (`label` 0: empty, else the biome's index + 1).
#[derive(Clone, Copy)]
struct QuartLabel {
    seed: u64,
    qx: i32,
    qz: i32,
    label: u8,
}

impl QuartLabel {
    const EMPTY: Self = Self { seed: 0, qx: 0, qz: 0, label: 0 };
}

/// The Nether's climate noises. Cheap to clone the seed into; construct one
/// per generator (or per structure set that filters on biomes).
pub struct NetherBiomeSource {
    seed: u64,
    pub(super) source: Option<super::terrain::CustomBiomes>,
    fields: Option<Box<[NetherField; 2]>>,
    temperature: NormalNoise,
    vegetation: NormalNoise,
    shift: NormalNoise,
    zoom: super::biome_zoom::BiomeZoom,
}

impl NetherBiomeSource {
    /// NoiseData and NoiseRouterData.nether in 26.4.1: two octaves
    /// starting at -7 for each field, no coordinate shift. The named preset keeps
    /// its previous fields, including their shifts, in every generation.
    pub(super) fn set_source(&mut self, source: super::terrain::CustomBiomes) {
        self.source = Some(source);
        if source.terrain().multi_noise() {
            self.fields = Some(Box::new([NetherField::new(self.seed), NetherField::new(self.seed.wrapping_add(1))]));
        }
    }

    pub fn new(seed: u64) -> Self {
        let s = |salt: u64| seed ^ salt.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0x4E42_494F_4D45;
        Self {
            seed,
            source: None,
            fields: None,
            // NoiseData: temperature (-10; 1.5, 0, 1, 0, 0, 0),
            // vegetation (-8; 1, 1, 0, 0, 0, 0), offset (-3; 1, 1, 1, 0).
            temperature: NormalNoise::new(s(1), -10, &[1.5, 0.0, 1.0, 0.0, 0.0, 0.0]),
            vegetation: NormalNoise::new(s(2), -8, &[1.0, 1.0, 0.0, 0.0, 0.0, 0.0]),
            shift: NormalNoise::new(s(3), -3, &[1.0, 1.0, 1.0, 0.0]),
            zoom: super::biome_zoom::BiomeZoom::new(seed as i64),
        }
    }

    /// Temperature and vegetation at block column `(x, z)`, as Java's
    /// `shiftedNoise2d(shiftX, shiftZ, 0.25, noise)`: `shift_a` samples the
    /// offset noise at (x/4, 0, z/4) and `shift_b` at (z/4, x/4, 0), each × 4.
    pub fn climate(&self, x: i32, z: i32) -> (f32, f32) {
        let (qx, qz) = (x as f64 * 0.25, z as f64 * 0.25);
        if let Some(fields) = &self.fields {
            return (fields[0].sample(qx, qz), fields[1].sample(qx, qz));
        }
        let sx = self.shift.sample(qx, 0.0, qz) * 4.0;
        let sz = self.shift.sample(qz, qx, 0.0) * 4.0;
        let (px, pz) = (qx + sx, qz + sz);
        (self.temperature.sample(px, 0.0, pz) as f32, self.vegetation.sample(px, 0.0, pz) as f32)
    }

    /// The Nether router supplies temperature and humidity only.
    pub(super) fn source_biome(&self, qx: i32, qz: i32, source: super::terrain::CustomBiomes) -> super::biome::Biome {
        source.sample(IVec3::new(qx, 0, qz), || {
            let (t, h) = self.climate(qx << 2, qz << 2);
            [t, h, 0., 0., 0., 0.]
        })
    }

    /// The biome of quart column `(qx, qz)` (4×4 blocks), sampled at its
    /// corner block like Java's `Climate.Sampler`.
    pub fn quart(&self, qx: i32, qz: i32) -> NetherBiome {
        if let Some(source) = self.source {
            return self.source_biome(qx, qz, source).nether().expect("validated Nether biome");
        }
        let (t, h) = self.climate(qx << 2, qz << 2);
        NetherBiome::select(t, h)
    }

    /// The biome of the block column `(x, z)`.
    pub fn biome(&self, x: i32, z: i32) -> NetherBiome {
        self.quart(x >> 2, z >> 2)
    }

    /// The biome `BiomeManager.getBiome(x, y, z)` returns for a block: the
    /// quart chosen by Java's fuzzy zoom. Gameplay queries (spawning, the
    /// debug screen, music) use this; terrain and fog read the plain quarts.
    ///
    /// The zoom picks one of the four quart columns round the block (its
    /// vertical choice never matters: Nether biomes have no height), so
    /// where all four hold one biome that is the answer and the jitter is
    /// skipped; at a border the original zoom picks among them. The four
    /// labels come from a small per-thread memo of [`Self::quart`]
    /// (2026-11-30 performance work: generation 7's surface rules ask this
    /// of every block, and each label costs four noise samples).
    pub fn zoomed(&self, x: i32, y: i32, z: i32) -> NetherBiome {
        // The preset-only memo is keyed by seed. Explicit sources have
        // their own level-aware memo shared with gameplay queries.
        if let Some(source) = self.source {
            if let Some(fixed) = source.terrain().fixed() {
                return fixed.nether().expect("validated Nether biome");
            }
            let q = source.zoomed_quart(IVec3::new(x, y, z));
            return self.quart(q.x, q.z);
        }
        let (qx, qz) = ((x - 2) >> 2, (z - 2) >> 2);
        let around = [
            self.quart_memo(qx, qz),
            self.quart_memo(qx + 1, qz),
            self.quart_memo(qx, qz + 1),
            self.quart_memo(qx + 1, qz + 1),
        ];
        if around[1..].iter().all(|&b| b == around[0]) {
            return around[0];
        }
        let (zx, _, zz) = self.zoom.quart(x, y, z);
        around[((zx - qx) + 2 * (zz - qz)) as usize]
    }

    /// [`Self::quart`] through a direct-mapped per-thread memo of
    /// [`QUART_MEMO`] entries keyed by seed and quart, so it holds a few
    /// chunks' worth of labels and never grows. The label is a pure
    /// function of the seed and the quart, so a hit returns what
    /// [`Self::quart`] would.
    fn quart_memo(&self, qx: i32, qz: i32) -> NetherBiome {
        thread_local! {
            static MEMO: std::cell::RefCell<Box<[QuartLabel]>> =
                std::cell::RefCell::new(vec![QuartLabel::EMPTY; QUART_MEMO].into_boxed_slice());
        }
        let mix =
            ((qx as u32).wrapping_mul(0x9E37_79B9) ^ (qz as u32).wrapping_mul(0x85EB_CA6B)).wrapping_mul(0x2C1B_3C6D);
        let slot = (mix >> (32 - QUART_MEMO.trailing_zeros())) as usize;
        MEMO.with(|memo| {
            let mut memo = memo.borrow_mut();
            let entry = &mut memo[slot];
            if entry.label != 0 && entry.seed == self.seed && entry.qx == qx && entry.qz == qz {
                return NetherBiome::ALL[usize::from(entry.label - 1)];
            }
            let biome = self.quart(qx, qz);
            *entry = QuartLabel { seed: self.seed, qx, qz, label: biome as u8 + 1 };
            biome
        })
    }

    /// Biomes of the quart grid covering `[x0, x0 + 4 * N)` × `[z0, z0 + 4 * N)`
    /// (`x0`, `z0` quart-aligned), indexed `[qz][qx]`.
    pub fn quarts<const N: usize>(&self, x0: i32, z0: i32) -> [[NetherBiome; N]; N] {
        std::array::from_fn(|qz| std::array::from_fn(|qx| self.quart((x0 >> 2) + qx as i32, (z0 >> 2) + qz as i32)))
    }

    /// Nearest column of `target`, searching rings of 32-block steps like
    /// Java's `/locate biome` horizontal step. The result keeps `origin.y`.
    pub fn nearest(&self, origin: IVec3, target: NetherBiome, max_blocks: i32) -> Option<IVec3> {
        if self.source.is_some_and(|s| !s.terrain().possible().iter().any(|b| b.nether() == Some(target))) {
            return None;
        }
        let at = |p: IVec2| (self.biome(p.x, p.y) == target).then_some(IVec3::new(p.x, origin.y, p.y));
        let o = IVec2::new(origin.x, origin.z);
        if let Some(p) = at(o) {
            return Some(p);
        }
        for ring in 1..=(max_blocks / 32).max(1) {
            let mut best: Option<(i64, IVec3)> = None;
            for dz in -ring..=ring {
                for dx in -ring..=ring {
                    if dx.abs() != ring && dz.abs() != ring {
                        continue;
                    }
                    let p = o + IVec2::new(dx, dz) * 32;
                    if let Some(found) = at(p) {
                        let d = (p - o).as_i64vec2().length_squared();
                        if best.is_none_or(|(bd, _)| d < bd) {
                            best = Some((d, found));
                        }
                    }
                }
            }
            if let Some((_, p)) = best {
                return Some(p);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The memoised zoom returns what the plain zoom of every block does,
    /// on two seeds read alternately (the memo is keyed by seed), across
    /// borders and at every height step of the jitter.
    #[test]
    fn zoomed_matches_the_unmemoised_zoom() {
        let sources = [NetherBiomeSource::new(12345), NetherBiomeSource::new(0)];
        let mut borders = 0;
        for x in -300i32..300 {
            for z in (-300..300).step_by(3) {
                for source in &sources {
                    let y = (x * 7 + z * 3).rem_euclid(128);
                    let (qx, _, qz) = source.zoom.quart(x, y, z);
                    let plain = source.quart(qx, qz);
                    assert_eq!(source.zoomed(x, y, z), plain, "{x} {y} {z}");
                    borders += (plain != source.biome(x, z)) as u32;
                }
            }
        }
        assert!(borders > 100, "the area crosses biome borders ({borders})");
    }

    /// `BiomeManager.getBiome` reads one of the eight quarts around the block, so
    /// the zoomed biome is always a neighbour's, differs from the plain quart
    /// at some borders, and is a pure function of the seed.
    #[test]
    fn zoomed_biomes_roughen_borders_without_leaving_the_neighbouring_quarts() {
        let source = NetherBiomeSource::new(12345);
        let (mut differing, mut border) = (0, 0);
        for x in (-4000..4000).step_by(37) {
            for z in (-4000..4000).step_by(41) {
                let plain = source.biome(x, z);
                let zoomed = source.zoomed(x, 64, z);
                assert_eq!(zoomed, source.zoomed(x, 64, z));
                let (qx, qz) = ((x - 2) >> 2, (z - 2) >> 2);
                let near = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dz)| source.quart(qx + dx, qz + dz));
                assert!(near.contains(&zoomed), "{x},{z}: {zoomed:?} is not among {near:?}");
                if near.iter().any(|&b| b != near[0]) {
                    border += 1;
                    differing += (plain != zoomed) as u32;
                }
            }
        }
        assert!(border > 100 && differing > 0, "{differing} of {border} border samples moved");
    }

    #[test]
    fn spawn_cost_tables_match_java_26_3() {
        let facts: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/world_defects.json")).unwrap();
        for biome in NetherBiome::ALL {
            for mob in [
                NetherMob::Ghast,
                NetherMob::ZombifiedPiglin,
                NetherMob::MagmaCube,
                NetherMob::Enderman,
                NetherMob::Piglin,
                NetherMob::Skeleton,
                NetherMob::Hoglin,
                NetherMob::Strider,
            ] {
                let name = format!(
                    "minecraft:{}",
                    match mob {
                        NetherMob::Ghast => "ghast",
                        NetherMob::ZombifiedPiglin => "zombified_piglin",
                        NetherMob::MagmaCube => "magma_cube",
                        NetherMob::Enderman => "enderman",
                        NetherMob::Piglin => "piglin",
                        NetherMob::Skeleton => "skeleton",
                        NetherMob::Hoglin => "hoglin",
                        NetherMob::Strider => "strider",
                    }
                );
                let reference = &facts["spawn_costs"][biome.name()][&name];
                let expected = reference.as_object().map(|_| SpawnCost {
                    charge: reference["charge"].as_f64().unwrap(),
                    energy_budget: reference["energy_budget"].as_f64().unwrap(),
                });
                assert_eq!(biome.spawn_cost(mob), expected, "{biome:?} {mob:?}");
            }
        }
    }

    #[test]
    fn parameter_points_select_their_own_biome() {
        for b in NetherBiome::ALL {
            let (t, h, _) = b.point();
            assert_eq!(NetherBiome::select(t, h), b, "{b:?}");
            assert_eq!(NetherBiome::from_name(b.name()), Some(b));
            assert_eq!(NetherBiome::from_name(&format!("minecraft:{}", b.name())), Some(b));
        }
        // Java fitness: warped's 0.375 offset loses to wastes until vegetation passes ~0.39.
        assert_eq!(NetherBiome::select(0.0, 0.3), NetherBiome::NetherWastes);
        assert_eq!(NetherBiome::select(0.0, 0.45), NetherBiome::WarpedForest);
        assert_eq!(NetherBiome::select(0.25, 0.0), NetherBiome::CrimsonForest);
        // Basalt's 0.175 offset moves its border to t = -0.28.
        assert_eq!(NetherBiome::select(-0.27, 0.0), NetherBiome::NetherWastes);
        assert_eq!(NetherBiome::select(-0.29, 0.0), NetherBiome::BasaltDeltas);
        assert_eq!(NetherBiome::select(0.0, -0.26), NetherBiome::SoulSandValley);
        assert_eq!(NetherBiome::from_name("plains"), None);
    }

    #[test]
    fn lookup_is_deterministic_and_seed_dependent() {
        let (a, b, c) = (NetherBiomeSource::new(42), NetherBiomeSource::new(42), NetherBiomeSource::new(43));
        let mut differs = 0;
        for i in 0..400 {
            let (x, z) = (i * 97 - 20_000, i * 61 - 9_000);
            assert_eq!(a.climate(x, z), b.climate(x, z));
            assert_eq!(a.biome(x, z), b.biome(x, z));
            differs += (a.biome(x, z) != c.biome(x, z)) as u32;
        }
        assert!(differs > 40, "seeds should change the layout: {differs}");
        // Whole quarts share one biome; far coordinates stay finite and valid.
        assert_eq!(a.biome(13, -7), a.biome(12, -8));
        assert_eq!(a.biome(15, -5), a.biome(12, -8));
        let (t, h) = a.climate(29_999_000, -29_999_000);
        assert!(t.is_finite() && h.is_finite());
        let grid = a.quarts::<8>(32, -64);
        assert_eq!(grid[3][5], a.biome(32 + 5 * 4, -64 + 3 * 4));
    }

    #[test]
    fn every_biome_appears_in_java_like_proportions_and_region_sizes() {
        let src = NetherBiomeSource::new(12345);
        let mut counts = [0usize; 5];
        let mut changes = 0usize;
        // Java's temperature noise starts at octave -10 on a quarter-block
        // scale (4096-block wavelength), so sample a wide area.
        let n = 400;
        let step = 64;
        for zi in 0..n {
            let mut prev = None;
            for xi in 0..n {
                let b = src.biome(xi * step - 12_800, zi * step - 12_800);
                counts[b as usize] += 1;
                changes += (prev.is_some_and(|p| p != b)) as usize;
                prev = Some(b);
            }
        }
        let total = (n * n) as usize;
        for (b, &c) in NetherBiome::ALL.iter().zip(&counts) {
            let share = c as f64 / total as f64;
            assert!((0.02..0.6).contains(&share), "{b:?} covers {share:.3}: {counts:?}");
        }
        // Wastes are the most common; warped forests (offset 0.375) the rarest.
        assert_eq!(counts.iter().max(), Some(&counts[NetherBiome::NetherWastes as usize]));
        assert_eq!(counts.iter().min(), Some(&counts[NetherBiome::WarpedForest as usize]));
        // Mean run length along x: regions are hundreds of blocks to a few kilometres wide.
        let run = (n * (n - 1)) as f64 * step as f64 / changes.max(1) as f64;
        assert!((200.0..3000.0).contains(&run), "mean biome run {run:.0} blocks");
    }

    #[test]
    fn locate_finds_the_nearest_column() {
        let src = NetherBiomeSource::new(7);
        let origin = IVec3::new(100, 70, -40);
        for b in NetherBiome::ALL {
            let p = src.nearest(origin, b, 6400).expect("every biome within 6400 blocks");
            assert_eq!(src.biome(p.x, p.z), b);
            assert_eq!(p.y, 70);
        }
        let here = src.biome(origin.x, origin.z);
        assert_eq!(src.nearest(origin, here, 64), Some(origin));
    }

    #[test]
    fn locate_matches_javas_height_independent_three_dimensional_search() {
        // Java's `/locate biome` samples several heights, starting at the
        // caller's. The Nether's climate noise has `y_scale` 0, so every height
        // yields the same columns and the first hit is at the caller's height.
        let facts: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/lighting_spawning.json")).unwrap();
        for noise in ["temperature", "vegetation"] {
            assert_eq!(facts["nether_climate"][noise]["y_scale"], 0.0, "{noise}");
        }
        let src = NetherBiomeSource::new(7);
        for b in NetherBiome::ALL {
            let low = src.nearest(IVec3::new(100, 20, -40), b, 6400).unwrap();
            let high = src.nearest(IVec3::new(100, 120, -40), b, 6400).unwrap();
            assert_eq!((low.x, low.z), (high.x, high.z), "{b:?}");
            assert_eq!((low.y, high.y), (20, 120), "{b:?}");
        }
    }
}
