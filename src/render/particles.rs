//! Hard billboards write depth. Soft smoke, fading particles and tinted
//! fragments use the shared transparent order and one bounded instance
//! buffer. Camera axes are taken from the final view for every eye.

use bytemuck::{Pod, Zeroable};
use glam::{DVec3, Vec3};

use super::{DEPTH_FORMAT, Renderer};
use crate::particles::{CAPACITY, Kind, Pool, Texture};
use crate::world::{World, biome_tint, block::Block};

/// R16b: 28 with the falling leaves' (`particles::ambient::LEAF_SPRITES`);
/// v1.1 Track 4: 29 with the egg crack's glint after them; v1.2 Track 7:
/// 30 with the gust's; v1.9 Track 3: 31 with the freezing particle's six
/// (frames 0 to 5 of sprite 30). v1.14 Track 8: the newer particles' sheet
/// (`particles::sheet`) has the eight layers after them and some of those
/// the leaves leave free, which fills the 256 a texture array may have.
const SPRITES: usize = 31;
const FRAMES: usize = 8;
const LAYERS: usize = SPRITES * FRAMES + 8;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    center: [f32; 3],
    size: f32,
    uv: [f32; 4],
    color: [f32; 4],
    /// sky, block, texture array layer, block/sprite flag
    light: [f32; 4],
    /// R16b: the quad's roll in radians (falling leaves spin), 1 for a
    /// raindrop's splash, Particle Detail's glow ([`glow`]), then how it
    /// faces (v1.14 Track 8, [`turn`]).
    roll: [f32; 4],
}

pub(super) struct ParticlePass {
    /// R16b: the average colour of a leaves texture layer, for the falling
    /// leaves' tint.
    leaf_tints: std::collections::HashMap<u16, [f32; 3]>,
    /// v1.2 Track 9: block layers' average sRGB colour, for tinted block
    /// particles.
    layer_averages: std::collections::HashMap<u16, [f32; 3]>,
    /// Solid sprites, then the soft ones.
    pipelines: [wgpu::RenderPipeline; 2],
    make: super::pipelines::Make<[wgpu::RenderPipeline; 2]>,
    buffer: wgpu::Buffer,
    camera: wgpu::Buffer,
    sprites: wgpu::BindGroup,
    staging: Vec<Instance>,
    soft: Vec<Instance>,
    pub(super) revision: u64,
    count: u32,
}

impl super::pipelines::Retarget for ParticlePass {
    fn retarget(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        self.pipelines = (self.make)(device, format);
    }
}

impl ParticlePass {
    pub(super) fn new(
        device: &wgpu::Device,
        queue: &super::submission::Uploads,
        globals: &wgpu::BindGroupLayout,
        blocks: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        paged_blocks: Option<u32>,
        inputs: super::Inputs,
    ) -> Self {
        let sprite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("particle sprites layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let view = Renderer::create_sized_texture_array(
            device,
            queue,
            "particle sprites",
            crate::particles::sheet::LAYER_SIZE as u32,
            LAYERS as u32,
            &[super::particle_sheet::array(&sprites(), LAYERS)],
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("particle sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });
        let camera = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle camera axes"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sprites = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particle sprites"),
            layout: &sprite_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: camera.as_entire_binding() },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("particle pipeline layout"),
            bind_group_layouts: &[Some(globals), Some(blocks), Some(&sprite_layout)],
            immediate_size: 0,
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("particle shader"),
            source: super::lit_shader(super::PARTICLES_WGSL, paged_blocks, inputs),
        });
        let pipeline = move |device: &wgpu::Device, format, soft: bool| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(if soft { "soft particles" } else { "particles" }), layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader, entry_point: Some("vs_main"), compilation_options: Default::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Instance>() as u64, step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4],
                })],
            },
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT, depth_write_enabled: Some(!soft), depth_compare: Some(wgpu::CompareFunction::Greater),
                stencil: Default::default(), bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader, entry_point: Some(if soft { "fs_soft" } else { "fs_main" }), compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend: soft.then_some(wgpu::BlendState::ALPHA_BLENDING), write_mask: wgpu::ColorWrites::ALL })],
            }), multiview_mask: None, cache: None,
        })
        };
        let make =
            move |device: &wgpu::Device, format| [pipeline(device, format, false), pipeline(device, format, true)];
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("particle instances"),
            size: (CAPACITY * std::mem::size_of::<Instance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            leaf_tints: Default::default(),
            layer_averages: Default::default(),
            pipelines: make(device, format),
            make: Box::new(make),
            buffer,
            camera,
            sprites,
            staging: Vec::with_capacity(CAPACITY),
            count: 0,
            soft: Vec::new(),
            revision: 0,
        }
    }

    pub(super) fn centres(&self) -> impl ExactSizeIterator<Item = Vec3> + '_ {
        self.soft.iter().map(|p| Vec3::from_array(p.center))
    }

    pub(super) fn upload(&mut self, queue: &super::submission::Uploads, camera: &super::view::Camera, order: &[u32]) {
        self.staging.truncate(self.count as usize);
        if order.is_empty() {
            self.staging.extend_from_slice(&self.soft);
        } else {
            debug_assert_eq!(order.len(), self.soft.len());
            self.staging.extend(order.iter().map(|&i| self.soft[i as usize]));
        }
        if !self.staging.is_empty() {
            queue.write_buffer(&self.camera, 0, bytemuck::cast_slice(&camera.billboard_axes()));
            queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&self.staging));
        }
    }

    pub(super) fn draw_soft(&self, pass: &mut super::submission::Pass<'_>, range: std::ops::Range<u32>) {
        pass.set_pipeline(&self.pipelines[1]);
        pass.set_bind_group(2, &self.sprites, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..6, self.count + range.start..self.count + range.end);
    }

    pub(super) fn draw(&self, pass: &mut super::submission::Pass<'_>) {
        if self.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipelines[0]);
        pass.set_bind_group(2, &self.sprites, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..6, 0..self.count);
    }
}

