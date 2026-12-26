//! One optional local reflection per eye. Derive candidate planes from
//! already-meshed geometry, not a scan of the world. No fixed sea level,
//! no history texture shared between players, no recursive water draws.

use super::{
    DEPTH_FORMAT, FrameParams, Frustum, Globals, Quality, RenderStats, Renderer, Viewport,
    auxiliary::{self, Batch, Faces},
    draws::Eye,
    tex,
    view::Camera,
};
use glam::{DVec3, IVec3, Mat4, Vec3};
use voxelcraft::atmosphere::Medium;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;
const OVERSCAN: f32 = 0.90;
const REACH: f32 = 96.0;
const SOURCE_DROP: f32 = 2.0 / 16.0;
const CELL_BUDGET: usize = 2048;
/// How far round the eye water counts toward how open it is.
const OPEN_REACH: f32 = 64.0;

/// A whole horizontal cross-section of the cone from eye to patch
/// must fall inside opaque cells. A single blocked ray cannot prove
/// occlusion. Unknown or stale terrain and exhausted budgets fail open.
fn hidden(
    eye: DVec3,
    shift: Vec3,
    min: Vec3,
    max: Vec3,
    checks: &mut usize,
    mut opaque: impl FnMut(IVec3) -> bool,
) -> bool {
    if min.y > -2.0 || *checks >= CELL_BUDGET {
        return false;
    }
    // The actual eye includes the final view transform. Keep the
    // world-space translation in f64 even at the edge of the map.
    for t in [0.125, 0.25, 0.375, 0.5, 0.75] {
        let a = (eye + shift.lerp(min, t).as_dvec3()).floor().as_ivec3();
        let b = (eye + shift.lerp(max, t).as_dvec3()).floor().as_ivec3();
        let blocked = (a.z..=b.z).all(|z| {
            (a.x..=b.x).all(|x| {
                if *checks >= CELL_BUDGET {
                    return false;
                }
                *checks += 1;
                opaque(IVec3::new(x, a.y, z))
            })
        });
        if blocked {
            return true;
        }
        if *checks >= CELL_BUDGET {
            return false;
        }
    }
    false
}

/// One bounding rectangle per occupied 8 × 8 region of level, skylit
/// surface. A whole ocean chunk takes at most sixteen such entries.
#[derive(Clone, Copy, Default)]
pub(super) struct Patch {
    y: u8,
    min_x: u8,
    min_z: u8,
    max_x: u8,
    max_z: u8,
    area: u8,
}

#[derive(Default)]
pub(super) struct Surfaces {
    patches: Box<[Patch]>,
    /// The shell of a water surface can be seen from below, including
    /// through air pockets. Never widen the solid terrain masks for it.
    pub two_sided: bool,
    pub bank_top: u8,
}

pub(super) fn patches(tops: &[[u32; 4]]) -> Surfaces {
    if tops.is_empty() {
        return Surfaces::default();
    }
    let mut patches = [Patch::default(); 32 * 16];
    let mut two_sided = false;
    for &[a, b, light, _] in tops {
        let drop = (b >> 16) & 31;
        if b >> 31 != 0 || crate::mesh::quad_layer([a, b, 0, 0]) != tex::WATER {
            continue;
        }
        two_sided = true;
        if drop != 2 || light & 15 < 6 {
            continue;
        }
        let y = ((a >> 6) & 63) as u8;
        if !(1..=32).contains(&y) {
            continue;
        }
        let (x, z) = ((a & 31) as u8, ((a >> 12) & 31) as u8);
        let (dx, dz) = ((((a >> 26) & 31) + 1) as u8, (((a >> 21) & 31) + 1) as u8);
        let index = usize::from(y - 1) * 16 + usize::from(x / 8 + 4 * (z / 8));
        let p = &mut patches[index];
        if p.area == 0 {
            p.y = y;
            p.min_x = x;
            p.min_z = z;
        }
        p.min_x = p.min_x.min(x);
        p.min_z = p.min_z.min(z);
        p.max_x = p.max_x.max(x + dx);
        p.max_z = p.max_z.max(z + dz);
        p.area = p.area.saturating_add(dx.saturating_mul(dz));
    }
    Surfaces { two_sided, bank_top: 0, patches: patches.into_iter().filter(|p| p.area != 0).collect() }
}

