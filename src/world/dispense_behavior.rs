//! v1.9 Track 7 (DEF-05): Java 26.4's `dispense_behavior` registry
//! (`data/<ns>/dispense_behavior/*.json`), its 24 behaviour types
//! (`DispenseBehaviorTypes`) and the `minecraft:dispense_behavior` item
//! component.
//!
//! In 26.4 a dispenser asks the item's component for an entry of the
//! registry, a list of behaviours, and runs them in order
//! (`DispenseBehavior.dispense`): a behaviour that fails passes the item to
//! the next; one that succeeds, or fails and stops (a full respawn anchor,
//! a full container in front of a dropper), ends the dispense with its
//! smoke and its sound. With no behaviour left the dispenser plays 1001
//! and its smoke. The dropper runs the `minecraft:dropper` entry whatever
//! it holds.
//!
//! The 27 built-in entries (`tests/fixtures/java/26.4/packs_commands.json`,
//! extracted by `tools/extract_java_pack_command_fixtures.py`) give exactly
//! what [`super::dispensing`] already does, so while no pack changes the
//! entry an item uses the game keeps that code path, and the vanilla
//! tests hold. A pack that replaces an entry (or adds one) is read at
//! every install ([`build`]); a dispenser whose item uses a changed entry
//! hands it to the entity pass, where [`World::run_dispense_steps`] runs the
//! pack's list step by step with the blocks and entities in front. A check
//! costs one atomic load while no pack changes an entry.
//!
//! Item stacks carry no component overrides in VoxelCraft, so each item
//! uses its default entry ([`item_entry`]); an entry a pack adds under its
//! own name is loaded and validated, but no item names it.

use std::collections::BTreeMap;
use std::sync::{Arc, OnceLock};

use crate::datapack::active::{self, View};

use glam::{DVec3, IVec3};
use serde_json::Value;

use super::{
    World,
    automation::Output,
    block::{Block, Facing},
    dispensing::{self, Behaviour},
    redstone_blocks as r,
    vibration::{EventSource, GameEvent},
};
use crate::entity::{Entities, dispensed::DispenseTarget};
use crate::event_cues::Cue;
use crate::inventory::Stack;
use crate::item::Item;

/// `DispenseBehaviorTypes.bootstrap`'s names, in registry order.
pub const TYPES: [&str; 24] = [
    "brush_armadillo",
    "charge_respawn_anchor",
    "convert_to_mud",
    "drop_item",
    "empty_bucket",
    "equip",
    "equip_chest",
    "equip_sulfur_cube",
    "fill_bottle",
    "fill_bucket",
    "grow_plant",
    "ignite",
    "insert_into_container",
    "place_armor_stand",
    "place_boat",
    "place_minecart",
    "place_block",
    "shear",
    "shoot_projectile",
    "spawn_golem_from_carved_pumpkin",
    "spawn_mob",
    "spawn_tnt",
    "spawn_wither_from_wither_skeleton_skull",
    "transform_block",
];

/// A `FloatProvider` (`FloatProviders.CODEC`): a number or one of its
/// typed objects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FloatProvider {
    Constant(f32),
    /// `uniform`: `min_inclusive` to `max_exclusive`.
    Uniform(f32, f32),
    /// `trapezoid`: `min`, `max`, `plateau`.
    Trapezoid(f32, f32, f32),
    /// `clamped_normal`: `mean`, `deviation`, `min`, `max`.
    ClampedNormal(f32, f32, f32, f32),
}

impl FloatProvider {
    fn parse(v: &Value) -> Result<Self, String> {
        if let Some(n) = v.as_f64() {
            return Ok(Self::Constant(n as f32));
        }
        let o = v.as_object().ok_or_else(|| format!("Not a float provider: {v}"))?;
        let num = |k: &str| o.get(k).and_then(Value::as_f64).map(|n| n as f32).ok_or_else(|| format!("No key {k}"));
        match o.get("type").and_then(Value::as_str).map(crate::datapack::bare) {
            Some("constant") => Ok(Self::Constant(num("value")?)),
            Some("uniform") => Ok(Self::Uniform(num("min_inclusive")?, num("max_exclusive")?)),
            Some("trapezoid") => Ok(Self::Trapezoid(num("min")?, num("max")?, num("plateau")?)),
            Some("clamped_normal") => {
                Ok(Self::ClampedNormal(num("mean")?, num("deviation")?, num("min")?, num("max")?))
            }
            other => Err(format!("Unknown float provider type: {other:?}")),
        }
    }

