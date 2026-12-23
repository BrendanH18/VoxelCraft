//! Pointer-driven inventory views. The player's orthographic view is
//! rendered by `render::portrait` with the same pose, textures, armour
//! and held stacks as the world. The mount uses the mob mesh below.
//! Reference: Java 26.4 InventoryScreen and CreativeModeInventoryScreen
//! delegate to EntityPortraitWidget.extractEntityInInventoryFollowsMouse.
//! GuiEntityRenderer translates the feet, then applies the mouse rotation.

use glam::Vec3;

use crate::entity::model::PlayerAppearance;
use crate::render::portrait::{Pose, Request, Stance};
use crate::render::ui::{PORTRAIT, SOLID, Ui, WHITE};

impl super::Game {
    /// A newly selected stack must already be in the preview during
    /// the first-person hand's lowering animation.
    pub(super) fn inventory_appearance(&self) -> PlayerAppearance {
        let inv = &self.session.inventory;
        let held = inv.get(self.body.actions.selected);
        let hand = self.hand.selected(held.map(|s| s.item), inv.offhand);
        let dial = self.dial_of(&self.session.player);
        let look = hand.appearance(&self.session.vitals, 0., 1., inv.armor, held, inv.offhand);
        Self::stamp_look(
            dial,
            PlayerAppearance {
                model_parts: self.settings.model_parts,
                left_handed: self.settings.left_handed,
                shoulders: self.session.shoulders.variants,
                skin: self.skins.local_ref,
                off_icon: inv.offhand.and_then(|s| s.item.dial_layer(dial)).or(look.off_icon),
                view: Vec3::NEG_Z,
                // EntityPortraitWidget clears outline and ground shadows.
                glowing: false,
                outline: None,
                ..look
            },
        )
    }
}

/// Java's angles for a pointer at `mouse` over the box `(x0, y0, x1, y1)`:
/// (body yaw, head yaw relative to it, head pitch up, figure tilt), radians.
fn angles((x0, y0, x1, y1): (f32, f32, f32, f32), mouse: (f32, f32), eye_offset: f32) -> (f32, f32, f32, f32) {
    let x = ((x0 + x1) / 2.0 - mouse.0) / 40.0;
    let y = ((y0 + y1) / 2.0 + eye_offset - mouse.1) / 40.0;
    let (yaw, pitch) = (x.atan() * 20f32.to_radians(), y.atan() * 20f32.to_radians());
    (yaw, yaw, pitch, pitch)
}

/// Reserve a single quad in the normal UI order. Clip in the dedicated
/// render target so even a tall hat or a large item stays inside its box.
pub(super) fn player(
    ui: &mut Ui,
    bounds: (f32, f32, f32, f32),
    size: f32,
    offset_y: f32,
    mouse: (f32, f32),
    appearance: PlayerAppearance,
    stance: Stance,
) {
    let offset = (stance.pose.height() as f32 * 0.5 + offset_y - stance.pose.eye_height() as f32) * size;
    let (yaw, head_yaw, pitch, tilt) = angles(bounds, mouse, offset);
    debug_assert!(ui.portrait.is_none(), "only one active inventory per view");
    let (x0, y0, x1, y1) = bounds;
    let width = x1 - x0;
    let height = y1 - y0;
    if width <= 0. || height <= 0. {
        return;
    }
    ui.portrait = Some(Request {
        first: ui.verts.len() as u32,
        pose: Pose {
            dimensions: [width, height].map(|n| (n * ui.scale).round().clamp(1., 1024.) as u32),
            scale: [size / width, size / height],
            offset_y,
            yaw,
            head_yaw,
            pitch: if stance.fall_flying { 0. } else { pitch },
            tilt,
            appearance,
            stance,
        },
    });
    ui.quad([[x0, y0], [x1, y0], [x1, y1], [x0, y1]], [[0., 0.], [1., 0.], [1., 1.], [0., 1.]], PORTRAIT, WHITE);
}

