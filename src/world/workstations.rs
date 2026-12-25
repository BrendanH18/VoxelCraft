//! v0.15 Track B block entities and states: banner patterns
//! (`BannerBlockEntity`: patterns and custom name) and lecterns
//! (`LecternBlock`, `LecternBlockEntity`: the book, the open page, the
//! comparator output and the two-tick pulse when a page turns).
//!
//! Lectern states: the four facings at 937..=940 keep their meaning
//! (`has_book=false, powered=false`); the other twelve are state ids
//! 11776..=11787 (`11776 + combo * 4 + facing`, combo 0 book, 1 powered,
//! 2 book and powered), inside Track B's reservation 11776..=12223.
//!
//! Saved in each dimension's `workstations` level property:
//! `b:x,y,z=<name hex>;<payload field or ->` per patterned or named banner
//! and `l:x,y,z=<book stack>;<page>` per lectern holding a book.

use glam::IVec3;
use rustc_hash::FxHashMap;

use super::chunk::{CHUNK_SIZE, ChunkData};

use super::World;
use super::block::{Block, Facing};
use super::colour_blocks::banner;
use crate::content::books;
use crate::inventory::components::{Payload, StackPayload};
use crate::inventory::{Stack, StackName, stack_from_str, stack_to_string};

/// The plain lectern states (`has_book=false, powered=false`).
pub const LECTERN_BASE: u16 = 937;
pub const LECTERN_FIRST: u16 = 11776;
pub const LECTERN_LAST: u16 = LECTERN_FIRST + 11;
const _: () = assert!(LECTERN_FIRST >= 11776 && LECTERN_LAST <= 12223);

/// Texture layers 3859..=3951 are Track B's: the banner pattern masks
/// (two per pattern, top then bottom half of the flag), then the lectern's
/// open book.
pub const TEX: u16 = 3859;
pub const PATTERN_TEX: u16 = TEX;
pub const BOOK_TOP: u16 = PATTERN_TEX + 2 * crate::inventory::components::BANNER_PATTERNS.len() as u16;
pub const TEX_END: u16 = BOOK_TOP + 1;
const _: () = assert!(TEX_END <= 3952);

/// The layer holding half `half` (0 top, 1 bottom) of pattern `p`'s mask.
pub fn pattern_layer(p: crate::inventory::components::BannerPattern, half: u8) -> u16 {
    PATTERN_TEX
        + 2 * crate::inventory::components::BannerPattern::all().position(|q| q == p).unwrap_or(0) as u16
        + u16::from(half)
}

/// Track B's texture layers: white pattern masks (tinted when drawn) and
/// the lectern's open book seen from above. Original art.
pub fn pixel(layer: u16, x: usize, y: usize) -> [u8; 4] {
    use crate::inventory::components::BannerPattern;
    if layer < BOOK_TOP {
        let i = (layer - PATTERN_TEX) as usize;
        let Some(p) = BannerPattern::all().nth(i / 2) else { return [0; 4] };
        let alpha = crate::content::banner_patterns::texel_alpha(p, (i % 2) as u8, x, y, 16);
        return if alpha > 0 { [255, 255, 255, alpha] } else { [0, 0, 0, 0] };
    }
    // The lectern's open book (`BOOK_TOP`) is drawn by the client's
    // `render::material_textures` (v0.18 Track 3).
    [0; 4]
}

/// `LecternBlock`'s `PAGE_CHANGE_IMPULSE_TICKS`.
pub const PAGE_PULSE_TICKS: u64 = 2;

/// A lectern state's facing, `has_book` and `powered`.
pub const fn lectern(id: u16) -> Option<(Facing, bool, bool)> {
    if id >= LECTERN_BASE && id < LECTERN_BASE + 4 {
        return Some((Facing::ALL[(id - LECTERN_BASE) as usize], false, false));
    }
    if id >= LECTERN_FIRST && id <= LECTERN_LAST {
        let i = id - LECTERN_FIRST;
        let combo = i / 4;
        return Some((Facing::ALL[(i % 4) as usize], combo != 1, combo != 0));
    }
    None
}

