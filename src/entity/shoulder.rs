//! v1.0 second gap round R11f: parrots on a player's shoulders as Java 26.3
//! keeps them. `ShoulderRidingEntity.setEntityOnShoulder` saves the parrot
//! and discards it; `ServerPlayer` holds the saved entity in
//! `shoulderEntityLeft`/`Right` (saved as `ShoulderEntityLeft`/`Right`),
//! and `removeEntitiesOnShoulder` makes new entities from them 0.7 above the
//! player's feet. The player model draws them (`ParrotOnShoulderLayer`).
//!
//! Here the records sit in [`crate::session::Session::shoulders`] and
//! [`Entities::shoulder_pass`] runs once a tick for each player after the
//! entity tick: the landing (`LandOnOwnersShoulderGoal.tick`, whose wish
//! [`crate::entity::mob`]'s parrot goal raises), `handleShoulderEntities`
//! (the shoulder ambient and the release conditions) and the releases
//! `hurtServer`, `die`, `setGameMode(SPECTATOR)` and `startAutoSpinAttack`
//! ask for. Saves before R11f kept a perched parrot as an entity with its
//! `perched` side; the pass moves such a parrot onto its owner's shoulder.
use glam::DVec3;
use serde_json::{Value, json};

use super::{Entities, EntityEvent, MobKind, MobSound, Target};

/// One player's shoulders.
#[derive(Clone, Debug, PartialEq)]
pub struct Shoulders {
    /// `shoulderEntityLeft` and `shoulderEntityRight`: the saved parrot
    /// ([`super::nether::save_mob`]), or `None` (Java's empty tag).
    pub records: [Option<Value>; 2],
    /// The variants the player model draws (`DATA_SHOULDER_PARROT_LEFT`/
    /// `RIGHT`); on a LAN client only these arrive.
    pub variants: [Option<u8>; 2],
    /// Ticks since `timeEntitySatOnShoulder` (not saved: after a load it
    /// is long ago, as Java's 0).
    sat: u32,
    /// The last tick's `isAlive`, spectating, Riptide spin and hurt
    /// cooldown, for the one-off releases of `die`, `setGameMode`,
    /// `startAutoSpinAttack` and `hurtServer`.
    seen: Option<(bool, bool, bool, Option<f32>)>,
}

impl Default for Shoulders {
    fn default() -> Self {
        Self { records: [None, None], variants: [None, None], sat: u32::MAX, seen: None }
    }
}

/// The parrot variant of a saved parrot.
fn variant_of(record: &Value) -> Option<u8> {
    (record["kind"] == "parrot").then(|| record["animal"]["variant"].as_u64().unwrap_or(0).min(4) as u8)
}

impl Shoulders {
    pub fn is_empty(&self) -> bool {
        self.records.iter().all(Option::is_none)
    }

    fn set(&mut self, side: usize, record: Option<Value>) {
        self.variants[side] = record.as_ref().and_then(variant_of);
        self.records[side] = record;
    }

    /// `ShoulderEntityLeft`/`Right`, written only when held (as Java).
    pub fn save(&self) -> Value {
        let mut v = json!({});
        for (key, record) in ["left", "right"].into_iter().zip(&self.records) {
            if let Some(r) = record {
                v[key] = r.clone();
            }
        }
        v
    }

    /// Reads [`Self::save`]'s value; anything that isn't a saved mob is an
    /// empty shoulder.
    pub fn load(v: &Value) -> Self {
        let mut s = Self::default();
        for (side, key) in ["left", "right"].into_iter().enumerate() {
            let r = &v[key];
            if r.is_object() && r["kind"].is_string() {
                s.set(side, Some(r.clone()));
            }
        }
        s
    }

    /// The shoulders as other players see them (LAN): the variants.
    pub fn view(&self) -> Value {
        json!(self.variants)
    }

    /// A LAN client's copy of another player's shoulders.
    pub fn set_view(&mut self, v: &Value) {
        for (side, slot) in self.variants.iter_mut().enumerate() {
            *slot = v.get(side).and_then(Value::as_u64).map(|n| n.min(4) as u8);
        }
    }

