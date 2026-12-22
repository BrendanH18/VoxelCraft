//! v1.14 Track 11: a monster's or boss's look for the capture scenes.

use glam::DVec3;

use super::dragon::{DEATH_TICKS, Phase, Wild};
use super::model::skins::DYE_NAMES;
use super::{Mob, MobKind};

impl Wild {
    /// `--spawn-dragon`: a dragon hovering at `pos` with Java yaw `yaw`, or
    /// `death` ticks into its death.
    pub fn spawn_for_capture(&mut self, pos: DVec3, yaw: f32, death: u32) {
        self.spawn(pos, yaw);
        let Some(w) = self.dragons.last_mut().filter(|_| death > 0) else { return };
        (w.dragon.phase, w.dragon.health) = (Phase::Dying, 0.0);
        w.dragon.death_ticks = death.min(DEATH_TICKS - 1);
    }
}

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
        assert!(look(MobKind::Slime, "3").is_none() && look(MobKind::Warden, "open").is_none());
        assert!(look(MobKind::Pig, "side").is_none());
        let mut wild = Wild::default();
        wild.spawn_for_capture(DVec3::Y, 90.0, 0);
        wild.spawn_for_capture(DVec3::Y, 90.0, 120);
        let of = |i: usize| (wild.dragons[i].dragon.phase, wild.dragons[i].dragon.death_ticks);
        assert_eq!((of(0), of(1)), ((Phase::Hovering, 0), (Phase::Dying, 120)));
    }
}
