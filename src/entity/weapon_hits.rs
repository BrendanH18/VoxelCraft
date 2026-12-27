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
}

/// What a stab did.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Stabbed {
    /// Something happened (`stabAttack` returned true).
    pub affected: bool,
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

    /// `Player.stabAttack` on mob `index`: the damage (with the weapon's
    /// enchantment bonus scaled by `strength`) and `hurtServer`'s push, then
    /// the 0.4 extra knockback and the Knockback enchantment's, then a
    /// dismount; fire aspect, loot with Looting and the usual reactions.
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
        if target.allay.as_ref().is_some_and(|s| s.player == Some(stab.owner)) {
            return Some(Stabbed::default());
        }
        let (kind, pos) = (target.kind, target.pos);
        let enchants = stab.held.map_or(Default::default(), |s| s.active_enchants());
        let magic = crate::weapons::melee_enchantment_bonus(enchants, kind) * stab.strength;
        let fire = crate::mining::weapon_extras(stab.held).1;
        let mut out = Stabbed::default();
        let old_health = self.mobs[index].health;
        // v1.13 Track 5: a stab a mod refuses leaves no trace.
        let by = Some(super::trident::Owner::Player(stab.owner));
        if stab.damage.is_some_and(|d| self.mobs[index].refused_by_mods(d + magic, "player_attack", by)) {
            return None;
        }
        if let Some(damage) = stab.damage {
            self.animals_owner_attack(index, stab.owner);
            let pushes = [
                Some(Push::hurt(stab.origin, pos)),
                stab.knockback.then(|| Push::facing(crate::knockback::DEFAULT_STRENGTH, stab.yaw)),
            ];
            out.killed = self.hurt_by_player(index, damage + magic, &pushes, stab.owner);
            out.hurt = self.mobs[index].health < old_health || out.killed.is_some();
            if out.hurt && fire > 0.0 {
                self.mobs[index].ignite(fire);
            }
        } else if stab.knockback {
            let push = Push::facing(crate::knockback::DEFAULT_STRENGTH, stab.yaw);
            self.mobs[index].knock_back(push, &mut self.rng);
        }
        if stab.knockback {
            out.knocked = true;
            if extra > 0.0 && self.mobs[index].alive() {
                self.mobs[index].knock_back(Push::facing(f64::from(extra), stab.yaw), &mut self.rng);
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
        if out.hurt {
            self.player_hurt_mob(index, stab.owner, out.killed.is_some());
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
        if let Some(kind) = out.killed {
            let burning = self.mobs[index].burning || fire > 0.0;
            self.drop_loot_with_fire(kind, pos, enchants.level(Enchantment::Looting), burning, true);
        }
        Some(out)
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
