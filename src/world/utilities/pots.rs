//! v1.0 second gap round R5: what a decorated pot is made of
//! (`DecoratedPotBlockEntity.decorations`, saved as `sherds`): the pot
//! takes its item's `pot_decorations` when placed
//! (`applyImplicitComponents`), drops itself with them
//! (`blocks/decorated_pot`'s `copy_components`), breaks into its sides once
//! cracked (the `sherds` dynamic drop) and picks as itself with them
//! (`getCloneItemStack`).

use glam::IVec3;

use super::decorated_pot_of;
use crate::inventory::Stack;
use crate::inventory::components::{Payload, PotDecorations};
use crate::world::{World, block::Block};

/// A decorated pot item carrying `d` (`createDecoratedPotInstance`).
pub fn pot_item(d: PotDecorations) -> Stack {
    Stack::new(super::DECORATED_POT, 1).with_payload(Payload::Pot(Box::new(d)))
}

/// `PotDecorations.addToTooltip`: a blank line, then each side's name in
/// grey, front, left, right and back; nothing for `EMPTY`.
pub fn tooltip_lines(stack: &Stack) -> Vec<String> {
    let d = PotDecorations::of(stack);
    if d == PotDecorations::EMPTY {
        return Vec::new();
    }
    std::iter::once(String::new()).chain(d.tooltip_order().map(|s| s.display_name().to_string())).collect()
}

/// The pot's sides that show a sherd, as quads just outside its body's
/// faces (in block units, counter-clockwise from outside), drawn with the
/// sherd's pot pattern (v1.4 Track 4). `DecoratedPotRenderer` turns the pot
/// so its front faces away from `facing` (the way the placer looked), its
/// back toward it, its left to `facing`'s counter-clockwise side and its
/// right to the clockwise one. Brick sides and missing ones show the pot's own side.
pub fn sherd_quads(
    facing: crate::world::block::Facing,
    d: &PotDecorations,
) -> Vec<crate::world::colour_blocks::banner::Quad> {
    use glam::Vec3;
    const U: f32 = 1.0 / 16.0;
    const V: f32 = 3.0 / 16.0;
    let dirs = [facing, facing.counter_clockwise(), facing.clockwise(), facing.opposite()];
    let mut out = Vec::new();
    for (side, dir) in d.sides.iter().zip(dirs) {
        let Some(layer) = side.and_then(|s| crate::world::archaeology::pattern_layer(s.item)) else { continue };
        let n = dir.offset().as_vec3();
        let right = Vec3::Y.cross(n);
        // The body is 14 pixels wide and 13 high (`super::boxes`).
        let centre = Vec3::new(0.5, 0.0, 0.5) + n * (7.0 / 16.0 + 0.002);
        let (half, top) = (right * (7.0 / 16.0), Vec3::Y * (13.0 / 16.0));
        out.push(crate::world::colour_blocks::banner::Quad {
            corners: [centre - half, centre + half, centre + half + top, centre - half + top],
            // The texels the body's own side shows there.
            uv: [[U, 1.0], [1.0 - U, 1.0], [1.0 - U, V], [U, V]],
            layer,
            normal: n,
            tint: None,
        });
    }
    out
}

/// v1.2 Track 6 (BLD-05b): `DecoratedPotBlockEntity.WobbleStyle`, by its
/// `duration` in ticks: `POSITIVE` (7) when an item goes in, `NEGATIVE`
/// (10) when one doesn't.
pub const WOBBLE_POSITIVE: u32 = 7;
pub const WOBBLE_NEGATIVE: u32 = 10;

/// A pot's last wobble (`wobbleStartedAtTick`, `lastWobbleStyle`): game
/// ticks since it started and its style's duration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wobble {
    pub ticks: u32,
    pub duration: u32,
}

impl Wobble {
    /// `DecoratedPotRenderer.submit`'s turn about the pot's vertical centre
    /// line, in radians (Java's right-handed `Axis.YP`), `partial` of a tick
    /// after the last: progress `p = (ticks + partial) / duration`, and
    /// within 0..=1 `sin(-3πp) / 8 × (1 - p)`. 26.3's `extractRenderState`
    /// never sets the render state's `wobbleStyle`, so both styles take
    /// this `NEGATIVE` turn (the `POSITIVE` tilt is never drawn), each over
    /// its own duration.
    pub fn turn(self, partial: f32) -> f32 {
        let p = (self.ticks as f32 + partial.clamp(0.0, 1.0)) / self.duration as f32;
        if !(0.0..=1.0).contains(&p) {
            return 0.0;
        }
        (-p * 3.0 * std::f32::consts::PI).sin() * 0.125 * (1.0 - p)
    }
}

