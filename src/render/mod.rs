//! wgpu renderer.
//!
//! Chunk quads share storage pages and a bounded index buffer. A large mesh
//! can span several pages, and each face group can span several draws.
//! Each frame the visible chunks are frustum culled and sorted, and their
//! camera-relative origins are written into one instance buffer; every
//! chunk draw then selects its origin with `first_instance`. Positions stay
//! camera-relative end to end, so precision holds far from the origin.
//!
//! Depth is reverse-Z with an infinite far plane.

pub mod arena;
mod atlas;
#[cfg(test)]
use atlas::BIG_BINDING;
use atlas::{BlockTextures, blocks_layout_entries};
mod auxiliary;
mod blend;
mod capture;
use capture::Capture;
pub(crate) use capture::save_png;
mod presentation;
mod quality;
pub mod selection;
mod submission;
mod sun;
mod support;
#[cfg(all(test, target_os = "linux"))]
mod surface_tests;
use draws::Eye;
use submission::{Phase, Recording};
mod view;
pub(crate) use view::pose_filter;
mod water;
pub use quality::Quality;
mod block_item_sprites;
pub mod block_model;
mod blur;
pub mod book_art;
/// v1.7 Track 5: the world border's wall.
pub mod border;
pub mod brushable;
pub mod clouds;
mod draws;
mod edges;
pub mod entity;
mod gpu_timer;
pub mod hand;
pub mod horizon;
mod item_sprites;
mod meshes;
mod outline;
mod pack_textures;
pub mod panorama;
pub mod particles;
pub mod portrait;
#[cfg(test)]
mod shader_equivalence;
pub mod signs;
pub mod textures;
pub mod ui;
#[cfg(test)]
mod ui_blend_tests;
pub mod weather;

use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, IVec3, Mat4, Vec3, Vec4};
use wgpu::util::DeviceExt;
use winit::window::Window;

use crate::mesh::{CROSS, CUTOUT, FACE_ORDER, MeshData, OPAQUE, PASSES, TRANSLUCENT};
use crate::world::block::tex;
use crate::world::chunk::{CHUNK_SIZE, CHUNK_SIZE_I};
pub use block_model::{BlockModel, extent_y};
pub use pack_textures::TICK as TEXTURE_TICK;

/// A chunk draw's instance: its origin relative to the camera, and its world
/// origin in blocks (v1.0 gap track 6c: x and z seed the model offsets,
/// `chunk.wgsl`'s `block_offset`; v1.0 final track F3: all three seed the
/// random model variants, `java_variant`).
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ChunkInstance {
    offset: [f32; 3],
    origin: [i32; 3],
    /// v1.2 Track 9: the word of the chunk's page where its biome colour
    /// palette starts.
    tints: u32,
}
use ui::UiVertex;

fn font_layout_entries() -> [wgpu::BindGroupLayoutEntry; 2] {
    let plain_texture = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    [plain_texture(0), plain_texture(1)]
}

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Capacity of the shared index buffer. A checkerboard of full cubes fits
/// in one draw. Detailed shapes can need several draws in a single chunk.
const MAX_QUADS_PER_DRAW: u32 = (CHUNK_SIZE * CHUNK_SIZE * CHUNK_SIZE / 2 * 6) as u32;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Globals {
    view_proj: [[f32; 4]; 4],
    inv_view_proj: [[f32; 4]; 4],
    fog_color: [f32; 4],
    zenith_color: [f32; 4],
    /// xyz: direction to the sun, w: time in seconds.
    sun: [f32; 4],
    /// x, y: unused (the fog is in `fog`), z: daylight (Java's visual sky
    /// light factor), w: rain level.
    params: [f32; 4],
    /// xyz: the cloud layer's offset from the camera (`CloudRenderer`'s
    /// `-x in cell, base y, -z in cell`).
    clouds: [f32; 4],
    /// x: dimension (0 Overworld, 1 Nether, 2 End); y: enhanced graphics; zw: camera xz wrapped at 128 blocks.
    environment: [f32; 4],
    /// x: night vision strength 0..1, w: vertical angular pixel size.
    effects: [f32; 4],
    /// rgb: `visual/ambient_light_color`; w: use the skyless dimension lightmap.
    ambient: [f32; 4],
    /// Java 26.3's fog (`FogData`): environmental start and end on
    /// spherical distance, render-distance start and end on cylindrical.
    fog: [f32; 4],
    /// x: sky fog end, y: cloud fog end, z and w: the sky occluder's start
    /// and end angles (both 0 for none; v1.9 Track 8).
    fog_ends: [f32; 4],
    /// rgb: sRGB `visual/sky_light_color`, w: Enhanced aerial perspective.
    sky_light: [f32; 4],
    /// rgb: linear sunrise/sunset glow colour, w: its strength.
    sunrise: [f32; 4],
    /// sRGB cloud colour and alpha (Java's `visual/cloud_color`).
    cloud_color: [f32; 4],
    /// rgb: the fog colour as the sRGB target encodes it, so the shaders'
    /// sRGB fog blend need not convert a constant per fragment (v1.0
    /// Track 2); w: 1 with Improved Fog (v1.9 Track 8).
    fog_srgb: [f32; 4],
    /// v1.0 R15b: Java 26.3's lightmap inputs the shaders' `lightmap_texel`
    /// reads: x: `BlockFactor`, y: `BossOverlayWorldDarkeningFactor`.
    /// z/w enable variation on the built-in grass side and lava only.
    lightmap: [f32; 4],
    /// rgb: `visual/block_light_tint` (#FFD88C; no 26.3 dimension or biome
    /// sets another).
    block_tint: [f32; 4],
    /// xyz: the way to the End's flash, w: its intensity (0 when none).
    end_flash: [f32; 4],
    sun_matrix: [[f32; 4]; 4],
    /// Sun strength, inverse map size, posed casters and pass (0 world, 1 sun, 2 mirror, 3 portrait).
    shadows: [f32; 4],
    /// Texel width in blocks, start and end of the shadow visibility fade.
    shadow_extent: [f32; 4],
    /// Surface height relative to eye, reflected image strength, overscan and enhanced underside shading.
    water: [f32; 4],
    damage: selection::Damage,
}

/// Usually a section is one allocation. An exceptionally dense one
/// occupies consecutive parts with the same world origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct MeshKey {
    chunk: IVec3,
    part: u32,
}

impl MeshKey {
    fn origin(self) -> IVec3 {
        self.chunk * CHUNK_SIZE_I
    }

    fn sort_key(self) -> ([i32; 3], u32) {
        (self.chunk.to_array(), self.part)
    }
}

struct ChunkMesh {
    /// Where the quads live in the arena.
    alloc: arena::Allocation,
    /// Records held: the quads, then the palette (v1.2 Track 9).
    quads: u32,
    /// The palette's first word in the page.
    tints: u32,
    /// First quad of each (pass, face) group, `pass * 6 + face`; the last
    /// entry is the total.
    offsets: [u32; PASSES * 6 + 1],
    turned_passes: u8,
    centres: Box<[blend::Centre]>,
    /// Unique texture IDs sampled by the alpha-tested sun pipelines.
    cutout_layers: Box<[u16]>,
    water: water::Surfaces,
    revision: u64,
}

impl ChunkMesh {
    fn mask(&self, faces: u8, pass: usize) -> u8 {
        if pass == CROSS {
            return 1;
        }
        // Rotated faces are stored in group zero. Cull those individually
        // in the shader using the true face normal, independent of alpha.
        let below_water = pass == TRANSLUCENT && self.water.two_sided;
        group_mask(faces | (u8::from(below_water) << 2), pass) | ((self.turned_passes >> pass) & 1)
    }
}

/// Face directions (bit per face, +X -X +Y -Y +Z -Z) that can face a
/// camera at `origin` = chunk min corner minus camera position. Positive
/// faces lie on planes 1..=32 of the chunk (water tops dip up to 2 blocks
/// lower), negative ones on 0..=31; a face is back-facing when the camera
/// is behind its plane.
fn facing_faces(origin: Vec3) -> u8 {
    let c = -origin;
    let s = CHUNK_SIZE as f32;
    let faces = [c.x > 0.0, c.x < s, c.y > -2.0, c.y < s, c.z > 0.0, c.z < s];
    faces.iter().enumerate().fold(0, |m, (face, &f)| m | (f as u8) << face)
}

/// Maps a face bitmask to a pass's group bitmask (see [`FACE_ORDER`]).
fn group_mask(faces: u8, pass: usize) -> u8 {
    FACE_ORDER[pass].iter().enumerate().fold(0, |m, (group, &face)| m | (faces >> face & 1) << group)
}

/// Most simultaneous breaking animations near a view.
pub const MAX_CRACKS: usize = 16;

/// Everything the renderer needs to know about the current frame.
pub struct FrameParams {
    /// Loaded mobs and drawn mob images (illusions can draw more than once).
    pub mob_counts: [usize; 2],
    pub camera: DVec3,
    pub forward: Vec3,
    /// Hurt tilt and walking bob in camera view space.
    pub view_effect: glam::Mat4,
    pub fov_y: f32,
    pub sky_color: [f64; 3],
    /// Linear fog colour (Java's sRGB fog colour through [`crate::atmosphere::linear`]).
    pub fog_color: [f32; 3],
    /// Java's environmental fog start and end (spherical distance).
    pub fog_start: f32,
    pub fog_end: f32,
    /// Java's render-distance fog start and end (cylindrical distance).
    pub fog_render: [f32; 2],
    pub coverage: horizon::Coverage,
    /// Fog ends for the sky and the clouds.
    pub sky_end: f32,
    pub cloud_end: f32,
    /// v1.9 Track 8: the sky occluder's start and end angles
    /// ([`crate::atmosphere::sky_occluder`]), `None` for none.
    pub sky_occluder: Option<[f32; 2]>,
    /// v1.9 Track 8: Improved Fog: terrain at the render-distance edge
    /// fades into the sky behind it rather than the flat fog colour.
    pub improved_fog: bool,
    /// Linear sunrise/sunset glow colour and strength.
    pub sunrise: [f32; 4],
    /// sRGB `visual/sky_light_color` (the lightmap works in Java's gamma space).
    pub sky_light_color: [f32; 3],
    /// The clouds to draw, if any, and their sRGB colour.
    pub clouds: Option<clouds::CloudParams>,
    pub cloud_color: [f32; 4],
    /// Skylight multiplier, 1 at noon.
    pub daylight: f32,
    pub zenith_color: [f32; 3],
    pub sun_dir: Vec3,
    pub dimension: crate::world::terrain::Dimension,
    pub enhanced_graphics: bool,
    pub sun_shadows: Quality,
    pub reflections: Quality,
    pub edge_smoothing: bool,
    pub medium: voxelcraft::atmosphere::Medium,
    pub entity_shadows: bool,
    /// Seconds since start (animations).
    pub time: f32,
    /// Edges of the player's selection shape.
    pub highlight: Option<selection::Outline>,
    /// Blocks being broken (by anyone in view) and the crack texture layer to overlay on each.
    pub cracks: Vec<(IVec3, u16)>,
    /// Free-standing blocks (falling sand and gravel).
    pub block_models: Vec<BlockModel>,
    /// Sign boards and posts (`signs::models`), drawn with the block models.
    pub signs: Vec<signs::SignModel>,
    /// The first-person hand (`None` in third person or with the HUD hidden).
    pub hand: Option<hand::Hand>,
    /// HUD geometry, drawn last. The portrait occupies six vertices in
    /// that same list, between the panel and foreground controls.
    pub ui: Vec<UiVertex>,
    pub portrait: Option<portrait::Request>,
    /// v0.18 Track 2: the menu background blur's radius in pixels (Menu
    /// Background Blur; 0 draws no blur). The world and the first
    /// `ui_under_blur` UI vertices (the HUD) are blurred; the rest (the
    /// menu) is drawn sharp over them.
    pub blur: u32,
    pub ui_under_blur: usize,
    /// Rain strength 0..1: hides the sun, moon and stars and thickens the
    /// clouds.
    pub rain: f32,
    /// The lightmap's night-vision strength 0..1 (Java's
    /// `nightVisionEffectIntensity`; see `Effects::lightmap_vision`).
    pub night_vision: f32,
    /// Darkness (`LightmapRenderStateExtractor`): its blend factor, which
    /// lowers the Brightness option by as much, and its pulsing scale, which
    /// `lightmap.fsh` takes off every light level before the clamp (see
    /// `Effects::darkness_blend` and `Effects::darkness_scale`). Both 0
    /// without the effect.
    pub darkness: Darkness,
    /// v1.0 R15b: the lightmap's block-light flicker and a Wither boss
    /// bar's world darkening.
    pub lightmap: LightmapInputs,
}

/// v1.0 R15b: the lightmap inputs `LightmapRenderStateExtractor` takes from
/// the client beyond the environment attributes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightmapInputs {
    /// `blockFactor`: 1.4 plus `blockLightFlicker`.
    pub block_factor: f32,
    /// `GameRenderer.bossOverlayWorldDarkening(partial)`, 0..1.
    pub boss_darkening: f32,
    /// The End's flash (`EndFlashState`): the way to its sprite and its
    /// intensity, while one shows.
    pub end_flash: Option<[f32; 4]>,
}

impl Default for LightmapInputs {
    fn default() -> Self {
        Self { block_factor: BLOCK_FACTOR, boss_darkening: 0.0, end_flash: None }
    }
}

/// `LightmapRenderStateExtractor`'s base `blockFactor`.
pub const BLOCK_FACTOR: f32 = 1.4;

/// `visual/block_light_tint`'s default, `DimensionDefaults.BLOCK_LIGHT_TINT`
/// (-10100, #FFD88C).
const BLOCK_LIGHT_TINT: [f32; 3] = [1.0, 216.0 / 255.0, 140.0 / 255.0];

