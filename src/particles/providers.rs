//! v1.14 Track 8: Java 26.4.1's particle providers for the kinds added
//! since v1.14 (`ParticleProvider.createParticle` and the constructors they
//! call), and what a type's options change. Speeds are blocks a tick,
//! gravity is Java's (0.04 of it a tick), sizes are Java's `quadSize`.

use glam::DVec3;

use super::sheet::Set;
use super::types::{gaussian, java_velocity, random_vec};
use super::{Kind, Motion, Own, Particle, Texture, vents};
use crate::entity::Rng;

/// What a particle type's options add to a burst of it (Java's
/// `ParticleOptions` with fields).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Detail {
    /// `DustParticleOptions` (`to` `None`) and
    /// `DustColorTransitionOptions`: the colours and the scale.
    Dust { color: [f32; 3], to: Option<[f32; 3]>, scale: f32 },
    /// `SculkChargeParticleOptions.roll`, in radians.
    Roll(f32),
    /// `ShriekParticleOption.delay`, in ticks.
    Delay(u16),
    /// `SpellParticleOption.power`: how far an `effect` flies.
    Power(f32),
    /// `TrailParticleOption` and `VibrationParticleOption`: where it flies
    /// to and how many ticks it takes.
    Target { to: DVec3, ticks: u16 },
    /// `GeyserParticleOptions` and `GeyserBaseParticleOptions`: the blocks
    /// of water it comes through, and how hard its steam bursts out.
    Geyser { water: u8, burst: f32 },
    /// `BubbleColumnUpParticleOptions.popChance`.
    Pop(f32),
    /// `WaterCurrentDownParticleOptions.radius`.
    Radius(f32),
}

/// `ScalableParticleOptionsBase.MIN_SCALE` and `MAX_SCALE`.
pub const DUST_SCALE: (f32, f32) = (0.01, 4.0);

/// `DustParticleOptions.REDSTONE`'s colour.
pub const REDSTONE: [f32; 3] = [1.0, 0.0, 0.0];
/// `DustColorTransitionOptions.SCULK_PARTICLE_COLOR` (3790560).
pub const SCULK: [f32; 3] = [57.0 / 255.0, 214.0 / 255.0, 224.0 / 255.0];

impl Detail {
    /// Redstone dust of `scale`.
    pub const fn redstone(scale: f32) -> Detail {
        Detail::Dust { color: REDSTONE, to: None, scale }
    }

    /// The compact form LAN guests read ([`Self::from_json`]).
    pub(super) fn to_json(self) -> serde_json::Value {
        use serde_json::json;
        match self {
            Detail::Dust { color, to, scale } => json!(["d", color, to, scale]),
            Detail::Roll(roll) => json!(["r", roll]),
            Detail::Delay(ticks) => json!(["w", ticks]),
            Detail::Power(power) => json!(["p", power]),
            Detail::Target { to, ticks } => json!(["t", to.to_array(), ticks]),
            Detail::Geyser { water, burst } => json!(["g", water, burst]),
            Detail::Pop(chance) => json!(["o", chance]),
            Detail::Radius(radius) => json!(["c", radius]),
        }
    }

    /// Parses [`Self::to_json`], within the bounds Java's codecs set.
    pub(super) fn from_json(j: &serde_json::Value) -> Option<Detail> {
        let number = |v: &serde_json::Value| v.as_f64().map(|v| v as f32).filter(|v| v.is_finite());
        let color = |v: &serde_json::Value| -> Option<[f32; 3]> {
            let channel = |i: usize| number(&v[i]).map(|c| c.clamp(0.0, 1.0));
            Some([channel(0)?, channel(1)?, channel(2)?])
        };
        let ticks = |v: &serde_json::Value| v.as_u64().map(|t| t.min(1200) as u16);
        Some(match j[0].as_str()? {
            "d" => Detail::Dust {
                color: color(&j[1])?,
                to: if j[2].is_null() { None } else { Some(color(&j[2])?) },
                scale: number(&j[3])?.clamp(DUST_SCALE.0, DUST_SCALE.1),
            },
            "r" => Detail::Roll(number(&j[1])?.clamp(-7.0, 7.0)),
            "w" => Detail::Delay(ticks(&j[1])?),
            "p" => Detail::Power(number(&j[1])?.clamp(0.0, 8.0)),
            "t" => {
                let at = |i: usize| j[1][i].as_f64().filter(|v| v.is_finite() && v.abs() < 1.0e8);
                Detail::Target { to: DVec3::new(at(0)?, at(1)?, at(2)?), ticks: ticks(&j[2])? }
            }
            "g" => Detail::Geyser {
                water: j[1].as_u64()?.clamp(1, u64::from(vents::DEEPEST)) as u8,
                burst: number(&j[2])?.clamp(-16.0, 16.0),
            },
            "o" => Detail::Pop(number(&j[1])?.clamp(0.0, 1.0)),
            "c" => Detail::Radius(number(&j[1])?.clamp(0.0, 64.0)),
            _ => return None,
        })
    }

