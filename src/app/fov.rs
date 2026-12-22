//! The field of view the world is drawn with (`Camera.calculateFov`).

use super::{Game, fov_effects};

impl Game {
    /// This frame's vertical field of view in degrees, at most
    /// [`voxelcraft::camera::MAX_FOV`] (Java 26.4.1, v1.13 Track 2).
    pub(super) fn view_fov(&self, alpha: f32) -> f32 {
        let modifier = if self.camera.first_person() && self.session.scoping() {
            // `getFieldOfViewModifier` returns the spyglass's 0.1
            // outright, ignoring FOV Effects.
            voxelcraft::content::spyglass::ZOOM_FOV_MODIFIER
        } else {
            fov_effects(
                self.session.player.fov_modifier(alpha) * (1.0 - 0.15 * self.bow_power().unwrap_or(0.0)),
                self.settings.fov_effects,
            )
        };
        voxelcraft::camera::view_fov(self.settings.fov, modifier)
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
        assert_eq!(game.view_fov(1.0), 110.0, "standing");
        game.session.vitals.effects.add(Effect::Speed, 9, 600);
        game.session.player.apply_effects(&game.session.vitals.effects);
        for _ in 0..20 {
            game.session.player.tick(MoveInput::default(), &Air);
        }
        assert_eq!(game.session.player.fov_modifier(1.0), 1.5, "the modifier's own limit");
        assert_eq!(game.view_fov(1.0), 135.0);
        assert_eq!(game.host_bar_view().camera.fov, 135.0, "the locator bar");
        // Below the limit nothing changes, nor with FOV Effects turned down.
        game.settings.fov = 70.0;
        assert_eq!(game.view_fov(1.0), 105.0);
        game.settings.fov = 110.0;
        game.settings.fov_effects = 0.0;
        assert_eq!(game.view_fov(1.0), 110.0);
        assert_eq!(game.host_bar_view().camera.fov, 110.0);
        drop(game);
        let _ = std::fs::remove_dir_all(dir);
    }
}
