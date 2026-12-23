//! v1.14 Track 8: what blocks give off by themselves: Java 26.4.1's
//! `Block.animateTick` overrides and `ClientLevel.doAnimateTick`'s fluid
//! part, for the cells the ambient sampling picks
//! ([`System::animate_block`]), and the block entities that have a client
//! tick (campfires, spawners, trial spawners and vaults). Every client runs
//! these for itself, so a LAN guest needs no word from the host.

use std::sync::OnceLock;

use glam::{DVec3, IVec3};

use super::{Burst, Detail, Kind, SCULK, Setting, System, wire_color};
use crate::world::redstone_blocks::{self as redstone, Component};
use crate::world::{World, block::Block, trial};

/// The blocks with particles of their own in this module.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
enum Emits {
    #[default]
    Nothing,
    Furnace,
    BlastFurnace,
    Smoker,
    BrewingStand,
    EnderChest,
    RedstoneTorch,
    Wire,
    Repeater,
    Lever,
    LitOre,
    CopperTorch,
    Campfire,
    CryingObsidian,
    RespawnAnchor,
    SporeBlossom,
    FireflyBush,
    Mycelium,
    WitherRose,
    WetSponge,
    SculkSensor,
    DriedGhast,
    LightningRod,
    Falling,
}

fn classify(b: Block) -> Emits {
    use crate::world::{
        archaeology, biome_plants, cave_blocks, copper, dried_ghast, overworld_blocks as ob, snowy, utilities,
        wither_rose,
    };
    match redstone::component(b) {
        Some(Component::Wire(1..)) => return Emits::Wire,
        Some(Component::Torch { lit: true, .. }) => return Emits::RedstoneTorch,
        Some(Component::Repeater { on: true, .. }) => return Emits::Repeater,
        Some(Component::Lever { on: true, .. }) => return Emits::Lever,
        Some(Component::GlowingOre(_)) => return Emits::LitOre,
        _ => {}
    }
    match b.base() {
        Block::LIT_FURNACE => return Emits::Furnace,
        Block::LIT_BLAST_FURNACE => return Emits::BlastFurnace,
        Block::LIT_SMOKER => return Emits::Smoker,
        Block::BREWING_STAND => return Emits::BrewingStand,
        Block::CRYING_OBSIDIAN => return Emits::CryingObsidian,
        ob::SPORE_BLOSSOM => return Emits::SporeBlossom,
        ob::MYCELIUM | snowy::SNOWY_MYCELIUM => return Emits::Mycelium,
        ob::WET_SPONGE => return Emits::WetSponge,
        biome_plants::FIREFLY_BUSH => return Emits::FireflyBush,
        wither_rose::WITHER_ROSE => return Emits::WitherRose,
        _ => {}
    }
    if utilities::ender_chest_of(b).is_some() {
        Emits::EnderChest
    } else if copper::is_standing_torch(b) || copper::is_wall_torch(b) {
        Emits::CopperTorch
    } else if utilities::campfire_of(b).is_some_and(|c| c.lit && !c.soul) {
        Emits::Campfire
    } else if utilities::anchor_charges(b).is_some_and(|c| c > 0) {
        Emits::RespawnAnchor
    } else if matches!(cave_blocks::any_sensor(b), Some((cave_blocks::Phase::Active, ..))) {
        Emits::SculkSensor
    } else if dried_ghast::decode(b).is_some() {
        Emits::DriedGhast
    } else if copper::rod_axis(b).is_some() {
        Emits::LightningRod
    } else if b.has_gravity() || archaeology::owns(b.0) {
        Emits::Falling
    } else {
        Emits::Nothing
    }
}

/// [`classify`] from a table over every state, so a sampled cell that gives
/// nothing off costs one byte's lookup.
fn emits(b: Block) -> Emits {
    static TABLE: OnceLock<Box<[Emits]>> = OnceLock::new();
    let table = TABLE.get_or_init(|| {
        crate::mods::content::seal();
        (0..crate::world::block::STATE_CAPACITY as u16).map(|id| classify(Block(id))).collect()
    });
    table.get(b.0 as usize).copied().unwrap_or_default()
}

/// `Direction.values()`: down, up, north, south, west, east.
pub(super) const SIDES: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];

