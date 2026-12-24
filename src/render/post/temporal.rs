//! Temporal smoothing (`temporalSmoothing`, round 2, T1) and Render Scale.
//!
//! Render Scale draws the world's HDR images at a share of the view's size
//! ([`drawn`]). This stage, after Edge Smoothing's place in the order,
//! brings them back to the view's full size before depth of field, motion
//! blur and the hands.
//!
//! With temporal smoothing on, every world pass of the view is drawn with a
//! sub-pixel jitter (Halton 2, 3) on its projection, and the stage keeps a
//! history per view at the full size. `fs_resolve` reprojects it by the
//! opaque depth with `Globals::prev_view_proj`, clips it to this frame's
//! 3 × 3 in YCoCg, drops it where the depth shows something else was there,
//! and blends this frame in. `fs_sharpen` then gives texel edges back the
//! crispness the blend takes. Edge Smoothing's filter is skipped meanwhile.
//! Without temporal smoothing and below 100 %, `fs_upscale` does the upscale
//! from this frame alone.
//!
//! [`Renderer::temporal_inputs`] fills the uniforms: the jitter, last
//! frame's view-projection and the drawn size, for motion blur too.

use std::time::Instant;

use glam::{DVec3, Mat4, Vec3, Vec4};

use super::super::{EXTRA_TEMPORAL, FrameParams, Globals, Quality, Renderer, Viewport, view};
use super::{FORMAT, Input, Kit, Layout, Phase, Recording, Stage};
use crate::world::terrain::Dimension;

pub(super) const WGSL: &str = view_shader!("passes", "scene", "fullscreen", "temporal");
/// The resolve or the upscale, then the sharpening.
pub(super) const PASSES: u32 = 2;

/// T1's inputs: temporal smoothing, Render Scale and motion blur. The app
/// fills them in `app/look.rs` (`FrameParams::look.temporal`).
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    /// A menu pauses the game: the camera holds still, so nothing blurs.
    pub paused: bool,
}

/// Fills this track's two `Globals::extra` slots from its inputs, for an
/// Enhanced view (`post::inputs`). They start at zero here, and
/// [`Renderer::temporal_inputs`] fills them from the view's last frame.
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    let Inputs { paused: _ } = &p.look.temporal;
    *globals.extra_slots(EXTRA_TEMPORAL) = [[0.0; 4]; 2];
}

/// The size the world's HDR images are drawn at: Render Scale's share of
/// the view, at least a pixel each way. 100 % is the view itself.
pub(super) fn drawn(scale: f32, [width, height]: [u32; 2]) -> [u32; 2] {
    if scale >= 1.0 {
        return [width, height];
    }
    let scale = scale.max(0.5);
    [width, height].map(|n| ((n as f32 * scale).round() as u32).clamp(1, n.max(1)))
}

/// An Enhanced view's rectangle in its own HDR image, from 0, 0.
pub(in super::super) fn drawn_viewport(p: &FrameParams, vp: Viewport) -> Viewport {
    let [width, height] = drawn(p.render_scale, [vp.width, vp.height]);
    Viewport { x: 0, y: 0, width, height }
}

/// A camera that moved farther than this in one frame was cut to: a
/// teleport or a respawn. The history starts over.
const CUT: f64 = 16.0;

/// The jitter's cycle. A drawn pixel covers about `across` pixels of the
/// view each way, and each of those needs the whole cycle. High keeps
/// Medium's 8: against its longer history a cycle of 16 left still edges
/// changing more from frame to frame.
fn phases(scale: f32) -> u32 {
    8 * across(scale).pow(2)
}

/// About how many pixels of the view a drawn pixel covers each way.
fn across(scale: f32) -> u32 {
    (1.0 / scale.max(0.5)).round() as u32
}

/// view.rs's near plane: reversed depth is `NEAR` over the distance.
const NEAR: f32 = 0.05;

/// The radical inverse of `index` in `base`, 0 to 1.
fn halton(mut index: u32, base: u32) -> f32 {
    let (mut part, mut sum) = (1.0, 0.0);
    while index > 0 {
        part /= base as f32;
        sum += part * (index % base) as f32;
        index /= base;
    }
    sum
}

