//! World-aligned shadow grids per view, for the sun by day and the moon by
//! night. Terrain depth can survive camera turns and time between light
//! steps. A separate, shared attachment holds only the current poses. No
//! terrain depth copies or motion trails.
//!
//! A view's maps are equal tiles of one image. The nearest is redrawn in
//! place the moment it is out of date. The farther ones cover most of the
//! loaded world, so each is redrawn in the spare tile, a bounded number of
//! quads a frame, and takes the tile over once it is whole. Until then the
//! old map stays in use, with the light direction it was drawn for.

use super::{
    CHUNK_SIZE, ChunkInstance, ChunkMesh, DEPTH_FORMAT, FrameParams, Globals, MeshKey, Quality, RenderStats, Renderer,
    auxiliary::{self, Batch, Faces},
    draws::{Eye, KINDS},
    meshes::Meshes,
    tex,
    view::Camera,
};
use glam::{DVec3, IVec3, Mat4, Vec3, Vec4};
use std::ops::Range;
use voxelcraft::atmosphere::Medium;

const HALF: f32 = CHUNK_SIZE as f32 / 2.0 + 1.0; // Include model overhang.
/// Blocks across the nearest map. Its depth range grows with the width of a
/// farther map, so one scale takes a point from either to the other.
const WIDTH: f64 = 80.0;
const TOWARD: f32 = 160.0;
const BEHIND: f32 = 48.0;
const FADE_START: f32 = 25.0;
// 1.25 blocks for snapping, the rest for receiver bias and filtered taps.
const FADE_END: f32 = WIDTH as f32 / 2.0 - 3.0;
/// Blocks across the farther maps, for a short and a long render distance.
const MEDIUM: [&[f64]; 2] = [&[320.0], &[448.0]];
const HIGH: [&[f64]; 2] = [&[160.0, 320.0], &[192.0, 640.0]];
/// The render distance in blocks that the short maps still cover.
const SHORT: f32 = 144.0;
/// A quarter-degree step along the solar orbit.
const TURN: f64 = std::f64::consts::TAU / 1440.0;
/// Snapping steps across a map: whole texels at every tile size.
const STEPS: u32 = 32;
/// Frames a farther map rests before an edit or a new chunk redraws it.
/// Water, crops and pistons can change a mesh every tick.
const REST: u32 = 20;
/// The lowest light that casts, as the height of its direction.
const HORIZON: f32 = 0.025;
/// The moon's deepest shade next to the sun's, at full moon.
const MOON: f32 = 0.55;
/// How bright the moon is in each phase, full moon first: Java's
/// `DimensionType.MOON_BRIGHTNESS_PER_PHASE`. Java's light ignores it.
const MOON_PHASES: [f32; 8] = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];
/// What a new moon keeps of a full moon's light: starlight.
const NEW_MOON: f32 = 0.08;
/// The format of the tint map: rgb the light, alpha a depth.
const TINT_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
/// A tint map texel with no clear block: all the light, past any depth.
const TINT_CLEAR: wgpu::Color = wgpu::Color { r: 1.0, g: 1.0, b: 1.0, a: 4.0 };

/// The moon's light in `phase` (0 full, 4 new, Java's count) next to a full
/// moon's. Moon shadows follow it, and the moon-facing light in
/// lightmap.wgsl's `daylight_tint` (from `Globals::extra`).
pub(super) fn moon_light(phase: u8) -> f32 {
    NEW_MOON + (1.0 - NEW_MOON) * MOON_PHASES[usize::from(phase % 8)]
}

/// The sun lights the day, the moon the night. An inline type can
/// leave both below the horizon.
pub fn shadow_light(sun: Vec3, celestials: Option<voxelcraft::atmosphere::Celestials>) -> Option<Vec3> {
    let light = if sun.y < 0.0 { celestials.map_or(-sun, |c| Vec3::from_array(c.moon)) } else { sun };
    (light.y > HORIZON).then_some(light)
}

/// One bit per possible block texture. Keep the full set only on the
/// shadow cache, and just the distinct layer IDs on each mesh part.
struct Layers([u64; tex::CAPACITY as usize / 64]);

impl Default for Layers {
    fn default() -> Self {
        Self([0; tex::CAPACITY as usize / 64])
    }
}

impl Layers {
    fn insert(&mut self, layer: u16) -> bool {
        let word = &mut self.0[usize::from(layer / 64)];
        let bit = 1 << (layer % 64);
        let new = *word & bit == 0;
        *word |= bit;
        new
    }

    fn contains(&self, layer: u16) -> bool {
        self.0[usize::from(layer / 64)] & (1 << (layer % 64)) != 0
    }
}

pub(super) fn cutout_layers(part: &super::arena::Part<'_>, faces: &super::blend::PackFaces) -> Box<[u16]> {
    let mut seen = Layers::default();
    let mut layers = Vec::new();
    // Solid casters have no fragment shader. Translucent surfaces and
    // flame sprites never cast (see terrain_vertex). Keep this list even
    // without a pack, since an art reload can reuse existing meshes.
    for k in [super::CUTOUT, super::CROSS] {
        let range = part.offsets[k * 6] as usize..part.offsets[(k + 1) * 6] as usize;
        for &q in &part.quads[range] {
            let layer = crate::mesh::quad_layer(q);
            if !matches!(layer, tex::FIRE_0 | tex::SOUL_FIRE_0) && !faces.is_flame(q) && seen.insert(layer) {
                layers.push(layer);
            }
        }
    }
    layers.into_boxed_slice()
}

/// How deep the shade of the body at `sun` (or across from it) is. `moon`
/// is the moon's light ([`moon_light`]).
fn strength(enhanced: bool, sky: bool, sun: f32, rain: f32, night_vision: f32, moon: f32) -> f32 {
    if !enhanced || !sky {
        return 0.0;
    }
    // Keep the accessibility of full Night Vision and the storm lightmap.
    let t = ((sun.abs() - HORIZON) / 0.305).clamp(0.0, 1.0);
    let body = if sun > 0.0 { 1.0 } else { MOON * moon };
    body * t * t * (3.0 - 2.0 * t) * (1.0 - rain) * (1.0 - night_vision)
}

/// The light's direction and the place a map is centred on, both in steps,
/// so that a map redrawn for the same grid is the same map.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Grid {
    /// Along the solar orbit, then its inclination. Quantised separately so
    /// one axis never races the other.
    direction: [i32; 2],
    anchor: IVec3,
}

impl Grid {
    fn new(eye: DVec3, light: Vec3, width: f64) -> Self {
        let s = light.as_dvec3();
        let direction = [s.y.atan2(s.x), s.z.atan2(s.truncate().length())].map(|a| (a / TURN).round() as i32);
        let mut grid = Self { direction, anchor: IVec3::ZERO };
        grid.anchor = (grid.project(eye) / (width / f64::from(STEPS))).round().as_ivec3();
        grid
    }

    /// The map's two axes and the way to the light.
    fn axes(&self) -> [DVec3; 3] {
        let [(y, x), (z, h)] = self.direction.map(|a| (f64::from(a) * TURN).sin_cos());
        let d = DVec3::new(h * x, h * y, z);
        let axis = if d.z.abs() < 0.95 { DVec3::Z } else { DVec3::Y };
        let u = axis.cross(d).normalize();
        [u, d.cross(u), d]
    }

    fn project(&self, p: DVec3) -> DVec3 {
        DVec3::from_array(self.axes().map(|a| p.dot(a)))
    }

    /// How far the eye is from the map's centre, in blocks on its axes.
    fn drift(&self, eye: DVec3, width: f64) -> DVec3 {
        self.project(eye) - self.anchor.as_dvec3() * (width / f64::from(STEPS))
    }

    /// Light steps from `other` along the orbit. None when the two aren't
    /// on one orbit, as no turn about its axis takes one to the other.
    fn turn(&self, other: &Self) -> Option<i32> {
        (self.direction[1] == other.direction[1]).then_some(self.direction[0] - other.direction[0])
    }
}

pub(super) struct Projection {
    grid: Grid,
    light: Vec3,
    matrix: Mat4,
    abs: [Vec3; 3],
}

