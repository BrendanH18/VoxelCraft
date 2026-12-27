//! Entities, players and item stacks as Java NBT for
//! `/data`, `/execute store`, `/execute if data`, `/summon` and the `nbt=`
//! selector option.
//!
//! [`Server::entity_data`] is `NbtPredicate.getEntityTagToCompare`: what
//! `Entity.saveWithoutId` writes, and `SelectedItem` for a player, for the
//! state the game keeps. The keys, by entity:
//!
//! - every entity: `Pos`, `Motion`, `Rotation`, `Tags` and the `UUID` when
//!   assigned;
//! - command targets: `Invulnerable`, `Silent`, `NoGravity`, `Glowing`,
//!   `HasVisualFire`, `CustomName`, `CustomNameVisible`, `PortalCooldown`,
//!   plus mob, frame and stand flags (see [`flags`]);
//! - mobs (`LivingEntity`, `Mob`): `Health`, `HurtTime`, `DeathTime`,
//!   `AbsorptionAmount`, `active_effects`, `equipment`, `FallFlying`,
//!   `CanPickUpLoot`, `PersistenceRequired`, `LeftHanded`, `NoAI`, `Invisible`;
//!   `Age`, `ForcedAge` and `AgeLocked` for animals and villagers; `IsBaby`
//!   for zombies and piglins; `Sheared` and `Color` for sheep; `powered`,
//!   `Fuse`, `ExplosionRadius` and `ignited` for creepers; `Size` for slimes
//!   and magma cubes; `variant` for wolves and frogs; `type` for salmon;
//!   `Variant` for tropical fish and axolotls; `PuffState`,
//!   `DarkTicksRemaining` and `has_egg` for pufferfish, glow squids and
//!   turtles. [Mounts](mounts) have their own attributes, taming, coats,
//!   chests and cargo, with saddle and body gear in `equipment` as usual;
//! - dropped items: `Item`, `Age`, `PickupDelay`, `Health`, `Owner` and `Thrower`;
//! - experience orbs: `Value`, `Count`, `Age`, `Health`;
//! - minecarts: display and moving block state ([`super::carts`]);
//! - other vehicles, projectiles, effects, falling blocks, decorations
//!   and the dragon have their own fields in [`super::objects`];
//! - map-making entities: [`crate::entity::display`];
//! - players: the living keys above and `Inventory`, `SelectedItemSlot`,
//!   `SelectedItem`, `EnderItems`, `XpLevel`, `XpP`, `XpTotal`, `XpSeed`,
//!   `Score`, `foodLevel`, `foodSaturationLevel`, `foodExhaustionLevel`,
//!   `Air`, `playerGameType`, `abilities` and `Dimension`.
//!
//! [`Server::set_entity_data`] is `Entity.load` for the keys that map onto
//! the game's state: everything above but players (Java refuses them) and
//! the read-only `HurtTime`, `DeathTime` and `FallFlying`. Only changed keys
//! are applied, and a key that went missing takes Java's default where Java's
//! `load` gives one (`Pos` and `Motion` zero, no tags, no name, no
//! equipment, full health).

mod mounts;

mod flags;
mod occupant;

pub(crate) use flags::write_mob_flags;

use glam::DVec3;

use super::{Server, Target};
use crate::enchant::Enchantment;
use crate::entity::equipment::Slot;
use crate::entity::targets::Key;
use crate::entity::{Mob, MobKind};
use crate::inventory::{Stack, StackName};
use crate::nbt::{Compound, Tag};
use crate::rules::GameMode;
use crate::simulation::effects::{Active, Effect, INFINITE};

/// Mob kinds that are Java `AgeableMob`s and keep `Age`.
pub(crate) fn ageable(kind: MobKind) -> bool {
    kind.has_animal_state()
        || matches!(
            kind,
            MobKind::Villager
                | MobKind::WanderingTrader
                | MobKind::Squid
                | MobKind::GlowSquid
                | MobKind::Dolphin
                | MobKind::Hoglin
                | MobKind::SulfurCube
                | MobKind::Strider
                | MobKind::Mule
                | MobKind::SkeletonHorse
                | MobKind::ZombieHorse
                | MobKind::HappyGhast
        )
}

/// `Enchantment`'s registry id.
pub fn enchantment_id(e: Enchantment) -> String {
    match e {
        Enchantment::BindingCurse => "binding_curse".into(),
        Enchantment::VanishingCurse => "vanishing_curse".into(),
        e => e.display_name().to_lowercase().replace(' ', "_"),
    }
}

/// An item id with its namespace.
fn full_id(id: &str) -> String {
    if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") }
}

/// `ItemStack.CODEC`: `id`, `count` and the components the game keeps:
/// `damage`, `custom_name`, `enchantments` (`stored_enchantments` on an
/// enchanted book), `repair_cost` and (v1.6 Track 5) the rest
/// ([`super::stack_nbt`]).
pub fn stack_tag(stack: &Stack) -> Compound {
    let mut out = Compound::new();
    out.put("id", Tag::String(full_id(&crate::content::advanced_tooltip::java_id(stack))));
    out.put("count", Tag::Int(i32::from(stack.count)));
    let mut components = Compound::new();
    if stack.damage > 0 {
        components.put("minecraft:damage", Tag::Int(i32::from(stack.damage)));
    }
    if let Some(name) = stack.name.text() {
        components.put("minecraft:custom_name", crate::text::to_tag(&name));
    }
    let enchants: Compound =
        stack.enchants.iter().map(|(e, level)| (full_id(&enchantment_id(e)), Tag::Int(i32::from(level)))).collect();
    if !enchants.is_empty() {
        // v1.6 Track 5: a book's are the ones it stores.
        let key = if stack.item == crate::item::Item::ENCHANTED_BOOK {
            "minecraft:stored_enchantments"
        } else {
            "minecraft:enchantments"
        };
        components.put(key, Tag::Compound(enchants));
    }
    if stack.repair_cost > 0 {
        components.put("minecraft:repair_cost", Tag::Int(stack.repair_cost as i32));
    }
    super::stack_nbt::put(stack, &mut components);
    if !components.is_empty() {
        out.put("components", Tag::Compound(components));
    }
    out
}

