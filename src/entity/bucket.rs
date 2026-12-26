//! Java 26.4.1 `Bucketable` capture and `MobBucketItem` release. New
//! buckets keep each value in its own component. Only older buckets use
//! the packed payload.

use super::{Entities, Mob, MobKind, Rng, aquatic, flags::Flag, sulfur_cube};
use crate::commands::entity_nbt::{stack_from_tag, stack_tag};
use crate::inventory::{Stack, extra::with_extra};
use crate::item::Item;
use crate::nbt::{Compound, Tag};

#[cfg(test)]
mod tests;

const FLAGS: [(&str, Flag); 5] = [
    ("NoAI", Flag::NoAi),
    ("Silent", Flag::Silent),
    ("NoGravity", Flag::NoGravity),
    ("Glowing", Flag::Glowing),
    ("Invulnerable", Flag::Invulnerable),
];

impl Stack {
    /// Early 1.15 builds wrote both representations. Discard the redundant
    /// copy while the components still identify these buckets. Once a command
    /// removes them the number alone would look like a pre-1.15 save.
    pub(crate) fn upgrade_bucket(&mut self) {
        if self.entity_data & 1 == 0 {
            return;
        }
        let Some(extra) = self.extra else { return };
        if self.item == sulfur_cube::BUCKET {
            if extra.bucket_entity_data.is_some() || extra.sulfur_cube_content.is_some() {
                self.entity_data = 0;
            }
        } else if extra.bucket_entity_data.is_some() && aquatic::bucket_kind(self.item).is_some() {
            let mut components = extra.get().clone();
            aquatic::variant::unpack_bucket_look(self.item, self.entity_data, &mut components);
            self.extra = components.intern();
            self.entity_data = 0;
        }
    }
}

impl Mob {
    /// `requiresCustomPersistence`, independent of `PersistenceRequired`.
    /// A tadpole always answers true to `fromBucket`.
    pub fn came_from_bucket(&self) -> bool {
        self.kind == MobKind::Tadpole
            || self.aquatic.as_ref().is_some_and(|a| a.from_bucket)
            || self.sulfur_cube.as_ref().is_some_and(|s| s.from_bucket)
    }

    fn bucket_data(&self) -> Compound {
        let mut data = Compound::new();
        let flags = self.saved_flags();
        for (key, bit) in FLAGS {
            if flags.has(bit) {
                data.put(key, Tag::bool(true));
            }
        }
        if self.persistent {
            data.put("PersistenceRequired", Tag::bool(true));
        }
        data.put("Health", Tag::Float(self.health));
        match self.kind {
            MobKind::Tadpole => {
                let t = self.frog.as_ref().unwrap();
                data.put("Age", Tag::Int(t.age));
                data.put("AgeLocked", Tag::bool(t.age_locked));
            }
            MobKind::Axolotl => {
                data.put("Age", Tag::Int(self.age));
                data.put("AgeLocked", Tag::bool(self.age_locked));
                if let Some(ticks) = self.aquatic.as_ref().unwrap().hunting_cooldown {
                    data.put("HuntingCooldown", Tag::Long(ticks));
                }
            }
            MobKind::SulfurCube => {
                data.put("age", Tag::Int(self.age));
                data.put("age_locked", Tag::bool(self.age_locked));
            }
            _ => {}
        }
        data
    }

    /// Apply the stack's independent name, data, appearance and body before
    /// reading the mob fields, as in `MobBucketItem.spawn`.
    pub(super) fn load_bucket_data(&mut self, stack: Stack, rng: &mut Rng) {
        // `EntityType.createDefaultStackConfig` applies the stack's own
        // components. Capture copied the name, never the mob's custom data.
        self.name = stack.name;
        self.custom_data = stack.extra.and_then(|e| e.get().custom_data()).map(Into::into);
        self.persistent = false;
        if self.kind != MobKind::Axolotl {
            self.roll_handedness(rng);
        }
        if let Some(s) = &mut self.sulfur_cube {
            s.from_bucket = true;
            if let Some(content) = stack.extra.and_then(|e| e.get().sulfur_cube_content.as_deref())
                && let Ok(Tag::Compound(body)) = crate::nbt::parse(content)
                && let Some(item) = stack_from_tag(&body)
            {
                self.equipment.set(super::equipment::Slot::Body, Some(item));
                self.equipment.set_guaranteed_drop(super::equipment::Slot::Body);
                self.sulfur_body_changed();
            }
        } else if let Some(a) = &mut self.aquatic {
            a.from_bucket = true;
            if let Some(extra) = stack.extra {
                aquatic::variant::load_bucket_look(self, extra.get());
            }
        }
        let Some(text) = stack.extra.and_then(|e| e.get().bucket_entity_data.as_deref()) else { return };
        let Ok(Tag::Compound(data)) = crate::nbt::parse(text) else { return };
        for (key, bit) in FLAGS {
            self.flags.set(bit, data.boolean(key).unwrap_or(false));
        }
        self.persistent = data.boolean("PersistenceRequired").unwrap_or(false);
        match self.kind {
            MobKind::Tadpole => {
                let t = self.frog.as_mut().unwrap();
                t.age = data.int("Age").unwrap_or(0).min(super::frog::GROW_TICKS);
                t.age_locked = data.boolean("AgeLocked").unwrap_or(false);
            }
            MobKind::Axolotl => {
                self.age = data.int("Age").unwrap_or(0);
                self.baby = self.age < 0;
                self.age_locked = data.boolean("AgeLocked").unwrap_or(false);
                self.aquatic.as_mut().unwrap().hunting_cooldown = data.get("HuntingCooldown").and_then(Tag::as_i64);
            }
            MobKind::SulfurCube => {
                // `setAge` follows the bucket spawn's setSize. Turning
                // into a baby this way doesn't resize the cube.
                self.age = data.int("age").unwrap_or(0);
                self.baby = self.age < 0;
                self.age_locked = data.boolean("age_locked").unwrap_or(false);
            }
            _ => {}
        }
        let max = self.max_health();
        self.health = data.number("Health").filter(|h| h.is_finite()).map_or(max, |h| (h as f32).clamp(0., max));
    }
}

impl Entities {
    /// Player and dispenser path. A map-made bucket can contain a tadpole
    /// old enough to need the world's climate and collision shape at once.
    pub(crate) fn release_mob_bucket(&mut self, world: &crate::world::World, stack: Stack, pos: glam::DVec3) {
        if !self.release_sulfur_cube(stack, pos) && self.release_water_creature(stack, pos) {
            self.grow_ready_tadpole(self.mobs.len() - 1, world);
        }
    }

    /// The name goes on the bucket itself. The new mob never receives the
    /// old UUID, tags, team, effects, or leash.
    pub(super) fn take_bucketed(&mut self, index: usize, item: Item) -> Stack {
        self.drop_leash(index, true);
        let m = self.mobs.swap_remove(index);
        self.conversions.record(m.uuid, Default::default());
        let mut stack = Stack::new(item, 1);
        stack.name = m.name;
        with_extra(stack, |extra| {
            aquatic::variant::save_bucket_look(&m, extra);
            extra.bucket_entity_data = Some(Tag::Compound(m.bucket_data()).to_snbt());
            extra.sulfur_cube_content = m.sulfur_body().map(|s| Tag::Compound(stack_tag(s)).to_snbt());
        })
    }
}
