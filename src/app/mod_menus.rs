//! v1.13 Track 4: a mod's menus on the players' screens
//! ([`voxelcraft::session::menus`] holds them). The host, a split-screen
//! seat and a LAN guest each see one through the container screen they
//! already have, on the player's own level. Closing one needs nothing
//! here: every screen closes on its next check once
//! [`voxelcraft::session::menus::ModMenus::close`] has asked it to.

use voxelcraft::entity::PlayerId;
use voxelcraft::session::PlayerSession;
use voxelcraft::session::menus::{COLUMNS, Click, MenuError, Rule};
use voxelcraft::text::Text;

use super::across_levels::Spot;
use super::hud::SlotRef;
use super::pad_menu::{Menu, Tab};
use super::screen::Screen;
use super::{Container, Game};

/// The most menus waiting to be shown ([`Game::open_mod_menu`]).
const MAX_WAITING: usize = 256;

impl Screen<'_> {
    /// Reports a click on a mod menu's button. Whether `slot` is one, so
    /// the click does nothing else.
    pub(super) fn menu_button(&self, slot: SlotRef, click: Click, button: u8) -> bool {
        let (Container::Mod(id), SlotRef::Chest(i)) = (*self.container, slot) else { return false };
        self.session.mod_menu_as(id).is_some_and(|m| m.press(i, click, button))
    }

    /// Whether `slot`'s stack can be taken: not a mod menu's locked slot.
    pub(super) fn menu_gives(&self, slot: SlotRef) -> bool {
        let (Container::Mod(id), SlotRef::Chest(i)) = (*self.container, slot) else { return true };
        self.session.mod_menu_as(id).and_then(|m| m.rule(i)).is_some_and(Rule::may_pickup)
    }

    /// [`Self::quick_move`] with the button that made it.
    pub(super) fn quick_move_with(&mut self, slot: SlotRef, right: bool) {
        if !self.menu_button(slot, Click::QuickMove, u8::from(right)) {
            self.quick_move(slot);
        }
    }

    /// The middle button in Creative (`CLONE`): a full stack of what `slot`
    /// shows onto an empty cursor.
    pub(super) fn clone_slot(&mut self, slot: SlotRef) {
        if !self.session.mode.is_creative() || self.menu_button(slot, Click::Clone, 2) {
            return;
        }
        let stack = self.stack_at(slot);
        voxelcraft::creative::clone(&mut self.session.inventory.cursor, stack);
    }
}

/// `title`'s first line, cut to `width` pixels.
pub(super) fn title_line(title: &Text, width: i32) -> Text {
    let first = voxelcraft::text::wrap(title, i32::MAX).into_iter().next().unwrap_or_default();
    voxelcraft::text::head_by_width(&first, width)
}

fn can_open(session: &PlayerSession) -> bool {
    !session.vitals.is_dead() && session.mode.can_interact()
}

impl Game {
    /// Shows menu `id` to `player`, in place of the screen they have open.
    /// From inside a level's own tick it waits for the end of the tick.
    #[allow(dead_code)] // The mod host (v1.13 Track 0) calls it.
    pub(super) fn open_mod_menu(&mut self, player: PlayerId, id: u32) -> Result<(), MenuError> {
        if self.lan.client.is_some() {
            return Err(MenuError::NoPlayer);
        }
        if self.mod_menus.view(id).is_none() {
            return Err(MenuError::NoMenu(id));
        }
        if self.unattended {
            if self.waiting_menus.len() >= MAX_WAITING {
                return Err(MenuError::Full);
            }
            self.waiting_menus.push((player, id));
            return Ok(());
        }
        self.show_mod_menu(player, id)
    }

    /// The menus that waited for the levels to be back in place.
    pub(super) fn show_waiting_menus(&mut self) {
        for (player, id) in std::mem::take(&mut self.waiting_menus) {
            if let Err(e) = self.show_mod_menu(player, id) {
                log::info!("menu {id} isn't shown to player {}: {e}", player.0);
            }
        }
    }

    fn show_mod_menu(&mut self, player: PlayerId, id: u32) -> Result<(), MenuError> {
        if player == PlayerId::HOST {
            return self.show_host_menu(id);
        }
        let (spot, name) = self.spot_of(player).ok_or(MenuError::NoPlayer)?;
        let name = name.to_owned();
        let bot = self.bot_anywhere(player).filter(|b| b.active).ok_or(MenuError::NoPlayer)?;
        if bot.agent.session.mod_menu_as(id).is_some_and(|m| m.is_open()) {
            return Ok(());
        }
        if !can_open(&bot.agent.session) {
            return Err(MenuError::CantOpen);
        }
        if spot == Spot::Here && self.pads.seated(&name) {
            return self.show_pad_menu(&name, id);
        }
        self.show_guest_menu(spot, &name, id)
    }

    fn show_host_menu(&mut self, id: u32) -> Result<(), MenuError> {
        if !self.has_host() {
            return Err(MenuError::NoPlayer);
        }
        if self.session.mod_menu_as(id).is_some_and(|m| m.is_open()) {
            return Ok(());
        }
        if !can_open(&self.session) || self.credits.is_some() {
            return Err(MenuError::CantOpen);
        }
        // `Minecraft.setScreen` closes what was open.
        if self.inventory_open {
            self.toggle_inventory();
        }
        self.menu.close();
        self.session.open_mod_menu(&self.mod_menus, id)?;
        self.body.container = Container::Mod(id);
        self.toggle_inventory();
        Ok(())
    }

    fn show_pad_menu(&mut self, name: &str, id: u32) -> Result<(), MenuError> {
        self.close_pad_menu(name);
        self.pads.forget_menu(name);
        let bot = self.agents.players.get_mut(name).ok_or(MenuError::NoPlayer)?;
        self.world.cancel_sign_edit(bot.id);
        bot.agent.session.open_mod_menu(&self.mod_menus, id)?;
        self.pads.show(name, Menu::items(Tab::Mod(id)));
        Ok(())
    }

    /// The mod menu on this screen, as rows of nine.
    pub(super) fn mod_menu_rows(&self) -> Option<usize> {
        let Container::Mod(id) = self.body.container else { return None };
        Some(self.session.mod_menu_as(id).map_or(0, |m| m.len()) / COLUMNS)
    }
}

#[cfg(test)]
mod tests;
