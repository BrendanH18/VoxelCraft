//! v1.14 Track 11: a monster's or boss's look for the capture scenes.

use super::model::skins::DYE_NAMES;
use super::{Mob, MobKind};

impl Mob {
    /// Gives a slime, magma cube, sulfur cube, silverfish, phantom, guardian,
    /// shulker, breeze, creaking, warden or wither the look `spec` names
    /// (`--spawn kind,x,y,z,look`), words joined by colons: `side`,
    /// `quarter` or `back` for its turn from the camera (`--still-mobs`), a
    /// cube's size, a shulker's dye and `open`, a creaking's `awake`, and a
    /// wither's `charging` or `armored`. False when it names anything else.
    pub fn pose_monster_for_capture(&mut self, spec: &str) -> bool {
        use MobKind as K;
        if !matches!(
            self.kind,
            K::Slime
                | K::MagmaCube
                | K::SulfurCube
                | K::Silverfish
                | K::Phantom
                | K::Guardian
                | K::ElderGuardian
                | K::Shulker
                | K::Breeze
                | K::Creaking
                | K::Warden
                | K::Wither
        ) {
            return false;
        }
        spec.split(':').all(|word| {
            match (self.kind, word) {
                (_, "quarter") => self.anim.monster.held_turn = 45.0,
                (_, "side") => self.anim.monster.held_turn = 90.0,
                (_, "back") => self.anim.monster.held_turn = 180.0,
                (K::SulfurCube, "1" | "2") => self.set_sulfur_size(word.as_bytes()[0] - b'0'),
                (K::Slime | K::MagmaCube, "1" | "2" | "4") => self.set_size(word.as_bytes()[0] - b'0'),
                (K::Creaking, "awake") => {
                    if let Some(s) = &mut self.creaking {
                        s.active = true;
                    }
                }
                (K::Wither, "charging") => {
                    // `makeInvulnerable`: it starts at a third of its
                    // health, so its armour shows as well.
                    self.health = self.max_health() / 3.0;
                    if let Some(s) = &mut self.wither {
                        s.invul = super::wither::INVULNERABLE_TICKS;
                    }
                }
                (K::Wither, "armored") => self.health = self.max_health() / 3.0,
                (K::Shulker, word) => {
                    let Some(s) = &mut self.shulker else { return false };
                    if word == "open" {
                        (s.peek, s.amount, s.amount_before) = (100, 1.0, 1.0);
                    } else if let Some(i) = DYE_NAMES.iter().position(|&d| d == word) {
                        s.color = Some(crate::color::DyeColor::ALL[i]);
                    } else {
                        return false;
                    }
                }
                _ => return false,
            }
            true
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::dragon::Phase;
    use crate::entity::{Ctx, Entities, PlayerId, Target};
    use crate::physics::test_util::Grid;
    use crate::world::terrain::Dimension;
    use glam::DVec3;

    #[test]
    fn a_capture_look_is_read_word_by_word() {
        let look = |kind, spec: &str| {
            let mut m = Mob::new(kind, DVec3::ZERO, 0.0);
            m.pose_monster_for_capture(spec).then_some(m)
        };
        let m = look(MobKind::Shulker, "light_blue:open:side").unwrap();
        let s = m.shulker.as_ref().unwrap();
        assert_eq!((s.color, s.amount, s.peek), (Some(crate::color::DyeColor::LightBlue), 1.0, 100));
        assert_eq!(m.anim.monster.held_turn, 90.0);
        assert_eq!(look(MobKind::Slime, "4:quarter").unwrap().size, 4);
        assert!(look(MobKind::SulfurCube, "1").unwrap().baby);
        assert!(super::super::wither::powered(&look(MobKind::Wither, "armored").unwrap()));
        assert!(super::super::wither::powered(&look(MobKind::Wither, "charging").unwrap()));
        assert!(look(MobKind::Slime, "3").is_none() && look(MobKind::Warden, "open").is_none());
        assert!(look(MobKind::Pig, "side").is_none());
    }

    /// `--still-mobs` holds a wither's charge, a shulker's lid and a dragon
    /// where a capture put them.
    #[test]
    fn still_mobs_hold_bosses_and_lids() {
        let mut e = Entities::new(5);
        for (kind, look, x) in
            [(MobKind::Wither, "charging", 0.5), (MobKind::Shulker, "open", 6.5), (MobKind::Shulker, "red", 8.5)]
        {
            e.spawn(kind, DVec3::new(x, 10.0, 0.5));
            assert!(e.mobs.last_mut().unwrap().pose_monster_for_capture(look));
        }
        let at = DVec3::new(0.5, 40.0, 20.5);
        e.wild_dragons.spawn_for_capture(at, 90.0, 0);
        e.wild_dragons.spawn_for_capture(at, 90.0, 70);
        e.still = Some(DVec3::new(2.5, 12.0, -8.0));
        let c = Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            players: vec![Target::new(PlayerId::HOST, DVec3::new(2.5, 10.0, -8.0), false)],
            daylight: 1.0,
            spawning: false,
            raining: false,
            dimension: Dimension::Overworld,
        };
        for _ in 0..100 {
            e.snapshot_positions();
            e.update(0.05, &Grid::flat(10), &c);
        }
        assert_eq!(e.mobs[0].wither.as_ref().unwrap().invul, crate::entity::wither::INVULNERABLE_TICKS);
        assert_eq!([1, 2].map(|i| e.mobs[i].shulker().unwrap().amount), [1.0, 0.0]);
        let of = |i: usize| {
            let d = &e.wild_dragons.dragons[i].dragon;
            (d.pos, d.phase, d.death_ticks, d.latency(0).0, d.latency(10).0)
        };
        assert_eq!(of(0), (at, Phase::Hovering, 0, 90.0, 80.0));
        assert_eq!(of(1), (at, Phase::Dying, 70, 90.0, 80.0));
    }
}
