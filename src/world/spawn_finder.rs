//! Java 26.3 `PlayerSpawnFinder`: where a player without a bed or spawn point
//! appears. Candidate columns inside the respawn radius are visited in a
//! shuffled order (a random start, then a fixed coprime stride), and the first
//! dry column with a solid top face and room for the player wins; otherwise
//! the suggested position is moved up out of blocks and down to the ground.
//! Each column is loaded as the search comes to it, as Java's ticket
//! (`SPAWN_SEARCH`) loads it while `ServerPlayer.adjustSpawnLocation` blocks
//! the server, so nobody appears inside a tree or a house that wasn't loaded.

use glam::{DVec3, IVec2, IVec3};

use crate::physics::{self, BlockSource};
use crate::world::World;
use crate::world::block::RenderKind;

/// Java's `ABSOLUTE_MAX_ATTEMPTS`.
const MAX_ATTEMPTS: i64 = 1024;

/// Whether the player's box fits at the bottom centre of `cell` without
/// touching a block or a liquid (`noCollisionNoLiquid`).
fn fits<W: BlockSource + ?Sized>(world: &W, cell: IVec3) -> bool {
    let at = DVec3::new(cell.x as f64 + 0.5, cell.y as f64, cell.z as f64 + 0.5);
    !physics::overlaps_solid(world, at, crate::player::SHAPE)
        && !physics::touches_block(world, at, crate::player::SHAPE, |b| b.is_fluid() || b.is_waterlogged())
}

fn bottom_centre(cell: IVec3) -> DVec3 {
    DVec3::new(cell.x as f64 + 0.5, cell.y as f64, cell.z as f64 + 0.5)
}

/// `getLevelRespawnPos`: the cell above the topmost full-faced block of the
/// column, unless water covers it. `top` is the column's highest block.
pub(crate) fn column_spawn<W: BlockSource + ?Sized>(world: &W, x: i32, z: i32, top: i32, min_y: i32) -> Option<IVec3> {
    let mut y = top + 1;
    while y >= min_y {
        let block = world.block(IVec3::new(x, y, z))?;
        if block.is_fluid() || block.is_waterlogged() {
            return None;
        }
        if block.is_solid() && block.kind() != RenderKind::Shaped && block.height() >= 1.0 {
            return Some(IVec3::new(x, y + 1, z));
        }
        y -= 1;
    }
    None
}

/// `fixupSpawnHeight`: up out of any block, then down to the ground.
fn fixup_spawn_height<W: BlockSource + ?Sized>(world: &W, suggestion: IVec3, min_y: i32, max_y: i32) -> DVec3 {
    // A command can name y up to 19,999,999. Above the build limit the
    // whole column is air, so start the downward search at its top.
    let mut cell = suggestion.with_y(suggestion.y.min(max_y));
    while !fits(world, cell) && cell.y < max_y {
        cell.y += 1;
    }
    cell.y -= 1;
    while fits(world, cell) && cell.y > min_y {
        cell.y -= 1;
    }
    cell.y += 1;
    bottom_centre(cell)
}

/// Finds the spawn for `suggestion` (the world spawn) with the `spawnRadius`
/// game rule, starting the shuffled walk at `offset` (any value: Java draws
/// it randomly each time; [`middle`] starts in the suggested column).
/// `column` loads a column if it isn't yet and gives its highest block, if it
/// has one; `min_y..max_y` bound the world. Adventure-default worlds skip the
/// search.
pub fn find_spawn<W: BlockSource + ?Sized>(
    world: &mut W,
    suggestion: IVec3,
    radius: i32,
    offset: u32,
    adventure: bool,
    mut column: impl FnMut(&mut W, i32, i32) -> Option<i32>,
    (min_y, max_y): (i32, i32),
) -> DVec3 {
    if !adventure {
        let radius = i64::from(radius.max(0));
        let width = radius * 2 + 1;
        let count = MAX_ATTEMPTS.min(width * width);
        let coprime = if count <= 16 { count - 1 } else { 17 };
        let start = i64::from(offset) % count;
        for i in 0..count {
            let index = (start + coprime * i) % count;
            let x = suggestion.x + (index % width) as i32 - radius as i32;
            let z = suggestion.z + (index / width) as i32 - radius as i32;
            if let Some(cell) = column(world, x, z).and_then(|top| column_spawn(world, x, z, top, min_y))
                && fits(world, cell)
            {
                return bottom_centre(cell);
            }
        }
    }
    column(world, suggestion.x, suggestion.z);
    // Cells that can't be loaded count as solid: the way up would end at the
    // build height.
    if world.block(suggestion).is_none() {
        return bottom_centre(suggestion);
    }
    fixup_spawn_height(world, suggestion, min_y, max_y)
}

