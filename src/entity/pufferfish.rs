//! v1.0 second gap round R16b: Java 26.3's `Pufferfish` puffing. Its
//! `PufferfishPuffGoal` runs while a living thing that scares it (a player
//! not in creative or spectator, or a mob not in
//! `#not_scary_for_pufferfish`) is within its box grown by 2; `tick` then
//! puffs it up to half (`blow_up`) at once and full 40 ticks on, and once
//! the goal stops lets it down to half after 60 ticks and flat after 100
//! (`blow_out`). Its box scales with the puff (`getScale`: 0.5, 0.7, 1 of
//! 0.7 × 0.7). While puffed it stings the mobs in its box grown by 0.3
//! (`touch`: `1 + puff` damage, Poison for `60 × puff` ticks and
//! `entity.puffer_fish.sting`) and the players whose box, grown by 1, 0.5
//! and 1, meets it (`playerTouch`, the sting sound played at the player).
//! The puff is saved (`PuffState`).
use super::{Ctx, Entities, EntityEvent, MobKind, MobSound, PlayerId};
use crate::event_cues::Cue;
use crate::physics::Shape;
use glam::DVec3;

/// `EntityTypes.PUFFERFISH`: 0.7 × 0.7.
pub const SIZE: f64 = 0.7;

/// `Pufferfish.getScale`.
pub fn scale(puff: u8) -> f64 {
    match puff {
        0 => 0.5,
        1 => 0.7,
        _ => 1.0,
    }
}

/// The pufferfish's box at this puff.
pub fn shape(puff: u8) -> Shape {
    let s = SIZE * scale(puff);
    Shape::new(s * 0.5, s)
}

/// `#not_scary_for_pufferfish`.
pub fn not_scary(kind: MobKind) -> bool {
    use MobKind as K;
    // v1.7 Track 2: a pack's `#not_scary_for_pufferfish`.
    if let Some(v) =
        crate::datapack::game_tags::entity(crate::datapack::game_tags::EntityTag::NotScaryForPufferfish, kind)
    {
        return v;
    }
    matches!(
        kind,
        K::Turtle
            | K::Guardian
            | K::ElderGuardian
            | K::Cod
            | K::Pufferfish
            | K::Salmon
            | K::TropicalFish
            | K::Dolphin
            | K::Squid
            | K::GlowSquid
            | K::Tadpole
            | K::Nautilus
            | K::ZombieNautilus
            | K::SulfurCube
    )
}

fn overlap((a0, a1): (DVec3, DVec3), (b0, b1): (DVec3, DVec3)) -> bool {
    a0.cmplt(b1).all() && b0.cmplt(a1).all()
}

fn grown((lo, hi): (DVec3, DVec3), by: DVec3) -> (DVec3, DVec3) {
    (lo - by, hi + by)
}

