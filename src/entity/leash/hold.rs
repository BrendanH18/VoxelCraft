//! v1.14 Track 19, second review: where a lead's ends are in the frame
//! being drawn, as `EntityRenderer.extractRenderState` works them out: in
//! the hand of the player who leads it, before their own eyes if it is
//! their view, and four ropes from a happy ghast to what it carries.

use std::f64::consts::FRAC_PI_2;

use glam::{DMat3, DVec3};
use serde_json::{Value, json};

use super::{BOAT_ROPE_HOLD, Leash, facing, leash_code, leash_from_code};
use crate::entity::{Entities, Mob, MobKind, PlayerId};
use crate::player::Player;

/// A player as whoever leads something in this view.
#[derive(Clone, Copy, Debug)]
pub struct Roper {
    id: PlayerId,
    hold: DVec3,
    eye: DVec3,
    burning: bool,
}

impl Roper {
    /// `player`, drawn with their feet at `feet`. `own_eyes`: this is their
    /// own view, in first person.
    pub fn new(id: PlayerId, player: &Player, feet: DVec3, left_handed: bool, own_eyes: bool) -> Self {
        let eye = feet + (player.eye() - player.pos);
        let side = if left_handed { 1.0 } else { -1.0 };
        let hold = if own_eyes { eye + before_eyes(player, side) } else { feet + beside_hip(player, side) };
        Self { id, hold, eye, burning: false }
    }

    /// `getBlockLightLevel`: what burns is lit fully.
    pub fn burning(self, burning: bool) -> Self {
        Self { burning, ..self }
    }
}

/// `Vec3.xRot(-xRot)`: ahead tips down with a look down.
fn tipped(v: DVec3, pitch: f32) -> DVec3 {
    DMat3::from_rotation_x(-f64::from(pitch)) * v
}

/// `LocalPlayer.getRopeHoldPosition` in first person, from the eyes: a
/// little ahead and below, on the main hand's side.
fn before_eyes(player: &Player, side: f64) -> DVec3 {
    facing(tipped(DVec3::new(0.39 * side, -0.6, 0.3), player.pitch), f64::from(player.yaw) - FRAC_PI_2)
}

/// `Player.getRopeHoldPosition`, from the feet.
fn beside_hip(player: &Player, side: f64) -> DVec3 {
    let (x, yaw) = (0.22 * side, f64::from(player.animation.body_yaw) - FRAC_PI_2);
    let v = if player.fall_flying || player.spin_attack {
        // Banked the way the body is: between the look and the motion.
        let (look, motion) = (player.forward().as_dvec3(), player.vel);
        let (flat, speed) = (look.x.hypot(look.z), motion.x.hypot(motion.z));
        let bank = if flat > 0.0 && speed > 0.0 {
            let dot = (motion.x * look.x + motion.z * look.z) / (flat * speed);
            let side = motion.x * look.z - motion.z * look.x;
            if side == 0.0 { 0.0 } else { side.signum() * dot.clamp(-1.0, 1.0).acos() }
        } else {
            0.0
        };
        // `Vec3.zRot(-zRot)`.
        tipped(DMat3::from_rotation_z(bank) * DVec3::new(x, -0.11, 0.85), player.pitch)
    } else if player.pose.visually_swimming() {
        tipped(DVec3::new(x, 0.2, -0.15), player.pitch)
    } else {
        let crouching = player.pose == crate::entity::player_pose::PlayerPose::Crouching;
        DVec3::new(x, player.collision_shape().height - 1.0, if crouching { -0.2 } else { 0.07 })
    };
    facing(v, yaw)
}

/// `Leashable.createQuadLeashOffsets`: the corners a rope is tied to on
/// something `width` by `height`, facing `yaw` (Java's, in radians).
fn corners([front, along, across, up]: [f64; 4], width: f64, height: f64, yaw: f64) -> [DVec3; 4] {
    let (across, along, front) = (across * width, along * width, front * width);
    [(-across, along), (-across, -along), (across, -along), (across, along)]
        .map(|(x, z)| facing(DVec3::new(x, up * height, z + front), yaw))
}

