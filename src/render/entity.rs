//! Entity pass: every mob's plain boxes in one instanced draw (the vertex
//! shader expands each [`BoxInstance`] into its faces), then (v1.2 Track
//! 10) every textured mob box from the mob atlas in a second, unculled
//! instanced draw ([`SkinnedBox`]), then the textured, translucent and flat
//! geometry from a per-frame buffer of camera-relative triangles. All are
//! built by `crate::entity::model`.

use super::{DEPTH_FORMAT, Renderer};

pub use crate::entity::model::EntityVertex;
use crate::entity::model::skins::SkinnedBox;
use crate::entity::model::{BOX_VERTICES, BoxInstance, EntityMesh};

pub(super) struct EntityPass {
    casters: [wgpu::RenderPipeline; 3],
    caster_runs: [super::sun::Runs; 3],
    /// Opaque box instances.
    pipelines: Pipelines,
    make: super::pipelines::Make<Pipelines>,
    box_buffer: wgpu::Buffer,
    box_capacity: usize,
    box_count: u32,
    pub(super) blended: super::blend::Triangles,
    /// Vertices before this index are opaque.
    opaque: u32,
    /// v1.14 Track 7: the name tags' vertices, after the blended ones.
    names: [std::ops::Range<u32>; 2],
    pub(super) shadow_only: usize,
    skin: wgpu::BindGroup,
    buffer: wgpu::Buffer,
    capacity: usize,
    /// v0.15 Track D: the Glowing mask pipelines and the glowing entities'
    /// geometry (see `super::outline`).
    mask_boxes: wgpu::RenderPipeline,
    mask_verts: wgpu::RenderPipeline,
    glow_box_buffer: wgpu::Buffer,
    glow_box_capacity: usize,
    glow_box_count: u32,
    glow_buffer: wgpu::Buffer,
    glow_capacity: usize,
    glow_count: u32,
    /// v1.2 Track 10: textured boxes from the mob atlas and their glow mask.
    skinned_buffer: wgpu::Buffer,
    skinned_capacity: usize,
    skinned_count: u32,
    mask_skinned: wgpu::RenderPipeline,
    glow_skinned_buffer: wgpu::Buffer,
    glow_skinned_capacity: usize,
    glow_skinned_count: u32,
    /// v1.5 Track 6 (DEF-04): the skin and armor array, whose custom skin
    /// layers ([`crate::entity::player_model::SKIN_SLOT_LAYER`]) are
    /// written as players' skins come into view.
    skin_texture: wgpu::Texture,
    /// v1.6 Track 4 (DEF-05): the mob atlas, which resource packs' entity
    /// textures are written into.
    atlas_texture: wgpu::Texture,
    /// v1.14 Track 13: the boats' insides, which hide the water there.
    water_patches: super::water_patch::Boxes,
}

/// What draws into the world's image.
struct Pipelines {
    boxes: wgpu::RenderPipeline,
    /// v1.2 Track 10: one instanced draw without culling
    /// (`entityCutoutNoCull`).
    skinned: wgpu::RenderPipeline,
    meshes: wgpu::RenderPipeline,
    /// Alpha-blended, depth-tested but not depth-written (slime shells and
    /// ground shadows).
    translucent: wgpu::RenderPipeline,
    /// v1.14 Track 7: the blended parts of name tags, through walls and not.
    names: [wgpu::RenderPipeline; 2],
    water_patches: wgpu::RenderPipeline,
}

impl super::pipelines::Retarget for EntityPass {
    fn retarget(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        self.pipelines = (self.make)(device, format);
    }
}

const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 5] = wgpu::vertex_attr_array![
    0 => Float32x3, 1 => Float32x2, 2 => Unorm8x4, 3 => Unorm8x4, 4 => Unorm8x4
];

const BOX_ATTRIBUTES: [wgpu::VertexAttribute; 9] = wgpu::vertex_attr_array![
    0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4,
    5 => Unorm8x4, 6 => Unorm8x4, 7 => Unorm8x4, 8 => Unorm8x4
];

