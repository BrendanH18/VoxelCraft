//! Java 26.3's ocean and surface features (R7b, GEN-03): `BambooFeature`,
//! `VinesFeature`, `SpikeFeature` (ice spikes), `CoralTreeFeature` and
//! `CoralClawFeature` (the coral reefs' shapes; their blocks come from
//! Java's `coral/*` placed features), `LakeFeature` (sulfur pools) and
//! `DiskFeature` (the ice spikes' `ice_patch`).

use glam::IVec3;
use serde_json::Value;

use super::{HORIZONTAL, JavaRandom, Level, air, in_tag, int, provide, solid, sturdy, test};
use crate::world::block::Block;
use crate::world::overworld_blocks as ob;
use crate::world::structure::Rng;

/// `BambooFeature.place`.
pub fn bamboo(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) -> bool {
    if !air(level.get(origin)) {
        return false;
    }
    let below = level.get(origin - IVec3::Y);
    if !level.block_support(ob::BAMBOO, below) {
        return true;
    }
    let height = rng.next_int(12) + 5;
    let probability = cfg["probability"].as_f64().unwrap_or(0.0) as f32;
    if rng.next_float() < probability {
        let r = rng.next_int(4) + 1;
        for xx in origin.x - r..=origin.x + r {
            for zz in origin.z - r..=origin.z + r {
                let (xd, zd) = (xx - origin.x, zz - origin.z);
                if xd * xd + zd * zd <= r * r {
                    let p = IVec3::new(xx, level.heightmap("WORLD_SURFACE", xx, zz) - 1, zz);
                    if in_tag("beneath_bamboo_podzol_replaceable", level.get(p)) {
                        level.set(p, ob::PODZOL);
                    }
                }
            }
        }
    }
    let mut pos = origin;
    let mut i = 0;
    while i < height && air(level.get(pos)) {
        level.set(pos, ob::bamboo(1, 0));
        pos += IVec3::Y;
        i += 1;
    }
    if pos.y - origin.y >= 3 {
        level.set(pos, ob::bamboo(1, 2));
        level.set(pos - IVec3::Y, ob::bamboo(1, 2));
        level.set(pos - IVec3::Y * 2, ob::bamboo(1, 1));
    }
    true
}

/// `VinesFeature.place`: the first face, in `Direction.values()` order
/// but down (up, north, south, west, east), whose neighbour a vine can
/// attach to (`MultifaceBlock.canAttachTo`); under a ceiling that is the
/// up face (R7c: [`ob::CEILING_VINE`]).
///
/// v1.2 Track 8: from generation 9, leaves count too, as their full
/// collision shape does in `canAttachTo` ([`crate::world::vines::acceptable`]);
/// earlier generations keep their output without them.
pub fn vines(level: &mut dyn Level, origin: IVec3) -> bool {
    if !air(level.get(origin)) {
        return false;
    }
    let leaves = level.generation() >= crate::world::terrain::Generation::V9;
    let attaches = |n: Block, d: IVec3| {
        if leaves { crate::world::vines::acceptable(n, d) } else { sturdy(n, -d) && !n.is_leaves() }
    };
    let above = level.get(origin + IVec3::Y);
    if attaches(above, IVec3::Y) {
        level.set(origin, ob::CEILING_VINE);
        return true;
    }
    for d in [IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X] {
        let n = level.get(origin + d);
        if attaches(n, d) {
            level.set(origin, ob::vine(super::facing(d)));
            return true;
        }
    }
    false
}

