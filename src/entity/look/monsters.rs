//! v1.14 Track 11: what a guest's monsters and bosses need between full
//! looks to animate when the host's do: the poses Java syncs as entity data
//! and the moments it sends as entity events. Every field is optional and
//! bounded; a missing one means the pose has ended.
use super::small;
use crate::entity::mob::FUSE_TIME;
use crate::entity::{Mob, MobKind, breeze, motion, warden, wither};
use serde_json::{Value, json};

/// `Creaking`'s flags, one bit each.
const ACTIVE: u8 = 1;
const WATCHED: u8 = 2;
const TWITCHES: u8 = 4;
const TEARS_APART: u8 = 8;

impl Mob {
    pub(super) fn write_monster_appearance(&self, v: &mut Value) {
        // A cube's squash and stretch follow it off and onto the ground.
        if self.kind.is_cube() && !self.on_ground {
            v["air"] = json!(true);
        }
        if let Some(s) = self.breeze.as_ref().filter(|s| s.pose != breeze::Pose::Standing) {
            v["pose"] = json!(s.pose.index());
        }
        if let Some(s) = &self.creaking {
            let bits = [
                (s.active, ACTIVE),
                (!s.can_move, WATCHED),
                (s.hit_cooldown > 0.0, TWITCHES),
                (s.teardown > 0.0, TEARS_APART),
            ];
            let bits = bits.iter().filter(|b| b.0).fold(0, |all, b| all | b.1);
            if bits != 0 {
                v["creak"] = json!(bits);
            }
        }
        if let Some(s) = &self.warden {
            if s.pose != warden::STANDING {
                v["pose"] = json!(s.pose);
            }
            if s.sonic.is_some() {
                v["boom"] = json!(true);
            }
            if s.tendril != 0 || s.heart != 0 {
                v["pulse"] = json!([s.tendril, s.heart]);
            }
        }
        if let Some(s) = self.shulker.as_ref().filter(|s| s.amount > 0.0) {
            v["peek"] = json!(s.amount);
        }
        if let Some(s) = &self.wither {
            if s.invul > 0 {
                v["invul"] = json!(s.invul);
            }
            // Its side heads follow their targets every tick.
            let tenth = |a: f32| (f64::from(a) * 10.0).round() / 10.0;
            v["heads"] = json!(s.head_rot.map(|(y, x)| [tenth(y), tenth(x)]));
        }
        // A lit fuse flashes and swells by the tick: a sulfur cube's in
        // ticks, a creeper's in seconds.
        if let Some(s) = self.sulfur_cube.as_ref().filter(|s| s.primed()) {
            v["lit"] = json!(s.fuse);
        } else if self.kind == MobKind::Creeper && self.fuse > 0.0 {
            v["lit"] = json!(self.fuse);
        }
    }