/// Reads [`stack_tag`]'s keys back; `None` for an unknown item or a count
/// under one (an empty stack). Components the game doesn't keep are
/// dropped. v1.6 Track 5: every component the game keeps is read, so the
/// tag alone makes the stack (Java's `ItemStack.CODEC`).
pub fn stack_from_tag(tag: &Compound) -> Option<Stack> {
    let id = tag.string("id")?;
    let path = id.strip_prefix("minecraft:").unwrap_or(id);
    // Use the same name as the reverse lookup in advanced_tooltip::java_id.
    // For example, a smoker's minecraft:beef is registered as "raw beef".
    let english = crate::java_registry::registry_names()["items"][path].as_str().unwrap_or_default();
    let item = crate::java_registry::item(path, english)?;
    let count = tag.int("count").unwrap_or(1);
    if count < 1 {
        return None;
    }
    let mut stack = Stack::new(item, count.min(i32::from(u8::MAX)) as u8);
    if let Some(c) = tag.compound("components") {
        let get = |k: &str| c.get(&format!("minecraft:{k}")).or_else(|| c.get(k));
        if let Some(n) = get("damage").and_then(Tag::as_i64) {
            stack.damage = n.clamp(0, i64::from(u16::MAX)) as u16;
        }
        if let Some(name) = get("custom_name").and_then(crate::text::from_tag)
            && let Some(n) = StackName::styled(&name)
        {
            stack.name = n;
        }
        let enchants = if stack.item == crate::item::Item::ENCHANTED_BOOK {
            get("stored_enchantments").or_else(|| get("enchantments"))
        } else {
            get("enchantments")
        };
        if let Some(Tag::Compound(enchants)) = enchants {
            for (id, level) in enchants.iter() {
                let path = id.strip_prefix("minecraft:").unwrap_or(id);
                if let (Some(e), Some(level)) = (Enchantment::from_name(path), level.as_i64()) {
                    stack.enchants.set(e, level.clamp(0, 255) as u8);
                }
            }
        }
        if let Some(n) = get("repair_cost").and_then(Tag::as_i64) {
            stack.repair_cost = n.clamp(0, i64::from(i32::MAX)) as u32;
        }
        super::stack_nbt::read(&mut stack, c);
    }
    Some(stack)
}

/// [`stack_from_tag`] for a slot that held `old`. v1.6 Track 5: the tag
/// carries every component, so it alone makes the stack, as Java's
/// does: one moved to another slot keeps them all, one changed to another
/// item keeps what the tag carries, and one replaced by `{id, count}` loses
/// them. (v1.5 kept `old`'s components the tag couldn't carry.)
pub fn stack_from_tag_over(_old: Option<&Stack>, tag: &Compound) -> Option<Stack> {
    stack_from_tag(tag)
}

/// Slots as `Inventory` and `EnderItems` list them: each stack with its
/// `Slot`.
pub(super) fn slots_tag(slots: impl Iterator<Item = (usize, Option<Stack>)>) -> Tag {
    Tag::List(
        slots
            .filter_map(|(i, s)| {
                let mut tag = stack_tag(&s?);
                tag.put("Slot", Tag::Byte(i as i8));
                Some(Tag::Compound(tag))
            })
            .collect(),
    )
}

/// `MobEffectInstance.CODEC`.
fn effects_tag<'a>(effects: impl Iterator<Item = &'a Active>) -> Option<Tag> {
    let list: Vec<Tag> = effects
        .map(|a| {
            let mut c = Compound::new();
            c.put("id", Tag::String(full_id(a.effect.id())));
            c.put("amplifier", Tag::Byte(a.amplifier as i8));
            c.put("duration", Tag::Int(a.java_duration() as i32));
            c.put("ambient", Tag::bool(a.ambient));
            c.put("show_particles", Tag::bool(a.particles));
            c.put("show_icon", Tag::bool(a.show_icon));
            Tag::Compound(c)
        })
        .collect();
    (!list.is_empty()).then_some(Tag::List(list))
}

fn effect_from_tag(tag: &Tag) -> Option<Active> {
    let c = tag.as_compound()?;
    let id = c.string("id")?;
    let effect = Effect::from_id(id.strip_prefix("minecraft:").unwrap_or(id))?;
    let duration = c.int("duration").unwrap_or(0);
    let ticks = if duration < 0 { INFINITE } else { duration as u32 };
    // `ExtraCodecs.UNSIGNED_BYTE`: the saved byte reads back as 0-255.
    let amplifier = match c.get("amplifier") {
        Some(Tag::Byte(b)) => *b as u8,
        _ => c.int("amplifier").unwrap_or(0).clamp(0, 255) as u8,
    };
    let active = Active::new(effect, amplifier, ticks);
    Some(active.with_flags(
        c.boolean("ambient").unwrap_or(false),
        c.boolean("show_particles").unwrap_or(true),
        c.boolean("show_icon").unwrap_or(true),
    ))
}

