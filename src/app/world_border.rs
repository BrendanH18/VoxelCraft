//! v1.7 Track 5 (DEF-03): the world border on screen: its wall
//! (`WorldBorderRenderer`) for each view's camera, and the red warning at
//! the screen's edges as a player nears it (`Hud.extractVignette`).

use glam::DVec3;

use super::Game;
use crate::render::border::BorderVertex;
use crate::render::ui::Ui;

impl Game {
    /// The border wall's vertices for a camera at `camera` this frame,
    /// for `Renderer::set_world_border` (empty when none shows).
    pub(super) fn border_wall(&self, camera: DVec3, partial: f64) -> Vec<BorderVertex> {
        // `getEffectiveRenderDistance() × 16` blocks, and the depth's far
        // plane four times that.
        let distance = f64::from(self.world.render_distance()) * crate::world::chunk::CHUNK_SIZE as f64;
        match self.world.border.wall(camera, distance, distance * 4.0, partial as f32) {
            Some(wall) => {
                let millis = self.started.elapsed().as_millis() as u64;
                crate::render::border::vertices(&wall, camera, crate::world::border::scroll(millis))
            }
            None => Vec::new(),
        }
    }
}

/// `Hud.extractVignette`'s warning: with no vignette of its own (VoxelCraft
/// leaves Java's darkening vignette out), the screen's edges glow red as
/// strongly as the border warns, fading inwards.
pub(super) fn border_warning_overlay(ui: &mut Ui, w: f32, h: f32, strength: f32) {
    if strength <= 0.0 {
        return;
    }
    const RINGS: usize = 12;
    let band = (w.min(h) * 0.18).max(8.0);
    let t = band / RINGS as f32;
    for i in 0..RINGS {
        let inset = i as f32 * t;
        let fade = 1.0 - i as f32 / RINGS as f32;
        let color = [0.75, 0.0, 0.0, strength.clamp(0.0, 1.0) * 0.45 * fade * fade];
        let (x0, x1) = (inset, w - inset);
        let (y0, y1) = (inset, h - inset);
        if x1 <= x0 || y1 <= y0 {
            break;
        }
        ui.rect(x0, y0, x1 - x0, t, color);
        ui.rect(x0, y1 - t, x1 - x0, t, color);
        ui.rect(x0, y0 + t, t, (y1 - y0 - 2.0 * t).max(0.0), color);
        ui.rect(x1 - t, y0 + t, t, (y1 - y0 - 2.0 * t).max(0.0), color);
    }
}
