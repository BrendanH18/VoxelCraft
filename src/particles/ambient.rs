//! Client animation ticks and environmental emitters. Random block sampling
//! mirrors ClientLevel's 667 attempts at both 16- and 32-block ranges.

use super::types::random_vec;
use super::{Burst, Detail, Kind, Request, Setting, System};
use crate::commands::parse::Particle as Provider;
use crate::entity::{Entities, MobKind};
use crate::simulation::{
    effects::Effects,
    weather::{Precipitation, precipitation},
};
use crate::world::nether_biome::{Ambient, NetherBiome};
use crate::world::{World, block::Block, nether_biome_blocks::SOUL_TORCH, wall_torches};
use glam::{DVec2, DVec3, IVec2, IVec3};

/// R16b: the first sprite layer of the falling leaves' original sprites
/// (`render::particles` draws them): tinted leaves, cherry petals and pale
/// oak leaves (twelve each), then the poplars' (red, orange, yellow; four
/// each).
pub const LEAF_SPRITES: (u16, u16, u16, u16) = (20 * 8, 22 * 8, 24 * 8, 26 * 8);

/// Quarts each side of the camera's quart: the 32-block sampling range.
const BIOME_REACH: i32 = 9;
const BIOME_WIDTH: usize = 2 * BIOME_REACH as usize + 1;

/// Nether biomes of the quarts around the camera, refreshed when it moves
/// to another quart, so ambient sampling never runs the biome noise per
/// block.
pub struct BiomeWindow {
    center: Option<(crate::world::terrain::Dimension, IVec2)>,
    biomes: [[NetherBiome; BIOME_WIDTH]; BIOME_WIDTH],
}

impl Default for BiomeWindow {
    fn default() -> Self {
        Self { center: None, biomes: [[NetherBiome::NetherWastes; BIOME_WIDTH]; BIOME_WIDTH] }
    }
}

impl BiomeWindow {
    fn update(&mut self, world: &World, camera: IVec3) {
        let center = IVec2::new(camera.x, camera.z).div_euclid(IVec2::splat(4));
        let key = (world.generator.dimension, center);
        if self.center == Some(key) {
            return;
        }
        self.center = Some(key);
        for (dz, row) in self.biomes.iter_mut().enumerate() {
            for (dx, b) in row.iter_mut().enumerate() {
                let q = center + IVec2::new(dx as i32, dz as i32) - BIOME_REACH;
                *b = world.generator.nether_biome_anywhere(q.x * 4, q.y * 4).unwrap_or(NetherBiome::NetherWastes);
            }
        }
    }

    fn at(&self, cell: IVec3) -> Option<NetherBiome> {
        let l = IVec2::new(cell.x, cell.z).div_euclid(IVec2::splat(4)) - self.center?.1 + BIOME_REACH;
        let w = BIOME_WIDTH as i32;
        (l.x >= 0 && l.y >= 0 && l.x < w && l.y < w).then(|| self.biomes[l.y as usize][l.x as usize])
    }
}

impl System {
    pub fn animate_blocks(&mut self, world: &World, center: DVec3, setting: Setting) {
        self.animate_blocks_for(world, center, setting, None, true);
    }

    /// `ClientLevel.doAnimateTick` also samples the matching block for a
    /// Creative player holding barrier or light. A nearby split-screen view
    /// needs its own markers even when it shares the other ambient effects.
    pub fn animate_blocks_for(
        &mut self,
        world: &World,
        center: DVec3,
        setting: Setting,
        marker: Option<(crate::entity::PlayerId, Block)>,
        ambient: bool,
    ) {
        if !ambient && marker.is_none() {
            return;
        }
        // R16: Java runs `animateTick` whatever the particle setting (its
        // sounds play on Minimal too); `animate_block` skips the particles.
        let center = center.floor().as_ivec3();
        // The Nether's biomes have their air in the Overworld too.
        let nether = ambient && world.generator.nether_biome_anywhere(center.x, center.z).is_some();
        if nether {
            self.biomes.update(world, center);
        }
        let particles = &world.generator.dimension.visuals().particles;
        let edits = !world.biome_edits.is_empty();
        for _ in 0..667 {
            for range in [16, 32] {
                let mut offset =
                    || (self.rng.next_f32() * range as f32) as i32 - (self.rng.next_f32() * range as f32) as i32;
                let cell = center + IVec3::new(offset(), offset(), offset());
                if let Some((viewer, held)) = marker
                    && let Some(block) = world.get_block(cell)
                    && (block.is_light() || block.is_barrier())
                    && block.base() == held
                {
                    let pos = cell.as_dvec3() + DVec3::splat(0.5);
                    self.pool.spawn(super::Particle::block_marker(pos, super::Texture::Marker { block, viewer }));
                }
                if !ambient {
                    continue;
                }
                self.animate_block(world, cell, setting);
                // Dimension providers run first. Nether biomes append to
                // this list, including a biome placed with /fillbiome.
                if setting != Setting::Minimal {
                    for (provider, probability) in particles {
                        if self.rng.chance(*probability)
                            && world.get_block(cell).is_some()
                            && !crate::physics::full_collision(world, cell)
                        {
                            let pos = cell.as_dvec3() + random_vec(&mut self.rng);
                            self.ambient_provider(provider, pos, setting, world);
                        }
                    }
                }
                if nether || edits {
                    let biome = match world.biome_edits.get(cell) {
                        Some(name) => NetherBiome::from_name(name),
                        None if nether => self.biomes.at(cell),
                        None => None,
                    };
                    if let Some((ambient, chance)) = biome.and_then(NetherBiome::ambient) {
                        self.biome_ambient(world, cell, setting, ambient, chance);
                    }
                }
            }
        }
    }

    /// `ClientLevel.doAnimateTick`'s biome particles: in any cell that isn't
    /// a full block, the biome's ambient particle with its probability.
    fn biome_ambient(&mut self, world: &World, cell: IVec3, setting: Setting, ambient: Ambient, chance: f32) {
        if !self.rng.chance(chance) || world.get_block(cell).is_none_or(|b| b.is_opaque()) {
            return;
        }
        let pos = cell.as_dvec3() + random_vec(&mut self.rng);
        let burst = match ambient {
            Ambient::CrimsonSpore => Burst::new(Kind::CrimsonSpore, pos, 1),
            Ambient::WarpedSpore => Burst::new(Kind::WarpedSpore, pos, 1),
            Ambient::Ash => Burst::new(Kind::Ash, pos, 1),
            Ambient::WhiteAsh => Burst::new(Kind::WhiteAsh, pos, 1),
        };
        self.ambient_burst(burst, setting);
    }

    fn ambient_provider(&mut self, provider: &Provider, pos: DVec3, setting: Setting, world: &World) {
        match provider.request(pos, DVec3::ZERO) {
            Some(Request::Burst(burst)) => self.ambient_burst(burst, setting),
            Some(other) => self.request(other, setting, world),
            None => {}
        }
    }

    fn ambient_burst(&mut self, mut burst: Burst, setting: Setting) {
        if burst.kind == Kind::WhiteAsh {
            // WhiteAshParticle.Provider: a drift down and against +x/+z.
            let mut drift = || self.rng.next_f32() as f64 * self.rng.next_f32() as f64;
            let d = DVec2::new(drift() * -0.19, drift() * -0.19);
            burst.velocity = DVec3::new(d.x, drift() * -0.25, d.y);
        }
        self.burst(burst, setting);
    }

    /// `AbstractCandleBlock.animateTick`: each flame smokes three times in
    /// ten and always shows a small (half-size) flame.
    fn candle_flames(&mut self, block: Block, base: DVec3, setting: Setting) {
        for offset in crate::world::colour_blocks::candle::flame_offsets(block) {
            let pos = base + DVec3::from_array(*offset) / 16.0;
            let chance = self.rng.next_f32();
            if chance < 0.3 {
                self.burst(Burst::new(Kind::Smoke, pos, 1), setting);
                // R16c: `addParticlesAndSound`: under 0.17 of the same roll,
                // `CANDLE_AMBIENT` half a block past the flame (`1 + r`,
                // `0.3 + r × 0.7`).
                if chance < 0.17 {
                    let volume = 1.0 + self.rng.next_f32();
                    let pitch = self.rng.next_f32() * 0.7 + 0.3;
                    self.block_sound(pos + DVec3::splat(0.5), crate::event_cues::Cue::CandleAmbient, volume, pitch);
                }
            }
            self.burst(Burst::new(Kind::SmallFlame, pos, 1), setting);
        }
    }

    /// v1.0 second gap round R16: queues one of a block's `animateTick`
    /// sounds (at most 32 a tick, as the other sound queues are capped).
    fn block_sound(&mut self, pos: DVec3, cue: crate::event_cues::Cue, volume: f32, pitch: f32) {
        if self.block_sounds.len() < 32 {
            self.block_sounds.push(super::BlockSound { pos, cue, volume, pitch, at_listener: false });
        }
    }

