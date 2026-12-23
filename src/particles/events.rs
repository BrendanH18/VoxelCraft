//! v1.14 Track 8: Java's level events that only make particles
//! (`LevelEventHandler.levelEvent` in 26.4.1, `ParticleUtils`,
//! `TrialSpawner`, `VaultBlockEntity.Client`). The game says what happened
//! and where, in one small request; each client makes the particles itself,
//! so a guest needs no packet per particle.

use glam::{DVec3, IVec3};

use super::blocks::{SIDES, full_block, vault_flame};
use super::types::random_vec;
use super::{BlockOption, Burst, Detail, Kind, Request, Setting, System, Texture};
use crate::world::World;

/// The most pieces a smash throws up (Java's level event says 750).
const SMASH_LIMIT: u32 = 750;
/// Across, not up.
const FLAT: DVec3 = DVec3::new(1.0, 0.0, 1.0);

/// `BucketItem.emptyContents` where water evaporates: eight puffs anywhere in
/// `cell`, which don't move.
pub fn evaporation(cell: IVec3) -> Request {
    let mut b = Burst::new(Kind::LargeSmoke, cell.as_dvec3() + DVec3::splat(0.5), 8);
    b.spread = DVec3::splat(0.5);
    Request::Burst(b)
}

/// What happened at a block. The order is what LAN guests are sent, so
/// append only.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Event {
    /// 3002 with no axis: electric sparks over each face (lightning on
    /// copper).
    Sparks,
    /// 3002: `data` the axis (0 x, 1 y, 2 z): sparks along a lightning rod.
    SparksAlong,
    /// 3003, 3004, 3005: honeycomb on copper, an axe taking wax or rust off.
    WaxOn,
    WaxOff,
    Scrape,
    /// 3006: `data` Java's: the charge over 64, then the faces' bits; no
    /// charge is the charge running out.
    SculkCharge,
    /// 3007: a sculk shrieker's ten rings.
    Shriek,
    /// 3011, 3012 and 3021: a trial spawner's mob or item; `data` 1 when
    /// ominous.
    TrialSpawn,
    /// 3013 and 3019: `data` players found.
    TrialDetect,
    TrialDetectOminous,
    /// 3020.
    TrialOminous,
    /// 3014 and 3017: a reward out of a trial spawner or vault.
    TrialEject,
    /// 3015 and 3016: `data` 1 when ominous.
    VaultActivate,
    VaultDeactivate,
    /// 1501: lava turned to stone by water, or burning what it flows into.
    Extinguish,
    /// 1502.
    TorchBurnout,
    /// 1503.
    FrameFill,
    /// 2000: `data` the side (Java's `Direction` order) a dispenser faces.
    Dispense,
    /// 2010: a crafter's.
    Craft,
    /// 2004: a mob spawner made a mob.
    MobSpawn,
    /// 2006: a dragon's fireball bursting.
    DragonBreath,
    /// 2002 and 2007: a splash potion breaking, `data` its colour
    /// (0xRRGGBB).
    Splash,
    InstantSplash,
    /// 2009: a wet sponge drying out.
    SpongeDries,
    /// 2013: a mace's smash: `data` pieces of the block it lands on.
    Smash,
    /// `CampfireBlock.dowse`: `data` 1 for a signal fire.
    CampfireDowse,
    /// `AbstractCubeMob.tick`: a slime, magma cube or sulfur cube landing,
    /// `data` its width in hundredths of a block.
    SlimeLand,
    MagmaLand,
    GooLand,
    /// `EvokerFangs.tick`: the sparks as they bite.
    Fangs,
    /// Entity event 67: something drowning.
    Drown,
    /// 3018: a cobweb spun by Weaving.
    Cobweb,
    /// `Creaking.tearDown`: a creaking falling to bits.
    CreakingFalls,
    /// `LeverBlock.useWithoutItem`: a lever pulled on.
    LeverOn,
    /// `RedStoneOreBlock.interact`: redstone ore struck or used.
    OreTouched,
    /// `PotentSulfurBlockEntity`'s client tickers: a second of
    /// `noxious_gas_cloud` over the water, or of `geyser` through `data`
    /// blocks of it.
    GasCloud,
    Geyser,
    /// `/particle`'s one leaf: `data` a [`leaf_data`].
    Leaf,
    /// `sulfur_cube_goo`.
    Goo,
    /// `EyeblossomBlock.Type.spawnTransformParticle`: a wisp off a blossom
    /// that has opened (`data` 1) or closed.
    Eyeblossom,
    /// `OminousItemSpawner.addParticles`: one to three wisps flying in. A
    /// guest isn't sent the item, so the host says so four times a second.
    OminousItem,
    /// `ClientExplosionTracker.track`: what a blast throws out, `data`
    /// [`super::blast()`]'s.
    Blast,
}