/// `getQuadLeashOffsets` of what a happy ghast can carry by four ropes.
fn carried(kind: MobKind) -> Option<[f64; 4]> {
    Some(match kind {
        MobKind::Horse | MobKind::SkeletonHorse => [0.04, 0.52, 0.23, 0.87],
        MobKind::Donkey | MobKind::Mule | MobKind::ZombieHorse => [0.04, 0.41, 0.18, 0.73],
        MobKind::Camel | MobKind::CamelHusk => [0.02, 0.48, 0.25, 0.82],
        MobKind::Sniffer => [-0.01, 0.63, 0.38, 1.15],
        _ => return None,
    })
}
/// `AbstractBoat.getQuadLeashOffsets`.
const BOAT: [f64; 4] = [0.0, 0.64, 0.382, 0.88];
/// `HappyGhast.getQuadLeashHolderOffsets`.
const GHAST: [f64; 4] = [-0.03125, 0.4375, 0.46875, 0.03125];

/// Four ropes, each its two ends in the world.
pub type Quad = [[DVec3; 2]; 4];

/// What holds a lead, where this frame draws it.
#[derive(Clone, Copy)]
struct Held {
    rope: DVec3,
    /// Whose cell lights the far end.
    eye: DVec3,
    burning: bool,
    /// The happy ghast's four corners.
    quad: Option<[DVec3; 4]>,
}

impl Entities {
    fn held_by(&self, leash: Leash, ropers: &[Roper], alpha: f64) -> Option<Held> {
        match leash {
            Leash::Player(id) => {
                let p = ropers.iter().find(|r| r.id == id)?;
                Some(Held { rope: p.hold, eye: p.eye, burning: p.burning, quad: None })
            }
            // The knot stays where it is.
            Leash::Fence(_) => None,
            Leash::Boat(id) => {
                let c = self.minecarts.iter().find(|c| c.id == id && c.kind.boat().is_some())?;
                let feet = c.previous_pos.lerp(c.pos, alpha);
                let (rope, eye) = (feet + DVec3::Y * BOAT_ROPE_HOLD, feet + DVec3::Y * 0.5625);
                Some(Held { rope, eye, burning: false, quad: None })
            }
            Leash::Mob(uid) => {
                let m = self.mobs.iter().find(|m| m.uid == uid)?;
                let feet = m.previous_pos.lerp(m.pos, alpha);
                let eye = m.look_eye() - m.pos;
                let quad = (m.kind == MobKind::HappyGhast).then(|| {
                    let yaw = f64::from(m.render_pose(alpha as f32)[0]) - FRAC_PI_2;
                    corners(GHAST, m.shape().half_width * 2.0, m.shape().height, yaw).map(|c| feet + c)
                });
                Some(Held { rope: feet + eye * 0.7, eye: feet + eye, burning: m.burning, quad })
            }
        }
    }