    /// v1.0 second gap round R16: the `animateTick` sounds of blocks whose
    /// particles (if any) are drawn elsewhere: the desert's sand and dry
    /// plants (`AmbientDesertBlockSoundsPlayer`), firefly bushes, poplar
    /// leaves (`AmbientLeavesBlockSoundPlayer`), lit furnaces, smokers,
    /// blast furnaces and campfires, fire, flowing water and charged
    /// respawn anchors. Java plays them whatever the particle setting.
    fn animate_sounds(&mut self, world: &World, cell: IVec3, block: Block) {
        use crate::event_cues::Cue as C;
        let base = cell.as_dvec3();
        let centre = base + DVec3::splat(0.5);
        let air_above = || world.get_block(cell + IVec3::Y) == Some(Block::AIR);
        // `TRIGGERS_AMBIENT_DESERT_DRY_VEGETATION_BLOCK_SOUNDS`: sand, red sand
        // and `#terracotta` (plain and the sixteen colours, not glazed).
        let desert = |p: IVec3| {
            world.get_block(p).is_some_and(|b| {
                matches!(b, Block::SAND | Block::RED_SAND)
                    || b.terracotta_colour().is_some()
                    || b.stained_terracotta_color().is_some()
            })
        };
        let dry_vegetation = |p: IVec3| desert(p) && desert(p - IVec3::Y);
        match block {
            Block::SAND | Block::RED_SAND => {
                if air_above() && self.rng.next_int(2100) == 0 && sand_sound_spot(world, cell) {
                    self.block_sound(base, C::SandIdle, 1.0, 1.0);
                }
            }
            Block::DEAD_BUSH => {
                if self.rng.next_int(130) == 0 {
                    let below = world.get_block(cell - IVec3::Y).unwrap_or(Block::AIR);
                    let badlands = below == Block::RED_SAND
                        || below.terracotta_colour().is_some()
                        || below.stained_terracotta_color().is_some();
                    if badlands && self.rng.next_int(3) != 0 {
                        return;
                    }
                    if dry_vegetation(cell - IVec3::Y) {
                        self.block_sound(base, C::DeadBushIdle, 1.0, 1.0);
                    }
                }
            }
            crate::world::biome_plants::SHORT_DRY_GRASS | crate::world::biome_plants::TALL_DRY_GRASS => {
                // `playPlayerSound`: at the player, not the plant.
                if self.rng.next_int(200) == 0 && dry_vegetation(cell - IVec3::Y) && self.block_sounds.len() < 32 {
                    let cue = C::DryGrassAmbient;
                    self.block_sounds.push(super::BlockSound {
                        pos: base,
                        cue,
                        volume: 1.0,
                        pitch: 1.0,
                        at_listener: true,
                    });
                }
            }
            crate::world::biome_plants::FIREFLY_BUSH => {
                // FIREFLY_BUSH_SOUNDS depends on the day timeline and the type.
                if self.rng.next_int(30) == 0
                    && world.generator.dimension.firefly_bush_sounds(self.day_ticks)
                    && world.surface_height(cell.x, cell.z).is_none_or(|h| h <= cell.y)
                {
                    self.block_sound(centre, C::FireflyBushIdle, 1.0, 1.0);
                }
            }
            // v1.14 Track 8: whichever way they face.
            _ if matches!(block.base(), Block::LIT_FURNACE | Block::LIT_BLAST_FURNACE | Block::LIT_SMOKER) => {
                if self.rng.next_f32() < 0.1 {
                    let cue = match block.base() {
                        Block::LIT_FURNACE => C::FurnaceFireCrackle,
                        Block::LIT_BLAST_FURNACE => C::BlastFurnaceFireCrackle,
                        _ => C::SmokerSmoke,
                    };
                    self.block_sound(base + DVec3::new(0.5, 0.0, 0.5), cue, 1.0, 1.0);
                }
            }
            _ if crate::world::wood::poplar::is_leaves(block) => {
                // `AmbientLeavesBlockSoundPlayer`: one time in 300, with a
                // natural log beside it and three of the same leaves.
                if self.rng.next_int(300) == 0 {
                    let (mut logs, mut leaves) = (0, 0);
                    for side in [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X] {
                        let b = world.get_block(cell + side).unwrap_or(Block::AIR);
                        if crate::world::block::Wood::ALL.iter().any(|w| w.log().base() == b.base())
                            || crate::world::wood::poplar::is_log(b)
                        {
                            logs += 1;
                        }
                        if b.base() == block.base() {
                            leaves += 1;
                        }
                        if logs == 1 && leaves == 3 {
                            self.block_sound(base, C::PoplarLeavesAmbient, 1.0, 1.0);
                            return;
                        }
                    }
                }
            }
            // R16b: `EyeblossomBlock.animateTick`: an open one on pale moss,
            // one time in 700, at its corner (`AMBIENT`).
            crate::world::eyeblossom::OPEN => {
                if self.rng.next_int(700) == 0
                    && world.get_block(cell - IVec3::Y) == Some(crate::world::overworld_blocks::PALE_MOSS_BLOCK)
                {
                    self.block_sound(base, C::EyeblossomIdle, 1.0, 1.0);
                }
            }
            _ if crate::world::dried_ghast::decode(block).is_some() => {
                // R16b: `DriedGhastBlock.animateTick`: one time in 40, dry on
                // soul sand or soil, or in water.
                let wet = crate::world::dried_ghast::decode(block).is_some_and(|s| s.waterlogged);
                if self.rng.next_int(40) == 0 {
                    let below = world.get_block(cell - IVec3::Y);
                    let soul = below
                        .is_some_and(|b| b == Block::SOUL_SAND || b == crate::world::nether_biome_blocks::SOUL_SOIL);
                    if wet {
                        self.block_sound(centre, C::DriedGhastAmbientWater, 1.0, 1.0);
                    } else if soul {
                        self.block_sound(centre, C::DriedGhastAmbient, 1.0, 1.0);
                    }
                }
            }
            _ if crate::world::creaking::heart(block).is_some() => {
                // R16b: `CreakingHeartBlock.animateTick`: while creakings are
                // active (the night), a heart not uprooted, one time in 16,
                // with pale oak logs on all six sides.
                let uprooted = crate::world::creaking::heart(block)
                    .is_some_and(|(_, a, _)| matches!(a, crate::world::creaking::Activity::Uprooted));
                if world.creaking_night == Some(true)
                    && !uprooted
                    && self.rng.next_int(16) == 0
                    && [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z]
                        .iter()
                        .all(|d| world.get_block(cell + *d).is_some_and(crate::world::creaking::pale_log))
                {
                    self.block_sound(base, C::CreakingHeartIdle, 1.0, 1.0);
                }
            }
            // v1.9 Track 2: `IceBlock.animateTick`
            // (`AmbientIceBlockSoundsPlayer`): ice, frosted ice and brittle
            // ice, one time in 10000, over water with air above and
            // `#triggers_ambient_ice_block_sounds` 1 to 8 blocks out in each
            // horizontal direction; at the block's corner, `AMBIENT`.
            _ if crate::world::ice_blocks::is_ice_block(block) => {
                if self.rng.next_int(10000) == 0 && ice_ambient_spot(world, cell) {
                    self.block_sound(base, C::IceAmbient, 1.0, 1.0);
                }
            }
            // v1.9 Track 2: `IceCrystalBlock.animateTick`
            // (`AmbientIceCrystalBlockSoundsPlayer`): one time in 250 on
            // `#triggers_ambient_ice_crystal_sounds`.
            _ if crate::world::ice_blocks::crystal_of(block).is_some() => {
                if self.rng.next_int(250) == 0
                    && world.get_block(cell - IVec3::Y).is_some_and(crate::world::ice_blocks::triggers_crystal_sounds)
                {
                    self.block_sound(base, C::IceCrystalAmbient, 1.0, 1.0);
                }
            }
            _ => {
                if let Some(c) = crate::world::utilities::campfire_of(block) {
                    if c.lit && self.rng.next_int(10) == 0 {
                        let volume = 0.5 + self.rng.next_f32();
                        let pitch = self.rng.next_f32() * 0.7 + 0.6;
                        self.block_sound(centre, C::CampfireCrackle, volume, pitch);
                    }
                } else if block.is_fire() {
                    if self.rng.next_int(24) == 0 {
                        let volume = 1.0 + self.rng.next_f32();
                        let pitch = self.rng.next_f32() * 0.7 + 0.3;
                        self.block_sound(centre, C::FireAmbient, volume, pitch);
                    }
                } else if block.is_water() && block.fluid_level().is_some_and(|l| l > 0) {
                    // Flowing, not falling water (`WaterFluid.animateTick`).
                    if self.rng.next_int(64) == 0 {
                        let volume = self.rng.next_f32() * 0.25 + 0.75;
                        let pitch = self.rng.next_f32() + 0.5;
                        self.block_sound(centre, C::WaterAmbient, volume, pitch);
                    }
                } else if crate::world::utilities::anchor_charges(block).is_some_and(|c| c > 0)
                    && self.rng.next_int(100) == 0
                {
                    self.block_sound(base, C::RespawnAnchorAmbient, 1.0, 1.0);
                }
            }
        }
    }

