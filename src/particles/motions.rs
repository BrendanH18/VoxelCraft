//! v1.14 Track 8: the motions of Java's particle classes that move in
//! their own way, beyond the shared drag, gravity and collisions of
//! [`Particle::tick`].

use glam::DVec3;

use super::sheet::Set;
use super::{Kind, Motion, Particle, Texture, providers, vents};
use crate::physics::BlockSource;
use crate::world::block::Block;
use crate::world::potent_sulfur::water_source;

/// How far a sulfur bubble climbs (`yEnd - yStart`), in blocks.
const SWELL_CLIMB: f64 = 3.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Own {
    /// `CampfireSmokeParticle`: straight up with a slight sway, thinning
    /// over its last 60 ticks.
    Campfire,
    /// `FireflyParticle`: a new course one tick in twenty, gone outside air.
    Firefly,
    /// A crying obsidian's tear: hanging (0), falling (1), landed (2).
    Tear { phase: u8 },
    /// `DripParticle.FallingParticle`: falls at `gravity` a tick, gone where
    /// it lands.
    Drop { gravity: f64 },
    /// `WakeParticle`: the splash sprites in turn.
    Wake,
    /// `FlyStraightTowardsParticle`: from `velocity` away straight to where
    /// it was made.
    Straight,
    /// `ReversePortalParticle`: gathering speed as it ages.
    Departing,
    /// `ShriekParticle`, not seen for `delay` more ticks.
    Shriek { delay: u16 },
    /// `VibrationSignalParticle` and `TrailParticle`: reaches `to` as its
    /// life ends.
    Toward { to: DVec3 },
    /// `DustPlumeParticle`: gravity and drag wear off.
    Plume,
    /// `SnowflakeParticle`'s own drag.
    Snowflake,
    /// `SulfurBubbleParticle`: up through the water, swelling, at most three
    /// blocks.
    Swell { from: f32 },
    /// `GeyserPlumeParticle`: driven up by `water` blocks of it, slowing
    /// and spreading as it climbs; `done` once it falls or is stopped.
    Jet { water: u8, spray: [f32; 2], size: f32, done: bool },
}

/// What [`Own::before`] leaves for the shared tick.
pub(super) enum Step {
    /// Move as usual.
    Move,
    /// It has moved: keep it (or not) as it is.
    Moved(bool),
}

impl Own {
    /// At the end of `p`'s life: whether it goes on as something else.
    pub(super) fn renew(self, p: &mut Particle) -> bool {
        let Own::Tear { phase: 0 } = self else { return false };
        p.motion = Motion::Own(Own::Tear { phase: 1 });
        p.texture = Texture::Cell(Set::Drip, 1);
        p.age = 0;
        p.lifetime = p.successor_lifetime;
        true
    }

    /// Before the shared move, `p.age` already this tick's.
    pub(super) fn before(self, p: &mut Particle) -> Step {
        let t = f64::from(p.age) / f64::from(p.lifetime.max(1));
        match self {
            Own::Campfire => {
                if p.color[3] <= 0.0 {
                    return Step::Moved(false);
                }
                let mut sway = || f64::from(p.roll_dice() / 5000.0) * if p.roll_dice() < 0.5 { 1.0 } else { -1.0 };
                let (x, z) = (sway(), sway());
                p.velocity += DVec3::new(x, -3.0e-6, z);
            }
            // `ObsidianTearHangProvider`: a hundredth of a hanging drip's
            // fiftieth of 0.06, and all but a fiftieth of the speed lost.
            Own::Tear { phase: 0 } => {
                p.velocity.y -= 1.2e-5;
                p.pos += p.velocity;
                p.velocity *= 0.02 * 0.98;
                return Step::Moved(true);
            }
            Own::Tear { phase: 1 } => p.velocity.y -= 0.01,
            Own::Tear { .. } => return Step::Moved(true),
            Own::Drop { gravity } => p.velocity.y -= gravity,
            Own::Straight => {
                p.pos = p.origin + p.velocity * (1.0 - t);
                return Step::Moved(true);
            }
            Own::Departing => {
                p.pos += p.velocity * t;
                return Step::Moved(true);
            }
            Own::Toward { to } => {
                let left = f64::from(p.lifetime.saturating_sub(p.age));
                p.pos = if left <= 1.0 { to } else { p.pos.lerp(to, 1.0 / left) };
                return Step::Moved(true);
            }
            Own::Plume => {
                p.gravity *= 0.88;
                p.friction *= 0.92;
                p.velocity.y -= 0.04 * p.gravity;
            }
            Own::Snowflake | Own::Jet { .. } => p.velocity.y -= 0.04 * p.gravity,
            // It moves across twice a tick; `after` halves it again.
            Own::Swell { .. } => {
                p.velocity.y -= 0.04 * p.gravity;
                p.velocity *= DVec3::new(2.0, 1.0, 2.0);
            }
            Own::Firefly | Own::Wake | Own::Shriek { .. } => {}
        }
        Step::Move
    }

