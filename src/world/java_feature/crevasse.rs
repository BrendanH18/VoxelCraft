//! Java 26.4's `CrevasseFeature` (v1.9 Track 5, generation 11): the ice
//! caves' `ice_crevasse`, a winding trench cut down into the cave floor,
//! its lower part filled with water and its surface capped with brittle
//! ice.
//!
//! From the origin, two branches of `max_length / 2` steps run in opposite
//! directions along a yaw that wanders (`twistiness`, `turn_factor`). Each
//! step finds the carvable surface under its cursor (a carvable block with
//! air above, searched down from half the search range above the last
//! surface) and claims the columns of a disc round it whose radius and
//! depth taper along the branch; each column finds its own surface and
//! counts carvable blocks down to its depth. Columns not joined to the
//! origin's through neighbours at most one block higher or lower are
//! dropped, and a crevasse of fewer than `min_footprint` columns places
//! nothing. The columns are then carved in x, then z order, from the
//! surface down: water at and below the fill level (the origin less
//! `fill_depth`, or one under the lowest surface), air above it (a column
//! stops where air would open onto a liquid beside it); the sides each
//! carved cell opens onto, unless they stop fluids or lie in another
//! column, are sealed with the column's original surface block, as is the
//! bottom of a filled column; and a column that carved anything gets the
//! `surface_block` over it.
//!
//! The draws are the engine's in Java's order (FE-01); the rest is Java's.

use glam::IVec3;
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::Value;

use super::{JavaRandom, Level, air, float, int, state, test};
use crate::world::block::Block;
use crate::world::chunk::WORLD_MIN_Y;
use crate::world::structure::Rng;

const HORIZONTAL: [IVec3; 4] = [IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];

/// A claimed column: its surface, the block that was there and how many
/// blocks under the surface it carves.
#[derive(Clone, Copy)]
struct Column {
    surface: IVec3,
    original: Block,
    depth: i32,
}

impl Column {
    fn bottom(&self) -> i32 {
        self.surface.y - self.depth
    }

    fn contains_y(&self, y: i32) -> bool {
        y >= self.bottom() && y <= self.surface.y
    }
}

struct Crevasse<'c> {
    cfg: &'c Value,
    max_width: i32,
    cursor_range: i32,
    column_range: i32,
    twistiness: f32,
    tapering: f32,
    turn_factor: f32,
}

/// `CrevasseFeature.place`.
pub fn place(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) -> bool {
    // A block this build lacks (brittle ice until Track 2's is in) places
    // nothing rather than half a crevasse.
    let (Some(surface_block), Some(fill)) = (state(&cfg["surface_block"]), state(&cfg["fill_block"])) else {
        return false;
    };
    let c = Crevasse {
        cfg,
        max_width: cfg["max_width"].as_i64().unwrap_or(4) as i32,
        cursor_range: cfg["cursor_surface_search_range"].as_i64().unwrap_or(8) as i32,
        column_range: cfg["column_surface_search_range"].as_i64().unwrap_or(8) as i32,
        twistiness: float(&cfg["twistiness"], rng),
        tapering: float(&cfg["tapering"], rng),
        turn_factor: float(&cfg["turn_factor"], rng),
    };
    let carve_depth = int(&cfg["carve_depth"], rng);
    if origin.y <= WORLD_MIN_Y + carve_depth {
        return false;
    }
    let branch_length = cfg["max_length"].as_i64().unwrap_or(16) as i32 / 2;
    let yaw = rng.next_float() * std::f32::consts::TAU;
    let fill_depth = int(&cfg["fill_depth"], rng);
    let mut columns: FxHashMap<(i32, i32), Column> = FxHashMap::default();
    for direction in 0..2 {
        c.append_branch(
            &mut columns,
            level,
            origin,
            branch_length,
            carve_depth,
            yaw + direction as f32 * std::f32::consts::PI,
            rng,
        );
    }
    remove_disconnected(&mut columns, origin);
    if columns.len() < cfg["min_footprint"].as_i64().unwrap_or(10) as usize {
        return false;
    }
    let lowest = columns.values().map(|c| c.surface.y).min().expect("a footprint");
    let fill_level = (origin.y - fill_depth).min(lowest - 1);
    let mut sorted: Vec<Column> = columns.values().copied().collect();
    sorted.sort_by_key(|c| (c.surface.x, c.surface.z));
    for column in &sorted {
        c.carve(level, &columns, column, fill_level, fill, surface_block);
    }
    true
}

/// Whether a block holds a fluid (`getFluidState().isEmpty()` is false).
fn has_fluid(b: Block) -> bool {
    b.is_fluid() || b.is_waterlogged()
}

