//! v1.10 Track 2 (UX-03c): a CLI agent's `slot menu ...` on the screen of
//! the container it targets. [`voxelcraft::agent::Agent::menu_target`]
//! opens the menu as a use of the block would; the click then runs on the
//! host's copy of that screen through [`super::screen::Screen`], the same
//! code the keyboard player, controller seats and LAN guests click through.

use voxelcraft::agent::MenuTarget;
use voxelcraft::agent::command::MenuAction;

use super::agents::Bot;
use super::{Container, Game};

/// The host's screen for a menu an agent opened.
pub(super) fn container_of(target: MenuTarget) -> Container {
    match target {
        MenuTarget::Storage(p) => Container::Chest(p),
        MenuTarget::Ender(p) => Container::EnderChest(p),
        MenuTarget::Vehicle(id) => Container::Minecart(id),
        MenuTarget::Furnace(p) => Container::Furnace(p),
        MenuTarget::Brewing(p) => Container::Brewing(p),
    }
}

impl Game {
    /// Runs `action` for `bot` (taken out of the agent table) on the menu
    /// of the container it rides or looks at.
    pub(super) fn agent_menu_click(&mut self, bot: &mut Bot, action: MenuAction) -> Result<(), String> {
        let target = bot.agent.menu_target(&mut self.world, &mut self.mobs.entities)?;
        let mut container = container_of(target);
        let mut craft = crate::crafting::Grid::new(2);
        let creative = bot.agent.session.mode.is_creative();
        let held = bot.agent.session.inventory.cursor.is_some();
        let mut screen = super::screen::Screen {
            session: &mut bot.agent.session,
            container: &mut container,
            craft: &mut craft,
            world: &mut self.world,
            entities: &mut self.mobs.entities,
            audio: &mut self.audio,
            requests: Vec::new(),
            limited_crafting: self.gamerules.bool("limited_crafting"),
        };
        let slots = screen.menu_slots();
        let at = |n: usize| {
            slots.get(n).copied().ok_or_else(|| format!("this screen has menu slots 0..{}", slots.len() - 1))
        };
        match action {
            MenuAction::Click(n, right) => screen.click_slot(at(n)?, right),
            MenuAction::Shift(n) => screen.quick_move(at(n)?),
            MenuAction::Drag(kind, ns) => {
                if !held {
                    return Err("no stack held".into());
                }
                if !kind.allowed(creative) {
                    return Err("only creative drags fill slots".into());
                }
                let picked = ns.into_iter().map(at).collect::<Result<Vec<_>, _>>()?;
                screen.drag(&picked, kind);
            }
            MenuAction::Collect(n) => {
                if !held {
                    return Err("no stack held".into());
                }
                screen.pickup_all(at(n)?, false);
            }
            MenuAction::Swap(n, key) => {
                if held {
                    return Err("the cursor holds a stack".into());
                }
                screen.swap_slot(at(n)?, key);
            }
            MenuAction::Throw(n, all) => {
                if held {
                    return Err("the cursor holds a stack".into());
                }
                screen.throw_slot(at(n)?, all);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::IVec3;

    #[test]
    fn each_menu_opens_its_hosts_screen() {
        let p = IVec3::new(1, 2, 3);
        assert_eq!(container_of(MenuTarget::Storage(p)), Container::Chest(p));
        assert_eq!(container_of(MenuTarget::Ender(p)), Container::EnderChest(p));
        assert_eq!(container_of(MenuTarget::Vehicle(7)), Container::Minecart(7));
        assert_eq!(container_of(MenuTarget::Furnace(p)), Container::Furnace(p));
        assert_eq!(container_of(MenuTarget::Brewing(p)), Container::Brewing(p));
    }
}