/// `BaseSpawner.requiredPlayerRange`'s default.
const SPAWNER_RANGE: f64 = 16.0;
/// `VaultConfig.DEFAULT`'s `deactivationRange`, `connectedParticlesRange`.
const VAULT_RANGE: f64 = 4.5;
/// A campfire's smoke is made whatever the distance; the game draws no
/// particle past 128 blocks, so one further than this from every view
/// makes none.
const CAMPFIRE_RANGE: f64 = 144.0;
/// `ParticleLimit.SPORE_BLOSSOM`.
pub(super) const SPORE_LIMIT: usize = 1000;

impl System {
    /// `Level.addParticle(kind, pos, velocity)`.
    pub(super) fn add(&mut self, kind: Kind, pos: DVec3, velocity: DVec3, setting: Setting) {
        self.burst(Burst::one(kind, pos, velocity), setting);
    }

    fn dust(&mut self, pos: DVec3, color: [f32; 3], scale: f32, setting: Setting) {
        self.burst(Burst::new(Kind::Dust, pos, 1).with(Detail::Dust { color, to: None, scale }), setting);
    }

    /// Redstone dust within a tenth of a block of `pos`, as torches and
    /// repeaters give off.
    fn redstone_near(&mut self, pos: DVec3, setting: Setting) {
        let offset = (super::types::random_vec(&mut self.rng) - DVec3::splat(0.5)) * 0.2;
        self.dust(pos + offset, super::REDSTONE, 1.0, setting);
    }