    /// After the shared move and drag: whether `p` lives on.
    pub(super) fn after<W: BlockSource + ?Sized>(mut self, p: &mut Particle, world: &W) -> bool {
        match self {
            Own::Campfire => {
                if p.age + 60 >= p.lifetime && p.color[3] > 0.01 {
                    p.color[3] -= 0.015;
                }
            }
            Own::Firefly => {
                if world.block(p.pos.floor().as_ivec3()).is_some_and(|b| b != Block::AIR) {
                    return false;
                }
                p.color[3] = providers::firefly_alpha(f32::from(p.age) / f32::from(p.lifetime.max(1)));
                if p.roll_dice() > 0.95 || p.age == 1 {
                    let mut speed = || f64::from(p.roll_dice() * 0.1 - 0.05);
                    p.velocity = DVec3::new(speed(), speed(), speed());
                }
            }
            // `FallAndLandParticle`: the landed tear takes over.
            Own::Tear { phase: 1 } if p.on_ground => {
                p.motion = Motion::Own(Own::Tear { phase: 2 });
                p.texture = Texture::Cell(Set::Drip, 2);
                p.age = 0;
                p.lifetime = p.landing_lifetime;
            }
            Own::Drop { .. } => return !p.on_ground,
            // `sprites.get(life % 4, 4)` of four sprites, `life` 60 less what
            // was left before this tick.
            Own::Wake => {
                let left = (p.lifetime + 1).saturating_sub(p.age);
                p.texture = Texture::Cell(Set::Splash, ((4 - left % 4) % 4 * 3 / 4) as u8);
            }
            Own::Snowflake => p.velocity *= DVec3::new(0.95, 0.9, 0.95),
            Own::Swell { from } => {
                let climbed = p.pos.y - p.origin.y;
                let water = world.block(p.pos.floor().as_ivec3()).is_some_and(water_source);
                if !water || climbed >= SWELL_CLIMB || p.pos.y <= p.previous.y {
                    return false;
                }
                let mut sway = || f64::from(p.roll_dice() * if p.roll_dice() < 0.5 { 0.0015 } else { -0.0015 });
                let (x, z) = (sway(), sway());
                p.velocity = p.velocity * DVec3::new(0.5, 1.0, 0.5) + DVec3::new(x, 0.0, z);
                p.size = from + (climbed / SWELL_CLIMB) as f32 * (0.15 - from);
            }
            Own::Jet { water, spray, size, ref mut done } => {
                let (height, push) = vents::plume(water);
                let climbed = p.pos.y - p.origin.y;
                if !*done && (p.velocity.y < 0.0 || climbed > height - 1.0 || p.pos.y == p.previous.y) {
                    *done = true;
                    p.lifetime = p.lifetime.min(p.age + 5);
                    p.friction = 0.0;
                }
                p.motion = Motion::Own(self);
                let t = (climbed / (height - 1.0)).clamp(0.0, 1.0);
                p.gravity = push * t.powi(3) * 0.12;
                p.velocity.x = t * f64::from(spray[0]);
                p.velocity.z = t * f64::from(spray[1]);
                p.size = size * (2.0 + (height / 8.0 + t) as f32);
            }
            _ => {}
        }
        true
    }
}

/// How a particle's quad faces: Java's `FacingCameraMode` and the types
/// that turn their quads themselves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Facing {
    /// At the camera.
    Camera,
    /// Upright, turned to the camera about the vertical only (`LOOKAT_Y`).
    Upright,
    /// Turned `yaw` about the vertical, then `pitch` about its own x axis,
    /// then `sway` about its own vertical, whatever the camera does.
    Fixed { yaw: f32, pitch: f32, sway: f32 },
}

impl Particle {
    /// How the quad faces, `partial` of a tick on.
    pub fn facing(&self, partial: f32) -> Facing {
        match self.style {
            Kind::TrialDetection | Kind::OminousDetection => Facing::Upright,
            // `ShriekParticle.MAGICAL_X_ROT`, 1.0472.
            Kind::Shriek => Facing::Fixed { yaw: 0.0, pitch: -std::f32::consts::FRAC_PI_3, sway: 0.0 },
            // `VibrationSignalParticle.extract`: along its flight, rocking.
            Kind::Vibration => {
                let Motion::Own(Own::Toward { to }) = self.motion else { return Facing::Camera };
                let d = self.pos - to;
                let sway = ((f32::from(self.age) + partial - std::f32::consts::TAU) * 0.05).sin() * 2.0;
                let yaw = d.x.atan2(d.z) as f32;
                let pitch = d.y.atan2(d.x.hypot(d.z)) as f32 + std::f32::consts::FRAC_PI_2;
                Facing::Fixed { yaw, pitch: -pitch, sway }
            }
            _ => Facing::Camera,
        }
    }

    /// Whether it isn't there to see yet (a shriek's later rings).
    pub fn hidden(&self) -> bool {
        matches!(self.motion, Motion::Own(Own::Shriek { delay }) if delay > 0)
    }

    /// Its own draw of 0 to 1.
    pub(super) fn roll_dice(&mut self) -> f32 {
        self.random_state =
            self.random_state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.random_state >> 40) as f32 / (1u64 << 24) as f32
    }
}