/// The offset whose walk starts in the suggested column, while the square of
/// `radius` has no more than Java's 1024 columns.
fn middle(radius: i32) -> u32 {
    let width = i64::from(radius.max(0)) * 2 + 1;
    (width * width / 2).try_into().unwrap_or(0)
}

/// The columns `MinecraftServer.setInitialSpawn` asks for a world spawn: those
/// of `first`, a chunk of 16 by 16 blocks, and of the chunks in a spiral round
/// it, eleven across.
pub(super) fn initial_columns(first: IVec2) -> impl Iterator<Item = (i32, i32)> {
    let (mut at, mut step) = (IVec2::ZERO, IVec2::NEG_Y);
    let spiral = (0..11 * 11).map(move |_| {
        let here = at;
        if at.x == at.y || at.x < 0 && at.x == -at.y || at.x > 0 && at.x == 1 - at.y {
            step = IVec2::new(-step.y, step.x);
        }
        at += step;
        first + here
    });
    spiral.flat_map(|chunk| (0..256).map(move |i| (chunk.x * 16 + i / 16, chunk.y * 16 + i % 16)))
}

impl World {
    /// `MinecraftServer.setInitialSpawn`: the spawn of a new world, where the
    /// generator chose `place` by the bare land. It is on top of what stands
    /// in that column, or in the first one round it that has a full block to
    /// stand on and no liquid over it; those columns load here. In a world
    /// that is all sea nothing is looked for and `place` stays.
    pub fn initial_spawn(&mut self, place: IVec3) -> IVec3 {
        let g = &self.generator;
        // Those two were searched as Java does when they were chosen.
        if g.is_flat() || g.is_debug() || g.column(place.x, place.z).height < g.sea_surface() {
            return place;
        }
        let chunk = IVec2::new(place.x, place.z).div_euclid(IVec2::splat(16));
        let min_y = self.min_y();
        std::iter::once((place.x, place.z))
            .chain(initial_columns(chunk))
            .find_map(|(x, z)| {
                self.load_column_now(IVec3::new(x, 0, z));
                let top = self.weather_surface(x, z)?;
                column_spawn(self, x, z, top, min_y)
            })
            .unwrap_or(place)
    }

