//! v1.14 Track 19: what a minecart shows: how it lies on its rails
//! (`AbstractMinecartRenderer.oldExtractState`), the block set in it, its
//! own or one a command gave it (`DisplayState`, `DisplayOffset`), and what
//! of these a guest is sent.

use glam::{DVec3, IVec3};

use super::{CartKind, Minecart, rail_cell, rail_point};
use crate::world::World;
use crate::world::block::{Block, Facing};

/// Where a cart stands on its rail between two ticks, and the points of the
/// track 0.3 blocks ahead of it and behind (`HALF_LENGTH`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RailPose {
    pub at: DVec3,
    pub front: DVec3,
    pub back: DVec3,
}

/// A minecart's block set by a command, kept while it isn't its kind's own
/// (`AbstractMinecart.setCustomDisplayBlockState`, `setDisplayOffset`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Display {
    pub block: Option<Block>,
    /// Sixteenths of a block up from the cart's floor.
    pub offset: Option<i32>,
}

/// `OldMinecartBehavior.getPosOffs`: the point of the track `along` blocks
/// on from `pos`, following a slope into the next cell.
fn rail_point_along(world: &World, pos: DVec3, along: f64) -> Option<DVec3> {
    let (cell, block) = rail_cell(world, pos)?;
    let (e0, e1) = block.rail_shape()?.exits();
    let (dx, dz) = (f64::from(e1.x - e0.x), f64::from(e1.z - e0.z));
    let length = dx.hypot(dz);
    let slope = e0.y != 0 || e1.y != 0;
    let mut to = DVec3::new(
        pos.x + dx / length * along,
        f64::from(cell.y) + if slope { 1.0 } else { 0.0 },
        pos.z + dz / length * along,
    );
    let gone = IVec3::new(to.x.floor() as i32 - cell.x, 0, to.z.floor() as i32 - cell.z);
    if let Some(e) = [e0, e1].into_iter().find(|e| e.y != 0 && e.x == gone.x && e.z == gone.z) {
        to.y += f64::from(e.y);
    }
    rail_point(world, to)
}

impl Minecart {
    /// Works out how it lies on its rail `alpha` of the way through the
    /// tick, for [`crate::entity::model`] to draw it by.
    pub(in crate::entity) fn pose_on_rail(&mut self, world: &World, alpha: f64) {
        self.rail = None;
        if !self.kind.is_minecart() {
            return;
        }
        let pos = self.previous_pos.lerp(self.pos, alpha);
        self.rail = rail_point(world, pos).map(|at| RailPose {
            at,
            front: rail_point_along(world, pos, 0.3).unwrap_or(at),
            back: rail_point_along(world, pos, -0.3).unwrap_or(at),
        });
    }

    /// `getDefaultDisplayBlockState` and `getDefaultDisplayOffset` of its
    /// kind; the plain cart shows nothing.
    fn own_display(&self) -> (Option<Block>, i32) {
        match self.kind {
            CartKind::Chest => (Some(Block::CHEST.with_facing(Facing::North)), 8),
            CartKind::Hopper => (Some(crate::world::redstone_blocks::HOPPER), 1),
            CartKind::Tnt => (Some(Block::TNT), 6),
            CartKind::CommandBlock => (Some(crate::world::command_block::IMPULSE), 6),
            CartKind::Spawner => (Some(Block::SPAWNER), 6),
            CartKind::Furnace => {
                let block = if self.has_fuel() { Block::LIT_FURNACE } else { Block::FURNACE };
                (Some(block.with_facing(Facing::North)), 6)
            }
            CartKind::Rideable | CartKind::Boat { .. } | CartKind::Cushion { .. } => (None, 6),
        }
    }

    /// `getDisplayBlockState` and `getDisplayOffset`: the block it shows, if
    /// any, and how far up, in sixteenths.
    pub fn shown_block(&self) -> (Option<Block>, i32) {
        let (block, offset) = self.own_display();
        let block = self.display.block.or(block).filter(|&b| b != Block::AIR);
        (block, self.display.offset.unwrap_or(offset))
    }

    /// `DisplayState` and `DisplayOffset`: a block of a command's, or none
    /// for its kind's own, and its offset (its kind's own is forgotten).
    pub fn set_display(&mut self, block: Option<Block>, offset: Option<i32>) {
        if self.kind.is_minecart() {
            let own = self.own_display().1;
            self.display = Display { block, offset: offset.filter(|&o| o != own) };
        }
    }

    /// The display as text, `None` while it is its kind's own: the block or
    /// `-`, then the offset or `-`.
    fn display_text(&self) -> Option<String> {
        let Display { block, offset } = self.display;
        if block.is_none() && offset.is_none() {
            return None;
        }
        let block = block.map_or("-".into(), crate::mods::content::saved::block_text);
        Some(format!("{block}:{}", offset.map_or("-".into(), |o| o.to_string())))
    }

    fn read_display(&mut self, text: &str) {
        let Some((block, offset)) = text.rsplit_once(':') else { return };
        self.set_display(crate::mods::content::saved::block_from_text(block), offset.parse().ok());
    }

    /// The display as a tagged field at the end of the saved record, written
    /// only for a cart that has one.
    pub(super) fn display_field(&self) -> String {
        self.display_text().map_or(String::new(), |t| format!(",dd={t}"))
    }

