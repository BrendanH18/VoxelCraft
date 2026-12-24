//! The fishing line (`FishingHookRenderer`): from the hook up to the tip of
//! the rod its angler holds, sagging a little, black, as wide as Java's
//! window line.

use glam::{DVec3, Vec3};

use super::super::{EntityMesh, EntityVertex, PlayerPose};
use crate::entity::draw_distance::DrawDistance;
use crate::inventory::Stack;
use crate::item::Item;
use crate::player::Player;

/// Who holds the rod a line runs to.
#[derive(Clone, Copy)]
pub struct Angler<'a> {
    pub player: &'a Player,
    /// Where its feet are drawn.
    pub feet: DVec3,
    /// What the main hand holds: with a rod there the line runs to the main
    /// arm's side, else to the other's (`FishingHookRenderer.getHoldingArm`).
    pub main: Option<Stack>,
    pub left_handed: bool,
    /// `Player.getAttackAnim`.
    pub swing: f32,
}

/// The view's own player in first person, whose rod is held before the
/// camera: `Camera.getNearPlane` of the Field of View option.
#[derive(Clone, Copy)]
pub struct InHand {
    pub eye: DVec3,
    pub forward: Vec3,
    /// The option, in degrees, and the window's width over its height.
    pub fov: f32,
    pub aspect: f32,
}

/// `Camera.PROJECTION_Z_NEAR`.
const NEAR: f32 = 0.05;

impl Angler<'_> {
    /// 1 where the rod is on the right, else -1.
    fn side(&self) -> f32 {
        let main = self.main.is_some_and(|s| s.item == Item::FISHING_ROD);
        if main == self.left_handed { -1.0 } else { 1.0 }
    }

    /// `FishingHookRenderer.getPlayerHandPos`: where the line is tied, for
    /// one seen from outside or (`in_hand`) through its own eyes.
    pub fn rod_tip(&self, in_hand: Option<&InHand>) -> DVec3 {
        let side = self.side();
        if let Some(v) = in_hand {
            let swing = (self.swing.max(0.0).sqrt() * std::f32::consts::PI).sin();
            return v.eye + swung(near_plane(v, side * 0.525, -0.1) * (960.0 / v.fov), swing).as_dvec3();
        }
        // `yBodyRot`.
        let (sin, cos) = f64::from(self.player.animation.body_yaw).sin_cos();
        let front = DVec3::new(cos, 0.0, sin);
        let right = front.cross(DVec3::Y);
        let scale = f64::from(self.player.scale());
        let crouch = if self.player.pose == PlayerPose::Crouching { -0.1875 } else { 0.0 };
        let eye = self.feet + (self.player.eye() - self.player.pos);
        eye + right * (f64::from(side) * 0.35 * scale) + front * (0.8 * scale) + DVec3::Y * (crouch - 0.45 * scale)
    }
}

/// `Camera.NearPlane.getPointOnPlane`: `x` and `y` run from -1 to 1 across
/// the window.
fn near_plane(v: &InHand, x: f32, y: f32) -> Vec3 {
    let forward = v.forward.normalize_or(Vec3::NEG_Z);
    let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
    let up = right.cross(forward);
    let height = (v.fov.to_radians() * 0.5).tan() * NEAR;
    forward * NEAR + up * (height * y) + right * (height * v.aspect * x)
}

/// `Vec3.yRot(swing * 0.5).xRot(-swing * 0.7)`, about the world's axes.
fn swung(v: Vec3, swing: f32) -> Vec3 {
    let (sin, cos) = (swing * 0.5).sin_cos();
    let v = Vec3::new(v.x * cos + v.z * sin, v.y, v.z * cos - v.x * sin);
    let (sin, cos) = (-swing * 0.7).sin_cos();
    Vec3::new(v.x, v.y * cos + v.z * sin, v.z * cos - v.y * sin)
}

/// How the view turns a pixel into a width: its vertical field of view, its
/// height and the whole window's width, in pixels.
#[derive(Clone, Copy)]
pub struct Lens {
    pub forward: Vec3,
    pub fov_y: f32,
    pub height: f32,
    pub window: f32,
}

/// `Window.getAppropriateLineWidth`, in pixels.
fn pixels(window: f32) -> f32 {
    (window / 1920.0 * 2.5).max(2.5)
}

/// Whether a line is drawn to a hook at `hook`: it is a part of the hook's
/// drawing, so as far as Java draws that. No box is looked for in the view
/// (`FishingHookRenderer.affectedByCulling`), and the fog that hides the
/// hook needn't hide the whole line.
pub fn in_range(hook: DVec3, camera: DVec3, view: &DrawDistance) -> bool {
    super::HOOK.in_range(view, hook, hook - camera)
}

