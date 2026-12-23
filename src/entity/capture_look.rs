//! v1.14 Track 10: the states a mob passes through too quickly to catch
//! with a still camera, for the capture scenes: `--spawn kind,x,y,z,look`,
//! where `look` is one or more of the words [`wear`] knows, joined by
//! colons (`iron_golem,0,151,17,cracked:side`). Only `--spawn` reads them.

use std::f32::consts::{FRAC_PI_2, PI};

use glam::{DVec3, IVec3};

use super::illager::{Fang, Spell};
use super::leash::Leash;
use super::{Entities, Mob, MobKind, PlayerId, land_air_look};
use crate::inventory::Stack;
use crate::item::Item;
use crate::world::block::Block;
use crate::world::copper::Stage;

/// Puts one word's look on `m`; `false` when its kind has no such look.
fn wear(m: &mut Mob, word: &str) -> bool {
    let health = m.max_health();
    let golem = m.copper_golem.as_mut();
    match (m.kind, word) {
        // v1.14 Track 19: on a lead to the fence two blocks east of it.
        (_, "led") => m.leash = Some(Leash::Fence(m.pos.floor().as_ivec3() + IVec3::X * 2)),
        // In the host's hand, or hung from the mob spawned before it.
        (_, "held") => m.leash = Some(Leash::Player(PlayerId::HOST)),
        (_, "hung") => m.leash = Some(Leash::Mob(m.uid.saturating_sub(1))),
        (MobKind::Mooshroom, "brown") => {
            if let Some(s) = &mut m.mooshroom {
                s.brown = true;
            }
        }
        (MobKind::Creeper, "charged") => m.lightning_charged = true,
        // Its beam on something five blocks east of it, well charged.
        (MobKind::Guardian | MobKind::ElderGuardian, "beam") => {
            let end = m.pos + DVec3::new(5.0, 0.5, -1.0);
            if let Some(a) = &mut m.aquatic {
                (a.beam, a.charge) = (Some(end), 2.6);
            }
        }
        // The three crack layers, just under their thresholds.
        (MobKind::IronGolem, "chipped") => m.health = health * 0.74,
        (MobKind::IronGolem, "cracked") => m.health = health * 0.49,
        (MobKind::IronGolem, "broken") => m.health = health * 0.24,
        (MobKind::IronGolem, "flower") => m.set_offer_flower_tick(300),
        (MobKind::SnowGolem, "sheared") => m.sheared = true,
        (MobKind::CopperGolem, _) => {
            let Some(s) = golem else { return false };
            match word {
                "exposed" => s.stage = Stage::Exposed,
                "weathered" => s.stage = Stage::Weathered,
                // Waxed, or it might turn to a statue before the shot.
                "oxidized" => {
                    s.stage = Stage::Oxidized;
                    s.wax();
                }
                "cargo" => s.cargo = Some(Stack::new(Item::DIAMOND, 1)),
                "poppy" => s.antenna = Some(Stack::new(Block::POPPY, 1)),
                "reach" => (s.pose, s.interaction_ticks) = (1, 25),
                _ => return false,
            }
        }
        (MobKind::Witch, "drink") => m.show_witch_potion(crate::potion::Potion::from_id("healing")),
        (
            MobKind::Pillager
            | MobKind::Vindicator
            | MobKind::Evoker
            | MobKind::Illusioner
            | MobKind::Vex
            | MobKind::Ravager,
            _,
        ) => {
            if word == "captain" && m.kind != MobKind::Vex {
                super::raid::make_captain(m);
                return true;
            }
            let Some(s) = m.illager.as_mut() else { return false };
            match (m.kind, word) {
                (MobKind::Pillager, "load") => (s.charging_crossbow, s.use_ticks) = (true, 15),
                (MobKind::Vindicator | MobKind::Illusioner, "attack") => s.aggressive = true,
                (MobKind::Evoker | MobKind::Illusioner, "cast") => (s.spell, s.spell_ticks) = (Spell::Fangs, 40),
                // `Entities::wear_capture_look` raises them.
                (MobKind::Evoker, "fangs") => {}
                (MobKind::Vex, "charge") => s.charging = true,
                (MobKind::Ravager, "bite") => s.attack_tick = 6,
                (MobKind::Ravager, "stun") => s.stun_tick = 30,
                (MobKind::Ravager, "roar") => s.roar_tick = 10,
                _ => return false,
            }
        }
        _ => return false,
    }
    true
}

