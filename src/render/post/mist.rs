//! Volumetric fog and lamp halos (`volumetricFog`, round 2, T6): the light
//! the air gathers from daylight, the sun, lamps and dynamic lights, and
//! how much it hides of what is behind it. After the light shafts, which
//! leave their faint open-air haze to it (shafts.wgsl), and before heat
//! haze. Its media and their sources are in shaders/mist.wgsl; its inputs
//! are `render::lights::track_inputs`'s.
//!
//! Four passes. The march runs at half size, 16 steps over at most 48
//! blocks on Medium and 32 over 96 on High, each step one noise octave (two
//! on High), one sun map tap, two taps of the block light volumes and the
//! dynamic lights. Its start is staggered over 4 x 4 pixels, which two blur
//! passes of five reads each average away. The last pass takes four reads
//! a full-size pixel and blends the air over the HDR image, which keeps
//! what shows through and adds what the air gives. It reads the depth with
//! the translucent world drawn, so the air ends at water and glass.

use super::{Input, Kit, Layout, Phase, Recording, Stage};

pub(super) const WGSL: &str =
    view_shader!("passes", "scene", "fullscreen", "sun", "color", "lightmap", "hue", "mist_sun", "mist");
/// On a device without sun maps.
pub(super) const FLAT_WGSL: &str =
    view_shader!("passes", "scene", "fullscreen", "color", "lightmap", "hue", "mist_flat", "mist");
/// The march, two blurs and the blend.
pub(super) const PASSES: u32 = 4;

/// The light the air adds, and how much of what is behind it shows.
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

struct Images {
    size: [u32; 2],
    /// The march and the second blur draw into the first, the other blur
    /// into the second.
    views: [wgpu::TextureView; 2],
}

struct Pipelines {
    /// March, blur across, blur down.
    halves: [wgpu::RenderPipeline; 3],
    blend: wgpu::RenderPipeline,
}

impl Pipelines {
    fn new(kit: &Kit, layout: &Layout, wgsl: &'static str) -> Self {
        // What is behind keeps the share in alpha; the air's light adds.
        let color = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::SrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let alpha = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        };
        let blend = Some(wgpu::BlendState { color, alpha });
        Self {
            halves: ["fs_march", "fs_across", "fs_down"]
                .map(|fs| kit.pipeline_in(layout, "volumetric fog", wgsl, fs, FORMAT, None)),
            blend: kit.pipeline_in(layout, "volumetric fog", wgsl, "fs_add", super::FORMAT, blend),
        }
    }
}

pub(super) struct Mist {
    /// Group 1: the two images, the light levels and the depth.
    layout: Layout,
    /// With the sun maps, then without, each made when first drawn.
    pipelines: [Option<Pipelines>; 2],
    /// Stands in for an image a pass doesn't read, and for the levels
    /// before the hue volume has any.
    unused: wgpu::TextureView,
    no_levels: wgpu::TextureView,
    views: Vec<Option<Images>>,
}

