//! v1.14 Track 9: a spectator on a controller seat. Java 26.4.1 has no
//! controller input, so its hotbar buttons are the hotbar keys: the first
//! press opens the spectator menu and the next ones move along it. LT, the
//! use button, uses the selected command; RT sees through an entity, as
//! the attack button does. A controller has no wheel for the flying speed.

use std::time::Instant;

use super::{Pads, Press};
use crate::app::spectator::{self, Bar};
use crate::app::{Game, GameMode};

impl Pads {
    /// The spectator menu of player `name`'s seat.
    pub(in crate::app) fn spectator_bar(&self, name: &str) -> Option<&Bar> {
        self.seats.iter().find(|s| s.name == name).map(|s| &s.spectator)
    }

    /// The screen player `name`'s seat has open.
    #[cfg(test)]
    pub(in crate::app) fn screen_of(&self, name: &str) -> Option<crate::app::pad_menu::Menu> {
        self.seats.iter().find(|s| s.name == name)?.menu
    }

    #[cfg(test)]
    pub(in crate::app) fn close_screen_of(&mut self, name: &str) {
        self.seats.iter_mut().filter(|s| s.name == name).for_each(|s| s.menu = None);
    }
}

impl Game {
    /// What `press` does for the spectator on seat `i`. False for a button
    /// that does what it always does.
    pub(super) fn pad_spectates(&mut self, i: usize, press: Press) -> bool {
        let seat = &mut self.pads.seats[i];
        let on = match (press, seat.spectator.is_open()) {
            (Press::Next | Press::Previous, false) => spectator::Press::Slot(0),
            (Press::Next, true) => spectator::Press::Scroll(1),
            (Press::Previous, true) => spectator::Press::Scroll(-1),
            (Press::UseDown, true) => spectator::Press::Action,
            (Press::UseDown, false) => {
                let name = seat.name.clone();
                return self.spectator_use(Some(&name));
            }
            (Press::MineDown, _) => {
                let name = seat.name.clone();
                self.spectator_attack(Some(&name));
                return true;
            }
            // A spectator neither drops nor swaps.
            (Press::DropOne | Press::DropStack | Press::SwapHands, _) => return true,
            _ => return false,
        };
        let name = seat.name.clone();
        let mut bar = std::mem::take(&mut seat.spectator);
        let to = self.press_spectator_bar(&mut bar, on);
        self.pads.seats[i].spectator = bar;
        if let Some(to) = to {
            self.spectator_teleport(Some(&name), &to);
        }
        true
    }

    /// Once a frame: the seats' menus fade, and close when their players
    /// are no spectators.
    pub(in crate::app) fn pad_spectator_frame(&mut self, now: Instant) {
        for seat in &mut self.pads.seats {
            let bot = self
                .agents
                .players
                .get(&seat.name)
                .or_else(|| self.levels.iter().find_map(|l| l.players.get(&seat.name)));
            if bot.is_some_and(|b| b.agent.session.mode == GameMode::Spectator) {
                seat.spectator.tick(now);
            } else {
                seat.spectator.close();
            }
        }
    }
}