/// A conservative upper bound for the mirroring pass. Seabed-only
/// chunks can be omitted even if the water plane cuts through their
/// 32-block bounding box. Model positions are signed fixed-point.
pub(super) fn bank_top(mesh: &super::arena::Part<'_>) -> u8 {
    let offsets = &mesh.offsets;
    let mut height = 0;
    for k in [super::OPAQUE, super::CUTOUT, super::CROSS] {
        let range = offsets[k * 6] as usize..offsets[(k + 1) * 6] as usize;
        for &[a, b, _, _] in &mesh.quads[range] {
            let face = a >> 18 & 7;
            let y = a >> 6;
            let upper = if b >> 31 != 0 {
                let extra = if face < 6 && b >> 26 & 31 == 30 { 8 } else { 2 };
                (y & 31) + extra
            } else {
                (y & 63)
                    + match face {
                        0 | 1 => (a >> 21 & 31) + 1,
                        2 | 3 => 0,
                        4 | 5 => (a >> 26 & 31) + 1,
                        _ => 2,
                    }
            };
            height = height.max(upper);
        }
    }
    height as u8
}

/// How open the water round an eye is, from 0 in a pool to 1 at sea. The
/// waves grow with it. It eases over a few seconds, so walking from a pond
/// to the shore never steps the surface.
#[derive(Clone, Copy, Default)]
struct Openness {
    time: Option<f32>,
    value: f32,
}

impl Openness {
    /// The level water within reach, nearer patches counting for more. A
    /// 25-block pool holds about 600 blocks, the disc itself about 4300.
    fn target(patches: impl Iterator<Item = (f32, f32)>) -> f32 {
        let area: f32 =
            patches.map(|(distance, area)| area * (1.0 - (distance / OPEN_REACH).powi(2)).clamp(0.0, 1.0)).sum();
        let t = ((area - 700.0) / 3000.0).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    fn ease(&mut self, target: f32, time: f32) -> f32 {
        self.value = match self.time.replace(time) {
            // A first or held frame shows the settled surface.
            Some(last) if time > last => self.value + (target - self.value).clamp(last - time, time - last) * 0.3,
            Some(last) if time < last => self.value,
            _ => target,
        };
        self.value
    }
}

#[derive(Clone, Copy, Default)]
struct Score {
    area: u32,
    solid_angle: f32,
}

struct Planes {
    // Entry zero includes an eye just above the lowered surface in the
    // same cell. Farther planes are outside the reflection radius anyway.
    scores: [Score; 98],
    fraction: f32,
}

impl Planes {
    fn new(y: f64) -> Self {
        Self { scores: [Score::default(); 98], fraction: y.rem_euclid(1.0) as f32 }
    }

    fn add(&mut self, patch: Patch, origin: Vec3, frustum: &Frustum, hidden: impl FnOnce(Vec3, Vec3) -> bool) {
        let y = origin.y + f32::from(patch.y) - SOURCE_DROP;
        if !(-REACH..-0.02).contains(&y) {
            return;
        }
        let min = Vec3::new(origin.x + f32::from(patch.min_x), y, origin.z + f32::from(patch.min_z));
        let max = Vec3::new(origin.x + f32::from(patch.max_x), y, origin.z + f32::from(patch.max_z));
        if !frustum.intersects(min, max) {
            return;
        }
        let center = (min + max) * 0.5;
        let d2 = center.length_squared().max(16.0);
        if d2 > REACH * REACH || hidden(min, max) {
            return;
        }
        let level = (1.0 - SOURCE_DROP - self.fraction - y).round() as usize;
        let score = &mut self.scores[level];
        score.area += u32::from(patch.area);
        // Projected area decreases with distance squared and incidence.
        score.solid_angle += f32::from(patch.area) * (-y / d2.sqrt()) / d2;
    }

    fn choice(&self, i: usize) -> Option<(f32, f32)> {
        let score = self.scores.get(i)?;
        if score.area < 8 || score.solid_angle <= 0.002 {
            return None;
        }
        let y = 1.0 - SOURCE_DROP - self.fraction - i as f32;
        let gain = ((score.solid_angle - 0.002) / 0.025).min(1.0) * ((-y - 0.02) / 0.35).clamp(0.0, 1.0);
        Some((y, gain))
    }

