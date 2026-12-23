//! Per-view Java camera modes and eight-probe third-person clipping.
use glam::{DVec3, IVec3, Mat4, Vec3};

/// `Attributes.CAMERA_DISTANCE`'s default (`Camera.DEFAULT_CAMERA_DISTANCE`).
pub const CAMERA_DISTANCE: f64 = 4.0;
/// `HappyGhast.createAttributes`: `CAMERA_DISTANCE` 8.
pub const HAPPY_GHAST_CAMERA_DISTANCE: f64 = 8.0;

use crate::physics::{BlockSource, ray_aabb, ray_shape};
use crate::world::block::Block;

/// Java 26.4.1's `Camera.MAX_FOV`, in degrees (v1.13 Track 2).
pub const MAX_FOV: f32 = 135.0;

/// `Camera.calculateFov`: the FOV option in degrees times the gameplay
/// modifier (speed, flying, the bow, FOV Effects), at most [`MAX_FOV`].
/// Before 26.4.1 Quake Pro reached 165 degrees at full speed, where the near
/// plane is wide enough to cut into a wall the player touches (MC-313903).
pub fn view_fov(option: f32, modifier: f32) -> f32 {
    (option * modifier).min(MAX_FOV)
}

/// v1.14 Track 7: `Camera.BASE_HUD_FOV`: what hands and screen effects are
/// drawn with, whatever the FOV option says.
pub const HUD_FOV: f32 = 70.0;

/// v1.14 Track 7: `Camera`'s eased field-of-view modifier. Each view keeps
/// its own, because what it eases towards is what that view shows (a
/// spyglass only narrows a first-person one).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FovModifier {
    old: f32,
    now: f32,
}

impl Default for FovModifier {
    fn default() -> Self {
        Self { old: 1.0, now: 1.0 }
    }
}

impl FovModifier {
    /// `tickFov`: halfway to `target` each tick, then kept within 0.1 to
    /// 1.5. The target has FOV Effects in it already, so the limit is on
    /// what is shown.
    pub fn tick(&mut self, target: f32) {
        self.old = self.now;
        self.now = (self.now + (target - self.now) * 0.5).clamp(0.1, 1.5);
    }

    /// The modifier `alpha` (0 to 1) of the way through the tick.
    pub fn at(&self, alpha: f32) -> f32 {
        self.old + (self.now - self.old) * alpha.clamp(0.0, 1.0)
    }
}

/// The FOV Effects option (`fovEffectScale`, 0 to 1) on `modifier`:
/// `Mth.lerp(effectScale, 1, modifier)`.
pub fn fov_effects(modifier: f32, scale: f32) -> f32 {
    1.0 + (modifier - 1.0) * scale
}

/// v1.14 leftovers: what `Camera.tickFov` asks the other player a spectator
/// sees through (a `RemotePlayer`): its synced movement speed, with its
/// sprint and effects in it, and what it uses. Nobody is told that it flies.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeenPlayer {
    /// `Attributes.MOVEMENT_SPEED`.
    pub speed: f32,
    pub using: Option<crate::content::item_use::Using>,
}

/// v1.14 Track 7: `AbstractClientPlayer.getFieldOfViewModifier`: speed and
/// flight, a bow's zoom by the square of its draw over a second, and a
/// spyglass in first person, which ignores FOV Effects. Through another
/// player's eyes, all of it is theirs.
pub fn fov_target(
    player: &crate::player::Player,
    using: Option<crate::content::item_use::Using>,
    first_person: bool,
    effect_scale: f32,
) -> f32 {
    use crate::content::item_use::UseAnimation;
    let using = match player.spectated_eye {
        None => using,
        Some(_) => player.spectated_player.and_then(|seen| seen.using),
    };
    let mut modifier = player.speed_fov();
    match using {
        Some(u) if u.animation == UseAnimation::Bow => {
            let drawn = (u.ticks as f32 / 20.0).min(1.0);
            modifier *= 1.0 - drawn * drawn * 0.15;
        }
        Some(u) if u.animation == UseAnimation::Spyglass && first_person => {
            return crate::content::spyglass::ZOOM_FOV_MODIFIER;
        }
        _ => {}
    }
    fov_effects(modifier, effect_scale)
}