    /// Changes `p`, made from the motion `given`, as its provider reads the
    /// option.
    pub(super) fn apply(self, rng: &mut Rng, p: &mut Particle, given: DVec3) {
        match self {
            Detail::Dust { color, to, scale } => {
                let shade = rng.range(0.6, 1.0);
                p.color = randomized(rng, color, shade);
                p.fade_to = to.map(|to| {
                    let [r, g, b, _] = randomized(rng, to, shade);
                    [r, g, b]
                });
                p.size *= scale;
                p.lifetime = (f32::from(p.lifetime) * scale).max(1.0) as u16;
            }
            Detail::Roll(roll) => {
                p.roll = roll;
                p.roll_o = roll;
            }
            Detail::Delay(ticks) => p.motion = Motion::Own(Own::Shriek { delay: ticks }),
            // `Particle.setPower`.
            Detail::Power(power) => {
                let power = f64::from(power);
                p.velocity = DVec3::new(p.velocity.x * power, (p.velocity.y - 0.1) * power + 0.1, p.velocity.z * power);
            }
            Detail::Target { to, ticks } => {
                p.motion = Motion::Own(Own::Toward { to });
                p.lifetime = ticks;
            }
            Detail::Pop(chance) => p.pops = rng.chance(chance),
            Detail::Radius(radius) => p.motion = Motion::CurrentDown { angle: 0.0, radius },
            Detail::Geyser { water, burst } => match &mut p.motion {
                Motion::Own(Own::Jet { water: w, size, .. }) => {
                    *w = water;
                    let (height, push) = vents::plume(water);
                    p.lifetime = (height * 5.0) as u16;
                    p.gravity = -push;
                    p.size = *size * (2.0 + height as f32 / 8.0);
                }
                // `GeyserBaseParticle`'s `burstImpulse` and `size`, in place
                // of those for one block of water.
                _ => {
                    let harder = (burst + 0.25 * f32::from(water)) / STEAM;
                    p.velocity = (p.velocity - given) * f64::from(harder) + given;
                    p.velocity.y = p.velocity.y.abs();
                    p.size *= (3.0 + 0.125 * f32::from(water)) / 3.125;
                }
            },
        }
    }
}

/// `DustParticleBase.randomizeColor`: each channel 0.8 to 1 of `shade`.
fn randomized(rng: &mut Rng, color: [f32; 3], shade: f32) -> [f32; 4] {
    let mut channel = |c: f32| (rng.next_f32() * 0.2 + 0.8) * c * shade;
    [channel(color[0]), channel(color[1]), channel(color[2]), 1.0]
}

/// `RedstoneWireBlock.COLORS`: a wire's dust at `power`.
pub fn wire_color(power: u8) -> [f32; 3] {
    let f = f32::from(power.min(15)) / 15.0;
    [
        f * 0.6 + if f > 0.0 { 0.4 } else { 0.3 },
        (f * f * 0.7 - 0.5).clamp(0.0, 1.0),
        (f * f * 0.6 - 0.7).clamp(0.0, 1.0),
    ]
}

/// `(int)(ticks / (r × 0.8 + 0.2))`, the lifetime most types roll.
fn life(rng: &mut Rng, ticks: f32) -> u16 {
    (ticks / rng.range(0.2, 1.0)) as u16
}

/// `SpellParticle`: the given motion only lifts it (a fifth of it); it
/// drifts aside at random, ten times slower when it is given no motion
/// aside.
pub(super) fn spell(rng: &mut Rng, p: &mut Particle, given: DVec3) {
    let mut aside = || 0.5 - f64::from(rng.next_f32());
    let base = DVec3::new(aside(), given.y, aside());
    p.velocity = java_velocity(rng, base);
    p.velocity.y *= 0.2;
    if given.x == 0.0 && given.z == 0.0 {
        p.velocity.x *= 0.1;
        p.velocity.z *= 0.1;
    }
    p.physics = false;
    p.friction = 0.96;
    p.gravity = -0.1;
    p.size *= 0.75;
    p.lifetime = life(rng, 8.0);
}

/// How hard a geyser's steam bursts out from under one block of water.
const STEAM: f32 = 1.5 + 0.25;

/// `BaseAshSmokeParticle`'s shared numbers: the base motion scaled by
/// `share`, plus the given one.
fn puff(rng: &mut Rng, p: &mut Particle, given: DVec3, share: DVec3, ticks: f32) {
    p.texture = Texture::Sheet(Set::Generic);
    p.velocity = java_velocity(rng, DVec3::ZERO) * share + given;
    p.friction = 0.96;
    p.size *= 0.75;
    p.lifetime = life(rng, ticks).max(1);
}

