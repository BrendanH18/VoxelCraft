//! v1.14 Track 19: the book over an enchanting table: Java 26.4.1's
//! `EnchantTableRenderer` drawing `BookModel` ([`super::lectern_book`]'s),
//! and the client's own animation of it
//! (`EnchantingTableBlockEntity.bookAnimationTick`): it opens and turns to
//! the nearest player within three blocks, flutters its pages, and shuts
//! and turns idly when they are gone. Every player's game keeps its own;
//! nothing of it is saved or sent.

use glam::IVec3;
use rustc_hash::FxHashMap;

use super::lectern_book::{State, cell_light, push_book};
use super::*;
use crate::entity::Rng;
use crate::entity::draw_distance::DrawDistance;
use crate::world::World;

/// One table's book, this tick's and the last's.
#[derive(Clone, Copy, Debug, Default)]
struct Book {
    time: u32,
    flip: [f32; 2],
    flip_to: f32,
    flip_speed: f32,
    open: [f32; 2],
    rot: [f32; 2],
    rot_to: f32,
}

/// Every loaded enchanting table's book.
#[derive(Clone, Debug, Default)]
pub struct TableBooks {
    list: FxHashMap<IVec3, Book>,
    /// `EnchantingTableBlockEntity.RANDOM`: the pages' own.
    rng: Option<Rng>,
}