    /// R11f: the parrot at `index` in `entities` straight onto the first
    /// free shoulder, owned by `owner` (the capture scenes' `shoulder`
    /// spec). False, and the parrot left where it is, when it isn't a
    /// parrot or both shoulders are taken.
    pub fn seat_parrot(&mut self, entities: &mut Entities, index: usize, owner: super::PlayerId) -> bool {
        let Some(side) = (0..2).find(|&side| self.records[side].is_none()) else { return false };
        if entities.mobs.get(index).is_none_or(|m| m.kind != MobKind::Parrot) {
            return false;
        }
        let mut m = entities.mobs.remove(index);
        if let Some(a) = m.animal.as_mut() {
            a.owner = Some(owner);
            a.perched = None;
        }
        self.set(side, Some(super::nether::save_mob(&m)));
        self.sat = 0;
        true
    }

    /// `ServerPlayer.setEntityOnShoulder`: refused while riding, off the
    /// ground, in water or in powder snow, and with both shoulders taken.
    fn seat(&self, t: &Target) -> Option<usize> {
        if t.passenger || !t.on_ground || t.in_water || t.in_powder_snow {
            return None;
        }
        (0..2).find(|&side| self.records[side].is_none())
    }
}

impl Entities {
    /// R11f: one tick of `t`'s shoulders (see the module docs).
    pub fn shoulder_pass(&mut self, t: &Target, shoulders: &mut Shoulders, events: &mut Vec<EntityEvent>) {
        shoulders.sat = shoulders.sat.saturating_add(1);
        // Landing: a parrot whose `LandOnOwnersShoulderGoal` ticked and
        // whose box touches the owner's; a parrot from an older save still
        // perched on its owner.
        if t.alive {
            let mut i = 0;
            while i < self.mobs.len() {
                let m = &self.mobs[i];
                let Some(a) = m.animal.as_ref().filter(|a| m.kind == MobKind::Parrot && a.owner == Some(t.id)) else {
                    i += 1;
                    continue;
                };
                let legacy = a.perched.is_some();
                let wants = m.goals.parrot.wants_shoulder && m.alive();
                let (lo, hi) = m.aabb();
                let w = DVec3::new(t.shape.half_width, 0.0, t.shape.half_width);
                let (tlo, thi) = (t.pos - w, t.pos + w + DVec3::Y * t.shape.height);
                let touching = lo.cmplt(thi).all() && hi.cmpgt(tlo).all();
                let side = if legacy {
                    (0..2).find(|&side| shoulders.records[side].is_none())
                } else if wants && touching {
                    shoulders.seat(t)
                } else {
                    None
                };
                match side {
                    Some(side) => {
                        // `discard`, keeping the other mobs' order.
                        let mut m = self.mobs.remove(i);
                        if let Some(a) = m.animal.as_mut() {
                            a.perched = None;
                        }
                        shoulders.set(side, Some(super::nether::save_mob(&m)));
                        if !legacy {
                            shoulders.sat = 0;
                        }
                    }
                    None => {
                        if legacy {
                            // No free shoulder: it flies off as before.
                            let m = &mut self.mobs[i];
                            m.animal.as_mut().unwrap().perched = None;
                            m.pos = t.pos + DVec3::Y * f64::from(0.7_f32);
                            m.vel = DVec3::ZERO;
                        }
                        i += 1;
                    }
                }
            }
        }
        if shoulders.is_empty() {
            shoulders.seen = Some((t.alive, t.spectator, t.spin_attack, t.last_hurt));
            return;
        }
        // `handleShoulderEntities`: each parrot's call, one tick in 200: an
        // imitation of a nearby mob first (`imitateNearbyMobs`, 0.7), else
        // `Parrot.getAmbient` (off Peaceful one call in 1000 imitates any
        // mob it knows) at volume 1, at the player in their category.
        if t.alive {
            for record in shoulders.records.iter().flatten() {
                if record["silent"] == true || self.rng.next_int(200) != 0 {
                    continue;
                }
                let sound = match self.shoulder_imitation(t) {
                    Some(imitated) => imitated,
                    None => Some(self.shoulder_ambient()),
                };
                // An imitated mob may have nothing to say (the happy ghast).
                if let Some(sound) = sound {
                    events.push(EntityEvent::ShoulderSound { sound, pos: t.pos });
                }
            }
        }
        let (was_alive, was_spectator, was_spinning, last_hurt) =
            shoulders.seen.unwrap_or((t.alive, t.spectator, t.spin_attack, None));
        let died = was_alive && !t.alive;
        let spectated = !was_spectator && t.spectator;
        let spun = !was_spinning && t.spin_attack;
        let hurt = t.last_hurt.is_some() && t.last_hurt != last_hurt;
        let leave = t.alive && (t.fall_distance > 0.5 || t.in_water || t.flying || t.sleeping || t.in_powder_snow);
        shoulders.seen = Some((t.alive, t.spectator, t.spin_attack, t.last_hurt));
        // `removeEntitiesOnShoulder`: only past 20 ticks on the shoulder.
        if (leave || died || spectated || spun || hurt) && shoulders.sat > 20 {
            for side in 0..2 {
                if let Some(record) = shoulders.records[side].take() {
                    self.respawn_shoulder(&record, t);
                }
                shoulders.set(side, None);
            }
        }
    }

