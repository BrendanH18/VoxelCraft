//! Java 26.4.1's `SingleBlockPillarFeature` and
//! `ProjectedRandomPatchySquare`, which its basalt pillar is made of.

use glam::IVec3;
use serde_json::Value;

use super::{JavaRandom, Level, direction, int, place_placed, provide, provide_state, test};
use crate::world::chunk::{WORLD_MAX_Y, WORLD_MIN_Y};
use crate::world::structure::Rng;

/// `SingleBlockPillarFeature.place`: blocks one after another along
/// `direction` while the predicate holds and the chance does, then the cap
/// feature at the last of them.
pub fn single_block(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) -> bool {
    let along = direction(cfg["direction"].as_str().unwrap_or("up"));
    let chance = cfg["chance_to_continue"].as_f64().unwrap_or(1.0) as f32;
    let mut p = origin;
    while test(&cfg["can_replace"], level, p) && rng.next_float() < chance && (WORLD_MIN_Y..WORLD_MAX_Y).contains(&p.y)
    {
        let b = provide_state(&cfg["block"], level, rng, p);
        level.set(p, b);
        p += along;
    }
    if let Some(cap) = cfg.get("cap_feature") {
        place_placed(cap, level, rng, p - along);
    }
    true
}

/// `ProjectedRandomPatchySquare.place`: over a square `size` blocks each way,
/// thinner towards its corners, a block dropped up to
/// `max_projection_height` through what the predicate lets it.
pub fn patchy_square(cfg: &Value, level: &mut dyn Level, rng: &mut Rng, origin: IVec3) -> bool {
    let size = int(&cfg["size"], rng);
    let bound = size * size + 1;
    for dx in -size..=size {
        for dz in -size..=size {
            if rng.next_int(bound) >= bound - (dx * dz).abs() {
                continue;
            }
            let mut p = origin + IVec3::new(dx, 0, dz);
            let mut left = cfg["max_projection_height"].as_i64().unwrap_or(0);
            while test(&cfg["project_through"], level, p - IVec3::Y) {
                p -= IVec3::Y;
                left -= 1;
                if left <= 0 {
                    break;
                }
            }
            if let Some(b) = provide(&cfg["block"], level, rng, p) {
                level.set(p, b);
            }
        }
    }
    true
}