fn tags_tag(tags: crate::entity::tags::Tags) -> Option<Tag> {
    (!tags.is_empty()).then(|| Tag::List(tags.iter().map(Tag::string).collect()))
}

fn yaw_pitch(rotation: [f64; 2]) -> Tag {
    Tag::floats(&[rotation[0] as f32, rotation[1] as f32])
}

/// `Entity.load`'s motion: components over 10 blocks a tick become 0.
pub(super) fn motion_of(data: &Compound) -> DVec3 {
    let m = data.vec3("Motion").unwrap_or_default();
    DVec3::from_array(m.map(|v| if !v.is_finite() || v.abs() > 10.0 { 0.0 } else { v }))
}

/// `Entity.load`'s position: 0 when missing, `y` clamped.
fn pos_of(data: &Compound) -> Option<DVec3> {
    let [x, y, z] = data.vec3("Pos").unwrap_or_default();
    let p = DVec3::new(x.clamp(-3.0e7, 3.0e7), y.clamp(-2.0e7, 2.0e7), z.clamp(-3.0e7, 3.0e7));
    p.is_finite().then_some(p)
}

fn game_type(mode: GameMode) -> i32 {
    match mode {
        GameMode::Survival => 0,
        GameMode::Creative => 1,
        GameMode::Adventure => 2,
        GameMode::Spectator => 3,
    }
}

fn mob_tag(m: &Mob, out: &mut Compound) {
    if let Some(data) = m.custom_data.as_deref() {
        out.put("data", Tag::Compound(data.clone()));
    }
    out.put("Health", Tag::Float(m.health));
    out.put("HurtTime", Tag::Short((m.hurt * 20.0).round() as i16));
    out.put("DeathTime", Tag::Short(m.dying.map_or(0, |s| (s * 20.0) as i16)));
    out.put("AbsorptionAmount", Tag::Float(m.effects.absorption()));
    if let Some(effects) = effects_tag(m.effects.iter()) {
        out.put("active_effects", effects);
    }
    let equipment: Compound = Slot::ALL
        .into_iter()
        .filter_map(|s| m.worn(s).map(|stack| (s.name().to_string(), Tag::Compound(stack_tag(stack)))))
        .collect();
    if !equipment.is_empty() {
        out.put("equipment", Tag::Compound(equipment));
    }
    out.put("FallFlying", Tag::bool(false));
    out.put("CanPickUpLoot", Tag::bool(m.can_pick_up_loot));
    out.put("PersistenceRequired", Tag::bool(m.persistent));
    if ageable(m.kind) {
        out.put("Age", Tag::Int(m.age));
        out.put("ForcedAge", Tag::Int(m.forced_age));
        out.put("AgeLocked", Tag::bool(m.age_locked));
    }
    if m.kind.is_zombie() || matches!(m.kind, MobKind::Piglin | MobKind::ZombifiedPiglin | MobKind::Zoglin) {
        out.put("IsBaby", Tag::bool(m.baby));
    }
    match m.kind {
        MobKind::Sheep => {
            out.put("Sheared", Tag::bool(m.sheared));
            out.put("Color", Tag::Byte(m.wool_color as i8));
        }
        MobKind::Creeper => {
            out.put("powered", Tag::bool(m.lightning_charged));
            out.put("Fuse", Tag::Short(30));
            out.put("ExplosionRadius", Tag::Byte(3));
            out.put("ignited", Tag::bool(m.ignited));
        }
        // v1.14 Track 5: `Chicken.addAdditionalSaveData`.
        MobKind::Chicken => {
            out.put("IsChickenJockey", Tag::bool(m.chicken_jockey()));
        }
        k if k.is_cube() => {
            out.put("Size", Tag::Int(i32::from(m.size) - 1));
            if let Some(s) = &m.sulfur_cube {
                out.put("from_bucket", Tag::bool(s.from_bucket));
            }
        }
        // v1.5 integration: `Wolf.addAdditionalSaveData`'s coat.
        MobKind::Wolf => {
            out.put("variant", Tag::String(format!("minecraft:{}", m.wolf_variant().name())));
        }
        // v1.14 Track 13: the fish, frogs, axolotls, glow squids and turtles.
        _ => crate::entity::aquatic::variant::nbt(m, out),
    }
}

/// Whether `key` changed between the two (missing on both counts as the same).
pub(super) fn changed(old: &Compound, new: &Compound, key: &str) -> bool {
    old.get(key) != new.get(key)
}

