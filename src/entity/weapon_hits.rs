//! v0.16 Track D weapon effects on mobs: spear stabs (`Player.stabAttack`
//! from the jab and the charged attack), the mace smash's area knockback
//! (`MaceItem.knockback`) and Wind Burst's push on nearby mobs.

use glam::DVec3;

use super::{Entities, MobKind, PlayerId};
use crate::inventory::Stack;
use crate::knockback::{Push, TICK_RATE};

/// One `Player.stabAttack` on a mob.
#[derive(Clone, Copy, Debug)]
pub struct Stab {
    /// The live hand for this target. An earlier stab in the same sweep
    /// can have broken the spear without cancelling the remaining hits.
    pub held: Option<Stack>,
    /// Damage before the enchantment bonus, when the stab deals damage.
    pub damage: Option<f32>,
    pub knockback: bool,
    pub dismount: bool,
    /// The attacker's feet and Java yaw in degrees.
    pub origin: DVec3,
    pub yaw: f32,
    /// The attacker's eye and aim for a loaded sulfur cube's angled push.
    pub eye: DVec3,
    pub look: DVec3,
    /// Scales the enchantment bonus: the attack charge for a jab, 1 while
    /// charging (the item is in use in that hand).
    pub strength: f32,
    pub owner: PlayerId,
}

/// v1.0 gap Track 2b: what a mob's spear contact does to a mob
/// (`LivingEntity.stabAttack`), applied with the mob hits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MobStab {
    pub target: u32,
    pub attacker: u32,
    /// Damage before the target's Smite or Bane of Arthropods, when the
    /// contact deals damage.
    pub damage: Option<f32>,
    /// The attacker's feet (the hurt push's source) and Java yaw.
    pub origin: DVec3,
    pub yaw: f32,
    /// The 0.4 push along `yaw`, and the attack knockback after it.
    pub knockback: bool,
    pub extra: f32,
    pub dismount: bool,
    /// A loaded cube needs the angle at contact, before either mob moves.
    pub cube: Option<CubeContact>,
    /// Use tick of a contact still waiting for the hurt hook's decision.
    pub pending: Option<u32>,
}

/// The loaded cube's position and the attacker's aim when the ray hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CubeContact {
    pub pos: DVec3,
    pub eye: DVec3,
    pub look: DVec3,
    /// LivingEntity passes the enchanted damage even on a shove alone.
    pub power: f32,
}

/// What a stab did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stabbed {
    /// Something happened (`stabAttack` returned true).
    pub affected: bool,
    /// The damage attempt was accepted, including hits absorbed in full.
    pub hurt: bool,
    pub killed: Option<MobKind>,
    /// The extra knockback ran, so the attacker slows and stops sprinting.
    pub knocked: bool,
}

impl Entities {
    /// Mobs a spear reaches (`ProjectileUtil.getHitEntitiesAlong`): every eligible
    /// mob whose box, grown by `margin`, crosses the segment from `eye +
    /// look * min` to `eye + look * (max + movement along the look)`, and
    /// nearer than `block` (the first block the ray from the eye hits), by
    /// distance from the eye.
    #[allow(clippy::too_many_arguments)]
    pub fn spear_targets<W: crate::physics::BlockSource + ?Sized>(
        &self,
        world: &W,
        eye: DVec3,
        look: DVec3,
        range: crate::weapons::spear::Range,
        along: f64,
        block: Option<f64>,
        except: Option<u32>,
    ) -> Vec<usize> {
        let Some((from, span)) = crate::weapons::spear::segment(eye, look, range, along, block) else {
            return Vec::new();
        };
        let mut hits: Vec<(usize, f64)> = self
            .mobs
            .iter()
            .enumerate()
            .filter(|(_, m)| m.alive() && Some(m.uid) != except)
            .filter(|(_, m)| {
                // PiercingWeapon.canHitEntity runs before damage, even for
                // Creative. Trap protection is Entity.invulnerableTime,
                // separate from the ordinary hurt cooldown. Primed sulfur
                // cubes override isInvulnerableToPiercingWeapon.
                let invulnerable =
                    m.saved_flags().has(super::flags::Flag::Invulnerable) || m.undead_mount.protection > 0.;
                !invulnerable || m.sulfur_cube.as_ref().is_some_and(|s| s.primed())
            })
            .filter_map(|(i, m)| {
                // v1.0 gap Track 2c: the margin's block check
                // (`getManyEntityHitResult`).
                let (min, max) = m.aabb();
                crate::weapons::spear::stab_hits(world, from, span, min, max, range.margin)
                    .then(|| (i, m.pos.distance_squared(eye)))
            })
            .collect();
        hits.sort_by(|a, b| a.1.total_cmp(&b.1));
        hits.into_iter().map(|(i, _)| i).collect()
    }

