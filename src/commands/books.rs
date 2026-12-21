//! WrittenBookContent.resolveForItem. Only the authority can see the
//! reader, command storage, scoreboard and all the loaded levels together.

use glam::{DVec3, IVec3};

use super::text::item::{self, Failure, Live, Resolver};
use super::{SERVER_CALLER, Server, Source};
use crate::agent::PermissionLevel;
use crate::content::books;
use crate::inventory::components::{MAX_FIELD, Payload, WRITTEN_PAGE_LENGTH, java_json_len};
use crate::inventory::{HOTBAR_SLOTS, OFFHAND, Stack};
use crate::nbt::{Compound, Tag};
use crate::world::World;
use crate::world::terrain::Dimension;

/// The book and page stored by a lectern. The block's has_book
/// property remains independent of these fields, as in Java.
pub(super) struct Lecterns;

impl super::block_nbt::BlockEntityNbt for Lecterns {
    fn id(&self, world: &World, pos: IVec3) -> Option<&'static str> {
        crate::world::workstations::lectern(world.get_block(pos)?.0).map(|_| "minecraft:lectern")
    }

    fn save(&self, world: &World, pos: IVec3) -> Compound {
        let mut data = Compound::new();
        if let Some(l) = world.lectern_at(pos) {
            data.put("Book", Tag::Compound(super::entity_nbt::stack_tag(&l.book)));
            data.put("Page", Tag::Int(l.page as i32));
        }
        data
    }

    fn load(&self, world: &mut World, pos: IVec3, data: &Compound) {
        let stack = data.compound("Book").and_then(super::entity_nbt::stack_from_tag);
        world.load_lectern(pos, stack, data.int("Page").unwrap_or(0).into());
        world.container_changed(pos);
    }
}

impl Server<'_> {
    /// ServerPlayer.openItemGui uses the player that actually opened the
    /// book, including their own selector permission and dimension.
    pub fn resolve_held_book(&mut self, player: usize, level: PermissionLevel, slot: usize) {
        if slot >= HOTBAR_SLOTS && slot != OFFHAND {
            return;
        }
        let Some(stack) = self.players.get(player).and_then(|p| p.session.inventory.get(slot)) else { return };
        let source = self.source(player, level);
        if let Some(book) = self.resolve_book(stack, source) {
            *self.players[player].session.inventory.slot_mut(slot) = Some(book);
        }
    }

    /// LecternBlock.placeBook calls the one-argument setBook. As on
    /// load, the source is the block centre, with no entity bound to @s.
    pub fn resolve_lectern_book(&mut self, dimension: Dimension, pos: IVec3) {
        let Some(l) = self.level_of(dimension) else { return };
        let Some(lectern) = self.levels[l].world.lectern_at(pos) else { return };
        let source = Source {
            entity: None,
            pos: pos.as_dvec3() + DVec3::splat(0.5),
            rotation: [0.0; 2],
            eyes: false,
            dimension,
            caller: SERVER_CALLER,
            level: PermissionLevel::Gamemasters,
        };
        if let Some(book) = self.resolve_book(lectern.book, source) {
            self.levels[l].world.resolve_lectern(pos, book);
        }
    }

    fn resolve_book(&mut self, mut stack: Stack, source: Source) -> Option<Stack> {
        let original = books::written(&stack).filter(|book| !book.resolved)?;
        let mut resolver = Resolver::new(Live::new(self, source));
        let mut book = original.clone();
        book.resolved = true;
        let mut bytes = 0usize;
        let mut oversized = false;
        for page in &mut book.pages {
            // Also handle components from older saves, which did not go
            // through the command parser when they were loaded.
            if let Some(value) = crate::text::line_component(page).and_then(|v| item::component(v).ok()) {
                match resolver.resolve(value) {
                    Ok(value) => *page = books::store_page(value),
                    Err(Failure::Syntax) => {} // Keep this page and continue.
                    Err(Failure::TooLarge) => {
                        oversized = true;
                        break;
                    }
                }
            }
            bytes = bytes.saturating_add(page.len());
            if bytes > MAX_FIELD || java_json_len(page) > WRITTEN_PAGE_LENGTH {
                oversized = true;
                break;
            }
        }
        // An overlong page abandons *every* rewritten page. Even this
        // outcome sets resolved, so a later reader cannot try again.
        let resolved = if oversized { None } else { Payload::WrittenBook(book).intern_with_limit(MAX_FIELD) };
        stack.payload = Some(resolved.or_else(|| {
            // Old player saves may already contain a larger field. Even
            // then the original with just the resolved bit must survive.
            let mut fallback = original.clone();
            fallback.resolved = true;
            Payload::WrittenBook(fallback).intern()
        })?);
        Some(stack)
    }
}