/// `SpikeFeature.place` (`ice_spike`).
pub fn spike(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, mut origin: IVec3) -> bool {
    let state = super::state(&cfg["state"]).unwrap_or(Block::AIR);
    while air(level.get(origin)) && origin.y > crate::world::chunk::WORLD_MIN_Y + 2 {
        origin -= IVec3::Y;
    }
    if !test(&cfg["can_place_on"], level, origin) {
        return false;
    }
    origin += IVec3::Y * rng.next_int(4);
    let height = rng.next_int(4) + 7;
    let width = height / 4 + rng.next_int(2);
    if width > 1 && rng.next_int(60) == 0 {
        origin += IVec3::Y * (10 + rng.next_int(30));
    }
    let set = |level: &mut dyn Level, p: IVec3| {
        let b = level.get(p);
        if air(b) || test(&cfg["can_replace"], level, p) {
            level.set(p, state);
        }
    };
    for y_off in 0..height {
        let scale = (1.0 - y_off as f32 / height as f32) * width as f32;
        let new_width = scale.ceil() as i32;
        for xo in -new_width..=new_width {
            let dx = xo.abs() as f32 - 0.25;
            for zo in -new_width..=new_width {
                let dz = zo.abs() as f32 - 0.25;
                let inside = (xo == 0 && zo == 0) || dx * dx + dz * dz <= scale * scale;
                let edge = xo == -new_width || xo == new_width || zo == -new_width || zo == new_width;
                if inside && (!edge || rng.next_float() <= 0.75) {
                    set(level, origin + IVec3::new(xo, y_off, zo));
                    if y_off != 0 && new_width > 1 {
                        set(level, origin + IVec3::new(xo, -y_off, zo));
                    }
                }
            }
        }
    }
    let pillar = (width - 1).clamp(0, 1);
    for xo in -pillar..=pillar {
        for zo in -pillar..=pillar {
            let mut cursor = origin + IVec3::new(xo, -1, zo);
            let mut run = 50;
            if xo.abs() == 1 && zo.abs() == 1 {
                run = rng.next_int(5);
            }
            while cursor.y > 50 {
                let b = level.get(cursor);
                if !air(b) && !test(&cfg["can_replace"], level, cursor) && b != state {
                    break;
                }
                level.set(cursor, state);
                cursor -= IVec3::Y;
                run -= 1;
                if run <= 0 {
                    cursor -= IVec3::Y * (rng.next_int(5) + 1);
                    run = rng.next_int(5);
                }
            }
        }
    }
    true
}

/// `CoralTreeFeature.place`.
pub fn coral_tree(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) -> bool {
    let f = &cfg["feature"];
    let mut pos = origin;
    let trunk = rng.next_int(3) + 1;
    for _ in 0..trunk {
        if !super::place_placed(f, level, rng, pos) {
            return true;
        }
        pos += IVec3::Y;
    }
    let top = pos;
    let branches = rng.next_int(3) + 2;
    let mut dirs = HORIZONTAL;
    rng.shuffle(&mut dirs);
    for &d in dirs.iter().take(branches as usize) {
        let mut p = top + d;
        let height = rng.next_int(5) + 2;
        let mut segment = 0;
        let mut j = 0;
        while j < height && super::place_placed(f, level, rng, p) {
            segment += 1;
            p += IVec3::Y;
            if j == 0 || (segment >= 2 && rng.next_float() < 0.25) {
                p += d;
                segment = 0;
            }
            j += 1;
        }
    }
    true
}

/// `CoralClawFeature.place`.
pub fn coral_claw(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) -> bool {
    let f = &cfg["feature"];
    if !super::place_placed(f, level, rng, origin) {
        return false;
    }
    let claw = HORIZONTAL[rng.next_int(4) as usize];
    let branches = rng.next_int(2) + 2;
    // `getClockWise` and `getCounterClockWise`.
    let mut options = [claw, IVec3::new(-claw.z, 0, claw.x), IVec3::new(claw.z, 0, -claw.x)];
    rng.shuffle(&mut options);
    for &branch in options.iter().take(branches as usize) {
        let mut p = origin + branch;
        let sideways = rng.next_int(2) + 1;
        let (segment, inway) = if branch == claw {
            (claw, rng.next_int(3) + 2)
        } else {
            p += IVec3::Y;
            let s = if rng.next_int(2) == 0 { branch } else { IVec3::Y };
            (s, rng.next_int(3) + 3)
        };
        let mut i = 0;
        while i < sideways && super::place_placed(f, level, rng, p) {
            p += segment;
            i += 1;
        }
        p -= segment;
        p += IVec3::Y;
        for _ in 0..inway {
            p += claw;
            if !super::place_placed(f, level, rng, p) {
                break;
            }
            if rng.next_float() < 0.25 {
                p += IVec3::Y;
            }
        }
    }
    true
}