/// Frame `frame`'s offset of the sample in its drawn pixel, -0.5 to 0.5
/// each way, y down. The first position of the sequence (0, 0) is skipped.
fn jitter(frame: u32, phases: u32) -> [f32; 2] {
    let i = frame % phases + 1;
    [halton(i, 2) - 0.5, halton(i, 3) - 0.5]
}

/// How many frames the history may hold, standing still and moving; how
/// strongly the result is sharpened.
fn weights(level: Quality, scale: f32) -> [f32; 3] {
    let [still, moving] = if level == Quality::High { [32.0, 12.0] } else { [24.0, 8.0] };
    [still, moving, 0.35 + 0.6 * (1.0 - scale)]
}

/// How strongly `fs_upscale` sharpens without temporal smoothing.
fn upscale_sharpness(scale: f32) -> f32 {
    0.25 + 0.5 * (1.0 - scale)
}

/// Motion blur's longest streak at 1080 lines, in pixels of the view.
fn streak(level: Quality) -> f32 {
    if level == Quality::High { 32.0 } else { 16.0 }
}

/// The exposure motion blur shows: half a frame at 60 FPS.
const SHUTTER: f32 = 0.5 / 60.0;

/// What a view's last frame left for this one.
#[derive(Clone, Copy)]
struct Past {
    serial: u64,
    /// Its view-projection without the jitter, relative to its camera.
    matrix: Mat4,
    camera: DVec3,
    dimension: Dimension,
    sizes: [[u32; 2]; 2],
    when: Instant,
}

/// One view's images at its full size, made as needed.
struct Images {
    full: [u32; 2],
    drawn: [u32; 2],
    /// The image the rest of the frame draws into.
    output: wgpu::TextureView,
    /// The hands' depth below 100 %, the size of `output`.
    hands: Option<wgpu::TextureView>,
    /// Temporal smoothing's two histories, the newest at `newest`, and the
    /// opaque depth they were drawn with.
    history: Option<([wgpu::TextureView; 2], wgpu::TextureView)>,
    newest: usize,
}

#[derive(Default)]
struct View {
    past: Option<Past>,
    images: Option<Images>,
    /// The frame that last wrote the history.
    written: Option<u64>,
    /// This frame's serial, from [`View::frame`].
    serial: u64,
    /// Whether this frame is jittered and blended over the frames.
    smoothing: bool,
    /// Frames since the history started, for the jitter.
    frame: u32,
    /// Whether motion blur has anything to do this frame.
    moving: bool,
}

pub(super) struct Temporal {
    resolve: Layout,
    pipelines: Option<[wgpu::RenderPipeline; 3]>,
    views: Vec<View>,
}

impl Temporal {
    pub fn new(kit: &Kit) -> Self {
        Self { resolve: kit.layout("temporal history", &[Input::Depth]), pipelines: None, views: Vec::new() }
    }

    /// Drop the view-sized images and what the views remember, and keep the
    /// pipelines.
    pub fn release(&mut self, closed: super::ClosedViews) {
        closed.release(&mut self.views);
    }

    /// Whether motion blur has anything to do in `slot`'s view this frame.
    pub fn moving(&self, slot: usize) -> bool {
        self.views.get(slot).is_some_and(|v| v.moving)
    }

    fn view(&mut self, slot: usize) -> &mut View {
        if self.views.len() <= slot {
            self.views.resize_with(slot + 1, View::default);
        }
        &mut self.views[slot]
    }
}