/// The two numbers Darkness gives Java 26.3's lightmap.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Darkness {
    pub blend: f32,
    pub scale: f32,
}

impl Darkness {
    /// The player's Darkness `partial` ticks after their last tick, under
    /// Darkness Pulsing `option` (v1.0 final F6): the lightmap's dimming
    /// (`darknessEffectBrightnessModifier`) and pulse both scale by it; the
    /// fog keeps the unscaled blend, as Java's `DarknessFogEnvironment` does.
    pub fn of(effects: &crate::simulation::effects::Effects, partial: f32, option: f32) -> Self {
        Self { blend: effects.darkness_blend(partial) * option, scale: effects.darkness_scale_at(partial, option) }
    }
}

#[derive(Default, Clone, Copy)]
pub struct RenderStats {
    pub meshes: usize,
    pub visible: usize,
    pub views: usize,
    pub coverage: [horizon::Coverage; 4],
    pub fog: [[f32; 4]; 4],
    pub draw_calls: usize,
    pub passes: u32,
    pub vertices: u64,
    pub ui_vertices: usize,
    pub ui_draws: usize,
    pub presentation_draws: usize,
    per_view: [submission::Work; 4],
    pub quads: u64,
    pub sorted_faces: usize,
    pub blend_bytes: u64,
    pub coarse_blends: usize,
    pub blend_cache_hits: usize,
    pub blend_copy_bytes: u64,
    pub terrain_shadow_draws: usize,
    pub shadow_quads: u64,
    pub shadow_refreshes: usize,
    pub shadow_hits: usize,
    pub actor_shadow_draws: usize,
    pub shadow_bytes: u64,
    pub reflection_draws: usize,
    pub reflection_quads: u64,
    pub reflection_pixels: u64,
    pub obscured_water: usize,
    pub water_cell_checks: usize,
    pub portrait_draws: usize,
    pub portrait_hits: usize,
    /// GPU memory reserved for chunk quads, and the part in use.
    pub gpu_bytes: u64,
    pub gpu_used_bytes: u64,
    /// Time spent blocked acquiring the swapchain image (vsync wait).
    pub acquire_ms: f64,
    pub buffer_uploads: u64,
    pub texture_uploads: u64,
    pub chunk_uploads: u64,
    pub growth_bytes: u64,
    pub animation_bytes: u64,
    pub animation_ms: f64,
    pub reconfigurations: u64,
}

/// Plane-based view frustum (left, right, bottom, top); the far plane is
/// infinite and near-plane culling isn't worth it for chunks.
struct Frustum {
    planes: [Vec4; 4],
}

impl Frustum {
    fn new(m: Mat4) -> Self {
        let (r0, r1, r3) = (m.row(0), m.row(1), m.row(3));
        let n = |p: Vec4| p / p.truncate().length();
        Self { planes: [n(r3 + r0), n(r3 - r0), n(r3 + r1), n(r3 - r1)] }
    }

    fn intersects(&self, min: Vec3, max: Vec3) -> bool {
        self.planes.iter().all(|p| {
            let v = Vec3::new(
                if p.x > 0.0 { max.x } else { min.x },
                if p.y > 0.0 { max.y } else { min.y },
                if p.z > 0.0 { max.z } else { min.z },
            );
            p.truncate().dot(v) + p.w >= 0.0
        })
    }
}

/// Calls `f(first_quad, quads)` for each draw in the selected face groups.
/// Merge across empty groups and split only where the index buffer ends.
fn face_runs(offsets: &[u32], mask: u8, mut f: impl FnMut(u32, u32)) {
    let mut mask = mask;
    for g in 0..6 {
        if offsets[g] == offsets[g + 1] {
            mask |= 1 << g;
        }
    }
    let mut g = 0;
    while g < 6 {
        if mask & 1 << g == 0 {
            g += 1;
            continue;
        }
        let first = g;
        while g < 6 && mask & 1 << g != 0 {
            g += 1;
        }
        let mut start = offsets[first];
        let end = offsets[g];
        while start < end {
            let count = (end - start).min(MAX_QUADS_PER_DRAW);
            f(start, count);
            start += count;
        }
    }
}

/// v0.18 Track 2: how many passes the menu background blur draws.
#[cfg(test)]
pub fn blur_passes() -> usize {
    blur::PASSES
}

/// A window image being drawn this frame (or the offscreen target).
pub struct Frame {
    surface: Option<wgpu::SurfaceTexture>,
    indirect: bool,
    view: wgpu::TextureView,
    /// v1.0 R17b: the view the UI and the menu blur draw into: the image
    /// in the non-sRGB format where the adapter allows it, so they blend
    /// sRGB values as Java does; otherwise the same view as `view`.
    ui_view: wgpu::TextureView,
    /// The first view clears the frame. Each world view has its own slot.
    views: usize,
}

/// A rectangle of the window in physical pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Viewport {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Viewport {
    pub fn full((width, height): (u32, u32)) -> Self {
        Self { x: 0, y: 0, width: width.max(1), height: height.max(1) }
    }

    pub fn aspect(&self) -> f32 {
        self.width as f32 / self.height as f32
    }

    /// Splits a window into `count` (1..=4) player views like split-screen
    /// Minecraft: two players get halves (top/bottom, or left/right when
    /// `side_by_side`), three or four get quarters, with the third view of
    /// three spanning the bottom.
    pub fn split((width, height): (u32, u32), count: usize, side_by_side: bool) -> Vec<Self> {
        // Share a single pixel between views during a very small resize.
        let (w, h) = (width.max(1), height.max(1));
        let (hw, hh) = (w / 2, h / 2);
        let rect = |x, y, width: u32, height: u32| Self { x, y, width: width.max(1), height: height.max(1) };
        match count {
            0 | 1 => vec![Self::full((w, h))],
            2 if side_by_side => vec![rect(0, 0, hw, h), rect(hw, 0, w - hw, h)],
            2 => vec![rect(0, 0, w, hh), rect(0, hh, w, h - hh)],
            3 => vec![rect(0, 0, hw, hh), rect(hw, 0, w - hw, hh), rect(0, hh, w, h - hh)],
            _ => {
                vec![rect(0, 0, hw, hh), rect(hw, 0, w - hw, hh), rect(0, hh, hw, h - hh), rect(hw, hh, w - hw, h - hh)]
            }
        }
    }
}

/// v0.18 Track 7: the centred square of a view, copied for a world icon and
/// read back without stalling the frame.
struct IconReadback {
    buffer: wgpu::Buffer,
    side: u32,
    /// Bytes between rows in `buffer`.
    row: u32,
    bgra: bool,
    /// 0 while mapping, 1 mapped, 2 failed.
    state: Arc<std::sync::atomic::AtomicU8>,
}

pub struct Renderer {
    pub window: Arc<Window>,
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    pub sun_supported: bool,
    frame_format: wgpu::TextureFormat,
    presenter: Option<presentation::Presenter>,
    recovery: presentation::Recovery,
    reconfigurations: u64,
    surface: wgpu::Surface<'static>,
    device_failure: Arc<std::sync::OnceLock<String>>,
    device: wgpu::Device,
    queue: submission::Uploads,
    config: wgpu::SurfaceConfiguration,
    depth: wgpu::TextureView,
    views: view::Bindings,
    sun: sun::Sun,
    water: water::Water,
    pack_faces: blend::PackFaces,
    blocks_bg: wgpu::BindGroup,
    /// What `blocks_bg` binds, kept to rebuild it when Mipmap Levels changes.
    block_textures: BlockTextures,
    /// v1.5 Track 6 (DEF-04): the digest of the skin in the skin's tiles
    /// (Some(0) for default, None when pages have changed under it).
    hand_skin: Option<u64>,
    /// v1.6 Track 4 (DEF-05): the layers and mob atlas textures resource
    /// packs replaced, restored to the game's art when no pack does.
    pack_textures: rustc_hash::FxHashSet<voxelcraft::resource_pack::textures::Target>,
    /// v1.7 Track 4 (DEF-05): the packs' animated textures and what the
    /// CPU knows of their art.
    pack_art: pack_textures::PackArt,
    /// The Mipmap Levels option: the smallest level samplers may reach.
    mipmap_levels: u32,
    font_bg: wgpu::BindGroup,
    /// v0.18 Track 7: the UI image atlas (wordmark, world icons).
    ui_images: wgpu::Texture,
    portrait: Option<portrait::Cache>,
    portrait_at: Option<u32>,
    /// v0.18 Track 7: the title panorama.
    panorama: panorama::PanoramaPass,
    /// v0.18 Track 7: a world icon read back from a drawn view.
    icon: Option<IconReadback>,
    opaque_pipeline: wgpu::RenderPipeline,
    cutout_pipeline: wgpu::RenderPipeline,
    cross_pipeline: wgpu::RenderPipeline,
    translucent_pipeline: wgpu::RenderPipeline,
    ordered_pipeline: wgpu::RenderPipeline,
    // Each split-screen view keeps its own terrain order and GPU copy.
    blends: Vec<blend::Order>,
    line_pipeline: wgpu::RenderPipeline,
    sky_pipeline: wgpu::RenderPipeline,
    ui_pipeline: wgpu::RenderPipeline,
    /// v1.0 R17b: the non-sRGB format the UI draws in, when the adapter
    /// allows a second view of the frame ([`srgb_ui_format`]).
    ui_format: Option<wgpu::TextureFormat>,
    entities: entity::EntityPass,
    /// v0.15 Track D: the Glowing outline.
    outline: outline::Outline,
    /// v0.18 Track 2: the menu background blur.
    blur: blur::Blur,
    edges: Option<edges::Edges>,
    particles: particles::ParticlePass,
    block_models: block_model::BlockModelPass,
    /// v1.0 gap track 6c: the items held in the last [`Renderer::set_entities`]
    /// mesh, drawn with the block models.
    held_models: Vec<BlockModel>,
    weather: weather::WeatherPass,
    /// v1.7 Track 5: the world border's wall.
    border: border::BorderPass,
    clouds: clouds::CloudPass,
    quad_indices: wgpu::Buffer,
    instances: wgpu::Buffer,
    instance_capacity: usize,
    line_buf: wgpu::Buffer,
    ui_buf: wgpu::Buffer,
    ui_capacity: usize,
    meshes: meshes::Meshes,
    columns: horizon::Columns,
    mesh_revision: u64,
    arena: arena::QuadArena,
    vsync: bool,
    /// The Brightness option (Java's gamma), 0..1, for every lit pass.
    brightness: f32,
    pub stats: RenderStats,
    pub gpu_name: String,
    /// The name wgpu reports for the adapter, used to match it to its Metal device.
    adapter_name: String,
    backend: wgpu::Backend,
    /// What the current view draws, nearest first.
    visible: Vec<meshes::Visible>,
    /// [`meshes::near_first`] of each visible mesh, reused between views.
    nearest: Vec<u128>,
    /// The current view's terrain draws, and its sun and mirror passes'.
    draws: draws::Draws,
    /// The visible chunks' origins for the instance buffer, kept between
    /// frames so drawing allocates nothing once it has grown.
    instance_scratch: Vec<ChunkInstance>,
    capture: Capture,
    /// v0.18 Track 7: the next frame's first view is copied for a world icon.
    icon_requested: bool,
    /// v0.18 Track 7: why the requested icon couldn't be copied, for
    /// [`Renderer::poll_icon`] to report.
    icon_error: Option<String>,
    /// v0.18 Track 7: icon requests dropped by [`Renderer::clear_world`].
    icon_cancels: u64,
    offscreen: Option<wgpu::Texture>,
    /// Render to `offscreen` instead of the window (benchmarks).
    pub force_offscreen: bool,
    /// The last submissions of the two previous forced-offscreen frames.
    /// Nothing is presented there, so nothing would hold the CPU to the
    /// GPU's pace: each frame waits for the one two back, as a window's
    /// three images would make it.
    offscreen_frames: [Option<wgpu::SubmissionIndex>; 2],
    last_submission: Option<wgpu::SubmissionIndex>,
    /// Present modes the surface reports, to resolve the `Auto*` request.
    present_modes: Vec<wgpu::PresentMode>,
    /// Frames skipped since startup because no surface image was available
    /// (hidden, minimized or occluded window).
    pub skipped_frames: u64,
    /// The last frame found no window image to draw to.
    hidden: bool,
    /// Frames begun since startup; the current frame's number.
    frame_serial: u64,
    /// GPU time per frame, in benchmark runs on adapters that can time passes.
    gpu_timer: Option<gpu_timer::GpuTimer>,
    options: Options,
}

/// Renderer settings a benchmark run can change.
#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// The surface's `desired_maximum_frame_latency`.
    pub frame_latency: u32,
    /// Time each frame's render passes on the GPU where the adapter has
    /// `TIMESTAMP_QUERY`.
    pub gpu_timestamps: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { frame_latency: voxelcraft::performance::DEFAULT_FRAME_LATENCY, gpu_timestamps: false }
    }
}

/// Concrete mode wgpu picks for an `Auto*` request, following its documented
/// fallback order (wgpu-core `surface_config`); other requests are returned as-is.
pub fn resolve_present_mode(requested: wgpu::PresentMode, supported: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    use wgpu::PresentMode as P;
    let order: &[P] = match requested {
        P::AutoVsync => &[P::FifoRelaxed, P::Fifo],
        P::AutoNoVsync => &[P::Immediate, P::Mailbox, P::Fifo],
        other => return other,
    };
    order.iter().copied().find(|mode| supported.contains(mode)).unwrap_or(P::Fifo)
}

