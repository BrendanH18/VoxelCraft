//! Small mushrooms: deterministic cave/swamp patches, survival and Java spread.
//!
//! v1.9 Track 6 (Java 26.4 `MushroomBlock`): a mushroom stands on any block
//! whose top face holds its centre (`canSupportCenter`), at any light, and
//! is placed there too; only spreading still needs a dark spot (raw
//! brightness below 13) or a `#overrides_mushroom_light_requirement` block
//! (`canSpreadTo`).
use super::{
    World,
    block::Block,
    chunk::{CHUNK_SIZE_I, ChunkData},
    noise::hash3,
    terrain::{Biome, Dimension, Generator},
};
use glam::IVec3;

pub(super) fn decorate(generator: &Generator, cpos: IVec3, data: &mut ChunkData) {
    if generator.dimension == Dimension::End || data.uniform().is_some() {
        return;
    }
    // Of the biomes of other dimensions, these two list mushrooms at every
    // height (`brown_mushroom_nether`, `red_mushroom_nether`).
    if generator.foreign_biome().is_some_and(|b| !matches!(b, Biome::NetherWastes | Biome::BasaltDeltas)) {
        return;
    }
    // A cactus counted as a whole block here before it had Java's shape
    // (v1.14), and worlds made then must stay as they are.
    let full = |b: Block| b.is_opaque() || b == Block::CACTUS;
    let origin = cpos * CHUNK_SIZE_I;
    for attempt in 0..12 {
        let r = hash3(cpos.x, cpos.y, cpos.z, generator.seed ^ 0x4D55_5348 ^ attempt);
        let x = (r & 31) as usize;
        let z = ((r >> 5) & 31) as usize;
        let column = generator.column(origin.x + x as i32, origin.z + z as i32);
        for y in (1..31).rev() {
            if data.get(x, y, z) != Block::AIR || !full(data.get(x, y - 1, z)) {
                continue;
            }
            let covered = (y + 1..32).any(|h| full(data.get(x, h, z)));
            let underground = origin.y + y as i32 <= column.height - 4;
            if covered || underground || column.biome == Biome::Swamp {
                data.set(x, y, z, if r & 64 == 0 { Block::BROWN_MUSHROOM } else { Block::RED_MUSHROOM });
                break;
            }
        }
    }
}

impl World {
    /// Java 26.4 `MushroomBlock.canSurvive`: `canSupportCenter(below, UP)`,
    /// whatever the light.
    pub fn mushroom_survives(&mut self, p: IVec3) -> bool {
        self.get_block(p - IVec3::Y).is_some_and(|below| super::mount_states::supports_center(below, IVec3::Y))
    }

    /// Java 26.4 `MushroomBlock.canSpreadTo`: an empty cell over an override
    /// substrate, or one with raw brightness (zero sky darkening, so
    /// independently of the clock and weather) below 13 whose floor holds
    /// a mushroom.
    pub fn mushroom_can_spread_to(&mut self, p: IVec3) -> bool {
        if self.get_block(p) != Some(Block::AIR) {
            return false;
        }
        let Some(below) = self.get_block(p - IVec3::Y) else { return false };
        if matches!(
            below,
            super::overworld_blocks::MYCELIUM
                | super::overworld_blocks::PODZOL
                | super::nether_biome_blocks::CRIMSON_NYLIUM
                | super::nether_biome_blocks::WARPED_NYLIUM
        ) {
            return true;
        }
        self.settle_light_at(p);
        self.raw_brightness(p, 0).is_some_and(|light| light < 13) && self.mushroom_survives(p)
    }