impl Projection {
    /// The nearest map round `eye`.
    pub fn new(eye: DVec3, light: Vec3) -> Self {
        Self::at(Grid::new(eye, light, WIDTH), WIDTH, eye)
    }

    /// A map `width` blocks across that was placed by `grid`, seen from an
    /// eye that may have moved since.
    fn at(grid: Grid, width: f64, eye: DVec3) -> Self {
        let [u, v, d] = grid.axes();
        // Snapped on all axes in world space in f64. Bring just the small
        // residual to camera space.
        let delta = grid.drift(eye, width).as_vec3();
        let light = d.as_vec3();
        let scale = (WIDTH / width) as f32;
        let matrix = Mat4::from_cols(
            u.as_vec3().extend(delta.x) / (width as f32 * 0.5),
            v.as_vec3().extend(delta.y) / (width as f32 * 0.5),
            (-light * scale).extend(TOWARD - delta.z * scale) / (TOWARD + BEHIND),
            Vec4::W,
        )
        .transpose();
        let abs = std::array::from_fn(|i| matrix.row(i).truncate().abs());
        Self { grid, light, matrix, abs }
    }

    /// Test the snapped shadow volume, independent of the camera's
    /// rotation. A caster can be visible in water, behind the camera
    /// or well outside the receiver sphere.
    pub(super) fn intersects(&self, center: Vec3, half: Vec3) -> bool {
        let p = self.matrix.transform_point3(center);
        let [x, y, z] = self.abs.map(|a| a.dot(half));
        p.x.abs() <= 1.0 + x && p.y.abs() <= 1.0 + y && p.z >= -z && p.z <= 1.0 + z
    }
}

/// Consecutive visible groups share a draw. At the run limit widen
/// the final span conservatively, retaining a hard submission bound.
#[derive(Default)]
pub(super) struct Runs(pub Vec<Range<u32>>);

impl Runs {
    const LIMIT: usize = 64;

    fn push(&mut self, range: Range<u32>) {
        let saturated = self.0.len() >= Self::LIMIT;
        if let Some(last) = self.0.last_mut()
            && (last.end == range.start || saturated)
        {
            last.end = range.end;
        } else {
            self.0.push(range);
        }
    }

    pub fn boxes<T>(
        &mut self,
        projection: Option<&Projection>,
        boxes: &[T],
        transform: impl Fn(&T) -> ([[f32; 4]; 3], [f32; 4], [f32; 4]),
    ) {
        self.0.clear();
        let Some(p) = projection else { return };
        for (i, b) in boxes.iter().enumerate() {
            let (rows, min, max) = transform(b);
            let (lo, hi) = (Vec3::from_slice(&min), Vec3::from_slice(&max));
            let mid = (lo + hi) * 0.5;
            let radius = (hi - lo).abs() * 0.5;
            let center = Vec3::from(rows.map(|r| Vec3::from_slice(&r).dot(mid) + r[3]));
            let half = Vec3::from(rows.map(|r| Vec3::from_slice(&r).abs().dot(radius)));
            if p.intersects(center, half) {
                self.push(i as u32..i as u32 + 1);
            }
        }
    }

    pub fn triangles<T>(&mut self, projection: Option<&Projection>, vertices: &[T], position: impl Fn(&T) -> [f32; 3]) {
        self.0.clear();
        let Some(p) = projection else { return };
        // One box's worth at a time. Never split a triangle.
        for (i, group) in vertices.chunks(36).enumerate() {
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = -lo;
            for v in group {
                let v = Vec3::from(position(v));
                lo = lo.min(v);
                hi = hi.max(v);
            }
            if p.intersects((hi + lo) * 0.5, (hi - lo) * 0.5) {
                let first = i as u32 * 36;
                self.push(first..first + group.len() as u32);
            }
        }
    }
}

/// One quality's maps: equal square tiles of one image, with one tile more
/// than there are maps.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    tile: u32,
    across: [u32; 2],
    far: &'static [f64],
    /// Quads a frame may add to a farther map, give or take one mesh.
    budget: u32,
}

impl Shape {
    /// `view` is the render distance in blocks, `limit` the device's widest
    /// image.
    fn new(level: Quality, view: f32, limit: u32) -> Self {
        let long = usize::from(view > SHORT);
        let (tile, across, far, budget) = match level {
            Quality::High => (1536, [2, 2], HIGH[long], 128 << 10),
            _ if limit < 3 * 1280 => (1024, [2, 2], MEDIUM[long], 64 << 10),
            _ => (1280, [3, 1], MEDIUM[long], 64 << 10),
        };
        let tile = tile.min(limit / across[0] / STEPS * STEPS);
        Self { tile, across, far, budget }
    }

    fn size(&self) -> [u32; 2] {
        self.across.map(|n| n * self.tile)
    }

    fn origin(&self, tile: u32) -> [u32; 2] {
        [tile % self.across[0] * self.tile, tile / self.across[0] * self.tile]
    }

    /// From a map's clip space to its tile in texture coordinates.
    fn place(&self, tile: u32, matrix: Mat4) -> Mat4 {
        let [w, h] = self.across.map(|n| 1.0 / n as f32);
        let [x, y] = [tile % self.across[0], tile / self.across[0]].map(|n| n as f32 + 0.5);
        Mat4::from_cols(Vec4::X * (0.5 * w), Vec4::Y * (-0.5 * h), Vec4::Z, Vec4::new(x * w, y * h, 0.0, 1.0)) * matrix
    }
}

/// The terrain a farther map has to show: the newest mesh revision and the
/// number of meshes. Together they change with every upload and removal.
type Mark = (u64, usize);

/// Where a view's maps stand this frame.
struct Sight<'a> {
    eye: DVec3,
    light: Vec3,
    meshes: &'a Meshes,
    mark: Mark,
}

/// One of the farther maps.
struct Level {
    width: f64,
    tile: u32,
    cache: Cache,
    /// What the map shows, or nothing once its art is out of date.
    seen: Option<Mark>,
    rest: u32,
}

impl Level {
    fn step(&self) -> f64 {
        self.width / f64::from(STEPS)
    }

    /// Draw again after its rest, and use the old map until then.
    fn outdate(&mut self) {
        self.seen = None;
    }

    /// How out of date the map's place and light are: 1 is due, infinity
    /// of no use at all.
    fn lag(&self, sight: &Sight<'_>) -> f64 {
        self.cache.grid.map_or(f64::INFINITY, |grid| lag(&grid, self.width, sight))
    }

    /// The distance from the eye within which the map holds every point,
    /// with room for bias and filtering. Constant in ordinary travel.
    fn reach(&self, eye: DVec3) -> f32 {
        let drift = self.cache.grid.map_or(0.0, |g| g.drift(eye, self.width).abs().max_element());
        (self.width * 0.49 - drift.max(1.25 * self.step())) as f32
    }
}

fn lag(grid: &Grid, width: f64, sight: &Sight<'_>) -> f64 {
    let now = Grid::new(sight.eye, sight.light, width);
    let Some(turn) = now.turn(grid) else { return f64::INFINITY };
    let drift = grid.drift(sight.eye, width).abs().max_element() * f64::from(STEPS) / width;
    // The small turn in sun.wgsl is good for three degrees.
    if turn.abs() > 12 || drift > 4.0 {
        return f64::INFINITY;
    }
    // A shadow's end moves with the inverse square of the light's height,
    // so a high sun can wait longer. The hysteresis in the distance keeps
    // steps back and forth over a line from redrawing the map.
    let patience = 1.0 + (3.0 * f64::from(sight.light.y)).floor();
    (f64::from(turn.abs()) / patience).max(drift / 0.75)
}

/// A farther map being redrawn in the spare tile.
struct Work {
    level: usize,
    grid: Grid,
    todo: Vec<(MeshKey, u64)>,
    next: usize,
    layers: Layers,
    mark: Mark,
    /// Textures changed since it was begun: finish, then draw it again.
    again: bool,
}

/// What to add to a tile this frame. The meshes are in [`Far::batch`].
#[derive(Clone, Copy, Debug, PartialEq)]
struct Slice {
    level: usize,
    tile: u32,
    grid: Grid,
    /// The first of a map, over the tile's old contents.
    first: bool,
}