    pub(super) fn apply_monster_appearance(&mut self, v: &Value) {
        if self.kind.is_cube() {
            self.on_ground = v["air"] != true;
        }
        if let Some(s) = &mut self.breeze {
            s.pose = breeze::Pose::from_index(v["pose"].as_u64().unwrap_or(0));
        }
        if let Some(s) = &mut self.creaking {
            let bits = small(&v["creak"]).unwrap_or(0);
            s.active = bits & ACTIVE != 0;
            s.can_move = bits & WATCHED == 0;
            // The models ask only whether these run.
            let running = |bit, now: f32| if bits & bit == 0 { 0.0 } else { now.max(motion::TICK) };
            s.hit_cooldown = running(TWITCHES, s.hit_cooldown);
            s.teardown = running(TEARS_APART, s.teardown);
        }
        if let Some(s) = &mut self.warden {
            s.pose = small(&v["pose"]).filter(|&p| p <= warden::SNIFFING).unwrap_or(warden::STANDING);
            s.sonic = (v["boom"] == true).then(|| s.sonic.unwrap_or(warden::SONIC_TICKS));
            let pulse = |i: usize| small(&v["pulse"][i]).unwrap_or(0).min(10);
            (s.tendril, s.heart) = (pulse(0), pulse(1));
        }
        if let Some(s) = &mut self.shulker {
            s.amount_before = s.amount;
            s.amount = v["peek"].as_f64().filter(|a| a.is_finite()).map_or(0.0, |a| a.clamp(0.0, 1.0) as f32);
        }
        if let Some(s) = &mut self.wither {
            s.invul = v["invul"].as_i64().map_or(0, |t| t.clamp(0, i64::from(wither::INVULNERABLE_TICKS)) as i32);
            for (i, (y, x)) in s.head_rot.iter_mut().enumerate() {
                let angle = |k: usize| v["heads"][i][k].as_f64().filter(|a| a.abs() <= 1e6).map(|a| a as f32);
                (*y, *x) = (angle(0).unwrap_or(*y), angle(1).unwrap_or(*x));
            }
        }
        if let Some(s) = &mut self.sulfur_cube {
            s.fuse = v["lit"].as_i64().map_or(-1, |t| t.clamp(0, 1000) as i32);
        }
        if self.kind == MobKind::Creeper {
            self.fuse = v["lit"].as_f64().map_or(0.0, |t| t.clamp(0.0, f64::from(FUSE_TIME)) as f32);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::mob_anim::monsters::state;
    use glam::DVec3;

    /// One snapshot from `host` to `guest`, the periodic look left out, and
    /// a tick of both.
    fn step(host: &mut Mob, guest: &mut Mob) {
        host.advance_walk(DVec3::ZERO);
        let mut row = json!({});
        host.write_lan_look(&mut row, false);
        guest.tick_count = host.tick_count.wrapping_sub(1);
        guest.apply_lan_look(&row);
        guest.animate_replica(motion::TICK);
    }

    fn pair(kind: MobKind) -> (Mob, Mob) {
        (Mob::new(kind, DVec3::ZERO, 0.0), Mob::new(kind, DVec3::ZERO, 0.0))
    }

    /// A guest's cubes squash, its breeze shoots, its creaking twitches and
    /// its warden roars on the host's tick, without a full look.
    #[test]
    fn a_guest_s_monsters_animate_with_the_host_s() {
        for kind in [MobKind::Slime, MobKind::MagmaCube, MobKind::SulfurCube] {
            let (mut host, mut guest) = pair(kind);
            for tick in 0..30 {
                host.on_ground = !(5..12).contains(&tick);
                step(&mut host, &mut guest);
                assert_eq!(guest.squish(0.5), host.squish(0.5), "{kind:?} tick {tick}");
            }
        }
        let (mut host, mut guest) = pair(MobKind::Breeze);
        for pose in [breeze::Pose::Inhaling, breeze::Pose::LongJumping, breeze::Pose::Shooting, breeze::Pose::Sliding] {
            host.breeze.as_mut().unwrap().pose = pose;
            step(&mut host, &mut guest);
            step(&mut host, &mut guest);
            assert_eq!(guest.anim.monster.started, host.anim.monster.started, "{pose:?}");
            assert_eq!(guest.anim.idle_start, host.anim.idle_start);
        }
        let (mut host, mut guest) = pair(MobKind::Creaking);
        let s = host.creaking.as_mut().unwrap();
        (s.active, s.can_move, s.hit_cooldown) = (true, false, 0.4);
        host.attack_anim = 0.75;
        step(&mut host, &mut guest);
        let s = guest.creaking.as_ref().unwrap();
        assert!(s.active && !s.can_move);
        assert_eq!(guest.anim.monster.started, host.anim.monster.started);
        host.creaking.as_mut().unwrap().teardown = 0.1;
        host.creaking.as_mut().unwrap().hit_cooldown = 0.0;
        guest.uid = host.uid;
        for _ in 0..20 {
            step(&mut host, &mut guest);
            assert_eq!(guest.anim.monster.eyes_glowing, host.anim.monster.eyes_glowing);
        }
        assert!(guest.anim.monster.started[state::CREAKING_DEATH].is_some());
        let (mut host, mut guest) = pair(MobKind::Warden);
        let s = host.warden.as_mut().unwrap();
        (s.pose, s.sonic, s.tendril, s.heart) = (warden::ROARING, Some(60), 10, 7);
        step(&mut host, &mut guest);
        assert_eq!(guest.anim.monster, host.anim.monster);
        assert_eq!(guest.anim.monster.heart[1], 7);
        host.warden.as_mut().unwrap().pose = warden::STANDING;
        host.warden.as_mut().unwrap().sonic = None;
        step(&mut host, &mut guest);
        assert_eq!(guest.warden.as_ref().unwrap().pose, warden::STANDING);
        assert_eq!(guest.warden.as_ref().unwrap().sonic, None);
    }

    /// Java's client counts a sulfur cube's and a creeper's fuse down and
    /// turns a wither's side heads itself: a guest's flash, swell and turn
    /// with the host's between full looks, and stop with them.
    #[test]
    fn fuses_and_side_heads_reach_a_guest_every_snapshot() {
        let (mut host, mut guest) = pair(MobKind::SulfurCube);
        for fuse in (0..=40).rev() {
            host.sulfur_cube.as_mut().unwrap().fuse = fuse;
            step(&mut host, &mut guest);
            assert_eq!(guest.sulfur_cube.as_ref().unwrap().fuse, fuse);
        }
        host.sulfur_cube.as_mut().unwrap().fuse = -1;
        step(&mut host, &mut guest);
        assert!(!guest.sulfur_cube.as_ref().unwrap().primed());

        let (mut host, mut guest) = pair(MobKind::Creeper);
        for tick in 1..=30 {
            host.fuse = tick as f32 * motion::TICK;
            step(&mut host, &mut guest);
            assert!((guest.fuse - host.fuse).abs() < 1e-6, "{tick}");
        }
        host.fuse = 0.0;
        step(&mut host, &mut guest);
        assert_eq!(guest.fuse, 0.0);
        guest.apply_lan_look(&json!({"lit": 1e300}));
        assert_eq!(guest.fuse, FUSE_TIME);
        // A full look, both halves in one, keeps them apart too.
        let mut cube = Mob::new(MobKind::SulfurCube, DVec3::ZERO, 0.0);
        cube.sulfur_cube.as_mut().unwrap().fuse = 33;
        let mut copy = Mob::new(MobKind::SulfurCube, DVec3::ZERO, 0.0);
        copy.apply_look(&cube.look());
        assert_eq!((copy.sulfur_cube.as_ref().unwrap().fuse, copy.fuse), (33, 0.0));

        let (mut host, mut guest) = pair(MobKind::Wither);
        for tick in 0..10 {
            let heads = [(tick as f32 * 10.0, -20.0), (-90.5, tick as f32)];
            host.wither.as_mut().unwrap().head_rot = heads;
            step(&mut host, &mut guest);
            assert_eq!(guest.wither.as_ref().unwrap().head_rot, heads, "tick {tick}");
        }
        let before = guest.wither.as_ref().unwrap().head_rot;
        guest.apply_lan_look(&json!({"heads": [[1e300, "x"], 7]}));
        assert_eq!(guest.wither.as_ref().unwrap().head_rot, before);
    }

    /// A shulker's lid opens in steps the guest draws between, a wither's
    /// charge counts down with the host's, and out-of-range fields are
    /// refused.
    #[test]
    fn lids_and_charges_reach_a_guest_every_snapshot_in_bounds() {
        let (mut host, mut guest) = pair(MobKind::Shulker);
        host.shulker.as_mut().unwrap().amount = 0.25;
        step(&mut host, &mut guest);
        host.shulker.as_mut().unwrap().amount = 0.3;
        step(&mut host, &mut guest);
        let s = guest.shulker.as_ref().unwrap();
        assert!((s.amount_before - 0.25).abs() < 1e-6 && (s.amount - 0.3).abs() < 1e-6);
        let (mut host, mut guest) = pair(MobKind::Wither);
        host.wither.as_mut().unwrap().invul = 77;
        step(&mut host, &mut guest);
        assert_eq!(guest.wither.as_ref().unwrap().invul, 77);
        guest.apply_lan_look(&json!({"invul": 1e12}));
        assert_eq!(guest.wither.as_ref().unwrap().invul, 0);
        guest.apply_lan_look(&json!({"invul": 9_999_999}));
        assert_eq!(guest.wither.as_ref().unwrap().invul, wither::INVULNERABLE_TICKS);
        let mut warden = Mob::new(MobKind::Warden, DVec3::ZERO, 0.0);
        warden.apply_lan_look(&json!({"pose": 200, "pulse": [99, "x"]}));
        let s = warden.warden.as_ref().unwrap();
        assert_eq!((s.pose, s.tendril, s.heart), (warden::STANDING, 10, 0));
        let mut shulker = Mob::new(MobKind::Shulker, DVec3::ZERO, 0.0);
        shulker.apply_lan_look(&json!({"peek": 40.0}));
        assert_eq!(shulker.shulker.as_ref().unwrap().amount, 1.0);
    }
}
