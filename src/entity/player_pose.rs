//! Java player poses: shared hitbox, eye height and collision resolution
//! (Player.updatePlayerPose / EntityDimensions / getStandingEyeHeight).

use glam::DVec3;

use crate::physics::{self, BlockSource, Shape};
use crate::player::Player;

/// Effective pose after [`resolve_pose`]; crawling reuses [`PlayerPose::Swimming`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PlayerPose {
    #[default]
    Standing,
    Crouching,
    Swimming,
    /// v1.0 round 2 R1: `Pose.FALL_FLYING` (gliding), the swimming box.
    FallFlying,
    /// v1.0 round 2 R1: `Pose.SPIN_ATTACK` (Riptide), the swimming box.
    SpinAttack,
    /// v1.0 round 2 R1: `Pose.SLEEPING`, `LivingEntity.SLEEPING_DIMENSIONS`.
    Sleeping,
}

impl PlayerPose {
    // `Avatar.POSES` stores sizes and eye heights as floats; the double
    // bounding box and eye position widen them. Preserving that conversion
    // matters at splash-duration rounding boundaries and in tight gaps.
    pub const STANDING_HEIGHT: f64 = 1.8_f32 as f64;
    pub const CROUCH_HEIGHT: f64 = 1.5_f32 as f64;
    pub const SWIM_HEIGHT: f64 = 0.6_f32 as f64;
    pub const HALF_WIDTH: f64 = 0.6_f32 as f64 / 2.0;
    /// `EntityDimensions.fixed(0.2F, 0.2F).withEyeHeight(0.2F)`.
    pub const SLEEP_SIZE: f64 = 0.2_f32 as f64;
    pub const SLEEP_EYE: f64 = 0.2_f32 as f64;

    pub const STANDING_EYE: f64 = 1.62_f32 as f64;
    pub const CROUCH_EYE: f64 = 1.27_f32 as f64;
    pub const SWIM_EYE: f64 = 0.4_f32 as f64;

    pub fn height(self) -> f64 {
        match self {
            Self::Standing => Self::STANDING_HEIGHT,
            Self::Crouching => Self::CROUCH_HEIGHT,
            Self::Swimming | Self::FallFlying | Self::SpinAttack => Self::SWIM_HEIGHT,
            Self::Sleeping => Self::SLEEP_SIZE,
        }
    }

    pub fn eye_height(self) -> f64 {
        match self {
            Self::Standing => Self::STANDING_EYE,
            Self::Crouching => Self::CROUCH_EYE,
            Self::Swimming | Self::FallFlying | Self::SpinAttack => Self::SWIM_EYE,
            Self::Sleeping => Self::SLEEP_EYE,
        }
    }

    pub fn half_width(self) -> f64 {
        if self == Self::Sleeping { Self::SLEEP_SIZE / 2.0 } else { Self::HALF_WIDTH }
    }

    pub fn shape(self) -> Shape {
        Shape::new(self.half_width(), self.height())
    }

    /// HumanoidModel uses swimAmount while visually swimming (pose, not the sprint flag).
    pub fn visually_swimming(self) -> bool {
        self == Self::Swimming
    }

    pub fn crawling(self, in_water: bool) -> bool {
        self == Self::Swimming && !in_water
    }
}

/// Java `canPlayerFitWithinBlocksAndEntitiesWhen`: the pose's box,
/// deflated by `1.0E-7`, overlaps no block.
pub fn fits_at<W: BlockSource + ?Sized>(world: &W, pos: DVec3, pose: PlayerPose) -> bool {
    let (min, max) = pose.shape().aabb(pos);
    let inset = DVec3::splat(physics::JAVA_EPSILON);
    physics::no_collision(world, min + inset, max - inset)
}

/// Player pose checks retain the original entity context for conditional
/// scaffolding and powder-snow collision shapes; v1.0 round 2 R1: and see
/// the entities the player collides with and the world border
/// (`level.noCollision(this, box)`).
pub fn fits_player<W: BlockSource + ?Sized>(world: &W, player: &Player, pose: PlayerPose) -> bool {
    let (min, max) = pose.shape().aabb(player.pos);
    let inset = DVec3::splat(physics::JAVA_EPSILON);
    player.no_collision(world, min + inset, max - inset)
}