/// [`Event::Leaf`]'s data: which leaf (cherry, pale oak, red, orange and
/// yellow poplar, then the tinted one) and the tint (0xRRGGBB).
pub fn leaf_data(which: u8, tint: u32) -> u32 {
    u32::from(which) << 24 | tint & 0xff_ffff
}

impl Event {
    pub const ALL: [Event; 42] = [
        Event::Sparks,
        Event::SparksAlong,
        Event::WaxOn,
        Event::WaxOff,
        Event::Scrape,
        Event::SculkCharge,
        Event::Shriek,
        Event::TrialSpawn,
        Event::TrialDetect,
        Event::TrialDetectOminous,
        Event::TrialOminous,
        Event::TrialEject,
        Event::VaultActivate,
        Event::VaultDeactivate,
        Event::Extinguish,
        Event::TorchBurnout,
        Event::FrameFill,
        Event::Dispense,
        Event::Craft,
        Event::MobSpawn,
        Event::DragonBreath,
        Event::Splash,
        Event::InstantSplash,
        Event::SpongeDries,
        Event::Smash,
        Event::CampfireDowse,
        Event::SlimeLand,
        Event::MagmaLand,
        Event::GooLand,
        Event::Fangs,
        Event::Drown,
        Event::Cobweb,
        Event::CreakingFalls,
        Event::LeverOn,
        Event::OreTouched,
        Event::GasCloud,
        Event::Geyser,
        Event::Leaf,
        Event::Goo,
        Event::Eyeblossom,
        Event::OminousItem,
        Event::Blast,
    ];

    /// How far off it is seen: 128 blocks where Java's particle types
    /// ignore the 32-block limit (`ParticleType(true)`).
    pub fn range(self) -> f64 {
        match self {
            Event::Sparks
            | Event::SparksAlong
            | Event::WaxOn
            | Event::WaxOff
            | Event::Scrape
            | Event::SculkCharge
            | Event::TrialDetect
            | Event::TrialDetectOminous
            | Event::TrialOminous
            | Event::CampfireDowse
            | Event::Geyser
            | Event::Cobweb
            | Event::OminousItem => 128.0,
            _ => 32.0,
        }
    }
}

/// The side of Java's `Direction` ordinal `data`.
fn side(data: u32) -> IVec3 {
    SIDES[data.min(5) as usize]
}

/// Java's `Direction` ordinal of `side`, for [`Event::Dispense`].
pub fn side_data(side: IVec3) -> u32 {
    SIDES.iter().position(|&s| s == side).unwrap_or(0) as u32
}

