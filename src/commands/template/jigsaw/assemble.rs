//! The named-start path through `JigsawPlacement.addPieces`. Neither the
//! surface start nor the expansion hack used by some terrain structures
//! applies to /place or the editor.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use super::pool::Library;
use super::*;
use crate::world::loot::shuffle;

/// Maximum distance in each axis, measured from the middle of the start
/// box in X/Z and the requested anchor in Y.
const RADIUS: i32 = 128;
const MAX_PIECES: usize = 512;
const MAX_ENTITIES: usize = 512;

struct Space {
    bounds: Bounds,
    occupied: Vec<Bounds>,
}

impl Space {
    fn fits(&self, b: &Bounds, budget: &mut Budget) -> Result<bool, String> {
        if !self.bounds.contains(b.min) || !self.bounds.contains(b.max) {
            return Ok(false);
        }
        budget.pay(self.occupied.len() as u64)?;
        Ok(!self.occupied.iter().any(|other| b.intersects(other)))
    }
}

/// Each accepted child inherits its space. A connector pointing into its
/// own piece instead shares the parent's interior with its inward siblings.
struct Planner<'a, 's> {
    level: usize,
    library: Library<'a, 's>,
    random: JavaRandom,
    max_depth: u8,
    pieces: Vec<Piece>,
    spaces: Vec<Space>,
    // Highest placement priority first, then FIFO by insertion index.
    queue: BinaryHeap<(i32, Reverse<usize>, usize, u8)>,
    entities: usize,
}

impl Model {
    fn shuffled(&self, at: IVec3, rng: &mut JavaRandom, budget: &mut Budget) -> Result<Vec<&Connector>, String> {
        let connectors = palette(&self.connectors, at);
        let names = connectors.iter().map(|c| c.data.name.len() as u64).sum::<u64>();
        budget.pay(1 + 4 * connectors.len() as u64 + names / 16)?;
        let mut order: Vec<_> = connectors.iter().collect();
        shuffle(&mut order, rng);
        order.sort_by_key(|c| Reverse(c.data.selection_priority));
        Ok(order)
    }
}

impl Connector {
    fn matches(&self, rotation: Rotation, other: &Self, other_rotation: Rotation) -> bool {
        // FeaturePoolElement supplies a fixed downward connector with no
        // name and a south-facing top, regardless of the attempted turn.
        let feature = other.data.name.is_empty();
        let other_rotation = if feature { Rotation::None } else { other_rotation };
        (feature || self.data.target == other.data.name)
            && transform(self.front, Mirror::None, rotation) == -transform(other.front, Mirror::None, other_rotation)
            && (self.data.joint == Joint::Rollable
                || transform(self.top, Mirror::None, rotation) == transform(other.top, Mirror::None, other_rotation))
    }
}

/// `Structure.GenerationContext.makeRandom` uses a legacy random source
/// with setLargeFeatureSeed and the start's 16-block chunk.
fn random(seed: i64, p: IVec3) -> JavaRandom {
    let mut rng = JavaRandom::new(seed);
    let x = i64::from(p.x >> 4).wrapping_mul(rng.next_long());
    let z = i64::from(p.z >> 4).wrapping_mul(rng.next_long());
    JavaRandom::new(seed ^ x ^ z)
}

