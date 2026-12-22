//! Right-clicks on the v0.12 wood blocks, shared by every input path:
//! signs (Java 26.3 `SignBlock.useItemOn`/`useWithoutItem` with dyes, ink
//! sacs and glow ink sacs), shelves (`ShelfBlock.useItemOn`) and chiseled
//! bookshelves (`ChiseledBookShelfBlock`). Editing a sign's text is the
//! adapter's screen; it reports back through [`PlayerSession::edit_sign`].
use super::PlayerSession;
use super::interact::Used;
use crate::entity::PlayerId;
use crate::inventory::{HOTBAR_SLOTS, Stack};
use crate::item::Item;
use crate::text::ClickEvent;
use crate::world::World;
use crate::world::terrain::Dimension;
use crate::world::wood::entities::SignComponent;
use crate::world::wood::{bookshelf, shelves, signs};
use glam::IVec3;
use std::sync::Arc;

/// A request made only by a successful server-side block use. The four
/// references identify the actual roots that were clicked. A replacement
/// sign at the same position cannot substitute its own commands.
pub(crate) struct SignClick {
    player: PlayerId,
    pub dimension: Dimension,
    pub pos: IVec3,
    front: bool,
    pub enabled: bool,
    pub actions: [Option<Arc<SignComponent>>; 4],
}

pub(super) fn sign_applicator(item: Item) -> bool {
    matches!(item, Item::HONEYCOMB | Item::INK_SAC | Item::GLOW_INK_SAC) || item.dye_color().is_some()
}

impl PlayerSession {
    /// The use chain's step for signs, shelves and chiseled bookshelves;
    /// `None` passes the click on (to placing the held item).
    pub(super) fn use_wood_block(&mut self, slot: usize, world: &mut World, sneaking: bool) -> Option<Used> {
        let hit = self.block_hit(world)?;
        let (pos, face, point) = (hit.cell, hit.normal, hit.point);
        let block = world.get_block(pos)?;
        let held = self.inventory.get(slot);
        // Sneaking with an item skips block use (`ServerPlayerGameMode.useItemOn`).
        if sneaking && held.is_some() {
            return None;
        }
        let creative = self.mode.is_creative();
        if let Some(sign) = signs::sign(block) {
            if sneaking && self.inventory.offhand.is_some() {
                return None;
            }
            return self.use_sign(slot, world, pos, face, sign);
        }
        if shelves::shelf(block).is_some() {
            if !self.mode.can_build() {
                return None;
            }
            let hotbar = &mut self.inventory.slots[..HOTBAR_SLOTS];
            let used = world.use_shelf(pos, face, point, hotbar, slot, creative)?;
            return Some(Used::Shelf { cell: pos, used });
        }
        if bookshelf::slots(block).is_some() {
            if !self.mode.can_build() {
                return None;
            }
            let (used, book) = world.use_bookshelf(pos, face, point, held)?;
            // `consumeAndReturn(1)`: creative players keep their book.
            if matches!(used, crate::world::wood::ShelfUse::BookIn { .. }) && !creative {
                self.inventory.take_one(slot);
            }
            // `removeBook`: into the inventory, or dropped at the player.
            if let Some(book) = book {
                let left = self.inventory.add_stack(book);
                if left > 0 {
                    let feet = self.player.pos.floor().as_ivec3();
                    world.drops.push((feet, Stack { count: left, ..book }));
                }
            }
            return Some(Used::Shelf { cell: pos, used });
        }
        None
    }