/// The lectern state with these properties.
pub const fn lectern_state(facing: Facing, has_book: bool, powered: bool) -> Block {
    let f = facing as u16;
    match (has_book, powered) {
        (false, false) => Block(LECTERN_BASE + f),
        (true, false) => Block(LECTERN_FIRST + f),
        (false, true) => Block(LECTERN_FIRST + 4 + f),
        (true, true) => Block(LECTERN_FIRST + 8 + f),
    }
}

/// v1.14 Track 19: whether a book is drawn over `b`: a lectern's or an
/// enchanting table's.
fn draws_book(b: Block) -> bool {
    b == Block::ENCHANTING_TABLE || matches!(lectern(b.0), Some((_, true, _)))
}

pub const fn is_lectern(b: Block) -> bool {
    lectern(b.0).is_some()
}

/// A placed banner's `patterns` and `CustomName`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BannerEntity {
    pub patterns: Option<StackPayload>,
    pub name: StackName,
}

impl BannerEntity {
    fn is_empty(&self) -> bool {
        self.patterns.is_none() && self.name.as_str().is_none()
    }
}

/// A lectern's book and open page.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lectern {
    pub book: Stack,
    pub page: usize,
}

impl Lectern {
    pub fn pages(&self) -> usize {
        books::page_count(&self.book)
    }

    /// `getRedstoneSignal`.
    pub fn signal(&self) -> u8 {
        books::lectern_signal(self.page, self.pages())
    }
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub(in crate::world) banners: FxHashMap<IVec3, BannerEntity>,
    /// Banners removed since the last tick, so the drop that follows the
    /// removal carries their patterns (Java's loot copies them from the
    /// block entity).
    removed: FxHashMap<IVec3, BannerEntity>,
    pub(in crate::world) lecterns: FxHashMap<IVec3, Lectern>,
    /// Legacy unresolved books need the server's levels, after loading.
    pending_books: Vec<IVec3>,
}

/// What a page turn asks of the game: Java's level event 1043.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageTurn(pub IVec3);

impl World {
    /// A placed banner's patterns and name, if it has any.
    pub fn banner_entity(&self, p: IVec3) -> Option<&BannerEntity> {
        self.workstations.banners.get(&p)
    }

    /// `BannerBlockEntity.applyImplicitComponents`: the placed banner takes
    /// the item's patterns (and the ominous banner's other components) and
    /// custom name.
    pub fn restore_banner_item(&mut self, p: IVec3, item: &Stack) {
        let entity =
            BannerEntity { patterns: item.payload.filter(|p| matches!(p.get(), Payload::Banner(_))), name: item.name };
        self.load_banner(p, entity);
    }

    /// A plain banner has no entry, but can replace a patterned one.
    pub(crate) fn load_banner(&mut self, p: IVec3, entity: BannerEntity) {
        if !self.get_block(p).is_some_and(|b| banner::decode(b.0).is_some()) {
            return;
        }
        if entity.is_empty() {
            self.workstations.banners.remove(&p);
        } else {
            self.workstations.banners.insert(p, entity);
        }
    }

    /// The item a banner drops, with what its block entity held (the loot
    /// table's `copy_components`). Consumes the record of a banner just
    /// removed at `p`.
    pub(crate) fn banner_drop(&mut self, p: IVec3, block: Block) -> Option<Stack> {
        let b = banner::decode(block.0)?;
        let mut stack = Stack::new(banner::standing(b.colour, 0), 1);
        if let Some(e) = self.workstations.removed.remove(&p).or_else(|| self.workstations.banners.get(&p).copied()) {
            stack.payload = e.patterns;
            stack.name = e.name;
        }
        Some(stack)
    }

    /// v1.8 Track 1: [`World::banner_drop`] without consuming the record of
    /// a banner just removed: its block entity's components as an item.
    pub(crate) fn banner_entity_item(&self, p: IVec3, block: Block) -> Option<Stack> {
        let b = banner::decode(block.0)?;
        let mut stack = Stack::new(banner::standing(b.colour, 0), 1);
        if let Some(e) = self.workstations.removed.get(&p).or_else(|| self.workstations.banners.get(&p)) {
            stack.payload = e.patterns;
            stack.name = e.name;
        }
        Some(stack)
    }