impl Crevasse<'_> {
    fn carvable(&self, level: &mut dyn Level, p: IVec3) -> bool {
        test(&self.cfg["carvable_blocks"], level, p)
    }

    fn barrier(&self, level: &mut dyn Level, p: IVec3) -> bool {
        test(&self.cfg["acceptable_barrier"], level, p)
    }

    /// `findCarvableSurface`: down from `range / 2` above `centre`, the
    /// first carvable block with air over it, no lower than `range` under
    /// where the search starts (or the world's floor).
    fn surface(&self, level: &mut dyn Level, centre: IVec3, range: i32) -> Option<(IVec3, Block)> {
        let start = centre + IVec3::Y * (range / 2);
        let mut above_empty = air(level.get(start + IVec3::Y));
        let min_y = WORLD_MIN_Y.max(start.y - range);
        let mut p = start;
        while p.y >= min_y {
            let b = level.get(p);
            if above_empty && self.carvable(level, p) {
                return Some((p, b));
            }
            above_empty = air(b);
            p.y -= 1;
        }
        None
    }

    /// `appendBranchColumns`.
    #[allow(clippy::too_many_arguments)]
    fn append_branch(
        &self,
        columns: &mut FxHashMap<(i32, i32), Column>,
        level: &mut dyn Level,
        origin: IVec3,
        branch_length: i32,
        carve_depth: i32,
        mut yaw: f32,
        rng: &mut Rng,
    ) {
        let (mut cursor_x, mut cursor_z) = (f64::from(origin.x), f64::from(origin.z));
        let mut previous_y = origin.y;
        let mut yaw_acceleration = 0.0f32;
        for step in 0..branch_length {
            cursor_x += f64::from(yaw).cos();
            cursor_z += f64::from(yaw).sin();
            let turn_direction = rng.gaussian() as f32;
            let turn_magnitude = rng.next_float();
            yaw_acceleration = yaw_acceleration * 0.5 + turn_direction * turn_magnitude * self.twistiness;
            yaw += yaw_acceleration * self.turn_factor;
            let (bx, bz) = (cursor_x.floor() as i32, cursor_z.floor() as i32);
            let Some((surface, _)) = self.surface(level, IVec3::new(bx, previous_y, bz), self.cursor_range) else {
                continue;
            };
            let progress = step as f32 / branch_length as f32;
            let taper = 1.0 - progress * self.tapering;
            let radius = (self.max_width as f32 * 0.5 * taper).max(0.5);
            let radius_squared = radius * radius;
            let max_depth = ((carve_depth as f32 * taper) as i32).max(1);
            let expanded = radius.ceil() as i32;
            for x in bx - expanded..=bx + expanded {
                for z in bz - expanded..=bz + expanded {
                    let (dx, dz) = ((x - bx) as f32, (z - bz) as f32);
                    if dx * dx + dz * dz > radius_squared || columns.contains_key(&(x, z)) {
                        continue;
                    }
                    let Some((top, original)) = self.surface(level, IVec3::new(x, surface.y, z), self.column_range)
                    else {
                        continue;
                    };
                    let mut depth = 1;
                    let mut test = top - IVec3::Y;
                    while depth < max_depth && self.carvable(level, test) {
                        test -= IVec3::Y;
                        depth += 1;
                    }
                    columns.insert((x, z), Column { surface: top, original, depth: depth - 1 });
                }
            }
            previous_y = surface.y;
        }
    }

    /// `sealExternalSides`: the cells beside `p` that would let the
    /// placement out (no fluid barrier, not in another column's span) take
    /// the column's original surface block, unless they hold the placement.
    fn seal_sides(
        &self,
        level: &mut dyn Level,
        columns: &FxHashMap<(i32, i32), Column>,
        column: &Column,
        p: IVec3,
        placement: Block,
    ) {
        for d in HORIZONTAL {
            let n = p + d;
            if self.barrier(level, n) {
                continue;
            }
            if columns.get(&(n.x, n.z)).is_some_and(|c| c.contains_y(p.y)) {
                continue;
            }
            if !same_block(level.get(n), placement) {
                level.set(n, column.original);
            }
        }
    }

    /// `carveColumn`.
    fn carve(
        &self,
        level: &mut dyn Level,
        columns: &FxHashMap<(i32, i32), Column>,
        column: &Column,
        fill_level: i32,
        fill: Block,
        surface_block: Block,
    ) {
        let bottom = column.bottom();
        let mut carved = false;
        let mut p = column.surface;
        while p.y >= bottom {
            let filling = p.y <= fill_level;
            if !filling && HORIZONTAL.iter().any(|&d| has_fluid(level.get(p + d))) {
                break;
            }
            let placement = if filling { fill } else { Block::AIR };
            self.seal_sides(level, columns, column, p, placement);
            level.set(p, placement);
            // `sealFilledBottom`.
            if filling && p.y == bottom {
                let below = p - IVec3::Y;
                if !self.barrier(level, below) && !same_block(level.get(below), placement) {
                    level.set(below, column.original);
                }
            }
            carved = true;
            p.y -= 1;
        }
        if carved {
            level.set(column.surface, surface_block);
        }
    }
}

