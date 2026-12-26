//! BeehiveBlockEntity.Occupant stores a bee without spawning it. Keep
//! the command mob fields, except for the ones ignored inside a hive.

use super::{Compound, DVec3, Mob, MobKind, StackName, Tag, apply_mob, flags, mob_tag, tags_tag};
use crate::entity::{bee::Occupant, tags::Tags};

impl Occupant {
    /// Java's naturally generated nests hold only an entity id until
    /// their bees have flown. Keep that case small in both formats.
    pub(crate) fn hive_tag(&self) -> Tag {
        let mut entity = Compound::new();
        entity.put("id", Tag::string("minecraft:bee"));
        if !self.data.is_null()
            && let Some(m) = self.mob()
        {
            mob_tag(&m, &mut entity);
            for ignored in ["HurtTime", "DeathTime", "equipment", "FallFlying", "CanPickUpLoot"] {
                entity.remove(ignored);
            }
            let flags = m.saved_flags();
            for (name, flag, always) in flags::hive_fields() {
                if always || flags.has(flag) {
                    entity.put(name, Tag::bool(flags.has(flag)));
                }
            }
            if let Some(name) = m.name.text() {
                entity.put("CustomName", crate::text::to_tag(&name));
            }
            if let Some(tags) = tags_tag(m.tags) {
                entity.put("Tags", tags);
            }
            if let Some(a) = m.animal {
                entity.put("InLove", Tag::Int((a.love * 20.).round() as i32));
            }
            let bee = m.bee.unwrap_or_default();
            entity.put("HasStung", Tag::bool(bee.stung));
            if let Some(flower) = bee.flower {
                entity.put("flower_pos", Tag::IntArray(flower.into()));
            }
        }
        if self.nectar || !self.data.is_null() {
            entity.put("HasNectar", Tag::bool(self.nectar));
        }
        let mut out = Compound::new();
        out.put("entity_data", Tag::Compound(entity));
        out.put("ticks_in_hive", Tag::Int(self.ticks.min(i32::MAX as u32) as i32));
        out.put("min_ticks_in_hive", Tag::Int(if self.nectar { 2400 } else { 600 }));
        Tag::Compound(out)
    }

    pub(in crate::commands) fn from_hive_tag(tag: &Tag) -> Option<Self> {
        let data = tag.as_compound()?;
        let entity = data.compound("entity_data")?;
        if !matches!(entity.string("id")?, "bee" | "minecraft:bee") {
            return None;
        }
        let ticks = data.int("ticks_in_hive").unwrap_or_default().max(0) as u32;
        let nectar = entity.boolean("HasNectar").unwrap_or(false);
        if entity.len() == 1 || (entity.len() == 2 && entity.contains("HasNectar")) {
            return Some(Self { nectar, ..Self::natural(ticks) });
        }
        let mut m = Mob::new(MobKind::Bee, DVec3::ZERO, 0.);
        // Only pass the shared living/ageable fields to the mob loader.
        // Equipment, passengers and UUIDs do not travel with a stored bee.
        let fields =
            ["Health", "AbsorptionAmount", "active_effects", "PersistenceRequired", "Age", "ForcedAge", "AgeLocked"]
                .into_iter()
                .filter_map(|key| Some((key.to_owned(), entity.get(key)?.clone())))
                .collect();
        apply_mob(&mut m, &Compound::new(), &fields);
        if !m.health.is_finite() || m.health <= 0. {
            return None;
        }
        m.baby = m.age < 0;
        for (name, flag, _) in flags::hive_fields() {
            m.flags.set(flag, entity.boolean(name).unwrap_or(false));
        }
        m.name = entity
            .get("CustomName")
            .and_then(crate::text::from_tag)
            .and_then(|t| StackName::styled(&t))
            .unwrap_or_default();
        m.tags = Tags::of(entity.list("Tags").unwrap_or_default().iter().filter_map(|t| match t {
            Tag::String(word) => Some(word.as_str()),
            _ => None,
        }));
        if let Some(a) = &mut m.animal {
            a.love = entity.int("InLove").unwrap_or_default().clamp(0, 600) as f32 / 20.;
        }
        let bee = m.bee.as_mut()?;
        bee.nectar = nectar;
        bee.stung = entity.boolean("HasStung").unwrap_or(false);
        bee.flower = entity.get("flower_pos").and_then(crate::commands::objects::block_pos).map(|p| p.to_array());
        Some(Self { ticks, ..Self::from_mob(&m) })
    }
}