fn apply_mob(m: &mut Mob, old: &Compound, new: &Compound) {
    if changed(old, new, "data") {
        m.custom_data = new.compound("data").filter(|c| !c.is_empty()).cloned().map(Into::into);
    }
    // AbstractCubeMob loads its size before LivingEntity reads health.
    // Changing the size alone keeps current health up to the new maximum.
    let resize = m.kind.is_cube() && changed(old, new, "Size");
    if resize {
        m.size = new.int("Size").unwrap_or(0).wrapping_add(1).clamp(1, 127) as u8;
    }
    if changed(old, new, "active_effects") {
        m.effects.clear();
        for active in new.list("active_effects").unwrap_or_default().iter().filter_map(effect_from_tag) {
            m.effects.add_instance(active);
        }
    }
    if resize || changed(old, new, "Health") || changed(old, new, "active_effects") {
        let max = m.max_health();
        m.health = new.number("Health").map_or(max, |h| h as f32).clamp(0.0, max);
    }
    // After the effects, which bound it.
    if changed(old, new, "AbsorptionAmount") || changed(old, new, "active_effects") {
        m.effects.set_absorption(new.number("AbsorptionAmount").unwrap_or(0.0) as f32);
    }
    if changed(old, new, "equipment") {
        let wanted = new.compound("equipment");
        for slot in Slot::ALL {
            let stack = wanted.and_then(|e| e.compound(slot.name())).and_then(|t| stack_from_tag_over(m.worn(slot), t));
            if m.worn(slot) != stack.as_ref() {
                m.set_worn(slot, stack);
            }
        }
    }
    if changed(old, new, "CanPickUpLoot") {
        m.can_pick_up_loot = new.boolean("CanPickUpLoot").unwrap_or(false);
    }
    if changed(old, new, "PersistenceRequired") {
        m.persistent = new.boolean("PersistenceRequired").unwrap_or(false);
    }
    if ageable(m.kind) {
        if changed(old, new, "Age") {
            m.age = new.int("Age").unwrap_or(0);
            // Mount menus, riders and buckets check this before the next age tick.
            if m.mount.is_some() || matches!(m.kind, MobKind::SulfurCube | MobKind::Axolotl) {
                m.baby = m.age < 0;
            }
        }
        if changed(old, new, "ForcedAge") {
            m.forced_age = new.int("ForcedAge").unwrap_or(0);
        }
        if changed(old, new, "AgeLocked") {
            m.age_locked = new.boolean("AgeLocked").unwrap_or(false);
        }
    }
    if changed(old, new, "IsBaby") && old.contains("IsBaby") {
        m.baby = new.boolean("IsBaby").unwrap_or(false);
    }
    if let Some(s) = &mut m.sulfur_cube
        && changed(old, new, "from_bucket")
    {
        s.from_bucket = new.boolean("from_bucket").unwrap_or(false);
    }
    match m.kind {
        MobKind::Sheep => {
            if changed(old, new, "Sheared") {
                m.sheared = new.boolean("Sheared").unwrap_or(false);
            }
            if changed(old, new, "Color") {
                let i = new.int("Color").unwrap_or(0);
                m.wool_color = crate::color::DyeColor::ALL[i.clamp(0, 15) as usize];
            }
        }
        MobKind::Creeper => {
            if changed(old, new, "powered") {
                m.lightning_charged = new.boolean("powered").unwrap_or(false);
            }
            // `readAdditionalSaveData` only ever lights it.
            if new.boolean("ignited").unwrap_or(false) {
                m.ignited = true;
            }
        }
        MobKind::Chicken => {
            if changed(old, new, "IsChickenJockey")
                && let Some(a) = m.animal.as_mut()
            {
                a.chicken_jockey = new.boolean("IsChickenJockey").unwrap_or(false);
            }
        }
        // An unknown coat keeps the wolf's, as Java's registry lookup does.
        MobKind::Wolf if changed(old, new, "variant") => {
            if let Some(v) = new.string("variant").and_then(crate::content::wolf_variant::WolfVariant::from_name) {
                m.set_wolf_variant(v);
            }
        }
        _ => crate::entity::aquatic::variant::apply_nbt(m, old, new),
    }
}