    /// The particles of `block`'s `animateTick`.
    pub(super) fn block_particles(&mut self, world: &World, cell: IVec3, block: Block, setting: Setting) {
        let base = cell.as_dvec3();
        let centre = base + DVec3::splat(0.5);
        let at = |x: f64, y: f64, z: f64| base + DVec3::new(x, y, z);
        let up = |y: f64| DVec3::new(0.0, y, 0.0);
        match emits(block) {
            Emits::Nothing => {}
            // `FurnaceBlock` and `BlastFurnaceBlock`: at the mouth, half a
            // hundredth out of its face.
            kind @ (Emits::Furnace | Emits::BlastFurnace) => {
                let Some((_, facing)) = block.oriented() else { return };
                let out = facing.offset().as_dvec3();
                let along = self.unit() * 0.6 - 0.3;
                let height = if kind == Emits::Furnace { 6.0 } else { 9.0 } / 16.0;
                let mut pos = base + DVec3::new(0.5, self.unit() * height, 0.5) + out * 0.52;
                if facing.along_x() {
                    pos.z += along;
                } else {
                    pos.x += along;
                }
                self.add(Kind::Smoke, pos, DVec3::ZERO, setting);
                if kind == Emits::Furnace {
                    self.add(Kind::Flame, pos, DVec3::ZERO, setting);
                }
            }
            Emits::Smoker => self.add(Kind::Smoke, at(0.5, 1.1, 0.5), DVec3::ZERO, setting),
            Emits::BrewingStand => {
                let pos = at(0.4 + self.unit() * 0.2, 0.7 + self.unit() * 0.3, 0.4 + self.unit() * 0.2);
                self.add(Kind::Smoke, pos, DVec3::ZERO, setting);
            }
            Emits::EnderChest => {
                for _ in 0..3 {
                    let mut flip = || if self.rng.chance(0.5) { 1.0 } else { -1.0 };
                    let (x, z) = (flip(), flip());
                    let pos = at(0.5 + 0.25 * x, self.unit(), 0.5 + 0.25 * z);
                    let vel = DVec3::new(self.unit() * x, (self.unit() - 0.5) * 0.125, self.unit() * z);
                    self.add(Kind::Portal, pos, vel, setting);
                }
            }
            // `RedstoneTorchBlock` and `RedstoneWallTorchBlock`.
            Emits::RedstoneTorch => {
                let Some(Component::Torch { mount, .. }) = redstone::component(block) else { return };
                let wall = redstone::support(mount);
                let flame = if wall.y == 0 { wall.as_dvec3() * 0.27 + up(0.22) } else { DVec3::ZERO };
                self.redstone_near(at(0.5, 0.7, 0.5) + flame, setting);
            }
            // `TorchBlock` and `WallTorchBlock` with the copper flame.
            Emits::CopperTorch => {
                let wall = crate::world::copper::wall_torch_facing(block);
                let flame = wall.map_or(DVec3::ZERO, |f| f.offset().as_dvec3() * -0.27 + up(0.22));
                let pos = at(0.5, 0.7, 0.5) + flame;
                self.add(Kind::Smoke, pos, DVec3::ZERO, setting);
                self.add(Kind::CopperFlame, pos, DVec3::ZERO, setting);
            }
            Emits::Wire => self.wire_particles(world, cell, block, setting),
            // `RepeaterBlock`: over the fixed torch or, half the time, over
            // the one its delay moves. Java's FACING points at the input,
            // this `facing` at the output.
            Emits::Repeater => {
                let Some(Component::Repeater { facing, delay, .. }) = redstone::component(block) else { return };
                let along = if self.rng.chance(0.5) { f64::from(delay) * 2.0 - 1.0 } else { -5.0 } / 16.0;
                self.redstone_near(at(0.5, 0.4, 0.5) - facing.offset().as_dvec3() * along, setting);
            }
            Emits::Lever => {
                if self.rng.next_f32() < 0.25 {
                    self.lever(cell, block, 0.5, setting);
                }
            }
            Emits::LitOre => self.ore(world, cell, setting),
            Emits::Campfire => {
                if self.rng.next_int(5) == 0 {
                    let vel = DVec3::new(self.unit() / 2.0, 5.0e-5, self.unit() / 2.0);
                    self.add(Kind::Lava, centre, vel, setting);
                }
            }
            Emits::CryingObsidian => {
                if self.rng.next_int(5) == 0
                    && let Some(side) = self.open_side(world, cell)
                {
                    let mut pos = centre + side.as_dvec3() * 0.6;
                    for axis in 0..3 {
                        if side[axis] == 0 {
                            pos[axis] = base[axis] + self.unit();
                        }
                    }
                    self.add(Kind::ObsidianTear, pos, DVec3::ZERO, setting);
                }
            }
            // `WetSpongeBlock`: from an open side, never the top.
            Emits::WetSponge => {
                if let Some(side) = self.open_side(world, cell) {
                    let (a, b) = (self.unit(), self.unit());
                    let pos = match (side.x, side.y, side.z) {
                        (_, -1, _) => at(a, -0.05, b),
                        (1, ..) => at(1.0, a * 0.8, b),
                        (-1, ..) => at(0.05, a * 0.8, b),
                        (_, _, 1) => at(b, a * 0.8, 1.0),
                        _ => at(b, a * 0.8, 0.05),
                    };
                    self.add(Kind::DrippingWater, pos, DVec3::ZERO, setting);
                }
            }
            Emits::RespawnAnchor => {
                let pos = at(self.unit(), 1.0, self.unit());
                let vel = up(self.unit() * 0.04);
                self.add(Kind::ReversePortal, pos, vel, setting);
            }
            // `SporeBlossomBlock`: one falling from it, fourteen adrift in
            // the open within ten blocks and as far below.
            Emits::SporeBlossom => {
                let pos = at(self.unit(), 0.7, self.unit());
                self.add(Kind::SporeFall, pos, DVec3::ZERO, setting);
                for _ in 0..14 {
                    let mut near = || self.rng.next_int(21) as i32 - 10;
                    let (x, z) = (near(), near());
                    let p = cell + IVec3::new(x, -(self.rng.next_int(10) as i32), z);
                    let pos = p.as_dvec3() + super::types::random_vec(&mut self.rng);
                    if self.pool.spores < SPORE_LIMIT && !crate::physics::full_collision(world, p) {
                        self.add(Kind::SporeAir, pos, DVec3::ZERO, setting);
                    }
                }
            }
            Emits::FireflyBush => {
                if world.raw_brightness(cell, world.sky_darken()).is_some_and(|l| l <= 13) && self.unit() <= 0.7 {
                    let pos = at(self.unit() * 10.0 - 5.0, self.unit() * 5.0, self.unit() * 10.0 - 5.0);
                    self.add(Kind::Firefly, pos, DVec3::ZERO, setting);
                }
            }
            Emits::Mycelium => {
                if self.rng.next_int(10) == 0 {
                    let pos = at(self.unit(), 1.1, self.unit());
                    self.add(Kind::Mycelium, pos, DVec3::ZERO, setting);
                }
            }
            Emits::WitherRose => {
                let (min, max) = world.outline(cell);
                let middle = |axis: usize| f64::from((min[axis] + max[axis]) / 2.0);
                for _ in 0..3 {
                    if self.rng.chance(0.5) {
                        let pos = at(middle(0) + self.unit() / 5.0, 0.5 - self.unit(), middle(2) + self.unit() / 5.0);
                        self.add(Kind::Smoke, pos, DVec3::ZERO, setting);
                    }
                }
            }
            // `SculkSensorBlock`: over an active sensor's side, turning from
            // sculk's colour to redstone's.
            Emits::SculkSensor => {
                let side = SIDES[self.rng.next_int(6) as usize];
                if side.y == 0 {
                    let aside = 0.5 - self.unit();
                    let out = side.as_dvec3() * 0.6;
                    let along = if side.x == 0 { DVec3::X } else { DVec3::Z } * aside;
                    let vel = up(self.unit() * 0.04);
                    let detail = Detail::Dust { color: SCULK, to: Some(super::REDSTONE), scale: 1.0 };
                    let dust = Burst::one(Kind::DustTransition, at(0.5, 0.25, 0.5) + out + along, vel);
                    self.burst(dust.with(detail), setting);
                }
            }
            Emits::DriedGhast => {
                if self.rng.next_int(6) == 0 {
                    if crate::world::dried_ghast::decode(block).is_some_and(|s| s.waterlogged) {
                        let mut third = || (self.unit() * 2.0 - 1.0) / 3.0;
                        let (x, z) = (third(), third());
                        let vel = up(self.unit());
                        self.add(Kind::HappyVillager, centre + DVec3::new(x, 0.4, z), vel, setting);
                    } else {
                        self.add(Kind::WhiteSmoke, centre, up(0.02), setting);
                    }
                }
            }
            // `LightningRodBlock`: the top of its column in a thunderstorm,
            // more often as each ten seconds go by.
            Emits::LightningRod => {
                if self.thundering
                    && u64::from(self.rng.next_int(200)) <= self.game_time % 200
                    && world.surface_height(cell.x, cell.z) == Some(cell.y)
                    && let Some(axis) = crate::world::copper::rod_axis(block)
                {
                    self.sparks_along(cell, Kind::ElectricSpark, axis, 0.125, 1, 2, setting);
                }
            }
            // `FallingBlock` and `BrushableBlock` over nothing that holds
            // them.
            Emits::Falling => {
                if self.rng.next_int(16) == 0
                    && world.get_block(cell - IVec3::Y).is_some_and(Block::is_replaceable)
                    && self.accept(setting, false, false)
                {
                    let pos = at(self.unit(), -0.05, self.unit());
                    let mut dust = self.make(Kind::FallingDust, pos, DVec3::ZERO);
                    dust.color = super::dust_color(block);
                    self.pool.spawn(dust);
                }
            }
        }
    }

