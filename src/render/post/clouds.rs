//! Volumetric clouds (`volumetricClouds`, round 2, T4): Java's cloud cells
//! as volumes, where Java's boxes would be. One pass marches them at half
//! size against the opaque depth before the translucent world, and two
//! more blur away the march's stagger. The composite then lays them over
//! the view in the box clouds' place in the translucent order
//! (`render/clouds.rs`), so glass, water and rain on either side of the
//! deck stay in front of or behind them. They need Detailed Sky and the
//! Clouds option, and replace the box clouds' draw.
//!
//! | | Medium | High |
//! |---|---|---|
//! | Size | half (a quarter of the pixels) | half |
//! | Steps, Fancy (Fast) | 24 (12) | 40 (20) |
//! | Steps toward the light | 2 | 4 |
//! | Noise octaves | 2 | 3 |
//!
//! The shader is `shaders/volumetric_clouds.wgsl`.

use voxelcraft::atmosphere::{
    Clouds as Mode,
    clouds::{self, Pattern, View},
};

use super::super::{DEPTH_FORMAT, EXTRA_SKY, FrameParams, Globals, Quality};
use super::{Input, Kit, Phase, Recording, Stage};

pub(super) const WGSL: &str =
    view_shader!("passes", "scene", "fullscreen", "sky_common", "color", "fog", "volumetric_clouds");

/// The passes `draw` records at most, for the GPU timer (`super::PASSES`):
/// the march and two blurs. The composite draws inside the translucent
/// world's pass.
pub(super) const PASSES: u32 = 3;

/// The march's one image (a device draws one target of 8 bytes,
/// `support::DevicePlan`): its light as three halves, then its cover and
/// where the cloud starts, a byte each (`fs_march`).
const PACKED: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Uint;
/// The binding the composite reads [`PACKED`] at, after the march's three
/// (`packed` in the shader).
const PACKED_BINDING: u32 = 3;

/// The noise image's side (`NOISE` in the shader).
const NOISE: u32 = 64;
/// Lattice points of each noise octave a block, horizontally. Each repeat
/// of the noise image must divide the pattern's wrap (`WRAP`), or the
/// clouds would jump as the eye crosses it.
#[cfg(test)]
const NOISE_SCALES: [f32; 3] = [8.0, 3.0, 1.5];

/// T4's inputs: the moon's phase, rainbows, the aurora and lightning in
/// the clouds. The app fills them in `app/look.rs` (`FrameParams::look.sky`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inputs {
    /// Java's moon phase, 0 for a full moon to 4 for a new one and on to 7
    /// (`visual/moon_phase`, the day count modulo 8).
    pub moon_phase: u8,
    /// How strong a rainbow is, 0 to 1: the air is still wet after rain
    /// and the rain itself has passed.
    pub rainbow: f32,
    /// The share of cold, snowy land round the eye, 0 to 1, for the aurora.
    pub snowy: f32,
    /// The nearest lightning bolt that shows, camera-relative x and z.
    pub bolt: Option<[f32; 2]>,
}

/// Whether a view draws volumetric clouds: the setting, Detailed Sky, and
/// clouds that Java would draw (the Clouds option, the Overworld).
pub(super) fn active(p: &FrameParams) -> bool {
    p.effects.volumetric_clouds != Quality::Off && p.effects.sky && p.clouds.is_some_and(|c| c.mode != Mode::Off)
}

/// The eye's place over the cloud pattern in blocks, in `0..3072`: where
/// `CloudRenderer` puts the camera, with the drift.
fn place(camera: glam::DVec3, c: &super::super::clouds::CloudParams) -> [f32; 2] {
    let view = View::new(camera.x, camera.y, camera.z, c.ticks, c.height);
    [view.cell.0 as f32 * clouds::CELL + view.in_cell.0, view.cell.1 as f32 * clouds::CELL + view.in_cell.1]
}

/// How far a top may billow over Java's layer in clear weather, and Fast's
/// sheet: `BILLOW` and `SHEET` in volumetric_clouds.wgsl.
const BILLOW: f32 = 6.0;
const SHEET: f32 = 1.6;