impl Entities {
    /// One tick (or several) of every pufferfish's puff goal, puffing and
    /// stings.
    pub(super) fn pufferfish_upkeep(&mut self, dt: f64, ctx: &Ctx, events: &mut Vec<EntityEvent>) {
        if !self.mobs.iter().any(|m| m.kind == MobKind::Pufferfish) {
            return;
        }
        let ticks = ((dt / 0.05).round() as u32).max(1);
        // Living things that scare a pufferfish: their boxes and who they are.
        let players: Vec<(PlayerId, (DVec3, DVec3))> =
            ctx.players.iter().filter(|t| t.alive && !t.spectator).map(|t| (t.id, t.shape.aabb(t.pos))).collect();
        let scary_players: Vec<(DVec3, DVec3)> = ctx
            .players
            .iter()
            .filter(|t| t.alive && !t.spectator && !t.invulnerable)
            .map(|t| t.shape.aabb(t.pos))
            .collect();
        let mut mobs: Vec<(u32, (DVec3, DVec3))> = self
            .mobs
            .iter()
            .filter(|m| m.alive() && !not_scary(m.kind))
            .map(|m| (m.uid, m.shape().aabb(m.pos)))
            .collect();
        // R16c: `PufferfishPuffGoal` looks for any `LivingEntity`, and an
        // armor stand is one outside `#not_scary_for_pufferfish`.
        mobs.extend(
            self.decor
                .iter()
                .filter(|d| !d.is_hanging() && !d.settings().marker)
                .map(|d| (u32::MAX, super::decor::STAND_SHAPE.aabb(d.pos))),
        );
        for i in 0..self.mobs.len() {
            let m = &mut self.mobs[i];
            if m.kind != MobKind::Pufferfish || !m.alive() || m.no_ai() {
                continue;
            }
            let silent = m.silent();
            let (uid, pos) = (m.uid, m.pos);
            for _ in 0..ticks {
                let Some(a) = m.aquatic.as_mut() else { break };
                let body = shape(a.puff).aabb(pos);
                // The goal selector's full update, every other tick:
                // `canUse` to start, `canContinueToUse` (the same test) to go on.
                a.puff_parity = !a.puff_parity;
                if a.puff_parity {
                    let near = grown(body, DVec3::splat(2.0));
                    let scared = scary_players.iter().any(|b| overlap(near, *b))
                        || mobs.iter().any(|(u, b)| *u != uid && overlap(near, *b));
                    if scared && a.inflate == 0 {
                        a.inflate = 1;
                        a.deflate = 0;
                    } else if !scared && a.inflate > 0 {
                        a.inflate = 0;
                    }
                }
                // `Pufferfish.tick`.
                let mut cue = None;
                if a.inflate > 0 {
                    if a.puff == 0 {
                        cue = Some(Cue::PufferFishBlowUp);
                        a.puff = 1;
                    } else if a.inflate > 40 && a.puff == 1 {
                        cue = Some(Cue::PufferFishBlowUp);
                        a.puff = 2;
                    }
                    a.inflate += 1;
                } else if a.puff != 0 {
                    if a.deflate > 60 && a.puff == 2 {
                        cue = Some(Cue::PufferFishBlowOut);
                        a.puff = 1;
                    } else if a.deflate > 100 && a.puff == 1 {
                        cue = Some(Cue::PufferFishBlowOut);
                        a.puff = 0;
                    }
                    a.deflate += 1;
                }
                let puff = a.puff;
                let height = shape(puff).height;
                if let Some(cue) = cue.filter(|_| !silent) {
                    events.push(EntityEvent::Sound { sound: MobSound::Event(cue), pos: pos + DVec3::Y * height * 0.5 });
                }
                if puff == 0 {
                    continue;
                }
                // `aiStep`'s `touch` and the players' `playerTouch`.
                let body = shape(puff).aabb(pos);
                let reach = grown(body, DVec3::splat(0.3));
                for (target, b) in &mobs {
                    if *target != uid && overlap(reach, *b) {
                        events.push(EntityEvent::MobHit {
                            target: *target,
                            attacker: uid,
                            damage: 1.0 + f32::from(puff),
                            knockback: DVec3::ZERO,
                            melee: true,
                        });
                    }
                }
                for (player, b) in &players {
                    if overlap(grown(*b, DVec3::new(1.0, 0.5, 1.0)), body) {
                        events.push(EntityEvent::PlayerSting {
                            player: *player,
                            damage: 1.0 + f32::from(puff),
                            cause: crate::simulation::damage::Cause::PUFFERFISH,
                            poison: 60 * u32::from(puff),
                        });
                    }
                }
            }
        }
    }

    /// R16b: `Pufferfish.touch` after a sting hurt mob `target`: Poison for
    /// `60 × puff` ticks and the sting sound at the fish.
    pub(super) fn pufferfish_stung(&mut self, target: usize, attacker: u32, events: &mut Vec<EntityEvent>) {
        let Some(fish) = self.mobs.iter().find(|m| m.uid == attacker && m.kind == MobKind::Pufferfish) else { return };
        let puff = fish.aquatic.as_ref().map_or(0, |a| a.puff);
        let at = fish.pos + DVec3::Y * shape(puff).height * 0.5;
        let silent = fish.silent();
        if puff == 0 {
            return;
        }
        let m = &mut self.mobs[target];
        if m.kind.accepts_potion_effect(crate::simulation::effects::Effect::Poison) {
            m.effects.add(crate::simulation::effects::Effect::Poison, 0, 60 * u32::from(puff));
        }
        if !silent {
            events.push(EntityEvent::Sound { sound: MobSound::Event(Cue::PufferFishSting), pos: at });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::{Entities, Target};
    use crate::world::terrain::Dimension;

    fn ctx(p: DVec3) -> Ctx {
        Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            players: vec![Target::new(PlayerId(7), p, true)],
            daylight: 1.0,
            spawning: false,
            raining: false,
            dimension: Dimension::Overworld,
        }
    }

    fn cues(events: &[EntityEvent]) -> Vec<Cue> {
        events
            .iter()
            .filter_map(|e| match e {
                EntityEvent::Sound { sound: MobSound::Event(c), .. } => Some(*c),
                _ => None,
            })
            .collect()
    }

    fn fish() -> Entities {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Pufferfish, DVec3::ZERO);
        e.ensure_mob_ids();
        e
    }

    fn puff(e: &Entities) -> u8 {
        e.mobs[0].aquatic.as_ref().unwrap().puff
    }

    /// R16c: an armor stand is a `LivingEntity` outside
    /// `#not_scary_for_pufferfish`, so one within reach puffs it up too.
    #[test]
    fn an_armor_stand_scares_a_pufferfish() {
        let mut e = fish();
        let far = ctx(DVec3::new(30.0, 0.0, 0.0));
        let mut ev = vec![];
        e.pufferfish_upkeep(0.05, &far, &mut ev);
        assert_eq!(puff(&e), 0);
        e.decor.push(crate::entity::decor::Decor::dispensed_stand(glam::IVec3::new(1, 0, 0), 0.0));
        e.pufferfish_upkeep(0.05, &far, &mut ev);
        e.pufferfish_upkeep(0.05, &far, &mut ev);
        assert_eq!(puff(&e), 1, "{ev:?}");
    }