/// `angle` in `-PI..PI`.
fn wrap(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

impl Book {
    /// `bookAnimationTick`, `player` the nearest one's place from the
    /// table's middle.
    fn tick(&mut self, player: Option<DVec3>, rng: &mut Rng) {
        self.open[0] = self.open[1];
        self.rot[0] = self.rot[1];
        if let Some(to) = player {
            self.rot_to = to.z.atan2(to.x) as f32;
            self.open[1] += 0.1;
            if self.open[1] < 0.5 || rng.next_int(40) == 0 {
                let old = self.flip_to;
                while self.flip_to == old {
                    self.flip_to += rng.next_int(4) as f32 - rng.next_int(4) as f32;
                }
            }
        } else {
            self.rot_to += 0.02;
            self.open[1] -= 0.1;
        }
        (self.rot[1], self.rot_to) = (wrap(self.rot[1]), wrap(self.rot_to));
        self.rot[1] += wrap(self.rot_to - self.rot[1]) * 0.4;
        self.open[1] = self.open[1].clamp(0.0, 1.0);
        self.time = self.time.wrapping_add(1);
        self.flip[0] = self.flip[1];
        let speed = ((self.flip_to - self.flip[1]) * 0.4).clamp(-0.2, 0.2);
        self.flip_speed += (speed - self.flip_speed) * 0.9;
        self.flip[1] += self.flip_speed;
    }

    /// `EnchantTableRenderer.submit`: the model's pixels to blocks from the
    /// cell's corner, and how the book lies open.
    fn pose(&self, alpha: f32) -> (impl Fn(Vec3) -> Vec3 + use<>, State) {
        let time = self.time as f32 + alpha;
        let flip = self.flip[0] + (self.flip[1] - self.flip[0]) * alpha;
        let open = self.open[0] + (self.open[1] - self.open[0]) * alpha;
        let rot = self.rot[0] + wrap(self.rot[1] - self.rot[0]) * alpha;
        let turn = Quat::from_rotation_y(-rot) * Quat::from_rotation_z(80f32.to_radians());
        let up = Vec3::new(0.5, 0.85 + (time * 0.1).sin() * 0.01, 0.5);
        let page = |from: f32| ((flip + from).rem_euclid(1.0) * 1.6 - 0.3).clamp(0.0, 1.0);
        let openness = ((time * 0.02).sin() * 0.1 + 1.25) * open;
        (move |v: Vec3| up + turn * (v / 16.0), State { openness, flips: [page(0.25), page(0.75)] })
    }
}

impl TableBooks {
    /// One tick of every table in `world`; `players` are the feet of those
    /// a book turns to (all but spectators).
    pub fn tick(&mut self, world: &World, players: &[DVec3]) {
        self.list.retain(|&p, _| world.get_block(p) == Some(crate::world::block::Block::ENCHANTING_TABLE));
        let rng = self.rng.get_or_insert_with(|| Rng::new(0xB00C));
        for p in world.enchanting_tables() {
            let middle = p.as_dvec3() + DVec3::splat(0.5);
            let near = players.iter().map(|&q| q - middle).filter(|to| to.length_squared() < 9.0);
            let near = near.min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
            self.list.entry(p).or_default().tick(near, rng);
        }
    }

    /// Every table's book within Java's 64 blocks
    /// (`BlockEntityRenderer.getViewDistance`).
    pub fn build(&self, world: &World, camera: DVec3, view: impl Into<DrawDistance>, alpha: f64, out: &mut EntityMesh) {
        let view = view.into();
        for (&p, book) in &self.list {
            if view.conduit(p.as_dvec3() + DVec3::splat(0.5), camera) {
                let (place, state) = book.pose(alpha as f32);
                push_book(out, (p.as_dvec3() - camera).as_vec3(), place, state, cell_light(world, p));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::Block;
    use crate::world::chunk::ChunkData;
    use std::sync::Arc;

    /// The book opens to a player who comes within three blocks and turns
    /// to them, shuts when they go, and goes with its table.
    #[test]
    fn a_table_s_book_opens_to_whoever_is_near() {
        let generator = Arc::new(crate::world::terrain::Generator::new(3));
        let mut w = World::new_headless(generator, Default::default(), 2);
        w.insert_chunk(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        let table = IVec3::new(4, 140, 4);
        w.set_block(table, Block::ENCHANTING_TABLE);
        let mut books = TableBooks::default();
        let middle = table.as_dvec3() + DVec3::splat(0.5);
        let far = [middle + DVec3::X * 3.1];
        for _ in 0..5 {
            books.tick(&w, &far);
        }
        let shut = books.list[&table];
        assert_eq!((shut.open, shut.time), ([0.0; 2], 5));
        assert!(shut.rot[1] > 0.0 && shut.rot[1] < 0.1, "turns idly: {}", shut.rot[1]);
        // To the south, the nearer of two.
        for _ in 0..40 {
            books.tick(&w, &[middle + DVec3::Z * 2.0, middle - DVec3::X * 2.5]);
        }
        let open = books.list[&table];
        assert_eq!(open.open, [1.0; 2]);
        assert!((open.rot[1] - FRAC_PI_2).abs() < 1e-3, "{}", open.rot[1]);
        assert!(open.flip_to != 0.0, "its pages turn");
        // Drawn over the table: fanned out, its spine up toward the player.
        let mut out = EntityMesh::default();
        books.build(&w, middle + DVec3::new(0.0, 1.5, 3.0), 64.0, 0.5, &mut out);
        assert!(out.len() >= 7 * 6 && out.iter().all(|v| v.torch[1] == skins::SKIN_MATERIAL));
        let ys = out.iter().map(|v| v.pos[1] + 2.0);
        let (lo, hi) = ys.fold((f32::MAX, f32::MIN), |(l, h), y| (l.min(y), h.max(y)));
        assert!(lo > 0.7 && hi < 1.3, "over the slab, not in it: {lo} {hi}");
        let camera = middle + DVec3::Z * 65.0;
        let mut out = EntityMesh::default();
        books.build(&w, camera, DrawDistance::new(camera, 16, 1.0e6, 1.0e6), 0.5, &mut out);
        assert!(out.is_empty(), "not past 64 blocks");
        for _ in 0..12 {
            books.tick(&w, &far);
        }
        assert_eq!(books.list[&table].open, [0.0; 2]);
        w.set_block(table, Block::AIR);
        books.tick(&w, &[]);
        assert!(books.list.is_empty());
    }
}