impl System {
    /// Makes `event`'s particles at `pos`, a block's centre or, for what
    /// flies, where it was.
    pub(super) fn event(&mut self, pos: DVec3, event: Event, data: u32, setting: Setting, world: &World) {
        let cell = pos.floor().as_ivec3();
        let base = cell.as_dvec3();
        let centre = base + DVec3::splat(0.5);
        let still = DVec3::ZERO;
        match event {
            Event::Sparks => self.over_faces(cell, Kind::ElectricSpark, setting),
            Event::SparksAlong => {
                let axis = [IVec3::X, IVec3::Y, IVec3::Z][data.min(2) as usize];
                self.sparks_along(cell, Kind::ElectricSpark, axis, 0.125, 10, 19, setting);
            }
            Event::WaxOn => self.over_faces(cell, Kind::WaxOn, setting),
            Event::WaxOff => self.over_faces(cell, Kind::WaxOff, setting),
            Event::Scrape => self.over_faces(cell, Kind::Scrape, setting),
            Event::SculkCharge => self.sculk_charge(cell, data, setting, world),
            Event::Shriek => {
                // `SculkShriekerBlock.TOP_Y`: its collision column's 8/16.
                let pos = base + DVec3::new(0.5, 0.5, 0.5);
                for ring in 0..10 {
                    self.burst(Burst::new(Kind::Shriek, pos, 1).with(Detail::Delay(ring * 5)), setting);
                }
            }
            Event::TrialSpawn | Event::MobSpawn => {
                let flame = if event == Event::TrialSpawn && data == 1 { Kind::SoulFlame } else { Kind::Flame };
                for _ in 0..20 {
                    let pos = self.around(centre, 1.0);
                    self.add(Kind::Smoke, pos, still, setting);
                    self.add(flame, pos, still, setting);
                }
            }
            Event::TrialDetect => self.trial_detect(cell, Kind::TrialDetection, data, setting),
            Event::TrialDetectOminous => self.trial_detect(cell, Kind::OminousDetection, data, setting),
            Event::TrialOminous => {
                self.trial_detect(cell, Kind::OminousDetection, 0, setting);
                for _ in 0..20 {
                    let pos = self.around(centre, 1.0);
                    let vel = self.nudge(0.02);
                    self.add(Kind::TrialOmen, pos, vel, setting);
                    self.add(Kind::SoulFlame, pos, vel, setting);
                }
            }
            Event::TrialEject => {
                for _ in 0..20 {
                    let pos = self.around(centre, 0.1);
                    let vel = self.nudge(0.02);
                    self.add(Kind::SmallFlame, pos, vel * DVec3::new(1.0, 1.0, 0.25), setting);
                    self.add(Kind::Smoke, pos, vel, setting);
                }
            }
            Event::VaultActivate => {
                for _ in 0..20 {
                    let pos = self.inside_vault(cell);
                    self.add(Kind::Smoke, pos, still, setting);
                    self.add(vault_flame(data == 1), pos, still, setting);
                }
            }
            Event::VaultDeactivate => {
                for _ in 0..20 {
                    let pos = self.around(centre, 0.1);
                    let vel = self.nudge(0.02);
                    self.add(vault_flame(data == 1), pos, vel, setting);
                }
            }
            Event::Extinguish | Event::SpongeDries => {
                let kind = if event == Event::Extinguish { Kind::LargeSmoke } else { Kind::Cloud };
                for _ in 0..8 {
                    let pos = base + DVec3::new(self.unit(), 1.2, self.unit());
                    self.add(kind, pos, still, setting);
                }
            }
            Event::TorchBurnout => {
                for _ in 0..5 {
                    let pos = self.around(centre, 0.3);
                    self.add(Kind::Smoke, pos, still, setting);
                }
            }
            Event::FrameFill => {
                for _ in 0..16 {
                    let mut across = || (5.0 + self.unit() * 6.0) / 16.0;
                    let pos = base + DVec3::new(across(), 0.8125, across());
                    self.add(Kind::Smoke, pos, still, setting);
                }
            }
            Event::Dispense | Event::Craft => {
                let kind = if event == Event::Dispense { Kind::Smoke } else { Kind::WhiteSmoke };
                let out = side(data).as_dvec3();
                for _ in 0..10 {
                    // `shootParticles`: across the mouth, but up and down it
                    // spreads along its own way.
                    let speed = self.unit() * 0.2 + 0.01;
                    let mut aside = |n: f64| (self.unit() - 0.5) * n * 0.5;
                    let spread = DVec3::new(aside(out.z), aside(out.y), aside(out.x));
                    let vel = out * speed + self.nudge(0.01);
                    self.add(kind, centre + out * 0.61 + spread, vel, setting);
                }
            }
            Event::DragonBreath => {
                for _ in 0..200 {
                    let distance = self.unit() * 4.0;
                    let vel = self.splash_way(distance);
                    let pos = base + DVec3::new(vel.x * 0.1, 0.3, vel.z * 0.1);
                    let mote = Burst::one(Kind::DragonBreath, pos, vel).with(Detail::Power(distance as f32));
                    self.burst(mote, setting);
                }
            }
            Event::Splash | Event::InstantSplash => {
                let kind = if event == Event::Splash { Kind::Effect } else { Kind::InstantEffect };
                let bottom = base + DVec3::new(0.5, 0.0, 0.5);
                self.shards(bottom, crate::item::Item::splash_potion(crate::potion::Potion::WATER), setting);
                let channel = |shift: u32| (data >> shift & 0xff) as f32 / 255.0;
                let (r, g, b) = (channel(16), channel(8), channel(0));
                for _ in 0..100 {
                    let distance = self.unit() * 4.0;
                    let vel = self.splash_way(distance);
                    let shade = 0.75 + self.rng.next_f32() * 0.25;
                    let pos = bottom + DVec3::new(vel.x * 0.1, 0.3, vel.z * 0.1);
                    let mote = Burst::one(kind, pos, vel).with(Detail::Power(distance as f32)).tinted([
                        r * shade,
                        g * shade,
                        b * shade,
                        1.0,
                    ]);
                    self.burst(mote, setting);
                }
            }
            Event::Smash => {
                let Some(block) = world.get_block(cell) else { return };
                // `spawnSmashAttackParticles`: over the block's top.
                let top = centre + DVec3::Y * 0.5;
                let count = data.min(SMASH_LIMIT);
                for _ in 0..count / 3 {
                    let (pos, vel) = (top + self.nudge(0.5) * FLAT, self.nudge(0.2));
                    self.block_option(BlockOption::Pillar, pos, vel, block, setting);
                }
                for i in 0..(f64::from(count) / 1.5) as u32 {
                    let (sin, cos) = f64::from(i).sin_cos();
                    let pos = top + DVec3::new(cos, 0.0, sin) * 3.5 + self.nudge(0.5) * FLAT;
                    let vel = self.nudge(0.05);
                    self.block_option(BlockOption::Pillar, pos, vel, block, setting);
                }
            }
            Event::CampfireDowse => {
                for _ in 0..20 {
                    self.campfire_puff(cell, data == 1, true, setting);
                }
            }
            Event::SlimeLand | Event::MagmaLand | Event::GooLand => {
                // As wide again as the cube, a ring of half its reach.
                let size = f64::from(data.min(1200)) / 50.0;
                for _ in 0..(size * 16.0).ceil() as u32 {
                    let (sin, cos) = (self.unit() * std::f64::consts::TAU).sin_cos();
                    let out = size * 0.5 * (self.unit() * 0.5 + 0.5);
                    let at = pos + DVec3::new(sin * out, 0.0, cos * out);
                    match event {
                        Event::MagmaLand => self.add(Kind::Flame, at, still, setting),
                        _ if !self.accept(setting, false, false) => {}
                        Event::SlimeLand => self.fling(at, crate::item::Item::SLIME_BALL),
                        _ => self.goo(at),
                    }
                }
            }
            Event::Fangs => {
                for _ in 0..12 {
                    let r = random_vec(&mut self.rng);
                    let at = pos + DVec3::new(r.x * 0.5 - 0.25, 1.05 + r.y, r.z * 0.5 - 0.25);
                    let r = random_vec(&mut self.rng);
                    let vel = DVec3::new(r.x * 0.6 - 0.3, 0.3 + r.y * 0.3, r.z * 0.6 - 0.3);
                    self.add(Kind::Crit, at, vel, setting);
                }
            }
            Event::Drown => {
                for _ in 0..8 {
                    let offset = random_vec(&mut self.rng) - random_vec(&mut self.rng);
                    self.add(Kind::Bubble, pos + offset, still, setting);
                }
            }
            Event::Cobweb => {
                for _ in 0..10 {
                    let at = base + random_vec(&mut self.rng);
                    let vel = self.nudge(0.02);
                    self.add(Kind::Poof, at, vel, setting);
                }
            }
            Event::LeverOn => {
                if let Some(block) = world.get_block(cell) {
                    self.lever(cell, block, 1.0, setting);
                }
            }
            Event::OreTouched => self.ore(world, cell, setting),
            Event::Geyser => self.vent(pos, Some(data)),
            _ if matches!(event, Event::GasCloud | Event::Leaf | Event::Goo) && !self.accept(setting, false, false) => {
            }
            Event::GasCloud => self.vent(pos, None),
            Event::Leaf => self.leaf(pos, (data >> 24) as usize, data & 0xff_ffff),
            Event::Goo => self.goo(pos),
            Event::Blast => self.track_blast(pos, data),
            Event::OminousItem => {
                for _ in 0..1 + self.rng.next_int(3) {
                    let from = (self.nudge(1.0) - self.nudge(1.0)) * 0.4;
                    self.add(Kind::OminousSpawning, pos, from, setting);
                }
            }
            Event::Eyeblossom => {
                let life = 0.5 + self.unit();
                let way = DVec3::new(self.unit() - 0.5, self.unit() + 1.0, self.unit() - 0.5);
                let detail = Detail::Target { to: centre + way * life, ticks: (20.0 * life) as u16 };
                let [r, g, b] = if data == 1 { [252, 120, 18] } else { [95, 95, 95] }.map(|c| c as f32 / 255.0);
                self.burst(Burst::one(Kind::Trail, centre, still).with(detail).tinted([r, g, b, 1.0]), setting);
            }
            Event::CreakingFalls => {
                // Its box is 0.9 by 2.7: 0.3 of that is the deviation. The
                // wood's texture is the log's bark.
                use crate::world::{creaking as heart, overworld_blocks::PALE_OAK_LOG};
                let heart = heart::block(0, heart::Activity::Awake, false);
                for (block, count) in [(PALE_OAK_LOG, 100), (heart, 10)] {
                    for _ in 0..count {
                        let at = pos + self.nudge(0.3) * DVec3::new(0.9, 2.7, 0.9);
                        self.block_option(BlockOption::Crumble, at, still, block, setting);
                    }
                }
            }
        }
    }