/// Pieces of one line (`FishingHookRenderer.submit`).
const PIECES: usize = 16;

/// The point `t` of the way from the hook (camera-relative) to the hand.
fn point(hook: Vec3, hand: Vec3, t: f32) -> Vec3 {
    let d = hand - (hook + Vec3::Y * 0.25);
    hook + Vec3::new(d.x * t, d.y * (t * t + t) * 0.5 + 0.25, d.z * t)
}

/// The lines from each `hook` to its `hand`, relative to the camera, as
/// strips that face it.
pub fn build(lines: &[(DVec3, DVec3)], camera: DVec3, lens: &Lens, out: &mut EntityMesh) {
    let forward = lens.forward.normalize_or(Vec3::NEG_Z);
    // Blocks a pixel covers, a block away; half the line's width of them.
    let half = pixels(lens.window) * 0.5 * 2.0 * (lens.fov_y * 0.5).tan() / lens.height.max(1.0);
    for &(hook, hand) in lines {
        let (hook, hand) = ((hook - camera).as_vec3(), (hand - camera).as_vec3());
        // `LineSetup.VIEW_SCALE`: a hair toward the camera.
        let points: [Vec3; PIECES + 1] =
            std::array::from_fn(|i| point(hook, hand, i as f32 / PIECES as f32) * (1.0 - 1.0 / 256.0));
        for pair in points.windows(2) {
            let Some([a, b]) = before(pair[0], pair[1], forward) else { continue };
            // Across the line as the camera sees it.
            let across = (b - a).cross(-(a + b)).normalize_or_zero();
            let (wa, wb) = (across * half * a.dot(forward), across * half * b.dot(forward));
            for p in [a - wa, a + wa, b + wb, a - wa, b + wb, b - wb] {
                out.verts.push(EntityVertex {
                    pos: p.to_array(),
                    uv: [0.0; 2],
                    color: [0; 4],
                    // Black takes no light; marked lit, it takes no
                    // highlight either.
                    light: [255, 255, 0, 255],
                    torch: [0; 4],
                });
            }
        }
    }
}