const SKINNED_ATTRIBUTES: [wgpu::VertexAttribute; 11] = wgpu::vertex_attr_array![
    0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4,
    6 => Uint32x4, 7 => Unorm8x4, 8 => Unorm8x4, 9 => Unorm8x4, 10 => Unorm8x4
];

impl EntityPass {
    /// The skins with the armor, and the mob atlas, for F3+S.
    pub(super) fn sheets(&self) -> [wgpu::Texture; 2] {
        [self.skin_texture.clone(), self.atlas_texture.clone()]
    }

    pub(super) fn layout_entries() -> [wgpu::BindGroupLayoutEntry; 2] {
        [
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
                    multisampled: false,
                },
                count: None,
            },
            // v1.2 Track 10: the mob atlas.
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ]
    }

    /// The mob atlas, with v1.13 Track 3's custom mobs' textures below it as
    /// far as the GPU's largest texture reaches.
    fn atlas(device: &wgpu::Device, queue: &super::submission::Uploads) -> wgpu::Texture {
        use crate::entity::model::skins::{ATLAS_H, ATLAS_W, atlas};
        let custom = voxelcraft::mods::mobs::textures::layout(device.limits().max_texture_dimension_2d as usize);
        if custom.left_out > 0 {
            log::warn!("no room for {} custom mob textures: those mobs look like their base", custom.left_out);
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("mob atlas"),
            size: wgpu::Extent3d { width: ATLAS_W as u32, height: custom.height as u32, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let write = |[x, y]: [usize; 2], [w, h]: [usize; 2], pixels: &[u8]| {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: x as u32, y: y as u32, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                },
                pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(w as u32 * 4),
                    rows_per_image: Some(h as u32),
                },
                wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
            );
        };
        write([0, 0], [ATLAS_W, ATLAS_H], atlas());
        for (at, sheet) in custom.placed {
            write(at, sheet.size(), sheet.pixels());
        }
        texture
    }

    pub(super) fn new(
        device: &wgpu::Device,
        queue: &super::submission::Uploads,
        globals: &wgpu::BindGroupLayout,
        blocks: &wgpu::BindGroupLayout,
        format: wgpu::TextureFormat,
        paged_blocks: Option<u32>,
        inputs: super::Inputs,
    ) -> Self {
        let skin_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("humanoid skin layout"),
            entries: &Self::layout_entries(),
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("entity pipeline layout"),
            bind_group_layouts: &[Some(globals), Some(blocks), Some(&skin_layout)],
            immediate_size: 0,
        });
        // v1.5 Track 6 (DEF-04): the custom skins' layers follow the armor
        // sheets.
        use crate::entity::player_model::{SKIN_SLOT_LAYER, SKIN_SLOTS};
        let layers = u32::from(SKIN_SLOT_LAYER + SKIN_SLOTS);
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("player skin and armor"),
            size: wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: layers },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let mut pixels = crate::entity::player_model::skin_pixels();
        pixels.extend(crate::entity::armor::layer_pixels());
        debug_assert_eq!(pixels.len(), usize::from(SKIN_SLOT_LAYER) * 64 * 64 * 4);
        // Until a custom skin is written there, each slot holds the default.
        for _ in 0..SKIN_SLOTS {
            pixels.extend_from_within(..64 * 64 * 4);
        }
        debug_assert_eq!(pixels.len(), layers as usize * 64 * 64 * 4);
        queue.write_texture(
            texture.as_image_copy(),
            &pixels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(64) },
            texture.size(),
        );
        // v1.2 Track 10: the mob atlas, painted once at startup.
        let atlas_texture = Self::atlas(device, queue);
        let atlas = atlas_texture.create_view(&Default::default());
        let skin = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("humanoid skin"),
            layout: &skin_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())),
                },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&atlas) },
            ],
        });
        let skin_texture = texture;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("entity shader"),
            source: super::lit_shader(super::ENTITY_WGSL, paged_blocks, inputs),
        });
        let vertices = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<EntityVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &VERTEX_ATTRIBUTES,
        };
        let instances = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<BoxInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &BOX_ATTRIBUTES,
        };
        let skinned_instances = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<SkinnedBox>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &SKINNED_ATTRIBUTES,
        };
        let make_mask =
            |label, entry_point, buffer| Self::mask_pipeline(device, &layout, &shader, label, entry_point, buffer);
        let mask_boxes = make_mask("glow mask boxes", "vs_box", instances.clone());
        let mask_verts = make_mask("glow mask", "vs_main", vertices.clone());
        let mask_skinned = make_mask("glow mask skinned boxes", "vs_skinned", skinned_instances.clone());
        let caster = |vertex, buffer| super::sun::pipeline(device, &layout, &shader, vertex, buffer, true);
        let casters =
            [caster("vs_box", &instances), caster("vs_skinned", &skinned_instances), caster("vs_main", &vertices)];
        let make = move |device: &wgpu::Device, format| {
            let make = |label, entry_point, buffer: &wgpu::VertexBufferLayout<'static>, blend: bool, cull| {
                let state = blend.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
                Self::pipeline(
                    device,
                    &layout,
                    &shader,
                    format,
                    label,
                    entry_point,
                    buffer.clone(),
                    (!blend, wgpu::CompareFunction::Greater),
                    state,
                    cull,
                )
            };
            let name = |label, compare| {
                let state = Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
                let buffer = vertices.clone();
                Self::pipeline(
                    device,
                    &layout,
                    &shader,
                    format,
                    label,
                    "vs_main",
                    buffer,
                    (false, compare),
                    state,
                    true,
                )
            };
            Pipelines {
                boxes: make("entity boxes", "vs_box", &instances, false, true),
                skinned: make("entity skinned boxes", "vs_skinned", &skinned_instances, false, false),
                meshes: make("entities", "vs_main", &vertices, false, true),
                translucent: make("translucent entities", "vs_main", &vertices, true, true),
                names: [
                    name("name tags through walls", wgpu::CompareFunction::Always),
                    name("name tags", wgpu::CompareFunction::Greater),
                ],
                water_patches: super::water_patch::pipeline(device, &layout, &shader, format, &instances),
            }
        };
        let capacity = 4096;
        let box_capacity = 1024;
        Self {
            pipelines: make(device, format),
            make: Box::new(make),
            casters,
            caster_runs: Default::default(),
            box_buffer: Self::create_buffer(device, "entity boxes", box_capacity * std::mem::size_of::<BoxInstance>()),
            box_capacity,
            box_count: 0,
            opaque: 0,
            names: Default::default(),
            shadow_only: 0,
            blended: Default::default(),
            skin,
            buffer: Self::create_buffer(device, "entity vertices", capacity * std::mem::size_of::<EntityVertex>()),
            capacity,
            mask_boxes,
            mask_verts,
            glow_box_buffer: Self::create_buffer(device, "glow boxes", 64 * std::mem::size_of::<BoxInstance>()),
            glow_box_capacity: 64,
            glow_box_count: 0,
            glow_buffer: Self::create_buffer(device, "glow vertices", 256 * std::mem::size_of::<EntityVertex>()),
            glow_capacity: 256,
            glow_count: 0,
            skinned_buffer: Self::create_buffer(device, "skinned boxes", 256 * std::mem::size_of::<SkinnedBox>()),
            skinned_capacity: 256,
            skinned_count: 0,
            mask_skinned,
            glow_skinned_buffer: Self::create_buffer(device, "glow skinned", 64 * std::mem::size_of::<SkinnedBox>()),
            glow_skinned_capacity: 64,
            glow_skinned_count: 0,
            skin_texture,
            atlas_texture,
            water_patches: Default::default(),
        }
    }

    /// An entity pipeline; `cull` drops back faces (all but the textured
    /// boxes, which Java draws with `entityCutoutNoCull`).
    #[allow(clippy::too_many_arguments)]
    fn pipeline(
        device: &wgpu::Device,
        layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
        format: wgpu::TextureFormat,
        label: &str,
        entry_point: &str,
        buffer: wgpu::VertexBufferLayout<'_>,
        (depth_write, depth_compare): (bool, wgpu::CompareFunction),
        blend: Option<wgpu::BlendState>,
        cull: bool,
    ) -> wgpu::RenderPipeline {
        let cull_mode = cull.then_some(wgpu::Face::Back);
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                buffers: &[Some(buffer)],
            },
            primitive: wgpu::PrimitiveState { cull_mode, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(depth_write),
                depth_compare: Some(depth_compare),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: shader,
                // v1.14 Track 11: blended colours come times their alpha.
                entry_point: Some(if blend.is_some() { "fs_blended" } else { "fs_main" }),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    /// A Glowing mask pipeline (no depth, no culling) for `entry_point`.
    pub(super) fn mask_pipeline(
        device: &wgpu::Device,
        layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
        label: &str,
        entry_point: &str,
        buffer: wgpu::VertexBufferLayout<'_>,
    ) -> wgpu::RenderPipeline {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: shader,
                entry_point: Some(entry_point),
                compilation_options: Default::default(),
                buffers: &[Some(buffer)],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: shader,
                entry_point: Some("fs_mask"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: super::outline::MASK_FORMAT,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        })
    }

    /// Whether any glowing entity is in this frame's geometry.
    pub(super) fn glowing(&self) -> bool {
        self.glow_box_count > 0 || self.glow_count > 0 || self.glow_skinned_count > 0
    }

    /// Draws the glowing entities into the outline mask.
    pub(super) fn draw_mask(&self, pass: &mut super::submission::Pass<'_>) {
        pass.set_bind_group(2, &self.skin, &[]);
        if self.glow_box_count > 0 {
            pass.set_pipeline(&self.mask_boxes);
            pass.set_vertex_buffer(0, self.glow_box_buffer.slice(..));
            pass.draw(0..BOX_VERTICES, 0..self.glow_box_count);
        }
        if self.glow_skinned_count > 0 {
            pass.set_pipeline(&self.mask_skinned);
            pass.set_vertex_buffer(0, self.glow_skinned_buffer.slice(..));
            pass.draw(0..BOX_VERTICES, 0..self.glow_skinned_count);
        }
        if self.glow_count > 0 {
            pass.set_pipeline(&self.mask_verts);
            pass.set_vertex_buffer(0, self.glow_buffer.slice(..));
            pass.draw(0..self.glow_count, 0..1);
        }
    }

    fn create_buffer(device: &wgpu::Device, label: &str, bytes: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: bytes as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    pub(super) fn draw(&self, pass: &mut super::submission::Pass<'_>) {
        self.draw_geometry(pass, [&self.pipelines.boxes, &self.pipelines.skinned, &self.pipelines.meshes])
    }

    /// Keeps the water drawn after this out of the boats.
    pub(super) fn draw_water_patches(&self, pass: &mut super::submission::Pass<'_>) {
        self.water_patches.draw(pass, &self.pipelines.water_patches, &self.skin);
    }

    /// A portrait uses the world skin bindings but independent geometry.
    pub(super) fn portrait_pipeline(&self, pass: &mut super::submission::Pass<'_>) {
        pass.set_pipeline(&self.pipelines.meshes);
        pass.set_bind_group(2, &self.skin, &[]);
    }

    pub(super) fn has_casters(&self) -> bool {
        self.caster_runs.iter().any(|r| !r.0.is_empty())
    }

    pub(super) fn draw_casters(&self, pass: &mut super::submission::Pass<'_>) {
        pass.set_bind_group(2, &self.skin, &[]);
        for (i, buffer) in [&self.box_buffer, &self.skinned_buffer, &self.buffer].iter().enumerate() {
            let runs = &self.caster_runs[i].0;
            if !runs.is_empty() {
                pass.set_pipeline(&self.casters[i]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                for range in runs {
                    if i == 2 {
                        pass.draw(range.clone(), 0..1);
                    } else {
                        pass.draw(0..BOX_VERTICES, range.clone());
                    }
                }
            }
        }
    }

    fn draw_geometry(
        &self,
        pass: &mut super::submission::Pass<'_>,
        [boxes, skinned, vertices]: [&wgpu::RenderPipeline; 3],
    ) {
        if self.box_count > 0 {
            pass.set_pipeline(boxes);
            pass.set_bind_group(2, &self.skin, &[]);
            pass.set_vertex_buffer(0, self.box_buffer.slice(..));
            pass.draw(0..BOX_VERTICES, 0..self.box_count);
        }
        if self.skinned_count > 0 {
            pass.set_pipeline(skinned);
            pass.set_bind_group(2, &self.skin, &[]);
            pass.set_vertex_buffer(0, self.skinned_buffer.slice(..));
            pass.draw(0..BOX_VERTICES, 0..self.skinned_count);
        }
        if self.opaque == 0 {
            return;
        }
        pass.set_pipeline(vertices);
        pass.set_bind_group(2, &self.skin, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.draw(0..self.opaque, 0..1);
    }

    /// v1.14 Track 7: the name tags, over everything in the world
    /// (`FeatureRenderDispatcher.executeAlwaysOnTop`).
    pub(super) fn draw_names(&self, pass: &mut super::submission::Pass<'_>) {
        for (pipeline, range) in self.pipelines.names.iter().zip(&self.names).filter(|(_, r)| !r.is_empty()) {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(2, &self.skin, &[]);
            pass.set_vertex_buffer(0, self.buffer.slice(..));
            pass.draw(range.clone(), 0..1);
        }
    }

    pub(super) fn bind_blended(&self, pass: &mut super::submission::Pass<'_>) {
        pass.set_pipeline(&self.pipelines.translucent);
        pass.set_bind_group(2, &self.skin, &[]);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
    }
}

impl Renderer {
    /// v1.5 Track 6 (DEF-04): writes a 64 × 64 RGBA skin into custom skin
    /// slot `slot` (layer `SKIN_SLOT_LAYER + slot`), for the views drawn
    /// after it.
    pub fn set_skin_slot(&mut self, slot: u16, pixels: &[u8]) {
        use crate::entity::player_model::{SKIN_SLOT_LAYER, SKIN_SLOTS};
        if slot >= SKIN_SLOTS || pixels.len() != voxelcraft::entity::player_skin::BYTES {
            return;
        }
        if let Some(portrait) = &mut self.portrait {
            portrait.changed_skin(SKIN_SLOT_LAYER + slot);
        }
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.entities.skin_texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: 0, y: 0, z: u32::from(SKIN_SLOT_LAYER + slot) },
                aspect: wgpu::TextureAspect::All,
            },
            pixels,
            wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(256), rows_per_image: Some(64) },
            wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 },
        );
    }

    /// v1.6 Track 4 (DEF-05): writes mob atlas texture `t`'s region with
    /// `pixels` (RGBA rows of the texture's own size), or the game's own art
    /// when `None`.
    pub fn set_mob_texture(&mut self, t: u16, pixels: Option<&[[u8; 4]]>) {
        use crate::entity::model::skins::{ATLAS_W, COUNT, ORIGINS, atlas, size};
        // v1.13 Track 8: a custom mob's picture, below the game's.
        let custom = if usize::from(t) >= COUNT {
            let Some(at) = voxelcraft::resource_pack::mods::mob_sheet(t) else { return };
            Some(at)
        } else {
            None
        };
        let [w, h] = custom.map_or_else(|| size(t), |(_, sheet)| sheet.size());
        let [ox, oy] = custom.map_or_else(|| ORIGINS[usize::from(t)].map(usize::from), |(at, _)| at);
        let data: Vec<u8> = match pixels {
            Some(p) if p.len() == w * h => p.concat(),
            Some(_) => return,
            None if custom.is_some() => custom.map_or_else(Vec::new, |(_, sheet)| sheet.pixels().to_vec()),
            None => (0..h)
                .flat_map(|y| atlas()[((oy + y) * ATLAS_W + ox) * 4..((oy + y) * ATLAS_W + ox + w) * 4].to_vec())
                .collect(),
        };
        self.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.entities.atlas_texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x: ox as u32, y: oy as u32, z: 0 },
                aspect: wgpu::TextureAspect::All,
            },
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(w as u32 * 4),
                rows_per_image: Some(h as u32),
            },
            wgpu::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
        );
    }

    /// Sets the entity geometry for the next view drawn (camera-relative to
    /// its `FrameParams::camera`).
    pub fn set_entities(&mut self, mesh: &EntityMesh, light: Option<(glam::DVec3, glam::Vec3)>) {
        let sun = light.map(|(eye, d)| super::sun::Projection::new(eye, d));
        self.held_models.clear();
        self.held_models.extend(mesh.held_items().iter().map(super::block_model::held_model));
        self.held_models.extend(mesh.placed_blocks().iter().map(super::block_model::placed_model));
        for (index, rgb) in mesh.model_outlines() {
            self.held_models[index].outline = Some(rgb);
        }
        let e = &mut self.entities;
        e.shadow_only = mesh.shadow_only;
        let boxes = mesh.boxes();
        if boxes.len() > e.box_capacity {
            e.box_capacity = boxes.len().next_power_of_two();
            e.box_buffer = EntityPass::create_buffer(
                &self.device,
                "entity boxes",
                e.box_capacity * std::mem::size_of::<BoxInstance>(),
            );
        }
        if !boxes.is_empty() {
            self.queue.write_buffer(&e.box_buffer, 0, bytemuck::cast_slice(boxes));
        }
        e.box_count = boxes.len() as u32;
        e.water_patches.upload(&self.device, &self.queue, mesh.water_patches());
        // v1.2 Track 10: the textured boxes, and the glowing ones.
        let device = &self.device;
        let upload = |list: &[SkinnedBox], buffer: &mut wgpu::Buffer, capacity: &mut usize, label: &str| {
            if list.len() > *capacity {
                *capacity = list.len().next_power_of_two();
                *buffer = EntityPass::create_buffer(device, label, *capacity * std::mem::size_of::<SkinnedBox>());
            }
            if !list.is_empty() {
                self.queue.write_buffer(buffer, 0, bytemuck::cast_slice(list));
            }
            list.len() as u32
        };
        e.skinned_count = upload(mesh.skinned(), &mut e.skinned_buffer, &mut e.skinned_capacity, "skinned boxes");
        e.glow_skinned_count =
            upload(mesh.glow_skinned(), &mut e.glow_skinned_buffer, &mut e.glow_skinned_capacity, "glow skinned");
        // v0.18 Track 6: the mesh keeps its blended triangles (slime shells,
        // ground shadows) in their own list, so both go up as they are and
        // the translucent pipeline draws the second range.
        let (opaque, blended) = (&mesh[..], mesh.translucent());
        let names = mesh.names();
        let total = opaque.len() + blended.len() + names[0].len() + names[1].len();
        if total > e.capacity {
            e.capacity = total.next_power_of_two();
            e.buffer = EntityPass::create_buffer(
                &self.device,
                "entity vertices",
                e.capacity * std::mem::size_of::<EntityVertex>(),
            );
        }
        if !opaque.is_empty() {
            self.queue.write_buffer(&e.buffer, 0, bytemuck::cast_slice(opaque));
        }
        if !blended.is_empty() {
            let offset = std::mem::size_of_val(opaque) as u64;
            self.queue.write_buffer(&e.buffer, offset, bytemuck::cast_slice(blended));
        }
        let mut end = opaque.len() + blended.len();
        for (list, range) in names.iter().zip(&mut e.names) {
            if !list.is_empty() {
                let offset = (end * std::mem::size_of::<EntityVertex>()) as u64;
                self.queue.write_buffer(&e.buffer, offset, bytemuck::cast_slice(list));
            }
            *range = end as u32..(end + list.len()) as u32;
            end += list.len();
        }
        e.opaque = opaque.len() as u32;
        let [plain, skins, triangles] = &mut e.caster_runs;
        plain.boxes(sun.as_ref(), boxes, |b| (b.rows, b.min, b.max));
        skins.boxes(sun.as_ref(), mesh.skinned(), |b| (b.rows, b.min, b.max));
        triangles.triangles(sun.as_ref(), opaque, |v| v.pos);
        e.blended.set(e.opaque, blended, |v| v.pos);
        // v0.15 Track D: the glowing entities, for the outline mask.
        let (glow_boxes, glow) = (mesh.glow_boxes(), mesh.glow_verts());
        let outlines = self.block_models.display_outlines(&self.held_models, mesh);
        if glow_boxes.len() > e.glow_box_capacity {
            e.glow_box_capacity = glow_boxes.len().next_power_of_two();
            e.glow_box_buffer = EntityPass::create_buffer(
                &self.device,
                "glow boxes",
                e.glow_box_capacity * std::mem::size_of::<BoxInstance>(),
            );
        }
        if !glow_boxes.is_empty() {
            self.queue.write_buffer(&e.glow_box_buffer, 0, bytemuck::cast_slice(glow_boxes));
        }
        e.glow_box_count = glow_boxes.len() as u32;
        let count = glow.len() + outlines.len();
        if count > e.glow_capacity {
            e.glow_capacity = count.next_power_of_two();
            e.glow_buffer = EntityPass::create_buffer(
                &self.device,
                "glow vertices",
                e.glow_capacity * std::mem::size_of::<EntityVertex>(),
            );
        }
        if !glow.is_empty() {
            self.queue.write_buffer(&e.glow_buffer, 0, bytemuck::cast_slice(glow));
        }
        if !outlines.is_empty() {
            self.queue.write_buffer(
                &e.glow_buffer,
                std::mem::size_of_val(glow) as u64,
                bytemuck::cast_slice(&outlines),
            );
        }
        e.glow_count = count as u32;
    }
}

#[cfg(test)]
mod tests {
    /// v1.2 Track 10: the mob atlas as a review sheet, at twice its size
    /// on a grey checkerboard (so the cut-outs show), written to
    /// `VC_MOB_ATLAS_SHEET`. Run with `--ignored`.
    #[test]
    #[ignore]
    fn mob_atlas_sheet() {
        use crate::entity::model::skins::{ATLAS_H, ATLAS_W, atlas};
        let Ok(path) = std::env::var("VC_MOB_ATLAS_SHEET") else { return };
        let (w, h) = (ATLAS_W * 2, ATLAS_H * 2);
        let mut img = vec![0u8; w * h * 4];
        let atlas = atlas();
        for y in 0..h {
            for x in 0..w {
                let back = if (x / 8 + y / 8) % 2 == 0 { 92u32 } else { 108 };
                let i = ((y / 2) * ATLAS_W + x / 2) * 4;
                let a = u32::from(atlas[i + 3]);
                let o = (y * w + x) * 4;
                for c in 0..3 {
                    img[o + c] = ((u32::from(atlas[i + c]) * a + back * (255 - a)) / 255) as u8;
                }
                img[o + 3] = 255;
            }
        }
        let file = std::fs::File::create(path).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&img).unwrap();
    }
}
