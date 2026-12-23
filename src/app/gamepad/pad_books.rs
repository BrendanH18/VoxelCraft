//! v1.0 second gap round R15 (AUT-04c): books and lecterns on the
//! controller. Java 26.3 has no controller screens; these follow its
//! `LecternScreen`, `BookViewScreen` and `BookEditScreen` with the sign
//! editor's on-screen keyboard: a seat reads a lectern's book (turning its
//! page for everyone, as `LecternMenu.clickMenuButton` does) and takes it,
//! reads a written book, and writes and signs a book and quill.

use glam::IVec3;

use super::super::Game;
use super::super::pad_menu::{Action, Menu, Nav, keyboard, pad_keyboard_ui};
use crate::render::ui::{Ui, WHITE};
use voxelcraft::content::books;
use voxelcraft::env_cues::Cue;
use voxelcraft::inventory::components::{WRITABLE_MAX_PAGES, WRITABLE_PAGE_LENGTH};

/// A seat's book menu at `lectern`, or held in `slot`.
pub(in super::super) fn book_menu(lectern: Option<IVec3>, slot: usize, page: usize, write: bool) -> Menu {
    Menu::Book { lectern, slot, page, key: (0, 0), shift: false, write, signing: false }
}

/// One press on a book menu: LB/RB (or left and right while reading) turn
/// pages, A takes a lectern's book; writing types on the keyboard, Start
/// opens the signing page (and there signs and closes), and B is Done, or
/// on the signing page goes back (`BookSignScreen`'s Cancel).
pub(in super::super) fn press(menu: &mut Menu, nav: Nav) -> Action {
    let Menu::Book { lectern, key, shift, write, signing, .. } = menu else { return Action::None };
    if !*write {
        return match nav {
            Nav::Left | Nav::Lb => Action::Page(false),
            Nav::Right | Nav::Rb => Action::Page(true),
            Nav::A if lectern.is_some() => Action::Take,
            Nav::B | Nav::Start => Action::Close,
            _ => Action::None,
        };
    }
    match nav {
        Nav::Lb if !*signing => Action::Page(false),
        Nav::Rb if !*signing => Action::Page(true),
        Nav::Start => Action::Sign,
        Nav::B if *signing => {
            *signing = false;
            Action::None
        }
        _ => keyboard(nav, key, shift),
    }
}

/// `MultiLineEditBox`'s limits: 1024 characters and 14 lines a page.
fn fits(page: &str) -> bool {
    page.encode_utf16().count() <= WRITABLE_PAGE_LENGTH
        && books::wrap(page, books::PAGE_WIDTH, Ui::text_width).len() <= books::PAGE_LINES
}

impl Game {
    /// `LecternBlock.openScreen` for controller seat `seat`.
    pub(super) fn pad_open_lectern(&mut self, seat: usize, pos: IVec3) {
        let Some(l) = self.world.lectern_at(pos) else { return };
        let page = l.page;
        self.pads.seats[seat].open(book_menu(Some(pos), 0, page, false));
    }

    /// `Player.openItemGui` for controller seat `seat`'s book in `slot`.
    pub(super) fn pad_open_book(&mut self, seat: usize, slot: usize) {
        let name = self.pads.seats[seat].name.clone();
        let Some(stack) = self.pad_book_stack(&name, slot) else { return };
        let write = stack.item == books::WRITABLE_BOOK;
        if !write && stack.item != books::WRITTEN_BOOK {
            return;
        }
        let mut pages = if write { books::writable_pages(&stack).to_vec() } else { Vec::new() };
        if write && pages.is_empty() {
            pages.push(String::new());
        }
        let s = &mut self.pads.seats[seat];
        s.book_pages = pages;
        s.book_title.clear();
        s.open(book_menu(None, slot, 0, write));
    }

    fn pad_book_stack(&self, name: &str, slot: usize) -> Option<crate::inventory::Stack> {
        let inventory = &self.agents.players.get(name)?.agent.session.inventory;
        if slot == voxelcraft::session::books::OFFHAND_SLOT {
            inventory.offhand
        } else {
            inventory.slots.get(slot).copied().flatten()
        }
    }

    /// The pages a seat's book menu shows.
    pub(super) fn pad_book_pages(&self, seat: usize, menu: Menu) -> &[String] {
        let Menu::Book { lectern, slot, write, .. } = menu else { return &[] };
        if write {
            return &self.pads.seats[seat].book_pages;
        }
        match lectern {
            Some(pos) => self.world.lectern_at(pos).map(|l| books::page_slice(&l.book)).unwrap_or_default(),
            None => {
                let name = &self.pads.seats[seat].name;
                self.pad_book_stack(name, slot).map(|s| books::page_slice(&s)).unwrap_or_default()
            }
        }
    }

    /// Whether a seat's book menu has lost its book (the lectern emptied or
    /// out of reach, the held book gone).
    pub(super) fn pad_book_gone(&self, seat: usize, menu: Menu) -> bool {
        let Menu::Book { lectern, slot, write, .. } = menu else { return false };
        let name = &self.pads.seats[seat].name;
        let Some(bot) = self.agents.players.get(name) else { return true };
        if bot.agent.session.vitals.is_dead() {
            return true;
        }
        match lectern {
            Some(pos) => self.world.lectern_at(pos).is_none() || !bot.agent.session.can_keep_using_block(pos),
            None => {
                let wanted = if write { books::WRITABLE_BOOK } else { books::WRITTEN_BOOK };
                self.pad_book_stack(name, slot).is_none_or(|s| s.item != wanted)
            }
        }
    }

