//! v1.14 Track 12: the textured land and air mobs' variants and states by
//! name, for the capture scenes (`--spawn kind,x,y,z[,baby],look`) and the
//! art's contact sheets: `cat,…,persian:collar_blue:sitting`,
//! `panda,…,brown:eating`, `happy_ghast,…,harness_red:ridden`. A look is
//! tokens between colons; `front`, `angle`, `side`, `back` and `left` say
//! how a `--still-mobs` mob stands to the camera.

use std::f32::consts::{FRAC_PI_2, PI};

use super::cat_spawner::VARIANTS as CATS;
use super::panda::Gene;
use super::{Mob, MobKind, PlayerId, armadillo, sniffer};
use crate::color::DyeColor;
use crate::inventory::{Stack, components};
use crate::item::Item;

/// `Parrot.Variant`'s names, in its order.
const PARROTS: [&str; 5] = ["red_blue", "blue", "green", "yellow_blue", "grey"];

fn dye(name: &str) -> Option<DyeColor> {
    let i = super::model::skins::DYE_NAMES.iter().position(|&d| d == name)?;
    Some(DyeColor::ALL[i])
}

/// How far a look turns the mob from facing the camera.
fn turn(token: &str) -> Option<f32> {
    Some(match token {
        "front" => 0.0,
        "side" => FRAC_PI_2,
        "left" => -FRAC_PI_2,
        "back" => PI,
        "angle" => PI / 5.0,
        _ => return None,
    })
}

/// Whether `spec` names a look `kind` has.
pub fn valid(kind: MobKind, spec: &str) -> bool {
    pose(&mut Mob::new(kind, glam::DVec3::ZERO, 0.0), spec).is_some()
}

/// Gives `m` the look `spec` names and returns the turn it asks for, or
/// `None` (with the mob partly changed) when some token is not one of its
/// kind's.
pub fn pose(m: &mut Mob, spec: &str) -> Option<f32> {
    let mut yaw = 0.0;
    // One goat in ten spawns with a single horn; a look says which it has.
    if let Some(a) = m.animal.as_mut().filter(|_| m.kind == MobKind::Goat) {
        (a.horns, a.left_horn) = (2, false);
    }
    for token in spec.split(':') {
        if let Some(t) = turn(token) {
            yaw = t;
        } else if !set(m, token) {
            return None;
        }
    }
    Some(yaw)
}

/// Keeps a `--still-mobs` mob in its look: the state again each update, for
/// what counts down or is worked out from the world, its feet where it was
/// put (a flier's in the air), and turned as asked.
pub(super) fn hold(m: &mut Mob, spec: &str) {
    m.on_ground = !matches!(m.kind, MobKind::Bee | MobKind::Bat | MobKind::Allay | MobKind::HappyGhast);
    if let Some(turn) = pose(m, spec) {
        m.yaw += turn;
    }
    // A held mob skips its update, animation tick and all, so what its
    // state eases toward is set outright.
    let full = |on: bool| f32::from(u8::from(on));
    let a = &mut m.anim;
    if let Some(s) = m.panda.as_deref() {
        (a.sit, a.back, a.tumble) = (full(s.sitting), full(s.on_back), full(s.rolling > 0));
        (a.o_sit, a.o_back, a.o_tumble) = (a.sit, a.back, a.tumble);
    }
    if let Some(s) = &m.allay {
        a.hold = 5.0 * full(s.liked.is_some());
        a.o_hold = a.hold;
    }
    if m.bat.is_some() {
        // Two ticks into the beat its wings are out to the sides.
        (a.bat_start, m.tick_count) = (Some(0), 2);
    }
}