/// The farther maps of a view and the order they are redrawn in.
#[derive(Default)]
struct Far {
    levels: Vec<Level>,
    /// The tile no map uses.
    spare: u32,
    work: Option<Work>,
    batch: Batch,
}

/// Roughly the quads a mesh adds to a farther map: the three sides of solid
/// faces that see the light, and both sides of cutouts.
fn casts(mesh: &ChunkMesh) -> u32 {
    let count = |k: usize| mesh.offsets[k * 6 + 6] - mesh.offsets[k * 6];
    count(super::OPAQUE) / 2 + count(super::CUTOUT)
}

impl Far {
    fn new(widths: &[f64]) -> Self {
        let levels = widths.iter().zip(1..).map(|(&width, tile)| Level {
            width,
            tile,
            cache: Cache::default(),
            seen: None,
            rest: 0,
        });
        Self { levels: levels.collect(), spare: widths.len() as u32 + 1, work: None, batch: Batch::default() }
    }

    fn select(&mut self, sight: &Sight<'_>, grid: Grid, width: f64) {
        let p = Projection::at(grid, width, sight.eye);
        self.batch.select(sight.meshes, sight.eye, |center, _| p.intersects(center, Vec3::splat(HALF)));
    }

    /// Picks the map most in need of redrawing, if any is due.
    fn start(&mut self, sight: &Sight<'_>) {
        let due = (0..self.levels.len())
            .map(|i| (self.levels[i].lag(sight), i))
            .filter(|(lag, _)| *lag >= 1.0)
            // Of two useless maps, the nearer one first.
            .max_by(|(a, i), (b, j)| a.total_cmp(b).then(j.cmp(i)));
        let level = if let Some((_, i)) = due {
            i
        } else {
            let Some(i) = self.levels.iter().position(|l| l.rest == 0 && l.seen != Some(sight.mark)) else { return };
            // Compare on the map's own grid. A change past its edge is none.
            let grid = self.levels[i].cache.grid.expect("a map without a grid is due");
            self.select(sight, grid, self.levels[i].width);
            if self.levels[i].seen.is_some() && self.batch.chunks == self.levels[i].cache.revisions {
                self.levels[i].seen = Some(sight.mark);
                return;
            }
            i
        };
        let width = self.levels[level].width;
        let grid = Grid::new(sight.eye, sight.light, width);
        self.select(sight, grid, width);
        self.work = Some(Work {
            level,
            grid,
            todo: self.batch.chunks.clone(),
            next: 0,
            layers: Layers::default(),
            mark: sight.mark,
            again: false,
        });
    }

    /// Adds up to `budget` quads to the map at work, and puts it to use
    /// when that was the last of it. At most one map changes a frame.
    fn step(&mut self, sight: &Sight<'_>, budget: u32) -> Option<Slice> {
        for level in &mut self.levels {
            level.rest = level.rest.saturating_sub(1);
        }
        if self.work.as_ref().is_some_and(|w| lag(&w.grid, self.levels[w.level].width, sight).is_infinite()) {
            self.work = None;
        }
        if self.work.is_none() {
            self.start(sight);
        }
        let work = self.work.as_mut()?;
        let slice = Slice { level: work.level, tile: self.spare, grid: work.grid, first: work.next == 0 };
        self.batch.chunks.clear();
        self.batch.places.clear();
        let mut quads = 0;
        while work.next < work.todo.len() && quads < budget {
            let (key, revision) = &mut work.todo[work.next];
            work.next += 1;
            // Uploads go on between frames. Keep what was really drawn, so
            // the next comparison finds what this map missed.
            let Some(place) = sight.meshes.find(key) else {
                *revision = 0;
                continue;
            };
            let mesh = &sight.meshes[place];
            *revision = mesh.revision;
            quads += casts(mesh);
            for &layer in &mesh.cutout_layers {
                work.layers.insert(layer);
            }
            self.batch.chunks.push((*key, *revision));
            self.batch.places.push(place);
        }
        if work.next == work.todo.len()
            && let Some(mut work) = self.work.take()
        {
            work.todo.retain(|&(_, revision)| revision != 0);
            let level = &mut self.levels[work.level];
            std::mem::swap(&mut level.tile, &mut self.spare);
            level.cache = Cache { grid: Some(work.grid), revisions: work.todo, layers: work.layers };
            level.seen = Some(work.mark);
            level.rest = REST;
            if work.again {
                level.outdate();
            }
        }
        Some(slice)
    }

    /// Forget the work at hand and every rest, for a frame that has to show
    /// the maps as they should be.
    fn hurry(&mut self) {
        self.work = None;
        for level in &mut self.levels {
            level.rest = 0;
        }
    }

    /// The maps of use from this eye, nearest first, with their reach.
    fn usable(&self, sight: &Sight<'_>) -> impl Iterator<Item = (&Level, Grid, f32)> {
        let mut last = FADE_END;
        self.levels.iter().filter_map(move |level| {
            let reach = level.reach(sight.eye);
            let grid = level.cache.grid.filter(|_| level.lag(sight).is_finite() && reach > 1.2 * last)?;
            last = reach;
            Some((level, grid, reach))
        })
    }

    /// A texture that cutouts sample changed. An animated one does so many
    /// times a second, so the map at work is finished first.
    fn repaint(&mut self, layer: u16) {
        if let Some(work) = &mut self.work {
            work.again |= work.layers.contains(layer);
        }
        self.levels.iter_mut().filter(|l| l.cache.layers.contains(layer)).for_each(Level::outdate);
    }

    /// The art or the models changed under every map.
    fn invalidate(&mut self) {
        self.work = None;
        self.levels.iter_mut().for_each(Level::outdate);
    }
}

fn depth_image(device: &wgpu::Device, [width, height]: [u32; 2], label: &'static str) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .create_view(&Default::default())
}

/// A view's terrain maps.
struct Atlas {
    shape: Shape,
    view: wgpu::TextureView,
    near: Cache,
    far: Far,
    /// Nothing is drawn in it yet.
    blank: bool,
    /// With coloured shadows on.
    tint: Option<Tinted>,
}

/// Sunlight past clear blocks over the nearest map's square, texel for
/// texel, for coloured shadows (post/tint.rs): rgb what is left of the
/// light, alpha the depth of the clear face nearest the light less the
/// eye's (`TINT_EYE` in tint.wgsl), as a half float is finest near zero.
/// tint_map.wgsl draws it from the translucent terrain the
/// map holds, and it is redrawn when the map's grid or that terrain changes.
struct Tinted {
    view: wgpu::TextureView,
    cache: Cache,
    /// Names the image, so a stage knows when to bind it again.
    id: u64,
}

#[derive(Default)]
struct Cache {
    grid: Option<Grid>,
    revisions: Vec<(MeshKey, u64)>,
    layers: Layers,
}

impl Cache {
    fn update(&mut self, grid: Grid, revisions: &[(MeshKey, u64)]) -> bool {
        let refresh = self.grid != Some(grid) || self.revisions != revisions;
        if refresh {
            self.grid = Some(grid);
            self.revisions.clear();
            self.revisions.extend_from_slice(revisions);
        }
        refresh
    }
}

impl Atlas {
    fn new(device: &wgpu::Device, shape: Shape) -> Self {
        Self {
            shape,
            view: depth_image(device, shape.size(), "sun terrain depth"),
            near: Cache::default(),
            far: Far::new(shape.far),
            blank: true,
            tint: None,
        }
    }
}

impl Tinted {
    fn new(device: &wgpu::Device, size: u32, id: u64) -> Self {
        let view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("sun tint"),
                size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: TINT_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&Default::default());
        Self { view, cache: Cache::default(), id }
    }
}

/// Empties one tile. A pass can only clear the whole image.
const CLEAR_WGSL: &str = "@vertex fn vs_clear(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 1.0, 1.0);
}";

pub(super) struct Sun {
    pipelines: [wgpu::RenderPipeline; 3],
    clear: wgpu::RenderPipeline,
    atlases: Vec<Option<Atlas>>,
    actors: Option<(u32, wgpu::TextureView)>,
    batch: Batch,
    /// The view being drawn has maps to sample.
    pub shining: bool,
    /// The terrain's layout and shader, for the tint map's pipeline, which
    /// is made the first time coloured shadows are on.
    terrain: (wgpu::PipelineLayout, wgpu::ShaderModule),
    tinting: Option<wgpu::RenderPipeline>,
    /// The translucent meshes in the nearest map, by page and section, and
    /// their revisions.
    clear_meshes: Vec<(u32, MeshKey, u32)>,
    clear_revisions: Vec<(MeshKey, u64)>,
    /// Tint maps made so far.
    tints: u64,
}