/// `GlowParticle`'s shared numbers.
fn glow(p: &mut Particle) {
    p.texture = Texture::Sheet(Set::Glow);
    p.friction = 0.96;
    p.size *= 0.75;
    p.physics = false;
}

fn hanging(p: &mut Particle, cell: usize, color: [f32; 3]) {
    p.texture = Texture::Cell(Set::Drip, cell as u8);
    p.velocity = DVec3::ZERO;
    p.friction = 0.98;
    p.collision_size = 0.01;
    p.color = [color[0], color[1], color[2], 1.0];
}

/// `ObsidianTearHangProvider`'s colour, its falling and landed ones too.
pub(super) const TEAR: [f32; 3] = [0.511_718_75, 0.031_25, 0.890_625];

/// Finishes `p` as `kind`'s provider does. `p` comes with the numbers of
/// `SingleQuadParticle`'s constructor: a size of 0.1 to 0.2, 4 to 40 ticks,
/// and the base motion made from `given`.
pub(super) fn own(rng: &mut Rng, p: &mut Particle, kind: Kind, given: DVec3) {
    let white = [1.0; 4];
    match kind {
        // `DustParticleBase`; the colours and scale come from the options
        // ([`Detail::Dust`]), redstone's (or sculk to redstone) without.
        Kind::Dust | Kind::DustTransition => {
            p.texture = Texture::Sheet(Set::Generic);
            p.velocity *= 0.1;
            p.friction = 0.96;
            p.size *= 0.75;
            p.lifetime = life(rng, 8.0);
            let (color, to) = if kind == Kind::Dust { (REDSTONE, None) } else { (SCULK, Some(REDSTONE)) };
            Detail::Dust { color, to, scale: 1.0 }.apply(rng, p, given);
        }
        // `CampfireSmokeParticle`: one big puff for life, three times the
        // usual size, 80 to 129 ticks or, over hay, 280 to 329.
        Kind::CampfireSmoke | Kind::SignalSmoke => {
            let signal = kind == Kind::SignalSmoke;
            p.texture = Texture::Cell(Set::BigSmoke, rng.next_int(Set::BigSmoke.frames() as u32) as u8);
            p.motion = Motion::Own(Own::Campfire);
            p.size *= 3.0;
            p.collision_size = 0.25;
            p.velocity = given + DVec3::Y * f64::from(rng.next_f32() / 500.0);
            p.friction = 1.0;
            p.lifetime = rng.next_int(50) as u16 + if signal { 280 } else { 80 };
            // `CosyProvider`'s and `SignalProvider`'s `setAlpha`.
            p.color = [1.0, 1.0, 1.0, if signal { 0.95 } else { 0.9 }];
        }
        // `SmokeParticle` and `LargeSmokeParticle`: from black to a dark grey.
        Kind::Smoke | Kind::LargeSmoke => {
            let scale = if kind == Kind::LargeSmoke { 2.5 } else { 1.0 };
            puff(rng, p, given, DVec3::splat(0.1), 8.0 * scale);
            p.gravity = -0.1;
            p.size *= scale;
            let c = rng.next_f32() * 0.3;
            p.color = [c, c, c, 1.0];
        }
        // `ExplodeParticle`.
        Kind::Poof => {
            p.texture = Texture::Sheet(Set::Generic);
            p.friction = 0.9;
            p.gravity = -0.1;
            p.velocity = given + (random_vec(rng) * 2.0 - DVec3::ONE) * 0.05;
            let c = rng.range(0.7, 1.0);
            p.color = [c, c, c, 1.0];
            p.size = 0.1 * (rng.next_f32() * rng.next_f32() * 6.0 + 1.0);
            p.lifetime = life(rng, 16.0) + 2;
        }
        Kind::WhiteSmoke => {
            puff(rng, p, given, DVec3::splat(0.1), 8.0);
            p.gravity = -0.1;
            p.color = [0.729_411_8, 0.694_117_67, 0.760_784_3, 1.0];
        }
        // `DustPlumeParticle`: gravity and drag of its own, which wear off
        // (`Own::Plume`).
        Kind::DustPlume => {
            puff(rng, p, given + DVec3::Y * 0.15, DVec3::new(0.7, 0.6, 0.7), 7.0);
            p.motion = Motion::Own(Own::Plume);
            p.gravity = 0.5;
            p.physics = false;
            let shift = rng.next_f32() * 0.2;
            p.color = [0.729_411_8 - shift, 0.694_117_67 - shift, 0.760_784_3 - shift, 1.0];
        }
        // `PlayerCloudParticle`, and its `SneezeProvider`.
        Kind::Cloud | Kind::Sneeze => {
            p.texture = Texture::Sheet(Set::Generic);
            p.velocity = java_velocity(rng, DVec3::ZERO) * 0.1 + given;
            p.friction = 0.96;
            p.physics = false;
            p.size *= 1.875;
            p.lifetime = ((8.0 / rng.range(0.3, 1.1)).floor() * 2.5).max(1.0) as u16;
            let c = 1.0 - rng.next_f32() * 0.3;
            p.color = if kind == Kind::Cloud { [c, c, c, 1.0] } else { [0.22, 1.0, 0.53, 0.4] };
        }
        // `SnowflakeParticle` and `SpitParticle`, both puffs that fall.
        Kind::Snowflake | Kind::Spit => {
            p.texture = Texture::Sheet(Set::Generic);
            p.velocity = given + (random_vec(rng) * 2.0 - DVec3::ONE) * 0.05;
            p.lifetime = life(rng, 16.0) + 2;
            let share = rng.next_f32() * rng.next_f32();
            if kind == Kind::Snowflake {
                p.motion = Motion::Own(Own::Snowflake);
                p.gravity = 0.225;
                p.friction = 1.0;
                p.size = 0.1 * (share + 1.0);
                p.color = [0.923, 0.964, 0.999, 1.0];
            } else {
                p.gravity = 0.5;
                p.friction = 0.9;
                p.size = 0.1 * (share * 6.0 + 1.0);
                let c = rng.range(0.7, 1.0);
                p.color = [c, c, c, 1.0];
            }
        }
        // `ObsidianTearHangProvider`: hangs 100 ticks, then falls and lies
        // ([`Own::Tear`]); `ObsidianTearFallProvider` and
        // `ObsidianTearLandProvider` start further on.
        Kind::ObsidianTear | Kind::FallingTear | Kind::LandingTear => {
            let phase = match kind {
                Kind::ObsidianTear => 0,
                Kind::FallingTear => 1,
                _ => 2,
            };
            hanging(p, phase, TEAR);
            p.motion = Motion::Own(Own::Tear { phase: phase as u8 });
            p.successor_lifetime = life(rng, 64.0);
            p.landing_lifetime = life(rng, 28.0);
            p.lifetime = [100, p.successor_lifetime, p.landing_lifetime][phase];
        }
        // `SporeBlossomFallProvider`: 71 to 640 ticks at gravity 0.005.
        Kind::SporeFall => {
            hanging(p, 1, [0.32, 0.5, 0.22]);
            p.motion = Motion::Own(Own::Drop { gravity: 0.005 });
            p.lifetime = (64.0 / rng.range(0.1, 0.9)) as u16;
        }
        // The falling and landed drops `/particle` can start with. The first
        // three leave what a drip that has let go does, so they go on as one.
        Kind::FallingWater | Kind::FallingLava | Kind::FallingHoney => {
            let (color, gravity) = match kind {
                Kind::FallingWater => ([0.2, 0.3, 1.0], 1.5),
                Kind::FallingLava => ([1.0, 0.285_714_3, 0.083_333_336], 1.5),
                _ => ([0.582, 0.448, 0.082], 0.25),
            };
            hanging(p, 1, color);
            p.style = if kind == Kind::FallingWater { Kind::WaterDrip } else { Kind::LavaDrip };
            p.honey = kind == Kind::FallingHoney;
            p.gravity = gravity;
            p.lifetime = life(rng, 64.0);
            p.landing_lifetime = life(rng, 16.0);
        }
        Kind::FallingNectar => {
            hanging(p, 1, [0.92, 0.782, 0.72]);
            p.motion = Motion::Own(Own::Drop { gravity: 0.007 });
            p.lifetime = life(rng, 16.0);
        }
        Kind::LandingLava | Kind::LandingHoney => {
            let honey = kind == Kind::LandingHoney;
            let color = if honey { [0.522, 0.408, 0.082] } else { [1.0, 0.285_714_3, 0.083_333_336] };
            hanging(p, 2, color);
            p.motion = Motion::Stationary;
            p.lifetime = life(rng, if honey { 128.0 } else { 16.0 });
        }
        // `SuspendedParticle` under water: still, an eighth of a block down.
        Kind::Underwater => {
            p.texture = Texture::Cell(Set::Generic, 7);
            p.pos.y -= 0.125;
            p.previous = p.pos;
            p.velocity = DVec3::ZERO;
            p.friction = 1.0;
            p.physics = false;
            p.size *= rng.range(0.2, 0.8);
            p.lifetime = life(rng, 16.0);
            p.color = [0.4, 0.4, 0.7, 1.0];
        }
        // `SporeBlossomAirProvider`: sinking slowly for 25 to 50 seconds.
        Kind::SporeAir => {
            p.texture = Texture::Cell(Set::Drip, 1);
            p.velocity = java_velocity(rng, DVec3::new(0.0, -0.8, 0.0));
            p.pos.y -= 0.125;
            p.previous = p.pos;
            p.friction = 1.0;
            p.gravity = 0.01;
            p.physics = false;
            p.size *= rng.range(0.6, 1.2);
            p.lifetime = 500 + rng.next_int(501) as u16;
            p.color = [0.32, 0.5, 0.22, 1.0];
        }
        // `SuspendedTownParticle` in its own grey, and a dolphin's blue.
        Kind::Mycelium | Kind::Dolphin => {
            p.texture = Texture::Cell(Set::Generic, 7);
            p.velocity *= 0.02;
            p.friction = 0.99;
            p.physics = false;
            p.size *= rng.range(0.5, 1.1);
            p.lifetime = life(rng, 20.0);
            if kind == Kind::Mycelium {
                let c = rng.range(0.2, 0.3);
                p.color = [c, c, c, 1.0];
            } else {
                p.color = [0.3, 0.5, 1.0, 1.0 - rng.next_f32() * 0.7];
                p.lifetime /= 2;
            }
        }
        // `SimpleVerticalParticle`: a glint sliding down or up for 8 ticks.
        Kind::PauseGrowth | Kind::ResetGrowth => {
            p.texture = Texture::Sprite(Kind::EggCrack.sprite());
            p.velocity = given + DVec3::Y * if kind == Kind::ResetGrowth { 0.03 } else { -0.03 };
            p.size *= rng.range(0.5, 1.1);
            p.lifetime = 8;
        }
        // `FireflyParticle`: 200 to 300 ticks, a new course now and then
        // ([`Own::Firefly`]), invisible at first.
        Kind::Firefly => {
            p.texture = Texture::Sheet(Set::Firefly);
            let up = if rng.chance(0.5) { given.y } else { -given.y };
            let base = DVec3::new(0.5 - f64::from(rng.next_f32()), up, 0.5 - f64::from(rng.next_f32()));
            p.velocity = java_velocity(rng, base) * 0.8;
            p.motion = Motion::Own(Own::Firefly);
            p.friction = 0.96;
            p.size *= 0.75 * 1.5;
            p.lifetime = 200 + rng.next_int(101) as u16;
            p.color = [1.0, 1.0, 1.0, 0.0];
        }
        // `GlowParticle.ElectricSparkProvider`: 2 or 3 ticks.
        Kind::ElectricSpark => {
            glow(p);
            p.velocity = given * 0.25;
            p.color = [1.0, 0.9, 1.0, 1.0];
            p.lifetime = 2 + rng.next_int(2) as u16;
        }
        // `GlowParticle.GlowSquidProvider`.
        Kind::Glow => {
            spell(rng, p, given);
            p.texture = Texture::Sheet(Set::Glow);
            p.gravity = 0.0;
            p.color = if rng.chance(0.5) { [0.6, 1.0, 0.8, 1.0] } else { [0.08, 0.4, 0.4, 1.0] };
        }
        // `ScrapeProvider`, `WaxOnProvider` and `WaxOffProvider`: 10 to 39
        // ticks.
        Kind::Scrape | Kind::WaxOn | Kind::WaxOff => {
            glow(p);
            p.velocity = given * 0.01;
            p.color = match kind {
                Kind::WaxOn => [0.91, 0.55, 0.08, 1.0],
                Kind::WaxOff => [1.0, 0.9, 1.0, 1.0],
                _ if rng.chance(0.5) => [0.29, 0.58, 0.51, 1.0],
                _ => [0.43, 0.77, 0.62, 1.0],
            };
            if kind != Kind::Scrape {
                p.velocity.x *= 0.5;
                p.velocity.z *= 0.5;
            }
            p.lifetime = 10 + rng.next_int(30) as u16;
        }
        // `WakeParticle`: the ripple over a fish coming to the bobber.
        Kind::Fishing => {
            p.texture = Texture::Cell(Set::Splash, 0);
            p.velocity = given;
            p.motion = Motion::Own(Own::Wake);
            p.collision_size = 0.01;
            p.lifetime = life(rng, 8.0);
            p.color = [0.75, 0.85, 1.0, 1.0];
        }
        // `CritParticle.DamageIndicatorProvider`: a crit's motion thrown up
        // a block a tick more, for 20 ticks.
        Kind::DamageIndicator => {
            let given = given + DVec3::Y;
            p.texture = Texture::Sheet(Set::Damage);
            p.friction = 0.7;
            p.gravity = 0.5;
            p.physics = false;
            p.velocity = java_velocity(rng, DVec3::ZERO) * 0.1 + given * 0.4;
            p.size *= 0.75;
            let c = rng.range(0.6, 0.9);
            p.color = [c, c, c, 1.0];
            p.lifetime = 20;
        }
        Kind::Witch => {
            spell(rng, p, given);
            p.texture = Texture::Sheet(Set::Spell);
            let c = rng.range(0.35, 0.85);
            p.color = [c, 0.0, c, 1.0];
        }
        Kind::InstantEffect => {
            spell(rng, p, given);
            p.texture = Texture::Sheet(Set::Spell);
        }
        Kind::Infested | Kind::RaidOmen | Kind::TrialOmen => {
            spell(rng, p, given);
            p.texture = Texture::Sheet(match kind {
                Kind::Infested => Set::Infested,
                Kind::RaidOmen => Set::RaidOmen,
                _ => Set::TrialOmen,
            });
        }
        // `SculkChargeParticle` and `SculkChargePopParticle`.
        Kind::SculkCharge | Kind::SculkChargePop => {
            p.velocity = given;
            p.friction = 0.96;
            p.physics = false;
            p.color = white;
            if kind == Kind::SculkCharge {
                p.texture = Texture::Sheet(Set::SculkCharge);
                p.size *= 1.5;
                p.lifetime = 8 + rng.next_int(12) as u16;
            } else {
                p.texture = Texture::Sheet(Set::SculkChargePop);
                p.lifetime = 6 + rng.next_int(4) as u16;
            }
        }
        // `EmissiveRisingParticle.EmissiveProvider` (`sculk_soul`), a
        // `RisingParticle` half as big again.
        Kind::SculkSoul => {
            rising(rng, p, given);
            p.physics = true;
            p.texture = Texture::Sprite(Kind::Soul.sprite());
            p.size *= 1.5;
        }
        Kind::SmallFlame | Kind::CopperFlame => {
            rising(rng, p, given);
            if kind == Kind::SmallFlame {
                p.texture = Texture::Sprite(Kind::Flame.sprite());
                p.size *= 0.5;
            } else {
                p.texture = Texture::Sheet(Set::CopperFlame);
            }
        }
        // `SonicBoomParticle`: a still ring three blocks across, 16 ticks,
        // full bright.
        Kind::SonicBoom => {
            p.texture = Texture::Sheet(Set::SonicBoom);
            p.motion = Motion::Stationary;
            p.velocity = DVec3::ZERO;
            p.physics = false;
            p.emissive = true;
            p.size = 1.5;
            p.lifetime = 16;
            let c = rng.range(0.4, 1.0);
            p.color = [c, c, c, 1.0];
        }
        // `ShriekParticle`: a ring tilted on its side, rising for 30 ticks
        // after its delay ([`Detail::Delay`]).
        Kind::Shriek => {
            p.texture = Texture::Sheet(Set::Shriek);
            p.motion = Motion::Own(Own::Shriek { delay: 0 });
            p.velocity = DVec3::new(0.0, 0.1, 0.0);
            p.size = 0.85;
            p.lifetime = 30;
        }
        // `VibrationSignalParticle` and `TrailParticle`, both aimed by
        // their options ([`Detail::Target`]).
        Kind::Vibration | Kind::Trail => {
            p.velocity = DVec3::ZERO;
            p.motion = Motion::Own(Own::Toward { to: p.pos });
            p.physics = false;
            if kind == Kind::Vibration {
                p.texture = Texture::Sheet(Set::Vibration);
                p.size = 0.3;
            } else {
                p.texture = Texture::Cell(Set::Generic, 7);
                p.size = 0.26;
                p.emissive = true;
            }
        }
        // `TrialSpawnerDetectionParticle` at its provider's 1.5 scale.
        Kind::TrialDetection | Kind::OminousDetection => {
            let set = if kind == Kind::TrialDetection { Set::Detection } else { Set::OminousDetection };
            p.texture = Texture::Sheet(set);
            let up = java_velocity(rng, DVec3::ZERO).y * 0.9;
            p.velocity = given + DVec3::Y * up;
            p.friction = 0.96;
            p.gravity = -0.1;
            p.size *= 0.75 * 1.5;
            p.lifetime = (8.0 / rng.range(0.5, 1.0) * 1.5) as u16;
        }
        // `FlyTowardsPositionParticle.VaultConnectionProvider`: a glyph's
        // flight, fading in to 0.6.
        Kind::VaultConnection => {
            p.texture = Texture::Sheet(Set::Vault);
            p.motion = Motion::Glyph;
            p.physics = false;
            p.velocity = given;
            p.pos += given;
            p.previous = p.pos;
            p.size = 0.1 * rng.range(0.2, 0.7) * 1.5;
            let c = rng.range(0.4, 1.0);
            p.color = [c * 0.9, c * 0.9, c, 1.0];
            p.lifetime = 30 + rng.next_int(10) as u16;
        }
        // `FlyStraightTowardsParticle.OminousSpawnProvider`: flies straight
        // in, from blue (-12210434) to white.
        Kind::OminousSpawning => {
            p.texture = Texture::Sheet(Set::OminousSpawning);
            p.motion = Motion::Own(Own::Straight);
            p.physics = false;
            p.velocity = given;
            p.pos += given;
            p.previous = p.pos;
            p.size = 0.1 * rng.range(0.2, 0.7) * rng.range(3.0, 5.0);
            p.color = [69.0 / 255.0, 174.0 / 255.0, 254.0 / 255.0, 1.0];
            p.fade_to = Some([1.0; 3]);
            p.lifetime = 25 + rng.next_int(5) as u16;
        }
        // `ReversePortalParticle`: a portal's mote leaving, slowly at first.
        Kind::ReversePortal => {
            p.texture = Texture::Cell(Set::Generic, rng.next_int(8) as u8);
            p.motion = Motion::Own(Own::Departing);
            p.physics = false;
            p.velocity = given;
            p.size = 0.1 * rng.range(0.5, 0.7) * 1.5;
            let c = rng.range(0.4, 1.0);
            p.color = [c * 0.9, c * 0.3, c, 1.0];
            p.lifetime = 60 + rng.next_int(2) as u16;
        }
        Kind::BubblePop => {
            p.texture = Texture::Sheet(Set::BubblePop);
            p.velocity = given;
            // `yd -= gravity` of 0.008, not 0.04 of it, and no drag.
            p.gravity = 0.2;
            p.friction = 1.0;
            p.lifetime = 4;
        }
        // `GustParticle.SmallProvider`: `scale(0.15F)`.
        Kind::SmallGust => {
            p.texture = Texture::Sprite(Kind::Gust.sprite());
            p.motion = Motion::Stationary;
            p.physics = false;
            p.velocity = DVec3::ZERO;
            p.size = 0.15;
            p.lifetime = 12 + rng.next_int(4) as u16;
            p.emissive = true;
        }
        // `SulfurBubbleParticle`: no motion but what it is given and a
        // little aside; it lasts as long as the water does.
        Kind::SulfurBubble => {
            p.texture = Texture::Cell(Set::WhiteBubble, 0);
            let mut aside = || f64::from(rng.range(-0.02, 0.02));
            p.velocity = DVec3::new(given.x * 0.2 + aside(), 0.0, given.y * 0.2 + aside());
            p.gravity = -0.04;
            p.friction = 0.85;
            p.collision_size = 0.02;
            p.size = rng.range(0.02, 0.04);
            p.lifetime = u16::MAX;
            p.motion = Motion::Own(Own::Swell { from: p.size });
        }
        Kind::NoxiousGas => {
            puff(rng, p, given, DVec3::splat(0.1), 8.0);
            p.texture = Texture::Sheet(Set::NoxiousGas);
            p.gravity = -0.02;
            p.size *= 3.0;
            p.lifetime = (6.0 / rng.range(0.5, 1.0) * 3.0) as u16;
        }
        // `GeyserBaseParticle`, over one block of water until its options
        // say how many ([`Detail::Geyser`]).
        Kind::GeyserBase => {
            puff(rng, p, given, DVec3::splat(f64::from(STEAM)), 8.0);
            p.texture = Texture::Sheet(Set::GeyserBase);
            p.velocity.y = p.velocity.y.abs();
            p.friction = 0.725;
            p.size *= 3.125;
            p.lifetime = (25.0 * rng.range(0.8, 1.0)) as u16;
            let mut aside = || f64::from(rng.range(-0.25, 0.25));
            p.pos += DVec3::new(aside(), aside() + 0.2, aside());
            p.previous = p.pos;
        }
        Kind::GeyserPlume => {
            p.texture = Texture::Sheet(Set::GeyserPlume);
            p.velocity = DVec3::ZERO;
            p.friction = 1.0;
            let mut aside = || rng.range(-0.1, 0.1);
            let spray = [aside(), aside()];
            p.pos += DVec3::new(f64::from(aside()), 0.0, f64::from(aside()));
            p.pos.y += f64::from(rng.next_f32());
            (p.previous, p.origin) = (p.pos, p.pos);
            p.motion = Motion::Own(Own::Jet { water: 1, spray, size: p.size * 0.75, done: false });
            Detail::Geyser { water: 1, burst: 0.0 }.apply(rng, p, given);
        }
        _ => debug_assert!(false, "{kind:?} is System::make's"),
    }
}

