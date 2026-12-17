//! A world-aligned shadow grid per view. Terrain depth can survive camera
//! turns and time between sun steps. A separate, shared attachment holds
//! only the current poses. No terrain depth copies or motion trails.

use super::{
    CHUNK_SIZE, DEPTH_FORMAT, FrameParams, Globals, MeshKey, Quality, RenderStats, Renderer,
    auxiliary::{self, Batch, Faces},
    draws::Eye,
    tex,
    view::Camera,
};
use glam::{DVec3, IVec3, Mat4, Vec3, Vec4};
use std::ops::Range;

const HALF: f32 = CHUNK_SIZE as f32 / 2.0 + 1.0; // Include model overhang.
const WIDTH: f64 = 80.0;
const TOWARD: f32 = 160.0;
const BEHIND: f32 = 48.0;
const FADE_START: f32 = 25.0;
// 1.25 blocks for snapping, the rest for receiver bias and filtered taps.
const FADE_END: f32 = WIDTH as f32 / 2.0 - 3.0;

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

fn strength(enhanced: bool, sky: bool, elevation: f32, rain: f32, night_vision: f32) -> f32 {
    if !enhanced || !sky {
        return 0.0;
    }
    // Keep the accessibility of full Night Vision and the storm lightmap.
    let t = ((elevation - 0.025) / 0.305).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t) * (1.0 - rain) * (1.0 - night_vision)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Grid {
    direction: [i32; 2],
    anchor: IVec3,
}

pub(super) struct Projection {
    grid: Grid,
    light: Vec3,
    matrix: Mat4,
    abs: [Vec3; 3],
}