    pub fn animate_block(&mut self, world: &World, cell: IVec3, setting: Setting) {
        let Some(block) = world.get_block(cell) else { return };
        self.animate_sounds(world, cell, block);
        // v1.14 Track 8: Minimal keeps one in fifteen of a bubble column's
        // and of potent sulfur's bubbles (`addAlwaysVisibleParticle`), and
        // every spark of a lightning rod.
        if setting == Setting::Minimal
            && !crate::world::bubble::is_column(block)
            && crate::world::gen5_blocks::potent_state(block).is_none()
            && crate::world::copper::rod_axis(block).is_none()
        {
            return;
        }
        self.block_particles(world, cell, block, setting);
        self.fluid_particles(world, cell, block, setting);
        let base = cell.as_dvec3();
        if let Some(fluid) = dripstone_drip(world, cell, block) {
            // `PointedDripstoneBlock.animateTick`: 12% of a free-hanging tip's
            // ticks find the fluid above its root; water or lava drips, and
            // with nothing there 2% drip the dimension's default.
            let roll = self.rng.next_f32();
            if roll <= 0.12 && (roll < 0.02 || fluid.is_some_and(|(_, source)| source)) {
                let provider = match fluid {
                    Some((true, _)) => &Provider::Plain(Kind::LavaDrip),
                    Some((false, _)) => &Provider::Plain(Kind::WaterDrip),
                    None => &world.generator.dimension.visuals().dripstone,
                };
                // `spawnDripParticle`: from the tip's offset centre, 4/16 up
                // (its shape's bottom, 5/16, less a pixel).
                let offset = crate::world::offset::offset_of(crate::world::offset::Kind::XzSpeleothem, cell.x, cell.z);
                let pos = base + DVec3::new(0.5 + offset.x, 0.25, 0.5 + offset.z);
                // v1.0 gap track 6e: both are dripstone drops, which sound
                // as they land (`DripstoneLavaHangProvider` and the water's).
                if let Provider::Plain(kind @ (Kind::WaterDrip | Kind::LavaDrip)) = provider {
                    if self.accept(setting, false, false) {
                        let mut drop = self.make(*kind, pos, DVec3::ZERO);
                        drop.dripstone = true;
                        self.pool.spawn(drop);
                    }
                } else {
                    self.ambient_provider(provider, pos, setting, world);
                }
            }
            return;
        }
        // v1.10 Track 5: `IcicleBlock.animateTick`: a free-hanging tip
        // (`isFreeHangingStalactite`: pointing down, a tip, not
        // waterlogged) drips snow (`FALLING_DUST` of snow) 2% of its ticks,
        // from its centre 4/16 up (`spawnDripParticle`; icicles have no
        // offset).
        if let Some(s) = crate::world::ice_blocks::icicle_of(block)
            && s.down
            && s.thickness == crate::world::overworld_blocks::Thickness::Tip
            && !s.wet
        {
            if self.rng.next_f32() <= crate::world::ice_blocks::DRIP_CHANCE && self.accept(setting, false, false) {
                let dust = self.make(Kind::FallingDust, base + DVec3::new(0.5, 0.25, 0.5), DVec3::ZERO);
                self.pool.spawn(dust);
            }
            return;
        }
        if let Some((_, _, honey)) = crate::world::bees::hive(block)
            && honey >= 5
        {
            self.honey_drip(world, cell, setting);
        }
        if block.is_leaves() {
            // R16b: `LeavesBlock.animateTick`: the rain's drips first.
            self.leaf_drip(world, cell, setting);
            self.falling_leaves(world, cell, block, setting);
        }
        let on_wall = wall_torches::state(block);
        if block == Block::TORCH || block == SOUL_TORCH || on_wall.is_some() {
            // v1.14 Track 1: a torch on a wall burns at its tilted tip.
            let pos = base + wall_torches::flame_place(on_wall.map(|(_, facing)| facing));
            let soul = block == SOUL_TORCH || on_wall.is_some_and(|(soul, _)| soul);
            let flame = if soul { Kind::SoulFlame } else { Kind::Flame };
            self.burst(Burst::new(Kind::Smoke, pos, 1), setting);
            self.burst(Burst::new(flame, pos, 1), setting);
        } else if let Some(d) = crate::world::end_blocks::rod_facing(block) {
            // `EndRodBlock.animateTick`.
            let rng = &mut self.rng;
            let x = base.x + 0.55 - f64::from(rng.next_f32()) * 0.1;
            let y = base.y + 0.55 - f64::from(rng.next_f32()) * 0.1;
            let z = base.z + 0.55 - f64::from(rng.next_f32()) * 0.1;
            let r = 0.4 - f64::from(rng.next_f32() + rng.next_f32()) * 0.4;
            if rng.next_int(5) == 0 {
                let mut b = Burst::new(Kind::EndRod, DVec3::new(x, y, z) + d.offset().as_dvec3() * r, 1);
                b.velocity_spread = DVec3::splat(0.005);
                self.burst(b, setting);
            }
        } else if crate::world::colour_blocks::candle::is_lit(block) {
            self.candle_flames(block, base, setting);
        } else if block.is_fire() {
            self.fire_smoke(world, cell, setting);
        } else if block.is_lava() {
            if world.get_block(cell + IVec3::Y) == Some(Block::AIR) && self.rng.chance(0.01) {
                let mut pos = base + random_vec(&mut self.rng);
                pos.y = base.y + 1.0;
                self.burst(Burst::new(Kind::Lava, pos, 1), setting);
                // R16: `LAVA_POP` where the drop leaves, `AMBIENT`.
                let volume = 0.2 + self.rng.next_f32() * 0.2;
                let pitch = 0.9 + self.rng.next_f32() * 0.15;
                self.block_sound(pos, crate::event_cues::Cue::LavaPop, volume, pitch);
            }
            // R16: `LAVA_AMBIENT` one time in 200 under open air.
            if world.get_block(cell + IVec3::Y) == Some(Block::AIR) && self.rng.next_int(200) == 0 {
                let volume = 0.2 + self.rng.next_f32() * 0.2;
                let pitch = 0.9 + self.rng.next_f32() * 0.15;
                self.block_sound(base, crate::event_cues::Cue::LavaAmbient, volume, pitch);
            }
        } else if block.is_nether_portal() {
            // `animateTick`: the whoosh one time in 100, at the block's centre.
            if self.rng.next_int(100) == 0 && self.portal_sounds.len() < 16 {
                self.portal_sounds.push(base + DVec3::splat(0.5));
            }
            for _ in 0..4 {
                let mut pos = base + random_vec(&mut self.rng);
                let mut velocity = (random_vec(&mut self.rng) - DVec3::splat(0.5)) * 0.5;
                let sign = if self.rng.chance(0.5) { -1.0 } else { 1.0 };
                // `animateTick` asks whether a portal (of any axis) is beside it.
                let portal = |p: IVec3| world.get_block(p).is_some_and(Block::is_nether_portal);
                let axis = if !portal(cell - IVec3::X) && !portal(cell + IVec3::X) { 0 } else { 2 };
                pos[axis] = base[axis] + 0.5 + 0.25 * sign;
                velocity[axis] = self.rng.next_f32() as f64 * 2.0 * sign;
                let mut b = Burst::new(Kind::Portal, pos, 1);
                b.velocity = velocity;
                self.burst(b, setting);
            }
        } else if crate::world::bubble::is_column(block) {
            let down = crate::world::bubble::drags(block);
            // v1.0 R15b: Java's own particles: over magma one
            // `CURRENT_DOWN` at (x + 0.5, y + 0.8, z); over soul sand two
            // `BUBBLE_COLUMN_UP`s rising at 0.04, one at the cell's middle
            // bottom and one anywhere in it.
            if down {
                let mut b = Burst::new(Kind::CurrentDown, base + DVec3::new(0.5, 0.8, 0.0), 1);
                b.important = true;
                self.burst(b, setting);
            } else {
                let mut b = Burst::new(Kind::BubbleColumnUp, base + DVec3::new(0.5, 0.0, 0.5), 1);
                b.important = true;
                b.velocity = DVec3::new(0.0, 0.04, 0.0);
                // `HALF_POP`.
                self.burst(b.with(Detail::Pop(0.5)), setting);
                let r = DVec3::new(self.rng.next_f32() as f64, self.rng.next_f32() as f64, self.rng.next_f32() as f64);
                let mut b = Burst::new(Kind::BubbleColumnUp, base + r, 1);
                b.important = true;
                b.velocity = DVec3::new(0.0, 0.04, 0.0);
                // `HALF_POP`.
                self.burst(b.with(Detail::Pop(0.5)), setting);
            }
            // BubbleColumnBlock.animateTick rolls once per sampled cell,
            // even when Minimal suppressed all its particles.
            if self.rng.next_int(200) == 0 {
                use crate::event_cues::Cue;
                let cue = if down { Cue::BubbleColumnWhirlpoolAmbient } else { Cue::BubbleColumnUpwardsAmbient };
                let volume = 0.2 + self.rng.next_f32() * 0.2;
                let pitch = 0.9 + self.rng.next_f32() * 0.15;
                self.block_sound(base, cue, volume, pitch);
            }
        } else if crate::world::gen5_blocks::potent_state(block)
            .is_some_and(|s| s != crate::world::gen5_blocks::Potent::Dry)
        {
            // v0.16 Track H: `PotentSulfurBlock.animateTick`: two sulfur
            // bubbles in the water above and, one time in ten, the gas.
            if world.get_block(cell + IVec3::Y).is_some_and(crate::world::potent_sulfur::water_source) {
                for _ in 0..2 {
                    let pos = base + DVec3::Y + random_vec(&mut self.rng);
                    let mut b = Burst::new(Kind::SulfurBubble, pos, 1);
                    b.important = true;
                    self.burst(b, setting);
                }
                if self.rng.next_int(10) == 0 && self.gas_sounds.len() < 16 {
                    self.gas_sounds.push(base);
                }
            }
        } else if block == Block::END_PORTAL {
            // Java End portals produce smoke rather than Nether-style purple particles.
            let mut pos = base + random_vec(&mut self.rng);
            pos.y = base.y + 0.8;
            self.burst(Burst::new(Kind::Smoke, pos, 1), setting);
        } else if block == Block::END_GATEWAY {
            self.gateway(world, cell, setting);
        } else if block == Block::ENCHANTING_TABLE {
            for y in 0..=1 {
                for z in -2..=2i32 {
                    for x in -2..=2i32 {
                        if x.abs() != 2 && z.abs() != 2 {
                            continue;
                        }
                        if self.rng.chance(1.0 / 16.0)
                            && world.get_block(cell + IVec3::new(x, y, z)) == Some(Block::BOOKSHELF)
                            && world.get_block(cell + IVec3::new(x / 2, y, z / 2)).is_some_and(Block::is_replaceable)
                        {
                            let mut b = Burst::new(Kind::Glyph, base + DVec3::new(0.5, 2.0, 0.5), 1);
                            b.velocity = DVec3::new(
                                x as f64 + self.rng.next_f32() as f64 - 0.5,
                                y as f64 - self.rng.next_f32() as f64 - 1.0,
                                z as f64 + self.rng.next_f32() as f64 - 0.5,
                            );
                            self.burst(b, setting);
                        }
                    }
                }
            }
        }
    }

    /// v1.0 second gap round R16: `FallingParticlesLeavesBlock`'s falling
    /// leaves: each leaves block's `leafParticleChance` (0.01; cherry 0.1,
    /// pale oak 0.02; spruce none), over a block whose top isn't full,
    /// from `spawnParticleBelow` with its provider's `FallingParticle`
    /// numbers (cherry: 0.25 fall, 2 side, flowing away; the rest: 0.07
    /// fall, 10 side, swirling, twice the size, starting at 0.021 down).
    /// R16b: each kind's own sprite set (original sprites: twelve tinted
    /// leaves, twelve cherry petals, twelve pale oak leaves, four of each
    /// poplar), the tinted ones in the leaves' colour where they grow and
    /// the azaleas' in Java's fixed `#70922D`, spinning as they fall
    /// (`FallingParticle`'s `rotSpeed` of ±30° a second, quickening by
    /// ±5° a second each tick).
    fn falling_leaves(&mut self, world: &World, cell: IVec3, block: Block, setting: Setting) {
        use crate::world::block::Wood;
        use crate::world::wood::poplar;
        let base = block.base();
        let azalea = base == crate::world::overworld_blocks::AZALEA_LEAVES
            || base == crate::world::overworld_blocks::FLOWERING_AZALEA_LEAVES;
        let wood = block.wood();
        // (chance, first sprite layer, sprites, tinted by the block, colour).
        let white = [1.0; 4];
        let (chance, first, sprites, tint, color) = match wood {
            Some(Wood::Spruce) => return,
            Some(Wood::Cherry) => (0.1, LEAF_SPRITES.1, 12, None, white),
            Some(Wood::PaleOak) => (0.02, LEAF_SPRITES.2, 12, None, white),
            Some(_) => (0.01, LEAF_SPRITES.0, 12, Some(block), white),
            None if azalea => (0.01, LEAF_SPRITES.0, 12, None, [112.0 / 255.0, 146.0 / 255.0, 45.0 / 255.0, 1.0]),
            None if poplar::is_leaves(block) => {
                let at = poplar::LEAVES.iter().position(|&l| l.base() == base).unwrap_or(0);
                // Orange, red, yellow (`poplar::LEAVES` order).
                let first = [LEAF_SPRITES.3 + 4, LEAF_SPRITES.3, LEAF_SPRITES.3 + 8][at];
                (0.01, first, 4, None, white)
            }
            None => return,
        };
        if self.rng.next_f32() >= chance {
            return;
        }
        if world.get_block(cell - IVec3::Y).is_some_and(|b| b.is_opaque() && b.height() == 1.0) {
            return;
        }
        if !self.accept(setting, false, false) {
            return;
        }
        let pos = DVec3::new(
            f64::from(cell.x) + f64::from(self.rng.next_f32()),
            f64::from(cell.y) - 0.05,
            f64::from(cell.z) + f64::from(self.rng.next_f32()),
        );
        self.falling_leaf(pos, (first, sprites), tint, color, wood == Some(Wood::Cherry));
    }