impl Renderer {
    pub fn set_particles(
        &mut self,
        pool: &Pool,
        world: &World,
        camera: DVec3,
        alpha: f64,
        player: crate::entity::PlayerId,
    ) {
        let pass = &mut self.particles;
        // v1.8 Track 4: a resource pack's art on a layer, as it shows now.
        let packs = &self.pack_art;
        pass.staging.clear();
        let had_soft = !pass.soft.is_empty();
        pass.soft.clear();
        for p in pool.iter() {
            if p.hidden() || matches!(p.texture, Texture::Marker { viewer, .. } if viewer != player) {
                continue;
            }
            let pos = p.previous.lerp(p.pos, alpha);
            if pos.distance_squared(camera) > 128.0 * 128.0 {
                continue;
            }
            let t = ((p.age as f32 + alpha as f32) / p.lifetime.max(1) as f32).clamp(0.0, 1.0);
            let mut color = p.color;
            // v1.14 Track 8: `DustColorTransitionParticle.lerpColors`, and
            // the types that fade in or out.
            if let Some(to) = p.fade_to {
                let done = (f32::from(p.age) + alpha as f32) / (f32::from(p.lifetime) + 1.0);
                for (c, to) in color.iter_mut().zip(to) {
                    *c += (to - *c) * done.clamp(0.0, 1.0);
                }
            }
            color[3] *= p.style.opacity(t);
            if color[3] <= 0.0 {
                continue;
            }
            let mut uv = p.uv;
            let mut cell = |set: crate::particles::sheet::Set, n: usize| {
                let (layer, rect) = set.uv(n);
                uv = rect;
                (f32::from(layer), 0.0)
            };
            let (layer, terrain) = match p.texture {
                Texture::Sheet(set) => cell(set, set.at(t)),
                Texture::Cell(set, n) => cell(set, usize::from(n)),
                // R16b: a falling leaf's sprite in its leaves' colour.
                // v1.2 Track 9: Java's grey sprite times the leaves' blended
                // biome colour, or the leaves' own colour (spruce, birch).
                Texture::Leaf { tint, layer } => {
                    if let Some(b) = tint {
                        let tex = b.base().info().tex[0];
                        let c = match biome_colour(world, b.base(), p.origin) {
                            Some((_, c)) => biome_tint::rgb(c),
                            None => match packs.average(tex) {
                                Some(avg) => leaf_tint_of(avg),
                                None => *pass.leaf_tints.entry(tex).or_insert_with(|| leaf_tint(tex)),
                            },
                        };
                        for (k, v) in c.iter().enumerate() {
                            color[k] *= v;
                        }
                    }
                    (f32::from(layer), 0.0)
                }
                Texture::Block(b) | Texture::Marker { block: b, .. } => {
                    // Java's `colorAsTerrainParticle`: a grass block's
                    // particles are its dirt, untinted; other tinted blocks
                    // take their biome colour. The texture's average colour
                    // goes to its tinted colour (`biome_tint::tinted`), as
                    // a factor on the sampled (linear) texels.
                    let b = if b == Block::GRASS {
                        Block::DIRT
                    } else if b.is_light() {
                        b
                    } else {
                        b.base()
                    };
                    let layer = b.info().tex[0];
                    if let Some((kind, c)) = biome_colour(world, b, p.origin) {
                        let avg = match packs.average(layer) {
                            Some(avg) => avg,
                            None => *pass.layer_averages.entry(layer).or_insert_with(|| layer_average(layer)),
                        };
                        let to = biome_tint::tinted(kind, c, avg);
                        for k in 0..3 {
                            color[k] *= linear(to[k]) / linear(avg[k]).max(1e-4);
                        }
                    }
                    (f32::from(layer), 1.0)
                }
                Texture::Sprite(s) => ((s as usize * FRAMES + (t * (FRAMES - 1) as f32) as usize) as f32, 0.0),
                // v1.9 Track 3: a sprite kept for life (the freezing particle's).
                Texture::Frame(layer) => (f32::from(layer), 0.0),
                // v1.0 gap Track 2g: the item icon array, or the block
                // layer the item is drawn from.
                Texture::Item(layer) => match super::tex::item_index(layer) {
                    Some(i) => (f32::from(i), 4.0),
                    None => (f32::from(layer), 1.0),
                },
            };
            let scale = if matches!(
                p.texture,
                Texture::Block(_)
                    | Texture::Marker { .. }
                    | Texture::Item(_)
                    | Texture::Leaf { .. }
                    | Texture::Frame(_)
            ) {
                1.0
            } else {
                p.style.life_scale(t)
            };
            // `FireflyParticle.getLightCoords` leaves the sky's out.
            let sky = if p.style == Kind::Firefly { 0.0 } else { crate::entity::sky_light(world, pos).min(1.0) };
            let soft = match p.texture {
                Texture::Block(b) | Texture::Marker { block: b, .. } => {
                    use crate::mesh::material::Coverage;
                    self.block_models.blends(layer as u16, Coverage::block(b) == Coverage::Blend)
                }
                Texture::Item(i) => self.block_models.blends(i, false),
                _ => matches!(
                    p.style,
                    Kind::Smoke
                        | Kind::LargeSmoke
                        | Kind::DragonBreath
                        | Kind::Poof
                        | Kind::SquidInk
                        | Kind::GlowSquidInk
                        | Kind::FireworkFlash
                        | Kind::NoxiousGas
                ),
            };
            let out = if soft || color[3] < 1.0 { &mut pass.soft } else { &mut pass.staging };
            out.push(Instance {
                center: (pos - camera).as_vec3().to_array(),
                size: p.size * scale,
                uv,
                color,
                light: [
                    if p.emissive { 1.0 } else { sky },
                    if p.emissive {
                        1.0
                    } else {
                        (world.block_light(pos.floor().as_ivec3()) as f32 / 15.0 + p.block_light(t)).min(1.0)
                    },
                    layer,
                    terrain + if p.emissive { 2.0 } else { 0.0 },
                ],
                roll: turn(p, alpha as f32),
            });
        }
        pass.count = pass.staging.len() as u32;
        pass.revision += u64::from(had_soft || !pass.soft.is_empty());
        debug_assert!(pass.staging.len() + pass.soft.len() <= CAPACITY);
    }
}