impl Sun {
    pub fn new(
        device: &wgpu::Device,
        layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
        buffer: &wgpu::VertexBufferLayout<'_>,
    ) -> Self {
        let solid = pipeline(device, layout, shader, "vs_main", buffer, false);
        let cutout = pipeline(device, layout, shader, "vs_main", buffer, true);
        Self {
            pipelines: [solid, cutout.clone(), cutout],
            clear: clear_pipeline(device),
            atlases: Vec::new(),
            actors: None,
            batch: Batch::default(),
            shining: false,
            terrain: (layout.clone(), shader.clone()),
            tinting: None,
            clear_meshes: Vec::new(),
            clear_revisions: Vec::new(),
            tints: 0,
        }
    }

    pub fn invalidate(&mut self) {
        for atlas in self.atlases.iter_mut().flatten() {
            atlas.near.grid = None;
            atlas.far.invalidate();
            if let Some(tint) = &mut atlas.tint {
                tint.cache.grid = None;
            }
        }
    }

    /// The view's tint map and its name, while coloured shadows are on and
    /// the sun maps shine.
    pub fn tint_map(&self, slot: usize) -> Option<(u64, &wgpu::TextureView)> {
        let tint = self.atlases.get(slot)?.as_ref()?.tint.as_ref()?;
        self.shining.then_some((tint.id, &tint.view))
    }

    pub fn changed_cutout(&mut self, layer: u16) {
        for atlas in self.atlases.iter_mut().flatten() {
            if atlas.near.layers.contains(layer) {
                atlas.near.grid = None;
            }
            atlas.far.repaint(layer);
        }
    }

    pub fn retain_views(&mut self, count: usize) {
        self.atlases.truncate(count);
        if self.atlases.iter().all(Option::is_none) {
            self.actors = None;
        }
    }

    pub fn bytes(&self) -> u64 {
        let area = |[w, h]: [u32; 2]| u64::from(w) * u64::from(h) * 4;
        // Four half floats a texel.
        let tint = |a: &Atlas| a.tint.as_ref().map_or(0, |_| 2 * area([a.shape.tile; 2]));
        self.atlases.iter().flatten().map(|a| area(a.shape.size()) + tint(a)).sum::<u64>()
            + self.actors.as_ref().map_or(0, |(size, _)| area([*size; 2]))
    }
}

fn clear_pipeline(device: &wgpu::Device) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("sun tile clear"),
        source: wgpu::ShaderSource::Wgsl(CLEAR_WGSL.into()),
    });
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("sun tile clear"),
        bind_group_layouts: &[],
        immediate_size: 0,
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sun tile clear"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_clear"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: None,
        multiview_mask: None,
        cache: None,
    })
}

/// Reuse the same geometry, transforms, UVs and texture lookups as the
/// colour pass. There is no colour attachment or blending.
pub(super) fn pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    vertex: &str,
    buffer: &wgpu::VertexBufferLayout<'_>,
    alpha: bool,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sun caster"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some(vertex),
            compilation_options: Default::default(),
            buffers: &[Some(buffer.clone())],
        },
        primitive: Default::default(),
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: Default::default(),
            bias: Default::default(),
        }),
        multisample: Default::default(),
        fragment: alpha.then_some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_shadow"),
            compilation_options: Default::default(),
            targets: &[],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The light through clear blocks, into the tint map: the colour