impl World {
    /// v1.2 Track 6 (BLD-05b): `DecoratedPotBlockEntity.wobble`: the pot at
    /// `p` starts its wobble of `duration` ticks; it is drawn as a model,
    /// out of its chunk mesh, until the wobble ends.
    pub fn wobble_pot(&mut self, p: IVec3, duration: u32) {
        if self.get_block(p).and_then(decorated_pot_of).is_none() {
            return;
        }
        if self.utilities.wobbles.insert(p, Wobble { ticks: 0, duration }).is_none() {
            self.remesh_geometry(p);
        }
    }

    /// One game tick of the wobbling pots: a pot past its wobble (or gone)
    /// goes back into its chunk mesh.
    pub fn tick_pot_wobbles(&mut self) {
        if self.utilities.wobbles.is_empty() {
            return;
        }
        let mut done = Vec::new();
        for (&p, w) in self.utilities.wobbles.iter_mut() {
            w.ticks += 1;
            if w.ticks > w.duration {
                done.push(p);
            }
        }
        let gone: Vec<IVec3> = self
            .utilities
            .wobbles
            .keys()
            .filter(|p| self.get_block(**p).and_then(decorated_pot_of).is_none())
            .copied()
            .collect();
        for p in done.into_iter().chain(gone) {
            if self.utilities.wobbles.remove(&p).is_some() {
                self.remesh_geometry(p);
            }
        }
    }