/// The volumes' bottom and top relative to the eye while they draw, for an
/// Enhanced view (`base` is the layer's bottom): Fast's sheet, or the
/// tallest Fancy billow in this rain, as `deck_height` in the shader. The
/// translucent world is ordered round them (`blend::zone`) as round the
/// box clouds, which are lower.
pub(in super::super) fn volume_layer(p: &FrameParams, base: f32) -> Option<[f32; 2]> {
    let c = p.clouds.filter(|_| active(p))?;
    let height = if c.mode == Mode::Fancy { clouds::THICKNESS + BILLOW * (1.0 + 0.5 * p.rain) } else { SHEET };
    Some([base, base + height])
}

/// Fills this track's two `Globals::extra` slots and `levels.y`, for an
/// Enhanced view (`post::inputs`). `levels.y` stays 0 unless the clouds
/// draw.
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    let Inputs { moon_phase, rainbow, snowy, bolt } = &p.look.sky;
    let volume = p.clouds.filter(|_| active(p));
    globals.levels[1] = if volume.is_some() { p.effects.volumetric_clouds.level() } else { 0.0 };
    let [x, z] = volume.as_ref().map_or([0.0; 2], |c| place(p.camera, c));
    let mode = volume.map_or(0.0, |c| if c.mode == Mode::Fancy { 2.0 } else { 1.0 });
    let [bolt_x, bolt_z] = bolt.unwrap_or([0.0; 2]);
    let slots = globals.extra_slots(EXTRA_SKY);
    slots[0] = [x, z, mode, f32::from(moon_phase % 8)];
    slots[1] = [rainbow.clamp(0.0, 1.0), snowy.clamp(0.0, 1.0), bolt_x, bolt_z];
}

/// What the translucent world needs to lay a view's clouds over it.
#[derive(Clone)]
pub(in super::super) struct Composite {
    pub pipeline: wgpu::RenderPipeline,
    pub group: wgpu::BindGroup,
}

struct Images {
    size: [u32; 2],
    /// The march and the second blur draw into the first, the first blur
    /// into the second; each group reads one of them.
    packed: [wgpu::TextureView; 2],
    reads: [wgpu::BindGroup; 2],
}

pub(super) struct Clouds {
    march: wgpu::RenderPipeline,
    /// Across, then down.
    blurs: [wgpu::RenderPipeline; 2],
    composite: wgpu::RenderPipeline,
    /// The composite's group 1, [`PACKED`] alone.
    reads: wgpu::BindGroupLayout,
    /// The cells (`pattern_texels`) and the noise, and what fills them on
    /// the first draw.
    inputs: wgpu::BindGroup,
    uploads: Option<[(wgpu::Buffer, wgpu::TextureView, u32); 2]>,
    views: Vec<Option<Images>>,
}

