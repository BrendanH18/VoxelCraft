//! Texture capacity and page addressing. IDs in meshes, saves, icon
//! tables and pack overrides remain independent of the adapter.
use super::{Renderer, tex, textures};

const ITEM_PAGES: u32 = 2;
pub(super) const ITEM_OVERFLOW_BINDING: u32 = BIG_BINDING + 1;

#[derive(Clone, Copy, Debug)]
pub(super) struct Plan {
    pub paged: Option<u32>,
    pub layers: u32,
    pub blocks: u32,
    pub items: u32,
}

impl Plan {
    pub fn for_limit(limit: u32, icons: u32) -> Result<Self, String> {
        let need_items = icons.div_ceil(ITEM_PAGES);
        let paged = tex::page_layers(limit).map_err(|n| {
            format!(
                "GPU supports {limit} texture array layers, need at least {} for {} block textures across {} pages \
                 and {icons} icons across {ITEM_PAGES} pages",
                n.max(need_items),
                tex::COUNT,
                tex::PAGES,
            )
        })?;
        if limit < need_items {
            return Err(format!(
                "GPU supports {limit} texture array layers, need at least {need_items} for {icons} item icons across {ITEM_PAGES} pages"
            ));
        }
        let paged = paged.or_else(|| (icons > limit).then_some(limit));
        let layers = paged.unwrap_or(tex::COUNT.max(icons));
        Ok(Self { paged, layers, blocks: tex::COUNT.div_ceil(layers), items: icons.div_ceil(layers) })
    }
}

/// The layout of `blocks_bg`: the first texture page, its sampler, the
/// item icons, then the other pages.
pub(super) fn blocks_layout_entries() -> Vec<wgpu::BindGroupLayoutEntry> {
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
    layout_entries.push(texture_entry(ITEM_OVERFLOW_BINDING));
    layout_entries
}

/// v1.1 Track 7: `blocks_bg`'s binding of the 32 × 32 page (`big` in
/// `block_model.wgsl` and `overlay.wgsl`), after the block pages.
pub(super) const BIG_BINDING: u32 = tex::PAGES as u32 + 2;

/// Each page owns its own mip chain. Normalized texture coordinates
/// and explicit gradients make neighbouring 16 and 32 pixel pages safe.
struct Page {
    first: u16,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

impl Page {
    fn new(
        device: &wgpu::Device,
        queue: &super::submission::Uploads,
        first: u16,
        len: u32,
        size: usize,
        mips: &[impl AsRef<[u8]>],
    ) -> Self {
        let label = if first < tex::ITEM_BASE { "block textures" } else { "item icons" };
        let texture = Renderer::create_sized_texture(device, queue, label, size as u32, len, mips);
        let view = Renderer::array_view(&texture);
        Self { first, texture, view }
    }

    fn range(&self) -> std::ops::Range<u16> {
        self.first..self.first + self.texture.depth_or_array_layers() as u16
    }

    fn bytes(&self) -> u64 {
        let side = u64::from(self.texture.width());
        let texels = (side * side * 4 - 1) / 3;
        texels * 4 * u64::from(self.texture.depth_or_array_layers())
    }
}

struct Pages(Vec<Page>);

impl Pages {
    fn new(
        device: &wgpu::Device,
        queue: &super::submission::Uploads,
        art: &textures::Art,
        base: u16,
        count: u32,
        layers: u32,
    ) -> Self {
        Self(
            (0..count.div_ceil(layers))
                .map(|page| {
                    let first = page * layers;
                    let len = (count - first).min(layers);
                    let first = base + first as u16;
                    Page::new(device, queue, first, len, textures::SIZE, &art.page(first, len))
                })
                .collect(),
        )
    }

    fn view(&self, index: usize) -> &wgpu::TextureView {
        &self.0.get(index).unwrap_or(&self.0[0]).view
    }
}

pub(super) struct BlockTextures {
    layout: wgpu::BindGroupLayout,
    blocks: Pages,
    items: Pages,
    page_layers: u32,
    big: wgpu::TextureView,
}

/// The former and current pages coexist until the new binding is ready.
/// Report raw RGBA payloads, separately from the backend's allocator.
#[derive(Default)]
pub(super) struct Rebuilt {
    pub ranges: Vec<std::ops::Range<u16>>,
    pub bytes: u64,
}

impl Rebuilt {
    pub fn contains(&self, layer: u16) -> bool {
        self.ranges.iter().any(|r| r.contains(&layer))
    }
}

impl BlockTextures {
    pub(super) fn new(
        device: &wgpu::Device,
        queue: &super::submission::Uploads,
        layout: wgpu::BindGroupLayout,
        page_layers: u32,
        art: &textures::Art,
    ) -> Self {
        let blocks = Pages::new(device, queue, art, 0, tex::COUNT, page_layers);
        let items = Pages::new(device, queue, art, tex::ITEM_BASE, textures::item_layers(), page_layers);
        let big = Renderer::create_sized_texture_array(
            device,
            queue,
            "32 x 32 textures",
            voxelcraft::content::big_art::SIZE as u32,
            voxelcraft::content::big_art::LAYERS,
            &art.big,
        );
        Self { layout, blocks, items, page_layers, big }
    }

