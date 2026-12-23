//! v0.18 Track 4: what a spawn egg does (Java 26.3 `SpawnEggItem`,
//! `EntityType.spawn` and `SpawnEggItemBehavior`). The items themselves are
//! in `content::spawn_egg`; the player's use chain (`session::interact`)
//! and the dispenser (`world::dispensing`) call in here.
//!
//! - `EntityType.spawn(level, stack, user, pos, reason, tryMoveDown,
//!   movedUp)`: the mob stands at the centre of `pos`; with `tryMoveDown`
//!   it is first put a block higher and dropped onto whatever collision
//!   shapes are in that cell (and the cell below when `movedUp`), at most
//!   one block (two when `movedUp`): `getYOffset`.
//! - `EntityType.canSpawn`: types not allowed in Peaceful fail there.
//! - `SpawnEggItem.spawnOffspringFromSpawnEgg`: an egg used on a mob of its
//!   own type makes a baby at that mob's feet, facing south, when the type
//!   can be one.

use glam::{DVec3, IVec3};

use super::{Entities, Mob, MobKind};
use crate::content::spawn_egg::{self, Baby, Spawns};
use crate::physics::BlockSource;
use crate::simulation::difficulty::Difficulty;

/// `AgeableMob.BABY_START_AGE`, which `setBaby(true)` gives.
pub const BABY_START_AGE: i32 = -24000;

/// `EntityType.getYOffset`: how far above `cell`'s floor a mob of `kind`
/// lands when `EntityType.create` is told to try moving it down.
pub fn y_offset<W: BlockSource + ?Sized>(world: &W, kind: MobKind, cell: IVec3, moved_up: bool) -> f64 {
    y_offset_for(world, kind.shape(), cell, moved_up)
}

/// [`y_offset`] for an entity of `shape`.
pub fn y_offset_for<W: BlockSource + ?Sized>(
    world: &W,
    shape: crate::physics::Shape,
    cell: IVec3,
    moved_up: bool,
) -> f64 {
    let base = cell.as_dvec3();
    // The cell, stretched one block down when the egg went on a top face.
    let (lo, hi) = (base - DVec3::Y * if moved_up { 1.0 } else { 0.0 }, base + DVec3::ONE);
    let mut colliders = Vec::new();
    crate::physics::colliders(world, lo, hi, &mut colliders);
    // The mob's box, set a block higher (`setPos(x + 0.5, y + 1, z + 0.5)`).
    let (min, max) = shape.aabb(base + DVec3::new(0.5, 1.0, 0.5));
    1.0 + crate::physics::collide_axis(&colliders, min, max, 1, if moved_up { -2.0 } else { -1.0 })
}

impl Entities {
    /// `EntityType.canSpawn` for a spawn egg's mob.
    pub fn egg_can_spawn(&self, kind: MobKind) -> bool {
        self.difficulty != Difficulty::Peaceful
            || spawn_egg::egg(kind).and_then(spawn_egg::egg_of).is_none_or(|e| e.peaceful)
    }

    /// Whether a spawn egg of `spawns` can spawn (`EntityType.canSpawn`).
    pub fn egg_spawns_allowed(&self, spawns: Spawns) -> bool {
        match spawns {
            Spawns::Mob(kind) => self.egg_can_spawn(kind),
            Spawns::Custom(mob) => self.egg_can_spawn(mob.base),
            Spawns::EnderDragon => self.difficulty != Difficulty::Peaceful || spawn_egg::ENDER_DRAGON_PEACEFUL,
        }
    }

    /// Spawns the mob or dragon of any egg, applying any implicit item
    /// components from `stack` (`EntityType.spawn` -> `applyComponentsFromItemStack`,
    /// e.g. `rabbit/variant`).
    pub fn spawn_egg_spawns_stack<W: BlockSource + ?Sized>(
        &mut self,
        world: &W,
        spawns: Spawns,
        stack: Option<&crate::inventory::Stack>,
        cell: IVec3,
        try_move_down: bool,
        moved_up: bool,
    ) -> Option<DVec3> {
        match spawns {
            Spawns::Mob(kind) => {
                self.spawn_from_egg_stack(world, kind, stack, cell, try_move_down, moved_up).map(|i| self.mobs[i].pos)
            }
            // v1.13 Track 3: a custom mob, as its base's egg makes the base.
            Spawns::Custom(mob) => {
                let i = self.spawn_from_egg_stack(world, mob.base, stack, cell, try_move_down, moved_up)?;
                self.dress(i, mob);
                Some(self.mobs[i].pos)
            }
            Spawns::EnderDragon => self.spawn_dragon_from_egg(world, cell, try_move_down, moved_up),
        }
    }