impl View {
    /// This frame's uniforms for an Enhanced view, before anything draws:
    /// the jitter, last frame's view-projection, the drawn size and the
    /// extra slots. With every T1 effect off and Render Scale at 100 % only
    /// `prev_view_proj` and the extra slots change, which nothing reads.
    fn frame(&mut self, serial: u64, p: &FrameParams, camera: &view::Camera, vp: Viewport, globals: &mut Globals) {
        let e = p.effects;
        let full = [vp.width, vp.height];
        let drawn = drawn(p.render_scale, full);
        let scale = drawn[1] as f32 / full[1].max(1) as f32;
        let sizes = [full, drawn];
        let now = Instant::now();
        let matrix = camera.matrix;
        // The slot can change worlds without changing its dimension,
        // size or pose. Honour the same cut as the camera shaders.
        let past = self.past.filter(|past| {
            globals.look[3] <= 0.5
                && past.serial + 1 == serial
                && past.dimension == p.dimension
                && past.sizes == sizes
                && past.camera.distance(p.camera) < CUT
        });
        // A point `rel` from this frame's camera was `rel + moved` from the
        // last frame's.
        let previous =
            past.map_or(matrix, |past| past.matrix * Mat4::from_translation((p.camera - past.camera).as_vec3()));
        globals.prev_view_proj = previous.to_cols_array_2d();

        let smoothing = e.temporal != Quality::Off && p.blur == 0;
        self.smoothing = smoothing;
        let keep = smoothing && past.is_some() && self.written.is_some_and(|w| w + 1 == serial);
        if !keep {
            self.frame = 0;
        }
        self.serial = serial;
        let mut slots = [[0.0; 4]; 2];
        if smoothing {
            let [x, y] = jitter(self.frame, phases(scale));
            self.frame = self.frame.wrapping_add(1);
            // A world point at drawn pixel q shows at q - offset, so the
            // pixel's middle sees what lies `offset` from it.
            let ndc = [-2.0 * x / drawn[0] as f32, 2.0 * y / drawn[1] as f32];
            let jittered = Mat4::from_translation(Vec3::new(ndc[0], ndc[1], 0.0)) * matrix;
            globals.view_proj = jittered.to_cols_array_2d();
            globals.inv_view_proj = jittered.inverse().to_cols_array_2d();
            let [still, moving, sharpness] = weights(e.temporal, scale);
            slots[0] = [ndc[0], ndc[1], f32::from(!keep), sharpness];
            slots[1][..2].copy_from_slice(&[still, moving]);
        } else if drawn != full {
            slots[0][3] = upscale_sharpness(scale);
        }
        if drawn != full {
            globals.screen[2] = drawn[0] as f32;
            globals.screen[3] = drawn[1] as f32;
            globals.effects[3] = 2.0 * (0.5 * p.fov_y).tan() / drawn[1] as f32;
        }

        self.moving = false;
        if e.motion_blur != Quality::Off
            && !p.look.temporal.paused
            && p.blur == 0
            && let Some(past) = past
        {
            let seconds = now.duration_since(past.when).as_secs_f32().max(1e-4);
            let share = (SHUTTER / seconds).min(1.0);
            let longest = streak(e.motion_blur) * full[1] as f32 / 1080.0;
            self.moving = moved(matrix, previous, share, full).min(longest) >= 0.5;
            if self.moving {
                slots[1][2] = share;
                slots[1][3] = longest;
            }
        }
        *globals.extra_slots(EXTRA_TEMPORAL) = slots;
        self.past = Some(Past { serial, matrix, camera: p.camera, dimension: p.dimension, sizes, when: now });
    }
}