/// `LakeFeature.place` (the sulfur caves' `sulfur_pool`). Java freezes the
/// top of water lakes in cold biomes; sulfur caves aren't cold.
pub fn lake(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) -> bool {
    if origin.y <= crate::world::chunk::WORLD_MIN_Y + 4 {
        return false;
    }
    let origin = origin - IVec3::new(8, 4, 8);
    let mut grid = vec![false; 2048];
    let at = |x: i32, z: i32, y: i32| ((x * 16 + z) * 8 + y) as usize;
    let spots = rng.next_int(4) + 4;
    for _ in 0..spots {
        let xr = rng.unit() * 6.0 + 3.0;
        let yr = rng.unit() * 4.0 + 2.0;
        let zr = rng.unit() * 6.0 + 3.0;
        let xp = rng.unit() * (16.0 - xr - 2.0) + 1.0 + xr / 2.0;
        let yp = rng.unit() * (8.0 - yr - 4.0) + 2.0 + yr / 2.0;
        let zp = rng.unit() * (16.0 - zr - 2.0) + 1.0 + zr / 2.0;
        for xx in 1..15 {
            for zz in 1..15 {
                for yy in 1..7 {
                    let xd = (f64::from(xx) - xp) / (xr / 2.0);
                    let yd = (f64::from(yy) - yp) / (yr / 2.0);
                    let zd = (f64::from(zz) - zp) / (zr / 2.0);
                    if xd * xd + yd * yd + zd * zd < 1.0 {
                        grid[at(xx, zz, yy)] = true;
                    }
                }
            }
        }
    }
    let fluid = provide(&cfg["fluid"], level, rng, origin).unwrap_or(Block::WATER);
    let edge = |grid: &[bool], x: i32, z: i32, y: i32| {
        !grid[at(x, z, y)]
            && ((x < 15 && grid[at(x + 1, z, y)])
                || (x > 0 && grid[at(x - 1, z, y)])
                || (z < 15 && grid[at(x, z + 1, y)])
                || (z > 0 && grid[at(x, z - 1, y)])
                || (y < 7 && grid[at(x, z, y + 1)])
                || (y > 0 && grid[at(x, z, y - 1)]))
    };
    for xx in 0..16 {
        for zz in 0..16 {
            for yy in 0..8 {
                if edge(&grid, xx, zz, yy) {
                    let p = origin + IVec3::new(xx, yy, zz);
                    let b = level.get(p);
                    if yy >= 4 && b.is_fluid() {
                        return false;
                    }
                    if yy < 4 && !solid(b) && b != fluid {
                        return false;
                    }
                    if !test(&cfg["can_place_feature"], level, p) {
                        return false;
                    }
                }
            }
        }
    }
    for xx in 0..16 {
        for zz in 0..16 {
            for yy in 0..8 {
                if grid[at(xx, zz, yy)] {
                    let p = origin + IVec3::new(xx, yy, zz);
                    if test(&cfg["can_replace_with_air_or_fluid"], level, p) {
                        level.set(p, if yy >= 4 { Block::AIR } else { fluid });
                    }
                }
            }
        }
    }
    let barrier = provide(&cfg["barrier"], level, rng, origin).unwrap_or(Block::AIR);
    if !air(barrier) {
        for xx in 0..16 {
            for zz in 0..16 {
                for yy in 0..8 {
                    if edge(&grid, xx, zz, yy) && (yy < 4 || rng.next_int(2) != 0) {
                        let p = origin + IVec3::new(xx, yy, zz);
                        if solid(level.get(p)) && test(&cfg["can_replace_with_barrier"], level, p) {
                            level.set(p, barrier);
                        }
                    }
                }
            }
        }
    }
    true
}

/// `DiskFeature.place`.
pub fn disk(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) -> bool {
    let half = cfg["half_height"].as_i64().unwrap_or(1) as i32;
    let (top, bottom) = (origin.y + half, origin.y - half - 1);
    let r = int(&cfg["radius"], rng);
    let mut placed = false;
    for x in -r..=r {
        for z in -r..=r {
            if x * x + z * z > r * r {
                continue;
            }
            let mut y = top;
            while y > bottom {
                let p = IVec3::new(origin.x + x, y, origin.z + z);
                if test(&cfg["target"], level, p)
                    && let Some(b) = provide(&cfg["state_provider"], level, rng, p)
                {
                    level.set(p, b);
                    placed = true;
                }
                y -= 1;
            }
        }
    }
    placed
}
