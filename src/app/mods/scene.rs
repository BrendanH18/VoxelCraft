//! v1.13 Track 10: what mods' client code may know of this window's players
//! ([`Scene`]): what their HUDs and F3 screens show, copied before each
//! delivery.

use glam::IVec3;
use voxelcraft::mods::ops::client::{Place, PlayerView, Scene, Seat};
use voxelcraft::session::PlayerSession;
use voxelcraft::simulation::effects::Effect;

use crate::app::pad_menu::Menu;
use crate::app::{Container, Game, lan};
use crate::entity::Entities;
use crate::world::World;
use crate::world::terrain::Dimension;

/// Java's `Entity.getMaxAirSupply`, in ticks.
const MAX_AIR: i32 = 300;

fn container_name(c: Container) -> &'static str {
    match c {
        Container::Inventory => "inventory",
        Container::CraftingTable(_) => "crafting",
        Container::Furnace(_) => "furnace",
        Container::Chest(_) | Container::EnderChest(_) | Container::Minecart(_) => "chest",
        Container::Brewing(_) => "brewing",
        Container::Enchanting(_) => "enchanting",
        Container::Anvil(_) => "anvil",
        Container::Grindstone(_) => "grindstone",
        Container::Trading(_) => "merchant",
        Container::Smithing(_) => "smithing",
        Container::Stonecutter(_) => "stonecutter",
        Container::Loom(_) => "loom",
        Container::Cartography(_) => "cartography",
        Container::Beacon(_) => "beacon",
        Container::Mod(_) => "mod_menu",
    }
}

fn pad_screen_name(menu: Menu) -> &'static str {
    match menu {
        Menu::Pause { .. } | Menu::Screens | Menu::Keys { .. } => "menu",
        Menu::Death { .. } => "death",
        Menu::Items { tab, .. } => container_name(tab.container()),
        Menu::Sign { .. } => "sign",
        Menu::Rename { .. } => "anvil",
        Menu::Book { .. } => "book",
    }
}

impl Game {
    /// The number of a player's seat now, 0 for one whose view is gone.
    pub(super) fn seat_number(&self, name: &str) -> usize {
        self.followed().position(|(n, _)| n == name).map_or(0, |i| i + 1)
    }

    /// Whether a player belongs to this window, including while travelling.
    pub(super) fn sits_here(&self, name: &str) -> bool {
        name == self.lan.profile || self.split.follow.iter().any(|n| n == name)
    }