/// v1.14 Track 7: `Camera.modifyFovBasedOnDeathOrFluid`: the view closes in
/// over the second after death (`death_ticks`, with the partial tick), and
/// water and lava narrow it by a seventh. `fov` is in degrees; the hands'
/// own goes through this as well.
pub fn death_or_fluid_fov(fov: f32, death_ticks: Option<f32>, in_fluid: bool, effect_scale: f32) -> f32 {
    let mut fov = fov;
    if let Some(ticks) = death_ticks {
        let zoom = (1.0 - 500.0 / (ticks.min(20.0) + 500.0)) * 2.0 + 1.0;
        fov /= fov_effects(zoom, effect_scale);
    }
    if in_fluid {
        fov *= fov_effects(0.857_142_87, effect_scale);
    }
    fov
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraMode {
    #[default]
    First,
    Third,
    Front,
}

impl CameraMode {
    pub fn cycle(&mut self) {
        *self = match self {
            Self::First => Self::Third,
            Self::Third => Self::Front,
            Self::Front => Self::First,
        };
    }

    pub fn first_person(self) -> bool {
        self == Self::First
    }

    /// Front view reverses both yaw and pitch, exactly opposite the player's
    /// look direction. Picking/movement still use the player's original look.
    pub fn view(self, world: &impl BlockSource, eye: DVec3, look: Vec3) -> (DVec3, Vec3) {
        self.view_at(world, eye, look, CAMERA_DISTANCE)
    }

    /// [`Self::view`] with a third-person distance (`camera_distance`; see
    /// `Entities::camera_distance` for a rider).
    pub fn view_at(self, world: &impl BlockSource, eye: DVec3, look: Vec3, distance: f64) -> (DVec3, Vec3) {
        let forward = if self == Self::Front { -look } else { look };
        if self.first_person() {
            return (eye, forward);
        }
        let backward = -forward.as_dvec3();
        (eye + backward * max_zoom(world, eye, backward, distance), forward)
    }
}

/// v1.0 round 2 R1: `Camera.setup` for a sleeper in first person (a detached
/// camera ignores the bed): turned to the bed's orientation less a half turn
/// (`getBedOrientation().toYRot() - 180`, south without one), level, and
/// moved 0.15 up. Returns the eye's offset and the view direction.
pub fn sleeping_view(player: &crate::player::Player, first_person: bool) -> Option<(DVec3, Vec3)> {
    if !player.sleeping || !first_person {
        return None;
    }
    // Facing the bed's foot from its head; Java's yRot 0 looks south (+Z).
    let forward = player.bed_facing.map_or(Vec3::Z, |f| -f.offset().as_vec3());
    Some((DVec3::Y * 0.15_f32 as f64, forward))
}

/// Java Camera.getMaxZoom probes all corners of a +/-0.1-block eye cube,
/// clipping visual block shapes and ignoring fluids. Use the ray distance
/// as an additional conservative bound: Java's Euclidean hit-to-eye distance
/// can put a corner marginally through a surface at shallow angles.
pub fn max_zoom(world: &impl BlockSource, eye: DVec3, backward: DVec3, desired: f64) -> f64 {
    let mut distance = desired;
    for i in 0..8 {
        let offset = DVec3::new(
            if i & 1 == 0 { -0.1 } else { 0.1 },
            if i & 2 == 0 { -0.1 } else { 0.1 },
            if i & 4 == 0 { -0.1 } else { 0.1 },
        );
        if let Some(t) = clip(world, eye + offset, backward, distance) {
            let hit = eye + offset + backward * t;
            distance = distance.min(hit.distance(eye)).min((t - 1e-4).max(0.0));
        }
    }
    distance
}

/// v1.0 Track 9: blocks whose `getVisualShape` is empty, which the
/// camera's `ClipContext.Block.VISUAL` ray passes through: `TransparentBlock`
/// (glass, stained and tinted glass, copper grates), `IronBarsBlock` (iron
/// and copper bars, glass panes) and powder snow.
pub fn see_through(b: Block) -> bool {
    use crate::world::block::Shaped;
    [b, b.canonical()].into_iter().any(|b| {
        b == Block::GLASS
            || b.stained_glass_color().is_some()
            || b == crate::world::stone_blocks::TINTED_GLASS
            || crate::world::copper::self_culls(b.0)
            || b == crate::world::scaffolding::POWDER_SNOW
            || matches!(b.shaped(), Some(Shaped::Pane))
    })
}

/// DDA traversal: at most a handful of block lookups for the four-block ray,
/// with the cell below also checked for shapes extending above their cell.
fn clip(world: &impl BlockSource, origin: DVec3, dir: DVec3, max: f64) -> Option<f64> {
    let mut cell = origin.floor().as_ivec3();
    let step = dir.signum().as_ivec3();
    let inv = dir.abs().map(|v| if v > 1e-12 { v.recip() } else { f64::INFINITY });
    let frac = origin - origin.floor();
    let mut next = DVec3::ZERO;
    for axis in 0..3 {
        next[axis] = if inv[axis].is_infinite() {
            f64::INFINITY
        } else {
            (if dir[axis] > 0.0 { 1.0 - frac[axis] } else { frac[axis] }) * inv[axis]
        };
    }
    let mut traveled = 0.0;
    while traveled <= max {
        let mut hit: Option<f64> = None;
        for at in [cell, cell - IVec3::Y] {
            let t = match world.block(at) {
                Some(b) if !b.is_solid() || see_through(b) => None,
                Some(b) if b.kind() == crate::world::block::RenderKind::Shaped => {
                    ray_shape(world, at, origin, dir).map(|(t, _)| t)
                }
                Some(b) => ray_aabb(origin, dir, at.as_dvec3(), at.as_dvec3() + DVec3::new(1.0, b.height(), 1.0)),
                // The camera must also stop at the streaming boundary.
                None => ray_aabb(origin, dir, at.as_dvec3(), at.as_dvec3() + DVec3::ONE),
            };
            if let Some(t) = t.filter(|&t| t <= max) {
                hit = Some(hit.map_or(t, |old| old.min(t)));
            }
        }
        if hit.is_some() {
            return hit;
        }
        let axis = if next.x < next.y && next.x < next.z {
            0
        } else if next.y < next.z {
            1
        } else {
            2
        };
        traveled = next[axis];
        next[axis] += inv[axis];
        cell[axis] += step[axis];
    }
    None
}

/// GameRenderer.bobView: applied before camera rotation, in view space.
/// Java intentionally extrapolates walkDist by the current tick delta.
pub fn bob_view(walk: &crate::entity::player_model::WalkAnimation, alpha: f32) -> Mat4 {
    let phase = -(walk.walk_dist + (walk.walk_dist - walk.previous_walk_dist) * alpha) * std::f32::consts::PI;
    let bob = walk.previous_bob + (walk.bob - walk.previous_bob) * alpha;
    Mat4::from_translation(Vec3::new(phase.sin() * bob * 0.5, -(phase.cos() * bob).abs(), 0.0))
        * Mat4::from_rotation_z((phase.sin() * bob * 3.0).to_radians())
        * Mat4::from_rotation_x(((phase - 0.2).cos() * bob).abs() * 5f32.to_radians())
}

/// GameRenderer.bobHurt: a ten-tick hurt interval, quartic envelope and
/// fourteen-degree directional tilt scaled by the Damage Tilt option
/// (`damageTiltStrength`, 0..1), plus the twenty-tick death roll, which the
/// option leaves alone as in Java.
pub fn bob_hurt(since_damage: f32, death: Option<f32>, direction: f32, damage_tilt: f32) -> Mat4 {
    let roll = death.map_or(0.0, |t| (40.0 - 8000.0 / ((t * 20.0).min(20.0) + 200.0)).to_radians());
    let remaining = (1.0 - since_damage / 0.5).clamp(0.0, 1.0);
    let tilt = -(remaining.powi(4) * std::f32::consts::PI).sin() * 14f32.to_radians() * damage_tilt;
    Mat4::from_rotation_z(roll)
        * Mat4::from_rotation_y(-direction)
        * Mat4::from_rotation_z(tilt)
        * Mat4::from_rotation_y(direction)
}

pub fn view_effect(
    player: &crate::player::Player,
    vitals: &crate::simulation::survival::Vitals,
    alpha: f32,
    bobbing: bool,
    damage_tilt: f32,
) -> Mat4 {
    let elapsed = vitals.since_damage() + alpha * 0.05;
    let death = vitals.death_time().map(|t| t + alpha * 0.05);
    let hurt = bob_hurt(elapsed, death, player.animation.hurt_direction, damage_tilt);
    // v1.0 Track 9: `GameRenderer.bobView` runs whenever the option is on;
    // swimming and riding ease or drop the bob itself (`updateBob`,
    // `resetBob`). A dead player isn't ticked here, so its bob stops.
    if bobbing && !vitals.is_dead() { hurt * bob_view(&player.animation, alpha) } else { hurt }
}

/// GameRenderer.renderLevel's nausea and portal warp: the view squeezed
/// along an axis that turns with `angle_degrees`. `intensity` is the
/// stronger of the two effects times the square of the Distortion Effects
/// option; zero leaves the view alone.
pub fn spin_warp(intensity: f32, angle_degrees: f32) -> Mat4 {
    if intensity <= 0.0 {
        return Mat4::IDENTITY;
    }
    let skew = (5.0 / (intensity * intensity + 5.0) - intensity * 0.04).powi(2);
    let axis = Vec3::new(0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2);
    let angle = angle_degrees.to_radians();
    Mat4::from_axis_angle(axis, angle)
        * Mat4::from_scale(Vec3::new(1.0 / skew, 1.0, 1.0))
        * Mat4::from_axis_angle(axis, -angle)
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Grid(Vec<(IVec3, Block)>);
    impl BlockSource for Grid {
        fn block(&self, p: IVec3) -> Option<Block> {
            Some(self.0.iter().find(|(at, _)| *at == p).map_or(Block::AIR, |(_, b)| *b))
        }
    }

    /// Java 26.4.1's `Camera.MAX_FOV` and MC-313903: running over soul soil
    /// in Soul Speed boots beside a wall. The near plane (`PROJECTION_Z_NEAR`)
    /// has to stay inside the player's own half width, or it cuts the wall.
    #[test]
    fn the_near_plane_stays_inside_a_running_player_at_quake_pro() {
        use crate::player::{HALF_WIDTH, MoveInput, Player};
        struct Soul;
        impl BlockSource for Soul {
            fn block(&self, p: IVec3) -> Option<Block> {
                Some(if p.y < 64 { crate::world::nether_biome_blocks::SOUL_SOIL } else { Block::AIR })
            }
        }
        let mut player = Player::new(DVec3::new(0.5, 64.0, 0.5));
        player.soul.set_level(3);
        for _ in 0..40 {
            player.tick(MoveInput { forward: 1.0, sprint: true, ..MoveInput::default() }, &Soul);
        }
        assert!(player.soul.active && player.sprinting);
        let mut eased = FovModifier::default();
        for _ in 0..40 {
            eased.tick(fov_target(&player, None, true, 1.0));
        }
        let modifier = eased.at(1.0);
        // How far the plane's corners are from the eye at 16:9: the most it
        // can reach sideways, looking any way.
        let reach = |fov: f32| {
            let half = (f64::from(fov) / 2.0).to_radians().tan() * 0.05;
            (half * 16.0 / 9.0).hypot(half).hypot(0.05)
        };
        assert!(reach(110.0 * modifier) > HALF_WIDTH, "26.4 cut the wall at {} degrees", 110.0 * modifier);
        assert_eq!(view_fov(110.0, modifier), 135.0);
        assert!(reach(MAX_FOV) < HALF_WIDTH);
        assert_eq!(view_fov(90.0, 1.5), 135.0);
        assert_eq!(view_fov(89.0, 1.5), 133.5, "nothing below the limit changes");
        assert_eq!(view_fov(110.0, 0.1), 110.0 * 0.1);
    }

    /// `getFieldOfViewModifier`: a bow by the square of its draw, a
    /// spyglass outright (in first person only), both eased by `tickFov`.
    #[test]
    fn bows_and_spyglasses_narrow_the_view() {
        use crate::content::item_use::{UseAnimation, Using};
        let player = crate::player::Player::new(DVec3::ZERO);
        let using = |animation, ticks| Some(Using { animation, off: false, ticks, duration: 72_000 });
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-5, "{a} for {b}");
        let bow = |ticks, scale| fov_target(&player, using(UseAnimation::Bow, ticks), true, scale);
        near(bow(0, 1.0), 1.0);
        near(bow(10, 1.0), 1.0 - 0.25 * 0.15);
        near(bow(20, 1.0), 0.85);
        near(bow(200, 1.0), 0.85);
        near(bow(20, 0.0), 1.0);
        near(bow(20, 0.5), 0.925);
        let glass = using(UseAnimation::Spyglass, 1);
        near(fov_target(&player, glass, true, 0.0), 0.1);
        near(fov_target(&player, glass, false, 1.0), 1.0);
        // The glass eases in: half the way each tick.
        let mut eased = FovModifier::default();
        eased.tick(0.1);
        near(eased.at(0.0), 1.0);
        near(eased.at(1.0), 0.55);
        eased.tick(0.1);
        near(eased.at(1.0), 0.325);
        // The limit is on the eased value, after FOV Effects.
        let mut fast = FovModifier::default();
        for _ in 0..30 {
            fast.tick(fov_effects(3.0, 0.2));
        }
        near(fast.at(1.0), 1.4);
        for _ in 0..30 {
            fast.tick(3.0);
        }
        near(fast.at(1.0), 1.5);
    }

    /// `modifyFovBasedOnDeathOrFluid`, with its own numbers.
    #[test]
    fn death_and_fluids_narrow_the_view() {
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-3, "{a} for {b}");
        near(death_or_fluid_fov(70.0, None, false, 1.0), 70.0);
        near(death_or_fluid_fov(70.0, None, true, 1.0), 60.0);
        near(death_or_fluid_fov(70.0, None, true, 0.0), 70.0);
        // Twenty ticks after death: 1 + 2 x (1 - 500/520).
        near(death_or_fluid_fov(70.0, Some(20.0), false, 1.0), 70.0 / 1.076_923);
        near(death_or_fluid_fov(70.0, Some(90.0), false, 1.0), 70.0 / 1.076_923);
        near(death_or_fluid_fov(70.0, Some(0.0), false, 1.0), 70.0);
    }

    #[test]
    fn damage_tilt_scales_the_hurt_roll_but_not_the_death_roll() {
        let roll = |m: Mat4| m.transform_vector3(Vec3::X).y;
        let full = roll(bob_hurt(0.2, None, 0.0, 1.0));
        assert!(full.abs() > 0.05);
        assert!((roll(bob_hurt(0.2, None, 0.0, 0.5)) - full / 2.0).abs() < 0.02);
        assert_eq!(bob_hurt(0.2, None, 0.0, 0.0), Mat4::IDENTITY);
        let dying = roll(bob_hurt(1.0, Some(1.0), 0.0, 0.0));
        assert!(dying.abs() > 0.05, "the death roll (3.6 degrees) stays at Damage Tilt OFF");
    }

    #[test]
    fn spin_warp_is_off_without_intensity_and_squeezes_with_it() {
        assert_eq!(spin_warp(0.0, 30.0), Mat4::IDENTITY);
        let m = spin_warp(1.0, 0.0);
        // Unrotated, the squeeze stretches x by 1 / skew.
        let skew = (5.0f32 / 6.0 - 0.04).powi(2);
        assert!((m.transform_vector3(Vec3::X).x - 1.0 / skew).abs() < 1e-4);
        assert!((m.transform_vector3(Vec3::Y) - Vec3::Y).length() < 1e-5);
    }

    #[test]
    fn cycle_and_front_pitch_are_per_view() {
        let world = Grid(vec![]);
        let mut mode = CameraMode::default();
        mode.cycle();
        assert_eq!(mode, CameraMode::Third);
        let look = Vec3::new(1., 0.5, 0.).normalize();
        let (back, f) = mode.view(&world, DVec3::ZERO, look);
        assert_eq!(f, look);
        assert!((back.length() - 4.).abs() < 1e-6);
        mode.cycle();
        let (front, f) = mode.view(&world, DVec3::ZERO, look);
        assert_eq!(f, -look);
        assert!((front + back).length() < 1e-6);
        mode.cycle();
        assert_eq!(mode, CameraMode::First);
    }
    /// v1.0 Track 9: Java's camera looks through glass, panes, bars and
    /// powder snow (empty visual shapes) and backs off further on a happy
    /// ghast (`camera_distance` 8).
    #[test]
    fn camera_passes_glass_and_bars_and_rides_further_on_a_happy_ghast() {
        let eye = DVec3::new(0.5, 0.5, 0.5);
        for b in [Block::GLASS, Block::IRON_BARS, crate::world::stone_blocks::TINTED_GLASS] {
            assert!(see_through(b), "{b:?}");
            let world = Grid(vec![(IVec3::new(2, 0, 0), b)]);
            assert_eq!(max_zoom(&world, eye, DVec3::X, 4.), 4., "{b:?}");
        }
        assert!(!see_through(Block::STONE));
        let wall = Grid(vec![(IVec3::new(10, 0, 0), Block::STONE)]);
        assert_eq!(CameraMode::Third.view_at(&wall, eye, -Vec3::X, HAPPY_GHAST_CAMERA_DISTANCE).0.x, 8.5);
        assert_eq!(CameraMode::Third.view(&wall, eye, -Vec3::X).0.x, 4.5);
    }
    #[test]
    fn eight_probes_catch_a_corner_missed_by_the_centre_ray() {
        let world = Grid(vec![(IVec3::new(2, 1, 0), Block::STONE)]);
        let eye = DVec3::new(0., 0.95, 0.5);
        assert!(clip(&world, eye, DVec3::X, 4.).is_none());
        let d = max_zoom(&world, eye, DVec3::X, 4.);
        assert!((d - 1.8999).abs() < 1e-4, "{d}");
    }
    #[test]
    fn slabs_clip_their_shape_and_fluids_do_not_clip() {
        let world = Grid(vec![(IVec3::new(2, 0, 0), Block::STONE_SLAB)]);
        assert_eq!(max_zoom(&world, DVec3::new(0., 0.8, 0.5), DVec3::X, 4.), 4.);
        assert!(max_zoom(&world, DVec3::new(0., 0.3, 0.5), DVec3::X, 4.) < 2.);
        let world = Grid(vec![(IVec3::new(2, 0, 0), Block::WATER)]);
        assert_eq!(max_zoom(&world, DVec3::new(0., 0.3, 0.5), DVec3::X, 4.), 4.);
    }
    #[test]
    fn wall_ceiling_and_start_inside_never_put_the_camera_in_a_block() {
        let world = Grid(vec![(IVec3::new(0, 2, 0), Block::STONE), (IVec3::new(-2, 1, 0), Block::STONE)]);
        let eye = DVec3::new(0.5, 1.5, 0.5);
        assert!(max_zoom(&world, eye, DVec3::Y, 4.) < 0.5);
        assert!(max_zoom(&world, eye, DVec3::NEG_X, 4.) < 1.5);
        assert_eq!(max_zoom(&world, DVec3::new(0.5, 2.5, 0.5), DVec3::X, 4.), 0.);
    }
    #[test]
    fn java_bob_translation_and_rotation_amplitudes() {
        let mut walk = crate::entity::player_model::WalkAnimation::default();
        walk.walk_dist = 0.5;
        walk.previous_walk_dist = 0.5;
        walk.bob = 0.1;
        walk.previous_bob = 0.1;
        let bob = bob_view(&walk, 1.0);
        assert!((bob.w_axis.x + 0.05).abs() < 1e-6);
        assert!(bob.w_axis.y.abs() < 1e-6);
        let expected = Mat4::from_translation(Vec3::new(-0.05, 0., 0.))
            * Mat4::from_rotation_z(-0.3f32.to_radians())
            * Mat4::from_rotation_x(((-std::f32::consts::FRAC_PI_2 - 0.2).cos() * 0.1).abs() * 5f32.to_radians());
        assert!(bob.abs_diff_eq(expected, 1e-6));
    }
    #[test]
    fn hurt_uses_quartic_envelope_and_damage_direction() {
        assert!(bob_hurt(0.5, None, 0., 1.).abs_diff_eq(Mat4::IDENTITY, 1e-6));
        let angle = -(0.5f32.powi(4) * std::f32::consts::PI).sin() * 14f32.to_radians();
        assert!(bob_hurt(0.25, None, 0., 1.).abs_diff_eq(Mat4::from_rotation_z(angle), 1e-6));
        assert!(bob_hurt(0.25, None, std::f32::consts::FRAC_PI_2, 1.).abs_diff_eq(Mat4::from_rotation_x(-angle), 1e-6));
        let death = bob_hurt(2., Some(1.), 0., 1.);
        assert!(death.abs_diff_eq(Mat4::from_rotation_z((40f32 - 8000. / 220.).to_radians()), 1e-6));
    }

    /// v1.0 round 2 R1: a sleeper's first-person camera looks from the bed's
    /// head to its foot, level, 0.15 above the sleeping eye; a detached
    /// camera and a waking player keep their own view.
    #[test]
    fn a_sleeper_looks_down_the_bed_from_the_pillow() {
        use crate::world::block::Facing;
        let mut p = crate::player::Player::new(DVec3::ZERO);
        assert!(sleeping_view(&p, true).is_none());
        p.sleeping = true;
        p.bed_facing = Some(Facing::East);
        p.pitch = 0.7;
        let (lift, forward) = sleeping_view(&p, true).unwrap();
        assert_eq!(lift, DVec3::Y * 0.15_f32 as f64);
        assert_eq!(forward, Vec3::NEG_X, "the bed's head is east, so the sleeper looks west");
        assert!(sleeping_view(&p, false).is_none());
        p.bed_facing = None;
        assert_eq!(sleeping_view(&p, true).unwrap().1, Vec3::Z, "yRot 0: south");
    }
}