/// `RisingParticle`: a flame's motion.
fn rising(rng: &mut Rng, p: &mut Particle, given: DVec3) {
    p.physics = false;
    p.friction = 0.96;
    p.velocity = java_velocity(rng, DVec3::ZERO) * 0.01 + given;
    p.pos += (random_vec(rng) - random_vec(rng)) * 0.05;
    p.previous = p.pos;
    p.lifetime = life(rng, 8.0) + 4;
}

/// Java's `nextGaussian()` on each axis.
pub(super) fn gaussian_vec(rng: &mut Rng) -> DVec3 {
    DVec3::new(gaussian(rng), gaussian(rng), gaussian(rng))
}

/// `FireflyParticle.getFadeAmount`: in over `early` of its life, out over
/// the last `late`.
fn fade(t: f32, late: f32, early: f32) -> f32 {
    if t >= 1.0 - late {
        (1.0 - t) / late
    } else if t <= early {
        t / early
    } else {
        1.0
    }
}

impl Kind {
    /// Java's `ParticleType(true)`: these are made whatever the particles
    /// setting, from any distance.
    pub fn overrides_limiter(self) -> bool {
        matches!(
            self,
            Kind::Explosion
                | Kind::Poof
                | Kind::SquidInk
                | Kind::GlowSquidInk
                | Kind::SweepAttack
                | Kind::Gust
                | Kind::DamageIndicator
                | Kind::SonicBoom
                | Kind::SculkCharge
                | Kind::SculkChargePop
                | Kind::Vibration
                | Kind::Spit
                | Kind::CampfireSmoke
                | Kind::SignalSmoke
                | Kind::Glow
                | Kind::Scrape
                | Kind::WaxOn
                | Kind::WaxOff
                | Kind::ElectricSpark
                | Kind::TrialDetection
                | Kind::OminousDetection
                | Kind::VaultConnection
                | Kind::OminousSpawning
                | Kind::GeyserPlume
                | Kind::GeyserBase
        )
    }