    /// `/particle`'s leaves ([`super::leaf_data`]).
    pub(super) fn leaf(&mut self, pos: DVec3, which: usize, tint: u32) {
        let sprites = match which {
            0 => (LEAF_SPRITES.1, 12),
            1 => (LEAF_SPRITES.2, 12),
            2..=4 => (LEAF_SPRITES.3 + 4 * (which as u16 - 2), 4),
            _ => (LEAF_SPRITES.0, 12),
        };
        let [r, g, b] = [16, 8, 0].map(|shift| (tint >> shift & 0xff) as f32 / 255.0);
        let color = if which > 4 { [r, g, b, 1.0] } else { [1.0; 4] };
        self.falling_leaf(pos, sprites, None, color, which == 0);
    }

    /// `FallingLeavesParticle` at `pos`: one of `sprites` (the first and how
    /// many).
    fn falling_leaf(
        &mut self,
        pos: DVec3,
        (first, sprites): (u16, u32),
        tint: Option<Block>,
        color: [f32; 4],
        cherry: bool,
    ) {
        let (fall, side, swirl, flow, scale, start): (f32, f32, bool, bool, f32, f64) =
            if cherry { (0.25, 2.0, false, true, 1.0, 0.0) } else { (0.07, 10.0, true, false, 2.0, 0.021) };
        let layer = first + self.rng.next_int(sprites) as u16;
        let mut p = super::Particle::new(pos, super::Texture::Leaf { tint, layer });
        p.color = color;
        p.gravity = f64::from(fall * 1.2 * 0.0025);
        p.size = scale * if self.rng.chance(0.5) { 0.05 } else { 0.075 };
        p.collision_size = f64::from(p.size);
        p.friction = 1.0;
        p.lifetime = 300;
        p.physics = true;
        p.velocity = DVec3::new(0.0, -start, 0.0);
        let r = self.rng.next_f32();
        let wind = side;
        p.motion = super::Motion::FallingLeaves {
            xa: (r * 60.0).to_radians().cos() * wind,
            za: (r * 60.0).to_radians().sin() * wind,
            period: (1000.0 + r * 3000.0).to_radians(),
            wind,
            swirl,
            flow,
        };
        p.spin = if self.rng.chance(0.5) { -30f32 } else { 30.0 }.to_radians();
        p.spin_accel = if self.rng.chance(0.5) { -5f32 } else { 5.0 }.to_radians();
        p.uv = [0.0, 0.0, 1.0, 1.0];
        self.pool.spawn(p);
    }

    /// R16b: `BeehiveBlock.animateTick`'s honey: a full hive (honey 5)
    /// drips 7 ticks in 10 from under itself (`trySpawnDripParticles`)
    /// unless the block below is full or holds fluid; the drop hangs for
    /// 100 ticks (`HoneyHangProvider`), falls slowly (`HoneyFallProvider`,
    /// gravity 0.01) and lands with `block.beehive.drip` (0.3 to 1).
    fn honey_drip(&mut self, world: &World, cell: IVec3, setting: Setting) {
        if self.rng.next_f32() < 0.3 {
            return;
        }
        let below = world.get_block(cell - IVec3::Y).unwrap_or(Block::AIR);
        if (below.is_opaque() && below.height() == 1.0) || below.is_fluid() || below.is_waterlogged() {
            return;
        }
        if !self.accept(setting, false, false) {
            return;
        }
        let pos = DVec3::new(
            f64::from(cell.x) + f64::from(self.rng.next_f32()),
            f64::from(cell.y) - 0.05,
            f64::from(cell.z) + f64::from(self.rng.next_f32()),
        );
        let mut drop = self.make(Kind::LavaDrip, pos, DVec3::ZERO);
        drop.honey = true;
        drop.dripstone = false;
        drop.lifetime = 100;
        drop.color = [0.622, 0.508, 0.082, 1.0];
        self.pool.spawn(drop);
    }

    /// R16b: `TrialSpawner`'s and `VaultBlockEntity`'s client ticks: each
    /// tick, two in 100 trial spawners that can spawn (waiting for players
    /// or active) hum (ominous ones their own way), and so do vaults
    /// showing an item (0.75 to 1, pitch 0.5 to 1.5, at the corner).
    pub fn trial_ambience(&mut self, world: &World, centers: &[DVec3]) {
        use crate::event_cues::Cue as C;
        use crate::world::trial::{SpawnerState, spawner};
        let near = |p: IVec3| centers.iter().any(|c| p.as_dvec3().distance_squared(*c) <= 48.0 * 48.0);
        let spawners: Vec<IVec3> = world.trial_spawner_cells().filter(|p| near(*p)).collect();
        for p in spawners {
            let Some((state, ominous)) = world.get_block(p).and_then(spawner) else { continue };
            if matches!(state, SpawnerState::WaitingForPlayers | SpawnerState::Active) && self.rng.next_f32() <= 0.02 {
                let volume = self.rng.next_f32() * 0.25 + 0.75;
                let pitch = self.rng.next_f32() + 0.5;
                let cue = if ominous { C::TrialSpawnerAmbientOminous } else { C::TrialSpawnerAmbient };
                self.block_sound(p.as_dvec3(), cue, volume, pitch);
            }
        }
        let vaults: Vec<IVec3> = world.vault_displays().map(|(p, _)| p).filter(|p| near(*p)).collect();
        for p in vaults {
            if self.rng.next_f32() <= 0.02 {
                let volume = self.rng.next_f32() * 0.25 + 0.75;
                let pitch = self.rng.next_f32() + 0.5;
                self.block_sound(p.as_dvec3(), C::VaultAmbient, volume, pitch);
            }
        }
    }

    /// R16b: `LeavesBlock.makeDrippingWaterParticles`: in the rain (on the
    /// block above), one leaves block in 15 drips water from under it
    /// unless the block below has a full top (`spawnParticleBelow`'s
    /// `DRIPPING_WATER`).
    fn leaf_drip(&mut self, world: &World, cell: IVec3, setting: Setting) {
        if self.rng.next_int(15) != 1 || !world.rains_on(cell + IVec3::Y) {
            return;
        }
        if world.get_block(cell - IVec3::Y).is_some_and(|b| b.is_opaque() && b.height() == 1.0) {
            return;
        }
        if !self.accept(setting, false, false) {
            return;
        }
        let pos = DVec3::new(
            f64::from(cell.x) + f64::from(self.rng.next_f32()),
            f64::from(cell.y) - 0.05,
            f64::from(cell.z) + f64::from(self.rng.next_f32()),
        );
        let mut drop = self.make(Kind::WaterDrip, pos, DVec3::ZERO);
        drop.dripstone = false;
        self.pool.spawn(drop);
    }

    /// Large smoke: three rising puffs when the block below can burn or has
    /// a solid top, otherwise two puffs on each flammable face.
    fn fire_smoke(&mut self, world: &World, cell: IVec3, setting: Setting) {
        let base = cell.as_dvec3();
        let below = world.support_block(cell - IVec3::Y).unwrap_or(Block::AIR);
        if below.fire_odds().0 > 0 || below.supports_fire() {
            for _ in 0..3 {
                let pos = base + DVec3::new(self.unit(), self.unit() * 0.5 + 0.5, self.unit());
                self.burst(Burst::new(Kind::LargeSmoke, pos, 1), setting);
            }
            return;
        }
        let burn = |side: IVec3| world.get_block(cell + side).is_some_and(|b| b.fire_odds().0 > 0);
        if burn(IVec3::NEG_X) {
            for _ in 0..2 {
                let pos = DVec3::new(base.x + self.unit() * 0.1, base.y + self.unit(), base.z + self.unit());
                self.burst(Burst::new(Kind::LargeSmoke, pos, 1), setting);
            }
        }
        if burn(IVec3::X) {
            for _ in 0..2 {
                let pos = DVec3::new(base.x + 1.0 - self.unit() * 0.1, base.y + self.unit(), base.z + self.unit());
                self.burst(Burst::new(Kind::LargeSmoke, pos, 1), setting);
            }
        }
        if burn(IVec3::NEG_Z) {
            for _ in 0..2 {
                let pos = DVec3::new(base.x + self.unit(), base.y + self.unit(), base.z + self.unit() * 0.1);
                self.burst(Burst::new(Kind::LargeSmoke, pos, 1), setting);
            }
        }
        if burn(IVec3::Z) {
            for _ in 0..2 {
                let pos = DVec3::new(base.x + self.unit(), base.y + self.unit(), base.z + 1.0 - self.unit() * 0.1);
                self.burst(Burst::new(Kind::LargeSmoke, pos, 1), setting);
            }
        }
        if burn(IVec3::Y) {
            for _ in 0..2 {
                let pos = DVec3::new(base.x + self.unit(), base.y + 1.0 - self.unit() * 0.1, base.z + self.unit());
                self.burst(Burst::new(Kind::LargeSmoke, pos, 1), setting);
            }
        }
    }

    /// One portal particle per exposed face, aimed out of a random side.
    fn gateway(&mut self, world: &World, cell: IVec3, setting: Setting) {
        let exposed = [IVec3::X, IVec3::NEG_X, IVec3::Y, IVec3::NEG_Y, IVec3::Z, IVec3::NEG_Z]
            .into_iter()
            .filter(|side| !world.get_block(cell + *side).is_some_and(|b| b == Block::END_GATEWAY || b.is_opaque()))
            .count();
        let base = cell.as_dvec3();
        for _ in 0..exposed {
            let mut pos = base + random_vec(&mut self.rng);
            let mut velocity = (random_vec(&mut self.rng) - DVec3::splat(0.5)) * 0.5;
            let sign = if self.rng.chance(0.5) { -1.0 } else { 1.0 };
            if self.rng.chance(0.5) {
                pos.z = base.z + 0.5 + 0.25 * sign;
                velocity.z = self.rng.next_f32() as f64 * 2.0 * sign;
            } else {
                pos.x = base.x + 0.5 + 0.25 * sign;
                velocity.x = self.rng.next_f32() as f64 * 2.0 * sign;
            }
            let mut b = Burst::new(Kind::Portal, pos, 1);
            b.velocity = velocity;
            self.burst(b, setting);
        }
    }

    pub(super) fn unit(&mut self) -> f64 {
        self.rng.next_f32() as f64
    }