    /// The banner item a banner at `p` would drop now (pick block, tests).
    pub fn banner_item_at(&self, p: IVec3) -> Option<Stack> {
        let b = banner::decode(self.get_block(p)?.0)?;
        let mut stack = Stack::new(banner::standing(b.colour, 0), 1);
        if let Some(e) = self.workstations.banners.get(&p) {
            stack.payload = e.patterns;
            stack.name = e.name;
        }
        Some(stack)
    }

    /// Keeps the tables in step with a block change: a banner that goes
    /// leaves its entity for the drop that follows; a lectern that goes
    /// drops its book (`LecternBlockEntity.preRemoveSideEffects`).
    pub(super) fn track_workstations(&mut self, p: IVec3, old: Block, new: Block, side_effects: bool) {
        if old == new {
            return;
        }
        if draws_book(new) {
            self.book_lecterns.insert(p);
        } else {
            self.book_lecterns.remove(&p);
        }
        // A wall banner has a different block id even in the same colour.
        // Rotating a standing banner or turning a wall banner keeps its data.
        let banner_id = |b: Block| banner::decode(b.0).map(|b| (b.colour, std::mem::discriminant(&b.mount)));
        let banner_old = banner_id(old);
        let banner_new = banner_id(new);
        if banner_old != banner_new {
            // A command move or replacement must not leave a second copy
            // for the next banner broken at this cell in the same tick.
            if let Some(e) = self.workstations.banners.remove(&p)
                && banner_new.is_none()
                && side_effects
            {
                self.workstations.removed.insert(p, e);
            } else {
                self.workstations.removed.remove(&p);
            }
        }
        if is_lectern(old) && !is_lectern(new) {
            if let Some(l) = self.workstations.lecterns.remove(&p)
                && side_effects
            {
                // `LecternBlockEntity.preRemoveSideEffects`: a plain item
                // entity, which no rule gates (v1.0 R2).
                self.drops.push((p + IVec3::Y, l.book));
            }
        } else if let Some((_, false, _)) = lectern(new.0) {
            self.workstations.lecterns.remove(&p);
        }
    }

    /// Forgets removal records nobody claimed (a banner broken with drops
    /// off).
    pub fn clear_removed_banners(&mut self) {
        self.workstations.removed.clear();
    }

    pub fn lectern_at(&self, p: IVec3) -> Option<&Lectern> {
        self.workstations.lecterns.get(&p)
    }

    pub fn take_loaded_books(&mut self) -> Vec<IVec3> {
        let mut pending = std::mem::take(&mut self.workstations.pending_books);
        // A command may have resolved or removed a book before this tick.
        pending.retain(|p| self.lectern_at(*p).and_then(|l| books::written(&l.book)).is_some_and(|b| !b.resolved));
        pending
    }

    /// LecternBlockEntity.loadAdditional. Loading data, including a
    /// template or /data write, leaves the block's properties alone.
    pub(crate) fn load_lectern(&mut self, pos: IVec3, stack: Option<Stack>, page: i64) {
        let Some(book) = stack else {
            self.workstations.lecterns.remove(&pos);
            return;
        };
        let page = books::clamp_page(page, books::page_count(&book));
        if books::written(&book).is_some_and(|b| !b.resolved) {
            self.workstations.pending_books.push(pos);
        }
        self.workstations.lecterns.insert(pos, Lectern { book, page });
    }

    /// Resolving does not turn the page or issue a redstone pulse.
    pub(crate) fn resolve_lectern(&mut self, pos: IVec3, book: Stack) {
        if let Some(l) = self.workstations.lecterns.get_mut(&pos) {
            l.book = book;
        }
    }

