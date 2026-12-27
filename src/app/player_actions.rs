//! Client interaction adapters and presentation around shared engine operations.
use super::*;
use voxelcraft::commands::riding::Camera;
use voxelcraft::session::PlayerSession;
use voxelcraft::spectating::{self, Seen};

impl Game {
    pub(super) fn target(&self) -> Option<(glam::IVec3, glam::IVec3)> {
        self.session.block_target_with(&self.world, self.body.actions.selected)
    }

    /// `LocalPlayer.pick` for the keyboard player (`None`) or a named
    /// view. An entity beyond the shorter entity reach still hides a block.
    pub(super) fn entity_before_block(&self, session: &PlayerSession, me: Option<&str>) -> Option<Seen<()>> {
        let host = (self.host_present() && me.is_some()).then_some(&self.session);
        let agents = self.agents.players.iter().filter(|(n, b)| b.active && Some(n.as_str()) != me);
        let others = host.into_iter().chain(agents.map(|(_, b)| &b.agent.session)).map(|s| ((), s));
        let selected =
            me.and_then(|n| self.agents.players.get(n)).map_or(self.body.actions.selected, |bot| bot.agent.selected);
        spectating::seen_with_light(&self.world, &self.mobs.entities, session, others, session.holds_light(selected))
    }

    /// Java 26.4.1's `GameRenderer.shouldRenderBlockOutline` and
    /// `LevelExtractor.extractBlockOutline`, once for each local view.
    pub(super) fn block_outline(&self, me: Option<&str>) -> Option<crate::render::selection::Outline> {
        if !self.show_hud {
            return None;
        }
        let (session, selected) = match me {
            None => (&self.session, self.body.actions.selected),
            Some(name) => {
                let a = &self.agents.players.get(name)?.agent;
                (&a.session, a.selected)
            }
        };
        let (p, _) = session.block_target_with(&self.world, selected)?;
        if !self.world.border.contains_block(p) {
            return None;
        }
        let visible = match session.mode {
            GameMode::Adventure => {
                // Only the main hand's predicates matter to the renderer.
                let hand = session.inventory.get(selected)?.extra?;
                hand.can_break.as_ref().is_some_and(|test| test.test_at(&self.world, p))
                    || hand.can_place_on.as_ref().is_some_and(|test| test.test_at(&self.world, p))
            }
            GameMode::Spectator => match session.camera {
                None => self.spectator_block(session),
                // A remote player has mayBuild on the client. A non-player
                // camera never draws a block outline.
                Some(camera) => matches!(camera, Camera::Player(_)),
            },
            _ => true,
        };
        (visible && self.entity_before_block(session, me).is_none())
            .then(|| crate::render::selection::Outline::new(&self.world, p))
    }

    /// Torch light at a point, 0..1, for lighting things drawn outside the
    /// chunk meshes.
    pub(super) fn torch_light(&self, p: glam::DVec3) -> f32 {
        self.world.block_light(p.floor().as_ivec3()) as f32 / 15.0
    }

    /// The item in the selected hotbar slot.
    pub(super) fn held_item(&self) -> Option<Item> {
        self.session.inventory.get(self.body.actions.selected).map(|s| s.item)
    }

    /// Popup and sound for a held tool that just broke.
    pub(super) fn tool_broke(&mut self, held: Item) {
        self.show_popup(&format!("{} broke", capitalize(held.name())));
        // `onEquippedItemBroken`: `ITEM_BREAK` at the player (R16).
        let at = self.session.player.pos;
        self.audio.play_event(voxelcraft::event_cues::Cue::ItemBreak, Some(at), None);
    }
}
