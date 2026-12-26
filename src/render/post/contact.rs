//! Contact shadows (`contactShadows`, round 2, T8): short, sharp shadows
//! where small things meet surfaces, marched through the opaque depth
//! toward the sun or the moon. Runs after ambient occlusion and coloured
//! shadows (post/tint.rs) and reads each pixel's sun share from an early
//! copy of the opaque colour's alpha (`material_sun`), then multiplies into
//! the HDR image. Needs the sun maps, which decide that share.
//!
//! One pass at full size: 14 steps of one depth read each, from 0.04 to 0.6
//! blocks, plus four reads for the surface's normal, and with coloured
//! shadows on four of the tint map where a step hits. Each step that passes
//! behind something takes a quarter of the light, so a plant's edge that a
//! step meets or misses as the camera moves changes a shadow, not makes it.
//! Pixels with no direct light, the sky and everything past 36 blocks stop
//! after two reads.

use super::super::{EXTRA_SHADOWS, FrameParams, Globals, sun};
use super::{FORMAT, Kit, Phase, Recording, Stage};

/// Both T8 stages' shader: `fs_contact`, and `fs_tint` for post/tint.rs.
pub(super) const WGSL: &str = view_shader!("passes", "scene", "fullscreen", "sun", "materials", "tint", "contact");
/// The passes `draw` records at most, for the GPU timer (`super::PASSES`).
pub(super) const PASSES: u32 = 1;

/// T8's inputs: contact shadows, coloured shadows and moonlight by the
/// moon's phase. The app fills them in
/// `app/look.rs` (`FrameParams::look.shadows`).
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    /// The moon's phase, 0 (full) to 7, as Java counts it from the day:
    /// `day_count.rem_euclid(8)`. Moon shadows follow it
    /// ([`sun::moon_light`]).
    pub moon_phase: u8,
}

/// Fills this track's two `Globals::extra` slots from its inputs, for
/// an Enhanced view (`post::inputs`): x of the first is how brightly the
/// moon lights the world, 0 to 1, and y its phase.
pub(super) fn track_inputs(p: &FrameParams, globals: &mut Globals) {
    *globals.extra_slots(EXTRA_SHADOWS) = slots(&p.look.shadows);
}

fn slots(inputs: &Inputs) -> [[f32; 4]; 2] {
    let phase = inputs.moon_phase % 8;
    [[sun::moon_light(phase), f32::from(phase), 0.0, 0.0], [0.0; 4]]
}

/// Multiplies the colour and keeps the alpha, which holds the material.
pub(super) fn multiply() -> wgpu::BlendState {
    let keep = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::Zero,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    };
    wgpu::BlendState { color: wgpu::BlendComponent { dst_factor: wgpu::BlendFactor::Src, ..keep }, alpha: keep }
}

pub(super) struct Contact {
    /// Made for the first view with sun maps: a device without comparison
    /// samplers has none and couldn't compile sun.wgsl.
    pipeline: Option<wgpu::RenderPipeline>,
    /// Group 1 without coloured shadows: no tint map (tint.wgsl's
    /// `tint_at` gives all the light for a 1 by 1 image).
    none: wgpu::BindGroup,
}

impl Contact {
    pub fn new(kit: &Kit) -> Self {
        let unused = kit.image("no contact shadows", [1, 1], FORMAT);
        Self { pipeline: None, none: kit.bind(&unused, &unused) }
    }

    /// Contact shadows have no per-view images.
    pub fn release(&mut self, _closed: super::ClosedViews) {}

    /// `tint` is the view's tint map in group 1 (`tint::Tint::group`),
    /// while coloured shadows are on.
    pub fn draw(&mut self, encoder: &mut Recording, stage: &Stage<'_>, tint: Option<&wgpu::BindGroup>) {
        let pipeline = self
            .pipeline
            .get_or_insert_with(|| stage.kit.pipeline("contact shadows", WGSL, "fs_contact", FORMAT, Some(multiply())));
        let mut pass = stage.pass(encoder, Phase::Contact, stage.color, wgpu::LoadOp::Load);
        pass.set_bind_group(1, tint.unwrap_or(&self.none), &[]);
        pass.set_pipeline(pipeline);
        pass.draw(0..3, 0..1);
    }
}

#[cfg(test)]
mod tests {
    /// The moon's light and phase reach the shaders in this track's slots.
    #[test]
    fn the_slots_hold_the_moons_light_and_phase() {
        let slots = |moon_phase| super::slots(&super::Inputs { moon_phase });
        assert_eq!(slots(0), [[1.0, 0.0, 0.0, 0.0], [0.0; 4]]);
        assert_eq!(slots(12)[0], [super::sun::moon_light(4), 4.0, 0.0, 0.0]);
        assert!(slots(4)[0][0] < 0.1);
        assert_eq!(super::super::super::look::Look::default().shadows.moon_phase, 0, "a full moon until the app says");
    }
}