    /// v1.0 Track 7: `EntityType.spawn` for the Ender Dragon's egg: a
    /// dragon no fight owns, hovering at the centre of `cell` (dropped as
    /// [`y_offset_for`] says), facing a random way (`EntityType.create`
    /// snaps it to `wrapDegrees(random * 360)`), then its ambient growl.
    pub fn spawn_dragon_from_egg<W: BlockSource + ?Sized>(
        &mut self,
        world: &W,
        cell: IVec3,
        try_move_down: bool,
        moved_up: bool,
    ) -> Option<DVec3> {
        if !self.egg_spawns_allowed(Spawns::EnderDragon) {
            return None;
        }
        let y = if try_move_down { y_offset_for(world, super::dragon::WILD_SHAPE, cell, moved_up) } else { 0.0 };
        let at = DVec3::new(cell.x as f64 + 0.5, cell.y as f64 + y, cell.z as f64 + 0.5);
        let yaw = self.rng.next_f32() * 360.0;
        self.wild_dragons.spawn(at, yaw);
        self.pending_sounds.push(super::EntityEvent::Sound { sound: super::MobSound::DragonGrowl, pos: at });
        Some(at)
    }

    /// `EntityType.spawn` with a spawn egg's reasons (`SPAWN_ITEM_USE` or
    /// `DISPENSER`): the mob of `kind` at the centre of `cell`, dropped as
    /// [`y_offset`] says when `try_move_down`. Returns its index, or `None`
    /// when the type can't spawn here (Peaceful).
    pub fn spawn_from_egg<W: BlockSource + ?Sized>(
        &mut self,
        world: &W,
        kind: MobKind,
        cell: IVec3,
        try_move_down: bool,
        moved_up: bool,
    ) -> Option<usize> {
        self.spawn_from_egg_stack(world, kind, None, cell, try_move_down, moved_up)
    }

    /// The rolls of `finalizeSpawn` for mob `idx` at `cell` that need the
    /// world: the riders and mounts of `entity::jockeys` and, when `world`
    /// carries a biome, `Rabbit.getRandomRabbitVariant`, `Wolf`'s and the
    /// farm animals' `selectVariantToSpawn` and the sheep's wool. Spawn
    /// eggs, `/summon` without NBT (`SummonCommand.createEntity`) and a
    /// village's mobs (`StructurePlaceSettings.setFinalizeEntities`) all
    /// run it.
    pub fn finalize_biome_variant<W: BlockSource + ?Sized>(&mut self, world: &W, idx: usize, cell: IVec3) {
        let biome = world.block_biome(cell);
        if let Some(biome) = biome {
            self.roll_biome_variant(idx, biome);
        }
        // v1.14 Track 5: jockeys, wherever the mob stands.
        self.finalize_company(biome, idx);
    }

    fn roll_biome_variant(&mut self, idx: usize, biome: crate::world::terrain::Biome) {
        match self.mobs[idx].kind {
            MobKind::Rabbit => {
                let v = super::animals::rabbit_variant_for(biome, self.rng.next_int(100));
                self.mobs[idx].set_rabbit_variant(v);
            }
            MobKind::Wolf => self.mobs[idx].set_wolf_variant(crate::content::wolf_variant::for_biome(biome.name())),
            // v1.14 Track 5: `Sheep.finalizeSpawn`.
            MobKind::Sheep => {
                let climate = crate::content::farm_variant::for_biome(biome.name());
                self.mobs[idx].wool_color = self.mobs[idx].wool_color.in_climate(climate);
            }
            // And `Pig`, `Cow` and `Chicken.finalizeSpawn`.
            MobKind::Pig | MobKind::Cow | MobKind::Chicken => {
                self.mobs[idx].set_farm_variant(crate::content::farm_variant::for_biome(biome.name()));
            }
            _ => {}
        }
    }

    /// [`Entities::spawn_from_egg`] with the egg `stack` for implicit
    /// components (`rabbit/variant`), and `Rabbit.finalizeSpawn`'s biome
    /// variant roll when `world` carries a biome.
    pub fn spawn_from_egg_stack<W: BlockSource + ?Sized>(
        &mut self,
        world: &W,
        kind: MobKind,
        stack: Option<&crate::inventory::Stack>,
        cell: IVec3,
        try_move_down: bool,
        moved_up: bool,
    ) -> Option<usize> {
        if !self.egg_can_spawn(kind) {
            return None;
        }
        let y = if try_move_down { y_offset(world, kind, cell, moved_up) } else { 0.0 };
        let at = DVec3::new(cell.x as f64 + 0.5, cell.y as f64 + y, cell.z as f64 + 0.5);
        self.spawn(kind, at);
        let idx = self.mobs.len() - 1;
        // v1.3 Track 1 (MOB-03a): `Rabbit.finalizeSpawn` picks its variant by
        // biome (`getRandomRabbitVariant`), then `applyComponentsFromItemStack`
        // overrides it if the egg carries `rabbit/variant`.
        // v1.5 Track 1: `Wolf.finalizeSpawn` picks the coat by biome
        // (`selectVariantToSpawn`), then `applyComponentsFromItemStack`
        // sets the egg's `wolf/variant`.
        self.finalize_biome_variant(world, idx, cell);
        if kind == MobKind::Rabbit
            && let Some(v) = stack.and_then(crate::inventory::components::rabbit_variant)
        {
            self.mobs[idx].set_rabbit_variant(v);
        }
        if kind == MobKind::Wolf
            && let Some(v) = stack.and_then(crate::inventory::components::wolf_variant)
        {
            self.mobs[idx].set_wolf_variant(v);
        }
        // v1.10 Track 6: `Villager.applyImplicitComponent` sets the egg's
        // `villager/variant`.
        if let Some(t) = stack.and_then(crate::inventory::components::villager_variant)
            && let Some(v) = self.mobs[idx].villager.as_mut()
        {
            v.map_variant = Some(t.to_owned());
        }
        // `EntityType.spawn` then `Mob.playAmbientSound`.
        let ambient = self.mobs[idx].voiced(super::MobSound::Ambient(kind));
        self.pending_sounds.push(super::EntityEvent::Sound { sound: ambient, pos: at });
        Some(idx)
    }