impl Clouds {
    pub fn new(kit: &Kit) -> Self {
        let layout = kit.layout("volumetric clouds", &[Input::Sampler]);
        let sampler = kit.device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("volumetric clouds"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let side = clouds::SIZE as u32;
        let pattern = upload(kit, "cloud cells", side, &pattern_texels(&Pattern::generate()));
        let noise = upload(kit, "cloud noise", NOISE, &noise_texels());
        let inputs = kit.bind_in(&layout, &pattern.1, &noise.1, &[wgpu::BindingResource::Sampler(&sampler)]);
        let march = pipeline(kit, &layout.pipeline, "fs_march", &[Some(PACKED.into())], None);
        // Premultiplied over the view, keeping its alpha, inside the
        // translucent world's pass, so it carries that pass's depth.
        let over = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let target =
            wgpu::ColorTargetState { format: super::FORMAT, blend: Some(over), write_mask: wgpu::ColorWrites::ALL };
        let depth = wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::Always),
            stencil: Default::default(),
            bias: Default::default(),
        };
        let reads = kit.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("volumetric cloud composite"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: PACKED_BINDING,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Uint,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let over_view = kit.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("volumetric cloud composite"),
            bind_group_layouts: &[Some(&kit.view), Some(&reads)],
            immediate_size: 0,
        });
        let blurs =
            ["fs_blur_across", "fs_blur_down"].map(|fs| pipeline(kit, &over_view, fs, &[Some(PACKED.into())], None));
        let composite = pipeline(kit, &over_view, "fs_composite", &[Some(target)], Some(depth));
        Self { march, blurs, composite, reads, inputs, uploads: Some([pattern, noise]), views: Vec::new() }
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self, closed: super::ClosedViews) {
        closed.release(&mut self.views);
    }

    /// March this view's clouds, and hand back what lays them over it.
    pub fn draw(&mut self, encoder: &mut Recording, stage: &Stage<'_>) -> Composite {
        if let Some(uploads) = self.uploads.take() {
            for (buffer, view, side) in uploads {
                encoder.commands.copy_buffer_to_texture(
                    wgpu::TexelCopyBufferInfo {
                        buffer: &buffer,
                        layout: wgpu::TexelCopyBufferLayout {
                            offset: 0,
                            bytes_per_row: Some(side * 4),
                            rows_per_image: Some(side),
                        },
                    },
                    view.texture().as_image_copy(),
                    view.texture().size(),
                );
            }
        }
        if self.views.len() <= stage.slot {
            self.views.resize_with(stage.slot + 1, || None);
        }
        let size = half(stage.size);
        let images = &mut self.views[stage.slot];
        if images.as_ref().is_none_or(|i| i.size != size) {
            let packed =
                ["volumetric clouds", "volumetric clouds, blurred"].map(|label| stage.kit.image(label, size, PACKED));
            let reads = [0, 1].map(|i| {
                stage.kit.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("volumetric cloud reads"),
                    layout: &self.reads,
                    entries: &[wgpu::BindGroupEntry {
                        binding: PACKED_BINDING,
                        resource: wgpu::BindingResource::TextureView(&packed[i]),
                    }],
                })
            });
            *images = Some(Images { size, packed, reads });
        }
        let images = images.as_ref().unwrap();
        // March into the first image, blur across into the second and down
        // into the first again.
        let steps = [
            (&self.march, &self.inputs, 0),
            (&self.blurs[0], &images.reads[0], 1),
            (&self.blurs[1], &images.reads[1], 0),
        ];
        for (pipeline, group, into) in steps {
            let ops =
                wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT), store: wgpu::StoreOp::Store };
            let target = wgpu::RenderPassColorAttachment {
                view: &images.packed[into],
                depth_slice: None,
                resolve_target: None,
                ops,
            };
            let mut pass = encoder.begin(
                Phase::CloudVolume,
                wgpu::RenderPassDescriptor {
                    label: Some("volumetric clouds"),
                    color_attachments: &[Some(target)],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                },
            );
            pass.set_bind_group(0, stage.scene, &[]);
            pass.set_bind_group(1, group, &[]);
            pass.set_pipeline(pipeline);
            pass.draw(0..3, 0..1);
        }
        Composite { pipeline: self.composite.clone(), group: images.reads[0].clone() }
    }
}

/// A pipeline over the whole target from `fs`, with these targets and
/// depth, for the march and the composite (inside the translucent world's
/// pass, so with its depth).
fn pipeline(
    kit: &Kit,
    layout: &wgpu::PipelineLayout,
    fs: &str,
    targets: &[Option<wgpu::ColorTargetState>],
    depth_stencil: Option<wgpu::DepthStencilState>,
) -> wgpu::RenderPipeline {
    let module = kit.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("volumetric clouds"),
        source: wgpu::ShaderSource::Wgsl(WGSL.into()),
    });
    kit.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("volumetric clouds"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some("vs_full"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &module,
            entry_point: Some(fs),
            compilation_options: Default::default(),
            targets,
        }),
        multiview_mask: None,
        cache: None,
    })
}