impl Temporal {
    /// Brings the view's world to its full size and blends it over the
    /// frames. Returns the image the rest of the frame draws into and the
    /// depth image for the hands: the world's own, if neither is needed.
    pub fn draw(
        &mut self,
        encoder: &mut Recording,
        stage: &Stage<'_>,
        world: &super::Images,
        full: [u32; 2],
    ) -> (wgpu::TextureView, wgpu::TextureView) {
        // The view was prepared by `temporal_inputs` before drawing.
        let v = &mut self.views[stage.slot];
        let (smoothing, drawn) = (v.smoothing, stage.size);
        if !smoothing && drawn == full {
            (v.images, v.written) = (None, None);
            return (world.color.clone(), world.depth.clone());
        }
        let kit = stage.kit;
        let fits = |i: &Images| i.full == full && i.drawn == drawn && i.hands.is_some() == (drawn != full);
        if !v.images.as_ref().is_some_and(fits) {
            v.images = Some(Images {
                full,
                drawn,
                output: kit.image("view, full size", full, FORMAT),
                hands: (drawn != full).then(|| kit.image("hands depth", full, super::super::DEPTH_FORMAT)),
                history: None,
                newest: 0,
            });
            v.written = None;
        }
        let images = v.images.as_mut().unwrap();
        let pipelines = self.pipelines.get_or_insert_with(|| {
            [
                kit.pipeline_in(&self.resolve, "temporal smoothing", WGSL, "fs_resolve", FORMAT, None),
                kit.pipeline("temporal sharpening", WGSL, "fs_sharpen", FORMAT, None),
                kit.pipeline("render scale", WGSL, "fs_upscale", FORMAT, None),
            ]
        });
        let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        if smoothing {
            let (history, past_depth) = images.history.get_or_insert_with(|| {
                (
                    ["temporal history", "temporal history, next"].map(|label| kit.image(label, full, FORMAT)),
                    kit.image("temporal depth", drawn, super::super::DEPTH_FORMAT),
                )
            });
            let (old, new) = (images.newest, 1 - images.newest);
            let group = kit.bind_in(
                &self.resolve,
                stage.color,
                &history[old],
                &[wgpu::BindingResource::TextureView(past_depth)],
            );
            {
                let mut pass = stage.pass(encoder, Phase::Temporal, &history[new], clear);
                pass.set_bind_group(1, &group, &[]);
                pass.set_pipeline(&pipelines[0]);
                pass.draw(0..3, 0..1);
            }
            // The next frame's history starts from this one's opaque depth.
            super::copy(encoder, &world.opaque.1, past_depth);
            let group = kit.bind(&history[new], &history[new]);
            let mut pass = stage.pass(encoder, Phase::Temporal, &images.output, clear);
            pass.set_bind_group(1, &group, &[]);
            pass.set_pipeline(&pipelines[1]);
            pass.draw(0..3, 0..1);
            images.newest = new;
            v.written = Some(v.serial);
        } else {
            images.history = None;
            v.written = None;
            let group = kit.bind(stage.color, stage.color);
            let mut pass = stage.pass(encoder, Phase::Temporal, &images.output, clear);
            pass.set_bind_group(1, &group, &[]);
            pass.set_pipeline(&pipelines[2]);
            pass.draw(0..3, 0..1);
        }
        let hands = images.hands.clone().unwrap_or_else(|| world.depth.clone());
        (images.output.clone(), hands)
    }
}

/// The most pixels of the view a point moved in the `share` of the way from
/// the last frame that the shutter saw, as `motion.wgsl` works it out, of
/// nine points across it, far away and a block and a half off.
fn moved(now: Mat4, before: Mat4, share: f32, [width, height]: [u32; 2]) -> f32 {
    let back = before * now.inverse();
    let half = glam::Vec2::new(width as f32, height as f32) * 0.5;
    let mut most = 0.0f32;
    for depth in [1e-6, NEAR / 1.5] {
        for i in 0..9 {
            let ndc = glam::Vec2::new((i % 3) as f32 - 1.0, (i / 3) as f32 - 1.0) * 0.9;
            let here = Vec4::new(ndc.x, ndc.y, depth, 1.0);
            let open = here.lerp(back * here, share);
            if open.w <= 0.0 {
                return f32::INFINITY;
            }
            let shift = (open.truncate().truncate() / open.w - ndc) * half;
            most = most.max(shift.length());
        }
    }
    most
}