    /// PiercingWeapon.canHitEntity excludes the player's entire vehicle
    /// tree, including the mount itself and riders on other passengers.
    /// Keep the same snapshot for the charge's speed comparison.
    pub(crate) fn spear_mounts(
        &self,
        targets: &mut Vec<usize>,
        vehicle: Option<u32>,
    ) -> super::passengers::VehicleRoots {
        if targets.is_empty() || (vehicle.is_none() && targets.iter().all(|&i| self.mobs[i].riding.is_none())) {
            return Default::default();
        }
        let roots = self.vehicle_roots();
        let Some(vehicle) = vehicle else { return roots };
        let root = roots.root(vehicle);
        targets.retain(|&i| {
            let uid = self.mobs[i].uid;
            uid == 0 || roots.root(super::mounts::MOB_VEHICLE | uid) != root
        });
        roots
    }

    /// v1.0 gap Track 2d: the dragon parts a spear reaches, as
    /// [`Entities::spear_targets`] does for mobs: each `EnderDragonPart` is
    /// pickable (the dragon itself isn't), nearest the eye first. Java
    /// 26.4.1 `Level.getEntities` tests the parts individually. They don't
    /// inherit the parent's invulnerability for `PiercingWeapon.canHitEntity`.
    #[allow(clippy::too_many_arguments)]
    pub fn spear_dragon_parts<W: crate::physics::BlockSource + ?Sized>(
        &self,
        world: &W,
        eye: DVec3,
        look: DVec3,
        range: crate::weapons::spear::Range,
        along: f64,
        block: Option<f64>,
    ) -> Vec<super::dragon::Hit> {
        let boxes = super::dragon::Boxes::new(self.fight.as_ref(), &self.wild_dragons, &self.crystals);
        if boxes.is_empty() {
            return Vec::new();
        }
        let Some((from, span)) = crate::weapons::spear::segment(eye, look, range, along, block) else {
            return Vec::new();
        };
        let mut hits: Vec<(super::dragon::Hit, f64)> = boxes
            .list
            .iter()
            .filter(|(hit, ..)| hit.is_dragon())
            .filter(|&&(_, min, max)| crate::weapons::spear::stab_hits(world, from, span, min, max, range.margin))
            .map(|&(hit, min, max)| (hit, ((min + max) * 0.5).distance_squared(eye)))
            .collect();
        hits.sort_by(|a, b| a.1.total_cmp(&b.1));
        hits.into_iter().map(|(h, _)| h).collect()
    }

    /// The living parent of a pickable dragon part, for kinetic attacks
    /// and for identifying the entity to a player's attack listeners.
    pub(crate) fn dragon_parent(
        &self,
        hit: super::dragon::Hit,
    ) -> Option<(super::targets::Key, &super::dragon::Dragon)> {
        use super::{dragon::Hit, passing::Passing, targets::Key};
        match hit {
            Hit::Dragon(_) => Some((Key::Dragon, self.fight.as_ref()?.dragon.as_ref()?)),
            Hit::Wild(id, _) => {
                let (i, w) = self.wild_dragons.dragons.iter().enumerate().find(|(_, w)| w.id == id)?;
                Some((Key::Passing(Passing::Dragon(i)), &w.dragon))
            }
            Hit::Crystal(_) => None,
        }
    }

    /// `Player.stabAttack` on mob `index`: damage with the weapon's
    /// enchantment bonus scaled by `strength`, the two facing pushes,
    /// dismount and post-attack effects.
    pub fn stab_mob(&mut self, index: usize, stab: Stab) -> Stabbed {
        let level = crate::mining::weapon_extras(stab.held).0;
        self.stab_mob_with_knockback(index, stab, crate::knockback::attack_strength(0.0, u32::from(level), false))
            .unwrap_or_default()
    }