    fn strongest(&self) -> Option<usize> {
        (0..self.scores.len())
            .filter(|&i| self.choice(i).is_some())
            .max_by(|&a, &b| self.scores[a].solid_angle.total_cmp(&self.scores[b].solid_angle))
    }
}

/// A single plane per view. Stick with the last usable plane across
/// near-ties. Fade through the analytic sky when the other pool wins.
/// The remembered level is an integer world coordinate, not eye-relative.
#[derive(Default)]
struct History {
    level: Option<i32>,
    time: f32,
    gain: f32,
}

impl History {
    fn sample(&mut self, planes: &Planes, eye: f64, time: f32) -> Option<(f32, f32)> {
        let dt = (time - self.time).clamp(0.0, 0.25);
        self.time = time;
        let Some(mut best) = planes.strongest() else {
            self.level = None;
            self.gain = 0.0;
            return None;
        };
        let top = eye.floor() as i32 + 1;
        let old = self.level.and_then(|y| usize::try_from(top - y).ok()).filter(|&i| planes.choice(i).is_some());
        if let Some(i) = old
            && best != i
        {
            if planes.scores[best].solid_angle < 1.5 * planes.scores[i].solid_angle {
                best = i;
            } else if dt > 0.0 {
                self.gain = (self.gain - dt * 8.0).max(0.0);
                if self.gain > 0.0 {
                    return Some((planes.choice(i)?.0, self.gain));
                }
            }
        }
        let (y, target) = planes.choice(best)?;
        self.gain = if self.level.is_none() || dt == 0.0 {
            target
        } else if Some(best) != old {
            0.0
        } else {
            self.gain + (target - self.gain).clamp(-dt * 8.0, dt * 6.0)
        };
        self.level = Some(top - best as i32);
        Some((y, self.gain))
    }
}

fn resolution(vp: Viewport, quality: Quality) -> Option<(u32, u32)> {
    if vp.width < 240 || vp.height < 128 {
        return None;
    }
    let (scale, cap): (f32, f32) = match quality {
        Quality::Off => return None,
        Quality::Medium => (0.5, 640.0),
        Quality::High => (0.75, 960.0),
    };
    let scale = scale.min(cap / vp.width.max(vp.height) as f32);
    let pixels = |a| ((a as f32 * scale).ceil() as u32).max(1);
    Some((pixels(vp.width), pixels(vp.height)))
}

fn reflected_matrix(matrix: Mat4, y: f32) -> Mat4 {
    Mat4::from_scale(Vec3::new(OVERSCAN, OVERSCAN, 1.0))
        * matrix
        * Mat4::from_translation(Vec3::Y * (2.0 * y))
        * Mat4::from_scale(Vec3::new(1.0, -1.0, 1.0))
}

struct Target {
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
    size: (u32, u32),
    quality: Quality,
}

impl Target {
    fn new(device: &wgpu::Device, size: (u32, u32), quality: Quality) -> Self {
        let make = |format, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("reflection"),
                    size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | usage,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                })
                .create_view(&Default::default())
        };
        Self {
            color: make(FORMAT, wgpu::TextureUsages::TEXTURE_BINDING),
            depth: make(DEPTH_FORMAT, wgpu::TextureUsages::empty()),
            size,
            quality,
        }
    }
}

pub(super) struct Water {
    target: Option<Target>,
    /// The reflection texture is scratch space shared by all views.
    /// Keep it if any view this frame could draw a reflection.
    wanted: bool,
    pipelines: [wgpu::RenderPipeline; 3],
    batch: Batch,
    history: Vec<History>,
    open: Vec<Openness>,
}

impl Water {
    #[cfg(all(test, target_os = "linux"))]
    pub(super) fn remembers_view(&self, slot: usize) -> bool {
        slot < self.history.len()
    }