    /// Where `PlayerSpawnFinder.findSpawn` stands a player in this level: a
    /// free place near the world spawn `suggestion` within `respawn_radius`
    /// `radius` and the world border, whose columns load here as they are
    /// needed. `offset` is Java's random start; without one the walk starts
    /// in the spawn's own column. `adventure`: the world's default game mode
    /// is, and its players start at the spawn itself.
    pub fn find_player_spawn(&mut self, suggestion: IVec3, radius: i32, offset: Option<u32>, adventure: bool) -> DVec3 {
        let to_border = self.border.distance(f64::from(suggestion.x), f64::from(suggestion.z)).floor() as i32;
        let radius = if to_border <= 1 { 1 } else { radius.max(0).min(to_border) };
        let bounds = (self.min_y(), self.max_y());
        let column = |world: &mut World, x, z| {
            world.load_column_now(IVec3::new(x, 0, z));
            world.weather_surface(x, z)
        };
        find_spawn(self, suggestion, radius, offset.unwrap_or(middle(radius)), adventure, column, bounds)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::test_util::Grid;
    use crate::world::block::Block;

    fn top_of(grid: &mut Grid, x: i32, z: i32) -> Option<i32> {
        (-40..40).rev().find(|&y| grid.block(IVec3::new(x, y, z)).is_some_and(|b| b != Block::AIR))
    }

    #[test]
    fn a_spawn_that_cannot_load_is_taken_as_it_is_not_at_build_height() {
        struct Unloaded;
        impl BlockSource for Unloaded {
            fn block(&self, _: IVec3) -> Option<Block> {
                None
            }
        }
        let at = find_spawn(&mut Unloaded, IVec3::new(8, 70, -3), 10, 5, false, |_, _, _| None, (-64, 320));
        assert_eq!(at, DVec3::new(8.5, 70.0, -2.5));
    }

    /// `PlayerSpawnFinder.scheduleCandidate` loads each column it comes to.
    #[test]
    fn columns_load_as_the_search_comes_to_them() {
        let world = |spawn_protects: Option<(IVec3, IVec3)>| {
            let generator = std::sync::Arc::new(crate::world::terrain::Generator::new(7919));
            let mut world = World::new_headless(generator, Default::default(), 2);
            if let Some((lo, hi)) = spawn_protects {
                world.border.set_center(f64::from(lo.x), f64::from(lo.z));
                world.border.set_size(f64::from(hi.x - lo.x));
            }
            world
        };
        let spawn = world(None).generator.find_spawn();
        for offset in [None, Some(0), Some(440), Some(u32::MAX)] {
            let mut w = world(None);
            assert_eq!(w.get_block(spawn), None);
            let at = w.find_player_spawn(spawn, 10, offset, false);
            assert!(w.column_loaded(at.x.floor() as i32, at.z.floor() as i32), "{at}");
            assert!(fits(&w, at.floor().as_ivec3()) && !fits(&w, at.floor().as_ivec3() - IVec3::Y), "{at}");
            assert!((at - bottom_centre(spawn)).with_y(0.0).abs().max_element() <= 10.0, "{at} near {spawn}");
        }
        // The border holds the square together, and never to less than 1.
        for size in [2, 12] {
            let border = (spawn, spawn + IVec3::X * size);
            for offset in 0..9 {
                let at = world(Some(border)).find_player_spawn(spawn, 100, Some(offset * 7), false);
                let reach = f64::from((size / 2).max(1));
                assert!((at - bottom_centre(spawn)).with_y(0.0).abs().max_element() <= reach, "{at}, {size}");
            }
        }
    }

    #[test]
    fn radius_zero_spawns_in_the_suggested_column() {
        let mut grid = Grid::flat(10);
        let at = find_spawn(&mut grid, IVec3::new(5, 10, 7), 0, 3, false, top_of, (-40, 40));
        assert_eq!(at, DVec3::new(5.5, 10.0, 7.5));
    }

    #[test]
    fn the_walk_visits_each_candidate_once_and_stays_in_the_radius() {
        let mut grid = Grid::flat(10);
        let mut seen = std::collections::HashSet::new();
        for offset in 0..60 {
            let at = find_spawn(&mut grid, IVec3::ZERO, 3, offset, false, top_of, (-40, 40));
            assert!(at.x.abs() <= 3.5 && at.z.abs() <= 3.5 && at.y == 10.0, "{at}");
            seen.insert((at.x as i32, at.z as i32));
        }
        assert!(seen.len() > 20, "random starts spread over the 7x7 square: {}", seen.len());
        // 49 candidates and a stride of 17: the first candidate is the offset itself.
        let first = find_spawn(&mut grid, IVec3::ZERO, 3, 24, false, top_of, (-40, 40));
        assert_eq!((first.x, first.z), (0.5, 0.5));
    }

    #[test]
    fn flooded_columns_are_skipped() {
        let mut grid = Grid::flat(10);
        // Every column but (1, 0) is under water.
        for x in -1..=1 {
            for z in -1..=1 {
                if (x, z) != (1, 0) {
                    grid.set(IVec3::new(x, 10, z), Block::WATER);
                }
            }
        }
        for offset in 0..9 {
            let at = find_spawn(&mut grid, IVec3::ZERO, 1, offset, false, top_of, (-40, 40));
            assert_eq!(at, DVec3::new(1.5, 10.0, 0.5), "offset {offset}");
        }
    }

    #[test]
    fn a_roof_is_a_valid_floor_like_any_full_block() {
        let mut grid = Grid::flat(10);
        grid.set(IVec3::new(0, 11, 0), Block::STONE);
        let at = find_spawn(&mut grid, IVec3::ZERO, 0, 0, false, top_of, (-40, 40));
        assert_eq!(at, DVec3::new(0.5, 12.0, 0.5), "Java uses the motion-blocking top, not the cave floor");
    }

    #[test]
    fn with_no_dry_candidate_the_suggestion_is_lifted_out_of_blocks() {
        let mut grid = Grid::flat(10);
        let suggestion = IVec3::new(0, 4, 0);
        // Inside the ground: moves up until the player fits, landing on the surface.
        assert_eq!(
            find_spawn(&mut grid, suggestion, 0, 0, true, |_, _, _| None, (-40, 40)),
            DVec3::new(0.5, 10.0, 0.5)
        );
        // Floating in air: falls to the ground.
        for y in [30, 19_999_999] {
            let high = IVec3::new(0, y, 0);
            assert_eq!(find_spawn(&mut grid, high, 0, 0, true, |_, _, _| None, (-40, 40)), DVec3::new(0.5, 10.0, 0.5));
        }
        grid.set(IVec3::new(0, 10, 0), Block::WATER);
        // Adventure never searches, even when the suggested column is fine.
        let adventure = find_spawn(&mut grid, IVec3::new(2, 10, 2), 5, 9, true, top_of, (-40, 40));
        assert_eq!(adventure, DVec3::new(2.5, 10.0, 2.5));
    }
}
