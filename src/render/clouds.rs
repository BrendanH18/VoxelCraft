//! Cloud pass (v0.18 Track 8): Java 26.3's flat and block-shaped clouds
//! ([`crate::atmosphere::clouds`]). The face list is rebuilt on the CPU only
//! when the camera moves into another 12-block cell, crosses the layer, or
//! the Clouds or Cloud Distance option changes, like `CloudRenderer`; each
//! frame just draws it, six vertices per face from one packed `u32`.
//!
//! v1.0 Track 2: one pass, as Java 26.3 draws clouds without its
//! order-independent transparency (`RenderPipelines.CLOUDS`: translucent
//! blending, `DepthStencilState.DEFAULT`'s greater-or-equal reverse-Z test
//! with depth writes, back faces culled; `FLAT_CLOUDS` culls nothing).
//! Faces come nearest ring first, so the nearest cloud surface writes its
//! depth before anything it hides is drawn, and the hidden faces fail the
//! depth test: the same nearest-surface result v0.18 got from a depth-only
//! pass followed by a colour pass, at half the vertex work. The buffer is
//! sized by Java's own bound for the radius (`getSizeForCloudDistance`).

use voxelcraft::atmosphere::{
    Clouds,
    clouds::{self, Pattern, Relative, View},
};

use super::DEPTH_FORMAT;

/// What the frame wants drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CloudParams {
    pub mode: Clouds,
    /// Cloud Distance in Java chunks.
    pub range: u32,
    /// Game ticks for the drift (with the partial tick).
    pub ticks: f64,
    pub height: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    cell: (i32, i32),
    relative: Relative,
    mode: Clouds,
    radius: i32,
}

/// The bit for a cloud cell's corner at (0, 0); (1, 0), (1, 1) and (0, 1)
/// follow. Above the bits `clouds::pack` uses.
const OPEN_CORNER: u32 = 1 << 25;

/// Marks the corners of `face`'s cell where the cloud ends, so Detailed Sky
/// can light a cloud's border and darken its middle (clouds.wgsl). Java's
/// picture doesn't read them.
fn open_corners(pattern: &Pattern, cell: (i32, i32), face: u32) -> u32 {
    let (x, z, ..) = clouds::unpack(face);
    let empty = |dx: i32, dz: i32| !pattern.filled(cell.0 + x + dx, cell.1 + z + dz);
    let sides = [empty(0, -1), empty(1, 0), empty(0, 1), empty(-1, 0)];
    let diagonals = [empty(-1, -1), empty(1, -1), empty(1, 1), empty(-1, 1)];
    (0..4).filter(|&i| sides[i] || sides[(i + 3) % 4] || diagonals[i]).fold(0, |bits, i| bits | OPEN_CORNER << i)
}

pub(super) struct CloudPass {
    /// Fancy clouds' pipeline (back faces culled) and Fast clouds' (none).
    pipelines: [wgpu::RenderPipeline; 2],
    make: super::pipelines::Make<[wgpu::RenderPipeline; 2]>,
    mode: Clouds,
    pattern: Pattern,
    faces: Vec<u32>,
    key: Option<Key>,
    buffer: wgpu::Buffer,
    capacity: usize,
    count: u32,
    /// Round 2 (T4): this view's volumetric clouds, which draw in the
    /// boxes' place in the translucent order (`post/clouds.rs`). Each
    /// view's `prepare` clears it.
    pub(super) volume: Option<super::post::clouds::Composite>,
}

impl super::pipelines::Retarget for CloudPass {
    fn retarget(&mut self, device: &wgpu::Device, format: wgpu::TextureFormat) {
        self.pipelines = (self.make)(device, format);
    }
}

impl CloudPass {
    /// Bottom and top planes relative to this eye. The depth-writing
    /// cloud surface must follow distant glass and precede nearby glass.
    pub(super) fn layer(&self, base: f32) -> Option<[f32; 2]> {
        let height = if self.mode == Clouds::Fast { 0.0 } else { clouds::THICKNESS };
        (self.count > 0).then_some([base, base + height])
    }