    /// `FloatProvider.sample` from two uniform draws in `[0, 1)`.
    pub fn sample(self, a: f32, b: f32) -> f32 {
        match self {
            Self::Constant(v) => v,
            Self::Uniform(lo, hi) => lo + a * (hi - lo),
            Self::Trapezoid(lo, hi, plateau) => {
                let range = hi - lo;
                let slope = (range - plateau) / 2.0;
                let rest = range - slope;
                lo + a * rest + b * slope
            }
            Self::ClampedNormal(mean, deviation, lo, hi) => {
                // Box-Muller from the two draws, as `nextGaussian` does.
                let g = (-2.0 * (1.0 - a).max(f32::MIN_POSITIVE).ln()).sqrt() * (std::f32::consts::TAU * b).cos();
                (mean + g * deviation).clamp(lo, hi)
            }
        }
    }
}

/// `ShootProjectileDispenseBehavior.DispenseSound`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShotSound {
    /// The sound event id, without `minecraft:`.
    pub sound: String,
    pub volume: FloatProvider,
    pub pitch: FloatProvider,
}

/// `ShootProjectileDispenseBehavior`'s fields.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub offset: DVec3,
    pub scale: f64,
    /// 0 to 128.
    pub uncertainty: f32,
    /// 0 to 128.
    pub power: f32,
    pub sound: Option<ShotSound>,
}

/// One behaviour of an entry.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    BrushArmadillo,
    ChargeRespawnAnchor,
    ConvertToMud,
    DropItem,
    EmptyBucket,
    Equip,
    EquipChest,
    EquipSulfurCube,
    FillBottle,
    FillBucket,
    GrowPlant,
    Ignite,
    InsertIntoContainer,
    PlaceArmorStand,
    PlaceBoat,
    PlaceMinecart,
    PlaceBlock,
    Shear,
    ShootProjectile(Shot),
    SpawnGolemFromCarvedPumpkin,
    SpawnMob,
    SpawnTnt,
    SpawnWitherFromWitherSkeletonSkull,
    /// The `block_transformer` it names, without `minecraft:`.
    TransformBlock(String),
}