pub(super) fn plan(
    mut library: Library<'_, '_>,
    level: usize,
    pool: &str,
    target: &str,
    levels: u8,
    pos: IVec3,
    budget: &mut Budget,
) -> Result<Vec<Piece>, String> {
    let mut rng = random(library.server.levels[level].world.generator.seed as i64, pos);
    let rotation = ROTATIONS[rng.next_bounded(4) as usize];
    let start = library.pool(pool, budget)?.ok_or_else(|| format!("There is no template pool with type \"{pool}\""))?;
    if start.choices.is_empty() {
        return Err(FAILED.into());
    }
    // A single weighted choice, with no retry on a missing anchor.
    let choice = start.choices[rng.next_bounded(start.choices.len() as i32) as usize].as_ref().ok_or(FAILED)?;
    let model = choice.model(&mut library, budget)?;
    let local = model.shuffled(pos, &mut rng, budget)?.into_iter().find(|c| c.data.name == target).ok_or(FAILED)?.pos;
    // At zero levels Java still finds the named connector, but adds no
    // pieces to the builder. Single/list elements have ground level delta 1.
    if levels == 0 {
        return Ok(Vec::new());
    }
    let origin = pos - transform(local, Mirror::None, rotation) - IVec3::Y;
    let first = Piece::new(&model, origin, rotation);
    let center = ((first.bounds.min + first.bounds.max) / 2).with_y(pos.y);
    let world = &*library.server.levels[level].world;
    let bounds = Bounds {
        min: (center - IVec3::splat(RADIUS)).with_y((pos.y - RADIUS).max(world.min_y())),
        max: (center + IVec3::splat(RADIUS)).with_y((pos.y + RADIUS).min(world.max_y() - 1)),
    };
    let mut planner = Planner {
        level,
        library,
        random: rng,
        max_depth: levels,
        pieces: Vec::new(),
        spaces: vec![Space { bounds, occupied: Vec::new() }],
        queue: BinaryHeap::new(),
        entities: 0,
    };
    planner.add(first, 0, 0, 0, budget)?;
    while let Some((_, Reverse(index), space, depth)) = planner.queue.pop() {
        planner.children(index, space, depth, budget)?;
    }
    Ok(planner.pieces)
}

impl Planner<'_, '_> {
    fn add(&mut self, piece: Piece, space: usize, depth: u8, priority: i32, budget: &mut Budget) -> Result<(), String> {
        let index = self.pieces.len();
        self.entities += piece.model.entities;
        if index >= MAX_PIECES || self.entities > MAX_ENTITIES {
            return Err(run::TOO_MUCH.into());
        }
        budget.pay(piece.model.cost)?;
        self.spaces[space].occupied.push(piece.bounds);
        self.pieces.push(piece);
        if depth <= self.max_depth {
            self.queue.push((priority, Reverse(index), space, depth));
        }
        Ok(())
    }

    fn children(&mut self, index: usize, space: usize, depth: u8, budget: &mut Budget) -> Result<(), String> {
        let parent = &self.pieces[index];
        let model = Rc::clone(&parent.model);
        let (rotation, origin, bounds) = (parent.rotation, parent.origin, parent.bounds);
        let mut interior = None;
        for source in model.shuffled(origin, &mut self.random, budget)? {
            let at = origin + transform(source.pos, Mirror::None, rotation);
            let target = at + transform(source.front, Mirror::None, rotation);
            let Some(pool) = self.library.pool(&source.data.pool, budget)? else { continue };
            let Some(fallback) = self.library.pool(&pool.fallback, budget)? else { continue };
            if pool.choices.is_empty() && source.data.pool != jigsaw_block::EMPTY
                || fallback.choices.is_empty() && pool.fallback != jigsaw_block::EMPTY
            {
                continue;
            }
            let next = if bounds.contains(target) {
                *interior.get_or_insert_with(|| {
                    self.spaces.push(Space { bounds, occupied: Vec::new() });
                    self.spaces.len() - 1
                })
            } else {
                space
            };
            let mut choices = Vec::new();
            if depth != self.max_depth {
                pool.append(&mut choices, &mut self.random, budget)?;
            }
            fallback.append(&mut choices, &mut self.random, budget)?;
            let mut surface = None;
            'search: for option in choices {
                let Some(choice) = option else { break };
                let child = choice.model(&mut self.library, budget)?;
                let mut rotations = ROTATIONS;
                shuffle(&mut rotations, &mut self.random);
                for turn in rotations {
                    for joint in child.shuffled(IVec3::ZERO, &mut self.random, budget)? {
                        if !source.matches(rotation, joint, turn) {
                            continue;
                        }
                        let mut origin = target - transform(joint.pos, Mirror::None, turn);
                        if model.terrain || child.terrain {
                            if surface.is_none() {
                                budget.pay(256)?;
                            }
                            origin.y = *surface.get_or_insert_with(|| {
                                self.library.server.levels[self.level].world.jigsaw_surface(at.x, at.z)
                            }) - joint.pos.y;
                        }
                        let piece = Piece::new(&child, origin, turn);
                        if self.spaces[next].fits(&piece.bounds, budget)? {
                            self.add(piece, next, depth + 1, source.data.placement_priority, budget)?;
                            break 'search;
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