    pub fn new(
        device: &wgpu::Device,
        layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
        buffers: &[Option<wgpu::VertexBufferLayout<'_>>],
    ) -> Self {
        let make = |fs, cull_mode| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("reflected bank"),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers,
                },
                // Reflection reverses winding but preserves the face seen by the eye.
                primitive: wgpu::PrimitiveState { front_face: wgpu::FrontFace::Cw, cull_mode, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let back = Some(wgpu::Face::Back);
        Self {
            target: None,
            wanted: false,
            pipelines: [make("fs_mirror_solid", back), make("fs_mirror_cutout", back), make("fs_mirror_cutout", None)],
            batch: Batch::default(),
            history: Vec::new(),
            open: Vec::new(),
        }
    }
}

impl Renderer {
    pub(super) fn reset_water(&mut self, slot: usize) {
        if let Some(history) = self.water.history.get_mut(slot) {
            *history = History::default();
        }
        if let Some(open) = self.water.open.get_mut(slot) {
            *open = Openness::default();
        }
    }

    pub(super) fn finish_water(&mut self, count: usize) {
        self.water.history.truncate(count);
        self.water.open.truncate(count);
        if !std::mem::take(&mut self.water.wanted) && self.water.target.take().is_some() {
            self.views.set_water(&self.device, None);
        }
    }

    pub(super) fn clear_water(&mut self) {
        self.water.wanted = false;
        self.finish_water(0);
    }

    pub(super) fn prepare_water(
        &mut self,
        slot: usize,
        camera: &Camera,
        vp: Viewport,
        p: &FrameParams,
        globals: &mut Globals,
        world: Option<&crate::world::World>,
    ) -> bool {
        if globals.detail[2] > 0.0 {
            // The whole part stays the Enhanced flag chunk.wgsl tests.
            globals.water[3] = 1.0 + self.openness(slot, camera.eye, p.time);
        }
        if !p.enhanced_graphics || p.reflections == Quality::Off || !p.dimension.has_sun() {
            if let Some(history) = self.water.history.get_mut(slot) {
                *history = History::default();
            }
            return false;
        }
        self.water.wanted = true;
        if self.water.history.len() <= slot {
            self.water.history.resize_with(slot + 1, Default::default);
        }
        let history = &mut self.water.history[slot];
        if p.medium != Medium::Air {
            *history = History::default();
            return false;
        }
        let Some(mut size) = resolution(vp, p.reflections) else { return false };
        let mut planes = Planes::new(camera.eye.y);
        let center = Mat4::from_cols_array_2d(&globals.inv_view_proj).z_axis;
        let shift = center.truncate() / center.w;
        // A pack can replace a full cube with open geometry.
        let terrain = world.filter(|_| self.pack_faces.is_empty() && shift.is_finite());
        let mut checks = 0;
        let mut obscured = 0;
        for v in &self.visible {
            if v.dist2 > (REACH + 28.0).powi(2) {
                break;
            }
            for &patch in &self.terrain.meshes[v.mesh].water.patches {
                planes.add(patch, v.origin.into(), &camera.frustum, |min, max| {
                    let blocked = terrain
                        .is_some_and(|w| hidden(camera.eye, shift, min, max, &mut checks, |c| w.meshed_opaque(c)));
                    obscured += usize::from(blocked);
                    blocked
                });
            }
        }
        self.stats.obscured_water += obscured;
        self.stats.water_cell_checks += checks;
        let Some((y, gain)) = history.sample(&planes, camera.eye.y, p.time) else { return false };
        if gain <= 0.0 {
            return false;
        }
        let matrix = reflected_matrix(camera.matrix, y);
        let frustum = Frustum::new(matrix);
        self.water.batch.select(&self.terrain.meshes, camera.eye, |center, mesh| {
            let radius = super::CHUNK_SIZE as f32 * 0.5;
            let half = Vec3::splat(radius + 1.0);
            center.length_squared() < (REACH + 30.0).powi(2)
                && center.y - radius + f32::from(self.terrain.meshes[mesh].water.bank_top) >= y - 0.006
                && frustum.intersects(center - half, center + half)
        });
        if self.water.batch.chunks.is_empty() {
            return false;
        }
        let (instances, draws) = (&mut self.instance_scratch, &mut self.draws);
        self.water.batch.append(&self.terrain.meshes, camera.eye, instances, draws, Eye::Mirror, Faces::Mirror(y));
        // Reuse a larger allocation across unequal split-screen views. Each
        // eye clears the entire texture and maps normalized coordinates.
        if let Some(old) = &self.water.target
            && old.quality == p.reflections
        {
            size = (size.0.max(old.size.0), size.1.max(old.size.1));
        }
        if self.water.target.as_ref().is_none_or(|t| t.size != size || t.quality != p.reflections) {
            let target = Target::new(&self.device, size, p.reflections);
            self.views.set_water(&self.device, Some(&target.color));
            self.water.target = Some(target);
        }
        globals.water = [y, gain, OVERSCAN, globals.water[3]];
        let mut reflected = *globals;
        reflected.view_proj = matrix.to_cols_array_2d();
        reflected.shadows[3] = super::view::REFLECTION;
        self.views.mirror.write(&self.queue, &reflected);
        true
    }