/// multiplies, and the alpha keeps the depth nearest the light.
fn tint_pipeline(
    device: &wgpu::Device,
    (layout, shader): &(wgpu::PipelineLayout, wgpu::ShaderModule),
) -> wgpu::RenderPipeline {
    let blend = wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::Src,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Min,
        },
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("sun tint"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[Some(super::pipelines::CHUNK_INSTANCE)],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: Some("fs_tint_map"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: TINT_FORMAT,
                blend: Some(blend),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// The faces of a mesh that face the light, as `ChunkMesh::mask` takes
/// them (+X -X +Y -Y +Z -Z).
fn lit_faces(light: Vec3) -> u8 {
    (0..3).fold(0, |mask, i| mask | 1 << (2 * i + usize::from(light[i] < 0.0)))
}

/// The tiles to draw this frame, in order.
#[derive(Default)]
pub(super) struct Plan {
    slot: usize,
    blank: bool,
    parts: Vec<Part>,
    actors: bool,
    /// The tint map to draw again: each translucent mesh's place, instance
    /// and face groups.
    tint: Option<Vec<(u32, u32, u8)>>,
}

#[derive(Clone, Copy)]
struct Part {
    /// 0 for the nearest map. Names its uniforms and its draw list.
    map: usize,
    tile: u32,
    first: bool,
}

const EYES: [Eye; 3] = [Eye::Sun, Eye::SunMiddle, Eye::SunFar];

impl Renderer {
    pub(super) fn reset_sun(&mut self, slot: usize) {
        if let Some(atlas) = self.sun.atlases.get_mut(slot) {
            *atlas = None;
        }
    }

    pub(super) fn clear_sun(&mut self) {
        self.sun.retain_views(0);
        self.views.set_sun(&self.device, None, None);
    }

    pub(super) fn prepare_sun(
        &mut self,
        slot: usize,
        camera: &Camera,
        p: &FrameParams,
        globals: &mut Globals,
    ) -> Option<Plan> {
        self.sun.shining = false;
        let level = if p.enhanced_graphics && self.sun_supported { p.sun_shadows } else { Quality::Off };
        let moon = moon_light(p.look.shadows.moon_phase);
        // Another view may still see the sun in this frame.
        let light = shadow_light(p.sun_dir, p.lightmap.celestials)
            .filter(|_| level != Quality::Off && p.dimension.has_sun() && p.rain < 1.0);
        let Some(light) = light else {
            self.reset_sun(slot);
            self.views.set_sun(&self.device, None, None);
            return None;
        };
        let height = light.y.copysign(p.sun_dir.y);
        let strength = strength(p.enhanced_graphics, p.dimension.has_sun(), height, p.rain, p.night_vision, moon);
        if strength < 0.001 || self.visible.is_empty() {
            // The last bound atlas can belong to a split view that closed.
            self.views.set_sun(&self.device, None, None);
            return None;
        }
        let capture = self.capture_pending();
        let shape = Shape::new(level, p.fog_render[1], self.device.limits().max_texture_dimension_2d);
        let size = shape.tile;
        let projection = Projection::new(camera.eye, light);
        self.sun
            .batch
            .select(&self.terrain.meshes, camera.eye, |center, _| projection.intersects(center, Vec3::splat(HALF)));
        let actors = p.entity_shadows && (self.entities.has_casters() || self.block_models.has_casters());
        if self.sun.atlases.len() <= slot {
            self.sun.atlases.resize_with(slot + 1, || None);
        }
        let cached = &mut self.sun.atlases[slot];
        if cached.as_ref().is_none_or(|atlas| atlas.shape != shape) {
            *cached = Some(Atlas::new(&self.device, shape));
        }
        if !p.entity_shadows || self.sun.actors.as_ref().is_some_and(|a| a.0 != size) {
            self.sun.actors = None;
        }
        if actors && self.sun.actors.is_none() {
            self.sun.actors = Some((size, depth_image(&self.device, [size; 2], "sun actor depth")));
        }
        let atlas = cached.as_mut().unwrap();
        self.views.set_sun(&self.device, Some(&atlas.view), self.sun.actors.as_ref().map(|a| &a.1));
        let (instances, draws) = (&mut self.instance_scratch, &mut self.draws);
        let mut plan = Plan { slot, blank: std::mem::take(&mut atlas.blank), actors, ..Default::default() };

        if atlas.near.update(projection.grid, &self.sun.batch.chunks) {
            atlas.near.layers = Layers::default();
            for &place in &self.sun.batch.places {
                for &layer in &self.terrain.meshes[place].cutout_layers {
                    atlas.near.layers.insert(layer);
                }
            }
            self.sun.batch.append(
                &self.terrain.meshes,
                camera.eye,
                instances,
                draws,
                Eye::Sun,
                Faces::Sun(projection.light),
            );
            plan.parts.push(Part { map: 0, tile: 0, first: true });
        }

        // Coloured shadows: the translucent terrain the nearest map holds.
        let tinted = p.effects.colored_shadows && self.effects_supported;
        if !tinted {
            atlas.tint = None;
        } else {
            if atlas.tint.is_none() {
                self.sun.tints += 1;
                atlas.tint = Some(Tinted::new(&self.device, size, self.sun.tints));
            }
            if self.sun.tinting.is_none() {
                self.sun.tinting = Some(tint_pipeline(&self.device, &self.sun.terrain));
            }
            let chosen = &mut self.sun.clear_meshes;
            chosen.clear();
            for (place, &key) in self.terrain.meshes.keys().iter().enumerate() {
                let mesh = &self.terrain.meshes[place as u32];
                let quads = &mesh.offsets[super::TRANSLUCENT * 6..super::TRANSLUCENT * 6 + 7];
                let center = (key.origin().as_dvec3() - camera.eye).as_vec3() + Vec3::splat(CHUNK_SIZE as f32 * 0.5);
                if quads[0] != quads[6] && projection.intersects(center, Vec3::splat(HALF)) {
                    chosen.push((mesh.alloc.page, key, place as u32));
                }
            }
            chosen.sort_unstable_by_key(|&(page, key, _)| (page, key.sort_key()));
            let revisions = &mut self.sun.clear_revisions;
            revisions.clear();
            revisions.extend(chosen.iter().map(|&(_, key, place)| (key, self.terrain.meshes[place].revision)));
            if atlas.tint.as_mut().unwrap().cache.update(projection.grid, revisions) {
                let faces = lit_faces(projection.light);
                let list = chosen.iter().map(|&(_, key, place)| {
                    let mesh = &self.terrain.meshes[place];
                    let offset = (key.origin().as_dvec3() - camera.eye).as_vec3();
                    let instance = instances.len() as u32;
                    instances.push(ChunkInstance {
                        offset: offset.to_array(),
                        origin: key.origin().to_array(),
                        tints: mesh.tints,
                    });
                    (place, instance, mesh.mask(faces, super::TRANSLUCENT))
                });
                plan.tint = Some(list.collect());
            }
        }

        let mark = (self.terrain.mark, self.terrain.meshes.keys().len());
        let sight = Sight { eye: camera.eye, light, meshes: &self.terrain.meshes, mark };
        // A screenshot shows finished maps, however long that frame takes.
        if capture {
            atlas.far.hurry();
        }
        // A map can take one step to find it needs none.
        let rounds = if capture { 2 * shape.far.len() } else { 1 };
        let budget = if capture { u32::MAX } else { shape.budget };
        let mut farther = [None; 2];
        for _ in 0..rounds {
            let Some(slice) = atlas.far.step(&sight, budget) else { continue };
            let p = Projection::at(slice.grid, shape.far[slice.level], camera.eye);
            let map = slice.level + 1;
            atlas.far.batch.append(&self.terrain.meshes, camera.eye, instances, draws, EYES[map], Faces::Sun(p.light));
            plan.parts.push(Part { map, tile: slice.tile, first: slice.first });
            farther[slice.level] = Some(p.matrix);
        }

        globals.sun_matrix = shape.place(0, projection.matrix).to_cols_array_2d();
        globals.shadows = [strength, 1.0 / size as f32, f32::from(actors), 0.0];
        globals.shadow_extent = [WIDTH as f32 / size as f32, FADE_START, FADE_END, FADE_END];
        let [width, height] = shape.size().map(|n| 1.0 / n as f32);
        let mut cascades = [[0.0; 4]; 4];
        cascades[0] = [0.0, 0.0, width, height];
        cascades[3] = [camera.eye.y as f32, FADE_END, FADE_START, f32::from(p.medium == Medium::Water)];
        for (i, (level, grid, reach)) in atlas.far.usable(&sight).enumerate() {
            cascades[0][i] = (WIDTH / level.width) as f32;
            cascades[i + 1] = farther_map(&shape, level, grid, &projection.grid, camera.eye);
            if i == 0 {
                cascades[3][1] = reach;
            }
            cascades[3][2] = 0.8 * reach;
            globals.shadow_extent[3] = reach;
        }
        globals.cascades = cascades;

        let mut caster = *globals;
        caster.shadows = [0.0, 0.0, 0.0, super::view::CASTER];
        let near =
            (actors || plan.tint.is_some() || plan.parts.iter().any(|p| p.map == 0)).then_some(projection.matrix);
        for (matrix, uniforms) in [near, farther[0], farther[1]].into_iter().zip(&self.views.casters) {
            if let Some(matrix) = matrix {
                caster.view_proj = matrix.to_cols_array_2d();
                uniforms.write(&self.queue, &caster);
            }
        }
        self.sun.shining = true;
        Some(plan)
    }

    pub(super) fn draw_sun(&self, encoder: &mut super::submission::Recording, plan: Plan, stats: &mut RenderStats) {
        let atlas = self.sun.atlases[plan.slot].as_ref().unwrap();
        let depth = |view, load| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations { load, store: wgpu::StoreOp::Store }),
            stencil_ops: None,
        };
        if !plan.parts.is_empty() {
            let load = if plan.blank { wgpu::LoadOp::Clear(1.0) } else { wgpu::LoadOp::Load };
            let mut pass = encoder.begin(
                super::submission::Phase::Sun,
                wgpu::RenderPassDescriptor {
                    label: Some("sun terrain"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(depth(&atlas.view, load)),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                },
            );
            let size = atlas.shape.tile;
            for part in &plan.parts {
                let [x, y] = atlas.shape.origin(part.tile);
                pass.set_viewport(x as f32, y as f32, size as f32, size as f32, 0.0, 1.0);
                pass.set_scissor_rect(x, y, size, size);
                if part.first {
                    pass.set_pipeline(&self.sun.clear);
                    pass.draw(0..3, 0..1);
                }
                pass.set_bind_group(0, &self.views.casters[part.map].group, &[]);
                pass.set_bind_group(1, &self.blocks_bg, &[]);
                stats.shadow_quads += if part.map == 0 {
                    auxiliary::draw(self, &mut pass, &self.sun.pipelines, Eye::Sun)
                } else {
                    self.draw_farther(&mut pass, EYES[part.map])
                };
            }
        }
        if plan.parts.iter().any(|p| p.map == 0) {
            stats.shadow_refreshes += 1;
        } else {
            stats.shadow_hits += 1;
        }
        if let (Some(list), Some(tint)) = (&plan.tint, &atlas.tint) {
            stats.shadow_quads += self.draw_tint(encoder, list, &tint.view);
        }
        if plan.actors {
            let (_, actors) = self.sun.actors.as_ref().unwrap();
            let mut pass = encoder.begin(
                super::submission::Phase::ActorShadows,
                wgpu::RenderPassDescriptor {
                    label: Some("sun actors"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(depth(actors, wgpu::LoadOp::Clear(1.0))),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                },
            );
            pass.set_bind_group(0, &self.views.casters[0].group, &[]);
            pass.set_bind_group(1, &self.blocks_bg, &[]);
            self.entities.draw_casters(&mut pass);
            self.block_models.draw_casters(&mut pass);
        }
    }

    /// The translucent terrain into the tint map, from the light and without
    /// depth, faces toward the light only (tint_map.wgsl).
    fn draw_tint(
        &self,
        encoder: &mut super::submission::Recording,
        list: &[(u32, u32, u8)],
        view: &wgpu::TextureView,
    ) -> u64 {
        let mut pass = encoder.begin(
            super::submission::Phase::Tint,
            wgpu::RenderPassDescriptor {
                label: Some("sun tint"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(TINT_CLEAR), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            },
        );
        let Some(pipeline) = self.sun.tinting.as_ref().filter(|_| !list.is_empty()) else { return 0 };
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, &self.views.casters[0].group, &[]);
        pass.set_bind_group(1, &self.blocks_bg, &[]);
        pass.set_index_buffer(self.quad_indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        let (mut page, mut total) = (None, 0);
        for &(place, instance, mask) in list {
            let mesh = &self.terrain.meshes[place];
            let offsets = &mesh.offsets[super::TRANSLUCENT * 6..super::TRANSLUCENT * 6 + 7];
            super::face_runs(offsets, mask, |first, quads| {
                if page != Some(mesh.alloc.page) {
                    pass.page(self.terrain.arena.bind_group(mesh.alloc.page));
                    page = Some(mesh.alloc.page);
                }
                let base = (mesh.alloc.offset + first) * 4;
                pass.draw_indexed(0..quads * 6, base as i32, instance..instance + 1);
                total += u64::from(quads);
            });
        }
        total
    }

    /// Solid blocks and leaves. Grass and flowers are smaller than a texel
    /// of a farther map.
    fn draw_farther(&self, pass: &mut super::submission::Pass<'_>, eye: Eye) -> u64 {
        pass.set_index_buffer(self.quad_indices.slice(..), wgpu::IndexFormat::Uint32);
        pass.set_vertex_buffer(0, self.instances.slice(..));
        let mut quads = 0;
        for (pipeline, kind) in self.sun.pipelines.iter().zip(KINDS).filter(|(_, kind)| *kind != super::CROSS) {
            pass.set_pipeline(pipeline);
            quads += self.draws.draw(eye, kind, pass, &self.terrain.arena);
        }
        quads
    }
}

/// A farther map for sun.wgsl, which reaches it from the nearest map's
/// matrix: a turn about z, the maps' ratio of widths, then this offset.
fn farther_map(shape: &Shape, level: &Level, grid: Grid, near: &Grid, eye: DVec3) -> [f32; 4] {
    let matrix = shape.place(level.tile, Projection::at(grid, level.width, eye).matrix);
    let turn = f64::from(grid.turn(near).unwrap_or(0)) * TURN;
    matrix.w_axis.truncate().extend(turn as f32).to_array()
}

#[cfg(test)]
mod tests {
    use super::super::arena::Allocation;
    use super::*;
    use glam::Vec2;

    const NOON: Vec3 = Vec3::new(0.0, 0.970_142_5, 0.242_535_63);

    fn shapes() -> impl Iterator<Item = Shape> {
        let limits = [2048, 3072, 4096, 16384];
        [Quality::Medium, Quality::High].into_iter().flat_map(move |level| {
            limits.into_iter().flat_map(move |limit| [96.0, 512.0].map(|view| Shape::new(level, view, limit)))
        })
    }

    /// Every width with the tile sizes it is drawn at.
    fn maps() -> impl Iterator<Item = (f64, u32)> {
        shapes().flat_map(|s| s.far.iter().copied().chain([WIDTH]).map(move |width| (width, s.tile)))
    }

    /// The sun or moon `steps` quarter degrees along its orbit.
    fn orbit(steps: f64) -> Vec3 {
        let (y, x) = (steps * TURN).sin_cos();
        DVec3::new(x, y, 0.25).normalize().as_vec3()
    }

    fn mesh(quads: u32, revision: u64) -> ChunkMesh {
        let mut offsets = [0; crate::mesh::PASSES * 6 + 1];
        offsets[super::super::OPAQUE * 6 + 1..].fill(quads);
        ChunkMesh {
            alloc: Allocation { page: 0, offset: 0, len: quads },
            quads,
            tints: 0,
            offsets,
            turned_passes: 0,
            centres: Box::default(),
            cutout_layers: Box::default(),
            water: Default::default(),
            revision,
        }
    }

    /// A flat world of `side` by `side` sections round the origin.
    fn world(side: i32, quads: u32) -> Meshes {
        let mut meshes = Meshes::default();
        for i in 0..side * side {
            let chunk = IVec3::new(i % side - side / 2, 0, i / side - side / 2);
            meshes.insert(MeshKey { chunk, part: 0 }, mesh(quads, i as u64 + 1));
        }
        meshes
    }

    fn sight(meshes: &Meshes, eye: DVec3, light: Vec3) -> Sight<'_> {
        let newest = meshes.keys().iter().map(|k| meshes[meshes.find(k).unwrap()].revision).max().unwrap_or(0);
        Sight { eye, light, meshes, mark: (newest, meshes.keys().len()) }
    }

    /// Steps until nothing is due, and returns the slices.
    fn settle(far: &mut Far, sight: &Sight<'_>, budget: u32) -> Vec<Slice> {
        let mut slices = Vec::new();
        for _ in 0..10_000 {
            let idle = far.levels.iter().all(|l| l.rest == 0);
            match far.step(sight, budget) {
                Some(slice) => slices.push(slice),
                None if idle => return slices,
                None => {}
            }
        }
        panic!("the maps never settle");
    }

    #[test]
    fn every_shape_fits_its_device_and_keeps_whole_texel_steps() {
        for limit in [2048, 3072, 4096, 8192] {
            for level in [Quality::Medium, Quality::High] {
                let shape = Shape::new(level, 128.0, limit);
                assert!(shape.size().iter().all(|&n| n <= limit), "{shape:?}");
                assert_eq!(shape.tile % STEPS, 0);
                // The maps and the spare.
                let tiles = shape.far.len() as u32 + 2;
                assert!(shape.across[0] * shape.across[1] >= tiles);
                for tile in 0..tiles {
                    let [x, y] = shape.origin(tile);
                    let corner = shape.place(tile, Mat4::IDENTITY).transform_point3(Vec3::new(-1.0, 1.0, 0.0));
                    let [w, h] = shape.size().map(|n| n as f32);
                    assert!((corner.x * w - x as f32).abs() < 0.01 && (corner.y * h - y as f32).abs() < 0.01);
                }
            }
        }
        assert_eq!(Shape::new(Quality::Medium, 128.0, 16384).tile, 1280);
    }

    /// sun.wgsl reaches a farther map from the nearest one's matrix. That
    /// has to land where the map was drawn, also once the light and the eye
    /// have moved on.
    #[test]
    fn farther_maps_are_a_small_turn_and_an_offset_from_the_nearest() {
        let far = DVec3::new(-29_999_950.5, 85.1, 29_999_920.1);
        for shape in shapes() {
            for (eye, steps) in [(DVec3::ZERO, 60.0), (far, 350.0), (far, 700.0)] {
                for (turn, moved) in [(0.0, DVec3::ZERO), (7.0, DVec3::new(9.0, -3.0, 11.0)), (-12.0, DVec3::X * 20.0)]
                {
                    let light = orbit(steps);
                    let near = Projection::new(eye, light);
                    let sun_matrix = shape.place(0, near.matrix);
                    for (i, &width) in shape.far.iter().enumerate() {
                        let grid = Grid::new(eye - moved, orbit(steps - turn), width);
                        let tile = i as u32 + 1;
                        let level = Level { width, tile, cache: Cache::default(), seen: None, rest: 0 };
                        let [x, y, z, w] = farther_map(&shape, &level, grid, &near.grid, eye);
                        let scale = (WIDTH / width) as f32;
                        let drawn = shape.place(tile, Projection::at(grid, width, eye).matrix);
                        for rel in [Vec3::ZERO, Vec3::new(150.0, -40.0, 90.0), Vec3::new(-30.0, 70.0, -140.0)] {
                            // `sun_far` in sun.wgsl.
                            let turned =
                                rel + w * Vec3::new(rel.y, -rel.x, 0.0) - 0.5 * w * w * rel.truncate().extend(0.0);
                            let at = sun_matrix.transform_vector3(turned) * scale + Vec3::new(x, y, z);
                            let error = (at - drawn.transform_point3(rel)).abs();
                            let texels = error.truncate() * Vec2::from(shape.size().map(|n| n as f32));
                            assert!(texels.max_element() < 0.05, "{width}: {texels} texels");
                            assert!(error.z < 0.00002, "{width}: {} deep", error.z);
                        }
                    }
                }
            }
        }
        let shader = include_str!("shaders/sun.wgsl");
        assert!(shader.contains(&format!("const SUN_DEPTH: f32 = {:.1};", TOWARD + BEHIND)));
        // Snapping moves a map by under a step, 4% of the depth toward the light.
        let toward = TOWARD / (TOWARD + BEHIND);
        assert!(shader.contains("const SUN_TOWARD: f32 = 0.71;") && 0.71 < toward - 0.04);
    }

    /// No pixel reads past the edge of a map, whatever the eye did since it
    /// was drawn.
    #[test]
    fn a_map_holds_everything_in_its_reach() {
        for shape in shapes() {
            for &width in shape.far {
                let mut level = Level { width, tile: 1, cache: Cache::default(), seen: None, rest: 0 };
                level.cache.grid = Some(Grid::new(DVec3::ZERO, NOON, width));
                let still = level.reach(DVec3::ZERO);
                assert!(still > if width > 300.0 { 140.0 } else { 70.0 }, "{width} reaches {still}");
                for moved in [0.0, 0.7, 1.2, 3.0] {
                    let eye = DVec3::new(1.0, 0.0, -1.0) * moved * level.step();
                    let reach = level.reach(eye);
                    // Ordinary travel never moves the fade.
                    assert!(moved > 1.2 || reach == still);
                    let map = Projection::at(level.cache.grid.unwrap(), width, eye);
                    for i in 0..64 {
                        let a = f64::from(i) * 2.4;
                        let y = f64::from(i) / 31.5 - 1.0;
                        let dir = DVec3::new(a.cos() * (1.0 - y * y).max(0.0).sqrt(), y, 0.0)
                            + DVec3::Z * a.sin() * (1.0 - y * y).max(0.0).sqrt();
                        let p = map.matrix.transform_point3(dir.as_vec3() * reach);
                        assert!(p.truncate().abs().max_element() < 0.995, "{width}, {moved}: {p}");
                        assert!((0.0..1.0).contains(&p.z), "{width}, {moved}: {p}");
                    }
                }
            }
        }
    }

    #[test]
    fn farther_maps_are_drawn_whole_in_the_spare_tile_within_the_budget() {
        let meshes = world(20, 1000);
        let eye = DVec3::new(0.0, 70.0, 0.0);
        let now = sight(&meshes, eye, NOON);
        let mut far = Far::new(HIGH[0]);
        assert_eq!(far.usable(&now).count(), 0);
        let mut shown = Vec::new();
        let mut counts = [0; 2];
        while let Some(slice) = far.step(&now, 8000) {
            counts[slice.level] += 1;
            assert_eq!(slice.first, counts[slice.level] == 1);
            // Never a tile that is in use while it's drawn, and one map a frame.
            assert!(!shown.contains(&slice.tile));
            let quads: u32 = far.batch.places.iter().map(|&p| casts(&meshes[p])).sum();
            assert!(quads < 8000 + 500, "{quads}");
            let usable: Vec<_> = far.usable(&now).map(|(level, ..)| level.tile).collect();
            assert!(usable.len() <= shown.len() + 1);
            shown = usable;
        }
        assert!(counts[0] > 1 && counts[1] > counts[0], "{counts:?}");
        assert_eq!(shown.len(), 2);
        assert!(!shown.contains(&far.spare) && !shown.contains(&0));
        for level in &far.levels {
            let p = Projection::at(level.cache.grid.unwrap(), level.width, eye);
            let inside = meshes.keys().iter().filter(|k| {
                p.intersects((k.origin().as_dvec3() - eye).as_vec3() + Vec3::splat(16.0), Vec3::splat(HALF))
            });
            assert_eq!(level.cache.revisions.len(), inside.count());
        }
    }

    #[test]
    fn farther_maps_wait_for_steps_of_the_light_and_the_eye() {
        let meshes = world(20, 100);
        let eye = DVec3::new(0.3, 70.0, 0.1);
        let mut far = Far::new(MEDIUM[0]);
        settle(&mut far, &sight(&meshes, eye, orbit(200.0)), u32::MAX);
        // Back and forth over a snapping line, and one step of a high sun.
        for x in [1.0, 5.5, 4.5, 5.5, 0.0] {
            assert_eq!(settle(&mut far, &sight(&meshes, eye + DVec3::X * x, orbit(200.0)), u32::MAX), []);
        }
        assert_eq!(settle(&mut far, &sight(&meshes, eye, orbit(201.0)), u32::MAX), []);
        assert_eq!(settle(&mut far, &sight(&meshes, eye + DVec3::X * 9.0, orbit(201.0)), u32::MAX).len(), 1);
        assert_eq!(settle(&mut far, &sight(&meshes, eye + DVec3::X * 9.0, orbit(204.0)), u32::MAX).len(), 1);
        // A low sun moves a shadow's end fast.
        let mut low = Far::new(MEDIUM[0]);
        settle(&mut low, &sight(&meshes, eye, orbit(20.0)), u32::MAX);
        assert_eq!(settle(&mut low, &sight(&meshes, eye, orbit(21.0)), u32::MAX).len(), 1);
        // The old map serves until then, but not after a jump in either.
        assert_eq!(low.usable(&sight(&meshes, eye, orbit(25.0))).count(), 1);
        assert_eq!(low.usable(&sight(&meshes, eye, orbit(60.0))).count(), 0);
        assert_eq!(low.usable(&sight(&meshes, eye + DVec3::Z * 500.0, orbit(21.0))).count(), 0);
    }

    #[test]
    fn farther_maps_follow_edits_after_a_rest() {
        let mut meshes = world(20, 100);
        let eye = DVec3::new(0.0, 70.0, 0.0);
        let mut far = Far::new(MEDIUM[0]);
        settle(&mut far, &sight(&meshes, eye, NOON), u32::MAX);
        let near = MeshKey { chunk: IVec3::ZERO, part: 0 };
        let distant = MeshKey { chunk: IVec3::new(40, 0, 0), part: 0 };
        meshes.insert(distant, mesh(100, 1000));
        assert_eq!(settle(&mut far, &sight(&meshes, eye, NOON), u32::MAX), [], "a chunk past the map's edge");
        meshes.remove(&near);
        meshes.insert(near, mesh(100, 1001));
        assert_eq!(settle(&mut far, &sight(&meshes, eye, NOON), u32::MAX).len(), 1);
        // A mesh that changes every frame can't keep the map at work.
        let mut slices = 0;
        for i in 0..100 {
            meshes.remove(&near);
            meshes.insert(near, mesh(100, 2000 + i));
            slices += usize::from(far.step(&sight(&meshes, eye, NOON), u32::MAX).is_some());
        }
        assert!((1..=100 / REST as usize + 1).contains(&slices), "{slices}");
        // A mesh that goes while its map is at work is left out, then noticed.
        far.hurry();
        far.invalidate();
        let first = far.step(&sight(&meshes, eye, NOON), 200).unwrap();
        assert!(first.first && far.work.is_some());
        let gone = *far.work.as_ref().unwrap().todo.last().map(|(key, _)| key).unwrap();
        meshes.remove(&gone);
        settle(&mut far, &sight(&meshes, eye, NOON), 200);
        assert!(far.levels[0].cache.revisions.iter().all(|(key, _)| *key != gone));
        // A screenshot skips the rest.
        meshes.insert(gone, mesh(100, 5000));
        far.hurry();
        assert!(far.step(&sight(&meshes, eye, NOON), u32::MAX).is_some());
        assert!(far.levels[0].cache.revisions.contains(&(gone, 5000)));
        // New art over a world that has just emptied still wipes its shadows.
        let empty = Meshes::default();
        far.invalidate();
        assert_eq!(settle(&mut far, &sight(&empty, eye, NOON), u32::MAX).len(), 1);
        assert!(far.levels[0].cache.revisions.is_empty());
    }

    /// A pack can animate leaves. The map still has to get finished.
    #[test]
    fn animated_leaves_cannot_hold_a_farther_map_back() {
        let mut meshes = Meshes::default();
        for i in 0..40 {
            let mut leaves = mesh(100, i as u64 + 1);
            leaves.cutout_layers = Box::new([7]);
            meshes.insert(MeshKey { chunk: IVec3::new(i % 8 - 4, 0, i / 8 - 2), part: 0 }, leaves);
        }
        let now = sight(&meshes, DVec3::ZERO, NOON);
        let mut far = Far::new(MEDIUM[0]);
        let mut whole = 0;
        for _ in 0..200 {
            far.repaint(7);
            far.repaint(9);
            let busy = far.work.is_some();
            far.step(&now, 200);
            whole += usize::from(busy && far.work.is_none());
        }
        assert!(whole > 2, "{whole}");
        assert_eq!(far.usable(&now).count(), 1);
        settle(&mut far, &now, 200);
        assert_eq!(settle(&mut far, &now, 200), [], "still drawing after the last change");
    }

    #[test]
    fn the_tile_clear_is_valid_wgsl() {
        let module = naga::front::wgsl::parse_str(CLEAR_WGSL).unwrap();
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
            .validate(&module)
            .unwrap();
    }

    #[test]
    fn ordinary_light_survives_skyless_dimensions_rain_darkness_and_night_vision() {
        assert_eq!(strength(true, true, 1.0, 0.0, 0.0, 1.0), 1.0);
        assert_eq!(strength(true, true, 1.0, 0.3, 0.0, 1.0), 0.7);
        assert_eq!(strength(true, true, 1.0, 1.0, 0.0, 1.0), 0.0);
        assert_eq!(strength(true, true, 1.0, 0.0, 1.0, 1.0), 0.0);
        // Moonlight casts a gentler shadow under the same rules.
        assert_eq!(strength(true, true, -1.0, 0.0, 0.0, 1.0), MOON);
        assert_eq!(strength(true, true, -1.0, 1.0, 0.0, 1.0), 0.0);
        assert_eq!(strength(true, true, -1.0, 0.0, 1.0, 1.0), 0.0);
        for horizon in [0.0, HORIZON, -HORIZON] {
            assert_eq!(strength(true, true, horizon, 0.0, 0.0, 1.0), 0.0);
            assert_eq!(shadow_light(Vec3::new(1.0, horizon, 0.2), None), None);
        }
        assert_eq!(strength(true, false, 1.0, 0.0, 0.0, 1.0), 0.0);
        assert_eq!(strength(false, true, 1.0, 0.0, 0.0, 1.0), 0.0);
    }

    /// Java's phases: full, waning to new on the fourth night, waxing back.
    /// A new moon keeps a trace of shade, and the sun ignores the moon.
    #[test]
    fn moon_shadows_follow_the_phase_and_a_full_moon_is_unchanged() {
        assert_eq!(moon_light(0), 1.0);
        assert_eq!(moon_light(4), NEW_MOON);
        assert_eq!(moon_light(8), moon_light(0));
        for phase in 1..4 {
            assert!(moon_light(phase) < moon_light(phase - 1), "waning in phase {phase}");
            assert_eq!(moon_light(phase), moon_light(8 - phase), "waxing in phase {}", 8 - phase);
        }
        assert_eq!(strength(true, true, -1.0, 0.0, 0.0, moon_light(0)), MOON);
        assert!((strength(true, true, -1.0, 0.0, 0.0, moon_light(4)) - MOON * NEW_MOON).abs() < 1e-6);
        assert_eq!(strength(true, true, 1.0, 0.0, 0.0, moon_light(4)), 1.0);
    }

    /// The tint map's depths, less the eye's, and the faces it draws.
    #[test]
    fn the_tint_map_agrees_with_its_shaders_and_draws_the_lit_faces() {
        let depth = TOWARD / (TOWARD + BEHIND);
        let eye = format!("const TINT_EYE: f32 = {depth};");
        assert!(include_str!("shaders/tint.wgsl").contains(&eye), "tint.wgsl: {eye}");
        let eye = format!("const TINT_MAP_EYE: f32 = {depth};");
        assert!(include_str!("shaders/tint_map.wgsl").contains(&eye), "tint_map.wgsl: {eye}");
        assert!(TINT_CLEAR.a as f32 > 1.0 - depth, "the clear depth lies past every face");
        // +X -X +Y -Y +Z -Z.
        assert_eq!(lit_faces(NOON), 0b01_0101);
        assert_eq!(lit_faces(Vec3::new(0.3, -0.9, -0.3)), 0b10_1001);
        assert_eq!(lit_faces(Vec3::new(-0.6, 0.8, 0.0)), 0b01_0110);
    }

    #[test]
    fn snapped_texels_dont_swim_at_the_world_border_or_when_the_anchor_changes() {
        for eye in [DVec3::ZERO, DVec3::new(-29_999_950.51, 85.1, 29_999_920.09)] {
            for sun in [Vec3::Y, Vec3::new(-0.8, 0.52, 0.04).normalize()] {
                let sample = eye + DVec3::new(4.4, 3.1, 2.0);
                for (width, size) in maps() {
                    let uv = |p| {
                        let map = Projection::at(Grid::new(p, sun, width), width, p);
                        map.matrix.transform_point3((sample - p).as_vec3())
                    };
                    for dx in [0.0005, 0.005, 0.25, 1.5, 3.125, 40.0] {
                        let delta = (uv(eye) - uv(eye + DVec3::X * dx)).truncate() * size as f32 * 0.5;
                        assert!((delta - delta.round()).abs().max_element() < 0.0005, "{width}: {delta}");
                    }
                }
            }
        }
    }

    #[test]
    fn visible_receivers_keep_their_offscreen_casters() {
        for sun in [Vec3::Y, Vec3::new(0.8, 0.6, 0.0), Vec3::new(-0.8, 0.05, 0.6).normalize()] {
            let p = Projection::new(DVec3::ZERO, sun);
            for x in -4..=4 {
                for y in -3..=3 {
                    let receiver = Vec3::new(x as f32, y as f32, -8.0);
                    for i in 0..=60 {
                        let caster = receiver + p.light * (i as f32 * 2.0);
                        let center = (caster / 32.0).floor() * 32.0 + Vec3::splat(16.0);
                        assert!(p.intersects(center, Vec3::splat(HALF)), "lost {caster} at {center}");
                    }
                }
            }
            assert!(!p.intersects(Vec3::Y * -160.0, Vec3::splat(HALF)));
            assert!(!p.intersects(p.light * 280.0, Vec3::splat(HALF)));
        }
    }

    #[test]
    fn grid_reuses_daylight_between_steps_and_rebuilds_for_edits_and_unloads() {
        let grid = Projection::new(DVec3::ZERO, Vec3::Y).grid;
        let mut cache = Cache::default();
        let key = MeshKey { chunk: IVec3::X, part: 0 };
        let a = [(key, 7)];
        let b = [(key, 8)];
        assert!(cache.update(grid, &a));
        for tick in 1..=7 {
            let theta = tick as f32 * std::f32::consts::TAU / 24_000.0;
            let p = Projection::new(DVec3::ZERO, Vec3::new(theta.sin(), theta.cos(), 0.0));
            assert!(!cache.update(p.grid, &a));
        }
        assert!(cache.update(grid, &b));
        assert!(cache.update(grid, &[]));
        cache.grid = None; // Pack/mip invalidation.
        assert!(cache.update(grid, &[]));
    }

    #[test]
    fn distant_poses_do_not_activate_the_actor_pass() {
        let p = Projection::new(DVec3::ZERO, Vec3::Y);
        let mut r = Runs::default();
        r.triangles(Some(&p), &[[99.0, 0.0, 0.0]; 36], |v| *v);
        assert!(r.0.is_empty());
        let mut v = [[99.0, 0.0, 0.0]; 81];
        v[36..].fill([2.0, 3.0, 1.0]);
        r.triangles(Some(&p), &v, |v| *v);
        assert_eq!(r.0.len(), 1);
        assert_eq!(r.0[0], 36..81);
        r.boxes(Some(&p), &[48.0, 40.5, 0.0, 100.0], |&x| {
            ([[0.0, 0.0, 1.0, x], [0.0, 1.0, 0.0, 2.0], [-1.0, 0.0, 0.0, 0.0]], [-1.0; 4], [1.0; 4])
        });
        assert_eq!(r.0.len(), 1);
        assert_eq!(r.0[0], 1..3);
        for i in 3..1000 {
            r.push(i * 2..i * 2 + 1);
        }
        assert_eq!(r.0.len(), Runs::LIMIT);
        assert_eq!(r.0.last().unwrap().end, 1999);
    }
}
