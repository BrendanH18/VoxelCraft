//! v1.14 Track 19: who holds the rod each fishing line runs to, for this
//! window's view and each split-screen seat's, and the light what flies is
//! drawn in.

use glam::{DVec3, Vec3};
use voxelcraft::entity::PlayerId;
use voxelcraft::entity::draw_distance::DrawDistance;
use voxelcraft::entity::model::flying::line::{self, Angler, InHand};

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
    /// view of the player `seen_by`, from `camera` and as far as `draw`,
    /// has them. `in_hand` is that view while it is in first person, where
    /// the rod is held before the camera.
    pub(super) fn fishing_lines(
        &self,
        seen_by: PlayerId,
        in_hand: Option<&InHand>,
        (camera, draw): (DVec3, &DrawDistance),
        alpha: f64,
    ) -> Vec<(DVec3, DVec3)> {
        let own = self.own_id();
        let tip = |owner: PlayerId| {
            let angler = if owner == own {
                if !self.host_present() {
                    return None;
                }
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
        let places = hooks.iter().map(|b| (b.previous_pos.lerp(b.pos, alpha), b.owner));
        places.filter(|b| line::in_range(b.0, camera, draw)).filter_map(|(at, owner)| Some((at, tip(owner)?))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::agents::Bot;
    use super::super::server::tests::open_test_server;
    use super::*;
    use voxelcraft::agent::Agent;
    use voxelcraft::entity::in_flight::InFlight;
    use voxelcraft::inventory::Stack;
    use voxelcraft::item::Item;

    fn hook(whose: &str, at: DVec3) -> InFlight {
        InFlight { what: format!("fishing_bobber:{whose}"), at, dir: DVec3::X, burning: false }
    }

    fn near(a: DVec3, b: DVec3) {
        assert!((a - b).length() < 1e-4, "{a} {b}");
    }

    /// `getPlayerHandPos` from outside, for a body facing east with the rod
    /// in its right hand.
    fn beside(feet: DVec3, eye: f64) -> DVec3 {
        feet + DVec3::new(0.8, eye - 0.45, 0.35)
    }

    /// The host and a seat of the split screen each fish, and each sees
    /// both lines: its own from the rod before its eyes, the other's from
    /// beside their body.
    #[test]
    fn each_view_ties_the_lines_to_the_right_rods() {
        let (mut game, dir) = open_test_server("fishing-lines");
        game.server = None;
        let at = DVec3::new(0.5, 90.0, 0.5);
        let rod = Some(Stack::new(Item::FISHING_ROD, 1));
        game.agents.insert("Alex".into(), Agent::new(at + DVec3::X * 6.0));
        let alex: &mut Bot = game.agents.players.get_mut("Alex").unwrap();
        alex.active = true;
        let selected = alex.agent.selected;
        alex.agent.inventory.slots[selected] = rod;
        alex.agent.previous_pos = alex.agent.player.pos;
        alex.agent.player.animation.body_yaw = 0.0;
        let (id, their_eye) = (alex.agent.session.id, alex.agent.player.eye());
        let slot = game.body.actions.selected;
        game.session.inventory.slots[slot] = rod;
        game.session.player.pos = at;
        game.session.player.animation.body_yaw = 0.0;
        let eye = game.session.player.eye();
        game.rendered_eye = eye;
        let own = game.own_id();
        assert_eq!(own, game.session.id);
        let hooks = [hook("", at + DVec3::Z * 5.0), hook("Alex", at + DVec3::Z * 9.0)];
        let unknown = game.mobs.entities.hold_in_flight(&hooks, |name| if name == "Alex" { id } else { own });
        assert!(unknown.is_empty());
        let tall = eye.y - at.y;
        let view = |eye: DVec3| InHand { eye, forward: Vec3::X, fov: 70.0, aspect: 1.6 };

        let everything = DrawDistance::fog_only(1000.0);
        let near_by = (eye, &everything);

        // Both in third person.
        let lines = game.fishing_lines(own, None, near_by, 1.0);
        assert_eq!(lines.iter().map(|l| l.0).collect::<Vec<_>>(), hooks.each_ref().map(|h| h.at));
        near(lines[0].1, beside(at, tall));
        near(lines[1].1, beside(at + DVec3::X * 6.0, tall));
        // The host's own view, then Alex's.
        let lines = game.fishing_lines(own, Some(&view(eye)), near_by, 1.0);
        assert!((lines[0].1 - eye).length() < 1.0 && lines[0].1.x > eye.x + 0.5, "before its eyes");
        near(lines[1].1, beside(at + DVec3::X * 6.0, tall));
        let lines = game.fishing_lines(id, Some(&view(their_eye)), near_by, 1.0);
        near(lines[0].1, beside(at, tall));
        assert!((lines[1].1 - their_eye).length() < 1.0 && lines[1].1.x > their_eye.x + 0.5);

        // A seat's view half the window's height has the line where the
        // whole window has it, and a view narrower than it further in.
        let (width, height) = game.renderer.size();
        let aspect = |width, height| game.in_hand(eye, Vec3::X, &Viewport { x: 0, y: 0, width, height }).aspect;
        assert_eq!(aspect(width, height / 2), aspect(width, height));
        assert!(aspect(width / 2, height) < aspect(width, height));

        // The line is part of its hook's drawing, so it stops where that
        // does: 64 blocks from the camera, and four chunks from the player
        // the view is for (`FishingHookRenderer`, `EntityTypes`).
        let view = DrawDistance::new(at, 16, 1000.0, 1000.0);
        let count = |camera: DVec3, view: &DrawDistance| game.fishing_lines(own, None, (camera, view), 1.0).len();
        assert_eq!(count(at, &view), 2);
        assert_eq!(count(at - DVec3::Z * 58.0, &view), 1, "Alex's hook is 67 blocks off");
        assert_eq!(count(at - DVec3::Z * 60.0, &view), 0);
        let elsewhere = DrawDistance::new(at - DVec3::X * 65.0, 16, 1000.0, 1000.0);
        assert_eq!(count(at, &elsewhere), 0, "never sent to a player more than four chunks away");
        // Fog hides neither end's line.
        let foggy = DrawDistance::new(at, 16, 4.0, 4.0);
        assert_eq!(count(at, &foggy), 2);

        // Whoever left takes their line with them.
        game.agents.players.get_mut("Alex").unwrap().active = false;
        assert_eq!(game.fishing_lines(own, None, near_by, 1.0).len(), 1);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Java's rod is `fishing_rod/cast` wherever the stack that holds the
    /// line is drawn for its player, so in the hotbar and the inventory too
    /// (`Hud.extractSlot`, `AbstractContainerScreen.extractSlot`).
    #[test]
    fn the_rod_whose_line_is_out_shows_cast_in_its_slot() {
        let (mut game, dir) = open_test_server("cast-rod-slots");
        let rod = Some(Stack::new(Item::FISHING_ROD, 1));
        let selected = game.body.actions.selected;
        let layers = [Item::FISHING_ROD.flat_layer().unwrap(), voxelcraft::item::cast_rod_layer()];
        let shown = |game: &mut Game| {
            let (verts, ..) = game.build_ui(std::time::Instant::now());
            layers.map(|l| verts.iter().filter(|v| v.layer == f32::from(l)).count() / 6)
        };
        game.session.inventory = Default::default();
        game.session.inventory.slots[selected] = rod;
        game.session.inventory.slots[(selected + 1) % 9] = rod;
        assert_eq!(shown(&mut game), [2, 0], "both at rest");
        game.hand.fishing = true;
        assert_eq!(shown(&mut game), [1, 1], "the held one is cast");
        // The off-hand's only when the main hand has none.
        game.session.inventory.offhand = rod;
        assert_eq!(shown(&mut game), [2, 1]);
        game.session.inventory.slots[selected] = None;
        assert_eq!(shown(&mut game), [1, 1]);
        // The open inventory's slots too, over the same bar.
        game.inventory_open = true;
        assert_eq!(shown(&mut game), [2, 2]);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}