    pub(super) fn layer(&self, layer: u16) -> Option<(&wgpu::Texture, u32)> {
        let (pages, index) = match tex::item_index(layer) {
            Some(n) => (&self.items, u32::from(n)),
            None => (&self.blocks, u32::from(layer)),
        };
        let page = pages.0.get((index / self.page_layers) as usize)?;
        let z = index % self.page_layers;
        (z < page.texture.depth_or_array_layers()).then_some((&page.texture, z))
    }

    pub(super) fn side(&self, layer: u16) -> usize {
        self.layer(layer).map_or(textures::SIZE, |(page, _)| page.width() as usize)
    }

    pub(super) fn bytes(&self) -> u64 {
        self.blocks.0.iter().chain(&self.items.0).map(Page::bytes).sum()
    }

    /// Consecutive layers within one page. An arm skin usually needs
    /// just one write per mip, even when the view switches player.
    pub(super) fn write(&self, queue: &super::submission::Uploads, first: u16, count: u32, mips: &[Vec<u8>]) {
        let Some((texture, z)) = self.layer(first) else { return };
        debug_assert!(z + count <= texture.depth_or_array_layers());
        debug_assert_eq!(mips.len() as u32, texture.mip_level_count());
        for (level, data) in mips.iter().enumerate() {
            let side = texture.width() >> level;
            debug_assert_eq!(data.len(), (side * side * 4 * count) as usize);
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d { x: 0, y: 0, z },
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: Some(side) },
                wgpu::Extent3d { width: side, height: side, depth_or_array_layers: count },
            );
        }
    }

    /// A large override changes only the page it lives in. The old bind
    /// group owns the previous texture until all pending writes are safe.
    /// Replacements contain the built-in art. Every writer of dynamic
    /// layers (including arm tiles) must replay or invalidate any state
    /// in the returned ranges before the next draw.
    pub(super) fn resize(
        &mut self,
        device: &wgpu::Device,
        queue: &super::submission::Uploads,
        large: &[u16],
    ) -> Rebuilt {
        let mut rebuilt = Rebuilt::default();
        for page in self.blocks.0.iter_mut().chain(&mut self.items.0) {
            let range = page.range();
            let size = if large.iter().any(|i| range.contains(i)) {
                voxelcraft::resource_pack::textures::HIRES
            } else {
                textures::SIZE
            };
            if page.texture.width() as usize != size {
                let mips = textures::page_mips(range.start, range.len(), size);
                *page = Page::new(device, queue, range.start, range.len() as u32, size, &mips);
                rebuilt.bytes += page.bytes();
                rebuilt.ranges.push(range);
            }
        }
        rebuilt
    }

    /// The bind group with a sampler that reaches mip level `levels` at
    /// most (the Mipmap Levels option; 0 samples only the full-size level).
    pub(super) fn bind_group(&self, device: &wgpu::Device, levels: u32) -> wgpu::BindGroup {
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
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(self.blocks.view(0)) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(self.items.view(0)) },
        ];
        // Empty pages share page zero rather than allocating unused GPU storage.
        entries.extend((1..tex::PAGES).map(|page| wgpu::BindGroupEntry {
            binding: page as u32 + 2,
            resource: wgpu::BindingResource::TextureView(self.blocks.view(page)),
        }));
        entries.push(wgpu::BindGroupEntry {
            binding: BIG_BINDING,
            resource: wgpu::BindingResource::TextureView(&self.big),
        });
        entries.push(wgpu::BindGroupEntry {
            binding: ITEM_OVERFLOW_BINDING,
            resource: wgpu::BindingResource::TextureView(self.items.view(1)),
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("blocks"),
            layout: &self.layout,
            entries: &entries,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_advertised_page_boundary_including_the_next_icon() {
        let icons = textures::item_layers();
        let min = tex::COUNT.div_ceil(tex::PAGES as u32).max(icons.div_ceil(ITEM_PAGES));
        for limit in [0, 256, 512, min - 1, min, 707, 1023, 1024, 2048, tex::COUNT - 1, tex::COUNT, 8192] {
            let plan = Plan::for_limit(limit, icons);
            assert_eq!(plan.is_ok(), limit >= min, "{limit}: {plan:?}");
            let Ok(p) = plan else { continue };
            assert!(p.layers <= limit && p.blocks <= tex::PAGES as u32 && p.items <= ITEM_PAGES);
            for count in [tex::COUNT, icons] {
                for i in 0..count {
                    let (page, local) = (i / p.layers, i % p.layers);
                    assert!(page < count.div_ceil(p.layers) && local < limit);
                    assert_eq!(page * p.layers + local, i);
                }
            }
        }
        assert_eq!(Plan::for_limit(1024, 1024).unwrap().items, 1);
        assert_eq!(Plan::for_limit(1024, 1025).unwrap().items, 2);
        assert_eq!(Plan::for_limit(1024, 2048).unwrap().items, 2);
        assert!(Plan::for_limit(1024, 2049).unwrap_err().contains("1025"));
        assert_eq!(Plan::for_limit(tex::COUNT, icons).unwrap().paged, None);
    }
}