    /// `SpawnEggItem.spawnOffspringFromSpawnEgg`: `egg` used on mob `index`.
    /// A mob of the egg's own type that can be a baby gets one at its feet;
    /// returns the baby's index, or `None` (the use passes on).
    pub fn spawn_baby_from_egg(&mut self, index: usize, egg: crate::item::Item) -> Option<usize> {
        self.spawn_baby_from_egg_in(index, &crate::inventory::Stack::new(egg, 1), None)
    }

    /// [`Entities::spawn_baby_from_egg`] with the full egg `stack` (for
    /// `applyComponentsFromItemStack`, e.g. `rabbit/variant`) and the cell's
    /// `biome` (for `Rabbit.getBreedOffspring`'s 1-in-20 biome roll).
    pub fn spawn_baby_from_egg_in(
        &mut self,
        index: usize,
        stack: &crate::inventory::Stack,
        biome: Option<crate::world::terrain::Biome>,
    ) -> Option<usize> {
        let e = spawn_egg::egg_of(stack.item)?;
        let parent = self.mobs.get(index).filter(|m| m.alive() && m.kind == e.kind)?;
        // v1.13 Track 3: a custom mob is a type of its own, so its egg makes
        // babies on it alone, and its base's egg passes on.
        let custom = crate::mods::mobs::eggs::of(stack.item);
        if parent.custom_def().map(|d| &d.id) != custom.map(|d| &d.id) {
            return None;
        }
        let (kind, pos) = (parent.kind, parent.pos);
        let mut baby = match e.baby {
            Baby::None => return None,
            // `getBreedOffspring(level, parent)`: the parent stands in for
            // both mates, so its variant, owner and colours carry over.
            Baby::Breed if kind.is_breedable() => self.animal_child_in_biome(index, index, biome),
            // Other ageable mobs and the `setBaby` mobs: a fresh entity
            // (`EntityType.create`, without `finalizeSpawn`'s gear rolls).
            Baby::Breed | Baby::SetBaby => {
                self.spawn(kind, pos);
                let mut m: Mob = self.mobs.pop().expect("spawn pushes the mob");
                m.equipment = Default::default();
                m
            }
        };
        // `snapTo(pos, 0, 0)` and `setBaby(true)`.
        baby.pos = pos;
        baby.yaw = 0.0;
        baby.baby = true;
        if e.baby == Baby::Breed || kind == MobKind::ZombieVillager {
            baby.age = BABY_START_AGE;
        }
        // `offspring.applyComponentsFromItemStack(spawnEggStack)`.
        if kind == MobKind::Rabbit
            && let Some(v) = crate::inventory::components::rabbit_variant(stack)
        {
            baby.set_rabbit_variant(v);
        }
        if let Some(v) = crate::inventory::components::wolf_variant(stack) {
            baby.set_wolf_variant(v);
        }
        self.mobs.push(baby);
        if let Some(mob) = custom {
            self.dress_last(mob);
        }
        Some(self.mobs.len() - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::test_util::Grid;

    #[test]
    fn eggs_drop_mobs_onto_the_floor_below() {
        // Stone below y = 64.
        let mut w = Grid::flat(64);
        // A top face: the cell above the floor, stretched down a block.
        assert_eq!(y_offset(&w, MobKind::Pig, IVec3::new(0, 64, 0), true), 0.0);
        // A side face against a wall, one block above the floor: no
        // further than a block down, so it lands on the floor.
        assert_eq!(y_offset(&w, MobKind::Pig, IVec3::new(0, 65, 0), false), 0.0);
        // A bottom slab in the cell: the mob stands on it.
        w.set(IVec3::new(0, 64, 0), crate::world::block::Block::STONE_SLAB);
        assert_eq!(y_offset(&w, MobKind::Pig, IVec3::new(0, 64, 0), false), 0.5);
    }
}