    /// `Direction.getRandom` but up, where nothing's full face covers the
    /// side (`CryingObsidianBlock`, `WetSpongeBlock`).
    fn open_side(&mut self, world: &World, cell: IVec3) -> Option<IVec3> {
        let side = SIDES[self.rng.next_int(6) as usize];
        (side != IVec3::Y
            && world.get_block(cell + side).is_some_and(|n| !crate::world::java_feature::sturdy(n, -side)))
        .then_some(side)
    }

    /// `LeverBlock.makeParticle`: dust of `scale` by the lever's handle.
    pub(super) fn lever(&mut self, cell: IVec3, block: Block, scale: f32, setting: Setting) {
        use crate::world::mount_states;
        let Some(Component::Lever { mount, .. }) = redstone::component(block) else { return };
        let (face, facing) = mount_states::mount_attach(mount);
        let pos = cell.as_dvec3() + DVec3::splat(0.5) - facing.offset().as_dvec3() * 0.1
            + mount_states::attach_direction(face, facing).as_dvec3() * 0.2;
        self.dust(pos, super::REDSTONE, scale, setting);
    }

    /// `RedStoneOreBlock.spawnParticles`: dust over each side nothing
    /// covers.
    pub(super) fn ore(&mut self, world: &World, cell: IVec3, setting: Setting) {
        for side in SIDES {
            let mut pos = cell.as_dvec3() + DVec3::splat(0.5) + side.as_dvec3() * 0.5625;
            for axis in 0..3 {
                if side[axis] == 0 {
                    pos[axis] = f64::from(cell[axis]) + self.unit();
                }
            }
            if world.get_block(cell + side).is_some_and(|n| !full_block(n)) {
                self.dust(pos, super::REDSTONE, 1.0, setting);
            }
        }
    }

