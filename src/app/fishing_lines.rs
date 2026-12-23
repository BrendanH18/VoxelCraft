//! v1.14 Track 19: who holds the rod each fishing line runs to, for this
//! window's view and each split-screen seat's, and the light what flies is
//! drawn in.

use glam::{DVec3, Vec3};
use voxelcraft::entity::PlayerId;
use voxelcraft::entity::model::flying::line::{Angler, InHand};

use super::Game;
use crate::render::Viewport;

/// `LevelRenderer.getLightColor` at `pos` for the entity models: sky and
/// block light, 255 for 15.
pub(super) fn light_at(world: &crate::world::World, pos: DVec3) -> [u8; 2] {
    let sky = crate::entity::sky_light(world, pos).clamp(0.0, 1.0);
    [(sky * 255.0).round() as u8, world.block_light(pos.floor().as_ivec3()).min(15) * 17]
}

impl Game {
    /// This window's player among the entities: on a LAN guest, whose
    /// session counts as the host's own, the id the host gave it.
    pub(super) fn own_id(&self) -> PlayerId {
        if self.lan.client.is_some() { PlayerId(self.lan.id) } else { self.session.id }
    }

    /// A first-person view for [`Game::fishing_lines`]. The line ends at the
    /// same part of the view's width and the hand is drawn in the same place
    /// whatever that width is, so a split-screen view wider for its height
    /// than the window counts as the window's shape: the line stays at the
    /// rod.
    pub(super) fn in_hand(&self, eye: DVec3, forward: Vec3, vp: &Viewport) -> InHand {
        let (w, h) = self.renderer.size();
        InHand { eye, forward, fov: self.settings.fov, aspect: vp.aspect().min(w as f32 / h.max(1) as f32) }
    }

    /// Each hook's place and the tip of the rod its line runs to, as the
    /// view of the player `seen_by` has them. `in_hand` is that view while
    /// it is in first person, where the rod is held before the camera.
    pub(super) fn fishing_lines(&self, seen_by: PlayerId, in_hand: Option<&InHand>, alpha: f64) -> Vec<(DVec3, DVec3)> {
        let own = self.own_id();
        let tip = |owner: PlayerId| {
            let angler = if owner == own {
                let (session, selected) = (&self.session, self.body.actions.selected);
                let main = session.inventory.get(selected);
                let look = self.hand.appearance(&session.vitals, alpha, [None; 4], main, None);
                Angler {
                    player: &session.player,
                    feet: self.rendered_eye - (session.player.eye() - session.player.pos),
                    main,
                    left_handed: self.settings.left_handed,
                    swing: look.swing,
                }
            } else {
                let b = self.agents.players.values().find(|b| b.active && b.id == owner)?;
                let main = b.agent.session.inventory.get(b.agent.selected);
                let look = b.hand.appearance(&b.agent.session.vitals, alpha, [None; 4], main, None);
                Angler {
                    player: &b.agent.session.player,
                    feet: self.view_feet(&b.agent, alpha),
                    main,
                    left_handed: b.look.1,
                    swing: look.swing,
                }
            };
            Some(angler.rod_tip(in_hand.filter(|_| owner == seen_by)))
        };
        let hooks = &self.mobs.entities.bobbers;
        hooks.iter().filter_map(|b| Some((b.previous_pos.lerp(b.pos, alpha), tip(b.owner)?))).collect()
    }
}