    /// `SULFUR_CUBE_GOO`: a crumb as an item's, of the cube's yellow slime.
    fn goo(&mut self, pos: DVec3) {
        let texture = Texture::Cell(super::sheet::Set::Generic, 0);
        self.crumb(pos, None, texture, [0.86, 0.78, 0.3, 1.0]);
    }

    /// Anywhere within `reach` of `centre` along each axis.
    pub(super) fn around(&mut self, centre: DVec3, reach: f64) -> DVec3 {
        centre + (random_vec(&mut self.rng) * 2.0 - DVec3::ONE) * reach
    }

    /// A gaussian motion of `speed`.
    pub(super) fn nudge(&mut self, speed: f64) -> DVec3 {
        super::providers::gaussian_vec(&mut self.rng) * speed
    }

    /// `potionSplashParticles`' motion: `distance` a random way round, and a
    /// little up.
    fn splash_way(&mut self, distance: f64) -> DVec3 {
        let (sin, cos) = (self.unit() * std::f64::consts::TAU).sin_cos();
        DVec3::new(cos * distance, 0.01 + self.unit() * 0.5, sin * distance)
    }

    /// Eight pieces of a broken `item` (level events 2002, 2003 and 2007).
    pub(super) fn shards(&mut self, pos: DVec3, item: crate::item::Item, setting: Setting) {
        for _ in 0..8 {
            if self.accept(setting, false, false) {
                let vel = self.nudge(0.15);
                let up = self.unit() * 0.2;
                self.item_particle(pos, DVec3::new(vel.x, up, vel.z), item);
            }
        }
    }

