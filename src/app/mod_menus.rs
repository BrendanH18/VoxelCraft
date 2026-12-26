//! v1.13 Track 4: a mod's menus on the players' screens
//! ([`voxelcraft::session::menus`] holds them). The host, a split-screen
//! seat and a LAN guest each see one through the container screen they
//! already have, on the player's own level.
//!
//! v1.13 Track 13: a mod's `menu` operations change the menus and the
//! players' sessions themselves, and the screens follow
//! ([`Game::follow_mod_menu`]). A menu closed any other way needs nothing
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
    /// From inside a level's own tick it waits for the end of the tick. For
    /// the game's own code; `menu.show` is the mods' way.
    #[allow(dead_code)] // Only tests open one this way so far.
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
        let menus = self.mod_menus.clone();
        let on_screen = self.can_show(player)?;
        let session = self.mod_menu_session(player).ok_or(MenuError::NoPlayer)?;
        if session.mod_menu_as(id).is_some_and(|m| m.is_open()) {
            return Ok(());
        }
        if !on_screen || !can_open(session) {
            return Err(MenuError::CantOpen);
        }
        session.close_mod_menu();
        session.open_mod_menu(&menus, id)?;
        self.follow_mod_menu(player);
        let shown = self.mod_menu_session(player).is_some_and(|s| s.mod_menu_as(id).is_some());
        if shown { Ok(()) } else { Err(MenuError::CantOpen) }
    }

    /// Whether `player` has a screen a menu can be on now.
    fn can_show(&self, player: PlayerId) -> Result<bool, MenuError> {
        if player == PlayerId::HOST {
            return if self.has_host() { Ok(self.credits.is_none()) } else { Err(MenuError::NoPlayer) };
        }
        let (spot, name) = self.spot_of(player).ok_or(MenuError::NoPlayer)?;
        self.bot_anywhere(player).filter(|b| b.active).ok_or(MenuError::NoPlayer)?;
        Ok(match spot {
            Spot::Here | Spot::Level(_) => {
                self.pads.seated(name) || self.lan.peers.iter().any(|p| p.profile_name() == Some(name))
            }
            // Between levels, or a level only the caller can reach.
            Spot::Held(_) | Spot::Trip(_) => false,
        })
    }

    fn mod_menu_session(&mut self, player: PlayerId) -> Option<&mut PlayerSession> {
        if player == PlayerId::HOST {
            return self.has_host().then_some(&mut self.session);
        }
        self.bot_anywhere_mut(player).map(|b| &mut b.agent.session)
    }

    /// v1.13 Track 13: `player`'s screen follows the mod menu they have. A
    /// mod opened it for them, or closed it, and its items are settled; this
    /// closes the screen it took the place of, or its own. A menu that
    /// can't be shown any more closes as if the player had closed it.
    pub(super) fn follow_mod_menu(&mut self, player: PlayerId) {
        if player == PlayerId::HOST {
            if self.has_host() {
                self.follow_host_menu();
            }
            return;
        }
        let Some((spot, name)) = self.spot_of(player) else { return };
        let name = name.to_owned();
        if self.pads.seated(&name) {
            if self.with_player_level(&name, |g| g.follow_pad_menu(&name)).is_none() {
                self.settle_mod_menu(player);
            }
        } else if !self.follow_guest_menu(spot, &name) {
            self.settle_mod_menu(player);
        }
    }

    fn follow_host_menu(&mut self) {
        let Some(menu) = self.session.park_mod_menu() else {
            if self.inventory_open && matches!(self.body.container, Container::Mod(_)) {
                self.toggle_inventory();
            }
            return;
        };
        let id = menu.id();
        if self.inventory_open && self.body.container == Container::Mod(id) {
            self.session.put_mod_menu(menu);
            return;
        }
        if !can_open(&self.session) || self.credits.is_some() {
            self.session.put_mod_menu(menu);
            return self.settle_mod_menu(PlayerId::HOST);
        }
        // `Minecraft.setScreen` closes what was open.
        if self.inventory_open {
            self.toggle_inventory();
        }
        self.menu.close();
        self.session.put_mod_menu(menu);
        self.body.container = Container::Mod(id);
        self.toggle_inventory();
    }

    fn follow_pad_menu(&mut self, name: &str) {
        let on_screen = self.pads.mod_menu(name);
        let Some(bot) = self.agents.players.get_mut(name) else { return };
        let Some(menu) = bot.agent.session.park_mod_menu() else {
            if on_screen.is_some() {
                self.close_pad_menu(name);
                self.pads.forget_menu(name);
            }
            return;
        };
        let id = menu.id();
        if on_screen == Some(id) {
            bot.agent.session.put_mod_menu(menu);
            return;
        }
        if !can_open(&bot.agent.session) {
            bot.agent.session.put_mod_menu(menu);
            return self.close_pad_menu(name);
        }
        self.close_pad_menu(name);
        self.pads.forget_menu(name);
        let Some(bot) = self.agents.players.get_mut(name) else { return };
        self.world.cancel_sign_edit(bot.id);
        bot.agent.session.put_mod_menu(menu);
        self.pads.show(name, Menu::items(Tab::Mod(id)));
    }

    /// Closes the mod menu a player with no screen for it has.
    fn settle_mod_menu(&mut self, player: PlayerId) {
        let spot = self.spot_of(player).map(|(spot, _)| spot);
        let Some(session) = self.mod_menu_session(player) else { return };
        if !session.close_mod_menu() {
            return;
        }
        // Between levels, what didn't fit waits for ground.
        match spot {
            Some(Spot::Here) => {
                if let Some(bot) = self.agents.players.values_mut().find(|b| b.id == player) {
                    bot.agent.session.drop_overflow(&mut self.mobs.entities);
                }
            }
            Some(Spot::Level(i)) => {
                let level = &mut self.levels[i];
                if let Some(bot) = level.players.values_mut().find(|b| b.id == player) {
                    bot.agent.session.drop_overflow(&mut level.entities);
                }
            }
            Some(Spot::Held(_) | Spot::Trip(_)) => {}
            None => self.session.drop_overflow(&mut self.mobs.entities),
        }
    }

    /// v1.13 Track 13: closes every menu of the mod `owner`, or of all mods,
    /// now, and settles their items: it stopped, or the world closes.
    pub(super) fn close_mod_menus(&mut self, owner: Option<&str>) {
        for (id, viewers) in self.mod_menus.viewers(owner) {
            // Who has looked the longest is the last, and gets the items.
            for player in viewers.into_iter().rev() {
                if self.mod_menu_session(player).is_some_and(|s| s.mod_menu_as(id).is_some()) {
                    self.settle_mod_menu(player);
                    self.follow_mod_menu(player);
                }
            }
            let _ = self.mod_menus.close(id, None);
        }
    }

    /// The mod menu on this screen, as rows of nine.
    pub(super) fn mod_menu_rows(&self) -> Option<usize> {
        let Container::Mod(id) = self.body.container else { return None };
        Some(self.session.mod_menu_as(id).map_or(0, |m| m.len()) / COLUMNS)
    }
}

#[cfg(test)]
mod tests;
