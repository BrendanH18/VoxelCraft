//! v1.13 Track 3: Java's `movement_speed` attribute on mobs.
//!
//! In Java 26.4 every move control sets `getSpeed()` to the goal's speed
//! modifier times `getAttributeValue(MOVEMENT_SPEED)` (`MoveControl.tick`,
//! `FlyingMoveControl` on the ground, `SmoothSwimmingMoveControl`, the
//! fish's, guardian's, turtle's, drowned's and cubes' own controls, and the
//! `getRiddenSpeed` of mounts). VoxelCraft's movers already work from each
//! kind's own base value, so a changed attribute is one factor there:
//! [`Mob::changed_speed`], the attribute's value over the value the mob would
//! have by itself. It is exactly 1 for a mob nothing changed, which costs two
//! tests of a pointer.
//!
//! Speed, Slowness, Soul Speed, freezing and a cold strider's slowness stay
//! where they were. They are modifiers on the total or added to the base, so
//! they combine with this factor as Java's `calculateValue` combines them.

use std::sync::LazyLock;

use super::{Mob, MobKind, goals};
use crate::entity::attributes::{self, Operation};

/// The highest `movement_speed` a mob moves by. Java's attribute reaches
/// 1024, where one tick would cross chunks and every step would sweep
/// thousands of blocks; past 2 (nine zombies' speed) a mob gets no faster.
pub(crate) const MAX_SPEED: f64 = 2.0;

/// The `movement_speed` base Java's type gives each kind, by `MobKind as
/// usize` (`DefaultAttributes`, from the 26.4 jar).
static KIND_SPEED: LazyLock<Vec<f64>> = LazyLock::new(|| {
    let d = attributes::by_id("movement_speed").expect("an attribute");
    MobKind::ALL.iter().map(|k| attributes::kind_base(k.name(), d).unwrap_or(d.default)).collect()
});

/// A cube's size at which a custom mob's numbers hold: a large slime's or
/// magma cube's 4, a grown sulfur cube's 2. Smaller ones keep the base's
/// proportions.
pub(in crate::entity) fn full_size(kind: MobKind) -> u8 {
    if kind == MobKind::SulfurCube { crate::entity::sulfur_cube::ADULT_SIZE } else { 4 }
}

fn is_sized(kind: MobKind) -> bool {
    matches!(kind, MobKind::Slime | MobKind::MagmaCube | MobKind::SulfurCube)
}

/// The base of [`Mob::speed_base`] that a custom mob's `speed` stands for.
fn kind_speed(kind: MobKind) -> f64 {
    if is_sized(kind) {
        return f64::from(0.2_f32 + 0.1_f32 * f32::from(full_size(kind)));
    }
    MobKind::ALL.iter().position(|&k| k == kind).map_or(0.7, |i| KIND_SPEED[i])
}

impl Mob {
    /// The `movement_speed` base this mob has by itself: a horse's rolled
    /// one, a lazy panda's 0.07, a ravager's as its target eases it, a cube's
    /// by its size, else its type's.
    pub(in crate::entity) fn speed_base(&self) -> f64 {
        if is_sized(self.kind) {
            return self.cube_movement_speed();
        }
        if self.panda.as_ref().is_some_and(|s| s.variant() == crate::entity::panda::Gene::Lazy) {
            return f64::from(0.07_f32);
        }
        if let Some(s) = self.illager.as_ref().filter(|_| self.kind == MobKind::Ravager) {
            return s.ravager_speed;
        }
        match &self.mount {
            Some(s) if crate::entity::mounts::equine(self.kind) && s.speed > 0.0 => s.speed,
            _ => kind_speed(self.kind),
        }
    }

    /// The game's own `ADD_VALUE` modifiers on it: `Enderman.setTarget`'s
    /// `SPEED_MODIFIER_ATTACKING`.
    pub(in crate::entity) fn speed_extra(&self) -> f64 {
        if self.kind == MobKind::Enderman && self.hostile_target().is_some() { f64::from(0.15_f32) } else { 0.0 }
    }

    /// The default base with a custom mob's `speed` in place of its kind's.
    /// Where the game moves the base about (a lazy panda, a ravager, a cube's
    /// size) the file's number stands for the kind's and is moved alike; a
    /// horse's roll it replaces.
    pub(in crate::entity) fn custom_speed_base(&self) -> f64 {
        let own = self.speed_base();
        match self.custom_def().and_then(|d| d.speed) {
            None => own,
            Some(v) if crate::entity::mounts::equine(self.kind) => v,
            Some(v) => v * own / kind_speed(self.kind),
        }
    }

    /// What `/attribute`, a mod or a custom mob's definition makes of this
    /// mob's movement speed: a factor on what it has by itself, exactly 1
    /// when nothing changed it.
    #[inline]
    pub(crate) fn changed_speed(&self) -> f64 {
        if self.attributes.is_none() && self.custom.is_none() { 1.0 } else { self.work_out_speed() }
    }

    /// [`Self::changed_speed`] for the movers. A turtle ashore moves at a
    /// pace only an eighth of which is its attribute (`TurtleMoveControl`),
    /// so `goal_speed` has applied it already.
    #[inline]
    pub(crate) fn speed_ratio(&self) -> f64 {
        if self.kind == MobKind::Turtle && !self.in_water { 1.0 } else { self.changed_speed() }
    }

    fn work_out_speed(&self) -> f64 {
        let changes = self.attributes.as_deref().filter(|a| a.instance("movement_speed").is_some());
        if changes.is_none() && self.custom_def().is_none_or(|d| d.speed.is_none()) {
            return 1.0;
        }
        let (base, extra) = (self.custom_speed_base(), self.speed_extra());
        let value = match changes {
            None => base + extra,
            Some(a) => {
                let d = attributes::by_id("movement_speed").expect("an attribute");
                a.value(d, base, &[(extra, Operation::AddValue)])
            }
        };
        let own = self.speed_base() + extra;
        if own > 0.0 { value.clamp(0.0, MAX_SPEED) / own } else { 1.0 }
    }

    /// The factor on a flyer's speed in the air. Java flies by its own
    /// `flying_speed`, which `movement_speed` doesn't touch, so `/attribute`
    /// changes nothing here; a custom mob's `speed` means how fast it moves,
    /// so it changes both alike.
    #[inline]
    pub(crate) fn flying_ratio(&self) -> f64 {
        match self.custom_def().and_then(|d| d.speed) {
            None => 1.0,
            Some(v) => v / kind_speed(self.kind),
        }
    }

    /// [`Self::speed_ratio`] where a mob's speed is a table's base times it
    /// plus what Soul Speed and freezing add to that base: the whole factor.
    pub(super) fn based_speed_factor(&self) -> f64 {
        let base = goals::movement_speed(self.kind);
        let ratio = self.speed_ratio();
        if base > 0.0 { (base * ratio + f64::from(self.speed_add())) / base } else { ratio }
    }
}

#[cfg(test)]
mod tests;
