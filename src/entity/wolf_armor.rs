//! Java 26.3 wolf body armor: owner actions, whole-hit absorption and dyed RGB.
use super::{Entities, EntityEvent, Mob, MobKind, MobSound, PlayerId, Rng};
use crate::{
    color::DyeColor,
    enchant::Enchantment,
    inventory::{Stack, components, stack_from_str},
    item::Item,
    world::block::Block,
};
use glam::DVec3;
pub const DURABILITY: u16 = 64;
pub use crate::inventory::components::DYED;
#[derive(Clone, Debug, Default)]
pub struct State {
    pub armor: Option<Stack>,
    fall_distance: f64,
    pub(super) pending_fall: f32,
    /// R16b: the last hit was absorbed (`getHurtSound`'s
    /// `item.wolf_armor.damage`), and the crack or break it made.
    pub(super) absorbed: bool,
    pub(super) cue: Option<crate::event_cues::Cue>,
}
/// v1.14 Track 8: `Wolf.actuallyHurt`'s twenty `ItemParticleOption`s of a
/// scute as its armor cracks or breaks: a deviation of (0.2, 0.1, 0.2) about
/// `pos` and of 0.1 in their motion, which `seed` rolls.
pub(super) fn chips(pos: DVec3, seed: u64) -> impl Iterator<Item = crate::particles::Request> {
    let mut rng = crate::entity::Rng::new(seed ^ pos.x.to_bits() ^ pos.z.to_bits());
    let mut gaussian = move || {
        let r = f64::from(rng.range(f32::MIN_POSITIVE, 1.0));
        (-2.0 * r.ln()).sqrt() * f64::from(rng.range(0.0, std::f32::consts::TAU)).cos()
    };
    (0..20).map(move |_| {
        let mut one = |scale: DVec3| DVec3::new(gaussian(), gaussian(), gaussian()) * scale;
        let (at, vel) = (pos + one(DVec3::new(0.2, 0.1, 0.2)), one(DVec3::splat(0.1)));
        crate::particles::Request::Item { pos: at, vel, item: Item::ARMADILLO_SCUTE }
    })
}
impl State {
    /// Blocks fallen since the wolf last landed.
    pub(super) fn fall_distance(&self) -> f64 {
        self.fall_distance
    }
    pub(super) fn set_fall_distance(&mut self, distance: f64) {
        self.fall_distance = distance;
    }
    pub(super) fn load(&mut self, text: Option<&str>) {
        self.armor = text
            .and_then(|s| stack_from_str(s).flatten())
            .filter(|s| s.item == Item::WOLF_ARMOR && s.damage < DURABILITY)
            .map(|s| Stack { count: 1, ..s });
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Equip,
    Repair,
    Remove,
}
/// Wolf armor's `dyed_color` (the shared [`components::dyed_color`]).
pub fn color(stack: Stack) -> Option<[u8; 3]> {
    if stack.item == Item::WOLF_ARMOR { components::dyed_color(&stack) } else { None }
}
/// Any stack's `minecraft:dye` icon tint ([`components::dye_tint_bytes`]):
/// dyed wolf armor and the leather items, white for everything else.
pub fn item_tint_bytes(stack: Stack) -> [u8; 4] {
    components::dye_tint_bytes(stack)
}
/// [`item_tint_bytes`] as a UI colour.
pub fn item_tint(stack: Stack) -> [f32; 4] {
    components::dye_tint_f32(stack)
}
/// DyedItemColor's integer channel averages and float brightness
/// normalization ([`components::apply_dyes`]), for wolf armor.
pub fn dye(stack: Stack, dyes: &[DyeColor]) -> Option<Stack> {
    if stack.item != Item::WOLF_ARMOR {
        return None;
    }
    components::apply_dyes(stack, dyes)
}
pub fn washed(stack: Stack) -> Option<Stack> {
    color(stack)?;
    components::remove_dye(stack)
}
pub fn cracks(damage: u16) -> u8 {
    let remaining = 1.0 - f32::from(damage) / f32::from(DURABILITY);
    if remaining < 0.32 {
        3
    } else if remaining < 0.69 {
        2
    } else if remaining < 0.95 {
        1
    } else {
        0
    }
}
impl Mob {
    pub(super) fn absorb_wolf_armor(&mut self, amount: f32, rng: &mut Rng) -> f32 {
        let Some(s) = &mut self.wolf_armor else { return amount };
        let Some(a) = &mut s.armor else { return amount };
        if amount <= 0.0 {
            return amount;
        }
        let uses = amount.ceil().min(u16::MAX as f32) as u16;
        let before = cracks(a.damage);
        if !a.enchants.has(Enchantment::Unbreaking) {
            a.damage = a.damage.saturating_add(uses);
        } else {
            for _ in 0..uses {
                if crate::enchant::wears(a.enchants, false, rng.next_f32()) {
                    a.damage = a.damage.saturating_add(1);
                }
                if a.damage >= DURABILITY {
                    break;
                }
            }
        }
        // R16b: `actuallyHurt`'s crack when the armor looks more worn, and
        // the break sound when it goes.
        s.absorbed = true;
        if a.damage >= DURABILITY {
            s.armor = None;
            s.cue = Some(crate::event_cues::Cue::WolfArmorBreak);
        } else if cracks(a.damage) != before {
            s.cue = Some(crate::event_cues::Cue::WolfArmorCrack);
        }
        // The hit that breaks the armor is absorbed in full.
        0.0
    }
    pub(super) fn wolf_fall(&mut self, from: f64, landed: bool, below: Option<Block>) {
        let Some(s) = &mut self.wolf_armor else { return };
        if self.in_water {
            s.fall_distance = 0.0;
        } else {
            s.fall_distance += (from - self.pos.y).max(0.0);
        }
        if landed {
            let distance = std::mem::take(&mut s.fall_distance);
            self.note_landing(below, distance);
            let Some(s) = &mut self.wolf_armor else { return };
            // v1.0 gap Track 1: `Block.fallOn` and `calculateFallDamage` as
            // for every other mob (hay, slime, a dripstone tip).
            if distance > 0.0
                && let Some(landing) = super::mob::hazards::landing(below)
            {
                let damage = super::mob::hazards::fall_damage(
                    MobKind::Wolf,
                    distance + landing.extra,
                    landing.modifier,
                    self.effects.jump_boost(),
                );
                if damage > 0.0 {
                    s.pending_fall += damage;
                    self.pending_fall_cause = landing.cause;
                }
            }
        }
    }
}
impl Entities {
    pub fn use_wolf_armor(
        &mut self,
        index: usize,
        held: Option<Stack>,
        player: PlayerId,
        creative: bool,
    ) -> Option<Use> {
        let hand = held?;
        let m = self.mobs.get_mut(index).filter(|m| {
            m.kind == MobKind::Wolf && m.alive() && m.animal.as_ref().is_some_and(|a| a.owner == Some(player))
        })?;
        let s = m.wolf_armor.as_mut()?;
        let result = if hand.item == Item::WOLF_ARMOR
            && s.armor.is_none()
            && !m.baby
            && m.age >= 0
            && hand.damage < DURABILITY
        {
            s.armor = Some(Stack { count: 1, ..hand });
            Use::Equip
        } else if hand.item == Item::ARMADILLO_SCUTE
            && m.animal.as_ref().unwrap().sit_pose
            && let Some(a) = s.armor.as_mut().filter(|a| a.damage > 0)
        {
            a.damage = a.damage.saturating_sub(DURABILITY / 8);
            Use::Repair
        } else if hand.item == Item::SHEARS
            && let Some(a) = s.armor.filter(|a| creative || !a.enchants.has(Enchantment::BindingCurse))
        {
            s.armor = None;
            let pos = m.pos;
            self.items.push(super::item::ItemEntity::new(a, pos, DVec3::ZERO, 0.5, &mut self.rng));
            Use::Remove
        } else {
            return None;
        };
        let pos = self.mobs[index].pos;
        // v1.0 second gap round R3: putting it on plays `onEquipItem`'s
        // `item.armor.equip_wolf` in the wolf's category.
        // R16b: the repair's and the shears' own sounds.
        let sound = match result {
            Use::Equip => MobSound::MobEquip(crate::combat_cues::Cue::EquipWolf, false),
            Use::Repair => MobSound::Event(crate::event_cues::Cue::WolfArmorRepair),
            Use::Remove => MobSound::Event(crate::event_cues::Cue::ArmorUnequipWolf),
        };
        self.pending_sounds.push(EntityEvent::Sound { sound, pos });
        Some(result)
    }
}
#[cfg(test)]
mod tests;
