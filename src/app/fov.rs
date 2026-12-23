//! The field of view the world is drawn with (`Camera.calculateFov`).

use super::Game;
use super::view::View;
use voxelcraft::atmosphere::Medium;
use voxelcraft::camera::{HUD_FOV, death_or_fluid_fov, view_fov};
use voxelcraft::simulation::survival::Vitals;

impl Game {
    /// This frame's vertical fields of view in degrees for the player with
    /// `vitals` whose eye is in `medium`: the world's, at most
    /// [`voxelcraft::camera::MAX_FOV`] (Java 26.4.1, v1.13 Track 2), and the
    /// hands' (`Camera.calculateHudFov`), which only death and fluids change.
    pub(super) fn view_fov(&self, view: &View, vitals: &Vitals, medium: Medium, alpha: f32) -> (f32, f32) {
        let death = vitals.death_time().map(|t| t * 20.0 + alpha);
        let fluid = matches!(medium, Medium::Water | Medium::Lava);
        let through = |fov| death_or_fluid_fov(fov, death, fluid, self.settings.fov_effects);
        let fov = through(view_fov(self.settings.fov, view.fov.at(alpha)));
        view.drawn_fov.set(Some(fov));
        (fov, through(HUD_FOV))
    }
}

#[cfg(test)]
mod tests {
    use crate::app::server::tests::open_test_server;
    use glam::IVec3;
    use voxelcraft::physics::BlockSource;
    use voxelcraft::player::MoveInput;
    use voxelcraft::simulation::effects::Effect;
    use voxelcraft::world::block::Block;

    /// Loaded everywhere: a player only ticks in a loaded chunk.
    struct Air;
    impl BlockSource for Air {
        fn block(&self, _: IVec3) -> Option<Block> {
            Some(Block::AIR)
        }
    }

    /// Java 26.4.1 (MC-313903): speed widens the view to 135 degrees and no
    /// further, for the world and for the locator bar drawn over it.
    #[test]
    fn a_fast_player_sees_at_most_135_degrees() {
        let (mut game, dir) = open_test_server("view-fov");
        game.settings.fov = 110.0;
        let fov = |game: &crate::app::Game| {
            game.view_fov(&game.view, &game.session.vitals, voxelcraft::atmosphere::Medium::Air, 1.0).0
        };
        assert_eq!(fov(&game), 110.0, "standing");
        game.session.vitals.effects.add(Effect::Speed, 9, 600);
        game.session.player.apply_effects(&game.session.vitals.effects);
        for _ in 0..20 {
            game.session.player.tick(MoveInput::default(), &Air);
            game.tick_views();
        }
        assert_eq!(game.view.fov.at(1.0), 1.5, "the modifier's own limit");
        assert_eq!(fov(&game), 135.0);
        assert_eq!(game.host_bar_view().camera.fov, 135.0, "the locator bar");
        // Below the limit nothing changes, nor with FOV Effects turned down.
        game.settings.fov = 70.0;
        assert_eq!(fov(&game), 105.0);
        game.settings.fov = 110.0;
        game.settings.fov_effects = 0.0;
        for _ in 0..20 {
            game.tick_views();
        }
        assert!((fov(&game) - 110.0).abs() < 1e-3);
        assert!((game.host_bar_view().camera.fov - 110.0).abs() < 1e-3);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}
