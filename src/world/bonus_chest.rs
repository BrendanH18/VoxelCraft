//! v1.14 Track 16: the Bonus Chest (`BonusChestFeature`), which
//! `MinecraftServer.setInitialSpawn` places in the world spawn's chunk of a
//! new world that asks for one: one chest with the loot of
//! `chests/spawn_bonus_chest`, and a torch on each side of it that can stand.

use glam::IVec3;

use super::World;
use super::block::{Block, Facing};
use super::chunk::chunk_of;
use super::java_feature::Level;
use super::java_growth::Growing;
use crate::enchant::JavaRandom;
use crate::inventory::extra::ContainerLoot;

/// `BuiltInLootTables.SPAWN_BONUS_CHEST`.
pub const LOOT_TABLE: &str = "minecraft:chests/spawn_bonus_chest";

/// `Util.toShuffledList` of a chunk's sixteen blocks from `from`.
fn shuffled(from: i32, random: &mut JavaRandom) -> [i32; 16] {
    let mut list: [i32; 16] = std::array::from_fn(|i| from + i as i32);
    for i in (2..=list.len()).rev() {
        list.swap(i - 1, random.next_bounded(i as i32) as usize);
    }
    list
}

impl World {
    /// `BonusChestFeature.place` at the world spawn: the columns of its
    /// chunk in a random order, and in the first whose lowest free cell over
    /// the ground nothing would collide with, the chest. Returns where it
    /// stands, or `None` if no column would take it. The chunk and those a
    /// torch may reach into are loaded here if they aren't, as
    /// `setInitialSpawn` works on loaded chunks.
    ///
    /// Java draws from the level's own random, which no seed decides. Here
    /// the world's seed does, so a world whose chest reached the disk just
    /// before a crash, while its level file still waits for one, finds that
    /// chest again and gets no second.
    pub fn place_bonus_chest(&mut self, spawn: IVec3) -> Option<IVec3> {
        let corner = spawn.div_euclid(IVec3::splat(16)) * 16;
        self.load_column_now(corner);
        if let Some(standing) = self.standing_bonus_chest(corner) {
            return Some(standing);
        }
        let mut random = JavaRandom::new(self.generator.seed as i64);
        let (xs, zs) = (shuffled(corner.x, &mut random), shuffled(corner.z, &mut random));
        let at = xs.into_iter().flat_map(|x| zs.map(|z| (x, z))).find_map(|(x, z)| {
            let at = IVec3::new(x, Growing { world: self }.ground_top(x, z), z);
            let mut empty = true;
            crate::physics::block_collision_boxes(self.get_block(at)?, |_, _| empty = false);
            empty.then_some(at)
        })?;
        let mut level = Growing { world: self };
        level.set(at, Block::CHEST.with_facing(Facing::North));
        let loot = ContainerLoot { loot_table: LOOT_TABLE.into(), seed: random.next_long() };
        self.set_container_loot(at, Some(loot));
        for side in [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X] {
            self.load_column_now(at + side);
            let mut level = Growing { world: self };
            // `TorchBlock.canSurvive`, whatever is in the cell.
            if Block::TORCH.can_stay_on(level.get(at + side - IVec3::Y)) {
                level.set(at + side, Block::TORCH);
            }
        }
        Some(at)
    }

    pub(crate) fn load_column_now(&mut self, p: IVec3) {
        for y in self.generator.dimension.chunk_rows() {
            self.load_chunk_now(chunk_of(p).with_y(y));
        }
    }

    /// A bonus chest nobody has opened in the 16-block chunk at `corner`.
    fn standing_bonus_chest(&self, corner: IVec3) -> Option<IVec3> {
        let here = |p: IVec3| p.div_euclid(IVec3::splat(16)).with_y(0) * 16 == corner.with_y(0);
        self.container_loots().find(|(p, loot)| here(*p) && loot.loot_table == LOOT_TABLE).map(|(p, _)| p)
    }
}

#[cfg(test)]
mod tests;