    /// Java rain uses 100 * strength² candidate columns per tick (half on
    /// Decreased), within ten blocks of the camera, and the normal limiter.
    pub fn rain(&mut self, world: &World, center: DVec3, strength: f32, setting: Setting, fancy: bool) {
        if strength <= 0.0 || setting == Setting::Minimal || !world.generator.dimension.can_have_weather() {
            return;
        }
        let strength = strength * if fancy { 1.0 } else { 0.5 };
        let count = (100.0 * strength * strength) as usize / if setting == Setting::Decreased { 2 } else { 1 };
        let center = center.floor().as_ivec3();
        for _ in 0..count {
            let x = center.x + (self.rng.next_f32() * 21.0) as i32 - 10;
            let z = center.z + (self.rng.next_f32() * 21.0) as i32 - 10;
            let Some(y) = world.weather_surface(x, z) else { continue };
            if (y + 1 - center.y).abs() > 10 || precipitation(world, x, z, y) != Precipitation::Rain {
                continue;
            }
            let cell = IVec3::new(x, y, z);
            let Some(block) = world.get_block(cell) else { continue };
            let (px, pz) = (f64::from(x) + self.unit(), f64::from(z) + self.unit());
            let pos = DVec3::new(px, rain_impact_y(world, cell, block, px, pz) + 0.001, pz);
            let kind = if block.is_lava()
                || block.is_fire()
                || world.get_block(IVec3::new(x, y + 1, z)).is_some_and(Block::is_fire)
            {
                Kind::Smoke
            } else {
                Kind::Rain
            };
            self.burst(Burst::new(kind, pos, 1), setting);
        }
    }

    /// Java 26.3 `LivingEntity.tickEffects` on the client: one swirl on a
    /// 1-in-4 tick (1 in 15 while invisible, and five times rarer when every
    /// visible effect is ambient), in the colour of one effect with
    /// particles picked at random (`Util.getRandom` over the effect
    /// particles); an ambient effect's colour is faint (alpha 38).
    pub fn effects(&mut self, pos: DVec3, effects: &Effects, setting: Setting) {
        self.effects_within(pos, 0.3, 1.8, effects, setting);
    }

    /// [`Self::effects`] for an entity `half_width` wide each way and
    /// `height` tall (`getRandomX(0.5)`, `getRandomY()`, `getRandomZ(0.5)`).
    pub fn effects_within(&mut self, pos: DVec3, half_width: f64, height: f64, effects: &Effects, setting: Setting) {
        let count = effects.with_particles().count() as u32;
        let bound = if effects.has(crate::simulation::effects::Effect::Invisibility) { 15 } else { 4 };
        let odds = bound * if effects.all_ambient() { 5 } else { 1 };
        if count == 0 || self.rng.next_int(odds) != 0 {
            return;
        }
        let pick = effects.with_particles().nth(self.rng.next_int(count) as usize).expect("index below count");
        let mut within = random_vec(&mut self.rng) * 2.0 - DVec3::ONE;
        within *= DVec3::new(half_width, height / 2.0, half_width);
        let at = pos + DVec3::Y * (height / 2.0) + within;
        // v1.14 Track 8: the effects that name a particle of their own
        // (`MobEffect`'s `ParticleOptions` constructor).
        use crate::item::Item;
        use crate::simulation::effects::Effect;
        let kind = match pick.effect {
            Effect::Freezing => Kind::Freezing,
            Effect::Infested => Kind::Infested,
            Effect::WindCharged => Kind::SmallGust,
            Effect::RaidOmen => Kind::RaidOmen,
            Effect::TrialOmen => Kind::TrialOmen,
            Effect::Oozing | Effect::Weaving => {
                let item =
                    if pick.effect == Effect::Oozing { Item::SLIME_BALL } else { Item::from_block(Block::COBWEB) };
                if self.accept(setting, false, false) {
                    self.fling(at, item);
                }
                return;
            }
            _ => Kind::Effect,
        };
        let mut b = Burst::one(kind, at, DVec3::ONE);
        if kind == Kind::Effect {
            b.color = Some(pick.particle_colour().map(|c| c as f32 / 255.0));
        }
        self.burst(b, setting);
    }

    /// Ambient mob/projectile visuals are sampled client-side, without
    /// modifying authoritative AI RNG state or creating headless particles.
    /// v0.16 Track F: `ConduitBlockEntity.animationTick` for each active
    /// conduit near a view: a mote flies in from each frame block one tick
    /// in 50, and one leaves the hunted mob's eyes every tick.
    pub fn conduits(&mut self, world: &World, entities: &Entities, centers: &[DVec3], setting: Setting) {
        if setting == Setting::Minimal {
            return;
        }
        let near = |pos: DVec3| centers.iter().any(|&center| pos.distance_squared(center) <= 32.0 * 32.0);
        let mut emit = Vec::new();
        for (pos, c) in world.loaded_conduits() {
            let centre = pos.as_dvec3() + DVec3::splat(0.5);
            if !c.active || !near(centre) {
                continue;
            }
            let wave = ((c.tick_count as f32 + 35.0) * 0.1).sin() / 2.0 + 0.5;
            let hh = f64::from((wave * wave + wave) * 0.3);
            let end = centre + DVec3::new(0.0, 1.0 + hh, 0.0);
            for block in &c.frame {
                if self.rng.next_f32() * 50.0 < 1.0 {
                    let d = (*block - pos).as_dvec3();
                    let v = DVec3::new(
                        -0.5 + f64::from(self.rng.next_f32()) + d.x,
                        -2.0 + f64::from(self.rng.next_f32()) + d.y,
                        -0.5 + f64::from(self.rng.next_f32()) + d.z,
                    );
                    emit.push((end, v));
                }
            }
            if let Some(m) = c.target.and_then(|uid| entities.mobs.iter().find(|m| m.uid == uid && m.alive())) {
                let shape = m.shape();
                let eye = m.pos + DVec3::Y * (shape.height * 0.85);
                let (w, h) = (shape.half_width * 2.0, shape.height);
                let v = DVec3::new(
                    (-0.5 + f64::from(self.rng.next_f32())) * (3.0 + w),
                    -1.0 + f64::from(self.rng.next_f32()) * h,
                    (-0.5 + f64::from(self.rng.next_f32())) * (3.0 + w),
                );
                emit.push((eye, v));
            }
        }
        for (pos, velocity) in emit {
            let mut b = Burst::new(Kind::Nautilus, pos, 1);
            b.velocity = velocity;
            self.burst(b, setting);
        }
    }

    pub fn entities(&mut self, world: &World, entities: &Entities, centers: &[DVec3], setting: Setting) {
        let near = |pos: DVec3| centers.iter().any(|&center| pos.distance_squared(center) <= 32.0 * 32.0);
        self.bodies(world, entities, centers, setting);
        for mob in &entities.mobs {
            if !near(mob.pos) || !mob.alive() {
                continue;
            }
            // v1.9 Track 3: `LivingEntity.tickEffects` on every living
            // entity, which the Freezing effect's particle needs on mobs.
            if mob.effects.with_particles().next().is_some() {
                let shape = mob.shape();
                self.effects_within(mob.pos, shape.half_width, shape.height, &mob.effects, setting);
            }
            if matches!(mob.kind, MobKind::Enderman | MobKind::Endermite) {
                // `aiStep`: two portal particles a tick at `getRandomX(0.5)`,
                // `getRandomY()` (the enderman's 0.25 lower) and `getRandomZ(0.5)`.
                let shape = mob.shape();
                let width = shape.half_width * 2.0;
                let drop = if mob.kind == MobKind::Enderman { 0.25 } else { 0.0 };
                for _ in 0..2 {
                    let pos = mob.pos
                        + DVec3::new(
                            (self.rng.next_f32() as f64 - 0.5) * width,
                            self.rng.next_f32() as f64 * shape.height - drop,
                            (self.rng.next_f32() as f64 - 0.5) * width,
                        );
                    let mut b = Burst::new(Kind::Portal, pos, 1);
                    b.velocity = DVec3::new(
                        self.rng.range(-1.0, 1.0) as f64,
                        -self.rng.next_f32() as f64,
                        self.rng.range(-1.0, 1.0) as f64,
                    );
                    self.burst(b, setting);
                }
            } else if let Some(shake) = mob.wolf_shake().filter(|s| *s > 0.4) {
                // R16b: `Wolf.tick`'s `SPLASH` as it shakes: `sin((shake -
                // 0.4) × π) × 7` drops, 0.8 up, within its width, moving with it.
                let count = (((shake - 0.4) * std::f32::consts::PI).sin() * 7.0) as i32;
                let width = mob.shape().half_width * 2.0;
                let movement = mob.vel / crate::knockback::TICK_RATE;
                for _ in 0..count {
                    let xo = (self.rng.next_f32() * 2.0 - 1.0) as f64 * width * 0.5;
                    let zo = (self.rng.next_f32() * 2.0 - 1.0) as f64 * width * 0.5;
                    let mut b = Burst::new(Kind::Splash, mob.pos + DVec3::new(xo, 0.8, zo), 1);
                    b.velocity = movement;
                    self.burst(b, setting);
                }
            } else if mob.kind == MobKind::Blaze {
                let mut b = Burst::new(Kind::LargeSmoke, mob.pos + DVec3::Y * mob.shape().height * 0.5, 2);
                b.spread = DVec3::new(0.3, mob.shape().height * 0.5, 0.3);
                self.burst(b, setting);
            }
        }
        // v0.17 Track D1: a lit furnace cart smokes one tick in four
        // (`MinecartFurnace.tick`, `LARGE_SMOKE` 0.8 above its feet); a
        // primed TNT cart smokes every tick (`MinecartTNT.tick`, 0.5 above).
        for cart in &entities.minecarts {
            if !near(cart.pos) {
                continue;
            }
            if cart.has_fuel() && self.rng.next_int(4) == 0 {
                self.burst(Burst::new(Kind::LargeSmoke, cart.pos + DVec3::Y * 0.8, 1), setting);
            } else if cart.kind == crate::entity::minecart::CartKind::Tnt && cart.fuse.is_some_and(|f| f > 0) {
                self.burst(Burst::new(Kind::Smoke, cart.pos + DVec3::Y * 0.5, 1), setting);
            }
        }
        for eye in &entities.eyes {
            if !near(eye.pos) {
                continue;
            }
            let velocity = eye.pos - eye.previous_pos;
            let water = world.get_block(eye.pos.floor().as_ivec3()).is_some_and(Block::holds_water);
            let mut b = Burst::new(
                if water { Kind::Bubble } else { Kind::Portal },
                eye.pos - velocity * 0.25,
                if water { 4 } else { 1 },
            );
            if !water {
                b.pos.y -= 0.5;
                b.spread = DVec3::new(0.3, 0.0, 0.3);
            }
            b.velocity = velocity;
            self.burst(b, setting);
        }
        let fight = entities.fight.iter().flat_map(|f| f.clouds.iter());
        {
            for cloud in fight.chain(entities.wild_dragons.clouds.iter()) {
                if !near(cloud.pos) {
                    continue;
                }
                let count = (std::f32::consts::PI * cloud.radius * cloud.radius).ceil() as usize;
                for _ in 0..count.min(256) {
                    let angle = self.rng.next_f32() as f64 * std::f64::consts::TAU;
                    let radius = (self.rng.next_f32() as f64).sqrt() * cloud.radius as f64;
                    let pos = cloud.pos + DVec3::new(angle.cos() * radius, 0.0, angle.sin() * radius);
                    let mut b = Burst::new(Kind::DragonBreath, pos, 1);
                    b.important = true;
                    b.velocity =
                        DVec3::new(self.rng.range(-0.075, 0.075) as f64, 0.01, self.rng.range(-0.075, 0.075) as f64);
                    self.burst(b, setting);
                }
            }
        }
    }
}