/// `BlockState.is(Block)`: the same block in any state (any water level).
fn same_block(b: Block, placement: Block) -> bool {
    if placement.is_water() {
        return b.is_water();
    }
    super::norm(b) == super::norm(placement)
}

/// `hasSteepNeighbor`: a claimed neighbour more than one block higher or
/// lower.
fn steep(columns: &FxHashMap<(i32, i32), Column>, column: &Column) -> bool {
    HORIZONTAL.iter().any(|d| {
        let n = column.surface + *d;
        columns.get(&(n.x, n.z)).is_some_and(|c| (column.surface.y - c.surface.y).abs() > 1)
    })
}

/// `removeDisconnectedColumns`: the columns reached from the origin's over
/// neighbours none of which is steep.
fn remove_disconnected(columns: &mut FxHashMap<(i32, i32), Column>, origin: IVec3) {
    let Some(start) = columns.get(&(origin.x, origin.z)).copied() else {
        columns.clear();
        return;
    };
    if steep(columns, &start) {
        columns.clear();
        return;
    }
    let mut connected = vec![start];
    let mut seen: FxHashSet<(i32, i32)> = FxHashSet::default();
    seen.insert((origin.x, origin.z));
    let mut i = 0;
    while i < connected.len() {
        let column = connected[i];
        for d in HORIZONTAL {
            let n = column.surface + d;
            if let Some(neighbour) = columns.get(&(n.x, n.z)).copied()
                && !seen.contains(&(n.x, n.z))
                && !steep(columns, &neighbour)
            {
                connected.push(neighbour);
                seen.insert((n.x, n.z));
            }
        }
        i += 1;
    }
    *columns = connected.into_iter().map(|c| ((c.surface.x, c.surface.z), c)).collect();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in level: a floor of packed ice at y 10 and below, air
    /// above, with blocks set on top.
    struct Floor {
        blocks: FxHashMap<IVec3, Block>,
        ice: Block,
    }

    impl Level for Floor {
        fn get(&mut self, p: IVec3) -> Block {
            self.blocks.get(&p).copied().unwrap_or(if p.y <= 10 { self.ice } else { Block::AIR })
        }
        fn set(&mut self, p: IVec3, b: Block) {
            self.blocks.insert(p, b);
        }
        fn ground_top(&mut self, _: i32, _: i32) -> i32 {
            11
        }
    }

    fn config() -> Value {
        let f: Value = serde_json::from_str(include_str!("../../../tests/fixtures/java/26.4/ice_caves.json")).unwrap();
        let mut cfg = f["configured"]["ice_crevasse"].clone();
        // Brittle ice is Track 2's; packed ice stands in for the cap here.
        cfg["surface_block"] = serde_json::json!({"id": "packed_ice"});
        cfg
    }

    /// On a flat floor the crevasse carves a trench of Java's shape: no
    /// deeper than `carve_depth`, water up to the fill level, the cap over
    /// every carved column, and at least `min_footprint` columns.
    #[test]
    fn a_flat_floor_carves_a_capped_flooded_trench() {
        let cfg = config();
        let ice = crate::world::gadgets::PACKED_ICE;
        let mut placed = 0;
        for seed in 0..32u64 {
            let mut level = Floor { blocks: FxHashMap::default(), ice };
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
            if !place(&cfg, &mut level, &mut rng, IVec3::new(0, 10, 0)) {
                continue;
            }
            placed += 1;
            let carved: Vec<(IVec3, Block)> =
                level.blocks.iter().filter(|(_, b)| **b == Block::AIR || b.is_water()).map(|(p, b)| (*p, *b)).collect();
            assert!(!carved.is_empty());
            for (p, b) in &carved {
                assert!(p.y < 10 && p.y >= 10 - 10, "carved {p} outside the depth");
                // Fill depth 4..6 under the origin's surface (y 10).
                if b.is_water() {
                    assert!(p.y <= 10 - 4, "water at {p}");
                } else {
                    assert!(p.y > 10 - 7, "air at {p} under the fill level");
                }
            }
            let caps: FxHashSet<(i32, i32)> =
                level.blocks.iter().filter(|(p, b)| p.y == 10 && **b == ice).map(|(p, _)| (p.x, p.z)).collect();
            let columns: FxHashSet<(i32, i32)> = carved.iter().map(|(p, _)| (p.x, p.z)).collect();
            assert!(columns.is_subset(&caps), "every carved column is capped");
            assert!(caps.len() >= 10, "{} capped columns", caps.len());
        }
        assert!(placed > 16, "most seeds place on a flat floor ({placed} of 32)");
    }

    /// No floor to carve: nothing placed.
    #[test]
    fn nothing_to_carve_places_nothing() {
        let cfg = config();
        let mut level = Floor { blocks: FxHashMap::default(), ice: Block::AIR };
        let mut rng = Rng(7);
        assert!(!place(&cfg, &mut level, &mut rng, IVec3::new(0, 10, 0)));
        assert!(level.blocks.is_empty());
    }
}