/// GPU memory a report can state; unavailable values are `None`, never zero.
#[derive(Clone, Copy, Debug, Default)]
pub struct GpuMemory {
    /// Bytes the device has allocated, where the backend reports them: the
    /// wgpu allocator report (Vulkan, DX12) or `MTLDevice.currentAllocatedSize`.
    pub device_allocated: Option<u64>,
    /// Bytes the allocator has reserved from the driver; Metal has no such figure.
    pub device_reserved: Option<u64>,
    /// The chunk quad arena's (used, reserved) bytes, tracked by this renderer.
    pub chunk_arena: (u64, u64),
}

/// `MTLDevice.currentAllocatedSize` of the adapter wgpu selected. wgpu 30
/// has no allocator report on Metal and its HAL keeps the raw device
/// private, so this looks the system's Metal device up by name; it returns
/// `None` unless that device is the adapter in use.
#[cfg(target_vendor = "apple")]
fn metal_allocated_bytes(backend: wgpu::Backend, adapter_name: &str) -> Option<u64> {
    use objc2_metal::{MTLCreateSystemDefaultDevice, MTLDevice};
    if backend != wgpu::Backend::Metal {
        return None;
    }
    let device = MTLCreateSystemDefaultDevice()?;
    (device.name().to_string() == adapter_name).then(|| device.currentAllocatedSize() as u64)
}

#[cfg(not(target_vendor = "apple"))]
fn metal_allocated_bytes(_: wgpu::Backend, _: &str) -> Option<u64> {
    None
}

// Define the uniform layout once for all nine consumers. Keep shared
// shader functions in the same source string so naga sees their types.
macro_rules! view_shader {
    ($($name:literal),+ $(,)?) => {
        concat!(include_str!("shaders/globals.wgsl"), "\n", $(include_str!(concat!("shaders/", $name, ".wgsl")), "\n"),+)
    };
}
const CHUNK_WGSL: &str = view_shader!("chunk", "sky_common", "passes", "sun", "water", "color", "lightmap", "fog");
const OVERLAY_WGSL: &str = view_shader!("overlay", "icons");
const PARTICLES_WGSL: &str = view_shader!("particles", "sky_common", "icons", "color", "lightmap", "fog");
const ENTITY_WGSL: &str = view_shader!("entity", "sky_common", "passes", "sun", "icons", "color", "lightmap", "fog");
const MODEL_WGSL: &str =
    view_shader!("block_model", "sky_common", "passes", "sun", "icons", "color", "lightmap", "fog");
const SKY_WGSL: &str = view_shader!("sky", "sky_common", "color");
const CLOUDS_WGSL: &str = view_shader!("clouds");
const WEATHER_WGSL: &str = view_shader!("weather", "sky_common", "color", "lightmap", "fog");
const BORDER_WGSL: &str = view_shader!("border");

/// Specialize away paging branches on adapters that can hold all block
/// layers. On smaller devices the shader divides by the same constant
/// as the upload path, including non-power-of-two limits.
fn block_shader(source: &'static str, page_layers: Option<u32>) -> wgpu::ShaderSource<'static> {
    let source = match page_layers {
        Some(layers) => std::borrow::Cow::Owned(
            source
                .replace("const BLOCK_PAGING: bool = false;", "const BLOCK_PAGING: bool = true;")
                .replace("const PAGE_LAYERS: u32 = 8192u;", &format!("const PAGE_LAYERS: u32 = {layers}u;")),
        ),
        None => std::borrow::Cow::Borrowed(source),
    };
    wgpu::ShaderSource::Wgsl(source)
}

/// Devices without comparison samplers still draw the normal lightmap.
/// The shader and the view layout must agree even in a disabled branch.
fn lit_shader(source: &'static str, pages: Option<u32>, shadows: bool) -> wgpu::ShaderSource<'static> {
    let shader = block_shader(source, pages);
    if shadows {
        return shader;
    }
    let wgpu::ShaderSource::Wgsl(source) = shader else { unreachable!() };
    wgpu::ShaderSource::Wgsl(std::borrow::Cow::Owned(source.replace(
        include_str!("shaders/sun.wgsl"),
        "
fn sun_fade(rel: vec3<f32>) -> f32 { return 0.0; }
fn sunlight(rel: vec3<f32>, normal: vec3<f32>, sky: f32, block: f32) -> vec3<f32> {
    return vec3<f32>(1.0);
}
",
    )))
}

/// v1.0 R17b: the overlay shader specialized for the UI pipeline: with
/// `srgb_ui`, its fragments are sRGB values for a non-sRGB view of the
/// frame (`SRGB_UI` in `overlay.wgsl`).
fn ui_shader(page_layers: Option<u32>, srgb_ui: bool) -> wgpu::ShaderSource<'static> {
    let wgpu::ShaderSource::Wgsl(source) = block_shader(OVERLAY_WGSL, page_layers) else {
        unreachable!("block_shader gives WGSL")
    };
    if !srgb_ui {
        return wgpu::ShaderSource::Wgsl(source);
    }
    wgpu::ShaderSource::Wgsl(std::borrow::Cow::Owned(
        source.replace("const SRGB_UI: bool = false;", "const SRGB_UI: bool = true;"),
    ))
}

/// v1.0 R17b: the format the UI and the menu blur draw in. Java's GUI
/// blends sRGB values; on an sRGB frame that takes a view of it in the
/// matching non-sRGB format, which the adapter must allow for surfaces and
/// textures. `None` when it can't (the UI then blends in linear light).
fn srgb_ui_format(format: wgpu::TextureFormat, flags: wgpu::DownlevelFlags) -> Option<wgpu::TextureFormat> {
    let views = wgpu::DownlevelFlags::SURFACE_VIEW_FORMATS | wgpu::DownlevelFlags::VIEW_FORMATS;
    (format.has_srgb_suffix() && flags.contains(views)).then(|| format.remove_srgb_suffix())
}

/// v1.0 R17b: the UI pipeline, drawing in `format` without depth. With
/// `srgb_ui`, `format` is a non-sRGB view of the frame and the shader's
/// fragments are sRGB values ([`ui_shader`]).
fn create_ui_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    page_layers: Option<u32>,
    srgb_ui: bool,
    format: wgpu::TextureFormat,
) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("ui shader"),
        source: ui_shader(page_layers, srgb_ui),
    });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("hud"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_ui"),
            compilation_options: Default::default(),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<UiVertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Float32, 3 => Float32x4],
            })],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some("fs_ui"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    })
}

impl Renderer {
    pub async fn new(window: Arc<Window>, vsync: bool, options: Options) -> Result<Self, String> {
        // The art is drawn while the graphics device opens.
        let art = std::thread::spawn(textures::Art::draw);
        Self::from_display(support::Display::open(window).await?, art, vsync, options).await
    }