    fn use_sign(&mut self, slot: usize, world: &mut World, pos: IVec3, face: IVec3, sign: signs::Sign) -> Option<Used> {
        let held = self.inventory.get(slot).map(|s| s.item);
        let front = sign.faces_front(pos, self.player.pos);
        let (_, entity) = world.sign_at(pos)?;
        let waxed = entity.waxed;
        let side = entity.side(front);
        let actions = std::array::from_fn(|i| side.action(i).cloned());
        // A hanging sign item aimed under a hanging sign (or off a wall
        // hanging sign's faces) places another one below it, unless the
        // side is waxed and has a run_command root.
        if held.and_then(Item::places).and_then(signs::sign).is_some_and(|s| s.hanging())
            && !(waxed && actions.iter().flatten().any(|a| matches!(a.event(), Some(ClickEvent::RunCommand(_)))))
        {
            match sign.mount {
                signs::Mount::Hanging { .. } if face == IVec3::NEG_Y => return None,
                signs::Mount::WallHanging { facing }
                    if !(face.x != 0 && facing.along_x() || face.z != 0 && !facing.along_x()) =>
                {
                    return None;
                }
                _ => {}
            }
        }
        // SignBlock.useWithoutItem and a successful SignApplicator both
        // execute click actions, including when the sign is waxed.
        let actionable = actions.iter().any(Option::is_some);
        if actionable {
            self.sign_click = Some(Box::new(SignClick {
                player: self.id,
                dimension: world.generator.dimension,
                pos,
                front,
                enabled: entity.allow_op_features(),
                actions,
            }));
        }
        let has_message = side.has_message();
        let may_change = self.mode.can_build() && !waxed && !world.other_sign_editor(self.id, pos);
        if may_change && held == Some(Item::HONEYCOMB) && world.wax_sign(pos) {
            if !self.mode.is_creative() {
                self.inventory.take_one(slot);
            }
            return Some(Used::Waxed { cell: pos });
        }
        if let Some(item) = held.filter(|&i| sign_applicator(i))
            && may_change
            && has_message
        {
            let changed = world.update_sign(pos, front, |t| match item {
                Item::INK_SAC => t.glowing = false,
                Item::GLOW_INK_SAC => t.glowing = true,
                _ => t.color = item.dye_color().unwrap_or(t.color),
            });
            if changed {
                if !self.mode.is_creative() {
                    self.inventory.take_one(slot);
                }
                return Some(Used::SignInked { cell: pos, item });
            }
        }
        if waxed || actionable {
            return Some(Used::SignUsed { cell: pos, waxed, hanging: sign.hanging() });
        }
        if may_change && world.begin_sign_edit(self.id, pos, front) {
            return Some(Used::EditSign { cell: pos, front });
        }
        None
    }

    pub fn has_sign_click(&self) -> bool {
        self.sign_click.is_some()
    }

    /// Consume even a rejected request. Recheck the live level, player,
    /// target, facing and authored actions before lending a command source.
    pub(crate) fn take_sign_click(&mut self, world: Option<&World>) -> Option<Box<SignClick>> {
        let click = self.sign_click.take()?;
        let world = world?;
        if click.player != self.id
            || click.dimension != world.generator.dimension
            || !self.mode.can_interact()
            || self.vitals.is_dead()
            || self.sleeping.is_some()
            || self.player.hands_busy
            || !self.player.pos.is_finite()
            || !self.player.yaw.is_finite()
            || !self.player.pitch.is_finite()
            || !world.border.contains_block(click.pos)
            || self.block_target(world)?.0 != click.pos
        {
            return None;
        }
        let (sign, entity) = world.sign_at(click.pos)?;
        let side = entity.side(click.front);
        let unchanged = click.actions.iter().enumerate().all(|(i, action)| match (action, side.action(i)) {
            (Some(old), Some(live)) => Arc::ptr_eq(old, live),
            (None, None) => true,
            _ => false,
        });
        (unchanged
            && entity.allow_op_features() == click.enabled
            && sign.faces_front(click.pos, self.player.pos) == click.front)
            .then_some(click)
    }

    pub fn can_keep_editing_sign(&self, pos: IVec3) -> bool {
        self.mode.can_build() && !self.vitals.is_dead() && self.sleeping.is_none() && self.can_keep_using_block(pos)
    }

    /// Open a locally requested editor (including the scripted screen).
    /// Network updates have no route here.
    pub fn open_sign_for_edit(&self, world: &mut World, pos: IVec3, front: bool) -> bool {
        self.can_keep_editing_sign(pos)
            && world.border.contains_block(pos)
            && world.begin_sign_edit(self.id, pos, front)
    }

    /// The local CLI has no screen. Its explicit-side action opens and
    /// submits in one step. A network update must already have an editor.
    pub(crate) fn write_sign(
        &mut self,
        world: &mut World,
        pos: IVec3,
        front: bool,
        lines: [String; 4],
    ) -> Result<(), &'static str> {
        if !self.open_sign_for_edit(world, pos, front) {
            return Err("player cannot edit that sign now");
        }
        self.edit_sign(world, pos, front, lines)
    }

    /// The edit screen's result (Java's `ServerboundSignUpdatePacket`):
    /// the player must still be able to build and be within reach.
    pub fn edit_sign(
        &mut self,
        world: &mut World,
        pos: IVec3,
        front: bool,
        lines: [String; 4],
    ) -> Result<(), &'static str> {
        if !world.end_sign_edit(self.id, pos, front) {
            return Err("that sign isn't open for editing");
        }
        if !self.can_keep_editing_sign(pos) || !world.border.contains_block(pos) {
            return Err("player cannot edit signs now");
        }
        world.set_sign_text(pos, front, lines)
    }
}
