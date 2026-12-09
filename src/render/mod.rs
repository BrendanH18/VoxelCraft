//! wgpu renderer.
//!
//! Chunk meshes live in one vertex buffer per chunk (opaque, cutout and
//! translucent quads back to back) and all share a single quad index buffer.
//! Each frame the visible chunks are frustum culled and sorted, and their
//! camera-relative origins are written into one instance buffer; every
//! chunk draw then selects its origin with `first_instance`. Positions stay
//! camera-relative end to end, so precision holds far from the origin.
//!
//! Depth is reverse-Z with an infinite far plane.

pub mod arena;
mod block_item_sprites;
pub mod block_model;
mod blur;
pub mod book_art;
/// v1.7 Track 5: the world border's wall.
pub mod border;
pub mod brushable;
pub mod clouds;
pub mod entity;
mod gpu_timer;
pub mod hand;
mod item_sprites;
mod outline;
mod pack_textures;
pub mod panorama;
pub mod particles;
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
use rustc_hash::FxHashMap;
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

const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Worst case (3D checkerboard): half the blocks visible on all six sides.
const MAX_QUADS_PER_CHUNK: usize = CHUNK_SIZE * CHUNK_SIZE * CHUNK_SIZE / 2 * 6;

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
    /// x: night vision strength 0..1.
    effects: [f32; 4],
    /// rgb: `visual/ambient_light_color`; w: use the skyless dimension lightmap.
    ambient: [f32; 4],
    /// Java 26.3's fog (`FogData`): environmental start and end on
    /// spherical distance, render-distance start and end on cylindrical.
    fog: [f32; 4],
    /// x: sky fog end, y: cloud fog end, z and w: the sky occluder's start
    /// and end angles (both 0 for none; v1.9 Track 8).
    fog_ends: [f32; 4],
    /// rgb: sRGB `visual/sky_light_color`; w: unused.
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
    lightmap: [f32; 4],
    /// rgb: `visual/block_light_tint` (#FFD88C; no 26.3 dimension or biome
    /// sets another).
    block_tint: [f32; 4],
    /// xyz: the way to the End's flash, w: its intensity (0 when none).
    end_flash: [f32; 4],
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

/// Everything the renderer needs to know about the current frame.
/// Most block-breaking crack decals drawn at once (Java shows every nearby player's).
pub const MAX_CRACKS: usize = 16;