impl Projection {
    pub fn new(eye: DVec3, sun: Vec3) -> Self {
        // A quarter-degree step along the solar orbit. Quantise its
        // inclination separately so one axis never races the other.
        let step = std::f64::consts::TAU / 1440.0;
        let s = sun.as_dvec3();
        let direction = [s.y.atan2(s.x), s.z.atan2(s.truncate().length())].map(|a| (a / step).round() as i32);
        let [(y, x), (z, h)] = direction.map(|a| (f64::from(a) * step).sin_cos());
        let d = DVec3::new(h * x, h * y, z);
        let axis = if d.z.abs() < 0.95 { DVec3::Z } else { DVec3::Y };
        let u = axis.cross(d).normalize();
        let v = d.cross(u);
        // Exactly 32 texels on Medium and 48 on High. Snap all axes in
        // world space in f64, then bring the tiny residual to camera space.
        let step = WIDTH / 32.0;
        let projected = DVec3::new(eye.dot(u), eye.dot(v), eye.dot(d));
        let anchor = (projected / step).round().as_ivec3();
        let delta = (projected - anchor.as_dvec3() * step).as_vec3();
        let light = d.as_vec3();
        let matrix = Mat4::from_cols(
            u.as_vec3().extend(delta.x) / (WIDTH as f32 * 0.5),
            v.as_vec3().extend(delta.y) / (WIDTH as f32 * 0.5),
            (-light).extend(TOWARD - delta.z) / (TOWARD + BEHIND),
            Vec4::W,
        )
        .transpose();
        let abs = std::array::from_fn(|i| matrix.row(i).truncate().abs());
        Self { grid: Grid { direction, anchor }, light, matrix, abs }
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

struct Map {
    size: u32,
    view: wgpu::TextureView,
    cache: Cache,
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

impl Map {
    fn new(device: &wgpu::Device, size: u32, label: &'static str) -> Self {
        let view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&Default::default());
        Self { size, view, cache: Cache::default() }
    }
}

pub(super) struct Sun {
    pipelines: [wgpu::RenderPipeline; 3],
    maps: Vec<Option<Map>>,
    actors: Option<Map>,
    batch: Batch,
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
        Self { pipelines: [solid, cutout.clone(), cutout], maps: Vec::new(), actors: None, batch: Batch::default() }
    }

    pub fn invalidate(&mut self) {
        for map in self.maps.iter_mut().flatten() {
            map.cache.grid = None;
        }
    }

    pub fn changed_cutout(&mut self, layer: u16) {
        for map in self.maps.iter_mut().flatten() {
            if map.cache.layers.contains(layer) {
                map.cache.grid = None;
            }
        }
    }

    pub fn retain_views(&mut self, count: usize) {
        self.maps.truncate(count);
        if count == 0 {
            self.actors = None;
        }
    }

    pub fn bytes(&self) -> u64 {
        self.maps.iter().flatten().chain(&self.actors).map(|m| u64::from(m.size).pow(2) * 4).sum()
    }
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

pub(super) struct Plan {
    slot: usize,
    refresh: bool,
    actors: bool,
}

impl Renderer {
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
        let level = if p.enhanced_graphics && self.sun_supported { p.sun_shadows } else { Quality::Off };
        let strength = strength(p.enhanced_graphics, p.dimension.has_sky(), p.sun_dir.y, p.rain, p.night_vision);
        // The dimension, time, rain, and quality are shared. Night vision
        // and visibility, in contrast, can differ from one eye to another.
        if level == Quality::Off || !p.dimension.has_sky() || p.sun_dir.y <= 0.025 || p.rain >= 1.0 {
            self.clear_sun();
            return None;
        }
        if strength < 0.001 || self.visible.is_empty() {
            return None;
        }
        let size = if level == Quality::High { 1536 } else { 1024 };
        let projection = Projection::new(camera.eye, p.sun_dir);
        self.sun.batch.select(&self.meshes, camera.eye, |center, _| projection.intersects(center, Vec3::splat(HALF)));
        if self.sun.batch.chunks.is_empty() {
            return None;
        }
        let actors = p.entity_shadows && (self.entities.has_casters() || self.block_models.has_casters());
        if self.sun.maps.len() <= slot {
            self.sun.maps.resize_with(slot + 1, || None);
        }
        let cached = &mut self.sun.maps[slot];
        if cached.as_ref().is_none_or(|map| map.size != size) {
            *cached = Some(Map::new(&self.device, size, "sun terrain depth"));
        }
        if !p.entity_shadows || self.sun.actors.as_ref().is_some_and(|m| m.size != size) {
            self.sun.actors = None;
        }
        if actors && self.sun.actors.is_none() {
            self.sun.actors = Some(Map::new(&self.device, size, "sun actor depth"));
        }
        let map = cached.as_mut().unwrap();
        self.views.set_sun(&self.device, Some(&map.view), self.sun.actors.as_ref().map(|m| &m.view));
        let refresh = map.cache.update(projection.grid, &self.sun.batch.chunks);
        if refresh {
            map.cache.layers = Layers::default();
            for &place in &self.sun.batch.places {
                for &layer in &self.meshes[place].cutout_layers {
                    map.cache.layers.insert(layer);
                }
            }
            let (instances, draws) = (&mut self.instance_scratch, &mut self.draws);
            self.sun.batch.append(&self.meshes, camera.eye, instances, draws, Eye::Sun, Faces::Sun(projection.light));
        }
        globals.sun_matrix = projection.matrix.to_cols_array_2d();
        globals.shadows = [strength, 1.0 / size as f32, f32::from(actors), 0.0];
        globals.shadow_extent = [WIDTH as f32 / size as f32, FADE_START, FADE_END, 0.0];
        if refresh || actors {
            let mut caster = *globals;
            caster.view_proj = globals.sun_matrix;
            caster.shadows = [0.0, 0.0, 0.0, super::view::CASTER];
            self.views.caster.write(&self.queue, &caster);
        }
        Some(Plan { slot, refresh, actors })
    }

    pub(super) fn draw_sun(&self, encoder: &mut super::submission::Recording, plan: Plan, stats: &mut RenderStats) {
        let map = self.sun.maps[plan.slot].as_ref().unwrap();
        let depth = |view, load| wgpu::RenderPassDepthStencilAttachment {
            view,
            depth_ops: Some(wgpu::Operations { load, store: wgpu::StoreOp::Store }),
            stencil_ops: None,
        };
        if plan.refresh {
            let mut pass = encoder.begin(
                super::submission::Phase::Sun,
                wgpu::RenderPassDescriptor {
                    label: Some("sun terrain"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(depth(&map.view, wgpu::LoadOp::Clear(1.0))),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                },
            );
            pass.set_bind_group(0, &self.views.caster.group, &[]);
            pass.set_bind_group(1, &self.blocks_bg, &[]);
            let quads = auxiliary::draw(self, &mut pass, &self.sun.pipelines, Eye::Sun);

            stats.shadow_quads += quads;
            stats.shadow_refreshes += 1;
        } else {
            stats.shadow_hits += 1;
        }
        if plan.actors {
            let actors = self.sun.actors.as_ref().unwrap();
            let mut pass = encoder.begin(
                super::submission::Phase::ActorShadows,
                wgpu::RenderPassDescriptor {
                    label: Some("sun actors"),
                    color_attachments: &[],
                    depth_stencil_attachment: Some(depth(&actors.view, wgpu::LoadOp::Clear(1.0))),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                },
            );
            pass.set_bind_group(0, &self.views.caster.group, &[]);
            pass.set_bind_group(1, &self.blocks_bg, &[]);
            self.entities.draw_casters(&mut pass);
            self.block_models.draw_casters(&mut pass);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordinary_light_survives_skyless_dimensions_rain_darkness_and_night_vision() {
        assert_eq!(strength(true, true, 1.0, 0.0, 0.0), 1.0);
        assert_eq!(strength(true, true, 1.0, 0.3, 0.0), 0.7);
        assert_eq!(strength(true, true, 1.0, 1.0, 0.0), 0.0);
        assert_eq!(strength(true, true, 1.0, 0.0, 1.0), 0.0);
        assert_eq!(strength(true, true, -0.5, 0.0, 0.0), 0.0);
        assert_eq!(strength(true, false, 1.0, 0.0, 0.0), 0.0);
        assert_eq!(strength(false, true, 1.0, 0.0, 0.0), 0.0);
    }

    #[test]
    fn snapped_texels_dont_swim_at_the_world_border_or_when_the_anchor_changes() {
        for eye in [DVec3::ZERO, DVec3::new(-29_999_950.51, 85.1, 29_999_920.09)] {
            for sun in [Vec3::Y, Vec3::new(-0.8, 0.52, 0.04).normalize()] {
                let sample = eye + DVec3::new(4.4, 3.1, 2.0);
                let uv = |p| Projection::new(p, sun).matrix.transform_point3((sample - p).as_vec3());
                for size in [1024.0, 1536.0] {
                    for dx in [0.0005, 0.005, 0.25, 1.5, 3.125] {
                        let delta = (uv(eye) - uv(eye + DVec3::X * dx)).truncate() * size * 0.5;
                        assert!((delta - delta.round()).abs().max_element() < 0.0001, "{delta}");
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
