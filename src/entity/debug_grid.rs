//! v1.14 Track 16: the entities of a debug world
//! (`DebugLevelSource.spawnOriginalMobs`): one of each type on the grid of
//! [`crate::world::debug_world::entity_grid`], named after its type, which
//! nothing moves or hurts, and over each that can have young, one of those
//! which never grows up.
//!
//! The types this game keeps no entity of on its own (dropped items,
//! projectiles, hanging entities, lightning, falling
//! blocks, the Ender Dragon and what it has no entity for at all) leave their
//! place empty.

use glam::DVec3;
use serde_json::Value;

use super::cat_spawner::VARIANTS as CAT_VARIANTS;
use super::decor::Decor;
use super::minecart::CartKind;
use super::mob::{DEATH_TIME, Mob, MobKind};
use super::nether::Weapon;
use super::sulfur_cube::{ADULT_SIZE, BABY_SIZE};
use super::tnt::{self, PrimedTnt};
use super::{Entities, portal_travel};
use crate::inventory::{Stack, StackName};
use crate::world::debug_world;

/// The types of `AgeableMob`s whose `canBeABaby` holds.
const HAVE_YOUNG: [&str; 36] = [
    "armadillo",
    "axolotl",
    "bee",
    "camel",
    "cat",
    "chicken",
    "cow",
    "dolphin",
    "donkey",
    "fox",
    "glow_squid",
    "goat",
    "happy_ghast",
    "hoglin",
    "horse",
    "llama",
    "mooshroom",
    "mule",
    "nautilus",
    "ocelot",
    "panda",
    "pig",
    "polar_bear",
    "rabbit",
    "sheep",
    "skeleton_horse",
    "sniffer",
    "squid",
    "strider",
    "sulfur_cube",
    "trader_llama",
    "turtle",
    "villager",
    "wandering_trader",
    "wolf",
    "zombie_horse",
];
/// How far over the others the young stand.
const YOUNG_ABOVE: DVec3 = DVec3::new(0.0, 6.0, 0.0);

/// The boat, raft or minecart of a Java type, whose item has its id, or its
/// cushion, which is white until it has a colour.
fn cart(id: &str) -> Option<CartKind> {
    if id == "cushion" {
        return Some(CartKind::Cushion { colour: 0 });
    }
    let boats = (0..=10).flat_map(|wood| [false, true].map(|chest| CartKind::Boat { wood, chest }));
    boats
        .chain([CartKind::Rideable, CartKind::Chest, CartKind::Hopper, CartKind::Tnt])
        .chain([CartKind::Furnace, CartKind::CommandBlock])
        .find(|k| crate::content::advanced_tooltip::java_id(&Stack::new(k.item(), 1)) == id)
}

impl Entities {
    /// Places the whole grid. A new debug world does this once; from then
    /// on they are saved and loaded with their chunks as any others.
    pub fn place_debug_grid(&mut self) {
        for (id, at) in debug_world::entity_grid() {
            self.exhibit(id, at);
        }
    }

    /// `DebugLevelSource.spawnEntity`. Returns whether the game has it.
    fn exhibit(&mut self, id: &str, at: DVec3) -> bool {
        let facing = portal_travel::yaw_of_java(0.0);
        if let Some(kind) = MobKind::from_name(id) {
            self.exhibit_mob(kind, at, false);
            if HAVE_YOUNG.contains(&id) {
                self.exhibit_mob(kind, at + YOUNG_ABOVE, true);
            }
        } else if let Some(kind) = cart(id) {
            let id = self.spawn_cart(kind, at);
            if let Some(cart) = self.cart_mut(id) {
                cart.yaw = facing;
            }
        } else if let Some(kind) = super::display::Kind::from_id(id) {
            let key = self.spawn_display(kind, at);
            let mut data = crate::nbt::Compound::new();
            data.put("CustomName", crate::nbt::Tag::string(self.target_name(key)));
            data.put("Invulnerable", crate::nbt::Tag::bool(true));
            self.displays.last_mut().unwrap().apply(&data, None, true);
        } else {
            match id {
                "armor_stand" => {
                    let mut stand = Decor::dispensed_stand(at.floor().as_ivec3(), 0.0);
                    (stand.pos, stand.previous_pos) = (at, at);
                    self.decor.push(stand);
                }
                "end_crystal" => drop(self.crystals.spawn(at, None, true, true)),
                "tnt" => self.tnt.push(PrimedTnt::new(at, DVec3::ZERO, tnt::FUSE)),
                _ => return false,
            }
        }
        true
    }