    pub(super) fn tick_mushroom(&mut self, p: IVec3, mushroom: Block) {
        // `VegetationBlock.updateShape`, approximated on the random tick: a
        // mushroom whose floor stopped holding it breaks.
        if !self.mushroom_survives(p) {
            self.edit(p, Block::AIR, false);
            self.spill_block(p, mushroom);
            return;
        }
        if !self.one_in(25) {
            return;
        }
        let mut count = 0;
        for x in -4..=4 {
            for y in -1..=1 {
                for z in -4..=4 {
                    if self.get_block(p + IVec3::new(x, y, z)) == Some(mushroom) {
                        count += 1;
                        if count >= 5 {
                            return;
                        }
                    }
                }
            }
        }
        let mut origin = p;
        let mut candidate = self.mushroom_offset(origin);
        for _ in 0..4 {
            if self.mushroom_can_spread_to(candidate) {
                origin = candidate;
            }
            candidate = self.mushroom_offset(origin);
        }
        if self.mushroom_can_spread_to(candidate) {
            self.edit(candidate, mushroom, false);
        }
    }
    fn mushroom_offset(&mut self, p: IVec3) -> IVec3 {
        // Java: nextInt(3) - 1 on x/z, and nextInt(2) - nextInt(2) on y.
        let x = (self.roll() % 3) as i32 - 1;
        let y = (self.roll() % 2) as i32 - (self.roll() % 2) as i32;
        let z = (self.roll() % 3) as i32 - 1;
        p + IVec3::new(x, y, z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;
    use crate::world::terrain::Generator;

    /// Fully loaded flat columns, so skylight is known around the origin.
    fn flat() -> World {
        let columns = (-1..=1).flat_map(|z| (-1..=1).map(move |x| glam::IVec2::new(x, z)));
        crate::world::lighting::flat_test_world(columns, 63)
    }

    /// v1.9 Track 6 (Java 26.4): daylight no longer breaks a mushroom, nor
    /// stops one being placed; losing its floor does.
    #[test]
    fn mushrooms_survive_daylight_and_a_crowd_of_five_does_not_spread() {
        let mut world = flat();
        let open = IVec3::new(4, 80, 4);
        world.set_block(open - IVec3::Y, Block::STONE);
        world.set_block(open, Block::BROWN_MUSHROOM);
        assert!(world.sky_exposed(open));
        assert!(world.mushroom_survives(open));
        world.tick_mushroom(open, Block::BROWN_MUSHROOM);
        assert_eq!(world.get_block(open), Some(Block::BROWN_MUSHROOM));
        // Not into the sunlight, though.
        assert!(!world.mushroom_can_spread_to(open + IVec3::X));
        // Glass's top holds a mushroom's centre (26.3 wanted `isSolidRender`).
        world.set_block(open - IVec3::Y, Block::GLASS);
        assert!(world.mushroom_survives(open) && Block::BROWN_MUSHROOM.can_stay_on(Block::GLASS));
        world.set_block(open - IVec3::Y, Block::AIR);
        world.tick_mushroom(open, Block::BROWN_MUSHROOM);
        assert_eq!(world.get_block(open), Some(Block::AIR));
        assert_eq!(world.drops.last().map(|(_, stack)| stack.item), Some(Item::from_block(Block::BROWN_MUSHROOM)));

        let roof = IVec3::new(8, 80, 8);
        for x in -7..=7 {
            for z in -7..=7 {
                world.set_block(roof + IVec3::new(x, 2, z), Block::STONE);
            }
        }
        for (dx, dz) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
            let p = roof + IVec3::new(dx, 0, dz);
            world.set_block(p - IVec3::Y, Block::STONE);
            world.set_block(p, Block::RED_MUSHROOM);
        }
        assert!(world.mushroom_survives(roof));
        let before = world.drops.len();
        for _ in 0..40 {
            world.tick_mushroom(roof, Block::RED_MUSHROOM);
        }
        assert_eq!(world.drops.len(), before, "five mushrooms in range refuse to spread");
        assert_eq!(world.get_block(roof), Some(Block::RED_MUSHROOM));
    }

    #[test]
    fn mushroom_light_uses_propagated_sky_and_reference_override_substrates() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/building.json")).unwrap();
        let mut world = flat();
        let p = IVec3::new(16, 80, 16);
        world.set_block(p - IVec3::Y, Block::STONE);
        world.set_block(p + IVec3::Y * 2, Block::STONE);
        assert!(!world.sky_exposed(p));
        assert!(world.raw_brightness(p, 0).unwrap() >= fixture["mushroom_brightness_limit"].as_u64().unwrap() as u8);
        assert!(!world.mushroom_can_spread_to(p), "a narrow overhang still receives lateral skylight");
        assert!(world.mushroom_survives(p));
        world.set_block(p + IVec3::Y * 2, Block::AIR);
        for name in fixture["mushroom_light_overrides"].as_array().unwrap() {
            world.set_block(p - IVec3::Y, Block::from_name(name.as_str().unwrap()).unwrap());
            assert_eq!(world.raw_brightness(p, 0), Some(15));
            assert!(world.mushroom_can_spread_to(p), "{name}");
        }
    }

    #[test]
    fn swamps_and_caves_are_decorated_with_both_mushrooms() {
        let generator = Generator::new(11);
        let mut data = ChunkData::Uniform(Block::STONE);
        for x in 0..32 {
            for z in 0..32 {
                data.set(x, 20, z, Block::AIR);
            }
        }
        decorate(&generator, IVec3::new(3, 2, 5), &mut data);
        let mut brown = 0;
        let mut red = 0;
        data.for_each_block(|block| match block {
            Block::BROWN_MUSHROOM => brown += 1,
            Block::RED_MUSHROOM => red += 1,
            _ => {}
        });
        assert!(brown + red > 0, "covered stone grows a patch");
    }
}