    /// `RedstoneWireBlock.animateTick`: dust in the wire's own shade along
    /// each arm, up a wall it climbs, and round a lone dot.
    fn wire_particles(&mut self, world: &World, cell: IVec3, block: Block, setting: Setting) {
        let Some(Component::Wire(power)) = redstone::component(block) else { return };
        let arms = redstone::connections(|d| world.get_block(cell + d).unwrap_or(Block::AIR));
        let color = wire_color(power);
        for side in crate::world::block::Facing::ALL {
            let out = side.offset().as_dvec3();
            let arm = arms[side as usize];
            if arm == 2 {
                self.dust_along(cell, color, (out, DVec3::Y), (-0.5, 0.5), setting);
            }
            let reach = if arm == 0 { 0.3 } else { 0.5 };
            self.dust_along(cell, color, (DVec3::NEG_Y, out), (0.0, reach), setting);
        }
    }

    /// `RedstoneWireBlock.spawnParticlesAlongLine`: a mote on the `side`
    /// face somewhere `from` to `to` along `along`, one time in five for a
    /// whole block's length.
    fn dust_along(
        &mut self,
        cell: IVec3,
        color: [f32; 3],
        (side, along): (DVec3, DVec3),
        (from, to): (f64, f64),
        setting: Setting,
    ) {
        let span = to - from;
        if self.unit() < 0.2 * span {
            let at = from + span * self.unit();
            self.dust(cell.as_dvec3() + DVec3::splat(0.5) + side * 0.4375 + along * at, color, 1.0, setting);
        }
    }

    /// `ClientLevel.doAnimateTick`'s fluid part: specks in still water, and
    /// drips through what the fluid lies on.
    pub(super) fn fluid_particles(&mut self, world: &World, cell: IVec3, block: Block, setting: Setting) {
        let water = block.holds_water();
        if !water && !block.is_lava() {
            return;
        }
        // `WaterFluid.Source.animateTick`: a source or falling water.
        if water && block.fluid_level().unwrap_or(0) == 0 && self.rng.next_int(10) == 0 {
            let pos = cell.as_dvec3() + super::types::random_vec(&mut self.rng);
            self.add(Kind::Underwater, pos, DVec3::ZERO, setting);
        }
        if self.rng.next_int(10) == 0 {
            let watertight = !block.is_fluid() && crate::world::java_feature::sturdy(block, IVec3::NEG_Y);
            if let Some(pos) = self.drip_spot(world, cell - IVec3::Y, watertight) {
                let kind = if water { Kind::DrippingWater } else { Kind::LavaDrip };
                self.add(kind, pos, DVec3::ZERO, setting);
            }
        }
    }

    /// `ClientLevel.trySpawnDripParticles`: where a fluid over `cell` comes
    /// through: under a block with a full top, unless it is
    /// `#impermeable` or something as solid is right below; or, from a
    /// waterlogged block with a full floor, at that floor.
    fn drip_spot(&mut self, world: &World, cell: IVec3, watertight: bool) -> Option<DVec3> {
        let block = world.get_block(cell)?;
        if block.is_fluid() || block.is_waterlogged() {
            return None;
        }
        let base = cell.as_dvec3();
        let (mut min, mut max) = (DVec3::splat(f64::INFINITY), DVec3::splat(f64::NEG_INFINITY));
        crate::physics::cell_boxes_context(world, cell, None, |lo, hi| {
            min = min.min(lo - base);
            max = max.max(hi - base);
        });
        if max.y < 1.0 {
            let (x, z) = (self.unit(), self.unit());
            return watertight.then(|| base + DVec3::new(x, 0.95, z));
        }
        if impermeable(block) {
            return None;
        }
        let y = if min.y > 0.0 {
            min.y - 0.05
        } else {
            let below = world.get_block(cell - IVec3::Y)?;
            if below.is_fluid()
                || below.is_waterlogged()
                || crate::physics::collision_top(world, cell - IVec3::Y).is_some_and(|top| top >= 1.0)
            {
                return None;
            }
            -0.05
        };
        let x = min.x + (max.x - min.x) * self.unit();
        let z = min.z + (max.z - min.z) * self.unit();
        Some(base + DVec3::new(x, y, z))
    }