    /// The pots wobbling now, drawn as models.
    pub fn pot_wobbles(&self) -> impl Iterator<Item = (IVec3, Wobble)> + '_ {
        self.utilities.wobbles.iter().map(|(&p, &w)| (p, w))
    }

    /// The pot at `p`'s wobble, if it is wobbling.
    pub fn pot_wobble(&self, p: IVec3) -> Option<Wobble> {
        self.utilities.wobbles.get(&p).copied()
    }

    /// Cells of the chunk at `cpos` whose wobbling pots its mesh leaves out.
    pub(crate) fn wobbling_pots_in_chunk(&self, cpos: IVec3) -> Vec<IVec3> {
        if self.utilities.wobbles.is_empty() {
            return Vec::new();
        }
        self.utilities.wobbles.keys().filter(|p| super::super::chunk::chunk_of(**p) == cpos).copied().collect()
    }

    /// v1.3 Track 3 (BLD-05b): wobbling pots within `radius` of `at`, for a
    /// LAN client: `[x, y, z, ticks, duration]` (up to 256, as `bells_near`).
    pub fn pot_wobbles_near(&self, at: glam::DVec3, radius: f64) -> Vec<serde_json::Value> {
        self.utilities
            .wobbles
            .iter()
            .filter(|(p, _)| (p.as_dvec3() + glam::DVec3::splat(0.5)).distance_squared(at) <= radius * radius)
            .take(256)
            .map(|(p, w)| serde_json::json!([p.x, p.y, p.z, w.ticks, w.duration]))
            .collect()
    }

    /// v1.3 Track 3 (BLD-05b): applies [`World::pot_wobbles_near`] on a LAN
    /// client, remeshing the chunks whose pots started or stopped wobbling.
    pub fn apply_pot_wobbles(&mut self, list: &serde_json::Value) {
        let Some(list) = list.as_array() else {
            return;
        };
        let mut next = rustc_hash::FxHashMap::default();
        for entry in list.iter().take(256) {
            let Some(a) = entry.as_array() else { continue };
            let i = |k: usize| a.get(k).and_then(serde_json::Value::as_i64).and_then(|v| i32::try_from(v).ok());
            let (Some(x), Some(y), Some(z)) = (i(0), i(1), i(2)) else { continue };
            let ticks =
                a.get(3).and_then(serde_json::Value::as_u64).unwrap_or(0).min(u64::from(WOBBLE_NEGATIVE)) as u32;
            let duration = a
                .get(4)
                .and_then(serde_json::Value::as_u64)
                .filter(|&d| d == u64::from(WOBBLE_POSITIVE) || d == u64::from(WOBBLE_NEGATIVE))
                .unwrap_or(u64::from(WOBBLE_NEGATIVE)) as u32;
            if ticks <= duration {
                next.insert(IVec3::new(x, y, z), Wobble { ticks, duration });
            }
        }
        let changed: Vec<IVec3> = self
            .utilities
            .wobbles
            .keys()
            .filter(|p| !next.contains_key(*p))
            .chain(next.keys().filter(|p| !self.utilities.wobbles.contains_key(*p)))
            .copied()
            .collect();
        self.utilities.wobbles = next;
        for p in changed {
            self.remesh_geometry(p);
        }
    }

    /// Pots with at least one sherd side, for [`sherd_quads`].
    pub fn sherd_pots(&self) -> impl Iterator<Item = (IVec3, crate::world::block::Facing, PotDecorations)> + '_ {
        self.utilities.sherds.iter().filter_map(|(&p, d)| {
            let (facing, ..) = self.get_block(p).and_then(decorated_pot_of)?;
            d.sides.iter().flatten().any(|s| crate::crafting::pot::is_sherd(s.item)).then_some((p, facing, *d))
        })
    }

    /// What the pot at `p` is made of. A pot with no record is one built of
    /// four bricks: every pot of an older save (crafted from bricks, or
    /// generated) and Java's `trial_chambers/decor/undecorated_pot`.
    pub fn pot_decorations(&self, p: IVec3) -> Option<PotDecorations> {
        self.get_block(p).and_then(decorated_pot_of)?;
        Some(self.utilities.sherds.get(&p).copied().unwrap_or_else(PotDecorations::all_brick))
    }

    /// `applyImplicitComponents`: a placed pot takes its item's decorations
    /// (none, `EMPTY`, for a pot item without the component).
    pub fn restore_pot_item(&mut self, p: IVec3, item: &Stack) {
        if self.get_block(p).and_then(decorated_pot_of).is_none()
            || item.item != crate::item::Item::from(super::DECORATED_POT)
        {
            return;
        }
        self.set_pot_decorations(p, PotDecorations::of(item));
    }

    /// Records what the pot at `p` is made of; four bricks need no record.
    pub fn set_pot_decorations(&mut self, p: IVec3, d: PotDecorations) {
        if d == PotDecorations::all_brick() {
            self.utilities.sherds.remove(&p);
        } else {
            self.utilities.sherds.insert(p, d);
        }
    }

    /// The pot's pick-block stack (`getCloneItemStack`).
    pub fn pot_item_at(&self, p: IVec3) -> Option<Stack> {
        self.pot_decorations(p).map(pot_item)
    }

    /// A pot that went from `p` leaves its decorations for the drop that
    /// follows ([`World::pot_drops`]).
    pub(super) fn stash_pot(&mut self, p: IVec3) {
        let d = self.utilities.sherds.remove(&p).unwrap_or_else(PotDecorations::all_brick);
        self.utilities.removed_pots.insert(p, d);
    }

    /// A projectile or /loot can roll before removal, even with a cracked
    /// or dry version of the live state. A live brick pot also wins over
    /// an unclaimed drop from earlier this tick.
    fn pot_loot_decorations(&self, p: IVec3) -> PotDecorations {
        self.pot_decorations(p)
            .or_else(|| self.utilities.removed_pots.get(&p).copied())
            .unwrap_or_else(PotDecorations::all_brick)
    }

    /// `blocks/decorated_pot`: an unbroken pot drops itself with its
    /// decorations; a cracked one its sides, left, back, front and right
    /// (nothing for a pot with none). Consumes any pending removal record.
    pub(crate) fn pot_drops(&mut self, p: IVec3, block: Block) -> Option<Vec<Stack>> {
        let (_, cracked, _) = decorated_pot_of(block)?;
        let d = self.pot_loot_decorations(p);
        self.utilities.removed_pots.remove(&p);
        Some(if cracked { d.shards().collect() } else { vec![pot_item(d)] })
    }

    /// v1.8 Track 1: the pot's decorations as an item, without consuming
    /// the record of a pot just removed.
    pub(crate) fn pot_entity_item(&self, p: IVec3, block: Block) -> Option<Stack> {
        decorated_pot_of(block)?;
        Some(pot_item(self.pot_loot_decorations(p)))
    }

    /// Forgets removal records nobody claimed (a pot broken with drops off).
    pub fn clear_removed_pots(&mut self) {
        self.utilities.removed_pots.clear();
    }

    /// v1.2 Track 5 (BLD-05b): the records of the pots within `radius` of
    /// `at` that aren't four bricks, for a LAN client (Java's
    /// `DecoratedPotBlockEntity.getUpdateTag` sends each pot's `sherds`):
    /// at most [`LAN_POTS`] nearest, as `x,y,z=sides` entries in position
    /// order (so the text only changes when the pots do), joined by `|`.
    pub fn pots_near(&self, at: glam::DVec3, radius: f64) -> String {
        let mut near: Vec<_> = self
            .utilities
            .sherds
            .iter()
            .map(|(&p, d)| ((p.as_dvec3() + 0.5).distance_squared(at), p, d))
            .filter(|(d, ..)| *d <= radius * radius)
            .collect();
        near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        near.truncate(LAN_POTS);
        near.sort_unstable_by_key(|&(_, p, _)| (p.x, p.y, p.z));
        near.iter().map(|(_, p, d)| format!("{},{},{}={}", p.x, p.y, p.z, d.to_field())).collect::<Vec<_>>().join("|")
    }

    /// A LAN client's pot records: replaced by the host's [`World::pots_near`]
    /// (malformed entries are skipped).
    pub fn replace_pots(&mut self, text: &str) {
        self.utilities.sherds.clear();
        for entry in text.split('|') {
            let Some((pos, field)) = entry.split_once('=') else { continue };
            let c: Vec<i32> = pos.split(',').filter_map(|v| v.parse().ok()).collect();
            let (&[x, y, z], Some(d)) = (&c[..], PotDecorations::from_field(field)) else { continue };
            self.utilities.sherds.insert(IVec3::new(x, y, z), d);
        }
    }
}