/// `ClientLevel.tickWeatherEffects`: the heightmap selects the cell.
/// Within it a splash hits the higher of the fluid and the collision
/// shape at its sampled point, e.g. the water above a bottom slab.
fn rain_impact_y(world: &World, cell: IVec3, block: Block, x: f64, z: f64) -> f64 {
    use crate::player::fluid;
    let fluid = fluid::fluid_at(block).map_or(0.0, |f| fluid::height(world, cell, f));
    let mut top = f64::from(cell.y) + f64::from(fluid);
    crate::physics::cell_boxes(world, cell, |lo, hi| {
        if lo.x <= x && x < hi.x && lo.z <= z && z < hi.z {
            top = top.max(hi.y);
        }
    });
    top
}

/// v1.9 Track 2: `AmbientIceBlockSoundsPlayer.shouldPlayAmbientIceSound`:
/// a water block below, air above, and every cell of
/// `BlockPos.horizontalRays(pos, 8)` (1 to 8 blocks north, south, west and
/// east) in `#triggers_ambient_ice_block_sounds`.
fn ice_ambient_spot(world: &World, cell: IVec3) -> bool {
    let below = world.get_block(cell - IVec3::Y);
    if !below.is_some_and(|b| b.is_water() && !crate::world::bubble::is_column(b))
        || world.get_block(cell + IVec3::Y) != Some(Block::AIR)
    {
        return false;
    }
    [IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X].into_iter().all(|d| {
        (1..=8).all(|k| world.get_block(cell + d * k).is_some_and(crate::world::ice_blocks::triggers_ice_sounds))
    })
}

/// v1.0 gap track 6d: for a free-hanging pointed dripstone tip (pointing
/// down, a tip, not waterlogged: `isFreeHangingStalactite`), the fluid
/// above the block it hangs from (`getFluidAboveStalactite`: up the run of
/// downward dripstone, at most 11 blocks): whether it is lava and whether
/// it is a source (`canFillCauldron`; mud counts as a water source outside
/// the Nether), or `None` with no fluid there. `None` outright for anything
/// but such a tip.
fn dripstone_drip(world: &World, cell: IVec3, block: Block) -> Option<Option<(bool, bool)>> {
    use crate::world::overworld_blocks::{self as ob, Thickness};
    if !matches!(ob::dripstone_of(block.canonical()), Some((true, Thickness::Tip))) || block.is_waterlogged() {
        return None;
    }
    let mut root = cell + IVec3::Y;
    for _ in 0..11 {
        match world.get_block(root) {
            Some(b) if matches!(ob::dripstone_of(b.canonical()), Some((true, _))) => root += IVec3::Y,
            _ => break,
        }
    }
    let above = world.get_block(root + IVec3::Y)?;
    let evaporates = world.generator.dimension.water_evaporates();
    Some(if above.is_lava() {
        Some((true, above == Block::LAVA))
    } else if crate::world::waterlog::holds_source(above) || (above == ob::MUD && !evaporates) {
        Some((false, true))
    } else if above.holds_water() {
        Some((false, false))
    } else {
        None
    })
}

