//! v1.10 Track 2 (UX-03c): the screen `slot menu ...` clicks on.
//!
//! A CLI agent has no screen that stays open, so each `slot menu` command
//! opens the targeted container's menu for that one click, as the player's
//! use of the block would (`BaseContainerBlockEntity.canOpen`, the lid and
//! lock checks, `unpackLootTable`), and the host runs the click on its
//! own copy of that screen, as it does for LAN guests and controller seats.

use glam::IVec3;

use super::Agent;
use crate::entity::Entities;
use crate::rules::GameMode;
use crate::world::World;

/// The menu a `slot menu` command clicks in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuTarget {
    /// A chest, barrel, shulker box, hopper, dispenser, dropper or crafter
    /// (both halves of a double chest).
    Storage(IVec3),
    /// The agent's own ender inventory, opened at the ender chest here.
    Ender(IVec3),
    /// A chest or hopper minecart, or a mount's inventory.
    Vehicle(u32),
    /// A furnace, blast furnace or smoker.
    Furnace(IVec3),
    Brewing(IVec3),
}

impl Agent {
    /// Opens the menu of the container the agent rides or looks at, with
    /// the checks a use of it makes; an error says why it doesn't open.
    pub fn menu_target(&mut self, world: &mut World, entities: &mut Entities) -> Result<MenuTarget, String> {
        if self.session.vitals.is_dead() {
            return Err("player is dead; respawn first".into());
        }
        // `ServerGamePacketListenerImpl.handleContainerClick` ignores a
        // spectator's clicks.
        if self.session.mode == GameMode::Spectator {
            return Err("spectators can't move items in a container".into());
        }
        let eye = self.session.player.eye();
        let dir = self.session.player.forward().as_dvec3();
        let reach = crate::entity::minecart::interaction_reach(world, eye, dir, self.session.entity_reach());
        let vehicle = self
            .player
            .vehicle
            .filter(|id| entities.vehicle_slots(*id).is_some_and(|s| !s.is_empty()))
            .or_else(|| entities.vehicle_container(eye, dir, reach));
        if let Some(id) = vehicle {
            if !entities.vehicle_in_reach(id, eye, self.session.entity_screen_range()) {
                return Err("vehicle out of reach".into());
            }
            return Ok(MenuTarget::Vehicle(id));
        }
        let (pos, _) = self.target(world).ok_or("no container within reach")?;
        if world.furnace(pos).is_some() {
            self.unlock(world, pos)?;
            return Ok(MenuTarget::Furnace(pos));
        }
        if world.brewing_stand(pos).is_some() {
            self.unlock(world, pos)?;
            return Ok(MenuTarget::Brewing(pos));
        }
        let ender = world.lent_chest() == Some(pos)
            || world.get_block(pos).is_some_and(|b| crate::world::utilities::ender_chest_of(b).is_some());
        if ender {
            if !crate::world::utilities::ender_chest_opens(world, pos) {
                return Err("the ender chest is blocked from above".into());
            }
            return Ok(MenuTarget::Ender(pos));
        }
        if world.chest(pos).is_none() {
            return Err("target has no container screen".into());
        }
        if world.get_block(pos).and_then(crate::world::double_chest::state).is_some() && !world.chest_opens(pos) {
            return Err("the chest is blocked from above".into());
        }
        if world.get_block(pos).is_some_and(|b| crate::world::shulker_box::owns(b.0))
            && !world.shulker_box_opens_among(pos, entities)
        {
            return Err("the shulker box's lid is blocked".into());
        }
        self.unlock(world, pos)?;
        self.session.unpack_loot(world, pos, self.selected);
        if world.get_block(pos).is_some_and(crate::entity::nether::guarded_by_piglins) {
            entities.piglins_notice(self.session.id, self.session.player.pos, true, world);
        }
        Ok(MenuTarget::Storage(pos))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::Command;
    use crate::agent::command::{MENU_SLOTS, MenuAction};
    use crate::inventory::clicks::Drag;
    use crate::world::block::Block;
    use crate::world::{chunk::ChunkData, terrain::Generator};
    use glam::DVec3;
    use std::sync::Arc;

    fn world() -> World {
        let mut saved = rustc_hash::FxHashMap::default();
        saved.insert(IVec3::new(0, 4, 0), Arc::new(ChunkData::Uniform(Block::AIR)));
        let mut world = World::new_headless(Arc::new(Generator::new(1)), saved, 2);
        for _ in 0..10000 {
            world.update(DVec3::new(1.0, 150.0, 1.0));
            if world.is_loaded(IVec3::new(1, 150, 1)) {
                return world;
            }
            std::thread::yield_now();
        }
        panic!("world failed to load");
    }

    #[test]
    fn slot_menu_parses_javas_menu_clicks() {
        let parse = |t: &str| match Command::parse(t) {
            Ok(Command::MenuSlot(a)) => Some(a),
            _ => None,
        };
        assert_eq!(parse("slot menu click 0"), Some(MenuAction::Click(0, false)));
        assert_eq!(parse("slot menu click 62 right"), Some(MenuAction::Click(62, true)));
        assert_eq!(parse("slot menu shift 30"), Some(MenuAction::Shift(30)));
        assert_eq!(parse("slot menu drag one 1 2 3"), Some(MenuAction::Drag(Drag::One, vec![1, 2, 3])));
        assert_eq!(parse("slot menu collect 5"), Some(MenuAction::Collect(5)));
        assert_eq!(parse("slot menu swap 4 9"), Some(MenuAction::Swap(4, Some(8))));
        assert_eq!(parse("slot menu swap 4 offhand"), Some(MenuAction::Swap(4, None)));
        assert_eq!(parse("slot menu throw 4 all"), Some(MenuAction::Throw(4, true)));
        // A double chest's 54 slots and the player's 36 are the most.
        assert_eq!(parse(&format!("slot menu click {}", MENU_SLOTS - 1)), Some(MenuAction::Click(89, false)));
        for bad in ["slot menu click 90", "slot menu toss", "slot menu swap 1 0", "slot menu drag even", "slot menu"] {
            assert!(Command::parse(bad).is_err(), "{bad}");
        }
        // The own-inventory form is unchanged.
        assert!(matches!(Command::parse("slot click 40"), Ok(Command::Slot(_))));
    }

    #[test]
    fn a_menu_opens_on_a_container_with_a_uses_checks() {
        let mut world = world();
        let mut entities = Entities::new(1);
        let pos = IVec3::new(4, 151, 1);
        let mut a = Agent::new(DVec3::new(1.5, 150.0, 1.5));
        // Nothing aimed at, then a block without a screen.
        assert!(a.menu_target(&mut world, &mut entities).is_err());
        world.set_block(pos, Block::STONE);
        assert_eq!(a.menu_target(&mut world, &mut entities), Err("target has no container screen".to_string()));
        world.set_block(pos, Block::CHEST);
        assert_eq!(a.menu_target(&mut world, &mut entities), Ok(MenuTarget::Storage(pos)));
        // The host keeps this command for its screens.
        assert!(a.execute(Command::parse("slot menu click 0").unwrap(), &mut world, &mut entities, &[]).is_err());
        // A spectator's clicks are ignored, as `handleContainerClick` does.
        world.set_container_loot(
            pos,
            Some(crate::inventory::extra::ContainerLoot {
                loot_table: "minecraft:chests/village/village_cartographer".into(),
                seed: 42,
            }),
        );
        a.set_mode(GameMode::Spectator);
        assert!(a.menu_target(&mut world, &mut entities).is_err());
        assert!(world.has_container_loot(pos));
        a.set_mode(GameMode::Survival);
        assert_eq!(a.menu_target(&mut world, &mut entities), Ok(MenuTarget::Storage(pos)));
        assert!(!world.has_container_loot(pos));
        assert_eq!(world.chest_slot(pos, 9), Some(crate::inventory::Stack::new(crate::item::Item::PAPER, 2)));
    }
}
