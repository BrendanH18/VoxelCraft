//! Bounded, device-free client particle simulation. Velocities are blocks
//! per Java game tick (20 Hz); rendering interpolates previous/current positions.
//! Gameplay owns requests, never GPU resources. See docs/particles.md.

use std::collections::VecDeque;

use glam::{DVec3, IVec3};

use crate::physics::{BlockSource, Collider};
use crate::world::block::Block;

mod ambient;
mod blast;
mod blocks;
mod bodies;
mod events;
mod firework;
mod motions;
mod moving;
mod providers;
pub mod sheet;
#[cfg(test)]
#[path = "tests.rs"]
mod track8_tests;
mod types;
mod vents;
pub use blast::{blast, explosion};
pub use bodies::{about_body, damage_hearts, landing_dust, player_landing, sparkle, sprint_dust};
pub use events::{Event, evaporation, leaf_data, side_data};
pub use firework::Spark;
pub use motions::{Facing, Own};
pub use providers::{DUST_SCALE, Detail, REDSTONE, SCULK, wire_color};
pub use types::{BlockOption, BlockSound, Burst, Kind, System, dust_color};

pub const CAPACITY: usize = 16_384;
/// v0.16 Track B: the most firework trail copies spawned in one tick.
const TRAIL_CAPACITY: usize = 2048;
/// v1.0 gap track 6e: dripstone landings reported in one tick, at most.
const LANDED_CAPACITY: usize = 64;
const REQUEST_CAPACITY: usize = 1024;
/// v1.14 Track 7: how long a totem's particles keep coming
/// (`createTrackingEmitter(entity, TOTEM_OF_UNDYING, 30)`).
pub const TOTEM_TICKS: u8 = 30;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Setting {
    #[default]
    All,
    Decreased,
    Minimal,
}