    /// The session's `getKnockback`, applied separately from the fixed
    /// facing push because each knockback halves the existing motion.
    /// Only a mod veto returns `None`. An ordinary miss still counts for
    /// the spear's contact cooldown.
    pub(crate) fn stab_mob_with_knockback(&mut self, index: usize, stab: Stab, extra: f32) -> Option<Stabbed> {
        use crate::enchant::Enchantment;

        let Some(target) = self.mobs.get(index).filter(|m| m.alive()) else { return Some(Stabbed::default()) };
        let (kind, pos, old_health) = (target.kind, target.pos, target.health);
        let enchants = stab.held.map_or(Default::default(), |s| s.active_enchants());
        let magic = crate::weapons::melee_enchantment_bonus(enchants, kind) * stab.strength;
        let damage = stab.damage.map(|base| base + magic);
        let fire = crate::mining::weapon_extras(stab.held).1;
        let mut out = Stabbed::default();
        if let Some(damage) = damage {
            (out.killed, out.hurt) = self.hurt_stab_target(index, &stab, damage)?;
            if let Some(kind) = out.killed {
                let burning = self.mobs[index].burning || fire > 0.0;
                self.drop_loot_with_fire(kind, pos, enchants.level(Enchantment::Looting), burning, true);
            }
        }
        // Both causeExtraKnockback calls are independent of hurtServer.
        // Player.stabAttack passes zero totalDamage when !dealsDamage.
        if stab.knockback {
            out.knocked = true;
            let total = damage.unwrap_or(0.0);
            let fixed = Push::facing(crate::knockback::DEFAULT_STRENGTH, stab.yaw);
            self.stab_push(index, &stab, total, fixed, false);
            if extra > 0.0 {
                self.stab_push(index, &stab, total, Push::facing(f64::from(extra), stab.yaw), true);
            }
        }
        let mut dismounted = false;
        // v1.8 Track 2: `#cannot_be_dismounted_by_item_usage`.
        if stab.dismount
            && self.mobs[index].riding.is_some()
            && crate::datapack::game_tags::spear_dismounts(self.mobs[index].kind)
        {
            self.mobs[index].riding = None;
            dismounted = true;
        }
        out.affected = out.hurt || stab.knockback || dismounted;
        if out.affected {
            // Player.stabAttack calls setLastHurtMob even on a shove alone.
            self.animals_owner_attack(index, stab.owner);
        }
        if out.hurt {
            // Player.itemAttackInteraction runs victim equipment effects
            // before the attacking stack's effects, only on wasHurt.
            self.stab_thorns(index, stab.owner, stab.origin);
            self.bane_slowness(index, enchants);
            if fire > 0.0 {
                self.mobs[index].ignite(fire);
            }
            if self.mobs[index].health < old_health {
                self.player_hurt_mob(index, stab.owner, out.killed.is_some());
            }
            // v1.14 Track 8: `Player.damageStatsAndHearts`.
            let left = if out.killed.is_some() { 0.0 } else { self.mobs[index].health };
            let middle = pos + DVec3::Y * self.mobs[index].shape().height * 0.5;
            if let Some(hearts) = crate::particles::damage_hearts(middle, old_health - left) {
                self.particles.push(hearts);
            }
            if magic > 0.0 {
                let shape = self.mobs[index].shape();
                let mut burst = crate::particles::Burst::new(
                    crate::particles::Kind::MagicCrit,
                    pos + DVec3::Y * shape.height * 0.5,
                    32,
                );
                burst.spread = DVec3::new(shape.half_width * 0.5, shape.height * 0.25, shape.half_width * 0.5);
                self.particles.push(crate::particles::Request::Tracking(burst));
            }
        }
        Some(out)
    }