    async fn from_display(
        display: support::Display,
        art: std::thread::JoinHandle<textures::Art>,
        vsync: bool,
        options: Options,
    ) -> Result<Self, String> {
        let support::Display { window, instance, surface, adapter, flags, available, features } = display;
        let info = adapter.get_info();
        log::info!("GPU: {} ({:?})", info.name, info.backend);
        let gpu_name = format!("{} ({:?})", info.name, info.backend);

        log::info!(
            "GPU limits: {} array layers, {} sampled textures/stage, {} px, vertex storage {}, comparison samplers {}, timestamp queries {}",
            available.max_texture_array_layers,
            available.max_sampled_textures_per_shader_stage,
            available.max_texture_dimension_2d,
            flags.contains(wgpu::DownlevelFlags::VERTEX_STORAGE),
            flags.contains(wgpu::DownlevelFlags::COMPARISON_SAMPLERS),
            features.contains(wgpu::Features::TIMESTAMP_QUERY)
        );
        let support::DevicePlan { atlas, limits, shadows, timestamps } =
            support::DevicePlan::new(available, flags, features, options.gpu_timestamps).map_err(|reason| {
                format!("{gpu_name}: {reason}. Try an updated driver or another graphics adapter.")
            })?;
        let paged_blocks = atlas.paged;
        let page_layers = atlas.layers;
        log::info!(
            "Texture arrays: {} blocks in {}/{} pages, {} icons in {}/2 pages, {page_layers} layers/page, {} fragment textures",
            tex::COUNT,
            atlas.blocks,
            tex::PAGES,
            textures::item_layers(),
            atlas.items,
            limits.max_sampled_textures_per_shader_stage
        );
        if !shadows {
            log::warn!("Sun shadows disabled for this device: no comparison samplers");
        }
        if options.gpu_timestamps && !timestamps {
            log::warn!("GPU timestamps unsupported, frame timings unavailable");
        }
        let multi_draw = support::multi_draw(info.backend, flags, features);
        let mut required = wgpu::Features::empty();
        required.set(wgpu::Features::TIMESTAMP_QUERY, timestamps);
        required.set(wgpu::Features::INDIRECT_FIRST_INSTANCE, multi_draw);
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("device"),
                required_features: required,
                required_limits: limits,
                ..Default::default()
            })
            .await
            .map_err(|e| format!("Cannot start the graphics device on {gpu_name}: {e}"))?;
        // Surface loss can be recovered in place. Device loss invalidates
        // all resources. Notify the event loop so it can take the ordinary
        // save-and-exit path without touching the UI from a driver thread.
        let device_failure = Arc::new(std::sync::OnceLock::new());
        let failure = device_failure.clone();
        device.set_device_lost_callback(move |reason, message| {
            if !matches!(reason, wgpu::DeviceLostReason::Destroyed) {
                let _ = failure
                    .set(format!("Lost the graphics device ({reason:?}). {message}\nRestart VoxelCraft to reconnect."));
            }
        });
        crate::launch::mark("graphics device");
        let queue = submission::Uploads::new(queue);
        let arena = arena::QuadArena::new(&device, &device.limits());

        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let (surface_format, format) = presentation::formats(&caps.formats)?;
        let ui_format = srgb_ui_format(format, flags);
        match ui_format {
            Some(ui) => log::info!("UI blends sRGB values ({format:?} frame, {ui:?} UI view)"),
            None => log::info!("UI blends in linear light: no non-sRGB view of the {format:?} frame"),
        }
        // COPY_SRC lets `--screenshot` read the frame back.
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | (caps.usages & wgpu::TextureUsages::COPY_SRC);
        let config = wgpu::SurfaceConfiguration {
            usage,
            format: surface_format,
            width: size.width.clamp(1, device.limits().max_texture_dimension_2d),
            height: size.height.clamp(1, device.limits().max_texture_dimension_2d),
            present_mode: Self::present_mode(vsync),
            // On Metal this sets the layer's drawable count; see
            // `voxelcraft::performance::metal_drawable_count`.
            desired_maximum_frame_latency: options.frame_latency,
            alpha_mode: presentation::alpha_mode(&caps.alpha_modes)?,
            view_formats: ui_format.filter(|_| surface_format == format).into_iter().collect(),
            color_space: Default::default(),
        };
        log::info!(
            "Presentation: {}x{}, {:?}, surface {surface_format:?}, frame {format:?}, UI {ui_format:?}, copy source {}",
            config.width,
            config.height,
            config.present_mode,
            usage.contains(wgpu::TextureUsages::COPY_SRC)
        );
        presentation::configure(&surface, &device, &config).await?;
        let depth = Self::create_depth(&device, &config);

        // --- Bind groups -------------------------------------------------
        let views = view::Bindings::new(&device, shadows);
        let globals_layout = views.layout();

        let layout_entries = blocks_layout_entries();
        let blocks_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blocks layout"),
            entries: &layout_entries,
        });
        crate::launch::mark("surface");
        let art = art.join().unwrap_or_else(|e| std::panic::resume_unwind(e));
        let block_textures = BlockTextures::new(&device, &queue, blocks_layout.clone(), page_layers, &art);
        drop(art);
        crate::launch::mark("textures");
        let mipmap_levels = textures::MIP_LEVELS - 1;
        let blocks_bg = block_textures.bind_group(&device, mipmap_levels);

        let font_view = Self::create_font_texture(&device, &queue);
        let ui_images = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("ui images"),
            size: wgpu::Extent3d { width: ui::IMAGE_ATLAS, height: ui::IMAGE_ATLAS, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        // v1.0 R17c: the painted book, drawn by the book screens.
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &ui_images,
                mip_level: 0,
                origin: wgpu::Origin3d { x: book_art::BOOK_RECT.x, y: book_art::BOOK_RECT.y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &book_art::book(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(book_art::BOOK_RECT.w * 4),
                rows_per_image: Some(book_art::BOOK_RECT.h),
            },
            wgpu::Extent3d { width: book_art::BOOK_RECT.w, height: book_art::BOOK_RECT.h, depth_or_array_layers: 1 },
        );
        let ui_images_view = ui_images.create_view(&Default::default());
        let font_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("font layout"),
            entries: &font_layout_entries(),
        });
        let font_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("font"),
            layout: &font_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&font_view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&ui_images_view) },
            ],
        });
        let ui_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui pipeline layout"),
            bind_group_layouts: &[Some(globals_layout), Some(&blocks_layout), Some(&font_layout)],
            immediate_size: 0,
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pipeline layout"),
            bind_group_layouts: &[Some(globals_layout), Some(&blocks_layout)],
            immediate_size: 0,
        });
        let chunk_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("chunk pipeline layout"),
            bind_group_layouts: &[Some(globals_layout), Some(&blocks_layout), Some(arena.layout())],
            immediate_size: 0,
        });

        // --- Pipelines ---------------------------------------------------
        let chunk_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("chunk shader"),
            source: lit_shader(CHUNK_WGSL, paged_blocks, shadows),
        });
        let overlay_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("overlay shader"),
            source: block_shader(OVERLAY_WGSL, paged_blocks),
        });

        // Quads come from the arena's storage buffers (vertex pulling); the
        // only vertex input is the per-draw chunk origin.
        // v1.0 gap track 6c: and the chunk's world origin (x, z), which
        // seeds the plants' and bamboo's offsets (`block_offset`).
        let chunk_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<ChunkInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![1 => Float32x3, 2 => Sint32x3, 3 => Uint32],
        })];
        let ordered_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<blend::FaceInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![1 => Float32x3, 2 => Sint32x3, 3 => Uint32, 4 => Uint32],
        })];
        let make_chunk_pipeline = |label: &str,
                                   fs: &str,
                                   blend: Option<wgpu::BlendState>,
                                   depth_write: bool,
                                   cull_mode: Option<wgpu::Face>,
                                   ordered: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&chunk_layout),
                vertex: wgpu::VertexState {
                    module: &chunk_shader,
                    entry_point: Some(if ordered { "vs_ordered" } else { "vs_main" }),
                    compilation_options: Default::default(),
                    buffers: if ordered { &ordered_buffers } else { &chunk_buffers },
                },
                primitive: wgpu::PrimitiveState { cull_mode, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(depth_write),
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &chunk_shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let back = Some(wgpu::Face::Back);
        let alpha = Some(wgpu::BlendState::ALPHA_BLENDING);

        let make_line_pipeline = || {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("outline"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &overlay_shader,
                    entry_point: Some("vs_line"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 12,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3],
                    })],
                },
                primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::LineList, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &overlay_shader,
                    entry_point: Some("fs_line"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };

        let sky_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sky shader"),
            source: wgpu::ShaderSource::Wgsl(SKY_WGSL.into()),
        });
        let make_sky_pipeline = |label: &str, vs: &str, fs: &str, compare, blend: Option<wgpu::BlendState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &sky_shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(compare),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &sky_shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        // Compiling these is most of a launch, and none needs another, so
        // each compiles on its own thread.
        macro_rules! compile {
            ($($name:ident = $make:expr;)+) => {
                let ($($name,)+) = std::thread::scope(|scope| {
                    $(let $name = scope.spawn(|| $make);)+
                    ($($name.join().unwrap_or_else(|e| std::panic::resume_unwind(e)),)+)
                });
            };
        }
        compile! {
            opaque_pipeline = make_chunk_pipeline("opaque", "fs_opaque", None, true, back, false);
            cutout_pipeline = make_chunk_pipeline("cutout", "fs_cutout", None, true, back, false);
            // Cross planes are seen from both sides.
            cross_pipeline = make_chunk_pipeline("cross", "fs_cutout", None, true, None, false);
            // Only the water surface seen from below retains back faces.
            translucent_pipeline = make_chunk_pipeline("translucent", "fs_translucent", alpha, false, None, false);
            ordered_pipeline = make_chunk_pipeline("ordered", "fs_translucent", alpha, false, None, true);
            line_pipeline = make_line_pipeline();
            // The sky only fills pixels still at the cleared far depth.
            sky_pipeline = make_sky_pipeline("sky", "vs_sky", "fs_sky", wgpu::CompareFunction::GreaterEqual, None);
            // v1.0 R17b: the UI draws in passes of its own, without depth, on
            // the frame's UI view (`Frame::ui_view`).
            ui_pipeline =
                create_ui_pipeline(&device, &ui_layout, paged_blocks, ui_format.is_some(), ui_format.unwrap_or(format));
            sun = sun::Sun::new(&device, &chunk_layout, &chunk_shader, chunk_buffers[0].as_ref().unwrap());
            water = water::Water::new(&device, &chunk_layout, &chunk_shader, &chunk_buffers);
            particles =
                particles::ParticlePass::new(&device, &queue, globals_layout, &blocks_layout, format, paged_blocks);
            entities =
                entity::EntityPass::new(&device, &queue, globals_layout, &blocks_layout, format, paged_blocks, shadows);
            outline = outline::Outline::new(&device, format);
            blur = blur::Blur::new(&device, format, ui_format);
            block_models = block_model::BlockModelPass::new(&device, &layout, format, paged_blocks, shadows);
            weather = weather::WeatherPass::new(&device, &layout, format);
            border = border::BorderPass::new(&device, &layout, format, paged_blocks);
            clouds = clouds::CloudPass::new(&device, &layout, format);
            panorama = panorama::PanoramaPass::new(&device, format);
        }

        // --- Shared buffers ----------------------------------------------
        let indices: Vec<u32> = (0..MAX_QUADS_PER_DRAW).flat_map(|q| [0, 1, 2, 2, 3, 0].map(|i| q * 4 + i)).collect();
        let quad_indices = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("quad indices"),
            contents: bytemuck::cast_slice(&indices),
            usage: wgpu::BufferUsages::INDEX,
        });
        let instance_capacity = 1024;
        let instances = Self::create_instance_buffer(&device, instance_capacity);
        let line_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("outline"),
            size: 24 * 12,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ui_capacity = 256;
        let ui_buf = Self::create_ui_buffer(&device, ui_capacity);
        let (buffers, images) = queue.take_bytes();
        log::info!("Initial graphics uploads: {buffers} bytes of buffers, {images} bytes of textures");
        let gpu_timer = timestamps.then(|| gpu_timer::GpuTimer::new(&device, &queue));

        Ok(Self {
            window,
            instance,
            adapter,
            sun_supported: shadows,
            frame_format: format,
            presenter: None,
            recovery: Default::default(),
            device_failure,
            reconfigurations: 0,
            surface,
            device,
            queue,
            config,
            depth,
            views,
            sun,
            water,
            pack_faces: Default::default(),
            blocks_bg,
            block_textures,
            hand_skin: Some(0),
            pack_textures: Default::default(),
            pack_art: pack_textures::PackArt::default(),
            mipmap_levels,
            font_bg,
            ui_images,
            portrait: None,
            portrait_at: None,
            panorama,
            icon: None,
            opaque_pipeline,
            cutout_pipeline,
            cross_pipeline,
            translucent_pipeline,
            ordered_pipeline,
            blends: Default::default(),
            line_pipeline,
            sky_pipeline,
            ui_pipeline,
            ui_format,
            entities,
            outline,
            blur,
            edges: None,
            particles,
            block_models,
            held_models: Vec::new(),
            weather,
            border,
            clouds,
            quad_indices,
            instances,
            instance_capacity,
            line_buf,
            ui_buf,
            ui_capacity,
            meshes: Default::default(),
            draws: draws::Draws::new(multi_draw),
            columns: Default::default(),
            mesh_revision: 0,
            arena,
            vsync,
            brightness: 0.5,
            stats: RenderStats::default(),
            gpu_name,
            adapter_name: info.name.clone(),
            backend: info.backend,
            visible: Vec::new(),
            nearest: Vec::new(),
            instance_scratch: Vec::new(),
            capture: Capture::Idle,
            icon_requested: false,
            icon_error: None,
            icon_cancels: 0,
            offscreen: None,
            offscreen_frames: [None, None],
            last_submission: None,
            force_offscreen: false,
            present_modes: caps.present_modes.clone(),
            skipped_frames: 0,
            hidden: false,
            frame_serial: 0,
            gpu_timer,
            options,
        })
    }

    pub fn graphics_error(&self) -> Option<&str> {
        match &self.capture {
            Capture::Failed(reason) => Some(reason),
            _ => self.device_failure.get().map(String::as_str),
        }
    }

    pub fn options(&self) -> Options {
        self.options
    }

    pub fn backend(&self) -> wgpu::Backend {
        self.backend
    }

    /// The number of the frame most recently begun.
    pub fn frame_serial(&self) -> u64 {
        self.frame_serial
    }

    /// Whether frames are timed on the GPU: "render passes", "unsupported"
    /// (asked for, but the adapter lacks `TIMESTAMP_QUERY`) or "off".
    pub fn gpu_timestamps(&self) -> &'static str {
        match (self.options.gpu_timestamps, &self.gpu_timer) {
            (_, Some(_)) => "render passes",
            (true, None) => "unsupported",
            (false, None) => "off",
        }
    }

    /// (frame serial, GPU milliseconds) of the frames timed and read back
    /// since the last call. Call [`Renderer::wait_idle`] first to include
    /// the frames still in flight.
    pub fn take_gpu_times(&mut self) -> Vec<(u64, f32)> {
        self.gpu_timer.as_mut().map_or_else(Vec::new, |timer| {
            timer.collect();
            timer.take_results()
        })
    }

    /// Frames left untimed because the readback ring was full, and timed
    /// frames whose timestamps were unusable.
    pub fn gpu_timer_losses(&self) -> Option<(u64, u64)> {
        self.gpu_timer.as_ref().map(|t| (t.missed, t.invalid))
    }

    /// The present mode requested from wgpu and the concrete mode it resolves to.
    pub fn present_modes(&self) -> (wgpu::PresentMode, wgpu::PresentMode) {
        let requested = self.config.present_mode;
        (requested, resolve_present_mode(requested, &self.present_modes))
    }

    /// Current GPU memory telemetry; device totals are absent on backends without an allocator report.
    pub fn gpu_memory(&self) -> GpuMemory {
        let report = self.device.generate_allocator_report();
        GpuMemory {
            device_allocated: report
                .as_ref()
                .map(|r| r.total_allocated_bytes)
                .or_else(|| metal_allocated_bytes(self.backend, &self.adapter_name)),
            device_reserved: report.map(|r| r.total_reserved_bytes),
            chunk_arena: (self.arena.used_bytes(), self.arena.capacity_bytes()),
        }
    }

    /// Blocks until the GPU has finished all submitted work.
    pub fn wait_idle(&self) {
        let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
    }

    /// v0.18 Track 7: copies the UI image atlas region `rect` from `rgba`
    /// (rows `rect.w * 4` bytes).
    pub fn upload_ui_image(&mut self, rect: ui::ImageRect, rgba: &[u8]) {
        debug_assert_eq!(rgba.len(), (rect.w * rect.h * 4) as usize);
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.ui_images,
                mip_level: 0,
                origin: wgpu::Origin3d { x: rect.x, y: rect.y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(rect.w * 4), rows_per_image: Some(rect.h) },
            wgpu::Extent3d { width: rect.w, height: rect.h, depth_or_array_layers: 1 },
        );
    }

    /// v1.7 Track 3 (DEF-05): the resource packs' block model faces
    /// (`resource_pack::models::Blocks::gpu_words`), placed after the
    /// game's baked Java faces in the terrain shader's face table, which is
    /// made anew with them (nothing changes when there were none and are
    /// none).
    pub fn set_pack_faces(&mut self, words: &[u32]) {
        if words.is_empty() && self.pack_faces.is_empty() {
            return;
        }
        let mut all = crate::mesh::java_face_words();
        self.pack_faces.set((all.len() / 12) as u32, words);
        all.extend_from_slice(words);
        let java_faces = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("java model faces"),
            contents: bytemuck::cast_slice(&all),
            usage: wgpu::BufferUsages::STORAGE,
        });
        self.views.set_faces(&self.device, java_faces);
        self.sun.invalidate();
    }

    /// v0.18 Track 7: whether the title panorama's faces are on the GPU.
    pub fn panorama_loaded(&self) -> bool {
        self.panorama.loaded()
    }

    /// v0.18 Track 7: uploads the decoded panorama faces (kept until exit).
    pub fn set_panorama(&mut self, faces: &panorama::Faces) {
        self.panorama.upload(&self.device, &self.queue, faces);
    }

    /// GPU bytes the panorama's faces take.
    pub fn panorama_bytes(&self) -> u64 {
        self.panorama.bytes
    }

    /// v1.0 R17b: draws `range` of the UI buffer into `target` (a UI view:
    /// [`Frame::ui_view`] or the blur's), within `vp`, in a pass of its own.
    fn ui_pass(
        &self,
        encoder: &mut Recording,
        target: &wgpu::TextureView,
        label: &str,
        vp: Viewport,
        range: std::ops::Range<u32>,
        phase: Phase,
    ) {
        if range.is_empty() {
            return;
        }
        let mut pass = encoder.begin(
            phase,
            wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            },
        );
        pass.set_viewport(vp.x as f32, vp.y as f32, vp.width as f32, vp.height as f32, 0.0, 1.0);
        pass.set_scissor_rect(vp.x, vp.y, vp.width, vp.height);
        pass.set_pipeline(&self.ui_pipeline);
        pass.set_bind_group(0, &self.views.world.group, &[]);
        pass.set_bind_group(1, &self.blocks_bg, &[]);
        pass.set_bind_group(2, &self.font_bg, &[]);
        pass.set_vertex_buffer(0, self.ui_buf.slice(..));
        if let (Some(first), Some(image)) = (self.portrait_at, &self.portrait)
            && range.contains(&first)
            && first + 6 <= range.end
        {
            if first > range.start {
                pass.draw(range.start..first, 0..1);
            }
            pass.set_bind_group(2, &image.ui, &[]);
            pass.draw(first..first + 6, 1..2);
            if first + 6 < range.end {
                pass.set_bind_group(2, &self.font_bg, &[]);
                pass.draw(first + 6..range.end, 0..1);
            }
            return;
        }
        pass.draw(range, 0..1);
    }

    /// v0.18 Track 7: draws a title frame, the panorama then `ui`; false if
    /// it was skipped (window hidden) or no panorama is loaded.
    pub fn render_title(&mut self, view: panorama::View, ui: &[UiVertex]) -> bool {
        self.portrait_at = None;
        self.portrait = None;
        if !self.panorama.loaded() {
            return false;
        }
        let Some(mut frame) = self.begin_frame() else { return false };
        self.panorama.prepare(&self.queue, view, self.size());
        let blurred = view.blur > 0;
        if ui.len() > self.ui_capacity {
            self.ui_capacity = ui.len().next_power_of_two();
            self.ui_buf = Self::create_ui_buffer(&self.device, self.ui_capacity);
        }
        if !ui.is_empty() {
            self.queue.write_buffer(&self.ui_buf, 0, bytemuck::cast_slice(ui));
        }
        let mut encoder = Recording::new(&self.device, self.gpu_timer.as_ref(), self.stats.passes);
        // v1.0 R17: under a screen, the panorama is drawn sharp into the
        // menu blur's scene target and blurred onto the frame by the same
        // passes as the world (Java's `Screen.extractBlurredBackground` and
        // `GameRenderer.processBlurEffect`).
        if blurred {
            let (w, h) = self.size();
            self.blur.prepare(&self.device, &self.queue, (w, h), view.blur, [0.0, 0.0, w as f32, h as f32]);
            if let Some(scene) = self.blur.scene() {
                let mut pass = encoder.begin(
                    Phase::Title,
                    wgpu::RenderPassDescriptor {
                        label: Some("title blur"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: scene,
                            depth_slice: None,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                        multiview_mask: None,
                    },
                );
                self.panorama.draw_blur(&mut pass);
            }
            self.blur.finish(&mut encoder, &frame.ui_view, [0, 0, w, h]);
        }
        // The blur passes already wrote a blurred frame; otherwise the
        // panorama is drawn sharp onto the frame.
        if !blurred {
            let mut pass = encoder.begin(
                Phase::Title,
                wgpu::RenderPassDescriptor {
                    label: Some("title"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &frame.view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0.0),
                            store: wgpu::StoreOp::Discard,
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                },
            );
            self.panorama.draw(&mut pass);
        }
        // v1.0 R17b: the screen in a pass of its own on the UI view.
        self.ui_pass(
            &mut encoder,
            &frame.ui_view,
            "title ui",
            Viewport::full(self.size()),
            0..ui.len() as u32,
            Phase::Menu,
        );
        self.last_submission = self.queue.submit([encoder.finish(&mut self.stats, Some((0, 0)))]);
        frame.views += 1;
        self.stats.views = 1;
        self.stats.ui_vertices = ui.len();
        self.end_frame(frame);
        true
    }

    /// How many icon requests [`Renderer::clear_world`] has dropped: a
    /// capture that sees this change stops waiting for its frame.
    pub fn icon_cancels(&self) -> u64 {
        self.icon_cancels
    }

    /// v0.18 Track 7: copies the centred square of the next frame's first
    /// view, drawn without its HUD (as Java takes the icon before the GUI),
    /// for [`Renderer::poll_icon`]. Ignored while one is being read back.
    pub fn request_icon(&mut self) {
        if self.icon.is_none() {
            self.icon_requested = true;
        }
    }

    /// v0.18 Track 7: the requested icon's square of pixels (RGBA, side x
    /// side) once the GPU has finished it, `Some(Err)` if it can't be read.
    /// Never waits for the GPU.
    pub fn poll_icon(&mut self) -> Option<Result<(Vec<u8>, u32), String>> {
        use std::sync::atomic::Ordering;
        if let Some(e) = self.icon_error.take() {
            return Some(Err(e));
        }
        let state = self.icon.as_ref()?.state.load(Ordering::Acquire);
        if state == 0 {
            let _ = self.device.poll(wgpu::PollType::Poll);
            return None;
        }
        let icon = self.icon.take()?;
        if state != 1 {
            return Some(Err("the icon's frame couldn't be read back".into()));
        }
        let mapped = icon.buffer.slice(..).get_mapped_range().map_err(|e| e.to_string());
        let out = mapped.map(|mapped| {
            let mut pixels = Vec::with_capacity(icon.side as usize * icon.side as usize * 4);
            for padded in mapped.chunks_exact(icon.row as usize) {
                let line = &padded[..icon.side as usize * 4];
                for px in line.as_chunks::<4>().0 {
                    pixels.extend_from_slice(&if icon.bgra {
                        [px[2], px[1], px[0], 255]
                    } else {
                        [px[0], px[1], px[2], 255]
                    });
                }
            }
            (pixels, icon.side)
        });
        icon.buffer.unmap();
        Some(out)
    }

    /// Copies `texture` (the frame) to the CPU, waiting for the GPU: width,
    /// height and opaque RGBA rows.
    fn read_target(&self, texture: &wgpu::Texture) -> Result<(u32, u32, Vec<u8>), String> {
        let (w, h) = (texture.width(), texture.height());
        let (row, size) = presentation::read_layout(w, h, self.device.limits().max_buffer_size)?;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("capture"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        let (send, recv) = std::sync::mpsc::channel();
        buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
            let _ = send.send(r);
        });
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e| e.to_string())?;
        recv.try_recv().map_err(|e| e.to_string())?.map_err(|e| e.to_string())?;
        let bgra = presentation::bgra(texture.format());
        let mapped = buffer.slice(..).get_mapped_range().map_err(|e| e.to_string())?;
        let mut pixels = Vec::with_capacity(w as usize * h as usize * 4);
        for padded in mapped.chunks_exact(row as usize) {
            let line = &padded[..w as usize * 4];
            for px in line.as_chunks::<4>().0 {
                pixels.extend_from_slice(&if bgra { [px[2], px[1], px[0], 255] } else { [px[0], px[1], px[2], 255] });
            }
        }
        drop(mapped);
        buffer.unmap();
        Ok((w, h, pixels))
    }

    fn present_mode(vsync: bool) -> wgpu::PresentMode {
        if vsync { wgpu::PresentMode::AutoVsync } else { wgpu::PresentMode::AutoNoVsync }
    }

    fn create_depth(device: &wgpu::Device, config: &wgpu::SurfaceConfiguration) -> wgpu::TextureView {
        device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("depth"),
                size: wgpu::Extent3d { width: config.width, height: config.height, depth_or_array_layers: 1 },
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

    fn create_instance_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("chunk instances"),
            size: (capacity * std::mem::size_of::<ChunkInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    fn create_ui_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("hud"),
            size: (capacity * std::mem::size_of::<UiVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// A 16x16 texture array of `layers` layers with the given mip levels.
    fn create_texture_array(
        device: &wgpu::Device,
        queue: &submission::Uploads,
        label: &str,
        layers: u32,
        mips: Vec<Vec<u8>>,
    ) -> wgpu::TextureView {
        Self::create_sized_texture_array(device, queue, label, textures::SIZE as u32, layers, &mips)
    }

    /// A `size` x `size` texture array of `layers` layers with the given
    /// mip levels (v1.1 Track 7: the 32 × 32 page is the second size).
    fn create_sized_texture_array(
        device: &wgpu::Device,
        queue: &submission::Uploads,
        label: &str,
        size: u32,
        layers: u32,
        mips: &[impl AsRef<[u8]>],
    ) -> wgpu::TextureView {
        Self::array_view(&Self::create_sized_texture(device, queue, label, size, layers, mips))
    }

    fn array_view(texture: &wgpu::Texture) -> wgpu::TextureView {
        texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        })
    }

    /// The texture of [`Self::create_sized_texture_array`], filled.
    fn create_sized_texture(
        device: &wgpu::Device,
        queue: &submission::Uploads,
        label: &str,
        size: u32,
        layers: u32,
        mips: &[impl AsRef<[u8]>],
    ) -> wgpu::Texture {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: size, height: size, depth_or_array_layers: layers },
            mip_level_count: mips.len() as u32,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        for (level, data) in mips.iter().enumerate() {
            let (s, data) = (size >> level, data.as_ref());
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(s * 4), rows_per_image: Some(s) },
                wgpu::Extent3d { width: s, height: s, depth_or_array_layers: layers },
            );
        }
        texture
    }

    /// v1.5 Track 6 (DEF-04): the skin's tiles (`SKIN_TILES`, which the
    /// first-person arms draw from) hold `skin` (`None`: the default) for
    /// the views drawn next. Each view is submitted on its own, so each
    /// split-screen player's arms show their own skin; nothing is written
    /// while the skin stays the same.
    fn set_hand_skin(&mut self, skin: Option<&voxelcraft::entity::player_skin::SkinImage>) {
        let key = skin.map_or(0, |s| s.hash());
        if self.hand_skin == Some(key) {
            return;
        }
        self.hand_skin = Some(key);
        let default;
        let pixels = if let Some(skin) = skin {
            skin.pixels()
        } else {
            default = crate::entity::player_model::skin_pixels();
            &default
        };
        use crate::entity::player_model::{SKIN_TILES, SKIN_TILES_END};
        let mut layer = SKIN_TILES;
        while layer < SKIN_TILES_END {
            let (texture, z) = self.block_textures.layer(layer).expect("arm layer is in the block atlas");
            let count = (texture.depth_or_array_layers() - z).min(u32::from(SKIN_TILES_END - layer));
            let mips = textures::skin_tile_mips(
                pixels,
                usize::from(layer - SKIN_TILES),
                count as usize,
                texture.width() as usize,
            );
            self.block_textures.write(&self.queue, layer, count, &mips);
            layer += count as u16;
        }
    }

    fn create_font_texture(device: &wgpu::Device, queue: &submission::Uploads) -> wgpu::TextureView {
        let (atlas, (width, height)) = ui::font_atlas();
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("font"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::R8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            texture.as_image_copy(),
            &atlas,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width), rows_per_image: None },
            size,
        );
        texture.create_view(&Default::default())
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.recovery.resize(width, height);
        if self.recovery.minimized {
            return;
        }
        let limit = self.device.limits().max_texture_dimension_2d;
        let size = (width.min(limit), height.min(limit));
        if size != self.size() {
            (self.config.width, self.config.height) = size;
            self.depth = Self::create_depth(&self.device, &self.config);
            if let Some(edges) = &mut self.edges {
                edges.release();
            }
            self.offscreen = None;
        }
    }

    /// Whether the last frame had no window to go to: it is minimised or
    /// covered, so drawing often is wasted.
    pub fn hidden(&self) -> bool {
        self.hidden || self.minimized()
    }

    /// Whether the window is minimised, where the system says (Wayland
    /// doesn't). Asking is a round trip on X11, so a focused window, which
    /// never is, isn't asked.
    pub fn minimized(&self) -> bool {
        !self.window.has_focus() && self.window.is_minimized() == Some(true)
    }

    pub fn vsync(&self) -> bool {
        self.vsync
    }

    /// Java's Brightness: how far each light level moves along the lightmap's
    /// `notGamma` curve (0 Moody, 0.5 Default, 1 Bright).
    pub fn set_brightness(&mut self, brightness: f32) {
        self.brightness = brightness.clamp(0.0, 1.0);
    }

    /// Java's Mipmap Levels (0 to 4): how many of the textures' smaller
    /// levels distant surfaces may sample. Every level stays uploaded, so a
    /// change only replaces the sampler and its bind group: no texture work.
    pub fn set_mipmap_levels(&mut self, levels: u32) {
        let levels = levels.min(textures::MIP_LEVELS - 1);
        if levels != self.mipmap_levels {
            self.mipmap_levels = levels;
            self.sun.invalidate();
            self.blocks_bg = self.block_textures.bind_group(&self.device, levels);
        }
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        self.vsync = vsync;
        self.config.present_mode = Self::present_mode(vsync);
        self.recovery.requested = true;
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    pub fn upload_mesh(&mut self, pos: IVec3, mesh: MeshData) {
        self.release_mesh(pos);
        self.columns.install(pos);
        for (part, slice) in self.arena.parts(&mesh).enumerate() {
            let key = MeshKey { chunk: pos, part: part as u32 };
            let alloc = self.arena.alloc(&self.device, &self.queue, &slice);
            let offsets = slice.offsets;
            let tints = (alloc.offset + slice.quads.len() as u32) * 4;
            let range = offsets[TRANSLUCENT * 6] as usize..offsets[(TRANSLUCENT + 1) * 6] as usize;
            let tops = offsets[TRANSLUCENT * 6 + 2] as usize..offsets[TRANSLUCENT * 6 + 3] as usize;
            let mut water = water::patches(&slice.quads[tops]);
            water.bank_top = water::bank_top(&slice);
            let centres = slice.quads[range].iter().map(|q| self.pack_faces.centre(q)).collect();
            self.mesh_revision += 1;
            self.meshes.insert(
                key,
                ChunkMesh {
                    alloc,
                    quads: slice.records(),
                    tints,
                    offsets,
                    centres,
                    cutout_layers: sun::cutout_layers(&slice, &self.pack_faces),
                    water,
                    turned_passes: mesh.turned_passes,
                    revision: self.mesh_revision,
                },
            );
        }
    }

    /// Forgets every chunk mesh, entity and weather sheet (leaving a world).
    pub fn clear_world(&mut self) {
        self.columns = Default::default();
        self.meshes.clear();
        self.visible.clear();
        self.blends.clear();
        if let Some(edges) = &mut self.edges {
            edges.release();
        }
        self.portrait = None;
        self.arena.clear();
        self.set_entities(&Default::default(), None);
        self.clear_sun();
        self.clear_water();
        self.set_weather(&[]);
        // v0.18 Track 7: an icon asked for or being read back belongs to the
        // world (or dimension) being left; nobody must write it. Counting the
        // cancel lets a capture still waiting for it try again.
        if self.icon_requested || self.icon.is_some() || self.icon_error.is_some() {
            self.icon_cancels += 1;
        }
        self.icon_requested = false;
        self.icon = None;
        self.icon_error = None;
        // Nothing of the new world is drawn yet: an icon retry waits for a
        // frame of it rather than the last one's chunk count.
        self.stats.visible = 0;
    }

    pub fn remove_mesh(&mut self, pos: IVec3) {
        self.columns.remove(pos);
        self.release_mesh(pos);
    }

    fn release_mesh(&mut self, pos: IVec3) {
        let mut key = MeshKey { chunk: pos, part: 0 };
        while let Some(m) = self.meshes.remove(&key) {
            self.arena.free(m.alloc, m.quads);
            key.part += 1;
        }
    }

    fn selection_lines(&mut self, p: &FrameParams) -> u32 {
        let Some(shape) = &p.highlight else { return 0 };
        let vertices = shape.relative(p.camera);
        let data = bytemuck::cast_slice(&vertices);
        if data.len() as u64 > self.line_buf.size() {
            self.line_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("selection edges"),
                size: data.len().next_power_of_two() as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !data.is_empty() {
            self.queue.write_buffer(&self.line_buf, 0, data);
        }
        vertices.len() as u32
    }

    /// Draws a frame covering the whole window; returns `false` if it was
    /// skipped (window hidden or layout changed during recovery).
    pub fn render(&mut self, p: &FrameParams) -> bool {
        let Some(mut frame) = self.begin_frame() else { return false };
        self.draw_view(&mut frame, p, Viewport::full(self.size()), None);
        self.end_frame(frame);
        true
    }

    /// Acquires the window image for a frame drawn as one or more views
    /// ([`Renderer::draw_view`], then [`Renderer::end_frame`]). `None` if the
    /// frame should be skipped (window hidden or layout changed during recovery).
    pub fn begin_frame(&mut self) -> Option<Frame> {
        use presentation::Acquisition;
        if self.graphics_error().is_some() {
            return None;
        }
        let animation_start = std::time::Instant::now();
        let animation_bytes = self.tick_pack_animations(animation_start);
        let animation_ms = animation_start.elapsed().as_secs_f64() * 1000.0;
        let acquire_start = std::time::Instant::now();
        let acquired = self.acquire();
        let acquire_ms = acquire_start.elapsed().as_secs_f64() * 1000.0;
        let copying = self.capture_pending() || self.icon_requested;
        self.hidden = matches!(acquired, Acquisition::Unavailable);
        let frame = match acquired {
            Acquisition::Window(surface) => Some(surface),
            Acquisition::Unavailable if self.force_offscreen || copying => None,
            Acquisition::Unavailable | Acquisition::Resized => {
                self.skipped_frames += 1;
                // Close this frame's accounting even while hidden. The next
                // visible frame must not inherit the whole minimized interval.
                self.queue.submit([]);
                let (buffers, textures) = self.queue.take_bytes();
                let (chunks, copies) = self.arena.take_traffic();
                log::debug!(target:"voxelcraft::frames",
                    "Skipped frame: buffer_bytes={buffers} texture_bytes={textures} of_buffers_chunk_bytes={chunks} of_textures_animation_bytes={animation_bytes} arena_copy_bytes={copies}");
                let _ = self.device.poll(wgpu::PollType::Poll);
                std::thread::sleep(std::time::Duration::from_millis(8));
                return None;
            }
        };
        let direct = frame.as_ref().filter(|_| !presentation::intermediate(&self.config, self.frame_format, copying));
        let indirect = direct.is_none();
        let ui_format = self.ui_format;
        let target = if let Some(surface) = direct {
            self.offscreen = None;
            &surface.texture
        } else {
            self.indirect_target()
        };
        let view = target.create_view(&Default::default());
        let ui_view = target.create_view(&wgpu::TextureViewDescriptor { format: ui_format, ..Default::default() });
        self.stats = RenderStats {
            acquire_ms,
            animation_ms,
            animation_bytes,
            reconfigurations: self.reconfigurations,
            ..Default::default()
        };
        self.frame_serial += 1;
        if let Some(timer) = &mut self.gpu_timer {
            timer.begin(self.frame_serial);
        }
        Some(Frame { surface: frame, indirect, view, ui_view, views: 0 })
    }

    /// Draws one camera's view into `vp` (physical pixels). Each view is
    /// submitted on its own, so per-view buffers can be refilled between
    /// calls ([`Renderer::set_entities`], [`Renderer::set_weather`]). The
    /// first view of a frame clears the whole image.
    pub fn draw_view(&mut self, frame: &mut Frame, p: &FrameParams, vp: Viewport, world: Option<&crate::world::World>) {
        let view = &frame.view;
        let camera = view::Camera::new(p, vp);
        let view_proj = camera.matrix;
        let frustum = &camera.frustum;

        // Sort front to back for early-z. Break distance ties by chunk
        // coordinates so coincident faces stay stable after a reload.
        self.visible.clear();
        let size = CHUNK_SIZE_I as f64;
        let mut resident_sections = 0;
        let mut visible_sections = 0;
        let relative = |key: MeshKey| (key.chunk.as_dvec3() * size - p.camera).as_vec3();
        self.nearest.clear();
        for (place, &key) in self.meshes.keys().iter().enumerate() {
            resident_sections += usize::from(key.part == 0);
            let origin = relative(key);
            if frustum.intersects(origin, origin + Vec3::splat(size as f32)) {
                let center = origin + Vec3::splat(size as f32 / 2.0);
                visible_sections += usize::from(key.part == 0);
                self.nearest.push(meshes::near_first(center.length_squared(), key, place as u32));
            }
        }
        self.nearest.sort_unstable();

        self.instance_scratch.clear();
        self.draws.clear();
        for (i, &number) in self.nearest.iter().enumerate() {
            let place = meshes::place(number);
            let (key, mesh) = (self.meshes.keys()[place as usize], &self.meshes[place]);
            let origin = relative(key);
            let faces = facing_faces(origin);
            let dist2 = meshes::dist2(number);
            self.visible.push(meshes::Visible { dist2, mesh: place, key, origin: origin.to_array(), faces });
            self.instance_scratch.push(ChunkInstance {
                offset: origin.to_array(),
                origin: key.origin().to_array(),
                tints: mesh.tints,
            });
            // Each pass draws the face groups that can face the camera,
            // merging adjacent groups into one draw.
            self.draws.push(Eye::View, mesh, i as u32, |kind| mesh.mask(faces, kind));
        }
        let cloud_offset = self.clouds.prepare(&self.device, &self.queue, p.camera, p.clouds);
        let mut globals = Globals {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: view_proj.inverse().to_cols_array_2d(),
            fog_color: [p.fog_color[0], p.fog_color[1], p.fog_color[2], 1.0],
            zenith_color: [p.zenith_color[0], p.zenith_color[1], p.zenith_color[2], 1.0],
            environment: [
                match p.dimension {
                    crate::world::terrain::Dimension::Overworld => 0.0,
                    crate::world::terrain::Dimension::Nether => 1.0,
                    crate::world::terrain::Dimension::End => 2.0,
                },
                f32::from(p.enhanced_graphics),
                p.camera.x.rem_euclid(128.0) as f32,
                p.camera.z.rem_euclid(128.0) as f32,
            ],
            sun: [p.sun_dir.x, p.sun_dir.y, p.sun_dir.z, p.time % 3600.0],
            params: [p.fog_start, p.fog_end, p.daylight, p.rain],
            // `brightness = max(0, gamma - darknessEffectBrightnessModifier)`.
            effects: [
                p.night_vision,
                (self.brightness - p.darkness.blend).max(0.0),
                p.darkness.scale,
                2.0 * (0.5 * p.fov_y).tan() / vp.height.max(1) as f32,
            ],
            ambient: {
                let [r, g, b] = p.dimension.ambient_light_color();
                [r, g, b, if p.dimension.has_sky() { 0.0 } else { 1.0 }]
            },
            clouds: [cloud_offset[0], cloud_offset[1], cloud_offset[2], 0.0],
            fog: [p.fog_start, p.fog_end, p.fog_render[0], p.fog_render[1]],
            fog_ends: {
                let [start, end] = p.sky_occluder.unwrap_or([0.0; 2]);
                [p.sky_end, p.cloud_end, start, end]
            },
            sky_light: [p.sky_light_color[0], p.sky_light_color[1], p.sky_light_color[2], horizon::aerial_haze(p)],
            sunrise: p.sunrise,
            cloud_color: p.cloud_color,
            fog_srgb: {
                let [r, g, b] = voxelcraft::atmosphere::encode(p.fog_color);
                [r, g, b, f32::from(p.improved_fog)]
            },
            lightmap: [
                p.lightmap.block_factor,
                p.lightmap.boss_darkening,
                f32::from(p.enhanced_graphics && self.pack_art.average(tex::GRASS_SIDE).is_none()),
                f32::from(p.enhanced_graphics && self.pack_art.average(tex::LAVA).is_none()),
            ],
            block_tint: [BLOCK_LIGHT_TINT[0], BLOCK_LIGHT_TINT[1], BLOCK_LIGHT_TINT[2], 0.0],
            end_flash: p.lightmap.end_flash.unwrap_or([0.0, 1.0, 0.0, 0.0]),
            sun_matrix: Mat4::IDENTITY.to_cols_array_2d(),
            shadows: [0.0; 4],
            shadow_extent: [0.0, 25.0, 37.0, 0.0],
            water: [0.0, 0.0, 1.0, f32::from(p.enhanced_graphics)],
            damage: selection::Damage::new(&p.cracks),
        };
        let lines = self.selection_lines(p);
        // v1.5 Track 6 (DEF-04): this view's player's skin on the arms.
        if let Some(hand) = &p.hand {
            self.set_hand_skin(hand.skin.as_ref());
        }
        let hand = p.hand.as_ref().map(|h| (h, p.forward, p.fov_y, vp.aspect(), p.view_effect));
        let caster = (self.sun_supported
            && p.enhanced_graphics
            && p.entity_shadows
            && p.sun_shadows != Quality::Off
            && p.dimension.has_sky()
            && p.sun_dir.y > 0.025
            && p.rain < 1.0
            && p.night_vision < 1.0)
            .then(|| sun::Projection::new(camera.eye, p.sun_dir));
        self.block_models.set(
            &self.device,
            &self.queue,
            &p.block_models,
            &self.held_models,
            &p.signs,
            hand,
            p.camera,
            p.time as f64 * 20.0,
            caster.as_ref(),
        );
        let sunlight = self.prepare_sun(frame.views, &camera, p, &mut globals);
        let reflect = self.prepare_water(frame.views, &camera, vp, p, &mut globals, world);
        self.views.world.write(&self.queue, &globals);
        if self.instance_scratch.len() > self.instance_capacity {
            self.instance_capacity = self.instance_scratch.len().next_power_of_two();
            self.instances = Self::create_instance_buffer(&self.device, self.instance_capacity);
        }
        if !self.instance_scratch.is_empty() {
            self.queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&self.instance_scratch));
        }
        self.draws.upload(&self.device, &self.queue);
        let hud = &p.ui;
        if hud.len() > self.ui_capacity {
            self.ui_capacity = hud.len().next_power_of_two();
            self.ui_buf = Self::create_ui_buffer(&self.device, self.ui_capacity);
        }
        if !hud.is_empty() {
            self.queue.write_buffer(&self.ui_buf, 0, bytemuck::cast_slice(hud));
        }

        let mut stats = std::mem::take(&mut self.stats);
        stats.meshes = resident_sections;
        stats.visible += visible_sections;
        if frame.views < stats.coverage.len() {
            stats.coverage[frame.views] = p.coverage;
            stats.fog[frame.views] = globals.fog;
        }
        stats.views += 1;
        let mut encoder = Recording::new(&self.device, self.gpu_timer.as_ref(), stats.passes);
        encoder.work.mobs = p.mob_counts;
        encoder.work.shadow_only = self.entities.shadow_only;
        encoder.work.models = p.block_models.len();
        self.prepare_portrait(&mut encoder, p.portrait.as_ref(), frame.views, &globals, &mut stats);
        let deck = self.clouds.layer(cloud_offset[1]);
        self.prepare_blends(&mut encoder.commands, &mut stats, &camera, deck, frame.views);
        let order = &self.blends[frame.views];
        self.particles.upload(&self.queue, &camera, &order.particles);
        if let Some(plan) = sunlight {
            self.draw_sun(&mut encoder, plan, &mut stats);
        }
        if reflect {
            self.draw_water(&mut encoder, &mut stats);
        }
        // v0.15 Track D: glowing entities into the outline mask, only on
        // frames that have one.
        let glowing = self.entities.glowing();
        if glowing {
            let (mask, _) = self.outline.mask(&self.device, (self.config.width, self.config.height));
            let mut pass = encoder.begin(
                Phase::Mask,
                wgpu::RenderPassDescriptor {
                    label: Some("glow mask"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: mask,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            // Nothing drawn: no colour, no coverage.
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                },
            );
            pass.set_viewport(vp.x as f32, vp.y as f32, vp.width as f32, vp.height as f32, 0.0, 1.0);
            pass.set_scissor_rect(vp.x, vp.y, vp.width, vp.height);
            pass.set_bind_group(0, &self.views.world.group, &[]);
            pass.set_bind_group(1, &self.blocks_bg, &[]);
            self.entities.draw_mask(&mut pass);
        }
        // v0.18 Track 2: with a blurring menu open, the world and HUD go to
        // the blur's scene target, and the menu is drawn after the blur.
        let blurring = p.blur > 0;
        let under = if blurring { p.ui_under_blur.min(hud.len()) } else { hud.len() };
        // v0.18 Track 7: a world icon is taken from the first view, before its
        // HUD; a frame blurred by a menu waits for one that isn't.
        let icon_now = self.icon_requested && frame.views == 0 && !blurring;
        if icon_now {
            self.icon_requested = false;
        }
        if blurring {
            let size = (self.config.width, self.config.height);
            let rect = [vp.x as f32, vp.y as f32, (vp.x + vp.width) as f32, (vp.y + vp.height) as f32];
            self.blur.prepare(&self.device, &self.queue, size, p.blur, rect);
        }
        let output = if blurring { self.blur.scene() } else { None }.unwrap_or(view);
        let smoothing = p.enhanced_graphics && p.edge_smoothing;
        let scene = if smoothing {
            self.edges.get_or_insert_with(|| edges::Edges::new(&self.device, self.frame_format)).prepare(
                &self.device,
                &self.queue,
                output,
                &self.depth,
                vp,
            )
        } else {
            if let Some(edges) = &mut self.edges {
                edges.release();
            }
            output
        };
        let clear =
            wgpu::LoadOp::Clear(wgpu::Color { r: p.sky_color[0], g: p.sky_color[1], b: p.sky_color[2], a: 1.0 });
        // Later views preserve the earlier rectangles of the output.
        // The intermediate only ever needs its current rectangle.
        let load = if frame.views == 0 { clear } else { wgpu::LoadOp::Load };
        {
            let mut pass = encoder.begin(
                Phase::Opaque,
                wgpu::RenderPassDescriptor {
                    label: Some("main"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: scene,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: if smoothing { clear } else { load },
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                        view: &self.depth,
                        depth_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0.0),
                            store: if smoothing { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard },
                        }),
                        stencil_ops: None,
                    }),
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                },
            );
            // Scale reversed depth by a power of two. A surface can
            // reach the near plane even indoors or during camera bob.
            // The upper half lets hands share this pass without a clear.
            // Smoothing samples world depth first and clears it for hands.
            let world_max = if p.hand.is_some() { 0.5 } else { 1. };
            pass.set_viewport(vp.x as f32, vp.y as f32, vp.width as f32, vp.height as f32, 0.0, world_max);
            pass.set_scissor_rect(vp.x, vp.y, vp.width, vp.height);
            pass.set_bind_group(0, &self.views.world.group, &[]);
            pass.set_bind_group(1, &self.blocks_bg, &[]);
            pass.set_index_buffer(self.quad_indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.set_vertex_buffer(0, self.instances.slice(..));

            for (phase, pipeline, kind) in [
                (Phase::Opaque, &self.opaque_pipeline, OPAQUE),
                (Phase::Cutout, &self.cutout_pipeline, CUTOUT),
                (Phase::Cross, &self.cross_pipeline, CROSS),
            ] {
                pass.phase = phase;
                pass.set_pipeline(pipeline);
                stats.quads += self.draws.draw(Eye::View, kind, &mut pass, &self.arena);
            }
            pass.phase = Phase::Actors;
            self.entities.draw(&mut pass);
            pass.phase = Phase::Models;
            self.block_models.draw_world(&mut pass);
            pass.phase = Phase::Particles;
            self.particles.draw(&mut pass);

            // Sky after terrain so early-z skips covered pixels.
            pass.phase = Phase::Sky;
            pass.set_pipeline(&self.sky_pipeline);
            pass.draw(0..3, 0..1);

            if lines > 0 {
                pass.phase = Phase::Selection;
                pass.set_pipeline(&self.line_pipeline);
                pass.set_vertex_buffer(0, self.line_buf.slice(..));
                pass.draw(0..lines, 0..1);
            }

            pass.set_vertex_buffer(0, self.instances.slice(..));
            // The sections past the sorted faces' budget, farthest first.
            pass.phase = Phase::Translucent;
            pass.set_pipeline(&self.translucent_pipeline);
            let mut page = None;
            for i in (order.coarse_from..self.visible.len()).rev() {
                let v = &self.visible[i];
                let mesh = &self.meshes[v.mesh];
                let offsets = &mesh.offsets[TRANSLUCENT * 6..TRANSLUCENT * 6 + 7];
                face_runs(offsets, mesh.mask(v.faces, TRANSLUCENT), |first_quad, quads| {
                    if page != Some(mesh.alloc.page) {
                        pass.page(self.arena.bind_group(mesh.alloc.page));
                        page = Some(mesh.alloc.page);
                    }
                    let base = (mesh.alloc.offset + first_quad) * 4;
                    pass.draw_indexed(0..quads * 6, base as i32, i as u32..i as u32 + 1);
                    stats.quads += quads as u64;
                    stats.coarse_blends += 1;
                });
            }
            self.draw_blends(&mut pass, &mut stats, order);
            pass.phase = Phase::Border;
            self.border.draw(&mut pass);

            if glowing && let Some(mask) = self.outline.bind_group() {
                pass.phase = Phase::Outline;
                pass.set_pipeline(&self.outline.pipeline);
                pass.set_bind_group(0, mask, &[]);
                pass.draw(0..3, 0..1);
            }
            let hands = if smoothing {
                drop(pass);
                let depth = p.hand.as_ref().map(|_| &self.depth);
                self.edges.as_ref().unwrap().finish(&mut encoder, output, depth, vp, load)
            } else {
                p.hand.as_ref().map(|_| pass)
            };
            if let Some(mut pass) = hands {
                pass.set_viewport(vp.x as f32, vp.y as f32, vp.width as f32, vp.height as f32, world_max, 1.);
                pass.set_bind_group(0, &self.views.world.group, &[]);
                pass.set_bind_group(1, &self.blocks_bg, &[]);
                pass.phase = Phase::Hands;
                self.block_models.draw_hands(&mut pass);
            }
        }
        // v1.0 R17b: the UI draws in passes of its own on a UI view
        // (`Frame::ui_view`, or the blur's), so it blends sRGB values.
        if !icon_now && under > 0 {
            // The HUD under a blurring menu goes into the blur's scene.
            let target = if blurring { self.blur.scene_ui() } else { None }.unwrap_or(&frame.ui_view);
            self.ui_pass(&mut encoder, target, "hud", vp, 0..under as u32, Phase::Hud);
        }
        if blurring {
            self.blur.finish(&mut encoder, &frame.ui_view, [vp.x, vp.y, vp.width, vp.height]);
            self.ui_pass(&mut encoder, &frame.ui_view, "menu", vp, under as u32..hud.len() as u32, Phase::Menu);
        }
        if icon_now {
            self.copy_icon(&mut encoder.commands, &*frame, vp);
            self.ui_pass(&mut encoder, &frame.ui_view, "hud after icon", vp, 0..hud.len() as u32, Phase::Hud);
        }
        stats.ui_vertices += hud.len();
        self.last_submission = self.queue.submit([encoder.finish(&mut stats, Some((frame.views, visible_sections)))]);
        if let Some(icon) = &self.icon
            && icon.state.load(std::sync::atomic::Ordering::Acquire) == 0
            && icon_now
        {
            let state = icon.state.clone();
            icon.buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                state.store(if r.is_ok() { 1 } else { 2 }, std::sync::atomic::Ordering::Release);
            });
        }
        frame.views += 1;
        stats.gpu_bytes = self.arena.capacity_bytes();
        stats.gpu_used_bytes = self.arena.used_bytes();
        self.stats = stats;
    }

    /// v0.18 Track 7: copies the centred square of `vp` into a buffer for
    /// [`Renderer::poll_icon`] (Java's `GameRenderer.takeAutoScreenshot`).
    fn copy_icon(&mut self, encoder: &mut wgpu::CommandEncoder, frame: &Frame, vp: Viewport) {
        let target = frame.view.texture();
        let (dx, dy, side) = voxelcraft::title::icon::square_crop(vp.width, vp.height);
        let (row, size) = match presentation::read_layout(side, side, self.device.limits().max_buffer_size) {
            Ok(layout) => layout,
            Err(e) => {
                self.icon_error = Some(e);
                return;
            }
        };
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("world icon"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: target,
                mip_level: 0,
                origin: wgpu::Origin3d { x: vp.x + dx, y: vp.y + dy, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(side) },
            },
            wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
        );
        let bgra = presentation::bgra(target.format());
        self.icon = Some(IconReadback { buffer, side, row, bgra, state: Arc::default() });
    }

    /// Saves a requested screenshot and presents the frame.
    pub fn end_frame(&mut self, frame: Frame) {
        self.blends.truncate(frame.views);
        self.sun.retain_views(frame.views);
        self.stats.shadow_bytes = self.sun.bytes();
        (self.stats.buffer_uploads, self.stats.texture_uploads) = self.queue.take_bytes();
        (self.stats.chunk_uploads, self.stats.growth_bytes) = self.arena.take_traffic();
        if frame.indirect
            && let Some(surface) = &frame.surface
        {
            let presenter =
                self.presenter.get_or_insert_with(|| presentation::Presenter::new(&self.device, self.config.format));
            let mut encoder = Recording::new(&self.device, self.gpu_timer.as_ref(), self.stats.passes);
            presenter.draw(&self.device, &frame.view, &surface.texture, &mut encoder);
            self.last_submission = self.queue.submit([encoder.finish(&mut self.stats, None)]);
        }
        if self.capture_pending() || log::log_enabled!(target:"voxelcraft::frames",log::Level::Debug) {
            let s = &self.stats;
            log::info!(target:"voxelcraft::frames",
                "Frame work: serial={} passes={} draws={} submitted_vertices={} ui_draws={} ui_vertices={} present_draws={} chunks={} terrain_quads={} sorted_faces={} coarse={} blend_hits={} blend_upload={} blend_copied={}",
                self.frame_serial,s.passes,s.draw_calls,s.vertices,s.ui_draws,s.ui_vertices,s.presentation_draws,s.meshes,s.quads,s.sorted_faces,s.coarse_blends,s.blend_cache_hits,s.blend_bytes,s.blend_copy_bytes);
            log::info!(target:"voxelcraft::frames",
                "Effects: terrain_shadow_draws={} actor_shadow_draws={} sun_quads={} refresh={} hits={} shadow_bytes={} mirror_draws={} mirror_quads={} mirror_pixels={} hidden_water_patches={} water_cell_checks={} portrait_draws={} portrait_hits={}",
                s.terrain_shadow_draws,s.actor_shadow_draws,s.shadow_quads,s.shadow_refreshes,s.shadow_hits,s.shadow_bytes,s.reflection_draws,s.reflection_quads,s.reflection_pixels,s.obscured_water,s.water_cell_checks,s.portrait_draws,s.portrait_hits);
            log::info!(target:"voxelcraft::frames",
                "Traffic: buffer_bytes={} texture_bytes={} of_buffers_chunk_bytes={} of_textures_animation_bytes={} arena_copy_bytes={}",
                s.buffer_uploads,s.texture_uploads,s.chunk_uploads,s.animation_bytes,s.growth_bytes);
            for (i, work) in s.per_view.iter().take(s.views).enumerate() {
                log::info!(target:"voxelcraft::frames","View {i}: {work} coverage={:?} fog={:?}",s.coverage[i],s.fog[i]);
            }
        }
        if self.capture_pending() {
            log::info!("Quad arena: {}", self.arena.describe());
            log::info!(
                "Graphics frame {}: {}x{}, {} view(s), {:.3} ms pack animations, {:.3} ms acquire, {} window reconfigurations, indirect {}",
                self.frame_serial,
                self.config.width,
                self.config.height,
                self.stats.views,
                self.stats.animation_ms,
                self.stats.acquire_ms,
                self.stats.reconfigurations,
                frame.indirect
            );
            let result = self.read_target(frame.view.texture());
            self.capture.complete(result);
        }
        if let Some(timer) = &mut self.gpu_timer
            && let Some(commands) = timer.resolve(&self.device, self.stats.passes)
        {
            self.queue.submit([commands]);
            timer.submitted(self.frame_serial);
        }
        if let Some(surface) = frame.surface {
            self.window.pre_present_notify();
            self.queue.present(surface);
            crate::launch::first_frame();
        } else if self.force_offscreen {
            let [older, newer] = std::mem::take(&mut self.offscreen_frames);
            if let Some(submission_index) = older {
                let _ =
                    self.device.poll(wgpu::PollType::Wait { submission_index: Some(submission_index), timeout: None });
            }
            self.offscreen_frames = [newer, self.last_submission.take()];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_vendor = "apple")]
    #[test]
    fn metal_allocation_is_reported_only_for_the_matching_adapter() {
        use objc2_metal::{MTLCreateSystemDefaultDevice, MTLDevice};
        let Some(device) = MTLCreateSystemDefaultDevice() else { return };
        let name = device.name().to_string();
        let bytes = metal_allocated_bytes(wgpu::Backend::Metal, &name);
        assert!(bytes.is_some(), "the default Metal device reports its allocation");
        assert_eq!(metal_allocated_bytes(wgpu::Backend::Vulkan, &name), None);
        assert_eq!(metal_allocated_bytes(wgpu::Backend::Metal, "some other gpu"), None);
    }

    #[test]
    fn auto_present_modes_resolve_like_wgpu() {
        use wgpu::PresentMode as P;
        assert_eq!(resolve_present_mode(P::AutoNoVsync, &[P::Fifo, P::Immediate]), P::Immediate);
        assert_eq!(resolve_present_mode(P::AutoNoVsync, &[P::Fifo, P::Mailbox]), P::Mailbox);
        assert_eq!(resolve_present_mode(P::AutoNoVsync, &[P::Fifo]), P::Fifo);
        assert_eq!(resolve_present_mode(P::AutoVsync, &[P::Fifo, P::FifoRelaxed]), P::FifoRelaxed);
        assert_eq!(resolve_present_mode(P::Mailbox, &[P::Fifo]), P::Mailbox);
    }

    #[test]
    fn unshadowed_variants_do_not_require_comparison_samplers() {
        for source in [CHUNK_WGSL, ENTITY_WGSL, MODEL_WGSL] {
            for paged in [None, Some(707), Some(2048)] {
                let wgpu::ShaderSource::Wgsl(wgsl) = lit_shader(source, paged, false) else { unreachable!() };
                assert!(!wgsl.contains("sampler_comparison"));
                let module =
                    naga::front::wgsl::parse_str(&wgsl).unwrap_or_else(|e| panic!("{}", e.emit_to_string(&wgsl)));
                naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                    .validate(&module)
                    .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&wgsl)));
            }
        }
    }
    #[test]
    fn shared_uniform_layout_matches_every_rust_offset() {
        use std::mem::offset_of;
        let module = naga::front::wgsl::parse_str(include_str!("shaders/globals.wgsl")).unwrap();
        let ty = module.types.iter().find(|(_, t)| t.name.as_deref() == Some("Globals")).unwrap().1;
        let naga::TypeInner::Struct { members, span } = &ty.inner else { panic!("expected uniform structure") };
        macro_rules! offsets {
            ($($name:ident),+) => {
                [$( (stringify!($name),offset_of!(Globals,$name)), )+
                    ("damage_min_count",offset_of!(Globals,damage.min_count)),
                    ("damage_max",offset_of!(Globals,damage.max)),
                    ("damage_cells",offset_of!(Globals,damage.cells)),
                ]
            };
        }
        let rust = offsets!(
            view_proj,
            inv_view_proj,
            fog_color,
            zenith_color,
            sun,
            params,
            clouds,
            environment,
            effects,
            ambient,
            fog,
            fog_ends,
            sky_light,
            sunrise,
            cloud_color,
            fog_srgb,
            lightmap,
            block_tint,
            end_flash,
            sun_matrix,
            shadows,
            shadow_extent,
            water
        );
        let shader: Vec<_> = members.iter().map(|m| (m.name.as_deref().unwrap(), m.offset as usize)).collect();
        assert_eq!(shader, rust);
        assert_eq!(*span as usize, std::mem::size_of::<Globals>());
    }

    #[test]
    fn shaders_parse_and_validate() {
        let shaders = [
            ("chunk", CHUNK_WGSL),
            ("block_model", MODEL_WGSL),
            ("entity", ENTITY_WGSL),
            ("particles", PARTICLES_WGSL),
            ("border", BORDER_WGSL),
            ("overlay", OVERLAY_WGSL),
            ("blur", include_str!("shaders/blur.wgsl")),
            ("edges", include_str!("shaders/edges.wgsl")),
            ("sky", SKY_WGSL),
            ("weather", WEATHER_WGSL),
            ("outline", include_str!("shaders/outline.wgsl")),
            ("clouds", CLOUDS_WGSL),
            ("panorama", include_str!("shaders/panorama.wgsl")),
        ];
        for (name, source) in shaders {
            for paged in [None, Some(707), Some(1024), Some(2048)] {
                let wgpu::ShaderSource::Wgsl(source) = block_shader(source, paged) else { unreachable!() };
                if let Some(layers) = paged.filter(|_| source.contains("BLOCK_PAGING")) {
                    let page = format!("const PAGE_LAYERS: u32 = {layers}u;");
                    assert!(source.contains(&page) && source.contains("BLOCK_PAGING: bool = true"), "{name}");
                }
                let module = naga::front::wgsl::parse_str(&source)
                    .unwrap_or_else(|e| panic!("{name}, paged={paged:?}: {}", e.emit_to_string(&source)));
                naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                    .validate(&module)
                    .unwrap_or_else(|e| panic!("{name}, paged={paged:?}: {}", e.emit_to_string(&source)));
            }
        }
    }

    /// v1.9 Track 8: the chunk shader blends Improved Fog as Java 26.4's
    /// `terrain.fsh` does, toward the same sky the sky pass draws, and the
    /// sky draws Java's occluder; both read the angles where `Globals` puts
    /// them.
    #[test]
    fn improved_fog_and_the_sky_occluder_follow_java() {
        for line in [
            "const ENVIRONMENTAL_BACKGROUND_BLEND_START: f32 = 0.9;",
            "max(smoothstep(ENVIRONMENTAL_BACKGROUND_BLEND_START, 1.0, environmental), render_distance);",
            "let target_color = mix(g.fog_srgb.rgb, background, background_fog);",
            "return from_srgb(mix(to_srgb(color), target_color, fog));",
            "if g.fog_srgb.w > 0.5 {",
        ] {
            assert!(CHUNK_WGSL.contains(line), "chunk.wgsl no longer has: {line}");
        }
        for source in [CHUNK_WGSL, SKY_WGSL] {
            assert!(source.contains("fn sky_background(dir: vec3<f32>) -> vec3<f32> {"));
            assert!(source.contains("let t = clamp((angle - start) / (end - start), 0.0, 1.0);"));
            assert!(source.contains("color = srgb_mix(color, g.fog_color.rgb, t * t * (3.0 - 2.0 * t));"));
        }
        assert!(SKY_WGSL.contains("return vec4<f32>(sky_background(normalize(far.xyz / far.w)), 1.0);"));
        // Java's smoothstep(start, end, angle) with start above end, as the
        // shader writes it out.
        let alpha = |[start, end]: [f32; 2], angle: f32| {
            let t = ((angle - start) / (end - start)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        assert_eq!(alpha([-1.0, -8.0], 0.0), 0.0);
        assert_eq!(alpha([-1.0, -8.0], -8.0), 1.0);
        assert_eq!(alpha([-1.0, -8.0], -4.5), 0.5);
        assert_eq!(alpha([40.0, 20.0], 30.0), 0.5);
    }

    /// v1.1 Track 7: the shaders that sample the 32 × 32 page bind it where
    /// `blocks_bg` puts it and address it from `tex::BIG_BASE`, past every
    /// item icon; the item array still fits an Apple GPU's 2048 layers.
    #[test]
    fn the_32_page_is_bound_and_addressed_as_the_shaders_expect() {
        for (name, source) in [("block_model", MODEL_WGSL), ("overlay", OVERLAY_WGSL)] {
            assert!(source.contains(&format!("@group(1) @binding({BIG_BINDING}) var big:")), "{name}");
            let base = tex::BIG_BASE;
            assert!(
                source.contains(&format!("const BIG_BASE: u32 = {base}u;"))
                    || source.contains(&format!("const BIG_BASE: i32 = {base};")),
                "{name}"
            );
        }
        let entries = blocks_layout_entries();
        assert!(entries.iter().any(|e| e.binding == BIG_BINDING));
        let overflow = atlas::ITEM_OVERFLOW_BINDING;
        assert!(entries.iter().any(|e| e.binding == overflow));
        for shader in [MODEL_WGSL, OVERLAY_WGSL, ENTITY_WGSL, PARTICLES_WGSL] {
            assert!(shader.contains(&format!("@group(1) @binding({overflow}) var item_overflow:")));
        }
        assert_eq!(entries.len(), tex::PAGES + 4);
        assert!(tex::ITEM_BASE as u32 + textures::item_layers() <= tex::BIG_BASE as u32);
        assert!(textures::item_layers() <= 2048, "{} item layers", textures::item_layers());
        let mips = textures::generate_big_mips();
        assert_eq!(mips.len() as u32, voxelcraft::content::big_art::MIP_LEVELS);
        assert_eq!(mips.iter().map(Vec::len).sum::<usize>(), voxelcraft::content::big_art::gpu_bytes());
    }

    /// v1.0 R17b: the UI's specialization, which writes sRGB values for
    /// the frame's non-sRGB view, parses and validates however the block
    /// textures are paged.
    #[test]
    fn the_srgb_ui_shader_parses_and_validates() {
        for paged in [None, Some(707), Some(1024), Some(2048)] {
            for srgb in [false, true] {
                let wgpu::ShaderSource::Wgsl(source) = ui_shader(paged, srgb) else { unreachable!() };
                assert_eq!(source.contains("const SRGB_UI: bool = true;"), srgb);
                let module = naga::front::wgsl::parse_str(&source)
                    .unwrap_or_else(|e| panic!("paged={paged:?}: {}", e.emit_to_string(&source)));
                naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                    .validate(&module)
                    .unwrap_or_else(|e| panic!("paged={paged:?}: {}", e.emit_to_string(&source)));
            }
        }
    }

    /// v1.0 R17b: the UI draws through a non-sRGB view of an sRGB frame
    /// only where the adapter allows views in another format for surfaces
    /// and textures.
    #[test]
    fn the_ui_view_needs_an_srgb_frame_and_view_formats() {
        use wgpu::{DownlevelFlags as D, TextureFormat as F};
        let both = D::SURFACE_VIEW_FORMATS | D::VIEW_FORMATS;
        assert_eq!(srgb_ui_format(F::Bgra8UnormSrgb, both), Some(F::Bgra8Unorm));
        assert_eq!(srgb_ui_format(F::Rgba8UnormSrgb, D::all()), Some(F::Rgba8Unorm));
        assert_eq!(srgb_ui_format(F::Bgra8UnormSrgb, D::VIEW_FORMATS), None);
        assert_eq!(srgb_ui_format(F::Bgra8UnormSrgb, D::SURFACE_VIEW_FORMATS), None);
        assert_eq!(srgb_ui_format(F::Bgra8Unorm, both), None, "only an sRGB frame has a UI view");
    }

    #[test]
    fn terrain_flame_layers_match_the_shadow_cache_and_animation() {
        let shader = include_str!("shaders/chunk.wgsl");
        for (name, layer) in [("FIRE_0", tex::FIRE_0), ("SOUL_FIRE_0", tex::SOUL_FIRE_0), ("FIRE_1", tex::FIRE_1)] {
            assert!(shader.contains(&format!("const {name}: u32 = {layer}u;")));
        }
    }

    /// v1.0 gap Track 5c: the translucent shader animates the portal's own
    /// layer, which sits on the first texture page however the layers are
    /// paged.
    #[test]
    fn the_portal_animation_names_the_portal_layer() {
        let layer = crate::world::block::tex::PORTAL;
        assert!(include_str!("shaders/chunk.wgsl").contains(&format!("const PORTAL_LAYER: u32 = {layer}u;")));
        assert!(layer < 256, "the portal's second sample reads the first page");
    }

    fn runs(offsets: &[u32], mask: u8) -> Vec<(u32, u32)> {
        let mut out = Vec::new();
        face_runs(offsets, mask, |a, b| out.push((a, b)));
        out
    }

    #[test]
    fn split_screen_viewports_tile_the_window() {
        for size in [(1, 1), (1, 8), (9, 1)] {
            for count in 1..=4 {
                for side in [false, true] {
                    for vp in Viewport::split(size, count, side) {
                        assert!(vp.width > 0 && vp.height > 0);
                        assert!(vp.x + vp.width <= size.0 && vp.y + vp.height <= size.1);
                    }
                }
            }
        }
        assert_eq!(Viewport::split((1601, 901), 1, false), vec![Viewport::full((1601, 901))]);
        for count in 2..=4 {
            for side in [false, true] {
                let views = Viewport::split((1601, 901), count, side);
                assert_eq!(views.len(), count);
                let area: u32 = views.iter().map(|v| v.width * v.height).sum();
                assert_eq!(area, 1601 * 901, "{count} {side}");
                assert!(views.iter().all(|v| v.x + v.width <= 1601 && v.y + v.height <= 901));
            }
        }
        let [top, bottom] = Viewport::split((1600, 900), 2, false)[..] else { panic!() };
        assert_eq!((top.y, top.height, bottom.y, bottom.width), (0, 450, 450, 1600));
        let [left, right] = Viewport::split((1600, 900), 2, true)[..] else { panic!() };
        assert_eq!((left.width, right.x, right.height), (800, 800, 900));
    }

    #[test]
    fn face_runs_merge_adjacent_and_empty_groups() {
        let offsets = [0, 1, 3, 6, 10, 15, 21];
        assert_eq!(runs(&offsets, 0b111111), [(0, 21)]);
        assert_eq!(runs(&offsets, 0b101001), [(0, 1), (6, 4), (15, 6)]);
        assert_eq!(runs(&offsets, 0), []);
        // Group 1 is empty, so it bridges groups 0 and 2.
        let offsets = [0, 4, 4, 6, 6, 6, 9];
        assert_eq!(runs(&offsets, 0b000101), [(0, 6)]);
        assert_eq!(runs(&offsets, 0b100001), [(0, 4), (6, 3)]);
    }

    #[test]
    fn face_runs_fit_the_index_buffer_without_skipping_or_repeating_quads() {
        let cap = MAX_QUADS_PER_DRAW;
        for len in [0, cap - 1, cap, cap + 1, 2 * cap, 3 * cap + 17, 1_466_368] {
            // A nonzero start and a run spanning two adjacent face groups.
            let end = 23 + len;
            let draws = runs(&[0, 23, 23 + len / 2, end, end, end + 5, end + 9], 0b000110);
            assert_eq!(draws.len() as u32, len.div_ceil(cap));
            let mut next = 23;
            for (start, count) in draws {
                assert_eq!(start, next);
                assert!((1..=cap).contains(&count));
                next += count;
            }
            assert_eq!(next, end);
        }
        // One face group alone can exceed the limit. Preserve the gap from culling group 1.
        let n = cap + 1;
        assert_eq!(runs(&[0, n, n + 2, n + 6, n + 6, n + 6, n + 6], 5), [(0, cap), (cap, 1), (n + 2, 4)]);
    }

    #[test]
    fn facing_faces_culls_faces_pointing_away() {
        // Chunk entirely in front of the camera on +X, above it, and level on Z.
        assert_eq!(facing_faces(Vec3::new(10.0, 40.0, -16.0)), 0b111010);
        // Camera inside the chunk sees every direction.
        assert_eq!(facing_faces(Vec3::splat(-16.0)), 0b111111);
        // Water tops can dip below the chunk's min corner.
        assert_ne!(facing_faces(Vec3::new(-16.0, 1.0, -16.0)) & 0b100, 0);
    }

    #[test]
    fn group_mask_follows_face_order() {
        assert_eq!(group_mask(0b000101, TRANSLUCENT), 0b000101);
        // +X +Y +Z -X -Y -Z
        assert_eq!(group_mask(0b000101, OPAQUE), 0b000011);
        assert_eq!(group_mask(0b101010, OPAQUE), 0b111000);
    }
}