    /// `ParticleUtils.spawnParticlesOnBlockFaces(kind, UniformInt.of(3,
    /// 5))`.
    fn over_faces(&mut self, cell: IVec3, kind: Kind, setting: Setting) {
        for face in SIDES {
            for _ in 0..3 + self.rng.next_int(3) {
                let vel = random_vec(&mut self.rng) - DVec3::splat(0.5);
                self.on_face(cell, face, 0.55, Burst::one(kind, DVec3::ZERO, vel), setting);
            }
        }
    }

    /// `ParticleUtils.spawnParticleOnFace`: `mote` somewhere over `face`,
    /// `out` from the block's centre, moving only along the face.
    fn on_face(&mut self, cell: IVec3, face: IVec3, out: f64, mut mote: Burst, setting: Setting) {
        let across = random_vec(&mut self.rng) - DVec3::splat(0.5);
        let face = face.as_dvec3();
        mote.pos = cell.as_dvec3() + DVec3::splat(0.5);
        for axis in 0..3 {
            if face[axis] == 0.0 {
                mote.pos[axis] += across[axis];
            } else {
                mote.pos[axis] += face[axis] * out;
                mote.velocity[axis] = 0.0;
            }
        }
        self.burst(mote, setting);
    }

    /// `ParticleUtils.spawnParticlesAlongAxis`: `min` to `max` motes within
    /// `radius` of the cell's middle line along `axis`, flying along it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn sparks_along(
        &mut self,
        cell: IVec3,
        kind: Kind,
        axis: IVec3,
        radius: f64,
        min: u32,
        max: u32,
        setting: Setting,
    ) {
        for _ in 0..min + self.rng.next_int(max - min + 1) {
            let r = random_vec(&mut self.rng) * 2.0 - DVec3::ONE;
            let speed = self.unit() * 2.0 - 1.0;
            let along = axis.abs().as_dvec3();
            let offset = r * (along * 0.5 + (DVec3::ONE - along) * radius);
            self.add(kind, cell.as_dvec3() + DVec3::splat(0.5) + offset, along * speed, setting);
        }
    }

    /// `addDetectPlayerParticles`: more for more players, up to ten.
    fn trial_detect(&mut self, cell: IVec3, kind: Kind, players: u32, setting: Setting) {
        for _ in 0..30 + players.min(10) * 5 {
            let mut aside = || (self.unit() * 2.0 - 1.0) * 0.65;
            let (x, z) = (aside(), aside());
            let y = 0.1 + self.unit() * 0.8;
            self.add(kind, cell.as_dvec3() + DVec3::new(0.5 + x, y, 0.5 + z), DVec3::ZERO, setting);
        }
    }

    /// Level event 3006: charge crossing a sculk block or vein, or, with
    /// none left, popping.
    fn sculk_charge(&mut self, cell: IVec3, data: u32, setting: Setting, world: &World) {
        let (charge, faces) = (data >> 6, data & 63);
        if charge == 0 {
            let solid = world.get_block(cell).is_some_and(full_block);
            let (count, spread) = if solid { (40, 0.45) } else { (20, 0.25) };
            for _ in 0..count {
                let way = random_vec(&mut self.rng) * 2.0 - DVec3::ONE;
                let pos = cell.as_dvec3() + DVec3::splat(0.5) + way * spread;
                self.add(Kind::SculkChargePop, pos, way * 0.07, setting);
            }
            return;
        }
        // `UniformInt.of(0, count)` on each face; Java's own count comes
        // from the charge and stays under 16 (`SculkSpreader`).
        let most = charge.min(16);
        for (i, face) in SIDES.into_iter().enumerate() {
            if faces != 0 && faces & 1 << i == 0 {
                continue;
            }
            // On a block's faces the wisp stands off them; on a vein's it
            // lies over the block the vein hangs on.
            let (upside_down, out) = if faces == 0 {
                (face == IVec3::NEG_Y, if face.y != 0 { 0.65 } else { 0.57 })
            } else {
                (face == IVec3::Y, 0.35)
            };
            let roll = if upside_down { std::f32::consts::PI } else { 0.0 };
            for _ in 0..self.rng.next_int(most + 1) {
                let vel = (random_vec(&mut self.rng) * 2.0 - DVec3::ONE) * 0.005;
                let wisp = Burst::one(Kind::SculkCharge, DVec3::ZERO, vel).with(Detail::Roll(roll));
                self.on_face(cell, face, out, wisp, setting);
            }
        }
    }
}