/// `AmbientDesertBlockSoundsPlayer.shouldPlayAmbientSandSound`: all four
/// columns eight blocks away carry open sand (Java's
/// `matchingBlocksFound++ >= 3` passes on the fourth), at their
/// `WORLD_SURFACE` within five blocks of this one's height (searching ten
/// down from six up when their surface is farther).
fn sand_sound_spot(world: &World, cell: IVec3) -> bool {
    let sand = |b: Option<Block>| matches!(b, Some(Block::SAND | Block::RED_SAND));
    let mut found = 0;
    for (checked, side) in [IVec3::NEG_Z, IVec3::X, IVec3::Z, IVec3::NEG_X].into_iter().enumerate() {
        let p = cell + side * 8;
        // R16b: Java's `WORLD_SURFACE` (the highest non-air block), which
        // `columnContainsTriggeringBlock` reads, not the light heightmap.
        let column = match world.world_surface_height(p.x, p.z) {
            Some(surface) if (surface - p.y).abs() <= 5 => {
                world.get_block(IVec3::new(p.x, surface + 1, p.z)) == Some(Block::AIR)
                    && sand(world.get_block(IVec3::new(p.x, surface, p.z)))
            }
            _ => {
                let mut above = world.get_block(p + IVec3::Y * 6);
                (0..10).any(|i| {
                    let here = world.get_block(p + IVec3::Y * (5 - i));
                    let hit = above == Some(Block::AIR) && sand(here);
                    above = here;
                    hit
                })
            }
        };
        if column {
            found += 1;
            if found > 3 {
                return true;
            }
        }
        if 4 - (checked + 1) + found < 3 {
            return false;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    fn world() -> World {
        let mut w =
            World::new_headless(std::sync::Arc::new(crate::world::terrain::Generator::new(42)), Default::default(), 2);
        // A guard against a world that never loads, not a timing check: the
        // Windows CI runner, with every test thread busy, can need far more
        // than 10 seconds for the first chunks.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(120);
        loop {
            w.update(DVec3::new(0.5, 150.0, 0.5));
            if w.loaded_chunks() > 0 && w.pending_jobs() == 0 {
                return w;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn dimension_particles_keep_dripstone_fluids_and_the_biomes_own_particles() {
        use crate::world::{
            custom_dimension::Visuals,
            overworld_blocks::{self as ob, Thickness},
            terrain::{Generation, Generator},
        };
        let d = Visuals::test_level(serde_json::json!({"attributes":{
            "visual/ambient_particles":[{"particle":{"type":"flame"},"probability":1.0}],
            "visual/default_dripstone_particle":{"type":"white_ash"}
        }}));
        let generator = Generator::with_generation(42, d, Generation::LATEST);
        let mut w = World::new_headless(std::sync::Arc::new(generator), Default::default(), 2);
        w.load_test_column(IVec2::ZERO, 64);
        let mut system = System::new(11);
        let tip = IVec3::new(16, 150, 16);
        for x in 0..8 {
            for z in 0..8 {
                for y in 30..46 {
                    w.biome_edits.set(IVec3::new(x, y, z), "basalt_deltas");
                }
            }
        }
        system.animate_blocks(&w, tip.as_dvec3(), Setting::All);
        assert!(system.pool.iter().any(|p| p.style == Kind::Flame));
        assert!(system.pool.iter().any(|p| p.style == Kind::WhiteAsh));
        let hanging = ob::pointed_dripstone(true, Thickness::Tip);
        assert!(w.set_block(tip + IVec3::Y, Block::STONE));
        assert!(w.set_block(tip, hanging));
        assert_eq!(w.get_block(tip), Some(hanging));
        for (above, expected) in
            [(Block::AIR, Kind::WhiteAsh), (Block::WATER, Kind::WaterDrip), (Block::LAVA, Kind::LavaDrip)]
        {
            w.set_block(tip + IVec3::Y * 2, above);
            system.clear();
            for _ in 0..1000 {
                system.animate_block(&w, tip, Setting::All);
            }
            assert!(system.pool.iter().any(|p| p.style == expected), "above={above:?}, expected={expected:?}");
            assert!(system.pool.iter().all(|p| p.style == expected));
        }
    }

    /// v1.0 gap track 6d: a hanging dripstone tip under water drips blue
    /// drops 12% of its ticks from its offset tip, 4/16 up the cell; under
    /// lava, lava drops; with nothing above, only 2% drip (water outside
    /// the Nether); a tip pointing up never drips.
    #[test]
    fn hanging_dripstone_drips_from_its_offset_tip() {
        use crate::world::overworld_blocks::{self as ob, Thickness};
        let tip = IVec3::new(3, 150, 7);
        let drips = |above: Block, tip_block: Block| {
            let mut w = world();
            w.set_block(tip + IVec3::Y * 3, above);
            w.set_block(tip + IVec3::Y * 2, Block::STONE);
            w.set_block(tip + IVec3::Y, ob::pointed_dripstone(true, Thickness::Frustum));
            w.set_block(tip, tip_block);
            let mut system = System::new(11);
            let mut out = Vec::new();
            for _ in 0..2000 {
                system.animate_block(&w, tip, Setting::All);
                out.extend(system.pool.iter().map(|p| (p.style, p.pos)));
                system.clear();
            }
            out
        };
        let hanging = ob::pointed_dripstone(true, Thickness::Tip);
        let offset = crate::world::offset::offset_of(crate::world::offset::Kind::XzSpeleothem, tip.x, tip.z);
        let water = drips(Block::WATER, hanging);
        assert!((180..300).contains(&water.len()), "{}", water.len());
        for (style, pos) in &water {
            assert_eq!(*style, Kind::WaterDrip);
            let want = tip.as_dvec3() + DVec3::new(0.5 + offset.x, 0.25, 0.5 + offset.z);
            assert!((*pos - want).length() < 1e-9, "{pos} {want}");
        }
        let lava = drips(Block::LAVA, hanging);
        assert!(!lava.is_empty() && lava.iter().all(|(s, _)| *s == Kind::LavaDrip));
        let dry = drips(Block::AIR, hanging);
        assert!((15..70).contains(&dry.len()) && dry.iter().all(|(s, _)| *s == Kind::WaterDrip), "{}", dry.len());
        assert!(drips(Block::WATER, ob::pointed_dripstone(false, Thickness::Tip)).is_empty());
    }

    /// `AmbientLeavesBlockSoundPlayer`: three leaves of the same block
    /// (`is(block)`), whatever their state, and a log beside them.
    #[test]
    fn poplar_leaves_rustle_among_leaves_of_any_state() {
        use crate::world::growth_states::{Leaf, with_leaf};
        let mut w = world();
        let cell = IVec3::new(0, 150, 0);
        let named = |id: &str| crate::java_registry::block(id, "").unwrap();
        let leaves = named("red_poplar_leaves");
        let mut heard = |others: [Block; 3]| {
            w.set_block(cell, leaves);
            w.set_block(cell + IVec3::NEG_Z, named("poplar_log"));
            for (side, b) in [IVec3::X, IVec3::Z, IVec3::NEG_X].into_iter().zip(others) {
                w.set_block(cell + side, b);
            }
            let mut system = System::new(5);
            for _ in 0..3000 {
                system.animate_block(&w, cell, Setting::All);
                system.clear();
            }
            system.block_sounds.iter().filter(|s| s.cue == crate::event_cues::Cue::PoplarLeavesAmbient).count()
        };
        assert!(heard([leaves; 3]) > 0);
        assert_eq!(heard([leaves, leaves, named("yellow_poplar_leaves")]), 0);
        let mixed = [with_leaf(leaves, Leaf::Persistent), with_leaf(leaves, Leaf::CutOff).with_water(true), leaves];
        assert!(heard(mixed) > 0);
    }

    /// v1.14 Track 15: a Nether biome's particles fill the air of an
    /// Overworld made of it (`visual/ambient_particles` is the biome's), and
    /// no other biome's Overworld.
    #[test]
    fn a_nether_biomes_air_comes_to_the_overworld() {
        use crate::world::biome::Biome;
        use crate::world::terrain::{Dimension, Generation, Generator};
        use crate::world::world_type::{BiomeName, WorldKind, WorldOptions};
        let air = |biome: Biome| {
            let options = WorldOptions::new(WorldKind::SingleBiome(BiomeName::from(biome)));
            let generator =
                Generator::with_options(42, Dimension::Overworld, Generation::LATEST, std::sync::Arc::new(options));
            let mut w = World::new_headless(std::sync::Arc::new(generator), Default::default(), 2);
            w.load_test_column(glam::IVec2::ZERO, 64);
            let mut system = System::new(7);
            for _ in 0..20 {
                system.animate_blocks(&w, DVec3::new(16.0, 100.0, 16.0), Setting::All);
            }
            system.pool.iter().map(|p| format!("{:?}", p.style)).collect::<std::collections::BTreeSet<_>>()
        };
        assert_eq!(air(Biome::WarpedForest), ["WarpedSpore".to_string()].into());
        assert_eq!(air(Biome::BasaltDeltas), ["WhiteAsh".to_string()].into());
        for biome in [Biome::NetherWastes, Biome::TheEnd, Biome::TheVoid, Biome::Plains] {
            assert_eq!(air(biome), [].into(), "{biome:?}");
        }
    }

    #[test]
    fn torches_emit_flame_and_smoke_and_minimal_filters_them() {
        let mut w = world();
        let cell = IVec3::new(0, 150, 0);
        w.set_block(cell - IVec3::Y, Block::STONE);
        w.set_block(cell, Block::TORCH);
        let mut system = System::new(1);
        system.animate_block(&w, cell, Setting::All);
        assert_eq!(system.pool.iter().count(), 2);
        assert!(system.pool.iter().any(|p| p.style == Kind::Flame));
        assert!(system.pool.iter().any(|p| p.style == Kind::Smoke));
        system.clear();
        system.animate_block(&w, cell, Setting::Minimal);
        assert_eq!(system.pool.iter().count(), 0);
    }

    #[test]
    fn bubble_column_ambience_rolls_once_per_cell_even_on_minimal() {
        use crate::event_cues::Cue;
        use crate::world::{bubble, terrain::Generator};
        let mut w = World::new_headless(std::sync::Arc::new(Generator::new(42)), Default::default(), 2);
        w.load_test_column(IVec2::ZERO, 64);
        let cell = IVec3::new(4, 83, 3);
        for (block, cue, setting) in [
            (bubble::DOWN, Cue::BubbleColumnWhirlpoolAmbient, Setting::All),
            (bubble::UP, Cue::BubbleColumnUpwardsAmbient, Setting::Minimal),
        ] {
            w.set_block(cell, block);
            let mut system = System::new(17);
            // The separate ambient pass must not roll again for the same cell.
            let before = system.rng.clone().next_u64();
            system.animate_sounds(&w, cell, block);
            assert_eq!(system.rng.clone().next_u64(), before);
            let mut heard = 0;
            for _ in 0..20_000 {
                system.animate_block(&w, cell, setting);
                assert!(system.block_sounds.len() <= 1);
                if let Some(sound) = system.block_sounds.pop() {
                    assert_eq!((sound.cue, sound.pos, sound.at_listener), (cue, cell.as_dvec3(), false));
                    assert!((0.2..=0.4).contains(&sound.volume));
                    assert!((0.9..=1.05).contains(&sound.pitch));
                    heard += 1;
                }
            }
            assert!((60..=140).contains(&heard), "{cue:?}: {heard} plays, expected about 100");
        }
    }

    #[test]
    fn water_entry_queues_bubbles_and_splashes_but_lava_does_not() {
        let mut w = world();
        let cell = IVec3::new(0, 150, 0);
        w.set_block(cell - IVec3::Y, Block::STONE);
        w.set_block(cell, Block::WATER);
        let player = crate::player::Player::new(cell.as_dvec3() + DVec3::new(0.5, 0.0, 0.5));
        super::super::water_entry(&player, player.pos - DVec3::X, &mut w);
        let events: Vec<_> = w.particles.drain().collect();
        assert_eq!(
            events
                .iter()
                .filter(|r| matches!(
                    r,
                    super::super::Request::Burst(Burst { kind: Kind::Bubble | Kind::Splash, count: 13, .. })
                ))
                .count(),
            2
        );
        // v1.12 Track 7: at 26.4's surface, 8/9 up the source.
        let surface = f64::from(cell.y) + f64::from(8.0f32 / 9.0);
        assert!(events.iter().all(|r| matches!(r, super::super::Request::Burst(b) if b.pos.y == surface)));
        w.set_block(cell, Block::LAVA);
        w.particles.drain().for_each(drop);
        super::super::water_entry(&player, player.pos - DVec3::X, &mut w);
        assert_eq!(w.particles.drain().count(), 0);
    }

    #[test]
    fn fire_on_stone_emits_three_large_smokes_and_a_log_face_emits_two() {
        let mut w = world();
        let cell = IVec3::new(2, 150, 2);
        w.set_block(cell - IVec3::Y, Block::STONE);
        w.set_block(cell, Block::fire(0));
        let mut system = System::new(3);
        system.animate_block(&w, cell, Setting::All);
        assert_eq!(system.pool.iter().filter(|p| p.style == Kind::LargeSmoke).count(), 3);
        system.clear();
        for y in -1..=1 {
            for z in -1..=1 {
                for x in -1..=1 {
                    w.set_block(cell + IVec3::new(x, y, z), Block::AIR);
                }
            }
        }
        w.set_block(cell + IVec3::NEG_X, Block::LOG);
        w.set_block(cell, Block::fire(0));
        system.animate_block(&w, cell, Setting::All);
        assert_eq!(system.pool.iter().filter(|p| p.style == Kind::LargeSmoke).count(), 2);
    }

    #[test]
    fn fire_keeps_smoking_on_a_retracting_downward_piston() {
        use crate::world::redstone_blocks as r;

        let mut w = world();
        let base = IVec3::new(2, 150, 2);
        let down = 5;
        w.set_block(base, r::piston(down, false, false));
        w.set_block(base + IVec3::X, r::REDSTONE_BLOCK);
        for _ in 0..4 {
            w.tick_redstone();
        }
        assert_eq!(w.get_block(base), Some(r::piston(down, false, true)));
        let fire = base + IVec3::Y;
        assert!(w.ignite(fire));
        let mut particles = System::new(3);
        for moving in [false, true] {
            if moving {
                w.set_block(base + IVec3::X, Block::AIR);
                w.tick_redstone();
                assert_eq!(w.get_block(base), Some(r::MOVING));
            }
            particles.clear();
            particles.animate_block(&w, fire, Setting::All);
            assert_eq!(particles.pool.iter().filter(|p| p.style == Kind::LargeSmoke).count(), 3);
        }
    }

    #[test]
    fn an_exposed_end_gateway_emits_one_portal_particle_per_face() {
        let mut w = world();
        let cell = IVec3::new(4, 150, 4);
        for y in -1..=1 {
            for z in -1..=1 {
                for x in -1..=1 {
                    w.set_block(cell + IVec3::new(x, y, z), Block::AIR);
                }
            }
        }
        w.set_block(cell, Block::END_GATEWAY);
        let mut system = System::new(4);
        system.animate_block(&w, cell, Setting::All);
        assert_eq!(system.pool.iter().filter(|p| p.style == Kind::Portal).count(), 6);
        system.clear();
        system.animate_block(&w, cell, Setting::Minimal);
        assert_eq!(system.pool.iter().count(), 0);
    }

    #[test]
    fn enchanting_tables_send_glyphs_toward_bookshelves() {
        let mut w = world();
        let cell = IVec3::new(8, 150, 8);
        w.set_block(cell, Block::ENCHANTING_TABLE);
        for y in 0..=1 {
            for z in -2..=2i32 {
                for x in -2..=2i32 {
                    if x.abs() == 2 || z.abs() == 2 {
                        w.set_block(cell + IVec3::new(x, y, z), Block::BOOKSHELF);
                    }
                }
            }
        }
        let mut system = System::new(7);
        let mut glyphs = 0;
        for _ in 0..16 {
            system.animate_block(&w, cell, Setting::All);
            glyphs += system.pool.iter().filter(|p| p.style == Kind::Glyph).count();
            if glyphs > 0 {
                let glyph = system.pool.iter().find(|p| p.style == Kind::Glyph).unwrap();
                assert_eq!(glyph.motion, super::super::Motion::Glyph);
                break;
            }
            system.clear();
        }
        assert!(glyphs > 0);
        system.clear();
        for _ in 0..8 {
            system.animate_block(&w, cell, Setting::Minimal);
        }
        assert_eq!(system.pool.iter().count(), 0);
    }

    #[test]
    fn rain_impacts_the_water_over_a_slab_and_the_leaves_over_water() {
        use crate::world::redstone_order::flags::STRICT;
        let mut w = crate::world::lighting::flat_test_world([IVec2::ZERO], 63);
        let cell = IVec3::new(8, 64, 8);
        let water = f64::from(8.0_f32 / 9.0);
        for (block, top) in [
            (Block::STONE_SLAB, 0.5),
            (Block::STONE_SLAB.with_water(true), water),
            (Block::LEAVES.with_water(true), 1.0),
            (Block::LIGHT.with_water(true), water),
            (Block::flowing_water(2), f64::from(6.0_f32 / 9.0)),
        ] {
            assert!(w.edit_exact_flags(cell, block, STRICT));
            assert_eq!(w.weather_surface(8, 8), Some(64), "{block:?}");
            assert_eq!(rain_impact_y(&w, cell, block, 8.5, 8.5), 64.0 + top, "{block:?}");
        }
        let honey = Block::HONEY_BLOCK;
        assert!(w.edit_exact_flags(cell, honey, STRICT));
        assert_eq!(rain_impact_y(&w, cell, honey, 8.5, 8.5), 64.0 + 15.0 / 16.0);
        assert_eq!(rain_impact_y(&w, cell, honey, 8.01, 8.5), 64.0, "beside the inset shape");
    }

    #[test]
    fn effect_swirls_use_the_potion_colour_and_minimal_rain_is_silent() {
        let mut system = System::new(5);
        let mut effects = Effects::default();
        effects.add(crate::simulation::effects::Effect::Speed, 0, 200);
        let colour = crate::simulation::effects::Effect::Speed.colour();
        let mut matched = false;
        for _ in 0..48 {
            system.clear();
            system.effects(DVec3::Y * 80.0, &effects, Setting::All);
            if let Some(p) = system.pool.iter().next() {
                assert_eq!(p.style, Kind::Effect);
                assert!((p.color[0] - colour[0] as f32 / 255.0).abs() < 1e-5);
                assert!((p.color[2] - colour[2] as f32 / 255.0).abs() < 1e-5);
                matched = true;
                break;
            }
        }
        assert!(matched);
        system.clear();
        let w = world();
        system.rain(&w, DVec3::new(0.5, 80.0, 0.5), 1.0, Setting::Minimal, true);
        assert_eq!(system.pool.iter().count(), 0);
        system.rain(&w, DVec3::new(0.5, 80.0, 0.5), 0.0, Setting::All, true);
        assert_eq!(system.pool.iter().count(), 0);
    }

    #[test]
    fn effect_swirls_follow_java_odds_and_take_one_effect_colour() {
        use crate::simulation::effects::Effect;
        let mut system = System::new(9);
        let mut effects = Effects::default();
        effects.add(Effect::Speed, 0, 20_000);
        effects.add(Effect::Poison, 0, 20_000);
        let is =
            |rgb: [f32; 3], e: Effect| rgb.iter().zip(e.colour()).all(|(a, c)| (a - c as f32 / 255.0).abs() < 1e-5);
        let (mut swirls, mut speed, mut poison) = (0, 0, 0);
        for _ in 0..4000 {
            system.clear();
            system.effects(DVec3::Y * 80.0, &effects, Setting::All);
            if let Some(p) = system.pool.iter().next() {
                swirls += 1;
                // One effect's colour, never a blend of the two.
                let rgb = [p.color[0], p.color[1], p.color[2]];
                if is(rgb, Effect::Speed) {
                    speed += 1;
                } else if is(rgb, Effect::Poison) {
                    poison += 1;
                } else {
                    panic!("blended swirl colour {rgb:?}");
                }
            }
        }
        // Java: nextInt(4) == 0, so about 1,000 of 4,000 ticks.
        assert!((850..1150).contains(&swirls), "{swirls} swirls in 4000 ticks");
        assert!(speed > 350 && poison > 350, "speed {speed}, poison {poison}");
        effects.add(Effect::Invisibility, 0, 20_000);
        let mut hidden = 0;
        for _ in 0..4000 {
            system.clear();
            system.effects(DVec3::Y * 80.0, &effects, Setting::All);
            hidden += system.pool.iter().count();
        }
        // Invisible: nextInt(15) == 0, about 267.
        assert!((200..340).contains(&hidden), "{hidden} swirls while invisible");
    }

    /// `LivingEntity.tickEffects`: no swirls from an effect whose particles
    /// are hidden; when every visible effect is ambient, `nextInt(4 * 5)`
    /// and the faint ambient colour (alpha 38).
    #[test]
    fn hidden_and_ambient_effects_follow_java_swirls() {
        use crate::simulation::effects::{AMBIENT_PARTICLE_ALPHA, Active, Effect};
        let mut system = System::new(11);
        let mut effects = Effects::default();
        effects.add_instance(Active::new(Effect::Speed, 0, 20_000).with_flags(false, false, true));
        for _ in 0..2000 {
            system.effects(DVec3::Y * 80.0, &effects, Setting::All);
        }
        assert_eq!(system.pool.iter().count(), 0, "hidden particles never swirl");
        effects.add_instance(Active::new(Effect::Haste, 0, 20_000).with_flags(true, true, true));
        let mut swirls = 0;
        for _ in 0..8000 {
            system.clear();
            system.effects(DVec3::Y * 80.0, &effects, Setting::All);
            if let Some(p) = system.pool.iter().next() {
                swirls += 1;
                assert!((p.color[3] - f32::from(AMBIENT_PARTICLE_ALPHA) / 255.0).abs() < 1e-6);
                let haste = Effect::Haste.colour();
                assert!((p.color[0] - f32::from(haste[0]) / 255.0).abs() < 1e-6, "only the visible effect swirls");
            }
        }
        // 1 in 20: about 400 of 8000.
        assert!((320..480).contains(&swirls), "{swirls} ambient swirls in 8000 ticks");
    }

    /// v1.10 Track 5: a free-hanging icicle tip drips snow (`falling_dust`
    /// of snow, white) 2% of its ticks from its centre 4/16 up; it falls
    /// spinning at no more than 0.14 a tick. A tip pointing up, a thicker
    /// part or a waterlogged tip never drips.
    #[test]
    fn hanging_icicle_tips_drip_snow() {
        use crate::world::ice_blocks::icicle;
        use crate::world::overworld_blocks::Thickness;
        let tip = IVec3::new(3, 150, 7);
        let drips = |b: Block| {
            let mut w = world();
            w.set_block(tip + IVec3::Y, Block::STONE);
            w.set_block(tip, b);
            let mut system = System::new(11);
            let mut out = Vec::new();
            for _ in 0..5000 {
                system.animate_block(&w, tip, Setting::All);
                out.extend(system.pool.iter().map(|p| (p.style, p.pos, p.color, p.lifetime, p.size)));
                system.clear();
            }
            out
        };
        let snow = drips(icicle(true, Thickness::Tip, false, false));
        assert!((60..140).contains(&snow.len()), "{}", snow.len());
        for (style, pos, color, lifetime, size) in &snow {
            assert_eq!(*style, Kind::FallingDust);
            assert!((*pos - (tip.as_dvec3() + DVec3::new(0.5, 0.25, 0.5))).length() < 1e-9, "{pos}");
            assert_eq!(*color, [1.0; 4]);
            assert!((28..=144).contains(lifetime), "{lifetime}");
            assert!((0.0675..=0.135).contains(size), "{size}");
        }
        assert!(drips(icicle(false, Thickness::Tip, false, false)).is_empty());
        assert!(drips(icicle(true, Thickness::Frustum, false, false)).is_empty());
        // Under water there is only the water's own specks
        // (`WaterFluid.Source.animateTick`).
        let wet = drips(icicle(true, Thickness::Tip, false, true));
        assert!(wet.iter().all(|(style, ..)| *style == Kind::Underwater), "{wet:?}");
        // It falls from rest, faster each tick, to at most 0.14.
        let w = world();
        let mut system = System::new(3);
        let p = system.make(Kind::FallingDust, DVec3::new(0.5, 250.25, 0.5), DVec3::new(1.0, 1.0, 1.0));
        assert_eq!(p.velocity, DVec3::ZERO);
        system.pool.spawn(p);
        for _ in 0..20 {
            system.tick(&w, Setting::All);
        }
        let v = system.pool.iter().next().map(|p| p.velocity.y).unwrap();
        assert!((v + 0.06).abs() < 1e-6, "{v}");
    }

    /// v1.9 Track 3: Freezing shows Java 26.4's `freezing` particle on the
    /// player and on mobs: one of six frost sprites kept for life, a slow
    /// drift down (at most 0.14 a tick) and 10 or more ticks to live.
    #[test]
    fn the_freezing_effect_drops_frost_particles_on_players_and_mobs() {
        use crate::simulation::effects::Effect;
        let mut system = System::new(5);
        let mut effects = Effects::default();
        effects.add(Effect::Freezing, 0, 900);
        let mut frames = std::collections::BTreeSet::new();
        for _ in 0..400 {
            system.effects(DVec3::Y * 80.0, &effects, Setting::All);
        }
        assert!(system.pool.iter().count() > 50, "a 1-in-4 tick");
        for p in system.pool.iter() {
            assert_eq!(p.style, Kind::Freezing);
            let super::super::Texture::Frame(layer) = p.texture else { panic!("{:?}", p.texture) };
            assert!((240..246).contains(&layer), "{layer}");
            frames.insert(layer);
            assert!(p.lifetime >= 10 && p.color == [1.0; 4]);
            assert!(p.velocity.x.abs() <= 0.01 && p.velocity.y.abs() <= 0.0025);
            assert!((p.pos.y - 80.0).abs() <= 1.8 + 1e-9 && p.pos.x.abs() <= 0.3 + 1e-9);
        }
        assert_eq!(frames.len(), 6, "all six sprites");
        let w = world();
        for _ in 0..30 {
            system.tick(&w, Setting::All);
        }
        assert!(system.pool.iter().count() > 0);
        assert!(system.pool.iter().all(|p| p.velocity.y >= -0.14 && p.velocity.y < 0.0));
        // A mob shows it too, within its own box.
        let mut entities = Entities::new(1);
        let mut cow = crate::entity::Mob::new(MobKind::Cow, DVec3::new(0.5, 80.0, 0.5), 0.0);
        cow.effects.add(Effect::Freezing, 0, 900);
        entities.mobs.push(cow);
        system.clear();
        for _ in 0..400 {
            system.entities(&w, &entities, &[DVec3::new(0.5, 80.0, 0.5)], Setting::All);
        }
        assert!(system.pool.iter().any(|p| p.style == Kind::Freezing));
    }

    #[test]
    fn endermites_emit_two_portal_particles_within_their_box() {
        let w = world();
        let mut entities = Entities::new(1);
        let pos = DVec3::new(0.5, 80.0, 0.5);
        entities.mobs.push(crate::entity::Mob::new(MobKind::Endermite, pos, 0.0));
        let mut system = System::new(6);
        for _ in 0..50 {
            system.clear();
            system.entities(&w, &entities, &[pos], Setting::All);
            let portals: Vec<_> = system.pool.iter().filter(|p| p.style == Kind::Portal).collect();
            assert_eq!(portals.len(), usize::from(crate::entity::endermite::PORTAL_PARTICLES));
            // `getRandomX(0.5)`, `getRandomY()`: within the 0.4 x 0.3 box.
            for p in portals {
                let d = p.pos - pos;
                assert!(d.x.abs() <= 0.2 && d.z.abs() <= 0.2 && (0.0..=0.3).contains(&d.y), "{d}");
            }
        }
    }

    #[test]
    fn endermen_emit_two_portal_particles_near_a_camera() {
        let w = world();
        let mut entities = Entities::new(1);
        let pos = DVec3::new(0.5, 80.0, 0.5);
        entities.spawn(MobKind::Enderman, pos);
        let mut system = System::new(6);
        system.entities(&w, &entities, &[pos], Setting::All);
        assert_eq!(system.pool.iter().filter(|p| p.style == Kind::Portal).count(), 2);
        system.clear();
        system.entities(&w, &entities, &[pos + DVec3::X * 40.0], Setting::All);
        assert_eq!(system.pool.iter().count(), 0);
    }
}