/// v1.14 Track 8: an instance's `roll`: a quad at the camera is rolled by
/// its first number, with the raindrop's flag in the second; an upright one
/// is marked 1 in the last; a fixed one has its yaw, its sway and 2 plus
/// its pitch as a share of a turn.
fn turn(p: &crate::particles::Particle, partial: f32) -> [f32; 4] {
    use crate::particles::Facing;
    let roll = p.roll_o + (p.roll - p.roll_o) * partial;
    match p.facing(partial) {
        Facing::Camera => [roll, f32::from(p.style == Kind::Rain), glow(p), 0.0],
        Facing::Upright => [roll, 0.0, glow(p), 1.0],
        Facing::Fixed { yaw, pitch, sway } => {
            [yaw, sway, glow(p), 2.0 + (pitch / std::f32::consts::TAU).rem_euclid(1.0).min(0.999)]
        }
    }
}

/// Particle Detail (round 2, T6): how far past display white a glowing
/// particle is drawn, as a share of its light, so Bloom catches flames,
/// sparks and the like. The shader uses it only with the setting on, in
/// sixteenths up to 4.
fn glow(p: &crate::particles::Particle) -> f32 {
    if !matches!(p.texture, Texture::Sprite(_) | Texture::Frame(_) | Texture::Sheet(_) | Texture::Cell(..)) {
        return 0.0;
    }
    match p.style {
        Kind::Lava | Kind::FireworkSpark => 1.5,
        // v1.14 Track 8: and the newer types that carry their own light.
        Kind::Firefly => 1.2,
        Kind::Flame
        | Kind::SoulFlame
        | Kind::SmallFlame
        | Kind::CopperFlame
        | Kind::TrialDetection
        | Kind::OminousDetection => 1.0,
        Kind::EndRod | Kind::ElectricSpark | Kind::Totem => 0.9,
        Kind::Soul | Kind::SculkSoul | Kind::FireworkFlash => 0.75,
        Kind::Portal
        | Kind::ReversePortal
        | Kind::Glyph
        | Kind::Nautilus
        | Kind::GlowSquidInk
        | Kind::Glow
        | Kind::Vibration
        | Kind::VaultConnection
        | Kind::OminousSpawning => 0.6,
        Kind::DragonBreath
        | Kind::SculkCharge
        | Kind::SculkChargePop
        | Kind::ObsidianTear
        | Kind::FallingTear
        | Kind::LandingTear => 0.5,
        Kind::Scrape | Kind::WaxOn | Kind::WaxOff | Kind::Shriek => 0.4,
        _ if p.emissive => 0.5,
        _ => 0.0,
    }
}