    /// R15d (AUT-04c): every loaded lectern that draws a book, with its
    /// facing, for `LecternRenderer`'s book. v1.1 Track 1: Java's renderer
    /// reads only the block state's `has_book` (`extractRenderState`), so a
    /// `has_book` lectern a command wrote without a book draws one too.
    pub fn lectern_books(&self) -> impl Iterator<Item = (IVec3, Facing)> + '_ {
        self.book_lecterns.iter().filter_map(|&p| {
            let (facing, true, _) = self.get_block(p).and_then(|b| lectern(b.0))? else { return None };
            Some((p, facing))
        })
    }

    /// v1.14 Track 19: every loaded enchanting table, for the book over it.
    pub fn enchanting_tables(&self) -> impl Iterator<Item = IVec3> + '_ {
        self.book_lecterns.iter().copied().filter(|&p| self.get_block(p) == Some(Block::ENCHANTING_TABLE))
    }

    /// v1.1 Track 1: indexes a loaded chunk's `has_book` lecterns (and
    /// since v1.14 Track 19 its enchanting tables).
    pub(super) fn register_book_lecterns(&mut self, cpos: IVec3, data: &ChunkData) {
        let book = draws_book;
        let may_hold = match data {
            ChunkData::Uniform(b) => book(*b),
            // An enchanting table is the only one with an id this small.
            ChunkData::Bytes(b) => b.contains(&(Block::ENCHANTING_TABLE.0 as u8)),
            ChunkData::Paletted { palette, len, .. } => palette[..*len as usize].iter().any(|&b| book(b)),
            ChunkData::Dense(_) => true,
        };
        if !may_hold {
            return;
        }
        let base = cpos * CHUNK_SIZE as i32;
        for y in 0..CHUNK_SIZE {
            for z in 0..CHUNK_SIZE {
                for x in 0..CHUNK_SIZE {
                    if book(data.get(x, y, z)) {
                        self.book_lecterns.insert(base + IVec3::new(x as i32, y as i32, z as i32));
                    }
                }
            }
        }
    }

    /// `LecternBlock.tryPlaceBook`: an empty lectern takes one book (any
    /// `#lectern_books` item). Returns whether it did.
    pub fn place_lectern_book(&mut self, p: IVec3, book: Stack) -> bool {
        let Some((facing, false, _)) = self.get_block(p).and_then(|b| lectern(b.0)) else { return false };
        if !books::lectern_book(book.item) {
            return false;
        }
        self.workstations.lecterns.insert(p, Lectern { book: Stack { count: 1, ..book }, page: 0 });
        // `LecternBlockEntity.setBook`'s `setChanged`, then `resetBookState`:
        // has_book, unpowered, `setBlockAndUpdate` and `updateBelow`.
        self.container_changed(p);
        self.lectern_set_and_update_below(p, lectern_state(facing, true, false));
        true
    }

    /// `LecternMenu` button 3: the book comes out and the lectern resets.
    pub fn take_lectern_book(&mut self, p: IVec3) -> Option<Stack> {
        let l = self.workstations.lecterns.remove(&p)?;
        if let Some((facing, _, _)) = self.get_block(p).and_then(|b| lectern(b.0)) {
            // `onBookItemRemove`: `resetBookState(false)`.
            self.lectern_set_and_update_below(p, lectern_state(facing, false, false));
        }
        Some(l.book)
    }

    /// `LecternBlockEntity.setPage`: clamps to the book; a change pulses the
    /// lectern for two ticks and turns the page audibly. Returns whether
    /// the page changed.
    pub fn set_lectern_page(&mut self, p: IVec3, page: i64) -> bool {
        let Some(l) = self.workstations.lecterns.get_mut(&p) else { return false };
        let page = books::clamp_page(page, l.pages());
        if page == l.page {
            return false;
        }
        l.page = page;
        // `setChanged`, then `signalPageChange`: `changePowered(true)` and
        // the tick that ends the pulse.
        self.container_changed(p);
        if let Some((facing, book, _)) = self.get_block(p).and_then(|b| lectern(b.0)) {
            self.lectern_set_and_update_below(p, lectern_state(facing, book, true));
            self.schedule_redstone(p, PAGE_PULSE_TICKS, 0);
        }
        if self.page_turns.len() < 64 {
            self.page_turns.push(PageTurn(p));
        }
        true
    }

    /// The scheduled end of a page-turn pulse (`LecternBlock.tick`).
    pub(super) fn end_lectern_pulse(&mut self, p: IVec3) -> bool {
        let Some((facing, book, true)) = self.get_block(p).and_then(|b| lectern(b.0)) else { return false };
        // `changePowered(false)`.
        self.lectern_set_and_update_below(p, lectern_state(facing, book, false));
        true
    }

    /// `level.setBlockAndUpdate` then `LecternBlock.updateBelow`.
    fn lectern_set_and_update_below(&mut self, p: IVec3, state: Block) {
        self.set_block_flags(p, state, super::redstone_order::flags::UPDATE_ALL);
        self.update_neighbors_at(p - IVec3::Y);
    }

    /// `getAnalogOutputSignal`.
    pub fn lectern_comparator(&self, p: IVec3) -> Option<u8> {
        let (_, book, _) = lectern(self.get_block(p)?.0)?;
        Some(if book { self.workstations.lecterns.get(&p).map_or(0, Lectern::signal) } else { 0 })
    }

    /// `LecternBlock.getSignal` / `getDirectSignal`: a pulsing lectern
    /// weakly powers every side and strongly powers the block below.
    pub(super) fn lectern_signal(b: Block, direction: IVec3, strong: bool) -> Option<u8> {
        let (_, _, powered) = lectern(b.0)?;
        Some(if powered && (!strong || direction == IVec3::NEG_Y) { 15 } else { 0 })
    }

    pub fn workstations_to_string(&self) -> String {
        self.workstations_where(|_| true, true)
    }

    /// The entries within `radius` of `at`, for a LAN client.
    pub fn workstations_near(&self, at: glam::DVec3, radius: f64) -> String {
        self.workstations_where(
            |p| (p.as_dvec3() + glam::DVec3::splat(0.5)).distance_squared(at) <= radius * radius,
            true,
        )
    }

    /// A remote client renders lectern books from block states. Only
    /// readers need text, sent separately one page at a time.
    pub fn banners_near(&self, at: glam::DVec3, radius: f64) -> String {
        self.workstations_where(
            |p| (p.as_dvec3() + glam::DVec3::splat(0.5)).distance_squared(at) <= radius * radius,
            false,
        )
    }

    fn workstations_where(&self, keep: impl Fn(&IVec3) -> bool, include_lecterns: bool) -> String {
        let pos = |p: &IVec3| format!("{},{},{}", p.x, p.y, p.z);
        let mut out: Vec<String> = self
            .workstations
            .banners
            .iter()
            .filter(|(p, _)| keep(p))
            .map(|(p, e)| {
                let name = e.name.to_hex();
                format!("b:{}={name};{}", pos(p), e.patterns.map_or("-", |f| f.field()))
            })
            .collect();
        if include_lecterns {
            out.extend(
                self.workstations
                    .lecterns
                    .iter()
                    .filter(|(p, _)| keep(p))
                    .map(|(p, l)| format!("l:{}={};{}", pos(p), stack_to_string(Some(l.book)), l.page)),
            );
        }
        out.sort();
        out.join("|")
    }

    /// Restores [`World::workstations_to_string`]; malformed entries are
    /// skipped.
    pub fn load_workstations(&mut self, text: &str) {
        for entry in text.split('|').filter(|e| !e.is_empty()) {
            let Some((head, body)) = entry.split_once('=') else { continue };
            let Some((tag, at)) = head.split_once(':') else { continue };
            let c: Vec<i32> = at.split(',').filter_map(|v| v.parse().ok()).collect();
            let &[x, y, z] = &c[..] else { continue };
            let p = IVec3::new(x, y, z);
            let Some((a, b)) = body.split_once(';') else { continue };
            match tag {
                "b" => {
                    let Some(name) = StackName::from_hex(a) else { continue };
                    let patterns = match b {
                        "-" => None,
                        f => match Payload::from_field(f) {
                            Some(p) => p,
                            None => continue,
                        },
                    };
                    let e = BannerEntity { patterns, name };
                    if !e.is_empty() {
                        self.workstations.banners.insert(p, e);
                    }
                }
                "l" => {
                    let (Some(Some(book)), Ok(page)) = (stack_from_str(a), b.parse::<i64>()) else { continue };
                    self.load_lectern(p, Some(book), page);
                }
                _ => {}
            }
        }
    }

    /// A LAN client: replaces its entities with the host's.
    pub fn replace_workstations(&mut self, text: &str) {
        self.workstations.banners.clear();
        self.workstations.lecterns.clear();
        self.load_workstations(text);
        self.workstations.pending_books.clear();
    }
}

#[cfg(test)]
mod tests;