/// `entity.wgsl`'s `hash2`: the per-texel brightness noise of mob boxes.
fn hash2(x: f32, y: f32) -> f32 {
    let fract = |v: f32| v - v.floor();
    let (qx, qy) = (fract(x * 123.34), fract(y * 456.21));
    let d = qx * (qx + 45.32) + qy * (qy + 45.32);
    fract((qx + d) * (qy + d))
}

/// sRGB to linear and back, as the entity shader's `pow(c, 2.2)`.
fn linear(c: f32) -> f32 {
    c.max(0.0).powf(2.2)
}
fn gamma(c: f32) -> f32 {
    c.max(0.0).powf(1.0 / 2.2).min(1.0)
}

/// v1.0 gap Track 3b: `extractEntityInInventoryFollowsMouse` for a mob
/// (the mount screens' `size` 17 and `offsetY` 0.25): the mob's model as
/// the world draws it (`entity::model::build`, its boxes and equipment),
/// turned to face the viewer, then by the pointer as the player is.
/// v1.0 gap Track 2c: drawn textured as the player preview is, one quad per
/// model pixel: the box colour with the entity shader's per-texel noise
/// (`hash2` of the texel, scaled by the vertex's noise strength) or its
/// material pattern (material 6: the pattern's grey, neutral at linear
/// 0.5), lit by face. The world's sky and block light aren't applied (the
/// screen lights it evenly, as Java's GUI lighting does).
#[allow(clippy::too_many_arguments)]
pub(super) fn mob(
    ui: &mut Ui,
    m: &crate::entity::Mob,
    bounds: (f32, f32, f32, f32),
    size: f32,
    offset_y: f32,
    mouse: (f32, f32),
) {
    use crate::entity::model::{EntityMesh, build};
    let (x0, y0, x1, y1) = bounds;
    let height = m.shape().height as f32;
    let offset = (height * 0.5 + offset_y - (m.eye_position().y - m.pos.y) as f32) * size;
    let (yaw, _, _, tilt) = angles(bounds, mouse, offset);
    let centre_x = (x0 + x1) / 2.0;
    let feet_y = (y0 + y1) / 2.0 + (height / 2.0 + offset_y) * size;
    // Vertices come relative to the mob's feet, in blocks.
    let mut mesh = EntityMesh::flat();
    let forward = glam::Vec3::new(m.yaw.cos(), 0.0, m.yaw.sin());
    // v1.0 gap Track 7b: the mob animates on its own clock (`tickCount`).
    build(std::slice::from_ref(m), m.pos, forward, 64.0, 1.0, &mut mesh);
    // Its front toward the viewer (+z), then the pointer's turn and tilt
    // about its feet.
    let face = glam::Quat::from_rotation_arc(forward, Vec3::Z);
    let turn_y = |p: Vec3, a: f32| Vec3::new(p.x * a.cos() - p.z * a.sin(), p.y, p.x * a.sin() + p.z * a.cos());
    let turn_x = |p: Vec3, a: f32| Vec3::new(p.x, p.y * a.cos() + p.z * a.sin(), -p.y * a.sin() + p.z * a.cos());
    let place = |p: Vec3| turn_x(turn_y(face * p, yaw), tilt);
    let mut tris: Vec<(f32, usize)> = Vec::with_capacity(mesh.len() / 3);
    let chunks = mesh.as_chunks::<3>().0;
    for (i, t) in chunks.iter().enumerate() {
        // Every triangle, far to near: the boxes are convex, so the nearer
        // faces cover the far ones.
        let z = t.iter().map(|v| place(Vec3::from(v.pos)).z).sum::<f32>() / 3.0;
        tris.push((z, i));
    }
    tris.sort_by(|a, b| a.0.total_cmp(&b.0));
    let screen = |p: Vec3| [centre_x + p.x * size, feet_y - p.y * size];
    for (_, i) in tris {
        let t = &chunks[i];
        let shade = f32::from(t[0].light[1]) / 255.0;
        let [r, g, b, noise] = t[0].color;
        let base = [r, g, b].map(|c| linear(f32::from(c) / 255.0));
        let strength = f32::from(noise) / 255.0;
        let pattern = (t[0].torch[1] == crate::entity::model::PATTERN_MATERIAL)
            .then(|| u16::from_le_bytes([t[0].torch[2], t[0].torch[3]]));
        // v1.2 Track 10: a textured box's triangles carry atlas texels.
        let skinned = t[0].torch[1] == crate::entity::model::skins::SKIN_MATERIAL;
        let colour_at = |tx: f32, ty: f32| -> [f32; 4] {
            let lit = if skinned {
                use crate::entity::model::skins;
                let px = skins::atlas_texel(skins::wrap_texel(tx as i32, t[0].torch), ty as i32);
                if px[3] < 26 {
                    return [0.0; 4];
                }
                std::array::from_fn::<f32, 3, _>(|i| linear(f32::from(px[i]) / 255.0) * base[i])
            } else if let Some(layer) = pattern {
                let px = crate::render::textures::mob_pattern_pixel(
                    layer,
                    tx.rem_euclid(16.0) as usize,
                    ty.rem_euclid(16.0) as usize,
                );
                let grey = linear(f32::from(px[0]) / 255.0) * 2.0;
                base.map(|c| c * grey)
            } else {
                let n = hash2(tx + 0.5, ty + 0.5) - 0.5;
                base.map(|c| c * (1.0 + n * strength))
            };
            let [r, g, b] = lit.map(|c| gamma(c) * shade);
            [r, g, b, 1.0]
        };
        // The affine map from the face's texel coordinates to the model.
        let p = t.map(|v| Vec3::from(v.pos));
        let uv = t.map(|v| glam::Vec2::from(v.uv));
        let (e1, e2, f1, f2) = (p[1] - p[0], p[2] - p[0], uv[1] - uv[0], uv[2] - uv[0]);
        let det = f1.x * f2.y - f1.y * f2.x;
        if det.abs() < 1e-6 {
            // No texel grid on this face: draw it whole in its colour.
            let c = p.map(|q| screen(place(q)));
            ui.quad([c[0], c[1], c[2], c[2]], [[0.0; 2]; 4], SOLID, colour_at(uv[0].x.floor(), uv[0].y.floor()));
            continue;
        }
        let du = (e1 * f2.y - e2 * f1.y) / det;
        let dv = (e2 * f1.x - e1 * f2.x) / det;
        let at = |u: f32, v: f32| screen(place(p[0] + du * (u - uv[0].x) + dv * (v - uv[0].y)));
        let lo = uv[0].min(uv[1]).min(uv[2]).floor();
        let hi = uv[0].max(uv[1]).max(uv[2]).ceil();
        // Barycentric test on each texel's centre, so the two triangles of
        // a face share its texels without drawing one twice.
        let inside = |q: glam::Vec2| {
            let d = q - uv[0];
            let s = (d.x * f2.y - d.y * f2.x) / det;
            let r = (f1.x * d.y - f1.y * d.x) / det;
            s >= -1e-4 && r >= -1e-4 && s + r <= 1.0 + 1e-4
        };
        let mut ty = lo.y;
        while ty < hi.y {
            let mut tx = lo.x;
            while tx < hi.x {
                if inside(glam::Vec2::new(tx + 0.5, ty + 0.5)) {
                    let quad = [at(tx, ty), at(tx + 1.0, ty), at(tx + 1.0, ty + 1.0), at(tx, ty + 1.0)];
                    let colour = colour_at(tx, ty);
                    if colour[3] > 0.0 {
                        ui.quad(quad, [[0.0; 2]; 4], SOLID, colour);
                    }
                }
                tx += 1.0;
            }
            ty += 1.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_player_turns_toward_the_pointer() {
        let bounds = (26.0, 8.0, 75.0, 78.0);
        // Pointer at the height of the eyes: straight ahead.
        assert_eq!(angles(bounds, (50.5, 23.0), -20.), (0.0, 0.0, 0.0, 0.0));
        // Left of and above the centre: turns left (positive) and looks up.
        let (yaw, head, pitch, _) = angles(bounds, (10.5, -17.0), -20.);
        assert!((yaw - 1f32.atan() * 20f32.to_radians()).abs() < 1e-6);
        assert_eq!(head, yaw);
        assert!(pitch > 0.0);
        // Far away the turn approaches 20 x 90 degrees' worth of atan: 31.4 degrees.
        let (far, ..) = angles(bounds, (-10_000.0, 23.0), -20.);
        assert!(far.to_degrees() < 31.5 && far.to_degrees() > 31.0);
    }

    #[test]
    fn the_portrait_costs_one_quad_and_respects_each_gui_scale() {
        for scale in [1., 2., 3., 4., 8.] {
            let mut ui = Ui::with_scale(3200., 2400., scale);
            ui.rect(5., 5., 3., 3., WHITE);
            player(&mut ui, (26., 8., 75., 78.), 30., 0.0625, (0., 0.), PlayerAppearance::default(), Stance::default());
            let request = ui.portrait.unwrap();
            assert_eq!(request.first, 6);
            assert_eq!(request.pose.dimensions, [49 * scale as u32, 70 * scale as u32]);
            assert_eq!(ui.verts.len(), 12);
            assert!(ui.verts[6..].iter().all(|v| v.layer == PORTRAIT));
        }
    }

    /// v1.0 gap Track 2c: the mount preview is drawn a model pixel at a
    /// time (many more quads than the model has triangles), with the face
    /// noise varying the colour across a face, inside the screen's box.
    #[test]
    fn the_mount_preview_is_textured_per_model_pixel() {
        use crate::entity::{Mob, MobKind};
        let m = Mob::new(MobKind::Horse, glam::DVec3::new(0.5, 64.0, 0.5), 0.0);
        let mut mesh = crate::entity::model::EntityMesh::flat();
        let forward = glam::Vec3::new(m.yaw.cos(), 0.0, m.yaw.sin());
        crate::entity::model::build(std::slice::from_ref(&m), m.pos, forward, 64.0, 1.0, &mut mesh);
        let triangles = mesh.len() / 3;
        let mut ui = Ui::with_scale(400.0, 300.0, 1.0);
        mob(&mut ui, &m, (26.0, 18.0, 78.0, 70.0), 17.0, 0.25, (52.0, 44.0));
        let quads = ui.verts.len() / 6;
        assert!(quads > triangles * 2, "{quads} quads for {triangles} triangles");
        let colours: std::collections::HashSet<[u32; 3]> = ui
            .verts
            .iter()
            .map(|v| v.color[..3].iter().map(|c| c.to_bits()).collect::<Vec<_>>().try_into().unwrap())
            .collect();
        assert!(colours.len() > 40, "textured, not flat: {} colours", colours.len());
        for v in &ui.verts {
            let (x, y) = ((v.pos[0] + 1.0) / 2.0 * 400.0, (1.0 - v.pos[1]) / 2.0 * 300.0);
            assert!((0.0..=110.0).contains(&x) && (0.0..=100.0).contains(&y), "{x} {y}");
        }
    }

    // The rendered geometry, skin layer and equipment have their own
    // tests in render::portrait.
    #[test]
    fn the_preview_draws_inside_a_reasonable_area() {
        let mut ui = Ui::with_scale(400.0, 300.0, 1.0);
        player(
            &mut ui,
            (26.0, 8.0, 75.0, 78.0),
            30.0,
            0.0625,
            (50.5, 43.0),
            PlayerAppearance::default(),
            Stance::default(),
        );
        assert!(!ui.verts.is_empty());
        // Every vertex lands within a few pixels of Java's box.
        for v in &ui.verts {
            let (x, y) = ((v.pos[0] + 1.0) / 2.0 * 400.0, (1.0 - v.pos[1]) / 2.0 * 300.0);
            assert!((25.999..=75.001).contains(&x) && (7.999..=78.001).contains(&y), "{x} {y}");
        }
    }
}
