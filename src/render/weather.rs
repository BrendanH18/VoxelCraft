//! Weather pass: rain and snow drawn as camera-facing sheets on the
//! columns around the player, with the drops and flakes themselves
//! generated in the fragment shader. Ordered with glass, water and smoke.

use bytemuck::{Pod, Zeroable};

use super::{DEPTH_FORMAT, Renderer};

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Debug)]
pub struct WeatherVertex {
    /// Camera-relative position.
    pub pos: [f32; 3],
    /// x: 0..1 across the sheet, y: world height (scrolls the drops).
    pub uv: [f32; 2],
    /// Per-column random offset, so neighbouring sheets don't match.
    pub seed: f32,
    /// x: 255 for snow, y: sky light, z: opacity, w: block light (levels × 17).
    pub params: [u8; 4],
}

pub(super) struct WeatherPass {
    pipeline: wgpu::RenderPipeline,
    make: super::pipelines::Make<wgpu::RenderPipeline>,
    buffer: wgpu::Buffer,
    capacity: usize,
    pub(super) blended: super::blend::Triangles,
}

impl super::pipelines::Retarget for WeatherPass {
    fn retarget(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        self.pipeline = (self.make)(device, format);
    }
}

impl WeatherPass {
    pub(super) fn new(device: &wgpu::Device, layout: &wgpu::PipelineLayout, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("weather shader"),
            source: wgpu::ShaderSource::Wgsl(super::WEATHER_WGSL.into()),
        });
        let layout = layout.clone();
        let make = move |device: &wgpu::Device, format| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("weather"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<WeatherVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x3, 1 => Float32x2, 2 => Float32, 3 => Unorm8x4
                        ],
                    })],
                },
                primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(false),
                    depth_compare: Some(wgpu::CompareFunction::Greater),
                    stencil: Default::default(),
                    bias: Default::default(),
                }),
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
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
        let capacity = 4096;
        Self {
            pipeline: make(device, format),
            make: Box::new(make),
            buffer: Self::create_buffer(device, capacity),
            capacity,
            blended: Default::default(),
        }
    }

    fn create_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("weather vertices"),
            size: (capacity * std::mem::size_of::<WeatherVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    pub(super) fn bind_blended(&self, pass: &mut super::submission::Pass<'_>) {
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, self.buffer.slice(..));
    }
}

impl Renderer {
    /// Sets the rain and snow sheets for the next frame (camera-relative to
    /// the next `FrameParams::camera`).
    pub fn set_weather(&mut self, verts: &[WeatherVertex]) {
        let w = &mut self.weather;
        if verts.len() > w.capacity {
            w.capacity = verts.len().next_power_of_two();
            w.buffer = WeatherPass::create_buffer(&self.device, w.capacity);
        }
        if !verts.is_empty() {
            self.queue.write_buffer(&w.buffer, 0, bytemuck::cast_slice(verts));
        }
        w.blended.set(0, verts, |v| v.pos);
    }
}

#[cfg(test)]
mod tests {
    use super::super::{CLOUDS_WGSL, PARTICLES_WGSL, SKY_WGSL, WEATHER_WGSL};

    /// The splash finds the ground from how far down its sheet it is, so
    /// the shader has to know where `app/weather.rs` starts every sheet.
    #[test]
    fn the_shader_knows_where_a_weather_sheet_starts() {
        assert!(WEATHER_WGSL.contains("const SHEET_TOP: f32 = 14.0;"));
        assert!(include_str!("../app/weather.rs").contains("const HALF_HEIGHT: f64 = 14.0;"));
        // The height over the foot, from the interpolated share of the way.
        let top = 14.0f32;
        for foot in [-13.5f32, -1.62, 3.25] {
            for y in [foot, foot + 0.2, foot + 0.36] {
                let share = (top - y) / (top - foot);
                let height = (top - y) * (1.0 - share) / share;
                assert!((height - (y - foot)).abs() < 1e-4, "{foot} {y}: {height}");
            }
        }
    }

    /// Detailed Sky's motion makes whole turns before the shaders' clock
    /// wraps at an hour, so nothing in the air jumps then.
    #[test]
    fn rain_snow_and_stars_come_round_with_the_clock() {
        assert!(WEATHER_WGSL.contains("return round(rate * 3600.0) / 3600.0;"));
        assert!(SKY_WGSL.contains("let rate = floor(500.0 + 1100.0 * kind.y) * 0.0017453293;"));
        let turn = std::f64::consts::TAU / 3600.0;
        assert!((turn - 0.0017453293).abs() < 1e-9);
        for (text, from) in [
            (include_str!("shaders/weather.wgsl"), "fn steady"),
            (include_str!("shaders/sky_common.wgsl"), "fn root_mix"),
        ] {
            let detailed = &text[text.find(from).unwrap()..];
            for line in detailed.lines().filter(|l| l.contains("g.sun.w *")) {
                // Round 2's shooting stars (4-second slots) and aurora
                // (whole turns an hour) too.
                let night = line.contains("floor(g.sun.w * 0.25)") || line.contains("g.sun.w * turn;");
                assert!(line.contains("steady(") || line.contains("* rate") || night, "free-running clock: {line}");
            }
        }
        assert_eq!(3600 % 4, 0, "the clock's hour holds whole shooting-star slots");
        let sky = include_str!("shaders/sky_common.wgsl");
        let aurora = &sky[sky.find("fn aurora").unwrap()..];
        let aurora = &aurora[..aurora.find("\n}\n").unwrap()];
        assert!(aurora.contains("let turn = 0.0017453293;"));
        for (at, _) in aurora.match_indices("t * ") {
            let speed: String = aurora[at + 4..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
            assert!(speed.ends_with(".0"), "the aurora's folds turn whole times an hour: t * {speed}");
        }
    }

    /// Every pass that shows the air takes Java's path with the setting off,
    /// and each tests for it before any of the new work.
    #[test]
    fn javas_air_is_untouched_without_detailed_sky() {
        for line in ["if g.stages.w >= 1.0 { return detailed_sky(dir); }", "    return java_sky(dir);"] {
            assert!(SKY_WGSL.contains(line), "{line}");
        }
        for line in
            ["if g.stages.w >= 1.0 { return detailed_fog(color, d, rel); }", "    return java_fog(color, d, rel);"]
        {
            assert!(PARTICLES_WGSL.contains(line) && WEATHER_WGSL.contains(line), "{line}");
        }
        // Detailed Sky's share is 0 or 1 but for a Blindness or Darkness
        // fade, which cross-fades the two looks.
        let main = &WEATHER_WGSL[WEATHER_WGSL.find("fn fs_main").unwrap()..];
        let first = [
            "if g.stages.w >= 1.0 { return detailed_weather(in); }",
            "if g.stages.w > 0.0 { return weather_between(in, g.stages.w); }",
        ];
        assert!(main.lines().skip(1).take(2).map(str::trim).eq(first), "{main}");
        assert!(CLOUDS_WGSL.contains("    if g.stages.w > 0.0 {\n        let lit = lit_cloud(in);"));
    }
}