    /// Puts every lead's far end where its holder is drawn, `alpha` of the
    /// way through the tick, and ties what a happy ghast carries by four.
    /// `light` is the sky and block light of the cell a point is in.
    pub(in crate::entity) fn hold_leads(
        &mut self,
        ropers: &[Roper],
        near: impl Fn(DVec3) -> bool,
        light: impl Fn(DVec3) -> (f32, f32),
        alpha: f64,
    ) {
        let lit = |held: Option<Held>, end: DVec3| {
            let (sky, block) = light(held.map_or(end, |h| h.eye));
            (sky, if held.is_some_and(|h| h.burning) { 1.0 } else { block })
        };
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            let Some(end) = m.leash_pos.filter(|&p| near(p)) else { continue };
            let held = m.leash.and_then(|l| self.held_by(l, ropers, alpha));
            let quad = held.and_then(|h| h.quad).zip(carried(m.kind)).map(|(far, own)| {
                let (feet, shape) = (m.previous_pos.lerp(m.pos, alpha), m.shape());
                let yaw = f64::from(m.render_pose(alpha as f32)[0]) - FRAC_PI_2;
                let own = corners(own, shape.half_width * 2.0, shape.height, yaw);
                std::array::from_fn(|k| [feet + own[k], far[k]])
            });
            self.mobs[i].rope.drawn(held.map(|h| h.rope), quad, lit(held, end));
        }
        for i in 0..self.minecarts.len() {
            let c = &self.minecarts[i];
            let Some(end) = c.leash_pos.filter(|&p| near(p)) else { continue };
            let held = c.leash.and_then(|l| self.held_by(l, ropers, alpha));
            let quad = held.and_then(|h| h.quad).map(|far| {
                let (feet, shape) = (c.previous_pos.lerp(c.pos, alpha), c.shape());
                // As `boats::build` turns it.
                let own = corners(BOAT, shape.half_width * 2.0, shape.height, f64::from(c.yaw) - FRAC_PI_2);
                std::array::from_fn(|k| [feet + own[k], far[k]])
            });
            self.minecarts[i].rope.drawn(held.map(|h| h.rope), quad, lit(held, end));
        }
    }
}

/// A mob's lead in a guest's row, every tick while it has one: where it
/// ends, and at what: a knot, or whose hand or which mob's or boat's ropes
/// (`led_by`), or nothing a guest knows (a wandering trader).
pub(in crate::entity) fn write_lead(m: &Mob, row: &mut Value) {
    let Some(p) = m.leash_pos else { return };
    row["leash"] = json!(p.to_array());
    match m.leash {
        Some(Leash::Fence(_)) => row["knot"] = json!(true),
        Some(l) => row["led_by"] = json!(leash_code(l)),
        None => {}
    }
}