impl Mist {
    pub fn new(kit: &Kit) -> Self {
        let no_levels = kit
            .device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("no light levels"),
                size: wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D3,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&Default::default());
        Self {
            layout: kit.layout("volumetric fog", &[Input::Volume, Input::Depth]),
            pipelines: [None, None],
            unused: kit.image("no volumetric fog", [1, 1], FORMAT),
            no_levels,
            views: Vec::new(),
        }
    }

    /// Drop the view-sized images and keep the pipelines.
    pub fn release(&mut self, closed: super::ClosedViews) {
        closed.release(&mut self.views);
    }

    /// `depth` is the view's depth with the translucent world drawn, and
    /// `levels` the hue volume's light levels (`hue::Hue::levels`).
    /// `sun_maps` says whether the view's group 0 has them.
    pub fn draw(
        &mut self,
        encoder: &mut Recording,
        stage: &Stage<'_>,
        depth: &wgpu::TextureView,
        levels: Option<&wgpu::TextureView>,
        sun_maps: bool,
    ) {
        if self.views.len() <= stage.slot {
            self.views.resize_with(stage.slot + 1, || None);
        }
        let size = half(stage.size);
        let images = &mut self.views[stage.slot];
        if images.as_ref().is_none_or(|i| i.size != size) {
            let views = ["volumetric fog", "volumetric fog, blurred"].map(|label| stage.kit.image(label, size, FORMAT));
            *images = Some(Images { size, views });
        }
        let Images { views, .. } = images.as_ref().unwrap();
        let (variant, wgsl) = if sun_maps { (0, WGSL) } else { (1, FLAT_WGSL) };
        let layout = &self.layout;
        let pipelines = self.pipelines[variant].get_or_insert_with(|| Pipelines::new(stage.kit, layout, wgsl));
        let more = [
            wgpu::BindingResource::TextureView(levels.unwrap_or(&self.no_levels)),
            wgpu::BindingResource::TextureView(depth),
        ];
        let group = |image: &wgpu::TextureView| stage.kit.bind_in(layout, image, &self.unused, &more);
        let read = [group(&self.unused), group(&views[0]), group(&views[1])];
        let steps = [(&read[0], &views[0]), (&read[1], &views[1]), (&read[2], &views[0])];
        for (pipeline, (from, to)) in pipelines.halves.iter().zip(steps) {
            let mut pass = stage.pass(encoder, Phase::Mist, to, wgpu::LoadOp::Clear(wgpu::Color::BLACK));
            pass.set_bind_group(1, from, &[]);
            pass.set_pipeline(pipeline);
            pass.draw(0..3, 0..1);
        }
        let mut pass = stage.pass(encoder, Phase::Mist, stage.color, wgpu::LoadOp::Load);
        pass.set_bind_group(1, &read[1], &[]);
        pass.set_pipeline(&pipelines.blend);
        pass.draw(0..3, 0..1);
    }
}

/// Half of a view, with a column or row for an odd pixel.
fn half(size: [u32; 2]) -> [u32; 2] {
    size.map(|n| n.div_ceil(2).max(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_size_covers_every_pixel() {
        assert_eq!(half([1280, 720]), [640, 360]);
        assert_eq!(half([1281, 1]), [641, 1]);
    }

    /// The march staggers its start in the light shafts' order, which their
    /// blur averages away (`shafts::tests`); this blur is the same.
    #[test]
    fn the_stagger_is_the_shafts_order() {
        let order = |source: &str, name: &str| {
            let start = source.find(&format!("fn {name}(")).unwrap();
            let body = &source[start..];
            let body = &body[body.find('{').unwrap()..body.find("\n}").unwrap()];
            body.to_owned()
        };
        assert_eq!(
            order(include_str!("../shaders/mist.wgsl"), "mist_order"),
            order(include_str!("../shaders/shafts.wgsl"), "order")
        );
        let blur = |source: &str| source.contains("select(1.0, 0.5, abs(i) == 2)");
        assert!(blur(include_str!("../shaders/mist.wgsl")) && blur(include_str!("../shaders/shafts.wgsl")));
    }

    /// The noise repeats over the wrap of the eye's place
    /// (`render::lights::WRAP`), so the wrapped eye joins up.
    #[test]
    fn the_noise_fits_its_wrap() {
        use crate::render::lights::WRAP;
        let source = include_str!("../shaders/mist.wgsl");
        assert!(source.contains(&format!("const MIST_WRAP: f32 = {WRAP:.1};")));
        // Its cells and its drift over the clock's hour both divide the wrap.
        for line in source.lines().filter(|l| l.starts_with("const MIST_CELL")) {
            let cell: f64 = line.rsplit(' ').next().unwrap().trim_end_matches(';').parse().unwrap();
            assert_eq!(WRAP % cell, 0.0, "{line}");
        }
        let drift = source.lines().find(|l| l.starts_with("const MIST_DRIFT")).unwrap();
        let inner = drift.split('(').nth(1).unwrap().trim_end_matches(");");
        for blocks in inner.split(',').map(|v| v.trim().parse::<f64>().unwrap()) {
            assert_eq!(blocks % WRAP, 0.0, "{drift}");
        }
    }
}