    /// `respawnEntityOnShoulder`: the saved parrot as a new entity, owned by
    /// the player, 0.7 above their feet.
    fn respawn_shoulder(&mut self, record: &Value, t: &Target) {
        let Some(mut m) = super::nether::load_mob(record) else { return };
        if let Some(a) = m.animal.as_mut() {
            a.owner = Some(t.id);
            a.perched = None;
        }
        m.pos = t.pos + DVec3::Y * f64::from(0.7_f32);
        m.previous_pos = m.pos;
        m.vel = DVec3::ZERO;
        // `addWithUUID`: its own id unless another entity took it meanwhile.
        if m.uid == 0 || self.mobs.iter().any(|o| o.uid == m.uid) {
            m.uid = 0;
        }
        self.mobs.push(m);
        self.ensure_mob_ids();
    }

    /// `Parrot.imitateNearbyMobs(level, player)`: one time in two, a random
    /// mob it can imitate within the player's box grown by 20.
    fn shoulder_imitation(&mut self, t: &Target) -> Option<Option<MobSound>> {
        if self.rng.next_int(2) != 0 {
            return None;
        }
        let w = DVec3::new(t.shape.half_width, 0.0, t.shape.half_width);
        let (lo, hi) = (t.pos - w - DVec3::splat(20.0), t.pos + w + DVec3::new(20.0, t.shape.height + 20.0, 20.0));
        let near: Vec<Option<crate::event_cues::Cue>> = self
            .mobs
            .iter()
            .filter(|b| b.alive() && b.kind != MobKind::Parrot)
            .filter(|b| {
                let (a0, a1) = b.shape().aabb(b.pos);
                a0.cmplt(hi).all() && lo.cmplt(a1).all()
            })
            .filter_map(|b| super::pets::imitation(b.kind))
            .collect();
        if near.is_empty() {
            return None;
        }
        let pick = near[self.rng.next_int(near.len() as u32) as usize];
        let pitch = self.shoulder_pitch();
        Some(pick.map(|cue| MobSound::EventWith(cue, 700, pitch)))
    }

    /// `Parrot.getAmbient(level, random)`.
    fn shoulder_ambient(&mut self) -> MobSound {
        if self.difficulty != crate::simulation::difficulty::Difficulty::Peaceful && self.rng.next_int(1000) == 0 {
            let all: Vec<_> = super::pets::imitations().collect();
            let pick = all[self.rng.next_int(all.len() as u32) as usize];
            let pitch = self.shoulder_pitch();
            // The happy ghast's is empty: a call of silence.
            return MobSound::EventWith(
                pick.unwrap_or(crate::event_cues::Cue::ParrotImitateZombie),
                if pick.is_some() { 1000 } else { 0 },
                pitch,
            );
        }
        MobSound::Ambient(MobKind::Parrot)
    }

    /// `Parrot.getPitch`: `(r - r) × 0.2 + 1`, in thousandths.
    fn shoulder_pitch(&mut self) -> u16 {
        let spread = self.rng.next_f32() - self.rng.next_f32();
        (1000.0 + spread * 200.0).round() as u16
    }
}

#[cfg(test)]
mod tests;