impl Renderer {
    /// T1's part of an Enhanced view's uniforms ([`View::frame`]), after
    /// `post::inputs` and before anything is drawn. `camera` is the view's
    /// own, without the jitter, as the frustum, billboards and the water's
    /// mirror use it.
    pub(in super::super) fn temporal_inputs(
        &mut self,
        slot: usize,
        p: &FrameParams,
        camera: &view::Camera,
        vp: Viewport,
        globals: &mut Globals,
    ) {
        let post =
            self.post.get_or_insert_with(|| super::Post::new(&self.device, self.views.layout(), self.frame_format));
        post.temporal.view(slot).frame(self.frame_serial, p, camera, vp, globals);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "linux")]
    #[test]
    fn a_camera_cut_restarts_the_jitter_and_reprojection_even_in_the_same_level() {
        use bytemuck::Zeroable;

        let vp = Viewport::full((192, 108));
        let mut view = View::default();
        let mut frame = |serial, p: &FrameParams, changed| {
            let mut globals = Globals::zeroed();
            globals.look[3] = f32::from(changed);
            let camera = view::Camera::new(p, vp);
            view.frame(serial, p, &camera, vp, &mut globals);
            // A draw with smoothing on writes this frame's history.
            view.written = Some(serial);
            globals
        };
        let mut p = crate::render::surface_tests::scene();
        p.effects.temporal = Quality::Medium;
        p.effects.motion_blur = Quality::Medium;
        let first = frame(1, &p, true);
        let next = frame(2, &p, false);
        assert_eq!(first.extra[EXTRA_TEMPORAL][2], 1.0);
        assert_eq!(next.extra[EXTRA_TEMPORAL][2], 0.0);
        assert_ne!(next.view_proj, first.view_proj);

        // A LAN reset can replace the world at exactly the same pose.
        let reset = frame(3, &p, true);
        assert_eq!(reset.extra[EXTRA_TEMPORAL], first.extra[EXTRA_TEMPORAL]);
        assert_eq!(reset.view_proj, first.view_proj);
        assert_eq!(frame(4, &p, false).view_proj, next.view_proj);

        // A nearby destination still must not blur from the old camera.
        p.camera.x += 0.5;
        let cut = frame(5, &p, true);
        assert_eq!(cut.prev_view_proj, view::Camera::new(&p, vp).matrix.to_cols_array_2d());
        assert_eq!(&cut.extra[EXTRA_TEMPORAL + 1][2..], &[0.0; 2]);
        p.dimension = Dimension::Nether;
        assert_eq!(frame(6, &p, false).extra[EXTRA_TEMPORAL], first.extra[EXTRA_TEMPORAL]);
    }

    #[test]
    fn render_scale_draws_a_share_of_the_view() {
        assert_eq!(drawn(1.0, [1280, 720]), [1280, 720]);
        assert_eq!(drawn(0.5, [1280, 720]), [640, 360]);
        assert_eq!(drawn(0.75, [1281, 721]), [961, 541]);
        assert_eq!(drawn(0.3, [1280, 720]), [640, 360]);
        assert_eq!(drawn(0.5, [1, 1]), [1, 1]);
    }

    /// Each cycle of the jitter visits every quarter of each pixel of the
    /// view a drawn pixel covers alike, and repeats exactly.
    #[test]
    fn the_jitter_covers_each_pixel_of_the_view() {
        for scale in [1.0, 0.75, 0.5] {
            let n = phases(scale);
            let parts = 2 * across(scale) as usize;
            let mut seen = vec![0; parts * parts];
            for frame in 0..n {
                let [x, y] = jitter(frame, n);
                assert!((-0.5..0.5).contains(&x) && (-0.5..0.5).contains(&y));
                let cell = |v: f32| (((v + 0.5) * parts as f32) as usize).min(parts - 1);
                seen[cell(y) * parts + cell(x)] += 1;
            }
            let (fewest, most) = (*seen.iter().min().unwrap(), *seen.iter().max().unwrap());
            assert!(fewest >= 1, "at {scale}: {seen:?}");
            assert!(most - fewest <= 2, "at {scale}: {seen:?}");
            assert_eq!(jitter(0, n), jitter(n, n));
        }
    }

    /// A still camera reprojects onto itself, and turning moves the picture
    /// by as many pixels as the turn covers.
    #[test]
    fn movement_is_measured_in_pixels_of_the_view() {
        let fov = 70f32.to_radians();
        let proj = glam::camera::rh::proj::directx::perspective_infinite_reverse(fov, 16.0 / 9.0, NEAR);
        let look = |yaw: f32| {
            proj * glam::camera::rh::view::look_to_mat4(Vec3::ZERO, Mat3::from_rotation_y(yaw) * Vec3::NEG_Z, Vec3::Y)
        };
        assert!(moved(look(0.3), look(0.3), 1.0, [1280, 720]) < 1e-3);
        // 0.01 radians at the middle of a view 720 pixels high, and up to
        // about twice that at its sides.
        let middle = 0.01 * 360.0 / (0.5 * fov).tan();
        let pixels = moved(look(0.3), look(0.31), 1.0, [1280, 720]);
        assert!(pixels > middle && pixels < 2.5 * middle, "{pixels} for {middle}");
        // Stepping sideways moves near things more than far ones.
        let step = moved(look(0.0), look(0.0) * Mat4::from_translation(Vec3::X * 0.1), 1.0, [1280, 720]);
        assert!(step > 10.0, "{step}");
        // A slow frame that turned a whole radian: the side of the view was
        // behind the last camera, but the shutter saw only a hundredth of the
        // turn, about as far as a hundredth of a radian.
        let far = moved(look(0.3), look(1.3), 0.01, [1280, 720]);
        assert!(far > 0.8 * middle && far < 3.0 * middle, "{far} for {middle}");
    }

    use glam::Mat3;
}