    pub(super) fn new(device: &wgpu::Device, layout: &wgpu::PipelineLayout, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("cloud shader"),
            source: wgpu::ShaderSource::Wgsl(super::CLOUDS_WGSL.into()),
        });
        let layout = layout.clone();
        let pipeline = move |device: &wgpu::Device, format, label: &str, cull_mode: Option<wgpu::Face>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 4,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &wgpu::vertex_attr_array![0 => Uint32],
                    })],
                },
                primitive: wgpu::PrimitiveState { cull_mode, ..Default::default() },
                // Reverse-Z: nearer is greater.
                depth_stencil: Some(wgpu::DepthStencilState {
                    format: DEPTH_FORMAT,
                    depth_write_enabled: Some(true),
                    depth_compare: Some(wgpu::CompareFunction::GreaterEqual),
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
        let make = move |device: &wgpu::Device, format| {
            [pipeline(device, format, "clouds", Some(wgpu::Face::Back)), pipeline(device, format, "flat clouds", None)]
        };
        let capacity = clouds::max_faces(clouds::radius_cells(voxelcraft::atmosphere::DEFAULT_CLOUD_RANGE));
        Self {
            pipelines: make(device, format),
            make: Box::new(make),
            mode: Clouds::Fancy,
            pattern: Pattern::generate(),
            faces: Vec::new(),
            key: None,
            buffer: Self::create_buffer(device, capacity),
            capacity,
            count: 0,
            volume: None,
        }
    }

    fn create_buffer(device: &wgpu::Device, capacity: usize) -> wgpu::Buffer {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cloud faces"),
            size: (capacity * 4) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    }

    /// Places the layer for this frame's camera and rebuilds the faces if
    /// the camera's cell, side of the layer or the options changed. Returns
    /// the shader's cloud offset: `(-x in cell, base y, -z in cell)`.
    pub(super) fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &super::submission::Uploads,
        camera: glam::DVec3,
        p: Option<CloudParams>,
    ) -> [f32; 3] {
        self.volume = None;
        let Some(p) = p.filter(|p| p.mode != Clouds::Off) else {
            self.count = 0;
            self.key = None;
            return [0.0; 3];
        };
        let view = View::new(camera.x, camera.y, camera.z, p.ticks, p.height);
        let radius = clouds::radius_cells(p.range);
        let key = Key { cell: view.cell, relative: view.relative, mode: p.mode, radius };
        if self.key != Some(key) {
            self.key = Some(key);
            clouds::build(&self.pattern, &view, p.mode, radius, &mut self.faces);
            // Java's bound for the radius holds every face the build makes
            // (`build_never_exceeds_javas_bound`), so the buffer is sized
            // once per Cloud Distance, not grown by doubling.
            let bound = clouds::max_faces(radius);
            debug_assert!(self.faces.len() <= bound, "{} faces over the bound {bound}", self.faces.len());
            self.faces.truncate(bound);
            for face in &mut self.faces {
                *face |= open_corners(&self.pattern, view.cell, *face);
            }
            if bound != self.capacity {
                self.capacity = bound;
                self.buffer = Self::create_buffer(device, self.capacity);
            }
            if !self.faces.is_empty() {
                queue.write_buffer(&self.buffer, 0, bytemuck::cast_slice(&self.faces));
            }
            self.count = self.faces.len() as u32;
            self.mode = p.mode;
        }
        [-view.in_cell.0, view.base, -view.in_cell.1]
    }

    /// The boxes, or the volumetric clouds in their place. Those bind their
    /// own group 1, and `blocks` goes back after them.
    pub(super) fn draw(&self, pass: &mut super::submission::Pass<'_>, blocks: &wgpu::BindGroup) {
        if self.count == 0 {
            return;
        }
        if let Some(volume) = &self.volume {
            pass.set_pipeline(&volume.pipeline);
            pass.set_bind_group(1, &volume.group, &[]);
            pass.draw(0..3, 0..1);
            pass.set_bind_group(1, blocks, &[]);
            return;
        }
        pass.set_vertex_buffer(0, self.buffer.slice(..));
        pass.set_pipeline(&self.pipelines[usize::from(self.mode == Clouds::Fast)]);
        pass.draw(0..6, 0..self.count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A corner is open when any of the three cells round it is empty, and
    /// two cells that share a corner agree, so light has no seam there.
    #[test]
    fn neighbouring_clouds_agree_on_their_shared_corners() {
        let pattern = Pattern::generate();
        let corners = |x: i32, z: i32| open_corners(&pattern, (x, z), clouds::pack(0, 0, clouds::DOWN, 0)) >> 25;
        let (mut open, mut closed) = (0, 0);
        for x in -40..40 {
            for z in -40..40 {
                if !pattern.filled(x, z) {
                    continue;
                }
                let own = corners(x, z);
                assert!(own < 16, "only the four corner bits");
                if pattern.filled(x + 1, z) {
                    let next = corners(x + 1, z);
                    assert_eq!((own >> 1 & 1, own >> 2 & 1), (next & 1, next >> 3 & 1), "{x} {z}");
                }
                if pattern.filled(x, z + 1) {
                    let next = corners(x, z + 1);
                    assert_eq!((own >> 3 & 1, own >> 2 & 1), (next & 1, next >> 1 & 1), "{x} {z}");
                }
                open += own.count_ones();
                closed += 4 - own.count_ones();
            }
        }
        assert!(open > 100 && closed > 100, "{open} open, {closed} closed");
    }

    /// clouds.wgsl reads the corners in the order `open_corners` writes them.
    #[test]
    fn the_shader_reads_the_corner_bits() {
        let shift = OPEN_CORNER.trailing_zeros();
        let order: Vec<String> = (0..4).map(|i| format!("{}u", shift + i)).collect();
        assert!(super::super::CLOUDS_WGSL.contains(&format!("vec4<u32>({})", order.join(", "))));
    }

    /// The bits stay clear of the face itself and follow the camera's cell.
    #[test]
    fn corner_bits_leave_the_face_as_java_packs_it() {
        let pattern = Pattern::generate();
        for (x, z) in [(0, 0), (-171, 171), (30, -8)] {
            let face = clouds::pack(x, z, clouds::EAST, clouds::INSIDE);
            let marked = face | open_corners(&pattern, (5, 9), face);
            assert_eq!(clouds::unpack(marked), clouds::unpack(face));
            let here = clouds::pack(0, 0, clouds::EAST, clouds::INSIDE);
            assert_eq!(open_corners(&pattern, (5 + x, 9 + z), here), marked ^ face);
        }
    }
}