    /// Over every loaded section, seen or not, so turning the head never
    /// changes the waves.
    fn openness(&mut self, slot: usize, eye: DVec3, time: f32) -> f32 {
        if self.water.open.len() <= slot {
            self.water.open.resize_with(slot + 1, Default::default);
        }
        let meshes = &self.terrain.meshes;
        let near = meshes.keys().iter().enumerate().filter_map(|(place, key)| {
            let origin = (key.origin().as_dvec3() - eye).as_vec3();
            let gap = origin.max(-origin - Vec3::splat(super::CHUNK_SIZE as f32)).max(Vec3::ZERO);
            let patches = &meshes[place as u32].water.patches;
            (!patches.is_empty() && gap.length_squared() < OPEN_REACH * OPEN_REACH).then_some((origin, patches))
        });
        let target = Openness::target(near.flat_map(|(origin, patches)| {
            patches.iter().map(move |p| {
                let middle = Vec3::new(
                    0.5 * (f32::from(p.min_x) + f32::from(p.max_x)),
                    f32::from(p.y),
                    0.5 * (f32::from(p.min_z) + f32::from(p.max_z)),
                );
                ((origin + middle).length(), f32::from(p.area))
            })
        }));
        self.water.open[slot].ease(target, time)
    }

    pub(super) fn draw_water(&self, encoder: &mut super::submission::Recording, stats: &mut RenderStats) {
        let target = self.water.target.as_ref().unwrap();
        let mut pass = encoder.begin(
            super::submission::Phase::Reflection,
            wgpu::RenderPassDescriptor {
                label: Some("water reflection"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &target.color,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &target.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            },
        );
        pass.set_bind_group(0, &self.views.mirror.group, &[]);
        pass.set_bind_group(1, &self.blocks_bg, &[]);
        let quads = auxiliary::draw(self, &mut pass, &self.water.pipelines, Eye::Mirror);

        stats.reflection_quads += quads;
        stats.reflection_pixels += u64::from(target.size.0) * u64::from(target.size.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_level_lit_water_contributes_to_the_plane_vote() {
        let top = [12 << 6 | 2 << 18 | 3 << 21 | 2 << 26, 5 | 2 << 16, 15, 0];
        let mut list = [top; 6];
        list[1][0] |= 3;
        list[2][1] += 1 << 16; // flowing
        list[3][1] |= 1 << 31; // shaped geometry
        list[4][1] |= 1 << 21; // same low byte, different layer
        list[5][2] = 2; // underground
        let result = patches(&list);
        assert!(result.two_sided);
        assert!(patches(&list[2..3]).two_sided);
        assert!(patches(&list[5..6]).two_sided);
        assert!(!patches(&list[3..5]).two_sided);
        assert_eq!(result.patches.len(), 1);
        let p = result.patches[0];
        assert_eq!((p.y, p.min_x, p.max_x, p.max_z, p.area), (12, 0, 6, 4, 24));
    }

    #[test]
    fn water_at_negative_heights_uses_local_projection_and_ignores_hidden_pools() {
        let matrix = glam::camera::rh::proj::directx::perspective_infinite_reverse(1.2, 1.5, 0.05);
        let f = Frustum::new(matrix);
        let mut planes = Planes::new(-11.3);
        let patch = Patch { y: 16, min_x: 0, min_z: 0, max_x: 8, max_z: 8, area: 64 };
        let base = Vec3::new(-4.0, -20.7, -24.0);
        planes.add(patch, base + Vec3::Z * 32.0, &f, |_, _| false);
        planes.add(patch, base + Vec3::Y * 12.0, &f, |_, _| false);
        assert!(planes.strongest().is_none());
        planes.add(patch, base, &f, |_, _| false);
        let (y, gain) = History::default().sample(&planes, -11.3, 1.0).unwrap();
        assert!((y + 4.825).abs() < 1e-5 && gain > 0.9);
        let point = Vec3::new(2.0, y, -9.0);
        let before = matrix.project_point3(point);
        let after = reflected_matrix(matrix, y).project_point3(point);
        assert!((before.truncate() * OVERSCAN - after.truncate()).length() < 1e-5);
        assert!((before.z - after.z).abs() < 1e-5);
    }

    #[test]
    fn occlusion_needs_a_complete_section_and_fails_open_at_the_budget() {
        let min = Vec3::new(-4., -8., -30.);
        let max = Vec3::new(4., -8., -22.);
        for x in [0., -26_000_000., 26_000_000.] {
            let eye = DVec3::new(x, 70.5, 0.);
            let mut checks = 0;
            assert!(hidden(eye, Vec3::ZERO, min, max, &mut checks, |c| c.y == 66));
            // Even a narrow slit could reveal water through the bank.
            assert!(!hidden(eye, Vec3::ZERO, min, max, &mut checks, |c| c.y == 66 && c.x != x as i32 + 1));
            assert!(!hidden(eye, Vec3::X * 2., min, max, &mut checks, |c| c.y == 66 && c.x <= x as i32 + 2));
            checks = CELL_BUDGET - 1;
            assert!(!hidden(eye, Vec3::ZERO, min, max, &mut checks, |_| true));
            assert_eq!(checks, CELL_BUDGET);
        }
    }

    #[test]
    fn neighbouring_pools_keep_their_plane_then_switch_through_the_sky() {
        let mut planes = Planes::new(67.5);
        planes.scores[5] = Score { area: 32, solid_angle: 0.20 };
        planes.scores[4] = Score { area: 32, solid_angle: 0.17 };
        let mut state = History::default();
        assert_eq!(state.sample(&planes, 67.5, 1.0), Some((-4.625, 1.0)));
        planes.scores[4].solid_angle = 0.26;
        assert_eq!(state.sample(&planes, 67.5, 1.1), Some((-4.625, 1.0)));
        planes.scores[4].solid_angle = 0.40;
        let (y, gain) = state.sample(&planes, 67.5, 1.16).unwrap();
        assert_eq!(y, -4.625);
        assert!(gain > 0.4 && gain < 0.6);
        assert_eq!(state.sample(&planes, 67.5, 1.25), Some((-3.625, 0.0)));
        assert_eq!(state.sample(&planes, 67.5, 1.5), Some((-3.625, 1.0)));
        // Move up a block, keeping the level fixed in the world.
        planes.scores.rotate_right(1);
        assert_eq!(state.sample(&planes, 68.5, 1.6), Some((-4.625, 1.0)));
        assert_eq!(state.level, Some(64));
    }

    #[test]
    fn a_pool_stays_calm_and_the_sea_rises_slowly() {
        // Full 8 x 8 patches over a square of water `size` blocks wide.
        let square = |size: i32| {
            let cells = -size / 16..size / 16;
            cells.clone().flat_map(move |x| {
                cells.clone().map(move |z| (Vec3::new(x as f32 * 8.0 + 4.0, 2.0, z as f32 * 8.0 + 4.0).length(), 64.0))
            })
        };
        assert_eq!(Openness::target(std::iter::empty()), 0.0);
        assert_eq!(Openness::target(square(16)), 0.0);
        assert!(Openness::target(square(32)) < 0.1);
        assert_eq!(Openness::target(square(256)), 1.0);
        let mut open = Openness::default();
        assert_eq!(open.ease(1.0, 5.0), 1.0, "the first frame is settled");
        assert_eq!(open.ease(0.5, 5.0), 0.5, "a held clock too");
        let next = open.ease(1.0, 5.1);
        assert!(next > 0.5 && next < 0.55, "{next}");
        assert_eq!(open.ease(0.0, 4.0), next, "a clock that went back waits a frame");
    }

    /// Every shader file that draws water's and lava's moving patterns.
    const PATTERNS: [&str; 5] = [
        include_str!("shaders/water.wgsl"),
        include_str!("shaders/waves.wgsl"),
        include_str!("shaders/lava.wgsl"),
        include_str!("shaders/haze.wgsl"),
        include_str!("shaders/haze_rays.wgsl"),
    ];

    fn numbers(text: &str) -> Vec<f64> {
        text.split(|c: char| !c.is_ascii_digit() && c != '.' && c != '-').filter_map(|n| n.parse().ok()).collect()
    }

    /// A wave only meets itself where the camera's position (128 blocks)
    /// and the clock (an hour) wrap if it fits both a whole number of times.
    #[test]
    fn every_water_pattern_fits_the_wraps() {
        let mut waves = 0;
        for wgsl in PATTERNS {
            // Calls with their cycles written out. `downstream` works its
            // own out, and the next test checks it.
            let calls = ["swell(", "drift("].iter().flat_map(|f| wgsl.split(f).skip(1));
            for call in calls.filter(|c| c.split(',').nth(1).is_some_and(|a| a.trim().starts_with("vec2<f32>("))) {
                let args = call.split_once("vec2<f32>(").unwrap().1;
                let (cycles, rest) = args.split_once(')').unwrap();
                // Any bend after the turns is free to be anything.
                let turns = rest.split(',').nth(1).unwrap().split(')').next().unwrap();
                let found = [numbers(cycles), numbers(turns)].concat();
                assert_eq!(found.len(), 3, "{found:?}");
                // Whole cycles, never none, and whole turns (none for a
                // pattern that holds still).
                assert!(found.iter().all(|n| n.fract() == 0.0) && found[0] != 0.0 && found[1] != 0.0, "{found:?}");
                waves += 1;
            }
            // Clocks written as turns an hour, and as a period in seconds.
            for turns in wgsl.split("g.sun.w * ").skip(1).filter_map(|t| t.split_once(" / 3600.0")) {
                if let Ok(n) = turns.0.parse::<f64>() {
                    assert_eq!(n.fract(), 0.0, "{n}");
                }
            }
            for period in wgsl.split("fract(g.sun.w / ").skip(1).filter_map(|t| t.split_once(')')) {
                let n: f64 = period.0.parse().unwrap();
                assert_eq!((3600.0 / n).fract(), 0.0, "{n}");
            }
        }
        assert_eq!(waves, 21);
        // The heat haze's and the wobble's waves, in three dimensions.
        let mut rising = 0;
        for call in PATTERNS[3].split("rising(").skip(1).filter(|c| !c.starts_with("p: ")) {
            let (cycles, rest) = call.split_once("vec3<f32>(").unwrap().1.split_once(')').unwrap();
            let turns = rest.split(',').nth(1).unwrap().split(')').next().unwrap();
            let found = [numbers(cycles), numbers(turns)].concat();
            assert_eq!(found.len(), 4, "{found:?}");
            assert!(found.iter().all(|n| n.fract() == 0.0 && *n != 0.0), "{found:?}");
            rising += 1;
        }
        assert_eq!(rising, 5);
        // The raindrops' period, and how many fall in an hour.
        assert!((3600.0f64 / 0.9 - 4000.0).abs() < 1e-9);
        assert!(PATTERNS[0].contains("let clock = g.sun.w / 0.9 + h;\n    let drop = floor(clock) % 4000.0;"));
    }

    /// Flowing water's waves (`downstream` in water.wgsl) keep whole cycles
    /// in every one of the eight directions, never none, and run at about
    /// the speed asked for. Its texture and foam move in whole turns an
    /// hour too.
    #[test]
    fn flowing_water_fits_the_wraps() {
        let wgsl = PATTERNS[0];
        let mut calls = 0;
        for call in wgsl.split("downstream(").skip(1).filter(|c| !c.starts_with("p: ")) {
            let args = call.split_once("vec2<f32>(").unwrap().1;
            let (c, rest) = args.split_once(')').unwrap();
            let c = numbers(c);
            let speed = numbers(rest.split(')').next().unwrap())[0];
            for k in 0..8 {
                let angle = f64::from(k) * std::f64::consts::FRAC_PI_4;
                let a = [(angle.cos() * 1.2).round(), (angle.sin() * 1.2).round()];
                let diagonal = if a[0] * a[1] != 0.0 { std::f64::consts::FRAC_1_SQRT_2 } else { 1.0 };
                let [kx, ky] = [c[0], c[1]].map(|n| (n * diagonal).round());
                let cycles = [kx * a[0] - ky * a[1], kx * a[1] + ky * a[0]];
                let length = cycles[0].hypot(cycles[1]);
                let turns = (speed * 28.125 * length).round();
                assert!(length > 0.0 && turns > 0.0, "{c:?} {k}");
                // A wave of `length` cycles in 128 blocks at `turns` an hour.
                let actual = turns / 3600.0 * 128.0 / length;
                assert!((actual / speed - 1.0).abs() < 0.02, "{c:?} {k}: {actual}");
            }
            calls += 1;
        }
        assert_eq!(calls, 4);
        assert!((3600.0f64 / 128.0 - 28.125).abs() < 1e-12);
        // fluid_shift's turns an hour: water along a top and down a fall,
        // lava along and down. A diagonal top runs about as fast.
        for turns in [2700.0f64, 1909.0, 7200.0, 256.0, 1600.0] {
            assert!(wgsl.contains(&format!("{turns:.1}")), "{turns}");
        }
        assert!((1909.0f64 * 2f64.sqrt() / 2700.0 - 1.0).abs() < 0.001);
        // Dashes of foam: 24 texels a second round 64, the falls' streaks
        // at 1, 1.5 or 2 rounds a second, the foam's beats.
        assert!(wgsl.contains("fract(g.sun.w * 0.375) * 64.0") && 0.375f64 * 3600.0 == 1350.0);
        assert!(wgsl.contains("let speed = 1.0 + 0.5 * floor(h * 3.0);") && (1.5f64 * 3600.0).fract() == 0.0);
        assert!(wgsl.contains("floor(g.sun.w * 4.0) % 64.0") && (4.0f64 * 3600.0) % 64.0 == 0.0);
        assert!(wgsl.contains("floor(g.sun.w * 6.0) % 72.0") && (6.0f64 * 3600.0) % 72.0 == 0.0);
    }

    /// Lava's plates (lava.wgsl) repeat every 128 blocks and cool in whole
    /// turns an hour, and a fall's run down at the speed its texture does.
    #[test]
    fn lava_fits_the_wraps() {
        let wgsl = PATTERNS[2];
        // 80 cells of 1.6 blocks in 128.
        assert!(wgsl.contains("let s = (q + 0.1 * warp) * 0.625;") && wgsl.contains("80.0 * floor(cell / 80.0)"));
        assert_eq!(128.0 * 0.625, 80.0);
        assert!(wgsl.contains("let turns = 15.0 + 5.0 * floor(hash2(key + 47.0) * 4.0);"));
        // Down a fall: 8 x 128 rows an hour at 0.64 rows a block is the
        // 1600 blocks an hour `fluid_shift` moves the texture.
        assert!(wgsl.contains("var down = texel.y * 0.64;") && wgsl.contains("128.0 * fract(g.sun.w * 8.0 / 3600.0)"));
        assert_eq!(8.0 * 128.0 / 0.64, 1600.0);
        // Along a top: 128 blocks every half hour, 256 an hour.
        assert!(wgsl.contains("128.0 * fract(g.sun.w / 1800.0)") && PATTERNS[0].contains("256.0, lava"));
    }

    #[test]
    fn reflected_targets_follow_the_view_and_remain_bounded() {
        for (vp, quality, size) in [
            ((1280, 720), Quality::Medium, Some((640, 360))),
            ((3840, 2160), Quality::High, Some((960, 540))),
            ((4320, 7680), Quality::High, Some((540, 960))),
            ((320, 240), Quality::Medium, Some((160, 120))),
            ((96, 64), Quality::High, None),
            ((1920, 1080), Quality::Off, None),
        ] {
            assert_eq!(resolution(Viewport::full(vp), quality), size);
        }
    }
}