/// v1.2 Track 9: the kind and blended biome colour of a tinted block `b`
/// at `origin`, once its column's biomes are known.
fn biome_colour(world: &World, b: Block, origin: glam::DVec3) -> Option<(biome_tint::TintKind, u32)> {
    let biome_tint::BlockTint::Kind(kind) = biome_tint::block_tint(b) else { return None };
    world.biome_tint(origin.x.floor() as i32, origin.z.floor() as i32, kind).map(|c| (kind, c))
}

/// The sRGB transfer's decode.
fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// v1.2 Track 9: a block layer's average sRGB colour over its opaque texels.
fn layer_average(layer: u16) -> [f32; 3] {
    let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
    for y in 0..16 {
        for x in 0..16 {
            let p = super::textures::texel(layer, x, y);
            if p[3] > 0 {
                for (total, c) in sum.iter_mut().zip(p) {
                    *total += f32::from(c) / 255.0;
                }
                n += 1.0;
            }
        }
    }
    sum.map(|v| v / n.max(1.0))
}

/// R16b: a leaves texture's average colour, brightened to stand for the
/// tint Java multiplies its grey leaf sprite by (its leaves' colour).
fn leaf_tint(layer: u16) -> [f32; 3] {
    let (mut sum, mut n) = ([0.0f32; 3], 0.0f32);
    for y in 0..16 {
        for x in 0..16 {
            let p = super::textures::texel(layer, x, y);
            if p[3] > 0 {
                for (total, c) in sum.iter_mut().zip(p) {
                    *total += f32::from(c) / 255.0;
                }
                n += 1.0;
            }
        }
    }
    leaf_tint_of(sum.map(|v| v / n.max(1.0)))
}

/// [`leaf_tint`] of a leaves texture whose average colour is `avg`.
fn leaf_tint_of(avg: [f32; 3]) -> [f32; 3] {
    let peak = avg.iter().fold(0.0f32, |m, v| m.max(*v)).max(1e-3);
    // Java's foliage tints peak around 0.7 (`#48B518`'s green is 0.71).
    avg.map(|v| (v / peak * 0.72).min(1.0))
}

/// R16b: an original falling-leaf sprite: shape `i` (0..12) of `kind`
/// (0 a leaf drawn in grey for its tint, 1 a cherry petal, 2 a pale oak
/// leaf, 3 a red, 4 an orange and 5 a yellow poplar leaf), or `None` off
/// the shape.
fn leaf_sprite(kind: usize, i: usize, x: usize, y: usize) -> Option<[u8; 4]> {
    let angle = i as f32 * 0.52 + if kind == 1 { 0.3 } else { 0.0 };
    let (s, c) = angle.sin_cos();
    let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
    // Into the leaf's frame: `u` along it, `v` across.
    let u = dx * c + dy * s;
    let v = -dx * s + dy * c;
    let (len, wide) = match kind {
        1 => (3.0 + (i % 3) as f32 * 0.6, 2.4 + (i % 2) as f32 * 0.5),
        3..=5 => (5.5 + (i % 2) as f32, 2.2),
        _ => (4.2 + (i % 4) as f32 * 0.5, 2.4 + (i % 3) as f32 * 0.4),
    };
    let edge = (u / len).powi(2) + (v / wide).powi(2);
    // A stem off the base, but for petals.
    let stem = kind != 1 && v.abs() < 0.6 && u < -len + 0.2 && u > -len - 1.8;
    if edge > 1.0 && !stem {
        return None;
    }
    let vein = kind != 1 && v.abs() < 0.5 && u.abs() < len - 0.5;
    let shade = 1.0 - 0.18 * ((v + wide) / (2.0 * wide)) - if vein || stem { 0.2 } else { 0.0 };
    let base: [f32; 3] = match kind {
        0 => [235.0, 235.0, 235.0],
        1 => [246.0, 178.0, 214.0],
        2 => [168.0, 176.0, 158.0],
        3 => [196.0, 52.0, 36.0],
        4 => [226.0, 128.0, 38.0],
        _ => [232.0, 196.0, 60.0],
    };
    let (r, g, b) = (base[0] * shade, base[1] * shade, base[2] * shade);
    Some([r as u8, g as u8, b as u8, 255])
}