/// The part of `a` to `b` in front of the camera's near plane.
fn before(a: Vec3, b: Vec3, forward: Vec3) -> Option<[Vec3; 2]> {
    let (da, db) = (a.dot(forward) - NEAR, b.dot(forward) - NEAR);
    match (da >= 0.0, db >= 0.0) {
        (true, true) => Some([a, b]),
        (false, false) => None,
        (true, false) => Some([a, a + (b - a) * (da / (da - db))]),
        (false, true) => Some([a + (b - a) * (da / (da - db)), b]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn angler(player: &Player, main: Option<Item>) -> Angler<'_> {
        let main = main.map(|i| Stack::new(i, 1));
        Angler { player, feet: player.pos, main, left_handed: false, swing: 0.0 }
    }

    fn near(a: DVec3, b: DVec3) {
        assert!((a - b).length() < 1e-5, "{a} {b}");
    }

    /// `getPlayerHandPos` from outside: beside and before the body, not the
    /// head, on the side of the hand with the rod.
    #[test]
    fn the_line_starts_beside_whoever_holds_the_rod() {
        let mut p = Player::new(DVec3::new(10.0, 64.0, -3.0));
        // Facing east, looking elsewhere.
        (p.animation.body_yaw, p.yaw, p.pitch) = (0.0, 1.0, 0.7);
        let eye = p.eye();
        let rod = Some(Item::FISHING_ROD);
        near(angler(&p, rod).rod_tip(None), eye + DVec3::new(0.8, -0.45, 0.35));
        near(angler(&p, None).rod_tip(None), eye + DVec3::new(0.8, -0.45, -0.35));
        let lefty = Angler { left_handed: true, ..angler(&p, rod) };
        near(lefty.rod_tip(None), eye + DVec3::new(0.8, -0.45, -0.35));
        // Facing south, crouching.
        p.animation.body_yaw = std::f32::consts::FRAC_PI_2;
        p.pose = PlayerPose::Crouching;
        let eye = p.eye();
        near(angler(&p, rod).rod_tip(None), eye + DVec3::new(-0.35, -0.45 - 0.1875, 0.8));
        // Twice the size: twice as far out.
        p.pose = PlayerPose::Standing;
        p.attrs.scale = Some(2.0);
        let eye = p.eye();
        near(angler(&p, rod).rod_tip(None), eye + DVec3::new(-0.7, -0.9, 1.6));
    }

    /// Through its own eyes: a point on the near plane, 960 / fov times as
    /// far, which a swing turns about the world's axes.
    #[test]
    fn in_first_person_the_line_starts_at_the_rod_in_view() {
        let p = Player::new(DVec3::ZERO);
        let view = InHand { eye: p.eye(), forward: Vec3::NEG_Z, fov: 70.0, aspect: 16.0 / 9.0 };
        let tan = 35f64.to_radians().tan() * 0.05;
        let far = 960.0 / 70.0;
        let at = |side: f64| DVec3::new(tan * 16.0 / 9.0 * 0.525 * side, tan * -0.1, -0.05) * far;
        let rod = Some(Item::FISHING_ROD);
        near(angler(&p, rod).rod_tip(Some(&view)), view.eye + at(1.0));
        near(angler(&p, None).rod_tip(Some(&view)), view.eye + at(-1.0));
        // Half way through a swing: `sin(sqrt(0.25) * pi)` is 1.
        let swung = Angler { swing: 0.25, ..angler(&p, rod) }.rod_tip(Some(&view));
        let v = at(1.0);
        let (s, c) = 0.5f64.sin_cos();
        let v = DVec3::new(v.x * c + v.z * s, v.y, v.z * c - v.x * s);
        let (s, c) = (-0.7f64).sin_cos();
        near(swung, view.eye + DVec3::new(v.x, v.y * c + v.z * s, v.z * c - v.y * s));
        // Not swinging is a swing of -1 here (`PlayerAppearance::swing`).
        near(Angler { swing: -1.0, ..angler(&p, rod) }.rod_tip(Some(&view)), view.eye + at(1.0));
    }

    /// The line itself: sixteen black pieces from a quarter block over the
    /// hook to the hand, sagging, 2.5 pixels wide up to 1920 across.
    #[test]
    fn the_line_sags_from_the_hook_to_the_hand() {
        let camera = DVec3::new(5.0, 70.0, 5.0);
        let (hook, hand) = (camera + DVec3::new(2.0, -3.0, -12.0), camera + DVec3::new(0.3, -0.2, -0.7));
        let lens = Lens { forward: Vec3::NEG_Z, fov_y: 1.2, height: 720.0, window: 1280.0 };
        let mut out = EntityMesh::default();
        build(&[(hook, hand)], camera, &lens, &mut out);
        assert_eq!(out.len(), PIECES * 6);
        assert!(out.iter().all(|v| v.color == [0; 4] && v.torch[1] == 0));
        let middle = |a: usize, b: usize| (Vec3::from_array(out[a].pos) + Vec3::from_array(out[b].pos)) / 2.0;
        let shrink = 1.0 - 1.0 / 256.0;
        let last = out.len() - 1;
        let start = (hook - camera + DVec3::Y * 0.25).as_vec3() * shrink;
        let end = (hand - camera).as_vec3() * shrink;
        assert!((middle(0, 1) - start).length() < 1e-4 && (middle(last - 1, last) - end).length() < 1e-4);
        // Half way along, three eighths of the way up.
        let half = middle(PIECES / 2 * 6, PIECES / 2 * 6 + 1) / shrink;
        let rise = (hand.y - hook.y - 0.25) as f32;
        assert!((half.y - (start / shrink).y - rise * 0.375).abs() < 1e-4, "{half}");
        // Each end as wide on the screen, and every piece facing the eye.
        let wide = |a: usize| (Vec3::from_array(out[a].pos) - Vec3::from_array(out[a + 1].pos)).length();
        let pixel = |far: f32| 2.0 * far * (lens.fov_y / 2.0).tan() / lens.height;
        assert!((wide(0) - 2.5 * pixel(-start.z)).abs() < 1e-4);
        assert!((wide(last - 1) - 2.5 * pixel(-end.z)).abs() < 1e-4);
        for t in out.chunks(3) {
            let [a, b, c] = [0, 1, 2].map(|i| Vec3::from_array(t[i].pos));
            assert!((b - a).cross(c - a).dot(a) < 0.0, "drawn from the eye's side");
        }
        assert_eq!((pixels(1280.0), pixels(3840.0)), (2.5, 5.0));
    }

    /// A line past the camera is cut at the near plane, and one behind it
    /// isn't drawn.
    #[test]
    fn a_line_behind_the_camera_is_cut() {
        let lens = Lens { forward: Vec3::NEG_Z, fov_y: 1.2, height: 720.0, window: 1280.0 };
        let draw = |hook: DVec3, hand: DVec3| {
            let mut out = EntityMesh::default();
            build(&[(hook, hand)], DVec3::ZERO, &lens, &mut out);
            assert!(out.iter().all(|v| v.pos[2] <= -NEAR * 0.9), "in front");
            out.len()
        };
        let across = draw(DVec3::new(1.0, -1.0, -8.0), DVec3::new(-1.0, -0.5, 8.0));
        assert!((6..PIECES * 6).contains(&across));
        assert_eq!(draw(DVec3::new(1.0, -1.0, 8.0), DVec3::new(1.0, -1.0, 3.0)), 0);
    }
}