    /// `DebugLevelSource.addEntity` for a mob.
    fn exhibit_mob(&mut self, kind: MobKind, at: DVec3, young: bool) {
        self.spawn(kind, at);
        let Some(m) = self.mobs.last_mut() else { return };
        // Rebuild with the exhibit's facing so the head faces straight
        // ahead too (head_yaw is relative to the body).
        m.yaw = portal_travel::yaw_of_java(0.0);
        m.unfinalize();
        m.name = StackName::new(&m.shown_name()).unwrap_or_default();
        m.persistent = true;
        m.exhibit = true;
        if young {
            if kind == MobKind::SulfurCube {
                m.set_sulfur_size(BABY_SIZE);
            }
            (m.baby, m.age, m.age_locked) = (true, -24_000, true);
        }
    }
}

impl Mob {
    /// Takes back what `finalizeSpawn` gives a mob, which one that
    /// `EntityType.create` alone makes never had (the grid's, and one that
    /// `/summon` makes with NBT): youth, arms and armor, a coat other than its
    /// kind's first, a horse's own strength, a cube's size and a patrol's
    /// lead. A custom mob is dressed after this.
    pub(crate) fn unfinalize(&mut self) {
        let villager = self.villager.take();
        let persistent = self.persistent;
        *self = Self::new(self.kind, self.pos, self.yaw);
        (self.villager, self.persistent) = (villager, persistent);
        self.equipment = Default::default();
        super::aquatic::variant::undo_roll(self);
        match self.kind {
            MobKind::ZombifiedPiglin => self.held = Some(Weapon::None),
            // `SulfurCube` alone would be a grown one of a young one's size.
            MobKind::SulfurCube => self.set_sulfur_size(ADULT_SIZE),
            MobKind::Slime | MobKind::MagmaCube => self.set_size(1),
            _ => {}
        }
        if let Some(s) = &mut self.mount {
            (s.variant, s.marking) = (0, 0);
            // What `randomizeAttributes` rolls over: `createAttributes`'s
            // health, speed and jump of the kinds that have it.
            let own = match self.kind {
                MobKind::Horse => Some((53.0, 0.225_f32, 0.7)),
                MobKind::Donkey | MobKind::Mule => Some((53.0, 0.175, 0.5)),
                MobKind::Llama | MobKind::TraderLlama => {
                    s.strength = 1;
                    Some((53.0, 0.175, 0.5))
                }
                MobKind::SkeletonHorse => Some((15.0, 0.2, 0.7)),
                MobKind::ZombieHorse => Some((25.0, 0.225, 0.7)),
                _ => None,
            };
            if let Some((health, speed, jump)) = own {
                (s.max_health, s.speed, s.jump) = (health, f64::from(speed), jump);
                self.health = health;
            }
        }
        if let Some(a) = self.animal.as_mut().filter(|_| self.kind == MobKind::Cat) {
            a.variant = CAT_VARIANTS.iter().position(|&v| v == "black").unwrap_or(0) as u8;
        }
    }

    /// What `LivingEntity.baseTick` still does for a mob of the grid, which
    /// has no AI: a hit's red and its cooldown wear off, and one that was
    /// killed falls over. True once it is to go.
    pub(super) fn tick_exhibit(&mut self, dt: f32) -> bool {
        self.hurt = (self.hurt - dt).max(0.0);
        self.damage_cooldown = self.damage_cooldown.saturating_sub(1);
        let Some(t) = &mut self.dying else { return false };
        let gone = *t >= DEATH_TIME;
        *t += dt;
        gone
    }
}

/// What the records of villagers, traders and golems say of a mob of the grid
/// (`Entities::villagers_to_string`); each key is written only when it
/// holds. They have no age for a trader llama, which would come back grown.
pub(super) fn save(m: &Mob, saved: &mut Value) {
    if m.exhibit {
        saved["exhibit"] = true.into();
    }
    if m.age_locked {
        saved["age_locked"] = true.into();
    }
    if m.kind == MobKind::TraderLlama && m.baby {
        saved["age"] = m.age.into();
    }
}

/// Reads what [`save`] wrote.
pub(super) fn load(m: &mut Mob, saved: &Value) {
    m.exhibit = saved["exhibit"] == true;
    m.age_locked = saved["age_locked"] == true;
    if let Some(age) = saved["age"].as_i64().filter(|&a| m.kind == MobKind::TraderLlama && a < 0) {
        (m.baby, m.age) = (true, age.max(-24_000) as i32);
    }
}

#[cfg(test)]
mod tests;