/// v1.9 Track 3: the freezing particle's six original sprites, 8 × 8 cells
/// each (`W` white, `L`, `B` and `D` lighter to darker ice blue).
const FREEZING: [[&str; 8]; 6] = [
    ["........", "...B....", "...L....", ".BLWLB..", "...L....", "...B....", "........", "........"],
    ["........", ".B...B..", "..L.L...", "...W....", "..L.L...", ".B...B..", "........", "........"],
    ["...B....", ".B.L.B..", "..LWL...", "BLWWWLB.", "..LWL...", ".B.L.B..", "...B....", "........"],
    ["........", "...L....", "..LWB...", ".LWWBD..", "..BBD...", "...D....", "........", "........"],
    ["........", "..W.....", "......L.", "....B...", ".L......", "......W.", "...B....", "........"],
    ["........", "..B.B...", "B.LWL.B.", ".LWWWL..", "B.LWL.B.", "..B.B...", "........", "........"],
];

/// Original procedural 16px sprites, eight stages each. No external assets.
fn sprites() -> Vec<u8> {
    let mut data = vec![0; SPRITES * FRAMES * 16 * 16 * 4];
    // R16b: the falling leaves' sprites: twelve leaves, twelve petals and
    // twelve pale oak leaves over two kinds each, then four of each poplar.
    for slot in 0..8 * FRAMES {
        let (kind, i) = match slot {
            0..12 => (0, slot),
            16..28 => (1, slot - 16),
            32..44 => (2, slot - 32),
            48..52 => (3, slot - 48),
            52..56 => (4, slot - 52),
            56..60 => (5, slot - 56),
            _ => continue,
        };
        for y in 0..16 {
            for x in 0..16 {
                if let Some(c) = leaf_sprite(kind, i, x, y) {
                    let at = (((20 * FRAMES + slot) * 16 + y) * 16 + x) * 4;
                    data[at..at + 4].copy_from_slice(&c);
                }
            }
        }
    }
    // v1.1 Track 4: the egg crack's glint (Java's `glint`, an original
    // drawing): a small green four-point star with a pale heart, the same in
    // every frame.
    // Drawn on an 8 × 8 grid (Java's sprite size) at two pixels a cell.
    for frame in 0..FRAMES {
        for y in 0..16usize {
            for x in 0..16usize {
                let (dx, dy) = ((x / 2).abs_diff(3), (y / 2).abs_diff(3));
                let c: [u8; 3] = match (dx, dy) {
                    (0, 0) => [204, 255, 212],
                    (0, 1) | (1, 0) => [24, 206, 92],
                    (1, 1) => [6, 158, 44],
                    (0, 2) | (2, 0) => [12, 182, 58],
                    (0, 3) | (3, 0) => [4, 138, 32],
                    _ => continue,
                };
                let at = (((28 * FRAMES + frame) * 16 + y) * 16 + x) * 4;
                data[at..at + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
    }
    // v1.2 Track 7: the gust (Java's `gust` frames, an original drawing): a
    // pale curl of wind, two arcs spiralling out from the centre that open
    // up, turn and fray as it ages.
    for frame in 0..FRAMES {
        let f = frame as f32;
        for y in 0..16usize {
            for x in 0..16usize {
                let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
                let r = (dx * dx + dy * dy).sqrt();
                let a = dy.atan2(dx) + f * 0.35;
                // Two spiral arms: radius growing with the angle round.
                let arm = |phase: f32| {
                    let t = (a + phase).rem_euclid(std::f32::consts::TAU);
                    let want = 1.5 + f * 0.35 + t * (0.75 + f * 0.04);
                    (r - want).abs() < 0.9 + f * 0.06
                };
                let fray = ((x * 29 + y * 13 + frame * 7) % 9) as f32;
                if r < 7.6 && (arm(0.0) || arm(std::f32::consts::PI)) && fray >= f * 0.9 {
                    let c = (250.0 - r * 6.0 - f * 4.0).clamp(170.0, 250.0) as u8;
                    let at = (((29 * FRAMES + frame) * 16 + y) * 16 + x) * 4;
                    data[at..at + 4].copy_from_slice(&[c, c, c.saturating_add(4), 255]);
                }
            }
        }
    }
    // v1.9 Track 3: the freezing particle's six sprites (Java's
    // `freezing_0` to `freezing_5`, original drawings): small frost
    // crystals and specks in white and ice blues, on an 8 × 8 grid at two
    // pixels a cell; frames 6 and 7 stay empty.
    for (frame, rows) in FREEZING.iter().enumerate() {
        for y in 0..16usize {
            for x in 0..16usize {
                let c: [u8; 3] = match rows[y / 2].as_bytes()[x / 2] {
                    b'W' => [244, 251, 255],
                    b'L' => [186, 226, 250],
                    b'B' => [122, 184, 236],
                    b'D' => [84, 140, 206],
                    _ => continue,
                };
                let at = (((30 * FRAMES + frame) * 16 + y) * 16 + x) * 4;
                data[at..at + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
    }
    for kind in 0..20 {
        for frame in 0..FRAMES {
            for y in 0..16 {
                for x in 0..16 {
                    let dx = x as f32 - 7.5;
                    let dy = y as f32 - 7.5;
                    let r = (dx * dx + dy * dy).sqrt();
                    let noise = ((x * 37 + y * 17 + frame * 13) % 11) as f32;
                    let on = match kind {
                        // A small grey puff that thins as it ages: smoke's
                        // before v1.14, and what has no sprite of its own.
                        0 => r < 4.2 - frame as f32 * 0.35 && noise > 1.5 + frame as f32 * 0.7,
                        10 | 11 => r < 7.0 - frame as f32 * 0.45 + noise * 0.13 && noise > frame as f32 * 0.65,
                        1 | 14 => dy > -6.0 && dy < 6.0 && dx.abs() < (dy + 8.0) * 0.38 && noise > 1.0,
                        // Spores and ash: a speck of a few pixels.
                        13 => r < 1.9,
                        2 => (dx.abs() < 1.5 || dy.abs() < 1.5 || (dx.abs() - dy.abs()).abs() < 1.0) && r < 6.0,
                        3 => (4.0..6.0).contains(&r) || (dx < -1.0 && dy < -1.0 && r < 4.5),
                        4 => dy.abs() < 1.5 && dx.abs() < 7.0 || dx.abs() < 2.0 && (dy + 3.0).abs() < 2.0,
                        5 => dx.abs() + dy.abs() < 6.0 && noise > 2.0,
                        6 => {
                            x > 3 && x < 12 && y > 2 && y < 13 && (x.is_multiple_of(3) || (y + frame).is_multiple_of(4))
                        }
                        7 => {
                            ((dx - 3.0).powi(2) + (dy + 3.0).powi(2) < 12.0
                                || (dx + 3.0).powi(2) + (dy + 3.0).powi(2) < 12.0
                                || dy >= -2.0 && dx.abs() + dy < 7.0)
                                && dy < 7.0
                        }
                        8 => (dx.abs() - dy.abs()).abs() < 1.5 && r < 6.0,
                        // A quaver: note head, stem and flag.
                        15 => {
                            (dx + 1.5).powi(2) + (dy - 4.0).powi(2) * 1.4 < 7.0
                                || (dx - 1.0).abs() < 0.8 && (-6.0..4.0).contains(&dy)
                                || dx > 1.0 && dx < 5.5 && (dy + 5.0 - (dx - 1.0) * 0.9).abs() < 1.2
                        }
                        9 => r < 6.0 && r > 3.0 && (dx > 0.0 || dy > 0.0) || (dy + 3.0).abs() < 1.5 && dx.abs() < 4.0,
                        // v1.0 gap Track 2h: a happy villager's four-point
                        // glint, and a composter's crumb of compost.
                        16 => (dx.abs() < 1.0 && dy.abs() < 5.0) || (dy.abs() < 1.0 && dx.abs() < 5.0) || r < 2.0,
                        17 => r < 2.6 && noise > 1.0,
                        // v1.0 second gap round R3: the sweep's crescent, an
                        // arc over the upper half that a blade draws left to
                        // right through the frames, thinning as it goes.
                        18 => {
                            let along = (dy.atan2(dx) + std::f32::consts::PI) / std::f32::consts::PI;
                            let head = 0.35 + frame as f32 * 0.12;
                            let tail = frame as f32 * 0.11;
                            dy < 1.0
                                && (5.0..7.6 - frame as f32 * 0.2).contains(&r)
                                && (tail..=head.min(1.0)).contains(&along)
                        }
                        // R14: an original soul wisp for `soul` (Java's own
                        // is an animated sprite): a round head with two
                        // hollow eyes over a wavering tail, which rises,
                        // thins and frays as it ages.
                        19 => {
                            let f = frame as f32;
                            let hy = dy + 2.5 + f * 0.4;
                            let head = dx * dx + hy * hy < (4.2 - f * 0.25).powi(2);
                            let eyes = (dx.abs() - 1.6).abs() < 0.8 && (hy + 0.6).abs() < 1.0;
                            let sway = (dy * 0.9 + f).sin() * 1.2;
                            let tail = dy > -1.0 && dy < 7.0 - f * 0.6 && (dx - sway).abs() < (6.0 - dy) * 0.35;
                            (head && !eyes || tail) && noise > f * 0.55
                        }
                        _ => dx.abs() < 2.5 && dy.abs() < 4.0,
                    };
                    if !on {
                        continue;
                    }
                    let color = if kind == 1 {
                        [255, (170.0 + dy * 10.0).clamp(70.0, 250.0) as u8, 35, 255]
                    } else if kind == 14 {
                        [60, (190.0 + dy * 8.0).clamp(120.0, 255.0) as u8, 255, 255]
                    } else if kind == 16 {
                        // Java's sprite is green; its particle is white.
                        [(70.0 + noise * 4.0) as u8, (200.0 + noise * 4.0) as u8, 60, 255]
                    } else if kind == 19 {
                        // Pale soul blue, whiter at the head.
                        let w = (dy + 8.0) * 7.0;
                        [(170.0 + noise * 4.0 - w * 0.6).clamp(90.0, 230.0) as u8, (235.0 - w * 0.25) as u8, 255, 255]
                    } else if kind == 17 {
                        [(110.0 + noise * 6.0) as u8, (92.0 + noise * 5.0) as u8, 40, 255]
                    } else {
                        let c = (220.0 + noise * 3.0).min(255.0) as u8;
                        [c, c, c, 255]
                    };
                    let i = (((kind * FRAMES + frame) * 16 + y) * 16 + x) * 4;
                    data[i..i + 4].copy_from_slice(&color);
                }
            }
        }
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    /// particles.wgsl's `glow_of` and `is_rain` take the glow and the rain
    /// flag back out of the one flat number the vertex shader passes on.
    #[test]
    fn the_glow_and_the_rain_flag_share_one_number() {
        let pass = |roll_y: f32, glow: f32| roll_y + 2.0 * (glow.clamp(0.0, 4.0) * 16.0).round();
        let glow_of = |v: f32| (v * 0.5).floor() / 16.0;
        let is_rain = |v: f32| v - 2.0 * (v * 0.5).floor() > 0.5;
        for glow in [0.0, 0.5, 0.6, 0.75, 0.9, 1.0, 1.5, 4.0] {
            for rain in [0.0, 1.0] {
                let v = pass(rain, glow);
                assert!((glow_of(v) - glow).abs() <= 1.0 / 32.0, "{glow}");
                assert_eq!(is_rain(v), rain > 0.5);
            }
        }
        let mut flame = crate::particles::Particle::new(DVec3::ZERO, Texture::Sprite(Kind::Flame.sprite()));
        flame.style = Kind::Flame;
        assert_eq!(glow(&flame), 1.0);
        let mut smoke = flame;
        smoke.style = Kind::Smoke;
        smoke.emissive = false;
        assert_eq!(glow(&smoke), 0.0);
        let source = include_str!("shaders/particles.wgsl");
        assert!(
            source.contains("out.rain = select(roll.y, 0., roll.w > 1.5) + 2. * round(clamp(roll.z, 0., 4.) * 16.);")
        );
        assert!(source.contains("return floor(in.rain * 0.5) / 16.;"));
    }
}

#[cfg(test)]
mod r3_capture {
    /// v1.0 second gap round R3: `cargo test --profile ci --bin voxelcraft
    /// r3_capture_sheet -- --ignored` writes target/r3-captures/crossbows_and_sweep.png:
    /// the unloaded, arrow-loaded and rocket-loaded crossbow icons, then the
    /// eight frames of the `sweep_attack` particle sprite, each magnified
    /// eight times on a checkerboard.
    #[test]
    #[ignore]
    fn r3_capture_sheet() {
        use crate::item::Sprite;
        const K: usize = 8;
        let cells = 3 + super::FRAMES;
        let (w, h) = (cells * 17 * K, 17 * K);
        let mut img = vec![60u8; w * h * 4];
        let sprites = super::sprites();
        for cell in 0..cells {
            let ox = cell * 17 * K;
            for y in 0..16 * K {
                for x in 0..16 * K {
                    let p = match cell {
                        0 => crate::render::item_sprites::pixel(Sprite::Crossbow { loaded: false }, x / K, y / K),
                        1 => crate::render::item_sprites::pixel(Sprite::Crossbow { loaded: true }, x / K, y / K),
                        2 => crate::render::item_sprites::pixel(Sprite::CrossbowFirework, x / K, y / K),
                        f => {
                            let i = (((18 * super::FRAMES + f - 3) * 16 + y / K) * 16 + x / K) * 4;
                            [sprites[i], sprites[i + 1], sprites[i + 2], sprites[i + 3]]
                        }
                    };
                    let o = (y * w + ox + x) * 4;
                    let bg = if (x / K + y / K).is_multiple_of(2) { 90 } else { 110 };
                    for c in 0..3 {
                        img[o + c] = ((p[c] as u32 * p[3] as u32 + bg * (255 - p[3] as u32)) / 255) as u8;
                    }
                    img[o + 3] = 255;
                }
            }
        }
        std::fs::create_dir_all("target/r3-captures").unwrap();
        let file = std::fs::File::create("target/r3-captures/crossbows_and_sweep.png").unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.write_header().unwrap().write_image_data(&img).unwrap();
    }
}

#[cfg(test)]
mod r16b_capture {
    /// R16b: `cargo test --profile ci --bin voxelcraft r16b_leaf_sheet --
    /// --ignored` writes target/r16b-captures/falling_leaves.png, eight
    /// times magnified on a checkerboard. Row 1, before: the random quarter
    /// of the oak, birch, cherry and pale oak leaves textures the falling
    /// leaves drew (their blocks' own colours). Rows 2 to 4, after: the
    /// twelve tinted leaves in plains oak, swamp oak and birch colours
    /// (`leaf_tint` of each leaves texture), each turned by a
    /// different roll as they spin; rows 5 to 7, the twelve cherry petals,
    /// the twelve pale oak leaves, and the red, orange and yellow poplars'
    /// four each.
    #[test]
    #[ignore]
    fn r16b_leaf_sheet() {
        use crate::world::block::{Block, tex};
        const K: usize = 8;
        let cols = 12;
        let rows = 7;
        let (w, h) = (cols * 17 * K, rows * 17 * K);
        let mut img = vec![60u8; w * h * 4];
        let sprites = super::sprites();
        let oak = Block::LEAVES.info().tex[0];
        let quarter = |layer: u16, x: usize, y: usize, i: usize| {
            let (u, v) = ((i % 3) * 4, (i / 3) * 4);
            crate::render::textures::texel(layer, u + x / 4, v + y / 4)
        };
        let leaves = [
            oak,
            crate::world::block::Block::from_name("birch leaves").map_or(oak, |b| b.info().tex[0]),
            crate::world::block::Block::from_name("cherry leaves").map_or(oak, |b| b.info().tex[0]),
            crate::world::block::Block::from_name("pale oak leaves").map_or(oak, |b| b.info().tex[0]),
        ];
        let tints = [super::leaf_tint(oak), super::leaf_tint(tex::tinted(oak, 1)), super::leaf_tint(leaves[1])];
        for row in 0..rows {
            for col in 0..cols {
                let (ox, oy) = (col * 17 * K, row * 17 * K);
                for y in 0..16 * K {
                    for x in 0..16 * K {
                        let p: [u8; 4] = match row {
                            0 if col < 8 => quarter(leaves[col / 2], x / K, y / K, col),
                            0 => [0; 4],
                            1..=3 => {
                                // Turned by the roll a spinning leaf reaches.
                                let roll = col as f32 * 0.5;
                                let (s, c) = roll.sin_cos();
                                let (dx, dy) = (x as f32 / K as f32 - 7.5, y as f32 / K as f32 - 7.5);
                                let (sx, sy) = (dx * c + dy * s + 7.5, -dx * s + dy * c + 7.5);
                                if !(0.0..16.0).contains(&sx) || !(0.0..16.0).contains(&sy) {
                                    [0; 4]
                                } else {
                                    let i = (((20 * super::FRAMES + col) * 16 + sy as usize) * 16 + sx as usize) * 4;
                                    let t = tints[row - 1];
                                    let a = sprites[i + 3];
                                    [
                                        (sprites[i] as f32 * t[0]) as u8,
                                        (sprites[i + 1] as f32 * t[1]) as u8,
                                        (sprites[i + 2] as f32 * t[2]) as u8,
                                        a,
                                    ]
                                }
                            }
                            r => {
                                let slot = match r {
                                    4 => 16 + col,
                                    5 => 32 + col,
                                    _ => 48 + col,
                                };
                                let i = (((20 * super::FRAMES + slot) * 16 + y / K) * 16 + x / K) * 4;
                                [sprites[i], sprites[i + 1], sprites[i + 2], sprites[i + 3]]
                            }
                        };
                        let o = ((oy + y) * w + ox + x) * 4;
                        let bg = if (x / K + y / K).is_multiple_of(2) { 90 } else { 110 };
                        for c in 0..3 {
                            img[o + c] = ((p[c] as u32 * p[3] as u32 + bg * (255 - p[3] as u32)) / 255) as u8;
                        }
                        img[o + 3] = 255;
                    }
                }
            }
        }
        std::fs::create_dir_all("target/r16b-captures").unwrap();
        let file = std::fs::File::create("target/r16b-captures/falling_leaves.png").unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.write_header().unwrap().write_image_data(&img).unwrap();
    }
}