impl Step {
    /// The type's registry name.
    pub fn type_name(&self) -> &'static str {
        TYPES[match self {
            Step::BrushArmadillo => 0,
            Step::ChargeRespawnAnchor => 1,
            Step::ConvertToMud => 2,
            Step::DropItem => 3,
            Step::EmptyBucket => 4,
            Step::Equip => 5,
            Step::EquipChest => 6,
            Step::EquipSulfurCube => 7,
            Step::FillBottle => 8,
            Step::FillBucket => 9,
            Step::GrowPlant => 10,
            Step::Ignite => 11,
            Step::InsertIntoContainer => 12,
            Step::PlaceArmorStand => 13,
            Step::PlaceBoat => 14,
            Step::PlaceMinecart => 15,
            Step::PlaceBlock => 16,
            Step::Shear => 17,
            Step::ShootProjectile(_) => 18,
            Step::SpawnGolemFromCarvedPumpkin => 19,
            Step::SpawnMob => 20,
            Step::SpawnTnt => 21,
            Step::SpawnWitherFromWitherSkeletonSkull => 22,
            Step::TransformBlock(_) => 23,
        }]
    }

    /// `DispenseBehavior.DIRECT_CODEC`: one behaviour object.
    pub fn parse(v: &Value) -> Result<Step, String> {
        let o = v.as_object().ok_or_else(|| format!("Not a JSON object: {v}"))?;
        let kind = o.get("type").and_then(Value::as_str).ok_or("No key type in MapLike")?;
        let kind = crate::datapack::bare(kind);
        Ok(match kind {
            "brush_armadillo" => Step::BrushArmadillo,
            "charge_respawn_anchor" => Step::ChargeRespawnAnchor,
            "convert_to_mud" => Step::ConvertToMud,
            "drop_item" => Step::DropItem,
            "empty_bucket" => Step::EmptyBucket,
            "equip" => Step::Equip,
            "equip_chest" => Step::EquipChest,
            "equip_sulfur_cube" => Step::EquipSulfurCube,
            "fill_bottle" => Step::FillBottle,
            "fill_bucket" => Step::FillBucket,
            "grow_plant" => Step::GrowPlant,
            "ignite" => Step::Ignite,
            "insert_into_container" => Step::InsertIntoContainer,
            "place_armor_stand" => Step::PlaceArmorStand,
            "place_boat" => Step::PlaceBoat,
            "place_minecart" => Step::PlaceMinecart,
            "place_block" => Step::PlaceBlock,
            "shear" => Step::Shear,
            "spawn_golem_from_carved_pumpkin" => Step::SpawnGolemFromCarvedPumpkin,
            "spawn_mob" => Step::SpawnMob,
            "spawn_tnt" => Step::SpawnTnt,
            "spawn_wither_from_wither_skeleton_skull" => Step::SpawnWitherFromWitherSkeletonSkull,
            "transform_block" => {
                let t = o.get("transformer").and_then(Value::as_str).ok_or("No key transformer in MapLike")?;
                Step::TransformBlock(crate::datapack::bare(t).to_string())
            }
            "shoot_projectile" => {
                let offset = o
                    .get("offset")
                    .and_then(Value::as_array)
                    .filter(|a| a.len() == 3)
                    .and_then(|a| Some(DVec3::new(a[0].as_f64()?, a[1].as_f64()?, a[2].as_f64()?)))
                    .ok_or("No key offset in MapLike")?;
                let scale = o.get("scale").and_then(Value::as_f64).ok_or("No key scale in MapLike")?;
                // `ExtraCodecs.floatRange(0, 128)`.
                let ranged = |k: &str| -> Result<f32, String> {
                    let n = o.get(k).and_then(Value::as_f64).ok_or_else(|| format!("No key {k} in MapLike"))? as f32;
                    if (0.0..=128.0).contains(&n) {
                        Ok(n)
                    } else {
                        Err(format!("Value {n} outside of range [0.0:128.0]"))
                    }
                };
                let sound = match o.get("sound") {
                    None => None,
                    Some(s) => {
                        let id = s.get("sound").and_then(Value::as_str).ok_or("No key sound in MapLike")?;
                        Some(ShotSound {
                            sound: crate::datapack::bare(id).to_string(),
                            volume: FloatProvider::parse(s.get("volume").ok_or("No key volume in MapLike")?)?,
                            pitch: FloatProvider::parse(s.get("pitch").ok_or("No key pitch in MapLike")?)?,
                        })
                    }
                };
                Step::ShootProjectile(Shot {
                    offset,
                    scale,
                    uncertainty: ranged("uncertainty")?,
                    power: ranged("power")?,
                    sound,
                })
            }
            other => {
                return Err(format!(
                    "Unknown registry key in ResourceKey[minecraft:root / minecraft:dispense_behavior_type]: minecraft:{other}"
                ));
            }
        })
    }

    /// `DispenseBehavior.LIST_CODEC`: an entry file.
    pub fn parse_list(v: &Value) -> Result<Vec<Step>, String> {
        v.as_array().ok_or_else(|| format!("Not a list: {v}"))?.iter().map(Step::parse).collect()
    }
}