    /// The damage part of Player.stabAttack. A mod veto cancels the whole
    /// contact, while a false hurtServer result still allows both pushes.
    fn hurt_stab_target(&mut self, index: usize, stab: &Stab, damage: f32) -> Option<(Option<MobKind>, bool)> {
        use crate::session::events::Blow;
        use crate::simulation::damage::{Cause, DamageTag};

        let mob = &mut self.mobs[index];
        // Allay.hurtServer refuses its liked player's damage. The allay
        // remains a valid target for the spear's pushes and dismount.
        if mob.allay.as_ref().is_some_and(|s| s.player == Some(stab.owner)) {
            return Some((None, false));
        }
        // Creaking.hurtServer accepts the first hit on a heart's protector
        // without losing health, then refuses hits for its eight-tick animation.
        if mob.creaking.as_ref().is_some_and(|s| s.home.is_some() && s.hit_cooldown > 0.0) {
            return Some((None, false));
        }
        // Player.createAttackSource reads the live hand. An earlier target
        // can have broken the spear, restoring player_attack and its hurt push.
        let cause = if stab.held.is_some_and(|s| crate::weapons::is_spear(s.item)) {
            Cause::PLAYER_SPEAR
        } else {
            Cause::PLAYER_ATTACK
        }
        .by(Some(super::trident::Owner::Player(stab.owner)));
        let hurt = (!cause.is(DamageTag::NoKnockback)).then(|| Push::hurt(stab.origin, mob.pos));
        if mob.sulfur_shrugs_off(cause.kind) {
            // SulfurCube.hurtServer accepts this before LivingEntity's
            // cooldown. Give mods their veto even during that cooldown.
            mob.expect_hit(cause.kind.id(), cause.by);
            let refused = mob.mods_refuse_hit(damage, true);
            mob.end_hit();
            if refused {
                return None;
            }
            if let Some(push) = hurt {
                self.stab_push(index, stab, damage, push, false);
            }
            return Some((None, true));
        }
        if mob.refused_by_mods(damage, cause.kind.id(), cause.by) {
            return None;
        }
        self.guardian_spikes(index, stab.owner);
        self.mobs[index].hit_cause = Some(cause);
        self.mobs[index].blow = Some(Blow { weapon: stab.held, ..Blow::new(cause.kind.id(), "player") });
        let result = self.hurt_by_player(index, damage, &[hurt, None], stab.owner);
        // A refused hit can return before take_damage consumes these.
        self.mobs[index].hit_cause = None;
        self.mobs[index].blow = None;
        Some(result)
    }

    /// SulfurCube.knockback adds motion based on the hit's damage and
    /// angle. Only the second facing push has comesFromEffect set.
    fn stab_push(&mut self, index: usize, stab: &Stab, damage: f32, push: Push, effect: bool) {
        let mob = &mut self.mobs[index];
        if mob.sulfur_has_block() {
            let multiplier = damage.sqrt() * if effect { push.strength as f32 * 0.25 } else { 1.0 };
            mob.sulfur_push(stab.eye, stab.look, stab.origin, multiplier, (push.x, push.z));
            let pos = mob.pos;
            self.sulfur_sound(super::sulfur_cube::Cue::Hit, pos);
        } else {
            mob.knock_back(push, &mut self.rng);
        }
    }

    fn stab_thorns(&mut self, index: usize, player: PlayerId, origin: DVec3) {
        use super::{EntityEvent, trident::Owner};
        use crate::simulation::damage::Cause;

        self.apply_stab_thorns(index, |entities, damage| {
            let mob = &entities.mobs[index];
            let away = (origin - mob.pos).with_y(0.0).normalize_or_zero();
            entities.pending_sounds.push(EntityEvent::PlayerHit {
                player,
                damage,
                knockback: ((away + DVec3::Y) * crate::knockback::DEFAULT_STRENGTH * TICK_RATE).as_vec3(),
                java: Some(crate::knockback::Hit::melee(mob.pos, origin, 0.0, 0.0)),
                cause: Cause::THORNS.by(Some(Owner::Mob(mob.uid))),
            });
        });
    }

    /// Java 26.4.1 thorns.json: each equipped stack rolls independently.
    /// On success it hurts the attacker, then takes two wear through Unbreaking.
    pub(super) fn apply_stab_thorns(&mut self, index: usize, mut reflect: impl FnMut(&mut Self, f32)) {
        use super::equipment::Slot;
        use crate::enchant::{Enchantment, wears};

        for slot in Slot::ALL {
            let Some(stack) = self.mobs[index].worn(slot) else { continue };
            let enchants = stack.active_enchants();
            let level = enchants.level(Enchantment::Thorns);
            if level == 0 || !self.rng.chance(0.15 * f32::from(level)) {
                continue;
            }
            let mut stack = *stack;
            let damage = self.rng.range(1.0, 5.0);
            reflect(self, damage);
            if let Some(max) = stack.durability() {
                let armor = stack.item.as_armor().is_some();
                let wear = if enchants.has(Enchantment::Unbreaking) {
                    (0..2).filter(|_| wears(enchants, armor, self.rng.next_f32())).count() as u16
                } else {
                    2
                };
                stack.damage = stack.damage.saturating_add(wear);
                self.mobs[index].set_worn(slot, (stack.damage < max).then_some(stack));
            }
        }
    }