fn set(m: &mut Mob, token: &str) -> bool {
    let at = |names: &[&str]| names.iter().position(|&n| n == token);
    match m.kind {
        MobKind::Cat => {
            if token == "lying" {
                m.pose_cat_for_capture(true);
                return true;
            }
            let Some(a) = &mut m.animal else { return false };
            if let Some(i) = at(&CATS) {
                a.variant = i as u8;
            } else if let Some(c) = token.strip_prefix("collar_").and_then(dye) {
                (a.owner, a.collar) = (Some(PlayerId::HOST), c);
            } else if token == "sitting" {
                (a.owner, a.sitting, a.sit_pose) = (Some(PlayerId::HOST), true, true);
            } else {
                return false;
            }
            true
        }
        MobKind::Fox => {
            let (Some(a), Some(s)) = (&mut m.animal, &mut m.fox) else { return false };
            match token {
                "red" => a.variant = 0,
                "snow" => a.variant = 1,
                "sleeping" => a.sleeping = true,
                "sitting" => s.sitting = true,
                "crouching" => {
                    (s.crouching, s.crouch_amount, s.crouch_amount_o) = (true, 3.0, 3.0);
                }
                _ => return false,
            }
            true
        }
        MobKind::Parrot => {
            let Some(a) = &mut m.animal else { return false };
            match (at(&PARROTS), token) {
                (Some(i), _) => a.variant = i as u8,
                (_, "dancing") => a.dancing = true,
                (_, "sitting") => a.sit_pose = true,
                _ => return false,
            }
            true
        }
        MobKind::Goat => {
            let Some(a) = &mut m.animal else { return false };
            match token {
                "ramming" => a.ramming = 1.0,
                "one_horn" => (a.horns, a.left_horn) = (1, false),
                "left_horn" => (a.horns, a.left_horn) = (1, true),
                "no_horns" => a.horns = 0,
                _ => return false,
            }
            true
        }
        MobKind::Bee => {
            let Some(s) = &mut m.bee else { return false };
            match token {
                "angry" => s.anger = u16::MAX,
                "nectar" => s.nectar = true,
                "stung" => s.stung = true,
                _ => return false,
            }
            true
        }
        MobKind::Bat => {
            let Some(s) = &mut m.bat else { return false };
            s.resting = token == "resting";
            s.resting || token == "flying"
        }
        MobKind::PolarBear => {
            let Some(s) = &mut m.polar_bear else { return false };
            (s.standing, s.animation) = (true, 6.0);
            token == "standing"
        }
        MobKind::Panda => {
            let (Some(a), Some(s)) = (&mut m.animal, &mut m.panda) else { return false };
            if let Some(g) = Gene::ALL.into_iter().find(|g| g.name() == token) {
                (s.main, s.hidden) = (g, g);
                return true;
            }
            match token {
                "sitting" => s.sitting = true,
                "eating" => {
                    // Not on a fifth tick, which would throw crumbs each
                    // time it is set again.
                    (s.sitting, s.eating) = (true, 18);
                    a.mouth = Item::from_name("bamboo").map(|bamboo| Stack::new(bamboo, 1));
                }
                "scared" => (s.sitting, s.scared) = (true, true),
                "on_back" => s.on_back = true,
                "rolling" => s.rolling = 12,
                "sneezing" => s.sneezing = 12,
                _ => return false,
            }
            true
        }
        MobKind::Armadillo => {
            let Some(s) = &mut m.armadillo else { return false };
            match token {
                "rolled" => s.pose = armadillo::SCARED,
                "peeking" => (s.pose, s.peeking) = (armadillo::SCARED, 25),
                _ => return false,
            }
            true
        }
        MobKind::Allay => {
            let Some(s) = &mut m.allay else { return false };
            match token {
                "dancing" => s.dancing = true,
                "holding" => s.liked = Some(Stack::new(Item::AMETHYST_SHARD, 1)),
                _ => return false,
            }
            true
        }
        MobKind::Sniffer => {
            let Some(s) = &mut m.sniffer else { return false };
            (s.pose, s.elapsed) = match token {
                "digging" => (sniffer::DIGGING, 60),
                "sniffing" => (sniffer::SNIFFING, 20),
                "scenting" => (sniffer::SCENTING, 5),
                "happy" => (sniffer::HAPPY, 12),
                _ => return false,
            };
            true
        }
        MobKind::HappyGhast => {
            let Some(s) = &mut m.mount else { return false };
            if let Some(c) = token.strip_prefix("harness_").and_then(dye) {
                s.slots[1] = Some(Stack::new(crate::content::harness::harness(c), 1));
                return true;
            }
            match token {
                "ridden" => s.replica_ridden = true,
                "ropes" => {
                    if let Some(h) = &mut m.happy_ghast {
                        h.ropes = true;
                    }
                }
                _ => return false,
            }
            true
        }
        MobKind::Wolf => {
            // Its coat (`pose_wolf_for_capture`'s names) and its armour.
            let plain = Stack::new(Item::WOLF_ARMOR, 1);
            if token == "tame" || token == "angry" {
                let coat = m.wolf_variant().name();
                return m.pose_wolf_for_capture(&format!("{coat}:{token}"));
            }
            let Some(s) = &mut m.wolf_armor else { return false };
            if token == "armor" {
                s.armor = Some(plain);
                return true;
            } else if let Some(c) = token.strip_prefix("armor_").and_then(dye) {
                s.armor = Some(components::with_dyed_color(plain, Some(c.rgb())));
                return true;
            }
            let worn = ["low", "medium", "high"].iter().position(|&n| n == token);
            if let Some(i) = worn {
                // Just into each stage of `Crackiness.WOLF_ARMOR`.
                let damage = (1..=u16::MAX).find(|&d| super::wolf_armor::cracks(d) as usize == i + 1);
                if let (Some(stack), Some(damage)) = (&mut s.armor, damage) {
                    stack.damage = damage;
                    return true;
                }
                return false;
            }
            m.pose_wolf_for_capture(token)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_name_only_what_their_kind_has() {
        for (kind, spec) in [
            (MobKind::Cat, "persian:collar_blue:sitting:side"),
            (MobKind::Cat, "jellie:lying"),
            (MobKind::Fox, "snow:sleeping"),
            (MobKind::Parrot, "yellow_blue:dancing"),
            (MobKind::Goat, "one_horn:ramming"),
            (MobKind::Bee, "angry:nectar:stung"),
            (MobKind::Bat, "resting"),
            (MobKind::PolarBear, "standing:back"),
            (MobKind::Panda, "aggressive:eating"),
            (MobKind::Armadillo, "rolled"),
            (MobKind::Allay, "holding:dancing"),
            (MobKind::Sniffer, "digging"),
            (MobKind::HappyGhast, "harness_light_blue:ridden:ropes"),
            (MobKind::Wolf, "rusty:tame:armor_red:high"),
        ] {
            assert!(valid(kind, spec), "{kind:?} {spec}");
        }
        for (kind, spec) in [
            (MobKind::Cat, "pink"),
            (MobKind::Pig, "sitting"),
            (MobKind::Panda, "brown:standing"),
            (MobKind::Wolf, "high"),
            (MobKind::HappyGhast, "harness_plaid"),
        ] {
            assert!(!valid(kind, spec), "{kind:?} {spec}");
        }
        let mut m = Mob::new(MobKind::Panda, glam::DVec3::ZERO, 0.0);
        assert_eq!(pose(&mut m, "brown:side"), Some(FRAC_PI_2));
        assert_eq!(m.panda.unwrap().variant(), Gene::Brown);
    }

    /// A capture's frame falls anywhere between two ticks. A held bat must
    /// not beat its wings with it: a tick later than its look they are
    /// folded edge-on.
    #[test]
    fn a_held_mob_looks_the_same_in_every_frame() {
        let camera = glam::DVec3::new(0.5, 13.0, -6.0);
        let mut e = crate::entity::Entities::new(5);
        e.still = Some(camera);
        e.spawn(MobKind::Bat, glam::DVec3::new(0.5, 13.0, 0.5));
        hold(&mut e.mobs[0], "flying");
        let mut frame =
            |alpha: f64| e.mesh(&Default::default(), camera, glam::Vec3::Z, 64.0, 0.0, alpha).skinned().to_vec();
        let first = frame(0.0);
        assert!(!first.is_empty());
        assert_eq!(first, frame(0.5));
        assert_eq!(first, frame(0.95));
    }
}