/// The built-in entries, by name without `minecraft:`.
pub fn builtin() -> &'static BTreeMap<String, Vec<Step>> {
    static BUILTIN: OnceLock<BTreeMap<String, Vec<Step>>> = OnceLock::new();
    BUILTIN.get_or_init(|| {
        let fixture: Value =
            serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/packs_commands.min.json"))).expect("fixture");
        fixture["dispense_behavior"]
            .as_object()
            .expect("dispense_behavior")
            .iter()
            .map(|(name, list)| (name.clone(), Step::parse_list(list).expect("built-in dispense behaviour")))
            .collect()
    })
}

/// The `minecraft:dispense_behavior` component an item has by default
/// (`Item.Properties.dispenseBehavior`, `minecraft:default` otherwise),
/// from the 26.3 behaviour the game already gives it.
pub fn item_entry(item: Item) -> &'static str {
    match dispensing::behaviour(item) {
        Behaviour::Projectile => match item {
            Item::FIRE_CHARGE => "fire_charge",
            crate::world::trial::WIND_CHARGE => "wind_charge",
            crate::content::fireworks::FIREWORK_ROCKET => "firework_rocket",
            Item::EXPERIENCE_BOTTLE | Item::LINGERING_POTION => "thrown_potion",
            _ if item.as_splash_potion().is_some() => "thrown_potion",
            _ => "default_projectile",
        },
        Behaviour::Default | Behaviour::SulfurCubeBlock => "default",
        Behaviour::ArmorStand => "armor_stand",
        Behaviour::ChestOnMount => "chest",
        Behaviour::Boat => "boat",
        Behaviour::FilledBucket => "filled_bucket",
        Behaviour::EmptyBucket => "empty_bucket",
        Behaviour::FlintAndSteel => "flint_and_steel",
        Behaviour::BoneMeal => "bone_meal",
        Behaviour::Tnt => "tnt",
        Behaviour::WitherSkull => "wither_skeleton_skull",
        Behaviour::CarvedPumpkin => "carved_pumpkin",
        Behaviour::ShulkerBox => "shulker_box",
        Behaviour::GlassBottle => "glass_bottle",
        Behaviour::Glowstone => "glowstone",
        Behaviour::Shears => "shears",
        Behaviour::Brush => "brush",
        Behaviour::Honeycomb => "honeycomb",
        Behaviour::WaterPotion => "potion",
        Behaviour::Minecart => "minecart",
        Behaviour::Equipment => "equipment",
        Behaviour::SpawnEgg => "spawn_egg",
    }
}

/// The entries the installed packs changed or added, by name (a pack's
/// own namespace keeps its prefix).
pub(crate) type Entries = BTreeMap<String, Arc<[Step]>>;

/// The steps of entry `name` (no namespace for `minecraft:`) when a pack
/// changed it, `None` while it is as built in.
pub fn changed_named(name: &str) -> Option<Arc<[Step]>> {
    active::read(active::DISPENSE, |a| a.dispense.get(name).cloned())
}

/// [`changed_named`] for the entry `item` uses.
#[inline]
pub fn changed(item: Item) -> Option<Arc<[Step]>> {
    active::snapshot(active::DISPENSE)?.dispense.get(item_entry(item)).cloned()
}

/// The steps entry `name` runs now: a pack's, else the built-in one.
pub fn steps(name: &str) -> Option<View<[Step]>> {
    changed_named(name).map(View::Shared).or_else(|| Some(View::Builtin(builtin().get(name)?.as_slice())))
}

/// Reads the packs' `dispense_behavior` files. A file that fails to
/// decode leaves the built-in entry.
pub(crate) fn build(packs: &crate::datapack::DataPacks) -> Entries {
    let mut entries = Entries::new();
    for (id, bytes) in packs.files("dispense_behavior") {
        let parsed =
            serde_json::from_slice::<Value>(&bytes).map_err(|e| e.to_string()).and_then(|v| Step::parse_list(&v));
        match parsed {
            Ok(list) => {
                let name = crate::datapack::bare(&id).to_string();
                if builtin().get(&name) != Some(&list) {
                    entries.insert(name, list.into());
                }
            }
            Err(e) => log::warn!("dispense_behavior {id}: {e}"),
        }
    }
    entries
}