pub struct FrameParams {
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
    /// Seconds since start (animations).
    pub time: f32,
    /// Targeted block and its outline's corners within the cell (beds,
    /// slabs and shaped blocks are smaller).
    pub highlight: Option<(IVec3, [f32; 3], [f32; 3])>,
    /// Blocks being broken (by anyone in view) and the crack texture layer to overlay on each.
    pub cracks: Vec<(IVec3, u16)>,
    /// Free-standing blocks (falling sand and gravel).
    pub block_models: Vec<BlockModel>,
    /// Sign boards and posts (`signs::models`), drawn with the block models.
    pub signs: Vec<signs::SignModel>,
    /// The first-person hand (`None` in third person or with the HUD hidden).
    pub hand: Option<hand::Hand>,
    /// HUD geometry, drawn last.
    pub ui: Vec<UiVertex>,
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
    pub draw_calls: usize,
    pub quads: u64,
    /// GPU memory reserved for chunk quads, and the part in use.
    pub gpu_bytes: u64,
    pub gpu_used_bytes: u64,
    /// Time spent blocked acquiring the swapchain image (vsync wait).
    pub acquire_ms: f64,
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

/// Calls `f(first_quad, quads)` for each contiguous run of face groups in
/// `mask`, given one pass's 7 group offsets. Empty groups never split a run.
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
        let quads = offsets[g] - offsets[first];
        if quads > 0 {
            f(offsets[first], quads);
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
    view: wgpu::TextureView,
    /// v1.0 R17b: the view the UI and the menu blur draw into: the image
    /// in the non-sRGB format where the adapter allows it, so they blend
    /// sRGB values as Java does; otherwise the same view as `view`.
    ui_view: wgpu::TextureView,
    /// A view has been drawn, so later ones must not clear the image.
    drawn: bool,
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
        let (w, h) = (width.max(2), height.max(2));
        let (hw, hh) = (w / 2, h / 2);
        let rect = |x, y, width, height| Self { x, y, width, height };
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
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    depth: wgpu::TextureView,
    globals_buf: wgpu::Buffer,
    globals_bg: wgpu::BindGroup,
    /// v1.7 Track 3: `globals_bg`'s layout, to bind a new face table when
    /// resource pack models change.
    globals_layout: wgpu::BindGroupLayout,
    /// v1.7 Track 3: how many resource pack faces the table holds.
    pack_faces: usize,
    blocks_bg: wgpu::BindGroup,
    /// What `blocks_bg` binds, kept to rebuild it when Mipmap Levels changes.
    block_textures: BlockTextures,
    /// v1.5 Track 6 (DEF-04): the digest of the skin in the skin's tiles
    /// (0: the default skin).
    hand_skin: u64,
    /// v1.6 Track 4 (DEF-05): the layers and mob atlas textures resource
    /// packs replaced, restored to the game's art when no pack does.
    pack_textures: Vec<voxelcraft::resource_pack::textures::Target>,
    /// v1.7 Track 4 (DEF-05): the packs' animated textures and what the
    /// CPU knows of their art.
    pack_art: pack_textures::PackArt,
    /// The Mipmap Levels option: the smallest level samplers may reach.
    mipmap_levels: u32,
    font_bg: wgpu::BindGroup,
    /// v0.18 Track 7: the UI image atlas (wordmark, world icons).
    ui_images: wgpu::Texture,
    /// v0.18 Track 7: the title panorama.
    panorama: panorama::PanoramaPass,
    /// v0.18 Track 7: a world icon read back from a drawn view.
    icon: Option<IconReadback>,
    opaque_pipeline: wgpu::RenderPipeline,
    cutout_pipeline: wgpu::RenderPipeline,
    cross_pipeline: wgpu::RenderPipeline,
    translucent_pipeline: wgpu::RenderPipeline,
    line_pipeline: wgpu::RenderPipeline,
    decal_pipeline: wgpu::RenderPipeline,
    decal_buf: wgpu::Buffer,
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
    meshes: FxHashMap<IVec3, ChunkMesh>,
    arena: arena::QuadArena,
    vsync: bool,
    /// The Brightness option (Java's gamma), 0..1, for every lit pass.
    brightness: f32,
    pub stats: RenderStats,
    pub gpu_name: String,
    /// The name wgpu reports for the adapter, used to match it to its Metal device.
    adapter_name: String,
    backend: wgpu::Backend,
    /// (distance², chunk, camera-relative origin, faces that can face the camera).
    visible: Vec<(f32, IVec3, [f32; 3], u8)>,
    /// The visible chunks' origins for the instance buffer, kept between
    /// frames so drawing allocates nothing once it has grown.
    instance_scratch: Vec<ChunkInstance>,
    capture: Option<std::path::PathBuf>,
    /// v1.0 gap track 6: the next frame is read back into memory instead
    /// (`--item-review`), and the last one read.
    readback_requested: bool,
    readback: Option<(u32, u32, Vec<u8>)>,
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

/// Specialize away paging branches on adapters that can hold all block
/// layers; otherwise `page_layers` (a power of two) layers per page.
/// v1.9 Track 8: the chunk and sky shaders, each with `sky_common.wgsl`
/// (the sky's colour in a direction, which Improved Fog fades terrain
/// into) appended.
const CHUNK_WGSL: &str = concat!(include_str!("shaders/chunk.wgsl"), include_str!("shaders/sky_common.wgsl"));
const SKY_WGSL: &str = concat!(include_str!("shaders/sky.wgsl"), include_str!("shaders/sky_common.wgsl"));

fn block_shader(source: &'static str, page_layers: Option<u32>) -> wgpu::ShaderSource<'static> {
    let source = match page_layers {
        Some(layers) => std::borrow::Cow::Owned(
            source
                .replace("const BLOCK_PAGING: bool = false;", "const BLOCK_PAGING: bool = true;")
                .replace("const PAGE_SHIFT: u32 = 8u;", &format!("const PAGE_SHIFT: u32 = {}u;", layers.ilog2())),
        ),
        None => std::borrow::Cow::Borrowed(source),
    };
    wgpu::ShaderSource::Wgsl(source)
}

/// v1.0 R17b: the overlay shader specialized for the UI pipeline: with
/// `srgb_ui`, its fragments are sRGB values for a non-sRGB view of the
/// frame (`SRGB_UI` in `overlay.wgsl`).
fn ui_shader(page_layers: Option<u32>, srgb_ui: bool) -> wgpu::ShaderSource<'static> {
    let wgpu::ShaderSource::Wgsl(source) = block_shader(include_str!("shaders/overlay.wgsl"), page_layers) else {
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

/// The layout of `blocks_bg`: the first texture page, its sampler, the
/// item icons, then the other pages.
fn blocks_layout_entries() -> Vec<wgpu::BindGroupLayoutEntry> {
    let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        },
        count: None,
    };
    let mut layout_entries = vec![
        texture_entry(0),
        wgpu::BindGroupLayoutEntry {
            binding: 1,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
            count: None,
        },
        texture_entry(2),
    ];
    layout_entries.extend((1..tex::PAGES).map(|page| texture_entry(page as u32 + 2)));
    // v1.1 Track 7: the 32 × 32 page.
    layout_entries.push(texture_entry(BIG_BINDING));
    layout_entries
}

/// v1.1 Track 7: `blocks_bg`'s binding of the 32 × 32 page (`big` in
/// `block_model.wgsl` and `overlay.wgsl`), after the block pages.
const BIG_BINDING: u32 = tex::PAGES as u32 + 2;

/// The block texture pages, item icons and the 32 × 32 page that
/// `blocks_bg` binds.
struct BlockTextures {
    layout: wgpu::BindGroupLayout,
    pages: Vec<wgpu::TextureView>,
    /// v1.5 Track 6 (DEF-04): the pages' textures and their size in layers,
    /// to write a player's skin into the skin's tiles for a view.
    page_textures: Vec<wgpu::Texture>,
    page_layers: u32,
    items: wgpu::TextureView,
    /// v1.6 Track 4 (DEF-05): the item icon array, for resource packs.
    item_texture: wgpu::Texture,
    big: wgpu::TextureView,
    /// v1.8 Track 4 (DEF-05): how many texels a side the pages and the
    /// item icons hold: `textures::SIZE`, or 32 while a resource pack has
    /// art larger than that.
    size: usize,
}

/// The block pages' views and textures and the item icon array's.
type LayerArrays = (Vec<wgpu::TextureView>, Vec<wgpu::Texture>, wgpu::TextureView, wgpu::Texture);

impl BlockTextures {
    /// The block pages and the item icon array holding the game's art at
    /// `size` texels a side.
    ///
    /// Large arrays avoid page-selection cost on capable adapters. Pages
    /// preserve filtering on adapters with smaller arrays (2048 layers on
    /// Apple GPUs, 256 on the most limited) without extra features.
    fn arrays(device: &wgpu::Device, queue: &wgpu::Queue, page_layers: u32, size: usize) -> LayerArrays {
        let block_mips = textures::generate_mips_at(size);
        let block_pages: Vec<_> = (0..tex::COUNT.div_ceil(page_layers))
            .map(|page| {
                let first = page * page_layers;
                let layers = (tex::COUNT - first).min(page_layers);
                let mips = block_mips
                    .iter()
                    .enumerate()
                    .map(|(level, data)| {
                        let bytes = (size >> level).pow(2) * 4;
                        data[first as usize * bytes..(first + layers) as usize * bytes].to_vec()
                    })
                    .collect();
                let texture =
                    Renderer::create_sized_texture(device, queue, "block textures", size as u32, layers, mips);
                (Renderer::array_view(&texture), texture)
            })
            .collect();
        let (pages, page_textures): (Vec<_>, Vec<_>) = block_pages.into_iter().unzip();
        // v1.6 Track 4: the texture is kept, for resource packs' item icons.
        let item_texture = Renderer::create_sized_texture(
            device,
            queue,
            "item icons",
            size as u32,
            textures::item_layers(),
            textures::generate_item_mips_at(size),
        );
        (pages, page_textures, Renderer::array_view(&item_texture), item_texture)
    }

    /// v1.8 Track 4 (DEF-05): holds the game's art at `size` texels a side
    /// from now on, in new arrays (the bind group must be rebuilt, and
    /// whatever was written over the game's art written again).
    fn resize(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, size: usize) {
        let (pages, page_textures, items, item_texture) = Self::arrays(device, queue, self.page_layers, size);
        for old in self.page_textures.iter().chain([&self.item_texture]) {
            old.destroy();
        }
        self.pages = pages;
        self.page_textures = page_textures;
        self.items = items;
        self.item_texture = item_texture;
        self.size = size;
    }

    /// The bind group with a sampler that reaches mip level `levels` at
    /// most (the Mipmap Levels option; 0 samples only the full-size level).
    fn bind_group(&self, device: &wgpu::Device, levels: u32) -> wgpu::BindGroup {
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("blocks sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            lod_max_clamp: levels as f32,
            ..Default::default()
        });
        let mut entries = vec![
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&self.pages[0]) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&self.items) },
        ];
        // Empty pages share page zero rather than allocating unused GPU storage.
        entries.extend((1..tex::PAGES).map(|page| wgpu::BindGroupEntry {
            binding: page as u32 + 2,
            resource: wgpu::BindingResource::TextureView(self.pages.get(page).unwrap_or(&self.pages[0])),
        }));
        entries.push(wgpu::BindGroupEntry {
            binding: BIG_BINDING,
            resource: wgpu::BindingResource::TextureView(&self.big),
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blocks"),
            layout: &self.layout,
            entries: &entries,
        })
    }
}