/// The turn a word asks for from facing the camera: `side` shows the
/// mob's right, `back` its back.
fn turn(word: &str) -> Option<f32> {
    match word {
        "side" => Some(FRAC_PI_2),
        "back" => Some(PI),
        _ => None,
    }
}

/// Whether every word of `spec` is a look of `kind`'s.
pub fn is_look(kind: MobKind, spec: &str) -> bool {
    let mut m = Mob::new(kind, DVec3::ZERO, 0.0);
    spec.split(':').all(|word| turn(word).is_some() || wear(&mut m, word))
}

impl Entities {
    /// Gives the mob spawned last the looks in `spec` (nothing when they
    /// aren't its own), and with `--still-mobs` keeps them on it. A land or
    /// air mob's are Track 12's.
    pub fn wear_capture_look(&mut self, spec: &str) {
        self.ensure_mob_ids();
        let Some(m) = self.mobs.last_mut() else { return };
        if land_air_look::valid(m.kind, spec) {
            land_air_look::pose(m, spec);
        } else if is_look(m.kind, spec) {
            for word in spec.split(':') {
                wear(m, word);
            }
        } else {
            return;
        }
        self.still_looks.push((m.uid, spec.to_owned()));
        let at = m.pos;
        if spec.split(':').any(|word| word == "fangs") {
            self.raise_capture_fangs(at);
        }
    }

    /// Four fangs in a row between an evoker at `at` and the camera, from
    /// the left each deeper into its bite; `--still-mobs` holds them.
    fn raise_capture_fangs(&mut self, at: DVec3) {
        let ahead = self.still.map_or(DVec3::NEG_Z, |eye| (eye - at).with_y(0.0).normalize_or(DVec3::NEG_Z));
        let right = DVec3::new(ahead.z, 0.0, -ahead.x);
        for (i, life) in [18, 14, 10, 4].into_iter().enumerate() {
            let pos = at + ahead * 1.5 + right * (i as f64 * 1.1 - 1.65);
            // Its jaws open along the row, to the camera's left and right.
            let yaw = ahead.z.atan2(ahead.x) as f32;
            self.fangs.push(Fang { life, ..Fang::new(pos, yaw, -1, 0) });
        }
    }
}

impl Mob {
    /// Turns a pinned mob as `spec` says, and puts back what has run out:
    /// a drink, a cast, a bite.
    pub(super) fn keep_capture_look(&mut self, spec: &str) {
        if land_air_look::valid(self.kind, spec) {
            return land_air_look::hold(self, spec);
        }
        for word in spec.split(':').filter(|&w| w != "captain") {
            match turn(word) {
                Some(by) => self.yaw += by,
                None => {
                    wear(self, word);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_are_taken_word_by_word_by_the_kinds_that_have_them() {
        for (kind, spec) in [
            (MobKind::IronGolem, "broken:side"),
            (MobKind::IronGolem, "flower"),
            (MobKind::SnowGolem, "sheared:back"),
            (MobKind::CopperGolem, "oxidized:poppy:cargo"),
            (MobKind::Witch, "drink"),
            (MobKind::Evoker, "cast:fangs"),
            (MobKind::Pillager, "captain:load"),
            (MobKind::Vex, "charge:side"),
            (MobKind::Ravager, "roar"),
            (MobKind::Cow, "side"),
            (MobKind::Mooshroom, "brown:led"),
            (MobKind::Guardian, "beam:side"),
        ] {
            assert!(is_look(kind, spec), "{kind:?} {spec}");
        }
        for (kind, spec) in [
            (MobKind::Cow, "broken"),
            (MobKind::Vex, "captain"),
            (MobKind::IronGolem, "broken:"),
            (MobKind::Evoker, ""),
        ] {
            assert!(!is_look(kind, spec), "{kind:?} {spec}");
        }
        let mut e = Entities::new(1);
        e.spawn(MobKind::IronGolem, glam::DVec3::ZERO);
        e.wear_capture_look("cracked:side");
        let m = e.mobs.last_mut().unwrap();
        assert!(m.health < m.max_health() / 2.0 && m.uid != 0);
        assert_eq!(e.still_looks, [(m.uid, "cracked:side".to_owned())]);
        (m.health, m.yaw) = (m.max_health(), 0.0);
        m.keep_capture_look("cracked:side");
        assert!(m.health < m.max_health() / 2.0);
        assert_eq!(m.yaw, FRAC_PI_2);
    }
}