    /// `Pufferfish.tick`: half puffed at once, full after 40 more ticks;
    /// once nothing scares it, half after 61 ticks and flat after 101, each
    /// step with its sound; the box follows (`getScale`).
    #[test]
    fn pufferfish_puff_up_and_down_on_java_s_timers() {
        let mut e = fish();
        assert_eq!(e.mobs[0].shape().height, 0.35);
        let near = ctx(DVec3::new(2.0, 0.0, 0.0));
        let mut ev = vec![];
        e.pufferfish_upkeep(0.05, &near, &mut ev);
        assert_eq!((puff(&e), cues(&ev)), (1, vec![Cue::PufferFishBlowUp]));
        assert!((e.mobs[0].shape().height - 0.49).abs() < 1e-9);
        let mut ticks = 1;
        while puff(&e) == 1 {
            ev.clear();
            e.pufferfish_upkeep(0.05, &near, &mut ev);
            ticks += 1;
        }
        assert_eq!((ticks, puff(&e), cues(&ev)), (41, 2, vec![Cue::PufferFishBlowUp]));
        assert_eq!(e.mobs[0].shape().height, 0.7);
        // The player leaves: the goal stops on the next selector update.
        let far = ctx(DVec3::new(30.0, 0.0, 0.0));
        let mut steps = vec![];
        let mut since = None;
        for _ in 0..200 {
            ev.clear();
            let before = puff(&e);
            e.pufferfish_upkeep(0.05, &far, &mut ev);
            let a = e.mobs[0].aquatic.as_ref().unwrap();
            if since.is_none() && a.inflate == 0 {
                since = Some(0);
            }
            if let Some(s) = since.as_mut() {
                *s += 1;
            }
            if a.puff != before {
                steps.push((since.unwrap(), a.puff, cues(&ev)));
            }
        }
        assert_eq!(steps, [(62, 1, vec![Cue::PufferFishBlowOut]), (102, 0, vec![Cue::PufferFishBlowOut])]);
        // A spectator or a creative player doesn't scare it.
        let mut e = fish();
        let mut quiet = ctx(DVec3::new(1.0, 0.0, 0.0));
        quiet.players[0].invulnerable = true;
        e.pufferfish_upkeep(0.05, &quiet, &mut ev);
        assert_eq!(puff(&e), 0);
    }

    /// `playerTouch` and `touch`: a puffed fish stings a player whose box,
    /// grown by 1, 0.5 and 1, meets it, and scary mobs within 0.3 of it,
    /// for `1 + puff` and `60 × puff` ticks of Poison; other fish are safe.
    #[test]
    fn puffed_pufferfish_sting_players_and_scary_mobs() {
        let mut e = fish();
        e.spawn(MobKind::Pig, DVec3::new(0.6, 0.0, 0.0));
        e.spawn(MobKind::Cod, DVec3::new(-0.4, 0.0, 0.0));
        e.ensure_mob_ids();
        let (pig, cod) = (e.mobs[1].uid, e.mobs[2].uid);
        let near = ctx(DVec3::new(1.2, 0.0, 0.0));
        let mut ev = vec![];
        e.pufferfish_upkeep(0.05, &near, &mut ev);
        assert!(ev.iter().any(|e| matches!(e, EntityEvent::PlayerSting { damage: 2.0, poison: 60, .. })));
        assert!(ev.iter().any(|e| matches!(e, EntityEvent::MobHit { target, damage: 2.0, .. } if *target == pig)));
        assert!(!ev.iter().any(|e| matches!(e, EntityEvent::MobHit { target, .. } if *target == cod)));
        // The sting that hurts poisons the mob and sounds at the fish.
        let fish_uid = e.mobs[0].uid;
        let mut out = vec![];
        e.pufferfish_stung(1, fish_uid, &mut out);
        assert!(e.mobs[1].effects.has(crate::simulation::effects::Effect::Poison));
        assert_eq!(cues(&out), [Cue::PufferFishSting]);
    }

    /// `PuffState` is saved (here only while puffed) and read back,
    /// at most 2.
    #[test]
    fn the_puff_survives_save_and_reload() {
        let mut e = fish();
        let flat = crate::entity::nether::save_mob(&e.mobs[0]);
        assert!(flat.get("puff_state").is_none(), "written only while puffed");
        e.mobs[0].aquatic.as_mut().unwrap().puff = 2;
        let v = crate::entity::nether::save_mob(&e.mobs[0]);
        assert_eq!(v["puff_state"], 2);
        let back = crate::entity::nether::load_mob(&v).unwrap();
        assert_eq!(back.aquatic.as_ref().unwrap().puff, 2);
        assert_eq!(back.shape().height, 0.7);
        let mut odd = v.clone();
        odd["puff_state"] = serde_json::json!(9);
        assert_eq!(crate::entity::nether::load_mob(&odd).unwrap().aquatic.unwrap().puff, 2);
        assert_eq!(crate::entity::nether::load_mob(&flat).unwrap().aquatic.unwrap().puff, 0, "an older save is flat");
    }
}