/// Java `Player.updatePlayerPose` when the swimming box fits at the feet.
pub fn resolve_pose<W: BlockSource + ?Sized>(player: &Player, world: &W, shift: bool) -> PlayerPose {
    if player.vehicle.is_some() {
        return PlayerPose::Standing;
    }
    if !fits_player(world, player, PlayerPose::Swimming) {
        return player.pose;
    }
    // `Player.getDesiredPose`. v1.0 round 2 R1: sleeping, gliding and the
    // Riptide spin have poses of their own (gliding used to take the
    // swimming pose, which made a glider count as crawling).
    let desired = if player.sleeping {
        PlayerPose::Sleeping
    } else if player.swimming {
        PlayerPose::Swimming
    } else if player.fall_flying {
        PlayerPose::FallFlying
    } else if player.spin_attack {
        PlayerPose::SpinAttack
    } else if shift && !player.flying {
        PlayerPose::Crouching
    } else {
        PlayerPose::Standing
    };
    // A spectator (`noclip`) takes its desired pose wherever it is.
    if player.noclip || fits_player(world, player, desired) {
        desired
    } else if fits_player(world, player, PlayerPose::Crouching) {
        PlayerPose::Crouching
    } else {
        PlayerPose::Swimming
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::physics::test_util::Grid;
    use crate::world::block::Block;
    use glam::IVec3;

    #[test]
    fn dimensions_match_java_entity_data() {
        assert_eq!(PlayerPose::Standing.shape().height, 1.8_f32 as f64);
        assert_eq!(PlayerPose::Crouching.shape().height, 1.5_f32 as f64);
        assert_eq!(PlayerPose::Swimming.shape().height, 0.6_f32 as f64);
        assert_eq!(PlayerPose::Standing.eye_height(), 1.62_f32 as f64);
        assert_eq!(PlayerPose::Crouching.eye_height(), 1.27_f32 as f64);
        assert_eq!(PlayerPose::Swimming.eye_height(), 0.4_f32 as f64);
    }

    #[test]
    fn one_block_gap_forces_swim_pose() {
        let mut world = Grid::flat(10);
        let base = DVec3::new(0.5, 10.0, 0.5);
        for x in -1..=1 {
            for z in -1..=1 {
                world.set(IVec3::new(x, 11, z), Block::STONE);
            }
        }
        let mut p = Player::new(base);
        p.pose = PlayerPose::Standing;
        p.pose = resolve_pose(&p, &world, false);
        assert_eq!(p.pose, PlayerPose::Swimming);
    }

    /// v1.0 round 2 R1: `Avatar.POSES` for gliding and the spin attack
    /// (0.6 by 0.6, eyes 0.4) and `SLEEPING_DIMENSIONS` (0.2 by 0.2, eyes 0.2).
    #[test]
    fn gliding_spinning_and_sleeping_take_javas_sizes() {
        for pose in [PlayerPose::FallFlying, PlayerPose::SpinAttack] {
            assert_eq!(
                (pose.shape().half_width, pose.height(), pose.eye_height()),
                (0.3_f32 as f64, 0.6_f32 as f64, 0.4_f32 as f64)
            );
            assert!(!pose.visually_swimming() && !pose.crawling(false));
        }
        let sleeping = PlayerPose::Sleeping;
        assert_eq!(
            (sleeping.shape().half_width * 2.0, sleeping.height(), sleeping.eye_height()),
            (0.2_f32 as f64, 0.2_f32 as f64, 0.2_f32 as f64)
        );
        let world = Grid::flat(10);
        let mut p = Player::new(DVec3::new(0.5, 10.0, 0.5));
        p.spin_attack = true;
        p.pose = resolve_pose(&p, &world, true);
        assert_eq!(p.pose, PlayerPose::SpinAttack, "the spin outranks sneaking");
        p.fall_flying = true;
        assert_eq!(resolve_pose(&p, &world, false), PlayerPose::FallFlying);
        p.sleeping = true;
        assert_eq!(resolve_pose(&p, &world, false), PlayerPose::Sleeping);
    }

    #[test]
    fn shift_resolves_to_crouch_when_it_fits() {
        let world = Grid::flat(10);
        let mut p = Player::new(DVec3::new(0.5, 10.0, 0.5));
        p.pose = resolve_pose(&p, &world, true);
        assert_eq!(p.pose, PlayerPose::Crouching);
    }
}