impl Renderer {
    pub async fn new(window: Arc<Window>, vsync: bool, options: Options) -> Self {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone()).expect("create surface");
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .expect("no suitable GPU adapter");
        let info = adapter.get_info();
        log::info!("GPU: {} ({:?})", info.name, info.backend);
        let gpu_name = format!("{} ({:?})", info.name, info.backend);

        let paged_blocks = tex::page_layers(adapter.limits().max_texture_array_layers);
        let page_layers = paged_blocks.unwrap_or(tex::COUNT);
        let limits = wgpu::Limits {
            max_texture_array_layers: page_layers.max(textures::item_layers()).max(256),
            ..wgpu::Limits::default()
        };
        let timestamps = options.gpu_timestamps && adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("device"),
                required_features: if timestamps { wgpu::Features::TIMESTAMP_QUERY } else { wgpu::Features::empty() },
                required_limits: limits,
                ..Default::default()
            })
            .await
            .expect("request device");
        // Chunk quads are read from storage buffers in the vertex shader.
        if !adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::VERTEX_STORAGE) {
            panic!("GPU/backend doesn't support storage buffers in vertex shaders (required for chunk rendering)");
        }
        let arena = arena::QuadArena::new(&device, &device.limits());

        let size = window.inner_size();
        let caps = surface.get_capabilities(&adapter);
        let format = caps.formats.iter().copied().find(|f| f.has_srgb_suffix()).unwrap_or(caps.formats[0]);
        let ui_format = srgb_ui_format(format, adapter.get_downlevel_capabilities().flags);
        match ui_format {
            Some(ui) => log::info!("UI blends sRGB values ({format:?} frame, {ui:?} UI view)"),
            None => log::info!("UI blends in linear light: no non-sRGB view of the {format:?} frame"),
        }
        // COPY_SRC lets `--screenshot` read the frame back.
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | (caps.usages & wgpu::TextureUsages::COPY_SRC);
        let config = wgpu::SurfaceConfiguration {
            usage,
            format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: Self::present_mode(vsync),
            // On Metal this sets the layer's drawable count; see
            // `voxelcraft::performance::metal_drawable_count`.
            desired_maximum_frame_latency: options.frame_latency,
            alpha_mode: caps.alpha_modes[0],
            view_formats: ui_format.into_iter().collect(),
            color_space: Default::default(),
        };
        surface.configure(&device, &config);
        let depth = Self::create_depth(&device, &config);

        // --- Bind groups -------------------------------------------------
        let globals_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("globals"),
            size: std::mem::size_of::<Globals>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                // v1.0 second gap round R6: the baked Java model faces the
                // terrain's plane-code-30 quads name (`chunk.wgsl`).
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let java_faces = {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("java model faces"),
                contents: bytemuck::cast_slice(&crate::mesh::java_face_words()),
                usage: wgpu::BufferUsages::STORAGE,
            })
        };
        let globals_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: globals_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: java_faces.as_entire_binding() },
            ],
        });

        let (block_views, page_textures, items_view, item_texture) =
            BlockTextures::arrays(&device, &queue, page_layers, textures::SIZE);
        // v1.1 Track 7: the 32 × 32 page (sign art).
        let big_view = Self::create_sized_texture_array(
            &device,
            &queue,
            "32 x 32 textures",
            voxelcraft::content::big_art::SIZE as u32,
            voxelcraft::content::big_art::LAYERS,
            textures::generate_big_mips(),
        );
        let layout_entries = blocks_layout_entries();
        let blocks_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("blocks layout"),
            entries: &layout_entries,
        });
        let block_textures = BlockTextures {
            layout: blocks_layout.clone(),
            pages: block_views,
            page_textures,
            page_layers,
            items: items_view,
            item_texture,
            big: big_view,
            size: textures::SIZE,
        };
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
        let font_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("font layout"),
            entries: &[plain_texture(0), plain_texture(1)],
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
            bind_group_layouts: &[Some(&globals_layout), Some(&blocks_layout), Some(&font_layout)],
            immediate_size: 0,
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("pipeline layout"),
            bind_group_layouts: &[Some(&globals_layout), Some(&blocks_layout)],
            immediate_size: 0,
        });
        let chunk_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("chunk pipeline layout"),
            bind_group_layouts: &[Some(&globals_layout), Some(&blocks_layout), Some(arena.layout())],
            immediate_size: 0,
        });

        // --- Pipelines ---------------------------------------------------
        let chunk_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("chunk shader"),
            source: block_shader(CHUNK_WGSL, paged_blocks),
        });
        let overlay_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("overlay shader"),
            source: block_shader(include_str!("shaders/overlay.wgsl"), paged_blocks),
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
        let make_chunk_pipeline = |label: &str,
                                   fs: &str,
                                   blend: Option<wgpu::BlendState>,
                                   depth_write: bool,
                                   cull_mode: Option<wgpu::Face>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&chunk_layout),
                vertex: wgpu::VertexState {
                    module: &chunk_shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &chunk_buffers,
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
        let opaque_pipeline = make_chunk_pipeline("opaque", "fs_opaque", None, true, back);
        let cutout_pipeline = make_chunk_pipeline("cutout", "fs_cutout", None, true, back);
        // Cross planes are seen from both sides.
        let cross_pipeline = make_chunk_pipeline("cross", "fs_cutout", None, true, None);
        let translucent_pipeline =
            make_chunk_pipeline("translucent", "fs_translucent", Some(wgpu::BlendState::ALPHA_BLENDING), false, back);

        let line_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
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
        });

        // Crack overlay: multiplies the block's colour by 2x the crack
        // texture, so mid-grey texels leave it unchanged.
        let decal_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("crack decal"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &overlay_shader,
                entry_point: Some("vs_decal"),
                compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: 24,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x2, 2 => Uint32],
                })],
            },
            primitive: Default::default(),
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
                entry_point: Some("fs_decal"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Dst,
                            dst_factor: wgpu::BlendFactor::Src,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::Zero,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let decal_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("crack decal"),
            size: 36 * 24 * MAX_CRACKS as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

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
        // The sky only fills pixels still at the cleared far depth.
        let sky_pipeline = make_sky_pipeline("sky", "vs_sky", "fs_sky", wgpu::CompareFunction::GreaterEqual, None);

        // v1.0 R17b: the UI draws in passes of its own, without depth, on
        // the frame's UI view (`Frame::ui_view`).
        let ui_pipeline =
            create_ui_pipeline(&device, &ui_layout, paged_blocks, ui_format.is_some(), ui_format.unwrap_or(format));

        let particles =
            particles::ParticlePass::new(&device, &queue, &globals_layout, &blocks_layout, format, paged_blocks);
        let entities = entity::EntityPass::new(&device, &queue, &globals_layout, &blocks_layout, format, paged_blocks);
        let outline = outline::Outline::new(&device, format);
        let blur = blur::Blur::new(&device, format, ui_format);
        let block_models = block_model::BlockModelPass::new(&device, &layout, format, paged_blocks);
        let weather = weather::WeatherPass::new(&device, &layout, format);
        let border = border::BorderPass::new(&device, &layout, format, paged_blocks);
        let clouds = clouds::CloudPass::new(&device, &layout, format);
        let panorama = panorama::PanoramaPass::new(&device, format);

        // --- Shared buffers ----------------------------------------------
        let indices: Vec<u32> =
            (0..MAX_QUADS_PER_CHUNK as u32).flat_map(|q| [0, 1, 2, 2, 3, 0].map(|i| q * 4 + i)).collect();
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
        let gpu_timer = timestamps.then(|| gpu_timer::GpuTimer::new(&device, &queue));

        Self {
            window,
            surface,
            device,
            queue,
            config,
            depth,
            globals_buf,
            globals_bg,
            globals_layout,
            pack_faces: 0,
            blocks_bg,
            block_textures,
            hand_skin: 0,
            pack_textures: Vec::new(),
            pack_art: pack_textures::PackArt::default(),
            mipmap_levels,
            font_bg,
            ui_images,
            panorama,
            icon: None,
            opaque_pipeline,
            cutout_pipeline,
            cross_pipeline,
            translucent_pipeline,
            line_pipeline,
            decal_pipeline,
            decal_buf,
            sky_pipeline,
            ui_pipeline,
            ui_format,
            entities,
            outline,
            blur,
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
            meshes: FxHashMap::default(),
            arena,
            vsync,
            brightness: 0.5,
            stats: RenderStats::default(),
            gpu_name,
            adapter_name: info.name.clone(),
            backend: info.backend,
            visible: Vec::new(),
            instance_scratch: Vec::new(),
            capture: None,
            readback_requested: false,
            readback: None,
            icon_requested: false,
            icon_error: None,
            icon_cancels: 0,
            offscreen: None,
            offscreen_frames: [None, None],
            last_submission: None,
            force_offscreen: false,
            present_modes: caps.present_modes.clone(),
            skipped_frames: 0,
            frame_serial: 0,
            gpu_timer,
            options,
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
        let faces = words.len() / 12;
        if faces == 0 && self.pack_faces == 0 {
            return;
        }
        let mut all = crate::mesh::java_face_words();
        all.extend_from_slice(words);
        let java_faces = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("java model faces"),
            contents: bytemuck::cast_slice(&all),
            usage: wgpu::BufferUsages::STORAGE,
        });
        self.globals_bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &self.globals_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.globals_buf.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: java_faces.as_entire_binding() },
            ],
        });
        self.pack_faces = faces;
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
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        label: &str,
        vp: Viewport,
        range: std::ops::Range<u32>,
        timed: Option<(u32, u32)>,
    ) {
        if range.is_empty() {
            return;
        }
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(label),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: timed.zip(self.gpu_timer.as_ref()).map(|((start, end), timer)| {
                wgpu::RenderPassTimestampWrites {
                    query_set: &timer.queries,
                    beginning_of_pass_write_index: Some(start),
                    end_of_pass_write_index: Some(end),
                }
            }),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_viewport(vp.x as f32, vp.y as f32, vp.width as f32, vp.height as f32, 0.0, 1.0);
        pass.set_scissor_rect(vp.x, vp.y, vp.width, vp.height);
        pass.set_pipeline(&self.ui_pipeline);
        pass.set_bind_group(0, &self.globals_bg, &[]);
        pass.set_bind_group(1, &self.blocks_bg, &[]);
        pass.set_bind_group(2, &self.font_bg, &[]);
        pass.set_vertex_buffer(0, self.ui_buf.slice(..));
        pass.draw(range, 0..1);
    }

    /// v0.18 Track 7: draws a title frame, the panorama then `ui`; false if
    /// it was skipped (window hidden) or no panorama is loaded.
    pub fn render_title(&mut self, view: panorama::View, ui: &[UiVertex]) -> bool {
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
        let mut encoder = self.device.create_command_encoder(&Default::default());
        // v1.0 R17: under a screen, the panorama is drawn sharp into the
        // menu blur's scene target and blurred onto the frame by the same
        // passes as the world (Java's `Screen.extractBlurredBackground` and
        // `GameRenderer.processBlurEffect`).
        if blurred {
            let (w, h) = self.size();
            self.blur.prepare(&self.device, &self.queue, (w, h), view.blur, [0.0, 0.0, w as f32, h as f32]);
            if let Some(scene) = self.blur.scene() {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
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
                });
                self.panorama.draw_blur(&mut pass);
            }
            self.blur.finish(&mut encoder, &frame.ui_view, [0, 0, w, h]);
        }
        // The blur passes already wrote a blurred frame; otherwise the
        // panorama is drawn sharp onto the frame.
        if !blurred {
            let timed = self.gpu_timer.as_mut().and_then(|timer| timer.next_pass());
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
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
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: timed.zip(self.gpu_timer.as_ref()).map(|((start, end), timer)| {
                    wgpu::RenderPassTimestampWrites {
                        query_set: &timer.queries,
                        beginning_of_pass_write_index: Some(start),
                        end_of_pass_write_index: Some(end),
                    }
                }),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            self.panorama.draw(&mut pass);
        }
        // v1.0 R17b: the screen in a pass of its own on the UI view.
        let timed = if ui.is_empty() { None } else { self.gpu_timer.as_mut().and_then(|timer| timer.next_pass()) };
        self.ui_pass(&mut encoder, &frame.ui_view, "title ui", Viewport::full(self.size()), 0..ui.len() as u32, timed);
        self.last_submission = self.queue.submit([encoder.finish()]);
        frame.drawn = true;
        self.stats.draw_calls =
            usize::from(!blurred) + if blurred { blur::PASSES } else { 0 } + usize::from(!ui.is_empty());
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
            let mut pixels = Vec::with_capacity((icon.side * icon.side * 4) as usize);
            for y in 0..icon.side {
                let line = &mapped[(y * icon.row) as usize..(y * icon.row + icon.side * 4) as usize];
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

    pub fn capture_pending(&self) -> bool {
        self.capture.is_some() || self.readback_requested
    }

    /// v1.0 gap track 6: reads the next rendered frame back as RGBA rows
    /// for [`Renderer::take_readback`] (the item review's contact sheets).
    pub fn request_readback(&mut self) {
        self.readback_requested = true;
    }

    /// The frame [`Renderer::request_readback`] asked for: width, height and
    /// RGBA pixels, once rendered.
    pub fn take_readback(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        self.readback.take()
    }

    /// Saves the next rendered frame as a PNG.
    pub fn request_capture(&mut self, path: impl Into<std::path::PathBuf>) {
        self.capture = Some(path.into());
    }

    fn save_capture(&self, texture: &wgpu::Texture, encoder: wgpu::CommandEncoder, path: &std::path::Path) {
        let (w, h, pixels) = self.read_target(texture, encoder);
        let result = std::fs::File::create(path).map_err(|e| e.to_string()).and_then(|f| {
            let mut enc = png::Encoder::new(std::io::BufWriter::new(f), w, h);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            enc.write_header().and_then(|mut wr| wr.write_image_data(&pixels)).map_err(|e| e.to_string())
        });
        match result {
            Ok(()) => log::info!("saved screenshot {}", path.display()),
            Err(e) => log::error!("screenshot failed: {e}"),
        }
    }

    /// Copies `texture` (the frame) to the CPU, waiting for the GPU: width,
    /// height and opaque RGBA rows.
    fn read_target(&self, texture: &wgpu::Texture, encoder: wgpu::CommandEncoder) -> (u32, u32, Vec<u8>) {
        let (w, h) = (self.config.width, self.config.height);
        let row = (w * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("capture"),
            size: (row * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = encoder;
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(h) },
            },
            wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("map capture buffer"));
        self.device.poll(wgpu::PollType::wait_indefinitely()).expect("poll device");

        let bgra = matches!(self.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
        let mapped = buffer.slice(..).get_mapped_range().expect("read capture buffer");
        let mut pixels = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let line = &mapped[(y * row) as usize..(y * row + w * 4) as usize];
            for px in line.as_chunks::<4>().0 {
                pixels.extend_from_slice(&if bgra { [px[2], px[1], px[0], 255] } else { [px[0], px[1], px[2], 255] });
            }
        }
        drop(mapped);
        buffer.unmap();
        (w, h, pixels)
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
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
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
        queue: &wgpu::Queue,
        label: &str,
        layers: u32,
        mips: Vec<Vec<u8>>,
    ) -> wgpu::TextureView {
        Self::create_sized_texture_array(device, queue, label, textures::SIZE as u32, layers, mips)
    }

    /// A `size` x `size` texture array of `layers` layers with the given
    /// mip levels (v1.1 Track 7: the 32 × 32 page is the second size).
    fn create_sized_texture_array(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        size: u32,
        layers: u32,
        mips: Vec<Vec<u8>>,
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
        queue: &wgpu::Queue,
        label: &str,
        size: u32,
        layers: u32,
        mips: Vec<Vec<u8>>,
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
            let s = size >> level;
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
        if self.hand_skin == key {
            return;
        }
        self.hand_skin = key;
        let blocks = &self.block_textures;
        let mips = match skin {
            Some(skin) => textures::skin_tile_mips(skin.pixels(), blocks.size),
            None => textures::skin_tile_mips(&crate::entity::player_model::skin_pixels(), blocks.size),
        };
        let first = u32::from(crate::entity::player_model::SKIN_TILES);
        for (level, data) in mips.iter().enumerate() {
            let s = blocks.size as u32 >> level;
            let bytes = (s * s * 4) as usize;
            for tile in 0..16 {
                let layer = first + tile;
                let Some(texture) = blocks.page_textures.get((layer / blocks.page_layers) as usize) else { continue };
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture,
                        mip_level: level as u32,
                        origin: wgpu::Origin3d { x: 0, y: 0, z: layer % blocks.page_layers },
                        aspect: wgpu::TextureAspect::All,
                    },
                    &data[tile as usize * bytes..(tile as usize + 1) * bytes],
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(s * 4), rows_per_image: Some(s) },
                    wgpu::Extent3d { width: s, height: s, depth_or_array_layers: 1 },
                );
            }
        }
    }

    fn create_font_texture(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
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
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
        self.depth = Self::create_depth(&self.device, &self.config);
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
            self.blocks_bg = self.block_textures.bind_group(&self.device, levels);
        }
    }

    pub fn set_vsync(&mut self, vsync: bool) {
        self.vsync = vsync;
        self.config.present_mode = Self::present_mode(vsync);
        self.surface.configure(&self.device, &self.config);
    }

    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    pub fn upload_mesh(&mut self, pos: IVec3, mesh: MeshData) {
        self.remove_mesh(pos);
        if mesh.is_empty() {
            return;
        }
        let alloc = self.arena.alloc(&self.device, &self.queue, &mesh);
        let mut offsets = [0; PASSES * 6 + 1];
        for (i, n) in mesh.face_quads.as_flattened().iter().enumerate() {
            offsets[i + 1] = offsets[i] + n;
        }
        let tints = (alloc.offset + mesh.quads.len() as u32) * 4;
        let records = arena::QuadArena::records(&mesh);
        self.meshes.insert(pos, ChunkMesh { alloc, quads: records, tints, offsets });
    }

    /// Forgets every chunk mesh, entity and weather sheet (leaving a world).
    pub fn clear_world(&mut self) {
        let all: Vec<IVec3> = self.meshes.keys().copied().collect();
        for pos in all {
            self.remove_mesh(pos);
        }
        self.set_entities(&Default::default());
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
        if let Some(m) = self.meshes.remove(&pos) {
            self.arena.free(m.alloc, m.quads);
        }
    }

    /// Cube around a block, 6 faces x 2 triangles, as (pos, uv, layer).
    fn decal_vertices(block: IVec3, camera: DVec3, layer: u16) -> Vec<u8> {
        let e = 0.003;
        let min = (block.as_dvec3() - camera - DVec3::splat(e)).as_vec3();
        let s = 1.0 + 2.0 * e as f32;
        let mut out = Vec::with_capacity(36 * 24);
        for axis in 0..3 {
            for side in [0.0, 1.0] {
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let corner = |a: f32, b: f32| {
                    let mut p = [0.0f32; 3];
                    p[axis] = side * s;
                    p[u] = a * s;
                    p[v] = b * s;
                    (min + Vec3::from_array(p), [a, b])
                };
                for (a, b) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
                    let (p, uv) = corner(a, b);
                    out.extend_from_slice(bytemuck::cast_slice(&p.to_array()));
                    out.extend_from_slice(bytemuck::cast_slice(&uv));
                    out.extend_from_slice(&(layer as u32).to_le_bytes());
                }
            }
        }
        out
    }

    fn outline_vertices(&self, block: IVec3, lo: [f32; 3], hi: [f32; 3], camera: DVec3) -> [[f32; 3]; 24] {
        let e = 0.004;
        let origin = (block.as_dvec3() - camera).as_vec3();
        let min = origin + Vec3::from_array(lo) - Vec3::splat(e);
        let max = origin + Vec3::from_array(hi) + Vec3::splat(e);
        let c = |x: bool, y: bool, z: bool| {
            [if x { max.x } else { min.x }, if y { max.y } else { min.y }, if z { max.z } else { min.z }]
        };
        let mut out = [[0.0; 3]; 24];
        let mut i = 0;
        for a in [false, true] {
            for b in [false, true] {
                for (p, q) in
                    [(c(false, a, b), c(true, a, b)), (c(a, false, b), c(a, true, b)), (c(a, b, false), c(a, b, true))]
                {
                    out[i] = p;
                    out[i + 1] = q;
                    i += 2;
                }
            }
        }
        out
    }

    /// Draws a frame covering the whole window; returns `false` if it was
    /// skipped (window hidden).
    pub fn render(&mut self, p: &FrameParams) -> bool {
        let Some(mut frame) = self.begin_frame() else { return false };
        self.draw_view(&mut frame, p, Viewport::full(self.size()));
        self.end_frame(frame);
        true
    }

    /// Acquires the window image for a frame drawn as one or more views
    /// ([`Renderer::draw_view`], then [`Renderer::end_frame`]). `None` if the
    /// frame should be skipped (window hidden).
    pub fn begin_frame(&mut self) -> Option<Frame> {
        let acquire_start = std::time::Instant::now();
        // v1.7 Track 4: the packs' animated textures (`TextureAtlas.tick`).
        self.tick_pack_animations(acquire_start);
        let frame = if self.force_offscreen {
            None
        } else {
            match self.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(f) | wgpu::CurrentSurfaceTexture::Suboptimal(f) => Some(f),
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                    self.surface.configure(&self.device, &self.config);
                    None
                }
                _ => None, // occluded / timeout
            }
        };
        // Without a surface frame (e.g. hidden window) captures and
        // benchmarks still render offscreen; otherwise back off instead of
        // spinning.
        if frame.is_none() {
            if !self.force_offscreen && !self.capture_pending() {
                self.skipped_frames += 1;
                // Chunk meshes keep uploading while the window is hidden;
                // their staged copies are freed only after a submit, so
                // without one a minimised game grew by gigabytes.
                self.queue.submit([]);
                let _ = self.device.poll(wgpu::PollType::Poll);
                std::thread::sleep(std::time::Duration::from_millis(8));
                return None;
            }
            let size = (self.config.width, self.config.height);
            if self.offscreen.as_ref().is_none_or(|t| (t.width(), t.height()) != size) {
                self.offscreen = Some(self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("offscreen"),
                    size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: self.config.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                    view_formats: self.config.view_formats.as_slice(),
                    texture_binding_view_dimension: None,
                }));
            }
        }
        let acquire_ms = acquire_start.elapsed().as_secs_f64() * 1000.0;
        let target = match &frame {
            Some(f) => &f.texture,
            None => self.offscreen.as_ref().unwrap(),
        };
        let view = target.create_view(&Default::default());
        let ui_view = target.create_view(&wgpu::TextureViewDescriptor { format: self.ui_format, ..Default::default() });
        self.stats = RenderStats { meshes: self.meshes.len(), acquire_ms, ..Default::default() };
        self.frame_serial += 1;
        if let Some(timer) = &mut self.gpu_timer {
            timer.begin(self.frame_serial);
        }
        Some(Frame { surface: frame, view, ui_view, drawn: false })
    }

    /// Draws one camera's view into `vp` (physical pixels). Each view is
    /// submitted on its own, so per-view buffers can be refilled between
    /// calls ([`Renderer::set_entities`], [`Renderer::set_weather`]). The
    /// first view of a frame clears the whole image.
    pub fn draw_view(&mut self, frame: &mut Frame, p: &FrameParams, vp: Viewport) {
        let view = &frame.view;
        // Camera-relative view-projection.
        // wgpu NDC is DirectX-style: Z in [0, 1], Y up.
        let proj = glam::camera::rh::proj::directx::perspective_infinite_reverse(p.fov_y, vp.aspect(), 0.05);
        let view_mat = glam::camera::rh::view::look_to_mat4(Vec3::ZERO, p.forward, Vec3::Y);
        let view_proj = proj * p.view_effect * view_mat;
        let frustum = Frustum::new(view_proj);

        // Cull and sort (front to back for early-z; translucents walk it
        // backwards).
        self.visible.clear();
        let size = CHUNK_SIZE_I as f64;
        for &pos in self.meshes.keys() {
            let origin = (pos.as_dvec3() * size - p.camera).as_vec3();
            if frustum.intersects(origin, origin + Vec3::splat(size as f32)) {
                let center = origin + Vec3::splat(size as f32 / 2.0);
                self.visible.push((center.length_squared(), pos, origin.to_array(), facing_faces(origin)));
            }
        }
        self.visible.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));

        if self.visible.len() > self.instance_capacity {
            self.instance_capacity = self.visible.len().next_power_of_two();
            self.instances = Self::create_instance_buffer(&self.device, self.instance_capacity);
        }
        self.instance_scratch.clear();
        let meshes = &self.meshes;
        self.instance_scratch.extend(self.visible.iter().map(|v| ChunkInstance {
            offset: v.2,
            origin: (v.1 * crate::world::chunk::CHUNK_SIZE_I).to_array(),
            tints: meshes.get(&v.1).map_or(0, |m| m.tints),
        }));
        if !self.instance_scratch.is_empty() {
            self.queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&self.instance_scratch));
        }

        let cloud_offset = self.clouds.prepare(&self.device, &self.queue, p.camera, p.clouds);
        let globals = Globals {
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
            effects: [p.night_vision, (self.brightness - p.darkness.blend).max(0.0), p.darkness.scale, 0.0],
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
            sky_light: [p.sky_light_color[0], p.sky_light_color[1], p.sky_light_color[2], 0.0],
            sunrise: p.sunrise,
            cloud_color: p.cloud_color,
            fog_srgb: {
                let [r, g, b] = voxelcraft::atmosphere::encode(p.fog_color);
                [r, g, b, f32::from(p.improved_fog)]
            },
            lightmap: [p.lightmap.block_factor, p.lightmap.boss_darkening, 0.0, 0.0],
            block_tint: [BLOCK_LIGHT_TINT[0], BLOCK_LIGHT_TINT[1], BLOCK_LIGHT_TINT[2], 0.0],
            end_flash: p.lightmap.end_flash.unwrap_or([0.0, 1.0, 0.0, 0.0]),
        };
        self.queue.write_buffer(&self.globals_buf, 0, bytemuck::bytes_of(&globals));

        let cracks = p.cracks.len().min(MAX_CRACKS);
        if cracks > 0 {
            let verts: Vec<u8> =
                p.cracks[..cracks].iter().flat_map(|&(b, layer)| Self::decal_vertices(b, p.camera, layer)).collect();
            self.queue.write_buffer(&self.decal_buf, 0, &verts);
        }
        if let Some((b, lo, hi)) = p.highlight {
            let verts = self.outline_vertices(b, lo, hi, p.camera);
            self.queue.write_buffer(&self.line_buf, 0, bytemuck::cast_slice(&verts));
        }
        // v1.5 Track 6 (DEF-04): this view's player's skin on the arms.
        if let Some(hand) = &p.hand {
            self.set_hand_skin(hand.skin.as_ref());
        }
        let hand = p.hand.as_ref().map(|h| (h, p.forward, p.fov_y, vp.aspect(), p.view_effect));
        self.block_models.set(
            &self.device,
            &self.queue,
            &p.block_models,
            &self.held_models,
            &p.signs,
            hand,
            p.camera,
            p.time as f64 * 20.0,
        );
        let hud = &p.ui;
        if hud.len() > self.ui_capacity {
            self.ui_capacity = hud.len().next_power_of_two();
            self.ui_buf = Self::create_ui_buffer(&self.device, self.ui_capacity);
        }
        if !hud.is_empty() {
            self.queue.write_buffer(&self.ui_buf, 0, bytemuck::cast_slice(hud));
        }

        let mut stats = std::mem::take(&mut self.stats);
        stats.visible += self.visible.len();
        let mut encoder = self.device.create_command_encoder(&Default::default());
        // v0.15 Track D: glowing entities into the outline mask, only on
        // frames that have one.
        let glowing = self.entities.glowing();
        if glowing {
            let (mask, _) = self.outline.mask(&self.device, (self.config.width, self.config.height));
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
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
            });
            pass.set_viewport(vp.x as f32, vp.y as f32, vp.width as f32, vp.height as f32, 0.0, 1.0);
            pass.set_scissor_rect(vp.x, vp.y, vp.width, vp.height);
            pass.set_bind_group(0, &self.globals_bg, &[]);
            pass.set_bind_group(1, &self.blocks_bg, &[]);
            self.entities.draw_mask(&mut pass);
        }
        let timed = self.gpu_timer.as_mut().and_then(|timer| timer.next_pass());
        // v0.18 Track 2: with a blurring menu open, the world and HUD go to
        // the blur's scene target, and the menu is drawn after the blur.
        let blurring = p.blur > 0;
        let under = if blurring { p.ui_under_blur.min(hud.len()) } else { hud.len() };
        // v0.18 Track 7: a world icon is taken from the first view, before its
        // HUD; a frame blurred by a menu waits for one that isn't.
        let icon_now = self.icon_requested && !frame.drawn && !blurring;
        if icon_now {
            self.icon_requested = false;
        }
        if blurring {
            let size = (self.config.width, self.config.height);
            let rect = [vp.x as f32, vp.y as f32, (vp.x + vp.width) as f32, (vp.y + vp.height) as f32];
            self.blur.prepare(&self.device, &self.queue, size, p.blur, rect);
        }
        let scene = if blurring { self.blur.scene() } else { None };
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("main"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: scene.unwrap_or(view),
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        // Later views keep what earlier ones drew; the sky
                        // fills their own background.
                        load: if frame.drawn {
                            wgpu::LoadOp::Load
                        } else {
                            wgpu::LoadOp::Clear(wgpu::Color {
                                r: p.sky_color[0],
                                g: p.sky_color[1],
                                b: p.sky_color[2],
                                a: 1.0,
                            })
                        },
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(0.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                timestamp_writes: timed.zip(self.gpu_timer.as_ref()).map(|((start, end), timer)| {
                    wgpu::RenderPassTimestampWrites {
                        query_set: &timer.queries,
                        beginning_of_pass_write_index: Some(start),
                        end_of_pass_write_index: Some(end),
                    }
                }),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_viewport(vp.x as f32, vp.y as f32, vp.width as f32, vp.height as f32, 0.0, 1.0);
            pass.set_scissor_rect(vp.x, vp.y, vp.width, vp.height);
            pass.set_bind_group(0, &self.globals_bg, &[]);
            pass.set_bind_group(1, &self.blocks_bg, &[]);
            pass.set_index_buffer(self.quad_indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.set_vertex_buffer(0, self.instances.slice(..));

            // Each pass draws the face groups of every chunk that can face
            // the camera, merging adjacent groups into one draw.
            let mut draw_range =
                |pass: &mut wgpu::RenderPass<'_>, pipeline: &wgpu::RenderPipeline, kind: usize, back_to_front: bool| {
                    pass.set_pipeline(pipeline);
                    // Only rebind when a chunk lives in a different arena page.
                    let mut page = None;
                    let mut draw = |i: usize| {
                        let (_, pos, _, faces) = self.visible[i];
                        let mesh = &self.meshes[&pos];
                        // Cross quads face every way; they all sit in group 0.
                        let mask = if kind == CROSS { 1 } else { group_mask(faces, kind) };
                        face_runs(&mesh.offsets[kind * 6..kind * 6 + 7], mask, |first_quad, quads| {
                            if page != Some(mesh.alloc.page) {
                                pass.set_bind_group(2, self.arena.bind_group(mesh.alloc.page), &[]);
                                page = Some(mesh.alloc.page);
                            }
                            // vertex_index = base_vertex + index selects the quad record.
                            let base = (mesh.alloc.offset + first_quad) * 4;
                            pass.draw_indexed(0..quads * 6, base as i32, i as u32..i as u32 + 1);
                            stats.draw_calls += 1;
                            stats.quads += quads as u64;
                        });
                    };
                    if back_to_front {
                        (0..self.visible.len()).rev().for_each(&mut draw);
                    } else {
                        (0..self.visible.len()).for_each(&mut draw);
                    }
                };
            draw_range(&mut pass, &self.opaque_pipeline, OPAQUE, false);
            draw_range(&mut pass, &self.cutout_pipeline, CUTOUT, false);
            draw_range(&mut pass, &self.cross_pipeline, CROSS, false);
            self.entities.draw(&mut pass);
            self.block_models.draw(&mut pass);
            let particle_draws = self.particles.draw(&mut pass);

            // Sky after terrain so early-z skips covered pixels.
            pass.set_pipeline(&self.sky_pipeline);
            pass.draw(0..3, 0..1);
            self.clouds.draw(&mut pass);

            if cracks > 0 {
                pass.set_pipeline(&self.decal_pipeline);
                pass.set_vertex_buffer(0, self.decal_buf.slice(..));
                pass.draw(0..36 * cracks as u32, 0..1);
            }
            if p.highlight.is_some() {
                pass.set_pipeline(&self.line_pipeline);
                pass.set_vertex_buffer(0, self.line_buf.slice(..));
                pass.draw(0..24, 0..1);
            }

            pass.set_vertex_buffer(0, self.instances.slice(..));
            draw_range(&mut pass, &self.translucent_pipeline, TRANSLUCENT, true);
            stats.draw_calls += particle_draws;
            self.weather.draw(&mut pass);
            self.border.draw(&mut pass);

            if glowing && let Some(mask) = self.outline.bind_group() {
                pass.set_pipeline(&self.outline.pipeline);
                pass.set_bind_group(0, mask, &[]);
                pass.draw(0..3, 0..1);
                pass.set_bind_group(0, &self.globals_bg, &[]);
            }
        }
        // v1.0 R17b: the UI draws in passes of its own on a UI view
        // (`Frame::ui_view`, or the blur's), so it blends sRGB values.
        if !icon_now && under > 0 {
            // The HUD under a blurring menu goes into the blur's scene.
            let timed = self.gpu_timer.as_mut().and_then(|timer| timer.next_pass());
            let target = if blurring { self.blur.scene_ui() } else { None }.unwrap_or(&frame.ui_view);
            self.ui_pass(&mut encoder, target, "hud", vp, 0..under as u32, timed);
        }
        if blurring {
            self.blur.finish(&mut encoder, &frame.ui_view, [vp.x, vp.y, vp.width, vp.height]);
            stats.draw_calls += blur::PASSES;
            self.ui_pass(&mut encoder, &frame.ui_view, "menu", vp, under as u32..hud.len() as u32, None);
        }
        if icon_now {
            self.copy_icon(&mut encoder, &*frame, vp);
            self.ui_pass(&mut encoder, &frame.ui_view, "hud after icon", vp, 0..hud.len() as u32, None);
        }
        self.last_submission = self.queue.submit([encoder.finish()]);
        if let Some(icon) = &self.icon
            && icon.state.load(std::sync::atomic::Ordering::Acquire) == 0
            && icon_now
        {
            let state = icon.state.clone();
            icon.buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
                state.store(if r.is_ok() { 1 } else { 2 }, std::sync::atomic::Ordering::Release);
            });
        }
        frame.drawn = true;
        stats.gpu_bytes = self.arena.capacity_bytes();
        stats.gpu_used_bytes = self.arena.used_bytes();
        self.stats = stats;
    }

    /// v0.18 Track 7: copies the centred square of `vp` into a buffer for
    /// [`Renderer::poll_icon`] (Java's `GameRenderer.takeAutoScreenshot`).
    fn copy_icon(&mut self, encoder: &mut wgpu::CommandEncoder, frame: &Frame, vp: Viewport) {
        let target = match &frame.surface {
            Some(f) => &f.texture,
            None => self.offscreen.as_ref().unwrap(),
        };
        if !target.usage().contains(wgpu::TextureUsages::COPY_SRC) {
            // A result all the same, so the capture isn't left waiting.
            self.icon_error = Some("the window's surface can't be copied (no COPY_SRC)".into());
            return;
        }
        let (dx, dy, side) = voxelcraft::title::icon::square_crop(vp.width, vp.height);
        let row = (side * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("world icon"),
            size: (row * side) as u64,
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
        let bgra = matches!(self.config.format, wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb);
        self.icon = Some(IconReadback { buffer, side, row, bgra, state: Arc::default() });
    }

    /// Saves a requested screenshot and presents the frame.
    pub fn end_frame(&mut self, frame: Frame) {
        let target = match &frame.surface {
            Some(f) => &f.texture,
            None => self.offscreen.as_ref().unwrap(),
        };
        match self.capture.take() {
            Some(path) if target.usage().contains(wgpu::TextureUsages::COPY_SRC) => {
                let encoder = self.device.create_command_encoder(&Default::default());
                self.save_capture(target, encoder, &path)
            }
            Some(_) => log::error!("surface doesn't support COPY_SRC; can't take screenshots"),
            None => {}
        }
        if std::mem::take(&mut self.readback_requested) {
            if target.usage().contains(wgpu::TextureUsages::COPY_SRC) {
                let encoder = self.device.create_command_encoder(&Default::default());
                self.readback = Some(self.read_target(target, encoder));
            } else {
                log::error!("surface doesn't support COPY_SRC; can't read frames back");
            }
        }
        if let Some(timer) = &mut self.gpu_timer
            && let Some(commands) = timer.resolve(&self.device)
        {
            self.queue.submit([commands]);
            timer.submitted(self.frame_serial);
        }
        if let Some(surface) = frame.surface {
            self.window.pre_present_notify();
            self.queue.present(surface);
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
    fn shaders_parse_and_validate() {
        let shaders = [
            ("chunk", CHUNK_WGSL),
            ("block_model", include_str!("shaders/block_model.wgsl")),
            ("entity", include_str!("shaders/entity.wgsl")),
            ("particles", include_str!("shaders/particles.wgsl")),
            ("overlay", include_str!("shaders/overlay.wgsl")),
            ("blur", include_str!("shaders/blur.wgsl")),
            ("sky", SKY_WGSL),
            ("weather", include_str!("shaders/weather.wgsl")),
            ("outline", include_str!("shaders/outline.wgsl")),
            ("clouds", include_str!("shaders/clouds.wgsl")),
            ("panorama", include_str!("shaders/panorama.wgsl")),
        ];
        for (name, source) in shaders {
            for paged in [None, Some(256), Some(2048)] {
                let wgpu::ShaderSource::Wgsl(source) = block_shader(source, paged) else { unreachable!() };
                if let Some(layers) = paged.filter(|_| source.contains("BLOCK_PAGING")) {
                    let shift = format!("const PAGE_SHIFT: u32 = {}u;", layers.ilog2());
                    assert!(source.contains(&shift) && source.contains("BLOCK_PAGING: bool = true"), "{name}");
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
        for (name, source) in [
            ("block_model", include_str!("shaders/block_model.wgsl")),
            ("overlay", include_str!("shaders/overlay.wgsl")),
        ] {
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
        assert_eq!(entries.len(), tex::PAGES + 3);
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
        for paged in [None, Some(256), Some(2048)] {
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