/// Reads [`write_lead`]'s keys; without them there is no lead. Its end
/// moves between the snapshots as the mob does.
pub(in crate::entity) fn apply_lead(m: &mut Mob, row: &Value) {
    let n = |i: usize| row["leash"][i].as_f64().filter(|v| v.is_finite());
    let end = n(0).zip(n(1)).zip(n(2)).map(|((x, y), z)| DVec3::new(x, y, z));
    m.rope.moved(m.leash_pos.filter(|_| end.is_some()), end.unwrap_or_default());
    m.leash_pos = end;
    m.leash = end.and_then(|p| match row["knot"] == true {
        true => Some(Leash::Fence(p.floor().as_ivec3())),
        false => row["led_by"].as_str().and_then(leash_from_code),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::minecart::{CartKind, Minecart};
    use crate::entity::model;
    use crate::entity::player_pose::PlayerPose;

    const FEET: DVec3 = DVec3::new(10.0, 64.0, -3.0);

    /// A player looking south and level, whose right hand is to the west.
    fn player() -> Player {
        let mut p = Player::new(FEET);
        (p.yaw, p.pitch) = (std::f32::consts::FRAC_PI_2, 0.0);
        p.animation.body_yaw = p.yaw;
        p
    }

    fn hold(p: &Player, left_handed: bool, own_eyes: bool) -> DVec3 {
        Roper::new(PlayerId(3), p, p.pos, left_handed, own_eyes).hold - p.pos
    }

    fn close(a: DVec3, b: DVec3) {
        assert!((a - b).length() < 1e-6, "{a} for {b}");
    }

    /// `Player.getRopeHoldPosition` in each pose, and for either main hand.
    #[test]
    fn a_lead_is_held_at_the_hip() {
        let mut p = player();
        close(hold(&p, false, false), DVec3::new(-0.22, PlayerPose::STANDING_HEIGHT - 1.0, 0.07));
        close(hold(&p, true, false), DVec3::new(0.22, PlayerPose::STANDING_HEIGHT - 1.0, 0.07));
        // It turns with the body, not the head.
        p.yaw = 0.0;
        close(hold(&p, false, false), DVec3::new(-0.22, PlayerPose::STANDING_HEIGHT - 1.0, 0.07));
        p.animation.body_yaw = std::f32::consts::PI;
        close(hold(&p, false, false), DVec3::new(-0.07, PlayerPose::STANDING_HEIGHT - 1.0, -0.22));
        let mut p = player();
        p.pose = PlayerPose::Crouching;
        close(hold(&p, false, false), DVec3::new(-0.22, PlayerPose::CROUCH_HEIGHT - 1.0, -0.2));
        // Swimming level, then straight down.
        p.pose = PlayerPose::Swimming;
        close(hold(&p, false, false), DVec3::new(-0.22, 0.2, -0.15));
        p.pitch = -std::f32::consts::FRAC_PI_2;
        close(hold(&p, false, false), DVec3::new(-0.22, 0.15, 0.2));
        // Gliding ahead, then sliding to the west with the look south: a
        // quarter turn about its length.
        let mut p = player();
        (p.pose, p.fall_flying) = (PlayerPose::FallFlying, true);
        p.vel = DVec3::Z * 20.0;
        close(hold(&p, false, false), DVec3::new(-0.22, -0.11, 0.85));
        p.vel = DVec3::NEG_X * 20.0;
        close(hold(&p, false, false), DVec3::new(-0.11, 0.22, 0.85));
    }

    /// `LocalPlayer.getRopeHoldPosition` in first person: at the bottom of
    /// the view, whichever way it looks.
    #[test]
    fn a_lead_is_held_before_one_s_own_eyes() {
        let mut p = player();
        let eye = DVec3::Y * PlayerPose::STANDING_EYE;
        close(hold(&p, false, true) - eye, DVec3::new(-0.39, -0.6, 0.3));
        close(hold(&p, true, true) - eye, DVec3::new(0.39, -0.6, 0.3));
        p.pitch = -std::f32::consts::FRAC_PI_2;
        close(hold(&p, false, true) - eye, DVec3::new(-0.39, -0.3, -0.6));
        p.pitch = std::f32::consts::FRAC_PI_2;
        close(hold(&p, false, true) - eye, DVec3::new(-0.39, 0.3, 0.6));
        (p.yaw, p.pitch) = (0.0, 0.0);
        close(hold(&p, false, true) - eye, DVec3::new(0.3, -0.6, 0.39));
    }

    fn led(kind: MobKind, at: DVec3, by: Leash) -> Mob {
        let mut m = Mob::new(kind, at, std::f32::consts::FRAC_PI_2);
        m.previous_pose = m.pose_values();
        (m.leash, m.leash_pos) = (Some(by), Some(at));
        m
    }

    fn settled(e: &mut Entities, ropers: &[Roper], alpha: f64) {
        // Lit by how far east it is.
        e.hold_leads(ropers, |_| true, |p| (p.x as f32 / 100.0, 0.0), alpha);
    }

    /// The far end is where the holder is drawn, in the light of their eyes,
    /// and what nobody here holds ends where it did.
    #[test]
    fn a_lead_ends_at_whoever_holds_it() {
        let mut e = Entities::new(1);
        let at = DVec3::new(6.0, 64.0, 0.0);
        for by in [Leash::Player(PlayerId(3)), Leash::Player(PlayerId(4)), Leash::Mob(77), Leash::Boat(5)] {
            e.mobs.push(led(MobKind::Cow, at, by));
        }
        let mut wolf = Mob::new(MobKind::Wolf, DVec3::new(20.0, 64.0, 0.0), 0.0);
        (wolf.uid, wolf.previous_pos) = (77, DVec3::new(18.0, 64.0, 0.0));
        let eye = wolf.look_eye().y - 64.0;
        e.mobs.push(wolf);
        let boat = CartKind::Boat { wood: 0, chest: false };
        e.minecarts.push(Minecart::new(5, boat, DVec3::new(30.0, 64.0, 0.0)));
        settled(&mut e, &[Roper::new(PlayerId(3), &player(), FEET, false, false)], 0.5);
        let end = |i: usize| (e.mobs[i].rope.at(at, 0.5), e.mobs[i].rope.light.0 * 100.0);
        close(end(0).0, FEET + DVec3::new(-0.22, PlayerPose::STANDING_HEIGHT - 1.0, 0.07));
        assert!((end(0).1 - 10.0).abs() < 1e-4);
        assert_eq!(e.mobs[0].rope.light.1, 0.0);
        assert_eq!(end(1).0, at);
        close(end(2).0, DVec3::new(19.0, 64.0 + eye * 0.7, 0.0));
        close(end(3).0, DVec3::new(30.0, 64.0 + BOAT_ROPE_HOLD, 0.0));
        assert!(e.mobs.iter().all(|m| m.rope.quad.is_none()));
        // What burns is lit fully.
        e.mobs[4].burning = true;
        settled(&mut e, &[Roper::new(PlayerId(3), &player(), FEET, false, false).burning(true)], 0.5);
        assert_eq!([0, 1, 2, 3].map(|i| e.mobs[i].rope.light.1), [1.0, 0.0, 1.0, 0.0]);
        // The next view, without them.
        settled(&mut e, &[], 0.5);
        assert_eq!(e.mobs[0].rope.at(at, 0.5), at);
    }

    /// `HappyGhast.supportQuadLeashAsHolder`: a horse and a boat hang by
    /// four straight ropes from corner to corner, a cow by one.
    #[test]
    fn a_happy_ghast_carries_by_four_ropes() {
        let mut e = Entities::new(1);
        let mut ghast = Mob::new(MobKind::HappyGhast, DVec3::new(0.0, 80.0, 0.0), std::f32::consts::FRAC_PI_2);
        (ghast.uid, ghast.previous_pose) = (9, ghast.pose_values());
        let half = ghast.shape().half_width * 2.0;
        let horse = led(MobKind::Horse, DVec3::new(0.0, 74.0, 0.0), Leash::Mob(9));
        let (width, height) = (horse.shape().half_width * 2.0, horse.shape().height);
        e.mobs.extend([ghast, horse, led(MobKind::Cow, DVec3::new(3.0, 74.0, 0.0), Leash::Mob(9))]);
        let mut boat = Minecart::new(5, CartKind::Boat { wood: 0, chest: false }, DVec3::new(0.0, 74.0, 0.0));
        (boat.leash, boat.leash_pos) = (Some(Leash::Mob(9)), Some(DVec3::Y * 80.0));
        e.minecarts.push(boat);
        settled(&mut e, &[], 1.0);
        let four = e.mobs[1].rope.quad.as_deref().expect("four ropes");
        // Facing south: front left, back left, back right, front right.
        close(four[0][0], DVec3::new(-0.23 * width, 74.0 + 0.87 * height, 0.56 * width));
        close(four[2][0], DVec3::new(0.23 * width, 74.0 + 0.87 * height, -0.48 * width));
        close(four[0][1], DVec3::new(-0.46875 * half, 80.0 + 0.03125 * half, 0.40625 * half));
        close(four[2][1], DVec3::new(0.46875 * half, 80.0 + 0.03125 * half, -0.46875 * half));
        assert!(e.mobs[2].rope.quad.is_none());
        assert!(e.minecarts[0].rope.quad.is_some());
        let camera = DVec3::new(0.0, 76.0, -12.0);
        let maps = crate::world::maps::MapStorage::default();
        let four = *e.mobs[1].rope.quad.clone().unwrap();
        e.mobs.truncate(2);
        e.minecarts.clear();
        let mesh = e.mesh(&maps, camera, glam::Vec3::Z, 128.0, 0.0, 1.0);
        let rope: Vec<_> = mesh.iter().filter(|v| v.torch[1] == 0 && [89, 128].contains(&v.color[0])).collect();
        assert_eq!(rope.len(), 4 * 2 * 24 * 6);
        // Straight: every corner within its half width of one of the four.
        for v in rope {
            let p = DVec3::from(glam::Vec3::from_array(v.pos)) + camera - DVec3::Y * 0.025;
            let off = four.iter().map(|[a, b]| (p - *a).cross((*b - *a).normalize()).length());
            assert!(off.fold(f64::MAX, f64::min) < 0.04, "{p}");
        }
    }

    /// A lead tied, moved or cut shows on a guest in the same tick, not at
    /// the mob's next whole look, up to a second later.
    #[test]
    fn a_guest_sees_a_lead_at_once() {
        let at = DVec3::new(6.0, 64.0, 0.0);
        let mut host = led(MobKind::Cow, at, Leash::Player(PlayerId(3)));
        let mut guest = Mob::new(MobKind::Cow, at, 0.0);
        let mut told = |host: &Mob| {
            let mut row = serde_json::json!({});
            host.write_lan_look(&mut row, false);
            guest.apply_lan_look(&row);
            (guest.leash, guest.leash_pos)
        };
        assert_eq!(told(&host), (host.leash, Some(at)));
        host.leash = Some(Leash::Fence(glam::IVec3::new(6, 64, 0)));
        assert_eq!(told(&host), (host.leash, Some(at)));
        (host.leash, host.leash_pos) = (None, None);
        assert_eq!(told(&host), (None, None));
    }

    /// A guest is told who holds what, and moves the end between snapshots.
    #[test]
    fn a_guest_knows_who_holds_a_lead() {
        let at = DVec3::new(6.0, 64.0, 0.0);
        for by in [Leash::Player(PlayerId(3)), Leash::Mob(77), Leash::Boat(5)] {
            let mut host = led(MobKind::Cow, at, by);
            let mut guest = Mob::new(MobKind::Cow, at, 0.0);
            guest.apply_look(&host.look());
            assert_eq!((guest.leash, guest.leash_pos), (Some(by), Some(at)));
            host.leash_pos = Some(at + DVec3::X);
            guest.apply_look(&host.look());
            assert_eq!(guest.rope.at(at + DVec3::X, 0.5), at + DVec3::X * 0.5);
        }
        // A merchant's llama has an end and no holder to look for.
        let mut llama = led(MobKind::TraderLlama, at, Leash::Mob(1));
        llama.leash = None;
        let mut guest = Mob::new(MobKind::TraderLlama, at, 0.0);
        guest.apply_look(&llama.look());
        assert_eq!((guest.leash, guest.leash_pos), (None, Some(at)));
        guest.apply_look(&Mob::new(MobKind::TraderLlama, at, 0.0).look());
        assert_eq!((guest.leash_pos, guest.rope.at(at, 0.5)), (None, at));
    }

    /// `model::build`'s culling takes the far ends of all four in.
    #[test]
    fn ropes_to_the_view_draw_what_hangs_from_them() {
        let mut m = led(MobKind::Horse, DVec3::new(0.0, 64.0, 20.0), Leash::Mob(9));
        m.rope.drawn(None, Some([[DVec3::new(0.0, 65.0, 20.0), DVec3::new(0.0, 65.0, -9.0)]; 4]), (1.0, 0.0));
        let seen = |m: &Mob| {
            let near = |lo: glam::Vec3, _: glam::Vec3| {
                if lo.z < 0.0 { model::PoseVisibility::Camera } else { model::PoseVisibility::Culled }
            };
            let sight = model::MobView { forward: glam::Vec3::NEG_Z, visible: Some(&near), light: None };
            model::build(std::slice::from_ref(m), DVec3::Y * 65.0, sight, 128.0, 1.0, &mut Default::default())
        };
        assert_eq!(seen(&m), 1);
        m.rope.drawn(None, None, (1.0, 0.0));
        assert_eq!(seen(&m), 0);
    }
}