/// A square RGBA8 image of `side` texels and the buffer that fills it.
fn upload(kit: &Kit, label: &str, side: u32, texels: &[u8]) -> (wgpu::Buffer, wgpu::TextureView, u32) {
    debug_assert_eq!(texels.len(), (side * side * 4) as usize);
    let buffer = kit.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size: texels.len() as u64,
        usage: wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: true,
    });
    buffer.slice(..).get_mapped_range_mut().expect("mapped at creation").copy_from_slice(texels);
    buffer.unmap();
    let view = kit
        .device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        })
        .create_view(&Default::default());
    (buffer, view, side)
}

/// Half of a view, with a column or row for an odd pixel.
fn half(size: [u32; 2]) -> [u32; 2] {
    size.map(|n| n.div_ceil(2).max(1))
}

/// How far the cells' interior distance counts, in cells.
const DEEP: f32 = 5.0;

/// The pattern as the shader reads it, one texel a cell: r whether it is
/// filled, g how much cloud lies round it, b how far it is from the nearest
/// gap (in fifths of `DEEP` cells) and a its own random share of height.
fn pattern_texels(pattern: &Pattern) -> Vec<u8> {
    let n = clouds::SIZE;
    let filled = |x: i32, z: i32| pattern.filled(x, z);
    // The nearest empty cell centre, searched to `DEEP` cells away.
    let reach = DEEP.ceil() as i32;
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for z in 0..n {
        for x in 0..n {
            let mut mass = 0.0;
            let mut total = 0.0;
            let mut nearest = DEEP;
            for dz in -reach..=reach {
                for dx in -reach..=reach {
                    let d = ((dx * dx + dz * dz) as f32).sqrt();
                    let full = filled(x + dx, z + dz);
                    if !full {
                        nearest = nearest.min(d);
                    }
                    // A soft spread of about two cells.
                    let w = (-(d * d) / 4.5).exp();
                    mass += w * f32::from(u8::from(full));
                    total += w;
                }
            }
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            let own = cell_hash(x, z);
            out.extend([byte(f32::from(u8::from(filled(x, z)))), byte(mass / total), byte(nearest / DEEP), own]);
        }
    }
    out
}

fn cell_hash(x: i32, z: i32) -> u8 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B9) ^ (z as u32).wrapping_mul(0x85EB_CA6B) ^ 0x2C1B_3C6D;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h >> 24) as u8
}

