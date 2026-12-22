//! v1.13 Track 4: a mod's menu for a LAN guest. The host keeps the menu
//! and applies every click; the guest draws the copy in its snapshots
//! (container kind `mod`) and says once when it shows a new one, so a
//! click made on the screen before never lands on this one.

use serde_json::{Value, json};
use voxelcraft::session::menus::OpenMenu;

use super::super::across_levels::Spot;
use super::super::{Container, Game};
use super::{Peer, welcome_peer};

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
    /// v1.13 Track 13: [`Game::follow_mod_menu`] for the guest `name`, in the
    /// level it plays in. False when it has no screen to follow with.
    pub(in crate::app) fn follow_guest_menu(&mut self, spot: Spot, name: &str) -> bool {
        // Between levels, or a level only the caller can reach.
        if matches!(spot, Spot::Held(_) | Spot::Trip(_)) {
            return false;
        }
        let Some(at) = self.lan.peers.iter().position(|p| p.profile.as_deref() == Some(name)) else { return false };
        let mut peer = self.lan.peers.remove(at);
        match spot {
            Spot::Level(i) => self.with_level(i, |g| g.peer_follow_menu(&mut peer, name)),
            _ => self.peer_follow_menu(&mut peer, name),
        }
        self.lan.peers.insert(at, peer);
        true
    }

    fn peer_follow_menu(&mut self, peer: &mut Peer, name: &str) {
        let Some(bot) = self.agents.players.get_mut(name) else { return };
        let Some(menu) = bot.agent.session.park_mod_menu() else {
            if peer.open && matches!(peer.body.container, Container::Mod(_)) {
                self.peer_close(peer);
            }
            return;
        };
        let id = menu.id();
        if peer.open && peer.body.container == Container::Mod(id) {
            bot.agent.session.put_mod_menu(menu);
            return;
        }
        self.peer_close(peer);
        let Some(bot) = self.agents.players.get_mut(name) else { return };
        // A guest who has just arrived in this level is welcomed to it with
        // the tick's snapshot, which clears its screen: that comes first.
        if peer.dimension != self.dimension {
            let generator = &self.world.generator;
            welcome_peer(peer, bot, generator.seed, generator.generation.number(), self.dimension);
        }
        bot.agent.session.put_mod_menu(menu);
        self.peer_open(peer, Container::Mod(id));
        if peer.open {
            peer.menu_serial = peer.menu_serial.wrapping_add(1);
        } else if let Some(bot) = self.agents.players.get_mut(name) {
            bot.agent.close_menu(&mut self.mobs.entities);
        }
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