    /// The client ticks of the block entities near `centers`: campfires'
    /// smoke (`CampfireBlockEntity.particleTick`), mob spawners'
    /// (`BaseSpawner.clientTick`), trial spawners' (`TrialSpawnerState
    /// .emitParticles`) and vaults' (`VaultBlockEntity.Client.tick`).
    pub fn block_entities(&mut self, world: &World, centers: &[DVec3], setting: Setting) {
        let near = |p: IVec3, range: f64| {
            let p = p.as_dvec3() + DVec3::splat(0.5);
            centers.iter().any(|c| c.distance_squared(p) <= range * range)
        };
        for p in world.client_ticking() {
            if !near(p, CAMPFIRE_RANGE) {
                continue;
            }
            let Some(b) = world.get_block(p) else { continue };
            if let Some(fire) = crate::world::utilities::campfire_of(b) {
                if fire.lit {
                    self.campfire(world, p, fire.signal, setting);
                }
                continue;
            }
            // The rest make ordinary particles, seen from 32 blocks and
            // never on Minimal, but for a vault's threads.
            let vault = trial::vault(b);
            if let Some((facing, state, _)) = vault
                && self.game_time.is_multiple_of(20)
                && state != trial::VaultState::Inactive
            {
                self.vault_connections(p, facing, centers, setting);
            }
            if setting == Setting::Minimal || !near(p, 33.0) {
                continue;
            }
            if let Some((state, ominous)) = trial::spawner(b) {
                self.trial_spawner(p, state, ominous, setting);
            } else if let Some((_, state, ominous)) = vault {
                // `VaultSharedData.hasDisplayItem`; a guest isn't told, but
                // every vault that is awake shows one.
                let display = if world.is_remote() {
                    state != trial::VaultState::Inactive
                } else {
                    world.trial_vault(p).is_some_and(|v| v.display.is_some())
                };
                self.vault(p, ominous, display, setting);
            } else if near(p, SPAWNER_RANGE) && world.spawner(p).is_some() {
                // `BaseSpawner.clientTick`: only with a mob to show.
                let pos = p.as_dvec3() + super::types::random_vec(&mut self.rng);
                self.add(Kind::Smoke, pos, DVec3::ZERO, setting);
                self.add(Kind::Flame, pos, DVec3::ZERO, setting);
            }
        }
    }

    /// `CampfireBlockEntity.particleTick`: 11 ticks in 100, two or three
    /// puffs of smoke; and a wisp from each cooking item one tick in five.
    fn campfire(&mut self, world: &World, p: IVec3, signal: bool, setting: Setting) {
        if self.rng.next_f32() < 0.11 {
            for _ in 0..self.rng.next_int(2) + 2 {
                self.campfire_puff(p, signal, false, setting);
            }
        }
        if setting == Setting::Minimal {
            return;
        }
        for spot in world.cooking_spots(p).into_iter().flatten() {
            if self.rng.next_f32() < 0.2 {
                for _ in 0..4 {
                    self.add(Kind::Smoke, spot, DVec3::new(0.0, 5.0e-4, 0.0), setting);
                }
            }
        }
    }

    /// `CampfireBlock.makeParticles`: a puff of the column, and one of
    /// ordinary smoke with it where the fire is `dowsed`.
    pub(super) fn campfire_puff(&mut self, p: IVec3, signal: bool, dowsed: bool, setting: Setting) {
        let mut within = |share: f64| 0.5 + self.unit() / share * if self.rng.chance(0.5) { 1.0 } else { -1.0 };
        let (x, z) = (within(3.0), within(3.0));
        let (low_x, low_z) = (within(4.0), within(4.0));
        let base = p.as_dvec3();
        let up = self.unit() + self.unit();
        let kind = if signal { Kind::SignalSmoke } else { Kind::CampfireSmoke };
        self.add(kind, base + DVec3::new(x, up, z), DVec3::Y * 0.07, setting);
        if dowsed {
            self.add(Kind::Smoke, base + DVec3::new(low_x, 0.4, low_z), DVec3::Y * 0.005, setting);
        }
    }