/// The noise image: r a lattice of random values and g the same lattice
/// shifted by (37, 17), so g holds the next layer up of r's 3D noise; b
/// and a another such pair (`noise3` in the shader). It repeats every
/// `NOISE` texels.
fn noise_texels() -> Vec<u8> {
    let n = NOISE as i32;
    let value = |x: i32, z: i32, pair: u32| {
        let (x, z) = (x.rem_euclid(n) as u32, z.rem_euclid(n) as u32);
        let mut h = x.wrapping_mul(0x8DA6_B343) ^ z.wrapping_mul(0xD816_3841) ^ pair.wrapping_mul(0xCB1A_B31F);
        h ^= h >> 13;
        h = h.wrapping_mul(0x5BD1_E995);
        h ^= h >> 15;
        (h >> 24) as u8
    };
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for z in 0..n {
        for x in 0..n {
            out.extend([value(x, z, 1), value(x + 37, z + 17, 1), value(x, z, 2), value(x + 37, z + 17, 2)]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::super::clouds::CloudParams;
    use super::*;

    #[test]
    fn half_size_covers_every_pixel() {
        assert_eq!(half([1280, 720]), [640, 360]);
        assert_eq!(half([1281, 1]), [641, 1]);
    }

    /// The march's stagger is a 2 x 2 order without repeats, and the blurs
    /// read three places with the ends at half weight, which weighs each
    /// place in the order's period alike.
    #[test]
    fn the_blurs_average_the_stagger_away() {
        // `stagger` in the shader.
        let order = |x: u32, y: u32| ((x ^ y) << 1) | y;
        assert!(WGSL.contains("return (f32(((x ^ y) << 1u) | y) + 0.5) / 4.0;"));
        let mut seen: Vec<_> = (0..4).map(|i| order(i & 1, i >> 1)).collect();
        seen.sort_unstable();
        assert_eq!(seen, [0, 1, 2, 3]);
        assert!(WGSL.contains("let w = select(1.0, 0.5, k != 1) * alike(mine, reach_of(q, eye));"));
        let weights = [(-1, 0.5), (0, 1.0), (1, 0.5)];
        for start in 0..4i32 {
            let mut sum = 0.0;
            for (dx, a) in weights {
                for (dy, b) in weights {
                    let [x, y] = [start % 2 + dx, start / 2 + dy].map(|n: i32| n.rem_euclid(2) as u32);
                    sum += a * b * f64::from(order(x, y));
                }
            }
            // Every place counts alike: their mean, 1.5, over a weight of 4.
            assert_eq!(sum / 4.0, 1.5);
        }
    }

    /// `sky_scatter` in sky_common.wgsl.
    fn sky_scatter(p: [i32; 3]) -> [f32; 3] {
        let mut v = p.map(|c| (c as u32).wrapping_mul(1664525).wrapping_add(1013904223));
        let mix = |v: &mut [u32; 3]| {
            v[0] = v[0].wrapping_add(v[1].wrapping_mul(v[2]));
            v[1] = v[1].wrapping_add(v[2].wrapping_mul(v[0]));
            v[2] = v[2].wrapping_add(v[0].wrapping_mul(v[1]));
        };
        mix(&mut v);
        v = v.map(|c| c ^ (c >> 16));
        mix(&mut v);
        v.map(|c| (c >> 8) as f32 / 16777215.0)
    }

    /// The moon's brightness is Java's for its phase, the table
    /// `app/mobs.rs` gives the mobs, and the night sky's changes all vanish
    /// at the full moon.
    #[test]
    fn the_moon_follows_javas_phases() {
        let sky = include_str!("../shaders/sky_common.wgsl");
        // Inline sky attributes can supply a phase independent of the day.
        assert!(sky.contains("return select(g.extra[EXTRA_SKY].w, g.moon.w, g.stars.w > 0.5);"));
        assert!(sky.contains("return abs(moon_phase() - 4.0) * 0.25;"));
        let java = [1.0, 0.75, 0.5, 0.25, 0.0, 0.25, 0.5, 0.75];
        for (phase, want) in java.into_iter().enumerate() {
            assert_eq!((phase as f32 - 4.0).abs() * 0.25, want, "phase {phase}");
        }
        for full in [
            "let moonless = night * 0.38 * (1.0 - moon_bright());",
            "* (1.0 + 0.25 * (1.0 - bright));",
            "let phase = 1.0 - 0.985 * (1.0 - moon_lit(cell));",
        ] {
            assert!(sky.contains(full), "{full}");
        }
        assert!(include_str!("../shaders/clouds.wgsl").contains("* (1.0 - 0.95 * (1.0 - moon_bright()));"));
    }

    /// Shooting stars are rare, come round with the clock's hour and end
    /// inside their own 4-second slot, so none is cut short or doubled.
    #[test]
    fn shooting_stars_keep_to_their_slots() {
        let sky = include_str!("../shaders/sky_common.wgsl");
        for line in [
            "let slot = floor(g.sun.w * 0.25);",
            "let pick = sky_scatter(vec3<i32>(id, 4099, 77));",
            "if pick.x >= 0.09 { return vec3<f32>(0.0); }",
            "let shape = sky_scatter(vec3<i32>(id, 4099, 78));",
            "let life = 0.45 + 0.55 * shape.x;",
            "let age = (g.sun.w - slot * 4.0 - pick.y * (3.9 - life)) / life;",
        ] {
            assert!(sky.contains(line), "{line}");
        }
        let mut count = 0;
        for id in 0..900 {
            let pick = sky_scatter([id, 4099, 77]);
            if pick[0] >= 0.09 {
                continue;
            }
            count += 1;
            let life = 0.45 + 0.55 * sky_scatter([id, 4099, 78])[0];
            let start = pick[1] * (3.9 - life);
            assert!(start >= 0.0 && start + life <= 3.9 + 1e-5, "slot {id}");
        }
        // About one every 37 seconds of the night sky's hour.
        assert_eq!(count, 97);
        // The scene that shows one (`shooting-star` in tools/capture_scenes.json).
        let id = 23;
        let pick = sky_scatter([id, 4099, 77]);
        let life = 0.45 + 0.55 * sky_scatter([id, 4099, 78])[0];
        let age = (94.36 - id as f32 * 4.0 - pick[1] * (3.9 - life)) / life;
        assert!(pick[0] < 0.09 && (0.2..0.8).contains(&age), "{age}");
    }

    /// The march draws one target no larger than the device allows
    /// (`support::DevicePlan`: one attachment of 8 bytes a pixel).
    #[test]
    fn the_march_fits_the_device() {
        assert_eq!(PACKED.target_pixel_byte_cost(), Some(8));
    }

    /// The shader's constants are the pattern's and the noise image's.
    #[test]
    fn the_shader_knows_the_pattern_and_the_noise() {
        let wrap = clouds::SIZE as f32 * clouds::CELL;
        assert!(WGSL.contains(&format!("const WRAP: f32 = {wrap:.1};")));
        assert!(WGSL.contains(&format!("const THICKNESS: f32 = {:.1};", clouds::THICKNESS)));
        assert!(WGSL.contains(&format!("const BILLOW: f32 = {BILLOW:.1};")));
        assert!(WGSL.contains(&format!("const SHEET: f32 = {SHEET:.1};")));
        assert!(WGSL.contains("THICKNESS + BILLOW * (1.0 + 0.5 * storm())") && WGSL.contains("g.params.w"));
        assert!(WGSL.contains(&format!("const NOISE: f32 = {:.1};", NOISE as f32)));
        // The front's byte spans 13 doublings of distance.
        assert!(WGSL.contains(&format!("const FRONT_SCALE: f32 = {:.6};", 255.0f32 / 13.0)));
        assert!(WGSL.contains(&format!("@group(1) @binding({PACKED_BINDING}) var packed: texture_2d<u32>;")));
        for scale in NOISE_SCALES {
            let lattice = format!("{scale}");
            assert!(WGSL.contains(&format!("(1.0 / {lattice}")), "a noise octave of {scale} blocks");
            // Each repeat of the noise divides the pattern's wrap, so the
            // clouds don't jump when the eye's place wraps.
            let repeat = NOISE as f32 * scale;
            assert_eq!(wrap % repeat, 0.0, "{scale}");
        }
    }

    /// Every texel of the cells is the pattern's cell, and the distance
    /// and spread are 0 in a gap and grow inward.
    #[test]
    fn the_cells_image_is_the_pattern() {
        let pattern = Pattern::generate();
        let texels = pattern_texels(&pattern);
        let n = clouds::SIZE;
        assert_eq!(texels.len(), (n * n * 4) as usize);
        let at = |x: i32, z: i32| &texels[((x + z * n) * 4) as usize..][..4];
        let mut deep = 0;
        for z in 0..n {
            for x in 0..n {
                let t = at(x, z);
                assert_eq!(t[0] == 255, pattern.filled(x, z), "{x} {z}");
                if !pattern.filled(x, z) {
                    assert_eq!(t[2], 0);
                } else {
                    assert!(t[2] >= 51, "a filled cell is a cell from its nearest gap");
                    deep += usize::from(t[2] > 102);
                }
            }
        }
        assert!(deep > 1000, "large clouds have a middle: {deep}");
        // It wraps as the pattern does.
        assert_eq!(pattern.filled(-1, 0), texels[((n - 1) * 4) as usize] == 255);
    }

    /// The noise's g is r one layer up: r shifted by (37, 17), wrapping.
    #[test]
    fn the_noise_pairs_its_layers() {
        let texels = noise_texels();
        let n = NOISE as i32;
        let at = |x: i32, z: i32, c: usize| texels[((x.rem_euclid(n) + z.rem_euclid(n) * n) * 4) as usize + c];
        for (x, z) in [(0, 0), (5, 60), (63, 63), (30, 2)] {
            assert_eq!(at(x, z, 1), at(x + 37, z + 17, 0));
            assert_eq!(at(x, z, 3), at(x + 37, z + 17, 2));
        }
        assert_ne!(at(1, 1, 0), at(1, 1, 2), "two independent noises");
    }

    fn deck(mode: Mode) -> CloudParams {
        CloudParams { mode, range: 64, ticks: 0.0, height: 192.33 }
    }

    /// The eye's place over the pattern is where Java's renderer puts it,
    /// with the drift, and stays in one wrap.
    #[test]
    fn the_eye_is_placed_over_the_pattern_as_java_places_it() {
        let c = deck(Mode::Fancy);
        let at = place(glam::DVec3::new(5.0, 80.0, 7.0), &c);
        assert!((at[0] - 5.0).abs() < 1e-4 && (at[1] - (7.0 + clouds::Z_OFFSET as f32)).abs() < 1e-4, "{at:?}");
        let drifted = place(glam::DVec3::new(5.0, 80.0, 7.0), &CloudParams { ticks: 100.0, ..c });
        assert!((drifted[0] - at[0] - 3.0).abs() < 1e-4, "0.03 blocks a tick east");
        let far = place(glam::DVec3::new(-3072.0 * 5.0 - 1.0, 80.0, 1e6), &c);
        assert!(far.iter().all(|v| (0.0..3072.0).contains(v)), "{far:?}");
    }

    /// The setting, Detailed Sky and clouds Java draws all count. With any
    /// missing the stage records nothing and `levels.y` stays 0, so the
    /// resolve's dither doesn't start for it.
    #[cfg(target_os = "linux")]
    #[test]
    fn only_drawn_clouds_count() {
        use super::super::super::surface_tests::scene;
        use bytemuck::Zeroable;
        let mut p = scene();
        p.effects.volumetric_clouds = Quality::Medium;
        p.effects.sky = true;
        p.clouds = Some(deck(Mode::Fancy));
        assert!(active(&p));
        let mut g = Globals::zeroed();
        track_inputs(&p, &mut g);
        assert_eq!(g.levels[1], 1.0);
        assert_eq!(g.extra[EXTRA_SKY][2], 2.0);
        let changes: [fn(&mut FrameParams); 4] = [
            |p| p.effects.volumetric_clouds = Quality::Off,
            |p| p.effects.sky = false,
            |p| p.clouds = None,
            |p| p.clouds = Some(deck(Mode::Off)),
        ];
        for change in changes {
            change(&mut p);
            assert!(!active(&p));
            let mut g = Globals::zeroed();
            track_inputs(&p, &mut g);
            assert_eq!(g.levels[1], 0.0);
            assert_eq!(g.extra[EXTRA_SKY][..3], [0.0; 3]);
            p.effects.volumetric_clouds = Quality::High;
            p.effects.sky = true;
            p.clouds = Some(deck(Mode::Fast));
            assert!(active(&p));
        }
    }

    /// The moon's phase and the sky's inputs reach their slots.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_sky_inputs_reach_their_slots() {
        use super::super::super::surface_tests::scene;
        use bytemuck::Zeroable;
        let mut p = scene();
        p.look.sky = Inputs { moon_phase: 11, rainbow: 2.0, snowy: 0.5, bolt: Some([-30.0, 12.5]) };
        let mut g = Globals::zeroed();
        track_inputs(&p, &mut g);
        assert_eq!(g.extra[EXTRA_SKY][3], 3.0, "phases wrap at eight");
        assert_eq!(g.extra[EXTRA_SKY + 1], [1.0, 0.5, -30.0, 12.5]);
        let mut others = g.extra;
        others[EXTRA_SKY] = [0.0; 4];
        others[EXTRA_SKY + 1] = [0.0; 4];
        assert!(others.iter().all(|s| *s == [0.0; 4]), "only T4's slots");
    }
}