    pub(super) fn load_display(&mut self, field: Option<&str>) {
        if let Some(text) = field {
            self.read_display(text);
        }
    }

    /// What a guest draws a minecart by, besides its record: the block a
    /// command set in it.
    pub(super) fn write_display(&self, row: &mut serde_json::Value) {
        if let Some(text) = self.display_text() {
            row["display"] = text.into();
        }
    }

    pub(super) fn apply_display(&mut self, row: &serde_json::Value) {
        self.display = Display::default();
        if let Some(text) = row["display"].as_str() {
            self.read_display(text);
        }
    }
}

/// Splits a [`Minecart::display_field`] off the end of a record's fields.
pub(super) fn take_display_field<'a>(fields: &mut Vec<&'a str>) -> Option<&'a str> {
    let text = fields.last()?.strip_prefix("dd=")?;
    fields.pop();
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::Entities;

    fn cart(kind: CartKind) -> Minecart {
        Minecart::new(7, kind, DVec3::new(4.5, 140.0, 8.5))
    }

    /// A cart no command touched is written as it always was, and an old
    /// record reads back with its kind's own block.
    #[test]
    fn only_a_command_s_block_is_saved() {
        for kind in [CartKind::Rideable, CartKind::Chest, CartKind::Tnt, CartKind::CommandBlock, CartKind::Furnace] {
            let plain = cart(kind);
            assert!(!plain.serialize().contains("dd="), "{kind:?}");
            let mut set = cart(kind);
            set.portal_cooldown = 12;
            set.set_display(Some(Block::LIT_FURNACE.with_facing(Facing::East)), Some(-3));
            let text = set.serialize();
            assert!(!set.serialize_for_lan().contains("dd="), "a guest has it beside the record");
            let mut e = Entities::new(1);
            e.load_minecarts(&text);
            let back = &e.minecarts[0];
            assert_eq!((back.display, back.portal_cooldown), (set.display, 12), "{kind:?}");
            assert_eq!(e.minecarts_to_string(), text);
            assert_eq!(back.shown_block(), (Some(Block::LIT_FURNACE.with_facing(Facing::East)), -3));
        }
        // Its kind's own offset isn't kept: `getDisplayOffset` gives it.
        let mut chest = cart(CartKind::Chest);
        chest.set_display(None, Some(8));
        assert_eq!(chest.display, Display::default());
        // A command's air hides it.
        chest.set_display(Some(Block::AIR), None);
        assert_eq!(chest.shown_block(), (None, 8));
        // A boat shows none.
        let mut boat = cart(CartKind::Boat { wood: 0, chest: false });
        boat.set_display(Some(Block::STONE), Some(2));
        assert_eq!(boat.display, Display::default());
    }

    /// A guest's row carries the block and a hit's rocking, and an update
    /// without them takes both away.
    #[test]
    fn a_guest_is_sent_the_block_and_the_rocking() {
        let mut host = cart(CartKind::Rideable);
        let mut row = serde_json::json!({});
        host.write_boat_look(&mut row);
        assert_eq!(row, serde_json::json!({}), "nothing more for a plain one");
        host.set_display(Some(Block::GLOWSTONE), Some(9));
        (host.hurt_time, host.hurt_back, host.damage) = (10, true, 50.0);
        host.write_boat_look(&mut row);
        let mut guest = Minecart::deserialize(&host.serialize_for_lan()).unwrap();
        guest.apply_boat_look(&row);
        assert_eq!(guest.shown_block(), (Some(Block::GLOWSTONE), 9));
        assert_eq!((guest.hurt_time, guest.hurt_back, guest.damage), (10, true, 50.0));
        guest.apply_boat_look(&serde_json::json!({}));
        assert_eq!((guest.shown_block().0, guest.hurt_time), (None, 0));
        // What isn't a display is left alone.
        guest.apply_boat_look(&serde_json::json!({"display": "nonsense"}));
        guest.apply_boat_look(&serde_json::json!({"display": "65535:x"}));
        assert_eq!(guest.shown_block().0, None);
    }

    /// Second review: `VehicleEntity.hurtServer` rocks a cart a cactus
    /// pricks, twice a tick, so each tick leaves it leaning the same way.
    #[test]
    fn a_cactus_rocks_a_cart() {
        use crate::world::{World, chunk::ChunkData, terrain::Generator};
        use std::sync::Arc;
        let mut w = World::new_headless(Arc::new(Generator::new(3)), Default::default(), 2);
        w.insert_chunk(glam::IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)), false);
        let cell = glam::IVec3::new(4, 140, 8);
        w.set_block(cell - glam::IVec3::Y, Block::STONE);
        w.set_block(cell + glam::IVec3::new(1, -1, 0), Block::SAND);
        w.set_block(cell + glam::IVec3::X, Block::CACTUS);
        let mut e = Entities::new(1);
        // 0.98 wide, a hair into the cactus.
        e.minecarts.push(Minecart::new(7, CartKind::Rideable, DVec3::new(4.58, 140.0, 8.5)));
        e.tick_minecarts(&mut w, &[]);
        let c = &e.minecarts[0];
        assert_eq!((c.damage, c.hurt_time, c.hurt_back), (20.0, 10, false));
    }
}