    /// Does what a book menu press asked for. Returns false to close it.
    pub(in super::super) fn pad_book(&mut self, seat: usize, name: &str, menu: &mut Menu, action: Action) -> bool {
        let Menu::Book { lectern, slot, page, write, signing, .. } = *menu else { return false };
        match action {
            Action::Page(forward) => {
                let count = self.pad_book_pages(seat, *menu).len().max(1);
                let next = if forward {
                    // `pageForward`: past a book and quill's last page a new
                    // one is added, up to 100.
                    if write && page + 1 >= count && count < WRITABLE_MAX_PAGES {
                        self.pads.seats[seat].book_pages.push(String::new());
                    }
                    (page + 1).min(self.pad_book_pages(seat, *menu).len().max(1) - 1)
                } else {
                    page.saturating_sub(1)
                };
                if next != page {
                    // `PageButton.playDownSound`.
                    self.audio.env(Cue::BookPageTurn, None);
                    let looks = |b: &super::super::agents::Bot| !b.agent.session.mode.can_interact();
                    if lectern.is_some() && self.agents.players.get(name).is_some_and(looks) {
                        return true;
                    }
                    if let Menu::Book { page, .. } = menu {
                        *page = next;
                    }
                    if let Some(pos) = lectern
                        && let Some(bot) = self.agents.players.get_mut(name)
                        && let Err(e) = bot.agent.session.turn_lectern_page(&mut self.world, pos, next as i64)
                    {
                        log::info!("{name}'s lectern page not turned: {e}");
                    }
                }
                true
            }
            Action::Take => {
                let Some(pos) = lectern else { return true };
                let Some(bot) = self.agents.players.get_mut(name) else { return false };
                match bot.agent.session.take_lectern_book(&mut self.world, pos) {
                    Ok(Some(rest)) => {
                        let (eye, dir) =
                            (bot.agent.session.player.eye(), bot.agent.session.player.forward().as_dvec3());
                        self.mobs.entities.throw(rest, eye, dir);
                    }
                    Ok(None) => {}
                    Err(e) => log::info!("{name}'s lectern book not taken: {e}"),
                }
                false
            }
            Action::Type(c) if write => {
                let s = &mut self.pads.seats[seat];
                if signing {
                    if s.book_title.chars().count() < books::SIGN_TITLE_LENGTH && voxelcraft::font::allowed(c) {
                        s.book_title.push(c);
                    }
                } else if voxelcraft::font::allowed(c)
                    && let Some(text) = s.book_pages.get_mut(page)
                {
                    let mut next = text.clone();
                    next.push(c);
                    if fits(&next) {
                        *text = next;
                    }
                }
                true
            }
            Action::Erase if write => {
                let s = &mut self.pads.seats[seat];
                if signing {
                    s.book_title.pop();
                } else if let Some(text) = s.book_pages.get_mut(page) {
                    text.pop();
                }
                true
            }
            Action::Sign if write => {
                if !signing {
                    if let Menu::Book { signing, .. } = menu {
                        *signing = true;
                    }
                    return true;
                }
                let title = self.pads.seats[seat].book_title.trim().to_string();
                if title.is_empty() {
                    return true;
                }
                let pages = trimmed(&self.pads.seats[seat].book_pages);
                if let Some(bot) = self.agents.players.get_mut(name)
                    && let Err(e) = bot.agent.session.sign_book(slot, &pages, &title, name)
                {
                    log::info!("{name}'s book not signed: {e}");
                }
                false
            }
            Action::Close | Action::Leave => {
                // Done (`BookEditScreen.saveChanges`); a reader just closes.
                if write {
                    let pages = trimmed(&self.pads.seats[seat].book_pages);
                    if let Some(bot) = self.agents.players.get_mut(name)
                        && let Err(e) = bot.agent.session.edit_book(slot, &pages)
                    {
                        log::info!("{name}'s book edit not applied: {e}");
                    }
                }
                false
            }
            _ => true,
        }
    }

    /// The book menu's view: the page (or the signing page) and its help.
    pub(in super::super) fn pad_book_ui(&self, ui: &mut Ui, name: &str, menu: Menu) {
        let Menu::Book { lectern, page, key, shift, write, signing, .. } = menu else { return };
        let Some(seat) = self.pads.seats.iter().position(|s| s.name == name) else { return };
        let (sw, sh) = ui.size();
        ui.rect(0.0, 0.0, sw, sh, [0.0, 0.0, 0.0, 0.45]);
        let pages = self.pad_book_pages(seat, menu);
        if signing {
            let title = format!("Enter Book Title: {}_", self.pads.seats[seat].book_title);
            ui.text(((sw - Ui::text_width(&title)) / 2.0).floor(), 60.0, &title, WHITE);
            let by = format!("by {}", self.pads.seats[seat].name);
            ui.text(((sw - Ui::text_width(&by)) / 2.0).floor(), 74.0, &by, WHITE);
        } else {
            let text = pages.get(page).map_or("", String::as_str);
            super::super::books::draw_page(self, ui, sw, text, page, pages.len(), write);
        }
        let help = match (write, signing, lectern.is_some()) {
            (false, _, true) => "LB/RB page  A take book  B done",
            (false, _, false) => "LB/RB page  B done",
            (true, false, _) => "A type  X delete  Y shift  LB/RB page  Start sign  B done",
            (true, true, _) => "A type  X delete  Y shift  Start sign and close  B cancel",
        };
        let y = if write { pad_keyboard_ui(ui, 180.0, key, shift) } else { 180.0 };
        ui.text(((sw - Ui::text_width(help)) / 2.0).floor(), y + 4.0, help, WHITE);
    }
}

/// `eraseEmptyTrailingPages`.
fn trimmed(pages: &[String]) -> Vec<String> {
    let mut pages = pages.to_vec();
    while pages.last().is_some_and(String::is_empty) {
        pages.pop();
    }
    pages
}