impl Server<'_> {
    /// v1.14 Track 9: F3+I's data of what a crosshair is on in `dimension`'s
    /// level: an entity, or the player `Seen` names.
    pub fn seen_data(
        &self,
        dimension: crate::world::terrain::Dimension,
        seen: &crate::spectating::Seen<crate::entity::PlayerId>,
    ) -> Option<Compound> {
        let target = match *seen {
            crate::spectating::Seen::Player(id) => {
                Target::Player(self.players.iter().position(|p| p.session.id == id)?)
            }
            crate::spectating::Seen::TooFar => return None,
            crate::spectating::Seen::Entity(key) => {
                Target::Entity(self.levels.iter().position(|l| l.dimension == dimension)?, key)
            }
        };
        Some(self.entity_data(target))
    }

    /// `NbtPredicate.getEntityTagToCompare`.
    pub(super) fn entity_data(&self, t: Target) -> Compound {
        let mut out = Compound::new();
        let at = self.placement(t);
        out.put("Pos", Tag::doubles(at.pos.to_array()));
        match t {
            Target::Player(i) => self.player_data(i, &mut out),
            Target::Entity(l, key) => {
                let entities = &*self.levels[l].entities;
                flags::write(&self.levels[l], key, &mut out);
                let common = |out: &mut Compound, vel: DVec3, on_ground: bool| {
                    out.put("Motion", Tag::doubles((vel / 20.0).to_array()));
                    out.put("Rotation", yaw_pitch(at.rotation));
                    out.put("OnGround", Tag::bool(on_ground));
                };
                match key {
                    Key::Display(i) => return entities.displays[i].tag(false),
                    Key::Mob(i) => {
                        let m = &entities.mobs[i];
                        common(&mut out, m.vel, m.on_ground);
                        mob_tag(m, &mut out);
                        mounts::write(m, &mut out, self.levels[l].world.maps.game_ticks, &self.players);
                    }
                    Key::Item(i) => {
                        let e = &entities.items[i];
                        common(&mut out, e.vel, false);
                        out.put("Health", Tag::Short(e.health as i16));
                        out.put("Age", Tag::Short((e.age * 20.0).round() as i16));
                        let delay =
                            if e.pickup_delay.is_infinite() { 32767 } else { (e.pickup_delay * 20.0).round() as i16 };
                        out.put("PickupDelay", Tag::Short(delay));
                        out.put("Item", Tag::Compound(stack_tag(&e.stack)));
                    }
                    Key::Orb(i) => {
                        let e = &entities.orbs[i];
                        common(&mut out, e.vel, false);
                        out.put("Health", Tag::Short(e.health as i16));
                        out.put("Age", Tag::Short((e.age * 20.0).round() as i16));
                        out.put("Value", Tag::Short(e.value.min(32767) as i16));
                        out.put("Count", Tag::Int(e.count as i32));
                    }
                    Key::Cart(i) => {
                        let e = &entities.minecarts[i];
                        common(&mut out, e.vel * 20.0, e.on_ground);
                        super::carts::cart_tag(e, &mut out);
                        super::objects::vehicle_tag(e, &mut out);
                    }
                    _ => {
                        let vel = entities.target_velocity(key).unwrap_or_default();
                        common(&mut out, vel * 20., false);
                        super::objects::object_tag(&self.levels[l], key, &mut out);
                    }
                }
                if let Some(tags) = tags_tag(self.tags(t)) {
                    out.put("Tags", tags);
                }
            }
        }
        self.write_references(t, &mut out);
        out
    }

    fn player_data(&self, i: usize, out: &mut Compound) {
        let p = &self.players[i];
        let s = &*p.session;
        let v = &s.vitals;
        let at = self.placement(Target::Player(i));
        out.put("Motion", Tag::doubles((s.player.vel / 20.0).to_array()));
        out.put("Rotation", yaw_pitch(at.rotation));
        out.put("OnGround", Tag::bool(s.player.on_ground));
        out.put("Invulnerable", Tag::bool(false));
        out.put("Air", Tag::Short((v.air * 20.0).round().clamp(-32768.0, 32767.0) as i16));
        out.put("Health", Tag::Float(v.health));
        out.put("AbsorptionAmount", Tag::Float(v.effects.absorption()));
        if let Some(effects) = effects_tag(v.effects.iter()) {
            out.put("active_effects", effects);
        }
        if let Some(tags) = tags_tag(s.tags) {
            out.put("Tags", tags);
        }
        let inv = &s.inventory;
        out.put("Inventory", slots_tag(inv.slots.iter().copied().enumerate()));
        out.put("SelectedItemSlot", Tag::Int(p.selected as i32));
        let mut equipment = Compound::new();
        // `Inventory.armor` is head first.
        let worn = [Slot::Head, Slot::Chest, Slot::Legs, Slot::Feet];
        for (slot, stack) in worn.into_iter().zip(inv.armor) {
            if let Some(stack) = stack {
                equipment.put(slot.name(), Tag::Compound(stack_tag(&stack)));
            }
        }
        if let Some(stack) = inv.offhand {
            equipment.put(Slot::OffHand.name(), Tag::Compound(stack_tag(&stack)));
        }
        if !equipment.is_empty() {
            out.put("equipment", Tag::Compound(equipment));
        }
        out.put("EnderItems", slots_tag(s.ender.slots.iter().copied().enumerate()));
        let xp = &v.xp;
        out.put("XpLevel", Tag::Int(xp.level as i32));
        let next = crate::simulation::experience::points_to_next(xp.level).max(1);
        out.put("XpP", Tag::Float(xp.points as f32 / next as f32));
        out.put("XpTotal", Tag::Int(xp.total as i32));
        out.put("XpSeed", Tag::Int(xp.seed));
        out.put("Score", Tag::Int(xp.total as i32));
        out.put("foodLevel", Tag::Int(v.hunger.food as i32));
        out.put("foodSaturationLevel", Tag::Float(v.hunger.saturation));
        out.put("foodExhaustionLevel", Tag::Float(v.hunger.exhaustion));
        out.put("playerGameType", Tag::Int(game_type(s.mode)));
        let mut abilities = Compound::new();
        let creative = s.mode == GameMode::Creative;
        abilities.put("invulnerable", Tag::bool(creative || s.mode == GameMode::Spectator));
        abilities.put("flying", Tag::bool(s.player.flying));
        abilities.put("mayfly", Tag::bool(s.player.can_fly));
        abilities.put("instabuild", Tag::bool(creative));
        abilities.put("mayBuild", Tag::bool(matches!(s.mode, GameMode::Survival | GameMode::Creative)));
        abilities.put("flySpeed", Tag::Float(0.05));
        abilities.put("walkSpeed", Tag::Float(0.1));
        out.put("abilities", Tag::Compound(abilities));
        out.put("Dimension", Tag::string(super::parse::dimension_id(self.dimension_of(Target::Player(i)))));
        // `NbtPredicate.getEntityTagToCompare`.
        if let Some(stack) = inv.slots.get(p.selected).copied().flatten() {
            out.put("SelectedItem", Tag::Compound(stack_tag(&stack)));
        }
    }

    /// `Entity.load` with `new`, the entity's data having been `old`.
    pub(super) fn set_entity_data(&mut self, t: Target, old: &Compound, new: &Compound) -> Result<(), String> {
        let Target::Entity(l, key) = t else { return Err("Unable to modify player data".into()) };
        if let Key::Display(i) = key {
            self.apply_display(l, i, new, false);
            return Ok(());
        }
        if let Key::Cart(i) = key {
            super::carts::apply_cage(&mut self.levels[l].entities.minecarts[i], new)?;
        }
        let falling_state = if matches!(key, Key::Passing(crate::entity::passing::Passing::Falling(_)))
            && (changed(old, new, "BlockState") || changed(old, new, "TileEntityData"))
        {
            Some(super::objects::falling_state(new)?)
        } else {
            None
        };
        self.apply_references(l, key, old, new);
        flags::apply(&mut self.levels[l], key, old, new);
        if changed(old, new, "Tags") {
            let words = new.list("Tags").unwrap_or_default().iter().filter_map(|w| match w {
                Tag::String(s) => Some(s.as_str()),
                _ => None,
            });
            if let Some(tags) = self.tags_mut(t) {
                *tags = crate::entity::tags::Tags::of(words);
            }
        }
        let level = &mut self.levels[l];
        let entities = &mut *level.entities;
        if changed(old, new, "Rotation") {
            let [yaw, pitch] = new.vec2("Rotation").unwrap_or_default();
            let yaw = if yaw.is_finite() { yaw } else { 0.0 };
            let pitch = if pitch.is_finite() { pitch.clamp(-90.0, 90.0) } else { 0.0 };
            entities.rotate_target(key, [f64::from(yaw), f64::from(pitch)]);
        }
        let pos = changed(old, new, "Pos").then(|| pos_of(new)).flatten();
        let motion = changed(old, new, "Motion").then(|| motion_of(new) * 20.0);
        match key {
            Key::Mob(i) => {
                let m = &mut entities.mobs[i];
                if let Some(p) = pos {
                    (m.pos, m.previous_pos) = (p, p);
                }
                if let Some(v) = motion {
                    m.vel = v;
                }
                if changed(old, new, "OnGround") {
                    m.on_ground = new.boolean("OnGround").unwrap_or(false);
                }
                mounts::apply(m, old, new, level.world.maps.game_ticks, &self.players);
                apply_mob(m, old, new);
                if m.kind == MobKind::Tadpole && changed(old, new, "Age") && entities.grow_ready_tadpole(i, level.world)
                {
                    // The next command in this batch can select the frog.
                    let board = self.scoreboard.as_deref_mut().unwrap_or(&mut self.own_board);
                    entities.apply_conversion_scores(board);
                }
            }
            Key::Item(i) => {
                let e = &mut entities.items[i];
                if let Some(p) = pos {
                    (e.pos, e.previous_pos) = (p, p);
                }
                if let Some(v) = motion {
                    e.vel = v;
                }
                if changed(old, new, "Health") {
                    e.health = i32::from(new.get("Health").and_then(Tag::as_i16).unwrap_or(5));
                }
                if changed(old, new, "Age") {
                    e.age = f32::from(new.get("Age").and_then(Tag::as_i16).unwrap_or(0)) / 20.0;
                }
                if changed(old, new, "PickupDelay") {
                    let ticks = new.int("PickupDelay").unwrap_or(0) as i16;
                    e.pickup_delay = if ticks == 32767 { f32::INFINITY } else { f32::from(ticks) / 20.0 };
                }
                if changed(old, new, "Item")
                    && let Some(stack) = new.compound("Item").and_then(|t| stack_from_tag_over(Some(&e.stack), t))
                {
                    e.stack = stack;
                }
            }
            Key::Orb(i) => {
                let e = &mut entities.orbs[i];
                if let Some(p) = pos {
                    (e.pos, e.previous_pos) = (p, p);
                }
                if let Some(v) = motion {
                    e.vel = v;
                }
                if changed(old, new, "Health") {
                    e.health = i32::from(new.get("Health").and_then(Tag::as_i16).unwrap_or(5));
                }
                if changed(old, new, "Age") {
                    e.age = f32::from(new.get("Age").and_then(Tag::as_i16).unwrap_or(0)) / 20.0;
                }
                if changed(old, new, "Value") {
                    e.value = new.get("Value").and_then(Tag::as_i16).unwrap_or(0).max(0) as u32;
                }
                if changed(old, new, "Count") {
                    e.count = new.int("Count").unwrap_or(1).max(1) as u32;
                }
            }
            Key::Cart(i) => {
                super::carts::apply_cart(&mut entities.minecarts[i], old, new);
                super::objects::apply_vehicle(&mut entities.minecarts[i], old, new);
                if let Some(p) = pos {
                    entities.move_target(key, p, None);
                }
                if let Some(v) = motion {
                    entities.minecarts[i].vel = v / 20.0;
                }
            }
            Key::Passing(crate::entity::passing::Passing::Falling(i)) => {
                if let Some(f) = self.levels[l].world.falling_mut(i) {
                    if let Some(p) = pos {
                        f.set_position(p);
                    }
                    if let Some(v) = motion {
                        f.set_motion(v);
                    }
                    super::objects::apply_falling(f, old, new, falling_state);
                }
            }
            _ => {
                if let Some(p) = pos {
                    entities.move_target(key, p, None);
                }
                if let Some(v) = motion {
                    entities.set_target_velocity(key, v / 20.);
                }
                super::objects::apply_object(entities, key, old, new);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::{Item, Tier, ToolKind};

    #[test]
    fn bucket_origins_age_keys_and_custom_data_round_trip_through_mob_commands() {
        for kind in [MobKind::Cod, MobKind::Tadpole, MobKind::Axolotl, MobKind::SulfurCube] {
            let mut m = Mob::new(kind, DVec3::ZERO, 0.);
            let sulfur = kind == MobKind::SulfurCube;
            if sulfur {
                m.set_sulfur_size(2);
            }
            let origin = if sulfur { "from_bucket" } else { "FromBucket" };
            let mut old = Compound::new();
            mob_tag(&m, &mut old);
            assert_eq!(old.boolean(origin), Some(kind == MobKind::Tadpole));
            let mut new = old.clone();
            new.put(origin, Tag::bool(true));
            new.put("Age", Tag::Int(-21));
            new.put("AgeLocked", Tag::bool(true));
            new.put("data", crate::nbt::parse("{counter:99L}").unwrap());
            if sulfur {
                new.put("Health", Tag::Float(6.75));
            }
            apply_mob(&mut m, &old, &new);
            let mut saved = Compound::new();
            mob_tag(&m, &mut saved);
            assert_eq!(saved.boolean(origin), Some(true));
            assert_eq!(saved.get("data"), new.get("data"));
            assert_eq!(saved.int("Age"), (kind != MobKind::Cod).then_some(-21));
            assert_eq!(saved.boolean("AgeLocked"), (kind != MobKind::Cod).then_some(true));
            if sulfur {
                assert!(m.baby && m.health == 6.75);
            }
            apply_mob(&mut m, &saved, &old);
            assert_eq!(m.came_from_bucket(), kind == MobKind::Tadpole);
            assert!(m.custom_data.is_none());
        }
    }

    /// An amplifier over 127 saves as a negative byte and reads back whole.
    #[test]
    fn high_amplifiers_read_back() {
        let active = Active::new(Effect::Speed, 200, 600);
        let Some(Tag::List(list)) = effects_tag(std::iter::once(&active)) else { panic!() };
        assert_eq!(effect_from_tag(&list[0]).unwrap().amplifier, 200);
    }

    #[test]
    fn firework_duration_survives_signed_nbt_bytes_and_mod_json() {
        use crate::content::fireworks::{Fireworks, rocket};
        use crate::mods::values::{item_json, read_item};
        for flight in [0, 2, 127, 128, 255] {
            let stack = rocket(Fireworks { flight, explosions: Vec::new() }, 3);
            let tag = stack_tag(&stack);
            let fireworks = tag.compound("components").unwrap().compound("minecraft:fireworks").unwrap();
            assert_eq!(fireworks.get("flight_duration"), Some(&Tag::Byte(flight as i8)));
            assert_eq!(stack_from_tag(&tag), Some(stack));
            let json = item_json(Some(&stack));
            assert_eq!(json["components"]["minecraft:fireworks"]["flight_duration"], flight);
            assert_eq!(read_item(&json), Ok(Some(stack)));
            let projectile = rocket(Fireworks { flight, explosions: Vec::new() }, 1);
            let loaded = Stack::new(Item::CROSSBOW, 1).with_bolt(Some(projectile));
            let restored = stack_from_tag(&stack_tag(&loaded)).unwrap();
            assert_eq!(restored.charged_projectiles(), [projectile]);
            let restored = read_item(&item_json(Some(&loaded))).unwrap().unwrap();
            assert_eq!(restored.charged_projectiles(), [projectile]);
            let bundle = Stack::new(crate::content::bundle::BUNDLE, 1)
                .with_payload(crate::inventory::components::Payload::Bundle(vec![stack]));
            assert_eq!(read_item(&item_json(Some(&bundle))), Ok(Some(bundle)));
        }
    }

    #[test]
    fn block_state_stack_values_round_trip_as_strings() {
        for text in [
            r#"light[block_state={level:"3"}]"#,
            r#"light[!block_state]"#,
            r#"jigsaw[block_state={orientation:"down_east",other:"unrecognised"}]"#,
            r#"barrier[block_state={waterlogged:"true"}]"#,
        ] {
            let stack = crate::agent::item_argument::parse(text).unwrap();
            let tag = stack_tag(&stack);
            assert_eq!(stack_from_tag(&tag), Some(stack), "{text}: {tag:?}");
        }
    }

    #[test]
    fn stacks_read_back() {
        let mut stack = Stack::new(Item::tool(ToolKind::Sword, Tier::Diamond), 1);
        stack.damage = 12;
        stack.enchants.set(Enchantment::Sharpness, 3);
        stack.name = StackName::new("Edge").unwrap();
        let tag = stack_tag(&stack);
        assert_eq!(tag.string("id"), Some("minecraft:diamond_sword"));
        assert_eq!(
            Tag::Compound(tag.clone()).to_snbt(),
            "{components:{\"minecraft:custom_name\":\"Edge\",\"minecraft:damage\":12,\
             \"minecraft:enchantments\":{\"minecraft:sharpness\":3}},count:1,id:\"minecraft:diamond_sword\"}"
        );
        let back = stack_from_tag(&tag).unwrap();
        assert_eq!((back.item, back.damage, back.name, back.enchants), (stack.item, 12, stack.name, stack.enchants));
        let mut empty = tag.clone();
        empty.put("count", Tag::Int(0));
        assert!(stack_from_tag(&empty).is_none());
    }

    /// v1.6 Track 5: the tag carries every component the game keeps, so a
    /// stack reads back from its tag alone.
    #[test]
    fn every_component_the_game_keeps_reads_back() {
        use crate::inventory::components::*;
        let item = |id: &str| crate::java_registry::item(id, "").unwrap_or_else(|| panic!("{id}"));
        let with = |id: &str, p: Payload| Stack { payload: p.intern(), ..Stack::new(item(id), 1) };
        let mut sword = Stack::new(Item::tool(ToolKind::Sword, Tier::Diamond), 1);
        sword.name = StackName::new("Edge").unwrap();
        sword.enchants.set(Enchantment::Sharpness, 2);
        let explosion = crate::content::fireworks::Explosion::from_json(
            &serde_json::json!({"shape":"star","colors":[16711680],"fade_colors":[255],"has_trail":true}),
        )
        .unwrap();
        let mut stacks = vec![
            with(
                "written_book",
                Payload::WrittenBook(WrittenBook {
                    title: "Tale".into(),
                    author: "Ada".into(),
                    generation: 1,
                    pages: vec!["one".into(), "two §cred".into()],
                    resolved: true,
                }),
            ),
            with("writable_book", Payload::WritableBook(vec!["draft".into(), String::new()])),
            with("bundle", Payload::Bundle(vec![sword, Stack::new(Item::DIAMOND, 3)])),
            with("shulker_box", Payload::Container(vec![None, Some(Stack::new(Item::DIAMOND, 64)), Some(sword)])),
            with(
                "firework_rocket",
                Payload::Fireworks(crate::content::fireworks::Fireworks {
                    flight: 2,
                    explosions: vec![explosion.clone()],
                }),
            ),
            with("firework_star", Payload::Explosion(explosion)),
            with(
                "white_banner",
                Payload::Banner(BannerPatterns {
                    base: None,
                    layers: vec![BannerLayer {
                        pattern: BannerPattern::all().nth(1).unwrap(),
                        color: crate::color::DyeColor::Red,
                    }],
                    ominous: false,
                }),
            ),
            with("wolf_spawn_egg", Payload::WolfVariant(3)),
            with("rabbit_spawn_egg", Payload::RabbitVariant(1)),
        ];
        let mut pot = PotDecorations::EMPTY;
        pot.sides[PotDecorations::FRONT] = Some(Stack::new(item("archer_pottery_sherd"), 1));
        stacks.push(with("decorated_pot", Payload::Pot(Box::new(pot))));
        let mut armor = Stack::new(item("diamond_chestplate"), 1);
        armor.trim = Some(Trim {
            pattern: TrimPattern::from_name("coast").unwrap(),
            material: TrimMaterial::from_name("gold").unwrap(),
        });
        armor.damage = 5;
        stacks.push(armor);
        let mut map = Stack::new(Item::FILLED_MAP, 1);
        map.map_id = Some(7);
        stacks.push(map);
        let mut compass = Stack::new(Item::COMPASS, 1);
        compass.lodestone = Some(crate::inventory::Lodestone {
            target: Some((glam::IVec3::new(1, -2, 3), crate::world::terrain::Dimension::Nether)),
        });
        let json = crate::mods::values::item_json(Some(&compass));
        assert_eq!(crate::mods::values::read_item(&json), Ok(Some(compass)));
        stacks.push(compass);
        let mut lost = Stack::new(Item::COMPASS, 1);
        lost.lodestone = Some(crate::inventory::Lodestone { target: None });
        stacks.push(lost);
        let mut named = Stack::new(Item::DIAMOND, 1);
        named.item_name = crate::inventory::ItemName::new("item.minecraft.emerald");
        stacks.push(named);
        let mut book = Stack::new(Item::ENCHANTED_BOOK, 1);
        book.enchants.set(Enchantment::Mending, 1);
        stacks.push(book);
        let mut bucket = Stack::new(Item::AXOLOTL_BUCKET, 1);
        bucket.entity_data = 3;
        stacks.push(bucket);
        let mut head = Stack::new(item("player_head"), 1);
        let mut extra = crate::inventory::extra::Extra::default();
        extra.set_json("profile", &serde_json::json!("Steve")).unwrap();
        head.extra = extra.intern();
        stacks.push(head);
        let mut hive = Stack::new(item("beehive"), 1);
        hive.hive = Some(crate::world::bees::HiveItem { bees: [const { None }; 3], honey: 3 }.intern());
        stacks.push(hive);
        for s in stacks {
            let tag = stack_tag(&s);
            assert_eq!(stack_from_tag(&tag), Some(s), "{}", Tag::Compound(tag.clone()).to_snbt());
        }
        let mut book = Stack::new(Item::ENCHANTED_BOOK, 1);
        book.enchants.set(Enchantment::Mending, 1);
        let tag = Tag::Compound(stack_tag(&book)).to_snbt();
        assert!(tag.contains("\"minecraft:stored_enchantments\":{\"minecraft:mending\":1}"), "{tag}");
    }

    #[test]
    fn curses_use_registry_ids() {
        assert_eq!(enchantment_id(Enchantment::BindingCurse), "binding_curse");
        assert_eq!(enchantment_id(Enchantment::FireAspect), "fire_aspect");
        assert_eq!(
            Enchantment::from_name(&enchantment_id(Enchantment::VanishingCurse)),
            Some(Enchantment::VanishingCurse)
        );
    }
}