impl Setting {
    pub fn name(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Decreased => "Decreased",
            Self::Minimal => "Minimal",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Decreased,
            Self::Decreased => Self::Minimal,
            Self::Minimal => Self::All,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Texture {
    /// The renderer resolves the block's particle icon, independently of mesh packing.
    Block(Block),
    /// An ambient block marker belongs to the player who held the item
    /// when it appeared. Split-screen views share a particle pool.
    Marker {
        block: Block,
        viewer: crate::entity::PlayerId,
    },
    Sprite(u16),
    /// v1.0 gap Track 2g: the item's picture (Java's item atlas sprite for
    /// `ItemParticleOption`), a layer as `Item::icon_layer` gives it: an
    /// item icon, or a block layer for the items drawn from one.
    Item(u16),
    /// R16b: a falling leaf's own sprite (`layer` in the sprite array), in
    /// the colour of `tint`'s leaves where it grows (`TintedLeavesProvider`'s
    /// `getClientLeafTintColor`), or its own colour without one.
    Leaf {
        tint: Option<Block>,
        layer: u16,
    },
    /// v1.9 Track 3: one fixed layer of the sprite array, for a particle
    /// that keeps the sprite its provider picked for life
    /// (`SpriteSet.get(random)`) instead of ageing through the frames.
    Frame(u16),
    /// v1.14 Track 8: a set of the sheet's sprites, by age.
    Sheet(sheet::Set),
    /// v1.14 Track 8: one of the sheet's sprites.
    Cell(sheet::Set, u8),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Motion {
    #[default]
    Normal,
    Bubble,
    Splash,
    Portal,
    Glyph,
    Stationary,
    DripHang,
    /// v1.0 R15b: `WaterCurrentDownParticle.tick`'s spiral angle.
    CurrentDown {
        angle: f32,
        radius: f32,
    },
    /// v1.0 second gap round R16: Java's `FallingParticle` (falling
    /// leaves): its flow-away and swirl scales (`xaFlowScale`,
    /// `zaFlowScale`), swirl period (radians), side acceleration and flags.
    FallingLeaves {
        xa: f32,
        za: f32,
        period: f32,
        wind: f32,
        swirl: bool,
        flow: bool,
    },
    /// v1.9 Track 3: Java 26.4's `FreezingParticle`: its spin
    /// (`rotSpeed`) and whether it has landed.
    Freezing {
        rot_speed: f32,
        landed: bool,
    },
    /// v1.10 Track 5: `FallingDustParticle`'s spin (`rotSpeed`).
    FallingDust {
        rot_speed: f32,
    },
    /// v1.14 Track 8: one of the motions in `particles::motions`.
    Own(Own),
}

/// A single particle request. Sizes are billboard half-widths, not collision sizes.
#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub pos: DVec3,
    pub previous: DVec3,
    pub origin: DVec3,
    pub velocity: DVec3,
    pub texture: Texture,
    /// Normalized sub-UV rectangle (terrain uses a quarter of the block icon).
    pub uv: [f32; 4],
    pub color: [f32; 4],
    pub size: f32,
    pub gravity: f64,
    pub friction: f64,
    pub age: u16,
    pub lifetime: u16,
    pub physics: bool,
    pub collision_size: f64,
    pub emissive: bool,
    pub motion: Motion,
    pub style: Kind,
    pub successor_lifetime: u16,
    pub landing_lifetime: u16,
    /// v0.16 Track B: a firework spark's fade colour, trail and twinkle.
    pub spark: Option<Spark>,
    /// v1.0 gap track 6e: a pointed dripstone's drop
    /// (`DripstoneFallAndLandParticle`), which sounds as it lands.
    pub dripstone: bool,
    /// R16b: a beehive's honey drop, which lands with its own sound.
    pub honey: bool,
    /// R11d: a bee's falling nectar (`DripParticle.FallingParticle`), gone
    /// where it lands.
    pub nectar: bool,
    /// R16b: `SingleQuadParticle.roll` (radians), last tick's, and
    /// `FallingParticle`'s `rotSpeed` and `spinAcceleration`.
    pub roll: f32,
    pub roll_o: f32,
    pub spin: f32,
    pub spin_accel: f32,
    /// v1.14 Track 8: the colour it has turned to by the end of its life
    /// (`DustColorTransitionParticle`).
    pub fade_to: Option<[f32; 3]>,
    /// v1.14 Track 8: it pops as it leaves the water
    /// (`BubbleColumnUpParticle.popChance`, drawn as it is made).
    pub pops: bool,
    /// Set by the tick a dripstone drop lands in, for [`Pool::tick`].
    landed: bool,
    stopped: bool,
    on_ground: bool,
    random_state: u64,
}

impl Particle {
    /// `BlockMarker`: a whole sprite, still for 80 ticks. Explicit
    /// /particle markers and a Creative player's markers share the motion.
    fn block_marker(pos: DVec3, texture: Texture) -> Self {
        let mut p = Self::new(pos, texture);
        p.origin = pos.floor();
        p.motion = Motion::Stationary;
        p.physics = false;
        p.size = 0.5;
        p.lifetime = 80;
        p
    }

    pub fn new(pos: DVec3, texture: Texture) -> Self {
        Self {
            pos,
            previous: pos,
            origin: pos,
            velocity: DVec3::ZERO,
            texture,
            uv: [0.0, 0.0, 1.0, 1.0],
            color: [1.0; 4],
            size: 0.1,
            gravity: 0.0,
            friction: 0.98,
            age: 0,
            lifetime: 20,
            physics: true,
            collision_size: 0.2,
            emissive: false,
            motion: Motion::Normal,
            style: Kind::Smoke,
            successor_lifetime: 64,
            landing_lifetime: 20,
            spark: None,
            dripstone: false,
            honey: false,
            nectar: false,
            roll: 0.0,
            roll_o: 0.0,
            spin: 0.0,
            spin_accel: 0.0,
            fade_to: None,
            pops: false,
            landed: false,
            stopped: false,
            on_ground: false,
            random_state: pos.x.to_bits() ^ pos.z.to_bits() ^ 0x5350_4c41_5348,
        }
    }

    #[cfg(test)]
    fn tick<W: BlockSource + ?Sized>(&mut self, world: &W) -> bool {
        self.tick_in(world, &mut Vec::new())
    }

    /// One tick; `near` is room for the blocks round it.
    fn tick_in<W: BlockSource + ?Sized>(&mut self, world: &W, near: &mut Vec<Collider>) -> bool {
        self.previous = self.pos;
        // v1.14 Track 8: a shriek's later rings wait their turn.
        if let Motion::Own(Own::Shriek { delay: delay @ 1.. }) = self.motion {
            self.motion = Motion::Own(Own::Shriek { delay: delay - 1 });
            return true;
        }
        if self.age >= self.lifetime {
            if let Motion::Own(own) = self.motion
                && own.renew(self)
            {
                // It goes on as something else.
            } else if self.motion == Motion::DripHang {
                self.motion = Motion::Normal;
                self.age = 0;
                self.lifetime = self.successor_lifetime;
                // R16b: honey falls slowly (`HoneyFallProvider`: gravity
                // 0.01) in its falling colour.
                self.gravity = if self.honey { 0.25 } else { 1.5 };
                self.friction = 0.98;
                self.texture = Texture::Cell(sheet::Set::Drip, 1);
                if self.honey {
                    self.color = [0.582, 0.448, 0.082, 1.0];
                } else if self.style == Kind::LavaDrip {
                    self.color = [1.0, 0.2857143, 0.083333336, 1.0];
                }
            } else {
                return false;
            }
        }
        self.age += 1;
        let t = self.age as f64 / self.lifetime.max(1) as f64;
        // v0.16 Track B: the firework flash grows and fades in place.
        if self.style == Kind::FireworkFlash {
            firework::tick_flash(self);
            return true;
        }
        match self.motion {
            Motion::Stationary => return true,
            Motion::DripHang => {
                // `CoolingDripHangParticle`: lava cools from yellow to red.
                if self.style == Kind::LavaDrip && !self.honey {
                    self.color = [1.0, 16.0 / (self.age as f32 + 16.0), 4.0 / (self.age as f32 + 8.0), 1.0];
                }
                // `HoneyHangProvider`: honey a hundredth as heavy.
                self.velocity.y -= if self.honey { 1.2e-5 } else { 0.0012 };
            }
            Motion::Portal => {
                self.pos = self.origin + self.velocity * (1.0 + t - 2.0 * t * t) + DVec3::Y * (1.0 - t);
                return true;
            }
            // v1.0 R15b: `WaterCurrentDownParticle.tick`: the sideways speed
            // swings toward the angle and keeps 0.07 of itself; the angle
            // turns 0.08 a tick; it sinks at 0.05.
            // v1.14 Track 8: round `radius`, 0.5 in a whirlpool since 26.4
            // (0.6 before).
            Motion::CurrentDown { ref mut angle, radius } => {
                self.velocity.x = (self.velocity.x + f64::from(radius * angle.cos())) * 0.07;
                self.velocity.z = (self.velocity.z + f64::from(radius * angle.sin())) * 0.07;
                *angle += 0.08;
            }
            Motion::Glyph => {
                self.pos = self.origin + self.velocity * (1.0 - t) - DVec3::Y * (1.2 * t.powi(4));
                return true;
            }
            // `FallingParticle.tick`: the flow away and the swirl build with
            // the leaf's age (300 ticks), against its own gravity.
            Motion::FallingLeaves { xa, za, period, wind, swirl, flow } => {
                let age = (f64::from(self.age) / 300.0).min(1.0);
                let (mut ax, mut az) = (0.0, 0.0);
                if flow {
                    ax += f64::from(xa) * age.powf(1.25);
                    az += f64::from(za) * age.powf(1.25);
                }
                if swirl {
                    ax += age * (age * f64::from(period)).cos() * f64::from(wind);
                    az += age * (age * f64::from(period)).sin() * f64::from(wind);
                }
                self.velocity.x += ax * 0.0025;
                self.velocity.z += az * 0.0025;
                self.velocity.y -= self.gravity;
                // R16b: the spin, quickening (`rotSpeed`, `roll`).
                self.spin += self.spin_accel / 20.0;
                self.roll_o = self.roll;
                self.roll += self.spin / 20.0;
            }
            // v1.9 Track 3: `FreezingParticle.tick`: the spin slows as it
            // ages, and landing leaves it twenty ticks more (once).
            Motion::Freezing { rot_speed, ref mut landed } => {
                self.roll_o = self.roll;
                self.roll += std::f32::consts::PI * rot_speed * 2.0 * (f32::from(self.age) / -8.0).exp();
                if self.on_ground && !*landed {
                    self.lifetime = self.age + 20;
                    *landed = true;
                }
            }
            // v1.10 Track 5: `FallingDustParticle.tick`: the spin, stopped
            // (and the roll reset) once it lies on the ground.
            Motion::FallingDust { rot_speed } => {
                self.roll_o = self.roll;
                self.roll += std::f32::consts::PI * rot_speed * 2.0;
                if self.on_ground {
                    self.roll = 0.0;
                    self.roll_o = 0.0;
                }
            }
            // `SingleQuadParticle.tick`'s `yd -= 0.04 * gravity`.
            Motion::Bubble => self.velocity.y -= 0.04 * self.gravity,
            Motion::Splash => self.velocity.y -= self.gravity,
            Motion::Normal => self.velocity.y -= 0.04 * self.gravity,
            Motion::Own(own) => match own.before(self) {
                motions::Step::Move => {}
                motions::Step::Moved(kept) => return kept,
            },
        }
        if !self.stopped {
            // `Particle.move`: held sideways it only loses that speed; held
            // up or down it stays where it is from the next tick on.
            let wanted = self.velocity;
            let moved = if self.physics { moving::allowed(world, self, near) } else { wanted };
            self.pos += moved;
            self.stopped = wanted.y.abs() >= 1.0e-5 && moved.y.abs() < 1.0e-5;
            self.on_ground = wanted.y != moved.y && wanted.y < 0.0;
            for axis in [0, 2] {
                if wanted[axis] != moved[axis] {
                    self.velocity[axis] = 0.0;
                }
            }
            if self.on_ground {
                // `FreezingParticle.tick` replaces the base tick
                // that slows a grounded particle.
                // v1.10 Track 5: as does `FallingDustParticle.tick`.
                if !matches!(self.motion, Motion::Freezing { .. } | Motion::FallingDust { .. }) {
                    self.velocity.x *= 0.7;
                    self.velocity.z *= 0.7;
                }
                // The falling drop gives way to `LANDING_LAVA` where it
                // lands; a dripstone's also sounds (`landed`).
                if self.nectar {
                    return false;
                }
                if self.style == Kind::LavaDrip && self.motion == Motion::Normal {
                    self.motion = Motion::Stationary;
                    self.texture = Texture::Cell(sheet::Set::Drip, 2);
                    self.age = 0;
                    self.lifetime = self.landing_lifetime;
                    self.landed = self.dripstone || self.honey;
                    // R16b: `HoneyLandProvider`: 128 / (r × 0.8 + 0.2)
                    // ticks, in the landed colour.
                    if self.honey {
                        self.lifetime = self.landing_lifetime * 8;
                        self.color = [0.522, 0.408, 0.082, 1.0];
                    }
                }
                // v1.0 gap track 6e: a falling dripstone water drop is
                // gone where it lands; `Pool::tick` reports it, and the
                // system spawns Java's `SPLASH` there and its sound
                // (`DripstoneFallAndLandParticle.postMoveUpdate`).
                if self.style == Kind::WaterDrip && self.motion == Motion::Normal {
                    self.landed = true;
                    return false;
                }
            }
        }
        // `WaterDropParticle.tick`: half of those on the ground go each tick.
        if self.motion == Motion::Splash && self.on_ground {
            self.random_state = self.random_state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            if self.random_state >> 63 == 0 {
                return false;
            }
        }
        if matches!(self.texture, Texture::Sprite(_) | Texture::Sheet(_))
            && matches!(self.style, Kind::Crit | Kind::MagicCrit | Kind::DamageIndicator)
        {
            self.color[1] *= 0.96;
            self.color[2] *= 0.9;
        }
        if self.style.speeds_up() && self.pos.y == self.previous.y {
            self.velocity.x *= 1.1;
            self.velocity.z *= 1.1;
        }
        if self.style == Kind::DragonBreath {
            self.velocity.x *= self.friction;
            self.velocity.z *= self.friction;
        } else {
            self.velocity *= self.friction;
        }
        // v1.9 Track 3: `FreezingParticle` falls after its move, to at
        // most 0.14 a tick.
        // v1.10 Track 5: and so does `FallingDustParticle`.
        if matches!(self.motion, Motion::Freezing { .. } | Motion::FallingDust { .. }) {
            self.velocity.y = (self.velocity.y - 0.003).max(-0.14);
        }
        // v1.2 Track 7: `SimpleAnimatedParticle.tick`: fading from halfway
        // (`1 - (age - lifetime / 2) / lifetime`).
        let ink = matches!(self.style, Kind::SquidInk | Kind::GlowSquidInk);
        if ink || self.style == Kind::Totem {
            let half = i32::from(self.lifetime / 2);
            if i32::from(self.age) > half {
                self.color[3] = 1.0 - (f32::from(self.age) - half as f32) / f32::from(self.lifetime.max(1));
            }
        }
        // `SquidInkParticle.tick`: sinking 0.0074 a tick where its block is
        // air.
        if ink && world.block(self.pos.floor().as_ivec3()).is_some_and(|b| b == Block::AIR) {
            self.velocity.y -= 0.0074;
        }
        if self.style == Kind::LavaDrip && world.block(self.pos.floor().as_ivec3()).is_some_and(Block::is_lava) {
            return false;
        }
        // `FallingParticle`: gone on the ground, or once a wall stops it.
        if matches!(self.motion, Motion::FallingLeaves { .. })
            && (self.on_ground || (self.age > 1 && (self.velocity.x == 0.0 || self.velocity.z == 0.0)))
        {
            return false;
        }
        // `DripParticle.preMoveUpdate`: a water drop meeting water is gone.
        if self.style == Kind::WaterDrip && world.block(self.pos.floor().as_ivec3()).is_some_and(Block::holds_water) {
            return false;
        }
        if matches!(self.motion, Motion::Bubble | Motion::CurrentDown { .. })
            && !world.block(self.pos.floor().as_ivec3()).is_some_and(Block::holds_water)
        {
            // v1.14 Track 8: `BubbleColumnUpParticle.tick`: some pop.
            self.landed = self.pops;
            return false;
        }
        if self.motion == Motion::Splash
            && world
                .block(self.pos.floor().as_ivec3())
                .is_some_and(|b| b.is_fluid() && self.pos.y.fract() < 1.0 - b.fluid_drop() as f64 / 16.0)
        {
            return false;
        }
        if let Motion::Own(own) = self.motion {
            return own.after(self, world);
        }
        true
    }
}

/// Pure simulation actions can enqueue client visuals without knowing a device exists.
#[derive(Clone, Copy, Debug)]
pub enum Request {
    Particle(Particle),
    Burst(Burst),
    Tracking(Burst),
    Explosion {
        pos: DVec3,
        large: bool,
    },
    /// v1.2 Track 7: `GustSeedParticle`, a wind explosion's particle
    /// (`gust_emitter_large` for a breeze's wind charge and Wind Burst,
    /// `gust_emitter_small` for a player's charge, by `Explosion.isSmall`).
    GustEmitter {
        pos: DVec3,
        large: bool,
    },
    Break {
        cell: IVec3,
        block: Block,
    },
    Hit {
        cell: IVec3,
        block: Block,
        face: IVec3,
    },
    /// Java level event 2003: the portal ring when an eye of ender shatters.
    EyeBreak {
        pos: DVec3,
    },
    /// v1.0 gap Track 2g: one `ItemParticleOption` particle of `item` at
    /// `pos` with `vel` (blocks a tick): `BreakingItemParticle.Provider`.
    Item {
        pos: DVec3,
        vel: DVec3,
        item: crate::item::Item,
    },
    /// R11f: one `BlockParticleOption(BLOCK)` terrain particle of `block`
    /// at `pos` moving at `vel` (blocks a tick), from the block at `cell`:
    /// `Entity.spawnSprintParticle` (a rabbit's hop, entity event 1).
    Sprint {
        pos: DVec3,
        vel: DVec3,
        cell: IVec3,
        block: Block,
    },
    /// v1.12 Track 6: one `block_marker`, `dust_pillar` or `block_crumble`
    /// particle of `block` at `pos`, given `vel` (blocks a tick), as
    /// `/particle` sends them.
    BlockOption {
        kind: BlockOption,
        pos: DVec3,
        vel: DVec3,
        block: Block,
    },
    /// v1.0 gap Track 2h: level event 1500 (`ComposterBlock.handleFill`):
    /// a composter at `cell` was filled (its sound is the game's).
    Composter {
        cell: IVec3,
    },
    /// v1.0 gap Track 2h: happy-villager particles at `cell`: level event
    /// 1505 (`BoneMealItem.addGrowthParticles`, `bone_meal`) or 2011 (a
    /// bee's growth, `ParticleUtils.spawnParticleInBlock`), with Java's
    /// `count` (15).
    Growth {
        cell: IVec3,
        count: u8,
        bone_meal: bool,
    },
    /// R11d: `count` `BlockParticleOption` particles of `block` at `pos`
    /// with no speed of their own (`Sniffer.emitDiggingParticles`' 30 a
    /// tick at the head).
    Terrain {
        pos: DVec3,
        block: Block,
        count: u8,
    },
    /// R11d: one of `Bee.tick`'s `FALLING_NECTAR` particles at `pos`.
    Nectar {
        pos: DVec3,
    },
    /// HoneyBlock entity events 53/54 and slide sound.
    Honey {
        pos: DVec3,
        count: u8,
        sound: bool,
    },
    /// v0.16 Track B: a firework burst (entity event 17,
    /// `FireworkParticles.Starter`) from a rocket's `fireworks`.
    Firework {
        pos: DVec3,
        vel: DVec3,
        fireworks: Option<crate::inventory::components::StackPayload>,
    },
    /// v1.2 Track 5 (UX-02): entity event 46 (`LivingEntity.handleEntityEvent`,
    /// sent by `randomTeleport`): 128 `PORTAL` particles along `old` → `new`
    /// (the entity's `xo` and position as the client has them), across twice
    /// its `width` and up its `height`.
    EntityTeleport {
        old: DVec3,
        new: DVec3,
        width: f32,
        height: f32,
    },
    /// v1.2 Track 5 (UX-02): level event 2017
    /// (`LevelEventHandler.singleBlockTeleportationParticles`, sent by
    /// `TeleportRandomlyConsumeEffect`): 128 `PORTAL` particles between the
    /// block an entity left and the one it reached.
    BlockTeleport {
        from: IVec3,
        to: IVec3,
    },
    /// v1.14 Track 8: one of Java's level events that make particles, at
    /// `pos` (a block's centre), with the event's `data`.
    Event {
        pos: DVec3,
        event: Event,
        data: u32,
    },
    /// v1.14 Track 8: `ServerLevel.sendParticles` of `count` `block`
    /// particles: `spread` and `speed` are standard deviations.
    Blocks {
        pos: DVec3,
        block: Block,
        count: u16,
        spread: DVec3,
        speed: f64,
    },
}

/// v1.14 Track 8: the most particles one [`Request::Blocks`] makes: the
/// hardest landing's 2.5 × 150.
const BLOCKS_LIMIT: u16 = 375;

/// v1.0 gap Track 2g: `LivingEntity.spawnItemParticles(stack, count)`, for
/// eating (`Consumable.emitParticlesAndSounds`: 5 a chew, 16 on finishing)
/// and a broken tool (`breakItem`: 5): each particle 0.6 ahead of the eyes,
/// 0.3 to 0.9 down the view and up to 0.15 aside, moving up to 0.05 aside
/// and 0.1 to 0.2 up the view, then 0.05 up (blocks a tick). `forward` is
/// the unit view direction; `seed` the client's random draw.
pub fn living_item_particles(
    item: crate::item::Item,
    eye: DVec3,
    forward: DVec3,
    count: u32,
    seed: u64,
) -> impl Iterator<Item = Request> {
    let side = forward.cross(DVec3::Y).normalize_or(DVec3::X);
    let up = side.cross(forward).normalize_or(DVec3::Y);
    let mut rng = crate::entity::Rng::new(seed);
    (0..count).map(move |_| {
        let dx = (f64::from(rng.next_f32()) - 0.5) * 0.1;
        let dy = f64::from(rng.next_f32()) * 0.1 + 0.1;
        let vel = side * dx + up * dy + DVec3::Y * 0.05;
        let y = -f64::from(rng.next_f32()) * 0.6 - 0.3;
        let x = (f64::from(rng.next_f32()) - 0.5) * 0.3;
        Request::Item { pos: eye + side * x + up * y + forward * 0.6, vel, item }
    })
}

impl Request {
    /// v1.14 Track 8: `event` at the block `cell`.
    pub fn event(cell: IVec3, event: Event, data: u32) -> Request {
        Request::Event { pos: cell.as_dvec3() + DVec3::splat(0.5), event, data }
    }

    /// v1.14 Track 7: one tick of a totem's `TrackingEmitter` round an
    /// entity whose box is `size` about `middle`: particles start within a
    /// quarter of the box and fly outward.
    pub fn totem(middle: DVec3, size: DVec3) -> Self {
        Self::Tracking(Burst { spread: size / 4.0, ..Burst::new(Kind::Totem, middle, 16) })
    }

    /// Where the effect happens, for range checks.
    pub fn pos(&self) -> DVec3 {
        match self {
            Request::Particle(p) => p.pos,
            Request::Burst(b) | Request::Tracking(b) => b.pos,
            Request::Explosion { pos, .. }
            | Request::GustEmitter { pos, .. }
            | Request::EyeBreak { pos }
            | Request::Honey { pos, .. }
            | Request::Terrain { pos, .. }
            | Request::Nectar { pos }
            | Request::Item { pos, .. }
            | Request::Sprint { pos, .. }
            | Request::BlockOption { pos, .. }
            | Request::Event { pos, .. }
            | Request::Blocks { pos, .. }
            | Request::Firework { pos, .. } => *pos,
            Request::EntityTeleport { new, .. } => *new,
            Request::BlockTeleport { from, .. } => from.as_dvec3() + DVec3::splat(0.5),
            Request::Break { cell, .. }
            | Request::Hit { cell, .. }
            | Request::Composter { cell }
            | Request::Growth { cell, .. } => cell.as_dvec3() + DVec3::splat(0.5),
        }
    }

    /// A compact JSON form for LAN clients. Raw single particles are not sent.
    pub fn to_json(&self) -> Option<serde_json::Value> {
        use serde_json::json;
        let v = |p: DVec3| [p.x, p.y, p.z];
        let c = |p: IVec3| [p.x, p.y, p.z];
        Some(match self {
            Request::Particle(_) => return None,
            Request::Burst(b) | Request::Tracking(b) => json!({
                "t": if matches!(self, Request::Burst(_)) { "b" } else { "t" },
                "k": b.kind as u8, "p": v(b.pos), "v": v(b.velocity), "s": v(b.spread), "vs": v(b.velocity_spread),
                "n": b.count, "c": b.color, "f": b.forced, "i": b.important, "g": b.gaussian,
                "x": b.detail.map(Detail::to_json),
            }),
            Request::Explosion { pos, large } => json!({"t": "x", "p": v(*pos), "l": large}),
            Request::GustEmitter { pos, large } => json!({"t": "ge", "p": v(*pos), "l": large}),
            Request::Break { cell, block } => json!({"t": "r", "p": c(*cell), "b": block.0}),
            Request::Hit { cell, block, face } => json!({"t": "h", "p": c(*cell), "b": block.0, "d": c(*face)}),
            Request::EyeBreak { pos } => json!({"t": "e", "p": v(*pos)}),
            Request::Item { pos, vel, item } => json!({"t": "it", "p": v(*pos), "v": v(*vel), "i": item.0}),
            Request::Sprint { pos, vel, cell, block } => {
                json!({"t": "sp", "p": v(*pos), "v": v(*vel), "c": c(*cell), "b": block.0})
            }
            Request::BlockOption { kind, pos, vel, block } => {
                json!({"t": "bo", "k": *kind as u8, "p": v(*pos), "v": v(*vel), "b": block.0})
            }
            Request::Honey { pos, count, sound } => json!({"t": "honey", "p": v(*pos), "n": count, "sound": sound}),
            Request::Terrain { pos, block, count } => json!({"t": "td", "p": v(*pos), "b": block.0, "n": count}),
            Request::Nectar { pos } => json!({"t": "nc", "p": v(*pos)}),
            Request::Composter { cell } => json!({"t": "cf", "p": c(*cell)}),
            Request::Growth { cell, count, bone_meal } => json!({"t": "gr", "p": c(*cell), "n": count, "b": bone_meal}),
            Request::Firework { pos, vel, fireworks } => {
                json!({"t": "fw", "p": v(*pos), "v": v(*vel), "f": fireworks.map(|f| f.field())})
            }
            Request::EntityTeleport { old, new, width, height } => {
                json!({"t": "et", "o": v(*old), "p": v(*new), "w": width, "h": height})
            }
            Request::BlockTeleport { from, to } => json!({"t": "bt", "p": c(*from), "d": c(*to)}),
            Request::Event { pos, event, data } => json!({"t": "ev", "p": v(*pos), "k": *event as u8, "d": data}),
            Request::Blocks { pos, block, count, spread, speed } => {
                json!({"t": "bs", "p": v(*pos), "b": block.0, "n": count, "s": v(*spread), "v": speed})
            }
        })
    }

    /// Parses [`Request::to_json`], rejecting anything malformed or unbounded.
    pub fn from_json(j: &serde_json::Value) -> Option<Request> {
        let v = |k: &str| -> Option<DVec3> {
            let a = j[k].as_array()?;
            let p = DVec3::new(a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?);
            (p.is_finite() && p.abs().max_element() < 1.0e8).then_some(p)
        };
        let c = |k: &str| -> Option<IVec3> {
            let a = j[k].as_array()?;
            Some(IVec3::new(
                i32::try_from(a.first()?.as_i64()?).ok()?,
                i32::try_from(a.get(1)?.as_i64()?).ok()?,
                i32::try_from(a.get(2)?.as_i64()?).ok()?,
            ))
        };
        let block = || -> Option<Block> {
            let b = Block(u16::try_from(j["b"].as_u64()?).ok()?);
            ((b.0 as usize) < crate::world::block::STATE_CAPACITY).then_some(b)
        };
        Some(match j["t"].as_str()? {
            t @ ("b" | "t") => {
                let mut b = Burst::new(
                    *Kind::ALL.get(j["k"].as_u64()? as usize)?,
                    v("p")?,
                    u16::try_from(j["n"].as_u64()?).ok()?.min(256),
                );
                b.velocity = v("v")?;
                b.spread = v("s")?;
                b.velocity_spread = v("vs")?;
                b.color = j["c"].as_array().and_then(|a| {
                    let f = |i: usize| a.get(i).and_then(serde_json::Value::as_f64).map(|x| x as f32);
                    Some([f(0)?, f(1)?, f(2)?, f(3)?])
                });
                b.forced = j["f"] == true;
                b.important = j["i"] == true;
                b.gaussian = j["g"] == true;
                if !j["x"].is_null() {
                    b.detail = Some(Detail::from_json(&j["x"])?);
                }
                if t == "b" { Request::Burst(b) } else { Request::Tracking(b) }
            }
            "x" => Request::Explosion { pos: v("p")?, large: j["l"] == true },
            "ge" => Request::GustEmitter { pos: v("p")?, large: j["l"] == true },
            "r" => Request::Break { cell: c("p")?, block: block()? },
            "h" => Request::Hit { cell: c("p")?, block: block()?, face: c("d")?.clamp(IVec3::NEG_ONE, IVec3::ONE) },
            "e" => Request::EyeBreak { pos: v("p")? },
            "sp" => Request::Sprint {
                pos: v("p")?,
                vel: v("v")?.clamp(DVec3::splat(-4.0), DVec3::splat(4.0)),
                cell: c("c")?,
                block: block()?,
            },
            "bo" => Request::BlockOption {
                kind: *BlockOption::ALL.get(usize::try_from(j["k"].as_u64()?).ok()?)?,
                pos: v("p")?,
                vel: v("v")?.clamp(DVec3::splat(-4.0), DVec3::splat(4.0)),
                block: block()?,
            },
            "it" => Request::Item {
                pos: v("p")?,
                vel: v("v")?.clamp(DVec3::splat(-4.0), DVec3::splat(4.0)),
                item: crate::item::Item::all_items().find(|i| u64::from(i.0) == j["i"].as_u64().unwrap_or(u64::MAX))?,
            },
            "honey" => Request::Honey {
                pos: v("p")?,
                count: u8::try_from(j["n"].as_u64()?).ok()?.min(10),
                sound: j["sound"] == true,
            },
            "nc" => Request::Nectar { pos: v("p")? },
            "td" => {
                Request::Terrain { pos: v("p")?, block: block()?, count: u8::try_from(j["n"].as_u64()?).ok()?.min(64) }
            }
            "cf" => Request::Composter { cell: c("p")? },
            "et" => Request::EntityTeleport {
                old: v("o")?,
                new: v("p")?,
                width: (j["w"].as_f64()? as f32).clamp(0.0, 16.0),
                height: (j["h"].as_f64()? as f32).clamp(0.0, 16.0),
            },
            "bt" => Request::BlockTeleport { from: c("p")?, to: c("d")? },
            "ev" => Request::Event {
                pos: v("p")?,
                event: *Event::ALL.get(usize::try_from(j["k"].as_u64()?).ok()?)?,
                data: u32::try_from(j["d"].as_u64()?).ok()?,
            },
            "bs" => Request::Blocks {
                pos: v("p")?,
                block: block()?,
                count: u16::try_from(j["n"].as_u64()?).ok()?.min(BLOCKS_LIMIT),
                spread: v("s")?.clamp(DVec3::ZERO, DVec3::splat(8.0)),
                speed: j["v"].as_f64()?.clamp(0.0, 4.0),
            },
            "gr" => Request::Growth {
                cell: c("p")?,
                count: u8::try_from(j["n"].as_u64()?).ok()?.min(64),
                bone_meal: j["b"] == true,
            },
            "fw" => Request::Firework {
                pos: v("p")?,
                vel: v("v")?,
                fireworks: match &j["f"] {
                    serde_json::Value::Null => None,
                    f => crate::inventory::components::Payload::from_field(f.as_str()?)?
                        .filter(|p| matches!(p.get(), crate::inventory::components::Payload::Fireworks(_))),
                },
            },
            _ => return None,
        })
    }
}

/// A bounded request mailbox; oldest requests are evicted if the client isn't polling.
pub struct Requests(VecDeque<Request>);

impl Default for Requests {
    fn default() -> Self {
        Self(VecDeque::with_capacity(REQUEST_CAPACITY))
    }
}

impl Requests {
    pub fn extend(&mut self, requests: impl IntoIterator<Item = Request>) {
        requests.into_iter().for_each(|r| self.push(r));
    }

    pub fn push(&mut self, request: Request) {
        if self.0.len() == REQUEST_CAPACITY {
            self.0.pop_front();
        }
        self.0.push_back(request);
    }

    pub fn pop(&mut self) -> Option<Request> {
        self.0.pop_front()
    }

    pub fn drain(&mut self) -> impl Iterator<Item = Request> + '_ {
        self.0.drain(..)
    }

    /// Requests waiting (at most the mailbox's capacity).
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A FIFO pool matching Java's oldest-particle eviction. All backing storage
/// is reserved at construction; tick, spawn and iteration never allocate.
pub struct Pool {
    particles: VecDeque<Particle>,
    /// v0.16 Track B: firework spark trails left this tick (reserved once).
    trails: Vec<Particle>,
    /// v1.0 gap track 6e: where dripstone drops landed this tick, and
    /// whether each was lava.
    /// R16b: and whether it was a dripstone's (which sounds).
    pub(super) landed: Vec<(DVec3, bool, bool, bool)>,
    /// v1.14 Track 8: where a bubble column's bubbles popped this tick.
    pub(super) popped: Vec<DVec3>,
    /// The block boxes round the particle being moved.
    near: Vec<Collider>,
    /// v1.14 Track 8: how many drifting spore blossom motes there are
    /// (`ParticleLimit.SPORE_BLOSSOM`), as of the last tick.
    pub(super) spores: usize,
}

impl Default for Pool {
    fn default() -> Self {
        Self {
            particles: VecDeque::with_capacity(CAPACITY),
            trails: Vec::with_capacity(TRAIL_CAPACITY),
            landed: Vec::with_capacity(LANDED_CAPACITY),
            popped: Vec::with_capacity(LANDED_CAPACITY),
            near: Vec::with_capacity(64),
            spores: 0,
        }
    }
}

impl Pool {
    pub fn spawn(&mut self, particle: Particle) {
        self.spores += usize::from(particle.style == Kind::SporeAir);
        if self.particles.len() == CAPACITY {
            self.particles.pop_front();
        }
        self.particles.push_back(particle);
    }

    pub fn clear(&mut self) {
        self.particles.clear();
        self.spores = 0;
    }

    pub fn iter(&self) -> impl Iterator<Item = &Particle> {
        self.particles.iter()
    }

    pub fn tick<W: BlockSource + ?Sized>(&mut self, world: &W) {
        let mut trails = std::mem::take(&mut self.trails);
        let (landed, popped, near) = (&mut self.landed, &mut self.popped, &mut self.near);
        self.spores = 0;
        let spores = &mut self.spores;
        self.particles.retain_mut(|p| {
            let keep = p.tick_in(world, near);
            *spores += usize::from(keep && p.style == Kind::SporeAir);
            if p.landed {
                p.landed = false;
                if p.pops {
                    if popped.len() < LANDED_CAPACITY {
                        popped.push(p.pos);
                    }
                } else if landed.len() < LANDED_CAPACITY {
                    landed.push((p.pos, p.style == Kind::LavaDrip, p.dripstone, p.honey));
                }
            }
            if keep
                && p.spark.is_some()
                && let Some(copy) = firework::after_spark_tick(p)
                && trails.len() < TRAIL_CAPACITY
            {
                trails.push(copy);
            }
            keep
        });
        for p in trails.drain(..) {
            self.spawn(p);
        }
        self.trails = trails;
    }
}

/// Shared player movement presentation for desktop, controller and CLI sessions.
pub fn movement_effects(player: &crate::player::Player, previous: DVec3, world: &mut crate::world::World) {
    world.honey_contact_effects(player);
    water_entry(player, previous, world);
}

/// Shared player movement feedback; both the host and headless agents call
/// this after movement. Lava never produces water particles.
pub fn water_entry(player: &crate::player::Player, previous: DVec3, world: &mut crate::world::World) {
    let wet = |pos: DVec3| world.get_block((pos + DVec3::Y * 0.3).floor().as_ivec3()).is_some_and(Block::holds_water);
    if !wet(player.pos) || wet(previous) {
        return;
    }
    // Java counts `1 + width * 20` and spreads across the width. v1.12
    // Track 7: the height is 26.4's water surface
    // ([`crate::player::fluid::splash_top`]: 8/9 up a still source, the
    // whole cell under more water), which keeps the bubbles in water.
    let count = (1.0 + crate::player::HALF_WIDTH * 40.0) as u16;
    let (min, max) = player.collision_shape().aabb(player.pos);
    let pos = player.pos.with_y(crate::player::fluid::splash_top(&*world, min, max, player.pos));
    for kind in [Kind::Bubble, Kind::Splash] {
        let mut b = Burst::new(kind, pos, count);
        b.spread = DVec3::new(crate::player::HALF_WIDTH * 2.0, 0.0, crate::player::HALF_WIDTH * 2.0);
        b.velocity = player.vel / 20.0;
        if kind == Kind::Bubble {
            b.velocity.y -= 0.1;
        }
        world.particles.push(Request::Burst(b));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_round_trip_as_json_for_lan_clients() {
        for (i, kind) in Kind::ALL.into_iter().enumerate() {
            assert_eq!(kind as usize, i, "Kind::ALL must follow declaration order");
        }
        let mut b = Burst::new(Kind::Heart, DVec3::new(1.0, 2.0, 3.0), 7);
        b.color = Some([0.1, 0.2, 0.3, 1.0]);
        b.spread = DVec3::splat(0.5);
        b.forced = true;
        for r in [
            Request::Burst(b),
            Request::Tracking(b),
            Request::Explosion { pos: DVec3::X, large: true },
            Request::Break { cell: IVec3::new(4, 5, 6), block: Block::STONE },
            Request::Hit { cell: IVec3::ONE, block: Block::DIRT, face: IVec3::Y },
            Request::EyeBreak { pos: DVec3::Z },
            // R11d: the sniffer's dig spray and a bee's falling nectar.
            Request::Terrain { pos: DVec3::new(1.5, 2.0, 3.5), block: Block::DIRT, count: 30 },
            Request::Nectar { pos: DVec3::new(0.25, 1.0, 0.5) },
            // v1.2 Track 5: a chorus fruit teleport's two events.
            Request::EntityTeleport { old: DVec3::X, new: DVec3::new(3.5, 70.0, -2.25), width: 0.6, height: 1.8 },
            Request::BlockTeleport { from: IVec3::new(1, 70, 0), to: IVec3::new(3, 70, -3) },
        ] {
            let back = Request::from_json(&r.to_json().unwrap()).unwrap();
            assert_eq!(format!("{back:?}"), format!("{r:?}"));
        }
        assert!(Request::from_json(&serde_json::json!({"t": "b", "k": 999})).is_none());
        assert!(Request::from_json(&serde_json::json!({"t": "r", "p": [0, 0, 0], "b": 65535})).is_none());
    }
    struct Floor;
    impl BlockSource for Floor {
        fn block(&self, p: IVec3) -> Option<Block> {
            Some(if p.y < 0 { Block::STONE } else { Block::AIR })
        }
    }

    #[test]
    fn java_lifetime_and_gravity() {
        let mut p = Particle::new(DVec3::Y * 4.0, Texture::Sprite(0));
        p.lifetime = 2;
        p.gravity = 1.0;
        p.friction = 0.98;
        assert!(p.tick(&Floor));
        assert!((p.pos.y - 3.96).abs() < 1e-9);
        assert!((p.velocity.y + 0.0392).abs() < 1e-9);
        assert!(p.tick(&Floor));
        assert!(!p.tick(&Floor));
    }

    #[test]
    fn collision_stops_crumbs_on_the_floor() {
        let mut p = Particle::new(DVec3::new(0.5, 0.4, 0.5), Texture::Sprite(0));
        p.gravity = 1.0;
        p.lifetime = 100;
        for _ in 0..20 {
            assert!(p.tick(&Floor));
        }
        assert!(p.stopped);
        assert!(p.pos.y >= 0.0 && p.pos.y < 0.001);
    }

    #[test]
    fn overflow_evicts_the_oldest_without_growing() {
        let mut pool = Pool::default();
        let capacity = pool.particles.capacity();
        for i in 0..CAPACITY + 5 {
            pool.spawn(Particle::new(DVec3::X * i as f64, Texture::Sprite(0)));
        }
        assert_eq!(pool.particles.len(), CAPACITY);
        assert_eq!(pool.particles.front().unwrap().pos.x, 5.0);
        assert_eq!(pool.particles.capacity(), capacity);
    }

    #[test]
    fn requests_are_bounded_in_headless_worlds() {
        let mut requests = Requests::default();
        for _ in 0..REQUEST_CAPACITY + 3 {
            requests.push(Request::Particle(Particle::new(DVec3::ZERO, Texture::Sprite(0))));
        }
        assert_eq!(requests.drain().count(), REQUEST_CAPACITY);
        assert_eq!(requests.drain().count(), 0);
    }

    #[test]
    fn walls_clip_horizontal_motion() {
        struct Wall;
        impl BlockSource for Wall {
            fn block(&self, p: IVec3) -> Option<Block> {
                Some(if p.x >= 1 { Block::STONE } else { Block::AIR })
            }
        }
        let mut p = Particle::new(DVec3::new(0.5, 2.0, 0.5), Texture::Sprite(0));
        p.velocity.x = 0.6;
        assert!(p.tick(&Wall));
        assert!(p.pos.x <= 0.9 && p.pos.x > 0.89);
        assert_eq!(p.velocity.x, 0.0);
    }

    /// v1.0 second gap round R16: `FallingParticle`'s leaf drifts down,
    /// swirling out with its age, and is gone on the ground.
    #[test]
    fn falling_leaves_swirl_down_and_vanish_on_the_ground() {
        let mut p = Particle::new(DVec3::new(0.5, 3.0, 0.5), Texture::Block(Block::LEAVES));
        p.physics = true;
        p.collision_size = 0.1;
        p.friction = 1.0;
        p.lifetime = 300;
        p.gravity = f64::from(0.07f32 * 1.2 * 0.0025);
        p.velocity.y = -0.021;
        p.motion = Motion::FallingLeaves { xa: 10.0, za: 0.0, period: 1.0, wind: 10.0, swirl: true, flow: false };
        for _ in 0..20 {
            assert!(p.tick(&Floor));
        }
        assert!(p.pos.y < 3.0 && p.pos.x != 0.5, "{:?}", p.pos);
        let mut gone = false;
        for _ in 0..300 {
            if !p.tick(&Floor) {
                gone = true;
                break;
            }
        }
        assert!(gone && p.pos.y < 0.2, "{:?}", p.pos);
    }

    #[test]
    fn lava_drip_hangs_then_falls_and_lands() {
        let mut p = Particle::new(DVec3::new(0.5, 2.0, 0.5), Texture::Sprite(12));
        p.style = Kind::LavaDrip;
        p.motion = Motion::DripHang;
        p.lifetime = 40;
        p.friction = 0.0196;
        p.collision_size = 0.01;
        for _ in 0..40 {
            assert!(p.tick(&Floor));
        }
        assert!(p.pos.y > 1.9);
        assert!(p.tick(&Floor));
        assert_eq!(p.motion, Motion::Normal);
        for _ in 0..12 {
            assert!(p.tick(&Floor));
        }
        assert_eq!(p.motion, Motion::Stationary);
        assert!(p.pos.y < 0.001);
    }

    #[test]
    fn bubbles_expire_outside_water() {
        let mut p = Particle::new(DVec3::Y, Texture::Sprite(0));
        p.motion = Motion::Bubble;
        assert!(!p.tick(&Floor));
    }
}