/// v1.2 Track 5 (BLD-05b): the most pot records one LAN snapshot carries.
pub const LAN_POTS: usize = 128;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;
    use crate::world::{chunk::ChunkData, terrain::Generator};
    use std::sync::Arc;

    /// v1.2 Track 6 (BLD-05b): the wobble turns by 26.3's renderer (the
    /// `NEGATIVE` turn for both styles), lasts its style's duration and
    /// takes the pot out of its chunk mesh meanwhile.
    #[test]
    fn a_pot_wobbles_for_its_styles_duration() {
        let w = |ticks, duration| Wobble { ticks, duration };
        assert_eq!(w(0, WOBBLE_POSITIVE).turn(0.0), 0.0);
        let p: f32 = 2.5 / 10.0;
        let want = (-p * 3.0 * std::f32::consts::PI).sin() * 0.125 * (1.0 - p);
        assert!((w(2, WOBBLE_NEGATIVE).turn(0.5) - want).abs() < 1e-6);
        assert!(w(2, WOBBLE_NEGATIVE).turn(0.5) < 0.0, "it turns clockwise seen from above first");
        // At the end it is back, and past it nothing turns.
        assert!(w(7, WOBBLE_POSITIVE).turn(0.0).abs() < 1e-6);
        assert_eq!(w(8, WOBBLE_POSITIVE).turn(0.0), 0.0);

        let mut world = world();
        let pot = IVec3::new(3, 145, 3);
        world.set_block(pot, super::super::decorated_pot(crate::world::block::Facing::North, false, false));
        let chunk = crate::world::chunk::chunk_of(pot);
        world.wobble_pot(pot, WOBBLE_NEGATIVE);
        assert_eq!(world.wobbling_pots_in_chunk(chunk), [pot]);
        for _ in 0..WOBBLE_NEGATIVE {
            world.tick_pot_wobbles();
        }
        assert_eq!(world.pot_wobble(pot), Some(w(WOBBLE_NEGATIVE, WOBBLE_NEGATIVE)));
        world.tick_pot_wobbles();
        assert_eq!(world.pot_wobble(pot), None);
        assert!(world.wobbling_pots_in_chunk(chunk).is_empty());
        // Only pots wobble.
        world.wobble_pot(pot + IVec3::X, WOBBLE_POSITIVE);
        assert_eq!(world.pot_wobbles().count(), 0);
    }

    fn world() -> World {
        let mut w = World::new_headless(Arc::new(Generator::new(5)), Default::default(), 2);
        for y in w.generator.dimension.chunk_rows() {
            w.insert_chunk(IVec3::new(0, y, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        }
        w
    }

    fn sherd(name: &str) -> Stack {
        Stack::new(Item::from_name(&format!("{name} pottery sherd")).unwrap(), 1)
    }

    fn decorated() -> PotDecorations {
        let mut d = PotDecorations::all_brick();
        d.sides[PotDecorations::BACK] = Some(sherd("angler"));
        d.sides[PotDecorations::FRONT] =
            Some(Stack { name: crate::inventory::StackName::new("Mine").unwrap(), ..sherd("snort") });
        d
    }

    const P: IVec3 = IVec3::new(3, 110, 3);

    #[test]
    fn a_template_replacement_cannot_supply_the_next_pots_loot() {
        use crate::world::block::Facing;
        let mut w = world();
        w.set_tile_drops(true);
        let pot = super::super::decorated_pot(Facing::North, false, false);
        let held = Stack::new(Item::EMERALD, 1);
        for (strict, has_data) in [(false, false), (true, false), (false, true)] {
            w.set_block(P, pot);
            w.set_pot_decorations(P, decorated());
            assert!(w.decorated_pot_insert(P, held));
            assert!(w.place_template_block(P, Block::CHEST, strict, has_data));
            if strict || has_data {
                assert!(w.drops.is_empty());
                assert!(!w.utilities.removed_pots.contains_key(&P));
            } else {
                assert_eq!(w.drops, [(P, held)]);
                w.drops.clear();
            }

            // No intervening tick. A brick pot has no live sherd record.
            assert!(w.place_template_block(P, pot, false, false));
            let plain = pot_item(PotDecorations::all_brick());
            assert_eq!(w.block_entity_item(P, pot), Some(plain));
            assert!(w.destroy_block(P, true));
            assert_eq!(w.drops, [(P, plain)]);
            w.drops.clear();
        }
    }

    #[test]
    fn a_hot_swapped_pot_uses_its_own_sides_even_when_the_shot_rolls_a_cracked_state() {
        use crate::world::block::Facing;
        let mut w = world();
        w.set_tile_drops(true);
        let pot = super::super::decorated_pot(Facing::East, false, false);
        w.set_block(P, pot);
        w.set_pot_decorations(P, decorated());
        assert!(w.destroy_block(P, true));
        assert_eq!(w.drops, [(P, pot_item(decorated()))]);
        w.drops.clear();
        w.set_block(P, pot);
        let mut replacement = PotDecorations::EMPTY;
        replacement.sides[PotDecorations::RIGHT] = Some(sherd("heart"));
        w.set_pot_decorations(P, replacement);
        let wet = super::super::decorated_pot(Facing::West, false, true);
        w.set_block(P, wet);
        assert_eq!(w.pot_decorations(P), Some(replacement));
        assert_eq!(w.block_entity_item(P, wet), Some(pot_item(replacement)));
        assert!(w.decorated_pot_shot(P));
        assert_eq!(w.drops, [(P, sherd("heart"))]);
        assert_eq!(w.get_block(P), Some(Block::WATER));
    }

    #[test]
    fn a_placed_pot_keeps_its_sides_through_save_reload_drops_and_pick() {
        let pot = super::super::decorated_pot(crate::world::block::Facing::North, false, false);
        let mut w = world();
        w.set_block(P, pot);
        w.restore_pot_item(P, &pot_item(decorated()));
        assert_eq!(w.pot_decorations(P), Some(decorated()));
        assert_eq!(w.pot_item_at(P), Some(pot_item(decorated())));
        // Saved with the level's utilities, and a reload keeps them.
        let saved = w.utilities_to_string();
        assert!(saved.contains("|s3,110,3=") || saved.starts_with("s3,110,3="), "{saved}");
        let mut v = world();
        v.set_block(P, pot);
        v.load_utilities(&saved);
        assert_eq!(v.pot_decorations(P), Some(decorated()));
        // The item keeps them in an inventory save too.
        let mut inv = crate::inventory::Inventory::default();
        inv.slots[4] = Some(pot_item(decorated()));
        let inv = crate::inventory::Inventory::deserialize(&inv.serialize()).unwrap();
        assert_eq!(inv.slots[4], Some(pot_item(decorated())));
        // Mined whole, it drops itself with its sides.
        v.tile_drops = true;
        v.set_block(P, Block::AIR);
        assert_eq!(v.block_entity_item(P, pot), Some(pot_item(decorated())));
        v.spill_block(P, pot);
        assert_eq!(v.drops.iter().map(|(_, s)| *s).collect::<Vec<_>>(), vec![pot_item(decorated())]);
        assert!(v.utilities.sherds.is_empty() && v.utilities.removed_pots.is_empty());
    }

    #[test]
    fn a_cracked_pot_breaks_into_its_sides_left_back_front_right() {
        let mut w = world();
        w.tile_drops = true;
        let pot = super::super::decorated_pot(crate::world::block::Facing::East, false, true);
        w.set_block(P, pot);
        w.restore_pot_item(P, &pot_item(decorated()));
        let pickaxe = Stack::new(Item::tool(crate::item::ToolKind::Pickaxe, crate::item::Tier::Stone), 1);
        let cracked = super::super::shattered(pot, Some(pickaxe));
        w.set_block(P, Block::WATER);
        w.spill_with_item(P, cracked, Some(pickaxe));
        let brick = Stack::new(Item::BRICK, 1);
        let d = decorated();
        let want = vec![brick, d.sides[PotDecorations::BACK].unwrap(), d.sides[PotDecorations::FRONT].unwrap(), brick];
        assert_eq!(w.drops.iter().map(|(_, s)| *s).collect::<Vec<_>>(), want);
        // A pot with no record is four bricks (crafted or generated before
        // decorations were kept); a creative pot without the component
        // has no sides and breaks into nothing.
        w.drops.clear();
        w.clear_removed_pots();
        w.set_block(P, pot);
        w.set_block(P, Block::AIR);
        w.spill_with_item(P, cracked, Some(pickaxe));
        assert_eq!(w.drops.iter().map(|(_, s)| *s).collect::<Vec<_>>(), vec![brick; 4]);
        w.drops.clear();
        w.set_block(P, pot);
        w.restore_pot_item(P, &Stack::new(super::super::DECORATED_POT, 1));
        assert_eq!(w.pot_decorations(P), Some(PotDecorations::EMPTY));
        assert_eq!(w.pot_item_at(P), Some(Stack::new(super::super::DECORATED_POT, 1)));
        w.set_block(P, Block::AIR);
        w.spill_with_item(P, cracked, Some(pickaxe));
        assert!(w.drops.is_empty());
    }

    #[test]
    fn sherd_sides_face_where_the_renderer_turns_them() {
        use crate::world::block::Facing;
        let mut d = PotDecorations::all_brick();
        d.sides[PotDecorations::BACK] = Some(sherd("angler"));
        d.sides[PotDecorations::LEFT] = Some(sherd("heart"));
        // Placed looking south: the front faces north, the back south and
        // the left east (the placer's left).
        let quads = sherd_quads(Facing::South, &d);
        assert_eq!(quads.len(), 2, "brick sides draw the pot's own side");
        assert_eq!(quads[0].normal, glam::Vec3::Z);
        assert_eq!(quads[0].layer, crate::world::archaeology::pattern_layer(sherd("angler").item).unwrap());
        assert_eq!(quads[1].normal, glam::Vec3::X);
        for q in &quads {
            let n = (q.corners[1] - q.corners[0]).cross(q.corners[2] - q.corners[0]);
            assert!(n.normalize().abs_diff_eq(q.normal, 1e-5), "counter-clockwise from outside");
            assert!(q.corners.iter().all(|c| c.y >= 0.0 && c.y <= 13.0 / 16.0 + 1e-6));
        }
        let mut w = world();
        w.set_block(P, super::super::decorated_pot(Facing::South, false, false));
        w.restore_pot_item(P, &pot_item(d));
        assert_eq!(w.sherd_pots().collect::<Vec<_>>(), vec![(P, Facing::South, d)]);
        w.restore_pot_item(P, &pot_item(PotDecorations::all_brick()));
        assert_eq!(w.sherd_pots().count(), 0);
    }

    /// v1.2 Track 5 (BLD-05b): a LAN guest gets the sides of the pots near
    /// it, draws them as the host does, and loses a pot's record when the
    /// host's pot is gone or turned to bricks.
    #[test]
    fn a_lan_guest_gets_the_sides_of_nearby_pots() {
        use crate::world::block::Facing;
        let mut host = world();
        let far = P + IVec3::new(20, 0, 0);
        for (p, facing) in [(P, Facing::South), (far, Facing::West)] {
            host.set_block(p, super::super::decorated_pot(facing, false, false));
            host.restore_pot_item(p, &pot_item(decorated()));
        }
        // A brick pot needs no record.
        let brick = P + IVec3::new(1, 0, 0);
        host.set_block(brick, super::super::decorated_pot(Facing::North, false, false));
        host.restore_pot_item(brick, &pot_item(PotDecorations::all_brick()));
        let here = P.as_dvec3();
        let text = host.pots_near(here, 160.0);
        assert_eq!(text.split('|').count(), 2, "{text}");
        assert_eq!(host.pots_near(here + glam::DVec3::X, 160.0), text, "stable while the pots stay");
        assert_eq!(host.pots_near(here, 10.0).split('|').count(), 1, "only within the radius");

        let mut guest = world();
        for (p, facing) in [(P, Facing::South), (far, Facing::West), (brick, Facing::North)] {
            guest.set_block(p, super::super::decorated_pot(facing, false, false));
        }
        assert_eq!(guest.sherd_pots().count(), 0, "a guest knew no sides before");
        guest.replace_pots(&text);
        let mut drawn: Vec<_> = guest.sherd_pots().collect();
        drawn.sort_unstable_by_key(|(p, ..)| p.x);
        assert_eq!(drawn, vec![(P, Facing::South, decorated()), (far, Facing::West, decorated())]);
        assert_eq!(guest.pot_decorations(brick), Some(PotDecorations::all_brick()));
        // The host's far pot is broken: the next text drops it.
        host.set_block(far, Block::AIR);
        host.clear_removed_pots();
        guest.replace_pots(&host.pots_near(here, 160.0));
        assert_eq!(guest.sherd_pots().map(|(p, ..)| p).collect::<Vec<_>>(), vec![P]);
        guest.replace_pots("garbage|1,2=x|");
        assert_eq!(guest.sherd_pots().count(), 0);
    }

    /// v1.3 Track 3 (BLD-05b): decorated pot wobbles sync to LAN guests.
    #[test]
    fn a_lan_guest_gets_nearby_pot_wobbles() {
        use crate::world::block::Facing;
        let mut host = world();
        let far = P + IVec3::new(15, 0, 0);
        host.set_block(P, super::super::decorated_pot(Facing::South, false, false));
        host.set_block(far, super::super::decorated_pot(Facing::North, false, false));
        host.wobble_pot(P, WOBBLE_POSITIVE);
        host.wobble_pot(far, WOBBLE_NEGATIVE);
        host.tick_pot_wobbles();
        let here = P.as_dvec3();
        let near = host.pot_wobbles_near(here, 10.0);
        assert_eq!(near.len(), 1, "only within radius");
        let all = host.pot_wobbles_near(here, 160.0);
        assert_eq!(all.len(), 2);

        let mut guest = world();
        guest.set_block(P, super::super::decorated_pot(Facing::South, false, false));
        guest.set_block(far, super::super::decorated_pot(Facing::North, false, false));
        guest.apply_pot_wobbles(&serde_json::json!(all));
        assert_eq!(guest.pot_wobble(P), Some(Wobble { ticks: 1, duration: WOBBLE_POSITIVE }));
        assert_eq!(guest.pot_wobble(far), Some(Wobble { ticks: 1, duration: WOBBLE_NEGATIVE }));
        guest.apply_pot_wobbles(&serde_json::json!([]));
        assert_eq!(guest.pot_wobble(P), None);
        assert_eq!(guest.pot_wobble(far), None);
    }

    #[test]
    fn the_tooltip_lists_front_left_right_and_back() {
        let mut d = decorated();
        d.sides[PotDecorations::LEFT] = Some(sherd("heart"));
        let lines = tooltip_lines(&pot_item(d));
        assert_eq!(lines, ["", "Mine", "heart pottery sherd", "brick", "angler pottery sherd"]);
        assert!(tooltip_lines(&Stack::new(super::super::DECORATED_POT, 1)).is_empty());
        assert_eq!(PotDecorations::from_field(&d.to_field()), Some(d));
        assert_eq!(PotDecorations::from_field(&PotDecorations::EMPTY.to_field()), Some(PotDecorations::EMPTY));
        assert_eq!(PotDecorations::from_field("-/-/-"), None);
    }
}