    /// `MaceItem.knockback` around `centre`: every other living mob within
    /// 3.5 blocks (not the attacker's own tamed animals) is pushed away and
    /// up, skipping mob `target` if the smash struck one (a struck player
    /// isn't a mob). `heavy` doubles it (a fall of more than 5 blocks).
    pub fn smash_knockback_at(&mut self, centre: DVec3, target: Option<usize>, attacker: PlayerId, heavy: bool) {
        for (i, m) in self.mobs.iter_mut().enumerate() {
            if Some(i) == target || !m.alive() {
                continue;
            }
            let owned = m.animal.as_ref().is_some_and(|a| a.owner == Some(attacker));
            if owned || m.allay.as_ref().is_some_and(|s| s.player == Some(attacker)) {
                continue;
            }
            if let Some(push) = crate::weapons::mace::smash_push(centre, m.pos, heavy, m.knockback_resistance()) {
                m.vel += push * TICK_RATE;
            }
        }
    }

    /// Wind Burst's blast at `center` on the mobs around it (the attacker is
    /// pushed by its session): `ServerExplosion.hurtEntities` knockback with
    /// no damage. `exposure` gives each mob's share of the blast in view.
    pub fn wind_burst_mobs(&mut self, center: DVec3, multiplier: f32, exposure: impl Fn(DVec3, DVec3) -> f32) {
        use crate::weapons::mace;
        let reach = f64::from(mace::WIND_BURST_RADIUS) * 2.0;
        for m in &mut self.mobs {
            if m.ignores_explosion() || m.pos.distance_squared(center) > reach * reach {
                continue;
            }
            let Some(resistance) = m.explosion_push_resistance() else { continue };
            let (min, max) = m.aabb();
            if let Some(push) =
                mace::wind_burst_push(center, m.pos, m.look_eye(), exposure(min, max), multiplier, resistance)
            {
                m.vel += push * TICK_RATE;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::enchant::Enchantment;
    use crate::entity::{EntityEvent, equipment::Slot, trident::Owner};
    use crate::item::{ArmorMaterial, ArmorPiece, Item, Tier};
    use crate::simulation::damage::{Cause, DamageType};
    use crate::simulation::effects::Effect;

    fn contact(kind: MobKind) -> (Entities, Stab) {
        let mut e = Entities::new(7);
        e.spawn(kind, DVec3::Z * 3.0);
        let stab = Stab {
            held: Some(Stack::new(crate::weapons::spear(Tier::Iron), 1)),
            damage: Some(3.0),
            knockback: true,
            dismount: false,
            origin: DVec3::ZERO,
            yaw: 0.0,
            eye: DVec3::Y * crate::player::EYE_HEIGHT,
            look: DVec3::Z,
            strength: 1.0,
            owner: PlayerId(12),
        };
        (e, stab)
    }

    fn thorns(piece: ArmorPiece) -> Stack {
        let mut stack = Stack::new(Item::armor(piece, ArmorMaterial::Iron), 1);
        stack.enchants.set(Enchantment::Thorns, 7); // 15% per level, guaranteed for the test.
        stack
    }

    #[test]
    fn guardian_spikes_answer_damage_attempts_before_the_hurt_cooldown() {
        for kind in [MobKind::Guardian, MobKind::ElderGuardian] {
            let (mut e, stab) = contact(kind);
            for hurt in [true, false] {
                let out = e.stab_mob(0, stab);
                assert_ne!(e.mobs[0].uid, 0);
                let guardian = Some(Owner::Mob(e.mobs[0].uid));
                assert_eq!((out.hurt, out.knocked), (hurt, true));
                assert!(e.mobs[0].hit_cause.is_none() && e.mobs[0].blow.is_none());
                // Motion from the first push doesn't retract the spikes.
                let [EntityEvent::PlayerSting { player, damage, cause, poison }] = e.pending_sounds.as_slice() else {
                    panic!("{kind:?}: {:?}", e.pending_sounds);
                };
                assert_eq!(
                    (*player, *damage, *cause, *poison),
                    (stab.owner, 2.0, Cause::GUARDIAN_SPIKES.by(guardian), 0)
                );
                e.pending_sounds.clear();
            }
            assert!(e.stab_mob(0, Stab { damage: None, ..stab }).knocked);
            assert!(e.pending_sounds.is_empty(), "a push alone never calls Guardian.hurtServer");
            e.mobs[0].move_ctl.moving = true;
            e.mobs[0].vel = DVec3::ZERO;
            assert!(e.stab_mob(0, Stab { damage: Some(4.0), ..stab }).hurt);
            assert!(e.pending_sounds.is_empty(), "swimming retracts the spikes");
        }
    }

    #[test]
    fn a_heart_bound_creaking_accepts_only_the_first_stab_during_its_hurt_animation() {
        let (mut e, stab) = contact(MobKind::Creaking);
        e.mobs[0].creaking.as_mut().unwrap().home = Some(glam::IVec3::ZERO);
        e.mobs[0].set_worn(Slot::Head, Some(thorns(ArmorPiece::Helmet)));
        let health = e.mobs[0].health;
        assert!(e.stab_mob(0, stab).hurt);
        let next = e.stab_mob(0, stab);
        assert!(!next.hurt && next.knocked);
        assert_eq!(e.mobs[0].health, health);
        assert_eq!(e.mobs[0].worn(Slot::Head).unwrap().damage, 2);
    }

    #[test]
    fn a_broken_spear_restores_the_loaded_cubes_angled_hurt_push() {
        let (mut e, stab) = contact(MobKind::SulfurCube);
        // The block overrides an existing LivingEntity hurt cooldown.
        e.attack(0, DVec3::X, 4.0);
        assert!(e.mobs[0].cooldown_refuses(3.0));
        e.mobs[0].vel = DVec3::ZERO;
        assert!(e.sulfur_swallow(0, Stack::new(crate::world::block::Block::DIRT, 1)));
        let health = e.mobs[0].health;
        assert!(e.stab_mob(0, stab).hurt);
        let facing = e.mobs[0].vel;
        assert!(facing.z > 0.0);
        e.mobs[0].vel = DVec3::ZERO;
        assert!(e.stab_mob(0, Stab { held: None, ..stab }).hurt);
        // From directly in front, the default and fixed pushes coincide.
        assert!((e.mobs[0].vel - facing * 2.0).length() < 1e-6);
        assert_eq!(e.mobs[0].health, health);
    }

    #[test]
    fn bane_and_equipment_thorns_require_an_accepted_hit_even_when_absorbed() {
        let (mut e, mut stab) = contact(MobKind::Spider);
        stab.held.as_mut().unwrap().enchants.set(Enchantment::BaneOfArthropods, 1);
        e.mobs[0].persistent = true;
        e.mobs[0].set_worn(Slot::Chest, Some(thorns(ArmorPiece::Chestplate)));
        e.mobs[0].effects.add(Effect::Absorption, 2, 80);
        let health = e.mobs[0].health;
        assert!(e.stab_mob(0, stab).hurt);
        assert_eq!(e.mobs[0].health, health);
        assert!(e.mobs[0].effects.has(Effect::Slowness));
        let [EntityEvent::PlayerHit { player, damage, cause, .. }] = e.pending_sounds.as_slice() else {
            panic!("{:?}", e.pending_sounds);
        };
        assert_eq!((*player, *cause), (stab.owner, Cause::THORNS.by(Some(Owner::Mob(e.mobs[0].uid)))));
        assert!((1.0..=5.0).contains(damage));
        let mut loaded = Entities::new(9);
        loaded.load_nether_mobs(&e.nether_mobs_to_string());
        assert_eq!(loaded.mobs[0].effects.serialize(), e.mobs[0].effects.serialize());
        assert_eq!(loaded.mobs[0].worn(Slot::Chest).unwrap().damage, 2);
        e.pending_sounds.clear();
        e.mobs[0].effects = Default::default();
        for damage in [stab.damage, None] {
            let out = e.stab_mob(0, Stab { damage, ..stab });
            assert!(out.knocked && !out.hurt);
            assert!(!e.mobs[0].effects.has(Effect::Slowness));
            assert!(e.pending_sounds.is_empty());
            assert_eq!(e.mobs[0].worn(Slot::Chest).unwrap().damage, 2);
        }
    }

    #[test]
    fn lethal_stabs_trigger_thorns_only_on_gear_still_worn_after_drops() {
        let (mut e, stab) = contact(MobKind::Spider);
        let helmet = thorns(ArmorPiece::Helmet);
        let mut boots = thorns(ArmorPiece::Boots);
        boots.damage = boots.durability().unwrap() - 2;
        let m = &mut e.mobs[0];
        m.health = 1.0;
        m.set_worn(Slot::Head, Some(helmet));
        m.equipment.set_guaranteed_drop(Slot::Head);
        m.set_worn(Slot::Feet, Some(boots));
        m.equipment.set_drop_chance(Slot::Feet, 0.0);
        assert_eq!(e.stab_mob(0, stab).killed, Some(MobKind::Spider));
        assert!(e.items.iter().any(|drop| drop.stack == helmet));
        assert!(e.mobs[0].worn(Slot::Feet).is_none(), "the retained boots broke");
        assert!(matches!(e.pending_sounds.as_slice(), [EntityEvent::PlayerHit { .. }]));
    }

    #[test]
    fn spear_hurt_veto_and_death_loot_see_the_live_hand() {
        use crate::mods::tests::{Folder, heard, support::recorder};
        use serde_json::json;

        for (held, expected) in [(true, DamageType::Spear), (false, DamageType::PlayerAttack)] {
            for (kind, veto) in [(MobKind::Guardian, true), (MobKind::Guardian, false), (MobKind::SulfurCube, true)] {
                let (mut e, mut stab) = contact(kind);
                if !held {
                    stab.held = None;
                }
                if kind == MobKind::SulfurCube {
                    assert!(e.sulfur_swallow(0, Stack::new(crate::world::block::Block::DIRT, 1)));
                    e.clear_pending_sounds();
                    e.mobs[0].damage_cooldown = 20;
                    e.mobs[0].last_hurt = 4.0;
                }
                let f = Folder::new("spear-veto");
                let events = json!({"events": ["before.entity.hurt", "entity.hurt", "entity.died"]});
                f.code("recorder", &recorder(events, if veto { r#"{"cancel":true}"# } else { "" }));
                e.mods = f.start();
                e.mods.set_players(std::iter::once((stab.owner, "Ann", e.dimension)));
                e.mobs[0].health = 1.0;
                e.tell_mods(false);
                let result = e.stab_mob_with_knockback(0, stab, 0.5);
                e.tell_mods(false);
                e.mods.deliver(None);
                let heard = heard(&e.mods, "recorder");
                let id = format!("minecraft:{}", expected.id());
                assert_eq!(heard[0]["event"], "before.entity.hurt");
                assert!(heard.iter().all(|event| event["cause"] == id), "{heard:?}");
                let m = &e.mobs[0];
                assert!(m.hit_cause.is_none() && m.blow.is_none());
                if veto {
                    assert_eq!(result, None);
                    assert_eq!(heard.len(), 1);
                    assert_eq!((m.health, m.vel), (1.0, DVec3::ZERO));
                    assert!(m.last_striker.is_none() && e.pending_sounds.is_empty());
                } else {
                    assert_eq!(result.unwrap().killed, Some(m.kind));
                    assert_eq!(heard.len(), 3, "{heard:?}");
                    assert_eq!(heard[1]["event"], "entity.hurt");
                    assert_eq!(heard[2]["event"], "entity.died");
                    assert_eq!(m.last_cause.unwrap().kind, expected);
                    let loot = e.death_context(Some(0), m.kind, m.pos, true, 0);
                    assert_eq!(loot.damage.kind, id);
                    assert_eq!(loot.direct.unwrap().equipment[0], stab.held);
                    assert_eq!(m.last_striker.unwrap().attacker, Some(Owner::Player(stab.owner)));
                }
            }
        }
    }
}
