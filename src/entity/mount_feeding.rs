//! v1.14 Track 5: hand-feeding a horse, donkey, mule, zombie horse, llama
//! or trader llama (`AbstractHorse.fedFood` with `AbstractHorse.` and
//! `Llama.handleEating`). One bite can start love, heal, grow a foal and
//! raise the temper together, in Java's order, and uses up one item. Food
//! that does none of them is left alone, and the click passes on without
//! seating the player.
use super::*;
use crate::item::Item;

/// The kinds whose food goes through [`Entities::feed_mount`]. Camels
/// (`Camel.handleEating`) keep their own rule in [`mounts`].
pub(super) fn feeds(kind: MobKind) -> bool {
    kind.is_llama() || matches!(kind, MobKind::Horse | MobKind::Donkey | MobKind::Mule | MobKind::ZombieHorse)
}

/// The foods `handleEating` calls `setInLove` for: a horse's golden ones,
/// a llama's hay.
fn loved(kind: MobKind, item: Item) -> bool {
    if kind.is_llama() {
        item == Item::from_block(crate::world::block::Block::HAY_BALE)
    } else {
        matches!(item, Item::GOLDEN_CARROT | Item::GOLDEN_APPLE | Item::ENCHANTED_GOLDEN_APPLE)
    }
}

/// `getEatingSound`.
fn eating(m: &Mob) -> Option<crate::event_cues::Cue> {
    use crate::event_cues::Cue;
    Some(match m.kind {
        MobKind::Horse if m.baby => Cue::BabyHorseEat,
        MobKind::Horse => Cue::HorseEat,
        MobKind::Donkey => Cue::DonkeyEat,
        MobKind::Mule => Cue::MuleEat,
        MobKind::ZombieHorse => Cue::ZombieHorseEat,
        k if k.is_llama() => Cue::LlamaEat,
        _ => return None,
    })
}

impl Entities {
    /// `isFood` and `fedFood` for `player` holding `item` at mob `index`,
    /// which nobody rides: `Some(true)` when it ate one, `Some(false)` when
    /// the food did nothing, `None` when it isn't its food.
    pub(super) fn feed_mount(&mut self, index: usize, item: Item, player: PlayerId) -> Option<bool> {
        let m = self.mobs.get_mut(index)?;
        let kind = m.kind;
        if !feeds(kind) || !m.alive() || !mounts::is_food(kind, item) {
            return None;
        }
        // A pack can add an item `handleEating` has no line for.
        let Some((heal, temper, growth)) = mounts::food(kind, item) else { return Some(false) };
        let max_health = m.max_health();
        let s = m.mount.as_mut()?;
        let mut used = false;
        let mut hearts = false;
        if loved(kind, item) && s.tame && m.age == 0 && !m.baby {
            // `isInLove`. A mule can't breed but falls in love all the same.
            let love = m.animal.as_ref().map_or(s.love > 0, |a| a.love > 0.0);
            if !love {
                match m.animal.as_mut() {
                    Some(a) => {
                        a.love = animals::LOVE_SECONDS;
                        a.love_by = Some(player);
                    }
                    None => s.love = (animals::LOVE_SECONDS * 20.0) as u16,
                }
                (used, hearts) = (true, true);
            }
        }
        // `canHealNaturally`.
        if heal > 0.0 && m.health > 0.0 && m.health < max_health {
            m.health = (m.health + heal).min(max_health);
            used = true;
        }
        let grew = m.baby && growth > 0 && !m.age_locked && !undead_mounts::undead(kind);
        if grew {
            m.age_up(growth / 20, false);
            used = true;
        }
        let s = m.mount.as_mut()?;
        let max = mounts::max_temper(kind);
        if temper > 0 && (used || !s.tame) && s.temper < max {
            s.temper = s.temper.saturating_add(temper).min(max);
            used = true;
        }
        if !used {
            return Some(false);
        }
        // A fed animal has always been kept; a trader llama still leaves.
        m.persistent |= kind != MobKind::TraderLlama;
        if mounts::rears(kind) {
            s.open_mouth();
        }
        let (pos, shape, source) = (m.pos, m.shape(), warden::mob_source(m));
        // `AbstractHorse.handleEating` posts `eat`; `Llama`'s doesn't.
        if !kind.is_llama() {
            self.sculk.post(pos, crate::world::vibration::GameEvent::Eat, source, None);
        }
        if let Some(cue) = eating(&self.mobs[index]) {
            let sound = MobSound::Event(cue);
            self.pending_sounds.push(EntityEvent::Sound { sound, pos: pos + DVec3::Y });
        }
        if grew {
            // One spark around the foal: `getRandomX(1)`, `getRandomY() + 0.5`.
            use crate::particles::{Burst, Kind, Request};
            let half = shape.height * 0.5;
            let mut spark = Burst::new(Kind::HappyVillager, pos + DVec3::Y * (half + 0.5), 1);
            spark.spread = DVec3::new(shape.half_width * 2.0, half, shape.half_width * 2.0);
            self.particles.push(Request::Burst(spark));
        }
        if hearts {
            self.animal_hearts(index);
        }
        Some(true)
    }
}