    fn trial_spawner(&mut self, p: IVec3, state: trial::SpawnerState, ominous: bool, setting: Setting) {
        use trial::SpawnerState as S;
        let centre = p.as_dvec3() + DVec3::splat(0.5);
        // `Vec3.offsetRandom`.
        let mut within = |scale: f64| centre + (super::types::random_vec(&mut self.rng) - DVec3::splat(0.5)) * scale;
        let flame = |plain: Kind| if ominous { Kind::SoulFlame } else { plain };
        match state {
            S::Inactive => {}
            S::WaitingForPlayers | S::WaitingForRewardEjection | S::EjectingReward => {
                let pos = within(0.9);
                if self.rng.chance(0.5) {
                    self.add(flame(Kind::SmallFlame), pos, DVec3::ZERO, setting);
                }
            }
            S::Active => {
                let pos = within(1.0);
                self.add(Kind::Smoke, pos, DVec3::ZERO, setting);
                self.add(flame(Kind::Flame), pos, DVec3::ZERO, setting);
            }
            S::Cooldown => {
                let pos = within(0.9);
                if self.rng.next_int(3) == 0 {
                    self.add(Kind::Smoke, pos, DVec3::ZERO, setting);
                }
                if self.game_time.is_multiple_of(20) {
                    let count = self.rng.next_int(4) as u16 + 20;
                    self.burst(Burst::new(Kind::Smoke, centre + DVec3::Y * 0.5, count), setting);
                }
            }
        }
    }

    fn vault(&mut self, p: IVec3, ominous: bool, display: bool, setting: Setting) {
        if self.rng.chance(0.5) {
            let pos = self.inside_vault(p);
            self.add(Kind::Smoke, pos, DVec3::ZERO, setting);
            if display {
                self.add(vault_flame(ominous), pos, DVec3::ZERO, setting);
            }
        }
    }

    /// `randomPosInsideCage`.
    pub(super) fn inside_vault(&mut self, p: IVec3) -> DVec3 {
        p.as_dvec3() + DVec3::new(0.1 + self.unit() * 0.8, 0.25 + self.unit() * 0.5, 0.1 + self.unit() * 0.8)
    }

    /// `emitConnectionParticlesForNearbyPlayers`: runes flying from the
    /// players it is open for to over its keyhole.
    pub(super) fn vault_connections(
        &mut self,
        p: IVec3,
        facing: crate::world::block::Facing,
        players: &[DVec3],
        setting: Setting,
    ) {
        let keyhole = p.as_dvec3() + DVec3::new(0.5, 1.75, 0.5) + facing.offset().as_dvec3() * 0.5;
        for &player in players {
            let cell = player.floor().as_ivec3();
            if f64::from(cell.distance_squared(p)) > VAULT_RANGE * VAULT_RANGE {
                continue;
            }
            let way = player + DVec3::Y * (crate::player::HEIGHT / 2.0) - keyhole;
            for _ in 0..self.rng.next_int(4) + 2 {
                let offset = super::types::random_vec(&mut self.rng) - DVec3::splat(0.5);
                self.add(Kind::VaultConnection, keyhole, way + offset, setting);
            }
        }
    }
}

pub(super) fn vault_flame(ominous: bool) -> Kind {
    if ominous { Kind::SoulFlame } else { Kind::SmallFlame }
}

/// Java's `isSolidRender` and, for the blocks here,
/// `isCollisionShapeFullBlock`.
pub(super) fn full_block(b: Block) -> bool {
    b.is_opaque() && b.height() == 1.0
}

/// `#impermeable`: glass, stained and tinted glass (and barriers), which no
/// drip comes through, as a data pack changes it.
fn impermeable(b: Block) -> bool {
    use crate::datapack::game_tags::{BlockTag, block_or};
    block_or(BlockTag::Impermeable, b, || {
        b.base() == Block::GLASS
            || b.base() == crate::world::stone_blocks::TINTED_GLASS
            || b.stained_glass_color().is_some()
    })
}