    /// The kind of screen the window's own player has open.
    fn screen_name(&self) -> Option<&'static str> {
        if self.credits.is_some() {
            Some("credits")
        } else if self.session.vitals.is_dead() && self.death.is_open() {
            Some("death")
        } else if self.menu.is_open() {
            Some(if self.menu.top_is_dialog() { "dialog" } else { "menu" })
        } else if self.console.open {
            Some("chat")
        } else if self.inventory_open {
            Some(container_name(self.body.container))
        } else {
            None
        }
    }

    pub(super) fn mod_scene(&self) -> Scene {
        let size = |(w, h): (u32, u32), scale: f32| (w as f32 / scale, h as f32 / scale);
        let scale = self.ui_scale();
        let mut seats = vec![Seat {
            name: self.lan.profile.clone(),
            size: size(self.ui_size(), scale),
            scale,
            screen: self.screen_name(),
            hud: self.show_hud,
            debug: self.show_debug,
            player: self.player_view(&self.session, self.body.actions.selected, self.host_dimension_now(), false),
        }];
        let views = self.viewports();
        for ((name, bot), v) in self.followed().zip(views.iter().skip(1)) {
            let scale = self.view_scale((v.width, v.height));
            let trip = self.player_trips.iter().find(|t| t.name == *name);
            let level = trip.map_or_else(
                || {
                    self.levels
                        .iter()
                        .chain(&self.across.held)
                        .find(|l| l.players.contains_key(name))
                        .map_or(self.dimension, |l| l.dimension)
                },
                |t| t.to,
            );
            seats.push(Seat {
                name: name.clone(),
                size: size((v.width, v.height), scale),
                scale,
                screen: self.pad_menu(name).map(pad_screen_name),
                hud: self.show_hud,
                debug: false,
                player: self.player_view(&bot.agent.session, bot.agent.selected, level, trip.is_some()),
            });
        }
        let host = self.lan.client.as_ref().map(|c| c.peer_address().map(|a| a.to_string()).unwrap_or_default());
        Scene {
            seats,
            fps: self.fps,
            guest: host.is_some(),
            world: host.unwrap_or_else(|| self.world_name.clone()),
            language: self.settings.lang.as_str().to_owned(),
        }
    }

    fn player_view(&self, s: &PlayerSession, selected: usize, level: Dimension, travelling: bool) -> PlayerView {
        let v = &s.vitals;
        // The F3 screen's lines go by the same rule (`debug_ui`).
        let place = if travelling || self.gamerules.bool("reduced_debug_info") {
            None
        } else if level == self.dimension {
            Some(self.player_place(s, selected, &self.world, &self.mobs.entities))
        } else {
            self.levels
                .iter()
                .chain(&self.across.held)
                .find(|l| l.dimension == level)
                .map(|l| self.player_place(s, selected, &l.world, &l.entities))
        };
        PlayerView {
            level,
            game_mode: s.mode.name(),
            health: v.health,
            max_health: v.max_health(),
            absorption: v.effects.absorption(),
            food: v.hunger.food.ceil() as i32,
            armor: s.armor().0 as i32,
            air: ((v.air * 20.0).round() as i32).clamp(0, MAX_AIR),
            max_air: MAX_AIR,
            experience_level: v.xp.level as i32,
            experience_progress: v.xp.progress(),
            selected,
            held: s.inventory.get(selected),
            offhand: s.inventory.offhand,
            place,
        }
    }

    fn player_place(&self, s: &PlayerSession, selected: usize, world: &World, entities: &Entities) -> Place {
        let pos = s.player.pos;
        let feet: IVec3 = pos.floor().as_ivec3();
        let target_block = s.block_target_with(world, selected).and_then(|(p, _)| Some((p, world.get_block(p)?)));
        Place {
            pos,
            rotation: s.player.java_rotation(),
            biome: world.is_loaded(feet).then(|| format!("minecraft:{}", world.biome_name_at(feet))),
            light: (world.block_light(feet), world.sky_light(feet).unwrap_or(0)),
            day_time: self.day_ticks(),
            target_block,
            target_entity: self.seen_entity(s, entities, target_block.map(|(p, _)| p)),
        }
    }

    /// The type and name of the mob or player under a crosshair, in reach
    /// and in front of the block it points at. One that can't be seen isn't
    /// given away.
    fn seen_entity(&self, s: &PlayerSession, entities: &Entities, block: Option<IVec3>) -> Option<(String, String)> {
        let (eye, dir) = (s.player.eye(), s.player.forward().as_dvec3());
        let reach = s.entity_reach();
        let wall = block
            .and_then(|b| crate::physics::ray_aabb(eye, dir, b.as_dvec3(), b.as_dvec3() + glam::DVec3::ONE))
            .map_or(reach, |d| d.min(reach));
        if let Some((i, _)) = entities.raycast(eye, dir, wall) {
            let m = &entities.mobs[i];
            if m.invisible() {
                return None;
            }
            let kind = m
                .custom_id()
                .map_or_else(|| format!("minecraft:{}", m.kind.name().replace(' ', "_")), |id| id.to_string());
            return Some((kind, m.shown_name()));
        }
        // Players are only a target where they can be fought.
        if !std::ptr::eq(s, &self.session) || self.unattended {
            return None;
        }
        let who = self.lan_player_target(&lan::PlayerRef::Host)?;
        let lan::PlayerRef::Agent(name) = who else { return None };
        let effects = &self.agents.players.get(&name)?.agent.session.vitals.effects;
        (!effects.has(Effect::Invisibility)).then(|| ("minecraft:player".to_owned(), name))
    }
}