    /// `Particle.speedUpWhenYMotionIsBlocked`: spreads sideways where
    /// something stops its rise.
    pub(super) fn speeds_up(self) -> bool {
        matches!(
            self,
            Kind::DragonBreath
                | Kind::Effect
                | Kind::Smoke
                | Kind::LargeSmoke
                | Kind::Dust
                | Kind::DustTransition
                | Kind::WhiteSmoke
                | Kind::DustPlume
                | Kind::Firefly
                | Kind::ElectricSpark
                | Kind::Glow
                | Kind::Scrape
                | Kind::WaxOn
                | Kind::WaxOff
                | Kind::Witch
                | Kind::InstantEffect
                | Kind::Infested
                | Kind::RaidOmen
                | Kind::TrialOmen
                | Kind::TrialDetection
                | Kind::OminousDetection
                | Kind::NoxiousGas
                | Kind::GeyserPlume
                | Kind::GeyserBase
        )
    }

    /// The block light (0 to 1) a particle adds to its place's at `t` of
    /// its life (`getLightCoords`): flames and glints brighten as they age
    /// (`addSmoothBlockEmission`), sculk and the trial spawner's always
    /// have 15 (`withBlock`).
    pub fn block_light(self, t: f32) -> f32 {
        match self {
            Kind::Flame
            | Kind::SoulFlame
            | Kind::SmallFlame
            | Kind::CopperFlame
            | Kind::ElectricSpark
            | Kind::Glow
            | Kind::Scrape
            | Kind::WaxOn
            | Kind::WaxOff => t,
            Kind::Portal | Kind::ReversePortal | Kind::Glyph | Kind::Nautilus => t.powi(4),
            Kind::SculkCharge
            | Kind::SculkChargePop
            | Kind::SculkSoul
            | Kind::Shriek
            | Kind::Vibration
            | Kind::TrialDetection
            | Kind::OminousDetection
            | Kind::VaultConnection
            | Kind::OminousSpawning
            | Kind::ObsidianTear
            | Kind::FallingTear
            | Kind::LandingTear
            | Kind::LandingLava => 1.0,
            // `FireflyParticle.getLightCoords`.
            Kind::Firefly => fade(t, 0.1, 0.3),
            _ => 0.0,
        }
    }

    /// How opaque a particle is at `t` of its life, on top of its colour's
    /// alpha.
    pub fn opacity(self, t: f32) -> f32 {
        match self {
            Kind::Shriek => 1.0 - t,
            // `LifetimeAlpha(0, 0.6, 0.25, 1)`.
            Kind::VaultConnection => ((t - 0.25) / 0.75).clamp(0.0, 1.0) * 0.6,
            // `NoxiousGasParticle.tick`: fading from halfway, to half.
            Kind::NoxiousGas => 1.0 - (t - 0.5).max(0.0),
            _ => 1.0,
        }
    }
}

/// `FireflyParticle.tick`'s alpha.
pub(super) fn firefly_alpha(t: f32) -> f32 {
    fade(t, 0.3, 0.5)
}

impl Particle {
    /// How much light, 0 to 1, it is seen by besides its place's, `t` of the
    /// way through its life: a drop of lava's in full
    /// (`DripParticle.isGlowing`), whichever drip it is part of.
    pub fn block_light(&self, t: f32) -> f32 {
        match self.style {
            Kind::LavaDrip if !self.honey && !self.nectar => 1.0,
            style => style.block_light(t),
        }
    }
}