/// What one behaviour made of the dispense (`DispenseBehavior.DispenseResult`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Outcome {
    /// `failure`: the next behaviour tries.
    Failure,
    /// `stoppingFailure`: the dispense ends, the item stays.
    Stop,
    /// `success`.
    Success,
}

impl World {
    /// `DispenseBehavior.dispense` with a pack's `steps` for the item in
    /// `slot` of the dispenser (or dropper) at `p`: each behaviour in turn
    /// until one succeeds or stops; its smoke and sound, or 1001 and the
    /// smoke when none did.
    pub(super) fn run_dispense_steps(
        &mut self,
        entities: &mut Entities,
        players: &mut [DispenseTarget<'_>],
        p: IVec3,
        facing: u8,
        slot: usize,
        steps: &[Step],
    ) {
        for step in steps {
            let Some(stack) = self.container_stack(p, slot) else { return };
            let outcome = self.dispense_step(entities, players, p, facing, slot, stack, step);
            if outcome == Outcome::Failure {
                continue;
            }
            // `insert_into_container` plays nothing and puffs no smoke.
            if *step == Step::InsertIntoContainer {
                return;
            }
            self.dispense_smoke(p, facing);
            if outcome == Outcome::Stop {
                self.block_cue_sound(p, Cue::DispenserFail);
                return;
            }
            let front = p + r::direction(facing);
            match step {
                Step::Ignite => self.block_cue_sound(front, Cue::FlintAndSteelUse),
                Step::FillBottle => {
                    let at = p.as_dvec3() + DVec3::splat(0.5) + r::direction(facing).as_dvec3() * 0.5;
                    self.cue_sound(at, Cue::BottleFill);
                }
                Step::ShootProjectile(shot) => {
                    let (cue, pitch) = match &shot.sound {
                        Some(s) => {
                            let (a, b) = (self.roll_f32(), self.roll_f32());
                            (Cue::from_event(&s.sound), s.pitch.sample(a, b))
                        }
                        None => (Some(Cue::DispenserLaunch), 1.2),
                    };
                    if let Some(cue) = cue {
                        self.block_cue_sound_at(p, cue, pitch);
                    }
                }
                _ => self.block_cue_sound(p, Cue::DispenserDispense),
            }
            return;
        }
        self.block_cue_sound(p, Cue::DispenserFail);
        self.dispense_smoke(p, facing);
    }

    /// A uniform draw in `[0, 1)` from the world's random.
    fn roll_f32(&mut self) -> f32 {
        (self.roll() >> 40) as f32 / (1u64 << 24) as f32
    }

    /// One used up of the stack in `slot`.
    fn consume_one(&mut self, p: IVec3, slot: usize, stack: Stack) {
        self.set_container_stack(p, slot, (stack.count > 1).then(|| Stack { count: stack.count - 1, ..stack }));
    }

    /// One behaviour, `execute` of its `DispenseBehavior` class.
    #[allow(clippy::too_many_arguments)]
    fn dispense_step(
        &mut self,
        entities: &mut Entities,
        players: &mut [DispenseTarget<'_>],
        p: IVec3,
        facing: u8,
        slot: usize,
        stack: Stack,
        step: &Step,
    ) -> Outcome {
        let d = r::direction(facing);
        let front = p + d;
        let one = Stack { count: 1, ..stack };
        let ok = |done: bool| if done { Outcome::Success } else { Outcome::Failure };
        match step {
            Step::DropItem => {
                self.consume_one(p, slot, stack);
                entities.dispense_item(one, p, d);
                Outcome::Success
            }
            Step::InsertIntoContainer => {
                if self.container_kind(front).is_some() {
                    if self.insert_container(front, one, -d).is_none() {
                        self.consume_one(p, slot, stack);
                        Outcome::Success
                    } else {
                        Outcome::Stop
                    }
                } else if self.automation_cart_at(front) {
                    // A container cart's box: delivered after this pass.
                    self.automation_dropper_cart(p, facing, slot, stack);
                    Outcome::Success
                } else {
                    Outcome::Failure
                }
            }
            Step::Equip => {
                let done =
                    dispensing::equippable(stack.item).is_some() && entities.equip_dispensed(front, one, players);
                if done {
                    self.consume_one(p, slot, stack);
                }
                ok(done)
            }
            Step::EquipChest => {
                let done = stack.item.block() == Some(Block::CHEST) && entities.chest_onto_mount(front);
                if done {
                    self.consume_one(p, slot, stack);
                }
                ok(done)
            }
            Step::EquipSulfurCube => {
                let done = crate::entity::sulfur_cube::swallowable(stack.item) && entities.feed_sulfur_cube(front, one);
                if done {
                    self.consume_one(p, slot, stack);
                }
                ok(done)
            }
            Step::FillBottle => {
                let filled = if self.harvest_dispensed_hive(entities, front) {
                    Some(Item::HONEY_BOTTLE)
                } else if self.get_block(front).is_some_and(|b| b.holds_water()) {
                    Some(Item::potion(crate::potion::Potion::WATER))
                } else {
                    None
                };
                match filled {
                    Some(item) => {
                        self.emit_block_event(p, GameEvent::FluidPickup, EventSource::NONE, None);
                        self.consume_with_remainder(p, facing, slot, item);
                        Outcome::Success
                    }
                    None => Outcome::Failure,
                }
            }
            Step::FillBucket => match crate::survival_items::bucket::pick_up(self, front).map(|(item, _)| item) {
                Some(item) => {
                    self.emit_block_event(front, GameEvent::FluidPickup, EventSource::NONE, None);
                    self.consume_with_remainder(p, facing, slot, item);
                    Outcome::Success
                }
                None => Outcome::Failure,
            },
            Step::EmptyBucket => {
                let filled = dispensing::behaviour(stack.item) == Behaviour::FilledBucket;
                match filled.then(|| self.empty_dispensed_container(front, stack, one)).flatten() {
                    Some(item) => {
                        self.consume_with_remainder(p, facing, slot, item);
                        Outcome::Success
                    }
                    None => Outcome::Failure,
                }
            }
            Step::GrowPlant => {
                let done = self.dispense_bone_meal(front);
                if done {
                    self.consume_one(p, slot, stack);
                }
                ok(done)
            }
            Step::Ignite => {
                let done =
                    entities.ignite_dispensed(front, self.rules.tnt_explodes) || self.ignite_dispensed_block(front);
                if done {
                    self.wear_dispensed(p, slot, 1);
                }
                ok(done)
            }
            Step::PlaceArmorStand => {
                // Java spawns the stand whatever the item is.
                self.consume_one(p, slot, stack);
                self.queue_dispensed(p, facing, Output::Stand, one);
                Outcome::Success
            }
            Step::PlaceBoat => {
                let done = stack.item.boat_of().is_some() && self.dispensed_boat_pos(p, d).is_some();
                if done {
                    self.consume_one(p, slot, stack);
                    self.queue_dispensed(p, facing, Output::Boat, one);
                }
                ok(done)
            }
            Step::PlaceMinecart => {
                use crate::entity::minecart::CartKind;
                let cart = CartKind::from_item(stack.item).is_some_and(|k| k.boat().is_none() && k.cushion().is_none());
                let done = cart && self.dispensed_cart_pos(p, d).is_some();
                if done {
                    self.consume_one(p, slot, stack);
                    self.queue_dispensed(p, facing, Output::Cart, one);
                }
                ok(done)
            }
            Step::PlaceBlock => {
                let done = if crate::content::shulker_box::is_shulker_box(stack.item) {
                    self.dispense_shulker_box(front, d, &one)
                } else {
                    self.place_dispensed_block(front, d, stack.item)
                };
                if done {
                    self.consume_one(p, slot, stack);
                }
                ok(done)
            }
            Step::Shear => {
                let done = if self.get_block(front).and_then(super::bees::hive).is_some_and(|(_, _, honey)| honey == 5)
                {
                    let state = self.get_block(front);
                    self.drop_honeycomb_by(front, state, Some(stack), None);
                    self.harvest_dispensed_hive(entities, front);
                    true
                } else {
                    entities.with_sequences(self, |e| e.shear_dispensed_with(front, stack))
                };
                if done {
                    self.wear_dispensed(p, slot, 1);
                }
                ok(done)
            }
            Step::ShootProjectile(shot) => {
                if dispensing::projectile(stack.item).is_none() {
                    return Outcome::Failure;
                }
                self.consume_one(p, slot, stack);
                // `DispenserBlock.getDispensePosition(source, scale, offset)`.
                let pos = p.as_dvec3() + DVec3::splat(0.5) + d.as_dvec3() * shot.scale + shot.offset;
                if !entities.dispense_shot(one, pos, d, f64::from(shot.power), f64::from(shot.uncertainty)) {
                    // Arrows, fire charges and rockets keep their own spawn.
                    self.queue_dispensed(p, facing, Output::Shot, one);
                }
                Outcome::Success
            }
            Step::SpawnGolemFromCarvedPumpkin => {
                let done = self.place_dispensed_pumpkin(front);
                if done {
                    self.consume_one(p, slot, stack);
                }
                ok(done)
            }
            Step::SpawnWitherFromWitherSkeletonSkull => {
                let done = self.place_dispensed_wither_skull(front, d);
                if done {
                    self.consume_one(p, slot, stack);
                }
                ok(done)
            }
            Step::SpawnMob => {
                let peaceful = self.rules.difficulty == 0;
                let allowed = crate::content::spawn_egg::egg_of(stack.item).map(|e| e.peaceful).or_else(|| {
                    (stack.item == crate::content::spawn_egg::ENDER_DRAGON)
                        .then_some(crate::content::spawn_egg::ENDER_DRAGON_PEACEFUL)
                });
                let done = allowed.is_some_and(|ok| ok || !peaceful);
                if done {
                    self.consume_one(p, slot, stack);
                    self.queue_dispensed(p, facing, Output::Egg, one);
                    self.emit_block_event(p, GameEvent::EntityPlace, EventSource::NONE, None);
                }
                ok(done)
            }
            Step::SpawnTnt => {
                if !self.rules.tnt_explodes {
                    return Outcome::Failure;
                }
                self.consume_one(p, slot, stack);
                self.primed_tnt.push((front, false));
                self.emit_block_event(front, GameEvent::EntityPlace, EventSource::NONE, None);
                Outcome::Success
            }
            Step::TransformBlock(transformer) => {
                // Only the honeycomb's transformer has a dispenser half in
                // the game; the tools' transformers are the player's.
                let done = transformer == "honeycomb" && self.wax_copper(front);
                if done {
                    self.consume_one(p, slot, stack);
                }
                ok(done)
            }
            Step::BrushArmadillo => {
                let done = entities.brush_dispensed(front);
                if done {
                    self.wear_dispensed(p, slot, 16);
                }
                ok(done)
            }
            Step::ChargeRespawnAnchor => match self.dispense_glowstone(front) {
                Some(true) => {
                    self.consume_one(p, slot, stack);
                    Outcome::Success
                }
                Some(false) => Outcome::Stop,
                None => Outcome::Failure,
            },
            Step::ConvertToMud => {
                let water = stack.item.as_potion() == Some(crate::potion::Potion::WATER);
                if water && self.dispense_water_onto_dirt(front) {
                    self.consume_with_remainder(p, facing, slot, Item::GLASS_BOTTLE);
                    Outcome::Success
                } else {
                    Outcome::Failure
                }
            }
        }
    }

    /// `PlaceBlockDispenseBehavior` for a block item other than a shulker
    /// box: its default state into a replaceable cell in front, a pillar,
    /// trapdoor or rail turned by the dispenser.
    fn place_dispensed_block(&mut self, front: IVec3, toward: IVec3, item: Item) -> bool {
        let Some(block) = item.block() else { return false };
        if !self.get_block(front).is_some_and(|b| b.is_replaceable()) {
            return false;
        }
        let block = self.dispensed_state(front, toward, block);
        if !self.set_block(front, block) {
            return false;
        }
        self.redstone_placed_by(front);
        self.emit_block_event(front, GameEvent::BlockPlace, EventSource::NONE, None);
        true
    }

    /// `getStateForPlacement` of pillars, trapdoors and rails for Java's
    /// `DirectionalPlaceContext`: it clicks the floor of the cell in front,
    /// or with nothing below the side the dispenser shoots from, and looks
    /// its way (north for one that points up or down).
    fn dispensed_state(&mut self, front: IVec3, toward: IVec3, block: Block) -> Block {
        use super::copper::{self, Family};
        let there = self.get_block(front).unwrap_or(Block::AIR);
        let face = if self.get_block(front - IVec3::Y) == Some(Block::AIR) { toward } else { IVec3::Y };
        let ctx = crate::session::placement::PlaceContext {
            clicked: front,
            clicked_block: there,
            face,
            click: DVec3::new(0.5, 0.0, 0.5),
            at: front,
            facing: Facing::from_offset(toward).unwrap_or(Facing::North),
            look: glam::Vec3::NEG_Y,
            sneaking: false,
        };
        let turned = if let Some(trapdoor) = super::mount_states::trapdoor_placed(block, &ctx) {
            self.placed_redstone_state(front, trapdoor)
        } else if let Some(rail) = super::rails::placed(block, ctx.facing) {
            rail
        } else if copper::state(block).is_some_and(|c| c.family == Family::Chain) {
            copper::placed(block, &ctx, |_| None).flatten().unwrap_or(block)
        } else if super::end_blocks::pillar_axis(block).is_some() {
            super::end_blocks::placed(block, face, None)
        } else {
            crate::session::placement::along_side(block, face)
        };
        turned.with_water(super::waterlog::holds_source(there))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_built_in_entries_parse_and_name_every_type() {
        let entries = builtin();
        assert_eq!(entries.len(), 27);
        let mut used: Vec<&str> = entries.values().flatten().map(Step::type_name).collect();
        used.sort_unstable();
        used.dedup();
        assert_eq!(used.len(), 24, "the 27 entries use every type");
        for name in TYPES {
            let step = Step::parse(&serde_json::json!({"type": format!("minecraft:{name}"), "transformer": "honeycomb", "offset": [0, 0, 0], "scale": 1, "uncertainty": 1, "power": 1})).unwrap();
            assert_eq!(step.type_name(), name);
        }
        assert!(Step::parse(&serde_json::json!({"type": "minecraft:launch"})).is_err());
        let too_strong = serde_json::json!({"type": "shoot_projectile", "offset": [0, 0, 0], "scale": 1, "uncertainty": 1, "power": 129});
        assert!(Step::parse(&too_strong).unwrap_err().contains("outside of range"));
    }

    #[test]
    fn every_item_names_a_built_in_entry() {
        for i in 0..=u16::MAX {
            let item = Item(i);
            if item.is_valid() {
                assert!(builtin().contains_key(item_entry(item)), "{item:?}");
            }
        }
    }

    #[test]
    fn float_providers_sample_their_ranges() {
        let t = FloatProvider::parse(&serde_json::json!({"type": "trapezoid", "min": 0.8, "max": 1.2, "plateau": 0.0}))
            .unwrap();
        assert!((t.sample(0.0, 0.0) - 0.8).abs() < 1e-6);
        assert!((t.sample(0.999, 0.999) - 1.2).abs() < 1e-3);
        let u = FloatProvider::parse(
            &serde_json::json!({"type": "minecraft:uniform", "min_inclusive": 0.5, "max_exclusive": 1.5}),
        )
        .unwrap();
        assert!((u.sample(0.5, 0.0) - 1.0).abs() < 1e-6);
        assert_eq!(FloatProvider::parse(&serde_json::json!(1.2)).unwrap(), FloatProvider::Constant(1.2));
    }
}
