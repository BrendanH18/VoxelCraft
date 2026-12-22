//! v1.13 Track 4: a mod's menu for a LAN guest. The host keeps the menu
//! and applies every click; the guest draws the copy in its snapshots
//! (container kind `mod`) and says once when it shows a new one, so a
//! click made on the screen before never lands on this one.

use serde_json::{Value, json};
use voxelcraft::session::menus::{MenuError, OpenMenu};

use super::super::across_levels::Spot;
use super::super::{Container, Game};
use super::Peer;

/// The guest's command once a menu is on its screen, with its serial.
const SHOWN: &str = "menu_shown ";

impl Peer {
    /// Whether this guest's clicks are still for the screen before the mod
    /// menu it has open.
    pub(super) fn menu_unseen(&self) -> bool {
        matches!(self.body.container, Container::Mod(_)) && self.menu_shown != self.menu_serial
    }

    /// Reads [`SHOWN`]. Whether `command` was one.
    pub(super) fn note_menu_shown(&mut self, command: &str) -> bool {
        let Some(serial) = command.strip_prefix(SHOWN) else { return false };
        if let Ok(serial) = serial.parse() {
            self.menu_shown = serial;
        }
        true
    }

    /// The menu as the guest's snapshot shows it.
    pub(super) fn menu_json(&self, menu: Option<&OpenMenu>) -> Value {
        let Some(menu) = menu else { return json!({"kind":"inventory"}) };
        let mut v = menu.to_lan();
        v["kind"] = json!("mod");
        v["serial"] = json!(self.menu_serial);
        v
    }
}

impl Game {
    /// Shows menu `id` to the guest `name`, in the level it plays in.
    pub(in crate::app) fn show_guest_menu(&mut self, spot: Spot, name: &str, id: u32) -> Result<(), MenuError> {
        let at = self.lan.peers.iter().position(|p| p.profile.as_deref() == Some(name)).ok_or(MenuError::CantOpen)?;
        let mut peer = self.lan.peers.remove(at);
        let result = match spot {
            Spot::Here => self.peer_open_mod(&mut peer, name, id),
            Spot::Level(i) => self.with_level(i, |g| g.peer_open_mod(&mut peer, name, id)),
            // Between levels, or a level only the caller can reach.
            Spot::Held(_) | Spot::Trip(_) => Err(MenuError::CantOpen),
        };
        self.lan.peers.insert(at, peer);
        result
    }

    fn peer_open_mod(&mut self, peer: &mut Peer, name: &str, id: u32) -> Result<(), MenuError> {
        self.peer_close(peer);
        let bot = self.agents.players.get_mut(name).ok_or(MenuError::NoPlayer)?;
        bot.agent.session.open_mod_menu(&self.mod_menus, id)?;
        self.peer_open(peer, Container::Mod(id));
        if !peer.open {
            self.agents.players.get_mut(name).unwrap().agent.close_menu(&mut self.mobs.entities);
            return Err(MenuError::CantOpen);
        }
        peer.menu_serial = peer.menu_serial.wrapping_add(1);
        Ok(())
    }

    /// A guest: the mod menu in its host's snapshot.
    pub(super) fn receive_lan_menu(&mut self, v: &Value) -> Container {
        let Some(menu) = OpenMenu::from_lan(v, self.session.id) else { return Container::Inventory };
        let id = menu.id();
        self.session.show_lan_menu(Some(menu));
        let serial = v["serial"].as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or_default();
        if self.lan.menu_serial != serial {
            self.lan.menu_serial = serial;
            // It takes the place of what was open, as in Java.
            self.menu.close();
            self.screen_mouse = Default::default();
            self.set_grab(false);
            self.lan_command(&format!("{SHOWN}{serial}"));
        }
        Container::Mod(id)
    }
}
