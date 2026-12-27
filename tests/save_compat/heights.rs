//! v1.13 Track 2: the three bugs Java 26.4.1 fixed in worlds from older
//! versions, checked on worlds the older games wrote: rain fell in caves
//! (MC-313856), hostile mobs stopped spawning (MC-313913) and maps drew the
//! terrain gray (MC-314020). All three read a column's height, which Java
//! saves with the chunk. VoxelCraft saves none and works it out from the
//! blocks; these tests fail if that stops working for a saved world.

use super::*;
use glam::IVec2;
use voxelcraft::entity::category::MobCategory;
use voxelcraft::entity::{Ctx, PlayerId, Target};
use voxelcraft::simulation::lighting::SpawnLight;
use voxelcraft::world::maps::{MapData, block_color};

/// Every checked-in world, opened by this build with the columns its own
/// release saved loaded, and those columns.
fn old_worlds(what: &str, mut check: impl FnMut(&str, World, &[IVec2])) {
    let tags = LEGACY_RELEASES.into_iter().chain(releases::RELEASES.iter().map(|r| r.tag));
    for tag in tags {
        let dir = copy_world(&checked_in(), tag, what);
        let storage = Storage::new(&dir);
        let level = storage.load_level().unwrap();
        let chunks = saved_chunks(&storage);
        let mut columns: Vec<IVec2> = chunks.keys().map(|c| IVec2::new(c.x, c.z)).collect();
        columns.sort_unstable_by_key(|c| (c.x, c.y));
        columns.dedup();
        assert!(!columns.is_empty(), "{tag}: a world with saved chunks");
        let own = if saved_with_regions(&level) { SavedChunks::default() } else { chunks };
        let (mut world, _) = open_with_regions(&dir, level.seed, &level.props, own, false);
        for &c in &columns {
            world.load_test_column(c, 60);
        }
        check(tag, world, &columns);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

/// The cells of the columns, as (x, z).
fn cells(columns: &[IVec2]) -> impl Iterator<Item = (i32, i32)> + '_ {
    columns.iter().flat_map(|c| (0..32 * 32).map(move |i| (c.x * 32 + i % 32, c.y * 32 + i / 32)))
}

/// The highest block that isn't air, read cell by cell.
fn top_block(world: &World, x: i32, z: i32) -> (i32, Block) {
    (world.min_y()..world.max_y())
        .rev()
        .map(|y| (y, world.get_block(IVec3::new(x, y, z)).unwrap()))
        .find(|(_, b)| *b != Block::AIR)
        .unwrap()
}

#[test]
fn rain_stays_out_of_the_caves_of_old_worlds() {
    old_worlds("rain", |tag, mut world, columns| {
        for (x, z) in cells(columns) {
            assert_eq!(world.world_surface_height(x, z), Some(top_block(&world, x, z).0), "{tag}: {x} {z}");
            // Sky and precipitation use separate maps, both rebuilt from the blocks.
            assert!(world.surface_height(x, z).is_some_and(|h| h >= 60), "{tag}: {x} {z}");
            assert!(world.weather_surface(x, z).is_some_and(|h| h >= 60), "{tag}: {x} {z}");
        }
        // A cave dug under the saved terrain stays dry.
        for &c in columns {
            let cave = IVec3::new(c.x * 32 + 5, 40, c.y * 32 + 5);
            world.set_block(cave, Block::AIR);
            assert!(!world.sky_exposed(cave), "{tag}: rain at {cave}");
            assert!(world.surface_height(cave.x, cave.z).unwrap() >= 60, "{tag}: {cave}");
            assert!(world.weather_surface(cave.x, cave.z).unwrap() >= 60, "{tag}: {cave}");
        }
    });
}

#[test]
fn hostile_mobs_spawn_in_the_saved_chunks_of_old_worlds() {
    old_worlds("spawning", |tag, mut world, columns| {
        // As in a game: spawning needs the light worked out, and a column's
        // skylight is known once the eight around it are loaded too.
        for &c in columns {
            for i in 0..9 {
                let near = c + IVec2::new(i % 3 - 1, i / 3 - 1);
                if !world.column_loaded(near.x * 32, near.y * 32) {
                    world.load_test_column(near, 60);
                }
            }
        }
        world.update_block_light();
        let at = columns[0] * 32 + IVec2::new(-30, 16);
        let ctx = Ctx {
            spawn_light: SpawnLight::NIGHT,
            players: vec![Target::new(PlayerId::HOST, DVec3::new(f64::from(at.x), 61.0, f64::from(at.y)), false)],
            daylight: 0.0,
            spawning: true,
            raining: false,
            dimension: Dimension::Overworld,
        };
        let mut entities = Entities::new(5);
        let spawned = (0..4000).any(|_| {
            entities.update(0.05, &world, &ctx);
            let found = entities.mobs.iter().any(|m| {
                let cell = m.pos.floor().as_ivec3();
                m.kind.category() == MobCategory::Monster && columns.contains(&IVec2::new(cell.x >> 5, cell.z >> 5))
            });
            // Those that came up in the columns around them leave room.
            entities.mobs.clear();
            found
        });
        assert!(spawned, "{tag}: no hostile mob came up in the saved chunks at night");
    });
}

#[test]
fn maps_draw_the_saved_terrain_of_old_worlds_in_its_colors() {
    /// What Java draws for a column it reads as empty: bedrock's gray.
    const GRAY: u8 = 11;
    old_worlds("maps", |tag, mut world, columns| {
        let mut colored = 0;
        for &c in columns {
            let middle = c * 32 + IVec2::splat(16);
            let map = MapData::fresh(middle.x, middle.y, 0, Dimension::Overworld, true, false);
            let corner = map.center - IVec2::splat(64);
            let stack = world.maps.create(map, Item::FILLED_MAP);
            for _ in 0..16 {
                world.tick_map(stack, DVec3::new(f64::from(middle.x), 61.0, f64::from(middle.y)), 1);
            }
            let colors = &world.maps.maps[&stack.map_id.unwrap()].colors;
            for (x, z) in cells(&[c]) {
                let block = top_block(&world, x, z).1;
                // Water is shaded by its depth and takes its own colour;
                // blocks without one show the ground below them.
                if block_color(block) == 0 || block.is_fluid() || block.is_waterlogged() {
                    continue;
                }
                let drawn = colors[((x - corner.x) + (z - corner.y) * 128) as usize] / 4;
                assert_eq!(drawn, block_color(block), "{tag}: {} at {x} {z}", block.name());
                colored += usize::from(drawn != GRAY);
            }
        }
        assert!(colored > 0, "{tag}: nothing but gray on the maps");
    });
}
