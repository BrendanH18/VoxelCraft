//! Java particle providers and bounded multi-tick emitters.

use super::sheet::Set;
use super::{Motion, Particle, Pool, Request, Setting, Texture};
use crate::entity::Rng;
use crate::world::{World, block::Block};
use glam::{DVec3, IVec3};
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Smoke,
    LargeSmoke,
    Rain,
    Flame,
    Crit,
    MagicCrit,
    Poof,
    Lava,
    LavaDrip,
    Splash,
    Bubble,
    Explosion,
    Portal,
    Glyph,
    Effect,
    DragonBreath,
    Heart,
    Angry,
    /// Java's `SuspendedParticle` spores drifting in crimson forests.
    CrimsonSpore,
    /// Warped spores sinking slowly through warped forests.
    WarpedSpore,
    /// Dark ash falling in soul sand valleys (`AshParticle`).
    Ash,
    /// Pale ash blowing through basalt deltas (`WhiteAshParticle`).
    WhiteAsh,
    /// The blue flame of soul torches (`soul_fire_flame`).
    SoulFlame,
    /// Java's `NoteParticle`, tinted by the note's pitch (`note / 24`).
    Note,
    /// v0.16 Track B: `FireworkParticles.SparkParticle` (`FIREWORK`).
    FireworkSpark,
    /// v0.16 Track B: `FireworkParticles.OverlayParticle` (`FLASH`).
    FireworkFlash,
    /// v0.16 Track A: `EndRodParticle`, from End rods and shulker bullets.
    EndRod,
    /// v0.16 Track F: `FlyTowardsPositionParticle.NautilusProvider`, the
    /// conduit's motes flying in from its frame and around its target.
    Nautilus,
    /// v1.0 Track 5: `soul` (`EmissiveRisingParticle.EmissiveProvider`),
    /// from Soul Speed boots on soul sand and soul soil.
    Soul,
    /// v1.0 gap track 6d: `dripping_dripstone_water`
    /// (`DripstoneWaterHangProvider`): a blue drop hanging from a pointed
    /// dripstone's tip for 40 ticks, falling and splashing.
    WaterDrip,
    /// v1.0 gap Track 2h: `SuspendedTownParticle.HappyVillagerProvider`
    /// (`happy_villager`), from bone meal (level events 1505, 2011).
    HappyVillager,
    /// v1.0 gap Track 2h: `SuspendedTownParticle.ComposterFillProvider`
    /// (`composter`), from a composter being filled (level event 1500).
    Composter,
    /// v1.0 second gap round R3: `AttackSweepParticle` (`sweep_attack`),
    /// the arc a sword's sweep leaves in front of the attacker.
    SweepAttack,
    /// v1.0 R15b: `BubbleColumnUpParticle` (`bubble_column_up`), rising
    /// through an upward bubble column (gravity -0.125, 40-tick lifetimes).
    BubbleColumnUp,
    /// v1.0 R15b: `WaterCurrentDownParticle` (`current_down`), spiralling
    /// down a column over magma.
    CurrentDown,
    /// v1.1 Track 4: `SuspendedTownParticle.EggCrackProvider`
    /// (`egg_crack`, drawing the `glint` sprite), from a sniffer egg on
    /// moss (level event 3009).
    EggCrack,
    /// v1.2 Track 7: `SquidInkParticle.Provider` (`squid_ink`), black, and
    /// its `GlowInkProvider` (`glow_squid_ink`), green-blue, from a hurt
    /// squid (`Squid.spawnInk`), on the generic sprites.
    SquidInk,
    GlowSquidInk,
    /// v1.2 Track 7: `GustParticle.Provider` (`gust`), from the gust
    /// emitters of wind charges and Wind Burst.
    Gust,
    /// v1.9 Track 3: Java 26.4's `FreezingParticle` (`freezing`), from the
    /// Freezing effect: one of six original frost sprites, drifting down
    /// and spinning.
    Freezing,
    /// v1.10 Track 5: `FallingDustParticle` (`falling_dust`), the snow an
    /// icicle drips (`IcicleBlock.getDripParticle`): the generic sprite in
    /// the block's colour, spinning as it falls.
    FallingDust,
    /// v1.14 Track 8: `dust` and `dust_color_transition`, redstone's and an
    /// active sculk sensor's, in their options' colours and scale
    /// ([`super::Detail::Dust`]). From here on the providers are
    /// `particles::providers`'.
    Dust,
    DustTransition,
    /// `campfire_cosy_smoke` and `campfire_signal_smoke`.
    CampfireSmoke,
    SignalSmoke,
    /// `white_smoke` (crafters, dried ghasts) and `dust_plume` (decorated
    /// pots).
    WhiteSmoke,
    DustPlume,
    /// `cloud` and a panda's `sneeze`.
    Cloud,
    Sneeze,
    /// `snowflake` (powder snow) and a llama's `spit`.
    Snowflake,
    Spit,
    /// `dripping_obsidian_tear`, `falling_obsidian_tear` and
    /// `landing_obsidian_tear`.
    ObsidianTear,
    FallingTear,
    LandingTear,
    /// `falling_spore_blossom` and `spore_blossom_air`.
    SporeFall,
    SporeAir,
    /// Plain water's drip (`dripping_water`), and the drops `/particle` can
    /// start falling or lying: `falling_water`, `falling_lava`,
    /// `landing_lava`, the honey ones and `falling_nectar`.
    DrippingWater,
    FallingWater,
    FallingLava,
    LandingLava,
    DrippingHoney,
    FallingHoney,
    LandingHoney,
    FallingNectar,
    /// `underwater`, `mycelium` and `dolphin`.
    Underwater,
    Mycelium,
    Dolphin,
    /// `pause_mob_growth` and `reset_mob_growth`.
    PauseGrowth,
    ResetGrowth,
    Firefly,
    /// `electric_spark`, `glow`, `scrape`, `wax_on` and `wax_off`
    /// (`GlowParticle`).
    ElectricSpark,
    Glow,
    Scrape,
    WaxOn,
    WaxOff,
    /// `fishing`, a fish's ripple coming to the bobber.
    Fishing,
    /// `damage_indicator`: the dark hearts of a hard hit.
    DamageIndicator,
    /// `witch`, `instant_effect`, `infested`, `raid_omen` and `trial_omen`
    /// (`SpellParticle`).
    Witch,
    InstantEffect,
    Infested,
    RaidOmen,
    TrialOmen,
    /// `sculk_charge`, `sculk_charge_pop` and `sculk_soul`.
    SculkCharge,
    SculkChargePop,
    SculkSoul,
    /// `small_flame` (candles) and `copper_fire_flame`.
    SmallFlame,
    CopperFlame,
    /// A warden's `sonic_boom`, a shrieker's `shriek`, a sensor's
    /// `vibration` and an eyeblossom's or creaking's `trail`.
    SonicBoom,
    Shriek,
    Vibration,
    Trail,
    /// `trial_spawner_detection`, its ominous one, `vault_connection` and
    /// `ominous_spawning`.
    TrialDetection,
    OminousDetection,
    VaultConnection,
    OminousSpawning,
    /// `reverse_portal` (charged respawn anchors).
    ReversePortal,
    /// `bubble_pop` and `small_gust`.
    BubblePop,
    SmallGust,
    /// Potent sulfur's `sulfur_bubbles`, `noxious_gas`, `geyser_plume`, and
    /// `geyser_base` with `geyser_poof`.
    SulfurBubble,
    NoxiousGas,
    GeyserPlume,
    GeyserBase,
    /// v1.14 Track 7: `TotemParticle` (`totem_of_undying`), green and
    /// yellow glitter round a player a totem saved.
    Totem,
}

/// v1.12 Track 6: the `BlockParticleOption` types `/particle` draws besides
/// `block` (a plain terrain particle, [`super::Request::Sprint`]) and
/// `falling_dust` (a [`Kind::FallingDust`] burst in [`dust_color`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockOption {
    /// `BlockMarker` (`block_marker`): the block's particle sprite, still.
    Marker,
    /// `TerrainParticle.DustPillarProvider` (`dust_pillar`).
    Pillar,
    /// `TerrainParticle.CrumblingProvider` (`block_crumble`).
    Crumble,
}

impl BlockOption {
    /// In the order of the LAN form's `k`.
    pub const ALL: [BlockOption; 3] = [BlockOption::Marker, BlockOption::Pillar, BlockOption::Crumble];
}

/// v1.12 Track 6: `FallingDustParticle.Provider`'s colour for `b`:
/// `FallingBlock.getDustColor` for the falling blocks with their own
/// (`ColoredFallingBlock` sand, red sand and gravel; the dragon egg's
/// black), else the block's map colour, which is what anvils and concrete
/// powder return and what `BlockColors.getColor` gives an untinted block.
pub fn dust_color(b: Block) -> [f32; 4] {
    let rgb = match b {
        Block::SAND => 0xDB_D3A0,
        Block::RED_SAND => 0xA9_5821,
        Block::GRAVEL => 0x80_7C7B,
        Block::DRAGON_EGG => 0,
        _ => crate::world::maps::BASE_COLORS.get(usize::from(crate::world::maps::block_color(b))).copied().unwrap_or(0),
    };
    let channel = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    [channel(16), channel(8), channel(0), 1.0]
}

impl Kind {
    pub const ALL: [Kind; 103] = [
        Kind::Smoke,
        Kind::LargeSmoke,
        Kind::Rain,
        Kind::Flame,
        Kind::Crit,
        Kind::MagicCrit,
        Kind::Poof,
        Kind::Lava,
        Kind::LavaDrip,
        Kind::Splash,
        Kind::Bubble,
        Kind::Explosion,
        Kind::Portal,
        Kind::Glyph,
        Kind::Effect,
        Kind::DragonBreath,
        Kind::Heart,
        Kind::Angry,
        Kind::CrimsonSpore,
        Kind::WarpedSpore,
        Kind::Ash,
        Kind::WhiteAsh,
        Kind::SoulFlame,
        Kind::Note,
        Kind::FireworkSpark,
        Kind::FireworkFlash,
        Kind::EndRod,
        Kind::Nautilus,
        Kind::Soul,
        Kind::WaterDrip,
        Kind::HappyVillager,
        Kind::Composter,
        Kind::SweepAttack,
        Kind::BubbleColumnUp,
        Kind::CurrentDown,
        Kind::EggCrack,
        Kind::SquidInk,
        Kind::GlowSquidInk,
        Kind::Gust,
        Kind::Freezing,
        Kind::FallingDust,
        Kind::Dust,
        Kind::DustTransition,
        Kind::CampfireSmoke,
        Kind::SignalSmoke,
        Kind::WhiteSmoke,
        Kind::DustPlume,
        Kind::Cloud,
        Kind::Sneeze,
        Kind::Snowflake,
        Kind::Spit,
        Kind::ObsidianTear,
        Kind::FallingTear,
        Kind::LandingTear,
        Kind::SporeFall,
        Kind::SporeAir,
        Kind::DrippingWater,
        Kind::FallingWater,
        Kind::FallingLava,
        Kind::LandingLava,
        Kind::DrippingHoney,
        Kind::FallingHoney,
        Kind::LandingHoney,
        Kind::FallingNectar,
        Kind::Underwater,
        Kind::Mycelium,
        Kind::Dolphin,
        Kind::PauseGrowth,
        Kind::ResetGrowth,
        Kind::Firefly,
        Kind::ElectricSpark,
        Kind::Glow,
        Kind::Scrape,
        Kind::WaxOn,
        Kind::WaxOff,
        Kind::Fishing,
        Kind::DamageIndicator,
        Kind::Witch,
        Kind::InstantEffect,
        Kind::Infested,
        Kind::RaidOmen,
        Kind::TrialOmen,
        Kind::SculkCharge,
        Kind::SculkChargePop,
        Kind::SculkSoul,
        Kind::SmallFlame,
        Kind::CopperFlame,
        Kind::SonicBoom,
        Kind::Shriek,
        Kind::Vibration,
        Kind::Trail,
        Kind::TrialDetection,
        Kind::OminousDetection,
        Kind::VaultConnection,
        Kind::OminousSpawning,
        Kind::ReversePortal,
        Kind::BubblePop,
        Kind::SmallGust,
        Kind::SulfurBubble,
        Kind::NoxiousGas,
        Kind::GeyserPlume,
        Kind::GeyserBase,
        Kind::Totem,
    ];

    pub fn sprite(self) -> u16 {
        match self {
            Self::Smoke | Self::LargeSmoke | Self::Poof => 0,
            Self::Flame | Self::Lava => 1,
            Self::Crit | Self::MagicCrit => 2,
            // Java's `bubble_column_up` and `current_down` draw `bubble`.
            Self::Bubble | Self::BubbleColumnUp | Self::CurrentDown => 3,
            Self::Splash | Self::Rain => 4,
            Self::Portal => 5,
            Self::Glyph => 6,
            Self::Heart => 7,
            Self::Angry => 8,
            Self::Effect => 9,
            Self::Explosion => 10,
            Self::DragonBreath => 11,
            Self::LavaDrip | Self::WaterDrip => 12,
            Self::CrimsonSpore | Self::WarpedSpore | Self::Ash | Self::WhiteAsh => 13,
            Self::SoulFlame => 14,
            Self::Note => 15,
            // R14: an original animated soul wisp.
            Self::Soul => 19,
            Self::HappyVillager => 16,
            Self::Composter => 17,
            Self::SweepAttack => 18,
            // v1.1 Track 4: after the falling leaves' eight.
            Self::EggCrack => 28,
            // v1.2 Track 7: Java's ink draws the generic sprites (the
            // smoke's), largest first; the gust its own (original) frames.
            Self::SquidInk | Self::GlowSquidInk => 0,
            Self::Gust => 29,
            // v1.9 Track 3: six frames, one kept for life ([`FREEZING_SPRITES`]).
            Self::Freezing => 30,
            // v1.10 Track 5: Java's `falling_dust` draws the generic sprites.
            Self::FallingDust => 0,
            // v1.14 Track 8: its provider picks the sprite
            // ([`super::sheet`]).
            _ => 0,
        }
    }

    /// The share of its size a sprite particle draws at `t` of its life
    /// (`(age + partial) / lifetime`): each type's `getQuadSize`. Crits,
    /// hearts, angry villagers, dragon's breath and, from v1.12 Track 7,
    /// falling dust (`FallingDustParticle.getQuadSize`) grow over their
    /// first 32nd of it: `clamp(t × 32, 0, 1)`.
    pub fn life_scale(self, t: f32) -> f32 {
        match self {
            Kind::Portal => 1.0 - (1.0 - t).powi(2),
            Kind::Flame | Kind::SoulFlame | Kind::SmallFlame | Kind::CopperFlame => 1.0 - t * t * 0.5,
            Kind::Lava => 1.0 - t * t,
            // v1.14 Track 8: and smoke, dust, plumes, clouds, damage indicators
            // and the trial spawner's detection flames.
            Kind::Crit
            | Kind::Smoke
            | Kind::LargeSmoke
            | Kind::MagicCrit
            | Kind::Heart
            | Kind::Angry
            | Kind::DragonBreath
            | Kind::FallingDust
            | Kind::Dust
            | Kind::DustTransition
            | Kind::WhiteSmoke
            | Kind::DustPlume
            | Kind::Cloud
            | Kind::Sneeze
            | Kind::DamageIndicator
            | Kind::TrialDetection
            | Kind::OminousDetection
            | Kind::NoxiousGas
            | Kind::GeyserBase => (t * 32.0).clamp(0.0, 1.0),
            Kind::Shriek => (t * 0.75).clamp(0.0, 1.0),
            Kind::ReversePortal => 1.0 - t / 1.5,
            _ => 1.0,
        }
    }
}

/// v1.9 Track 3: the `freezing` particle's sprites (`particles/freezing.json`
/// lists `freezing_0` to `freezing_5`), the first frames of sprite 30.
pub const FREEZING_SPRITES: u16 = 6;

/// Velocity is blocks/tick. `spread` distributes particles in a box around
/// the origin. Direct combat/death effects bypass the options filter.
#[derive(Clone, Copy, Debug)]
pub struct Burst {
    pub kind: Kind,
    pub pos: DVec3,
    pub velocity: DVec3,
    pub spread: DVec3,
    /// Standard deviation for Gaussian per-particle velocity offsets.
    pub velocity_spread: DVec3,
    pub count: u16,
    pub color: Option<[f32; 4]>,
    pub forced: bool,
    pub important: bool,
    /// v1.14 Track 8: `spread` is a standard deviation, as the distances of
    /// `ServerLevel.sendParticles` are, rather than a box's half size.
    pub gaussian: bool,
    /// v1.14 Track 8: what the particle type's options say.
    pub detail: Option<super::Detail>,
}

impl Burst {
    pub fn new(kind: Kind, pos: DVec3, count: u16) -> Self {
        Self {
            kind,
            pos,
            velocity: DVec3::ZERO,
            spread: DVec3::ZERO,
            velocity_spread: DVec3::ZERO,
            count,
            color: None,
            forced: false,
            important: false,
            gaussian: false,
            detail: None,
        }
    }

    /// v1.14 Track 8: `ServerLevel.sendParticles(kind, pos, count, dist,
    /// speed)`: gaussian offsets of `dist` and motions of `speed`.
    pub fn sent(kind: Kind, pos: DVec3, count: u16, dist: DVec3, speed: f64) -> Self {
        Self { spread: dist, gaussian: true, velocity_spread: DVec3::splat(speed), ..Self::new(kind, pos, count) }
    }

    /// v1.14 Track 8: one particle moving at `velocity` (`addParticle`).
    pub fn one(kind: Kind, pos: DVec3, velocity: DVec3) -> Self {
        Self { velocity, ..Self::new(kind, pos, 1) }
    }

    /// v1.14 Track 8: with the options `detail`.
    pub fn with(self, detail: super::Detail) -> Self {
        Self { detail: Some(detail), ..self }
    }

    /// v1.14 Track 8: in `color`.
    pub fn tinted(self, color: [f32; 4]) -> Self {
        Self { color: Some(color), ..self }
    }
}

struct Tracking {
    burst: Burst,
    age: u8,
}

struct Emitter {
    pos: DVec3,
    age: u8,
}

/// v1.2 Track 7: a `GustSeedParticle` (`large`: `gust_emitter_large`'s
/// `Provider(3.0, 7, 0)`, else `gust_emitter_small`'s `(1.0, 3, 2)`).
struct GustSeed {
    pos: DVec3,
    age: u8,
    large: bool,
}

pub struct System {
    pub pool: Pool,
    pub(super) rng: Rng,
    /// Nether biomes of the quarts around the last sampled camera.
    pub(super) biomes: super::ambient::BiomeWindow,
    explosions: VecDeque<Emitter>,
    gusts: VecDeque<GustSeed>,
    /// v1.14 Track 8: potent sulfur's gas clouds and geysers.
    pub(super) vents: VecDeque<super::vents::Vent>,
    /// v1.14 Track 8: explosions since the last tick.
    pub(super) blasts: Vec<super::blast::Blast>,
    /// v1.14 Track 8: the breezes in the middle of a leap, and for how many
    /// ticks.
    pub(super) leaps: Vec<(u32, u8)>,
    tracking: VecDeque<Tracking>,
    /// v0.16 Track B: firework bursts in progress.
    pub(super) fireworks: VecDeque<super::firework::Starter>,
    /// v0.16 Track H: where potent sulfur's `animateTick` played its
    /// noxious gas sound since the game last asked.
    pub gas_sounds: Vec<DVec3>,
    /// v1.0 gap Track 5c: where a Nether portal's `animateTick` played its
    /// whoosh since the game last asked (the block's centre).
    pub portal_sounds: Vec<DVec3>,
    /// v1.0 gap track 6e: where a pointed dripstone's drop landed since the
    /// game last asked, whether it was lava, and its volume (Java's random
    /// 0.3 to 1 at pitch 1, `POINTED_DRIPSTONE_DRIP_WATER` or `_LAVA`).
    pub drip_sounds: Vec<(DVec3, bool, f32)>,
    /// v1.0 second gap round R16: blocks' other `animateTick` sounds since
    /// the game last asked: where, which, and Java's rolled volume and
    /// pitch (`None` to roll the cue's own; `at_listener` for
    /// `playPlayerSound`, which plays at the player).
    pub block_sounds: Vec<BlockSound>,
    /// v1.0 second gap round R15 (ENV-01a): where a bubble column's
    /// `animateTick` played its ambience (one time in 200, at the block's
    /// corner), and whether it drags down (the whirlpool).
    pub bubble_sounds: Vec<(DVec3, bool)>,
    /// v1.14 Track 8: whether it thunders, as the game last said, for
    /// lightning rods.
    pub thundering: bool,
    /// v1.14 Track 8: the ticks counted here, for what happens every few.
    pub(super) game_time: u64,
    /// v1.14 Track 8: how long a perched dragon has been breathing.
    pub(super) flame_ticks: u16,
    /// v1.0 second gap round R15: `BubbleColumnAmbientSoundHandler`'s
    /// `wasInBubbleColumn` for the local player (`None` before its first
    /// tick).
    pub in_bubble_column: Option<bool>,
}

/// v1.0 second gap round R16: one of a block's `animateTick` sounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockSound {
    pub pos: DVec3,
    pub cue: crate::event_cues::Cue,
    pub volume: f32,
    pub pitch: f32,
    pub at_listener: bool,
}

impl System {
    pub fn new(seed: u64) -> Self {
        Self {
            pool: Pool::default(),
            rng: Rng::new(seed ^ 0x7061_7274_6963_6c65),
            biomes: Default::default(),
            explosions: VecDeque::with_capacity(256),
            gusts: VecDeque::with_capacity(64),
            vents: VecDeque::with_capacity(super::vents::VENTS),
            blasts: Vec::new(),
            leaps: Vec::new(),
            tracking: VecDeque::with_capacity(256),
            fireworks: VecDeque::with_capacity(64),
            gas_sounds: Vec::new(),
            portal_sounds: Vec::new(),
            drip_sounds: Vec::new(),
            block_sounds: Vec::new(),
            bubble_sounds: Vec::new(),
            thundering: false,
            game_time: 0,
            flame_ticks: 0,
            in_bubble_column: None,
        }
    }

    pub fn clear(&mut self) {
        self.pool.clear();
        self.explosions.clear();
        self.gusts.clear();
        self.vents.clear();
        self.blasts.clear();
        self.tracking.clear();
        self.fireworks.clear();
    }

    /// The explosion emitters still spawning and their ages in ticks (0 to
    /// 7), for Enhanced graphics' explosion flashes.
    pub fn explosions(&self) -> impl Iterator<Item = (DVec3, u8)> + '_ {
        self.explosions.iter().map(|e| (e.pos, e.age))
    }

    /// Java's ordinary particle filter: All, 2/3 Decreased, zero Minimal.
    /// Important particles get a 1/10 rescue on Minimal, then the 2/3 filter.
    pub fn accept(&mut self, setting: Setting, forced: bool, important: bool) -> bool {
        if forced {
            return true;
        }
        match setting {
            Setting::All => true,
            Setting::Decreased => self.rng.next_f32() >= 1.0 / 3.0,
            Setting::Minimal => important && self.rng.chance(0.1) && self.rng.next_f32() >= 1.0 / 3.0,
        }
    }

    pub fn request(&mut self, request: Request, setting: Setting, world: &World) {
        match request {
            Request::Particle(p) => self.pool.spawn(p),
            Request::Break { cell, block } => self.break_block(cell, block, world),
            Request::Item { pos, vel, item } => {
                if self.accept(setting, false, false) {
                    self.item_particle(pos, vel, item);
                }
            }
            Request::Hit { cell, block, face } => self.hit_block(cell, block, face, world),
            Request::Sprint { pos, vel, cell, block } => {
                if self.accept(setting, false, false) {
                    let p = self.terrain(pos, cell.as_dvec3(), block, vel);
                    self.pool.spawn(p);
                }
            }
            Request::BlockOption { kind, pos, vel, block } => self.block_option(kind, pos, vel, block, setting),
            Request::Nectar { pos } => {
                // `NectarFallProvider`: 16 / (r × 0.8 + 0.2) ticks, gravity
                // 0.007 a tick (0.175 of the particles' 0.04), its colour.
                if self.accept(setting, false, false) {
                    let mut p = self.make(Kind::LavaDrip, pos, DVec3::ZERO);
                    p.motion = Motion::Normal;
                    p.velocity = DVec3::ZERO;
                    p.friction = 0.98;
                    p.gravity = 0.175;
                    p.lifetime = (16.0 / (self.rng.next_f32() * 0.8 + 0.2)) as u16;
                    p.color = [0.92, 0.782, 0.72, 1.0];
                    p.dripstone = false;
                    p.nectar = true;
                    self.pool.spawn(p);
                }
            }
            Request::Terrain { pos, block, count } => {
                if block != Block::AIR && !block.is_fluid() {
                    for _ in 0..count {
                        if self.accept(setting, false, false) {
                            let p = self.terrain(pos, pos.floor(), block, DVec3::ZERO);
                            self.pool.spawn(p);
                        }
                    }
                }
            }
            Request::Burst(b) => self.burst(b, setting),
            Request::Tracking(burst) => {
                if self.tracking.len() == 256 {
                    self.tracking.pop_front();
                }
                self.tracking.push_back(Tracking { burst, age: 0 });
            }
            Request::Explosion { pos, large } => {
                // Explosion types override the normal options limiter in Java.
                if large {
                    self.explosion(pos);
                } else {
                    let mut b = Burst::new(Kind::Explosion, pos, 1);
                    b.forced = true;
                    self.burst(b, setting);
                }
            }
            // v1.2 Track 7: both gust emitters override the limiter.
            Request::GustEmitter { pos, large } => {
                if self.gusts.len() == 64 {
                    self.gusts.pop_front();
                }
                self.gusts.push_back(GustSeed { pos, age: 0, large });
            }
            Request::EyeBreak { pos } => self.eye_break(pos, setting),
            Request::EntityTeleport { old, new, width, height } => {
                self.entity_teleport(old, new, f64::from(width), f64::from(height), setting)
            }
            Request::BlockTeleport { from, to } => self.block_teleport(from, to, setting),
            // Firework bursts are spawned whatever the particle setting.
            Request::Firework { pos, vel, fireworks } => {
                if let Some(crate::inventory::components::Payload::Fireworks(f)) = fireworks.map(|f| f.get())
                    && !f.explosions.is_empty()
                {
                    if self.fireworks.len() == 64 {
                        self.fireworks.pop_front();
                    }
                    self.fireworks.push_back(super::firework::Starter::new(pos, vel, &f.explosions));
                }
            }
            Request::Event { pos, event, data } => self.event(pos, event, data, setting, world),
            Request::Blocks { pos, block, count, spread, speed } => {
                if block == Block::AIR || block.is_fluid() {
                    return;
                }
                for _ in 0..count {
                    if self.accept(setting, false, false) {
                        let at = pos + self.nudge(1.0) * spread;
                        let vel = self.nudge(speed);
                        let p = self.terrain(at, pos.floor(), block, vel);
                        self.pool.spawn(p);
                    }
                }
            }
            Request::Composter { cell } => self.composter_fill(cell, setting, world),
            Request::Growth { cell, count, bone_meal } => self.growth(cell, count, bone_meal, setting, world),
            Request::Honey { pos, count, .. } => {
                for _ in 0..count {
                    if self.accept(setting, false, false) {
                        let p = self.terrain(pos, pos.floor(), Block::HONEY_BLOCK, DVec3::ZERO);
                        self.pool.spawn(p);
                    }
                }
            }
        }
    }

    /// `explosion_emitter` at `pos`.
    pub(super) fn explosion(&mut self, pos: DVec3) {
        if self.explosions.len() == 256 {
            self.explosions.pop_front();
        }
        self.explosions.push_back(Emitter { pos, age: 0 });
    }

    /// v1.0 gap Track 2h: `ComposterBlock.handleFill`'s ten `composter`
    /// particles over the compost at the centre (the shape's top there,
    /// plus half a pixel), within the inner 0.625 across, moving by a
    /// gaussian 0.02 each way.
    fn composter_fill(&mut self, cell: IVec3, setting: Setting, world: &World) {
        let Some(level) = world.get_block(cell).and_then(crate::world::composter::level) else { return };
        let centre = crate::world::composter::centre_height(level) + 0.03125;
        let base = cell.as_dvec3();
        for _ in 0..10 {
            let v = DVec3::new(gaussian(&mut self.rng), gaussian(&mut self.rng), gaussian(&mut self.rng)) * 0.02;
            let x = base.x + 0.1875 + 0.625 * f64::from(self.rng.next_f32());
            let y = base.y + centre + f64::from(self.rng.next_f32()) * (1.0 - centre);
            let z = base.z + 0.1875 + 0.625 * f64::from(self.rng.next_f32());
            if self.accept(setting, false, false) {
                let p = self.make(Kind::Composter, DVec3::new(x, y, z), v);
                self.pool.spawn(p);
            }
        }
    }

    /// v1.0 gap Track 2h: bone meal's happy-villager particles.
    /// `bone_meal` is level event 1505's `BoneMealItem.addGrowthParticles`:
    /// a neighbour spreader (grass, nylium, netherrack, moss) or water
    /// scatters `count * 3` over 3 blocks each way above it (only over a
    /// block), any other bone-mealable block `count` within its cell up to
    /// its shape's top (rooted dirt and mangrove leaves below them);
    /// otherwise (level event 2011, a bee's growth) always within the cell
    /// (`ParticleUtils.spawnParticleInBlock`).
    fn growth(&mut self, cell: IVec3, count: u8, bone_meal: bool, setting: Setting, world: &World) {
        let block = world.get_block(cell).unwrap_or(Block::AIR);
        let count = u32::from(count);
        let (at, count, width, height, floating) = match bone_meal.then(|| crate::world::growth::bone_meal_kind(block))
        {
            Some(None) => return,
            Some(Some(crate::world::growth::BoneMealKind::Spreader)) => (cell + IVec3::Y, count * 3, 3.0, 1.0, false),
            Some(Some(crate::world::growth::BoneMealKind::Water)) => (cell, count * 3, 3.0, 1.0, false),
            Some(Some(crate::world::growth::BoneMealKind::GrowerBelow)) => {
                let below = cell - IVec3::Y;
                (below, count, 0.5, in_block_height(world, below), true)
            }
            Some(Some(crate::world::growth::BoneMealKind::Grower)) | None => {
                (cell, count, 0.5, in_block_height(world, cell), true)
            }
        };
        let base = at.as_dvec3();
        for _ in 0..count.min(256) {
            let v = DVec3::new(gaussian(&mut self.rng), gaussian(&mut self.rng), gaussian(&mut self.rng)) * 0.02;
            let start = 0.5 - width;
            let x = base.x + start + self.rng.next_f64() * width * 2.0;
            let y = base.y + self.rng.next_f64() * height;
            let z = base.z + start + self.rng.next_f64() * width * 2.0;
            let pos = DVec3::new(x, y, z);
            if !floating && world.get_block(pos.floor().as_ivec3() - IVec3::Y).is_none_or(|b| b == Block::AIR) {
                continue;
            }
            if self.accept(setting, false, false) {
                let p = self.make(Kind::HappyVillager, pos, v);
                self.pool.spawn(p);
            }
        }
    }

    /// Forty angles, two inward speeds: the ring from level event 2003.
    fn eye_break(&mut self, pos: DVec3, setting: Setting) {
        self.shards(pos, crate::item::Item::EYE_OF_ENDER, setting);
        for i in 0..40 {
            let angle = i as f64 * std::f64::consts::PI / 20.0;
            let (c, s) = (angle.cos(), angle.sin());
            for speed in [5.0, 7.0] {
                let mut b = Burst::new(Kind::Portal, DVec3::new(pos.x + c * 5.0, pos.y - 0.4, pos.z + s * 5.0), 1);
                b.velocity = DVec3::new(-c * speed, 0.0, -s * speed);
                self.burst(b, setting);
            }
        }
    }

    /// v1.2 Track 5 (UX-02): entity event 46's portal particles
    /// ([`Request::EntityTeleport`]), in Java's order of draws.
    fn entity_teleport(&mut self, old: DVec3, new: DVec3, width: f64, height: f64, setting: Setting) {
        for i in 0..128 {
            let d = f64::from(i) / 127.0;
            let vel = self.teleport_velocity();
            let at = old.lerp(new, d);
            let x = at.x + (self.rng.next_f64() - 0.5) * width * 2.0;
            let y = at.y + self.rng.next_f64() * height;
            let z = at.z + (self.rng.next_f64() - 0.5) * width * 2.0;
            let mut b = Burst::new(Kind::Portal, DVec3::new(x, y, z), 1);
            b.velocity = vel;
            self.burst(b, setting);
        }
    }

    /// v1.2 Track 5 (UX-02): level event 2017's portal particles
    /// ([`Request::BlockTeleport`]): from the new block back towards the old,
    /// each anywhere across its block and half a block below to half above.
    fn block_teleport(&mut self, from: IVec3, to: IVec3, setting: Setting) {
        let (from, to) = (from.as_dvec3(), to.as_dvec3());
        for _ in 0..128 {
            let t = self.rng.next_f64();
            let vel = self.teleport_velocity();
            let at = to.lerp(from, t);
            let x = at.x + (self.rng.next_f64() - 0.5) + 0.5;
            let y = at.y + self.rng.next_f64() - 0.5;
            let z = at.z + (self.rng.next_f64() - 0.5) + 0.5;
            let mut b = Burst::new(Kind::Portal, DVec3::new(x, y, z), 1);
            b.velocity = vel;
            self.burst(b, setting);
        }
    }

    /// The teleport events' `(nextFloat() - 0.5) × 0.2` on each axis.
    fn teleport_velocity(&mut self) -> DVec3 {
        let mut f = || f64::from((self.rng.next_f32() - 0.5) * 0.2);
        DVec3::new(f(), f(), f())
    }

    pub fn tick(&mut self, world: &World, setting: Setting) {
        self.game_time = self.game_time.wrapping_add(1);
        self.pool.tick(world);
        // v1.0 gap track 6e: a dripstone drop landed: water leaves Java's
        // `SPLASH` (no velocity given) where it fell, and both sound.
        let landed = std::mem::take(&mut self.pool.landed);
        for &(pos, lava, dripstone, honey) in &landed {
            // R16b: a honey drop lands with `block.beehive.drip` (0.3 to 1).
            if honey {
                let volume = 0.3 + self.rng.next_f32() * 0.7;
                if self.block_sounds.len() < 32 {
                    let cue = crate::event_cues::Cue::BeehiveDrip;
                    self.block_sounds.push(BlockSound { pos, cue, volume, pitch: 1.0, at_listener: false });
                }
                continue;
            }
            if !lava && self.accept(setting, false, false) {
                let splash = self.make(Kind::Splash, pos, DVec3::ZERO);
                self.pool.spawn(splash);
            }
            // R16b: a leaf's rain drip lands silently.
            if dripstone && self.drip_sounds.len() < 64 {
                let volume = 0.3 + self.rng.next_f32() * 0.7;
                self.drip_sounds.push((pos, lava, volume));
            }
        }
        self.pool.landed = landed;
        self.pool.landed.clear();
        // v1.14 Track 8: a column's bubbles pop at the surface.
        let popped = std::mem::take(&mut self.pool.popped);
        for &pos in &popped {
            let mut b = Burst::new(Kind::BubblePop, pos, 1);
            b.important = true;
            self.burst(b, setting);
            if self.block_sounds.len() < 32 {
                let cue = crate::event_cues::Cue::BubbleColumnBubblePop;
                self.block_sounds.push(BlockSound { pos, cue, volume: 1.0, pitch: 1.0, at_listener: false });
            }
        }
        self.pool.popped = popped;
        self.pool.popped.clear();
        self.tick_fireworks();
        let n = self.tracking.len();
        for _ in 0..n {
            let mut emitter = self.tracking.pop_front().unwrap();
            for _ in 0..16 {
                let direction = random_vec(&mut self.rng) * 2.0 - DVec3::ONE;
                if direction.length_squared() > 1.0 || !self.accept(setting, false, false) {
                    continue;
                }
                let p = self.make(
                    emitter.burst.kind,
                    emitter.burst.pos + direction * emitter.burst.spread,
                    direction + DVec3::Y * 0.2,
                );
                self.pool.spawn(p);
            }
            emitter.age += 1;
            emitter.burst.pos += emitter.burst.velocity;
            // v1.14 Track 7: a totem's is asked for again each tick, where
            // the player is by then ([`super::Request::totem`]).
            if emitter.age < 3 && emitter.burst.kind != Kind::Totem {
                self.tracking.push_back(emitter);
            }
        }
        let n = self.explosions.len();
        for _ in 0..n {
            let mut e = self.explosions.pop_front().unwrap();
            for _ in 0..6 {
                let pos = e.pos + (random_vec(&mut self.rng) - random_vec(&mut self.rng)) * 4.0;
                let mut p = self.make(Kind::Explosion, pos, DVec3::ZERO);
                p.size = 2.0 * (1.0 - e.age as f32 / 16.0);
                self.pool.spawn(p);
            }
            e.age += 1;
            if e.age < 8 {
                self.explosions.push_back(e);
            }
        }
        // v1.2 Track 7: `GustSeedParticle.tick`: every `delay + 1` ticks
        // three `GUST`s within `scale` of it each way (`r - r`), until its
        // age reaches its lifetime.
        let n = self.gusts.len();
        for _ in 0..n {
            let mut g = self.gusts.pop_front().unwrap();
            let (scale, lifetime, delay) = if g.large { (3.0, 7, 0) } else { (1.0, 3, 2) };
            if g.age.is_multiple_of(delay + 1) {
                for _ in 0..3 {
                    let mut d = || self.rng.next_f64() - self.rng.next_f64();
                    let offset = DVec3::new(d(), d(), d()) * scale;
                    let p = self.make(Kind::Gust, g.pos + offset, DVec3::ZERO);
                    self.pool.spawn(p);
                }
            }
            let age = g.age;
            g.age += 1;
            if age != lifetime {
                self.gusts.push_back(g);
            }
        }
        self.tick_vents(world, setting);
        self.tick_blasts(world, setting);
        // Lava pops emit their own smoke; collect into a bounded stack scratch
        // so spawning cannot invalidate iteration or allocate each tick.
        let mut smoke = [(DVec3::ZERO, DVec3::ZERO); 256];
        let mut count = 0;
        for p in self.pool.iter() {
            if matches!(p.texture, Texture::Sprite(1))
                && p.gravity == 0.75
                && count < smoke.len()
                && self.rng.next_f32() > p.age as f32 / p.lifetime as f32
            {
                smoke[count] = (p.pos, p.velocity);
                count += 1;
            }
        }
        for &(pos, velocity) in &smoke[..count] {
            let mut b = Burst::new(Kind::Smoke, pos, 1);
            b.velocity = velocity;
            self.burst(b, setting);
        }
    }

    pub fn burst(&mut self, b: Burst, setting: Setting) {
        // v1.14 Track 8: some types are made whatever the setting.
        let forced = b.forced || b.kind.overrides_limiter();
        for _ in 0..b.count.min(super::CAPACITY as u16) {
            if !self.accept(setting, forced, b.important) {
                continue;
            }
            let offset = if b.gaussian {
                super::providers::gaussian_vec(&mut self.rng)
            } else {
                random_vec(&mut self.rng) * 2.0 - DVec3::ONE
            };
            let pos = b.pos + offset * b.spread;
            let velocity = if b.velocity_spread == DVec3::ZERO {
                b.velocity
            } else {
                b.velocity
                    + DVec3::new(gaussian(&mut self.rng), gaussian(&mut self.rng), gaussian(&mut self.rng))
                        * b.velocity_spread
            };
            let mut p = self.make(b.kind, pos, velocity);
            if let Some(color) = b.color {
                p.color = color;
            }
            if let Some(detail) = b.detail {
                detail.apply(&mut self.rng, &mut p, velocity);
            }
            self.pool.spawn(p);
        }
    }

    pub(super) fn make(&mut self, kind: Kind, pos: DVec3, velocity: DVec3) -> Particle {
        let rng = &mut self.rng;
        let mut p = Particle::new(pos, Texture::Sprite(kind.sprite()));
        let base_size = 0.1 * rng.range(1.0, 2.0);
        p.size = base_size;
        p.velocity = java_velocity(rng, velocity);
        p.lifetime = (4.0 / rng.range(0.1, 1.0)) as u16;
        p.style = kind;
        match kind {
            Kind::Crit | Kind::MagicCrit => {
                p.friction = 0.7;
                p.gravity = 0.5;
                p.physics = false;
                p.velocity = p.velocity * 0.1 + velocity * 0.4;
                let c = rng.range(0.6, 0.9);
                p.color = [c, c, c, 1.0];
                if kind == Kind::MagicCrit {
                    p.color[0] *= 0.3;
                    p.color[1] *= 0.8;
                }
                p.size *= 0.75;
                p.lifetime = (6.0 / rng.range(0.6, 1.4)) as u16;
            }
            Kind::Flame | Kind::SoulFlame | Kind::Soul => {
                // `FlameParticle.move`: only flames pass through blocks.
                p.physics = kind == Kind::Soul;
                p.friction = 0.96;
                p.velocity = p.velocity * 0.01 + velocity;
                p.pos += (random_vec(rng) - random_vec(rng)) * 0.05;
                p.previous = p.pos;
                p.lifetime = (8.0 / rng.range(0.2, 1.0)) as u16 + 4;
                // `EmissiveRisingParticle`: `scale(1.5F)`. v1.14 Track 8:
                // `soul`'s `Provider` leaves it unlit; only `sculk_soul`'s
                // `EmissiveProvider` glows.
                if kind == Kind::Soul {
                    p.size *= 1.5;
                }
            }
            Kind::Lava => {
                p.gravity = 0.75;
                p.friction = 0.999;
                p.emissive = true;
                p.velocity *= 0.8;
                p.velocity.y = rng.range(0.05, 0.45) as f64;
                p.size *= rng.range(0.2, 2.2);
                p.lifetime = (16.0 / rng.range(0.2, 1.0)) as u16;
            }
            // v1.14 Track 8: plain water's drip lands without a sound.
            Kind::LavaDrip | Kind::WaterDrip | Kind::DrippingWater | Kind::DrippingHoney => {
                // Hang for 40 ticks (gravity 0.06 * 0.02, then *0.02 friction),
                // fall with gravity 0.06, and sit as the landing particle.
                p.motion = Motion::DripHang;
                p.texture = Texture::Cell(super::sheet::Set::Drip, 0);
                p.velocity = DVec3::ZERO;
                p.friction = 0.0196;
                p.lifetime = 40;
                p.successor_lifetime = (64.0 / rng.range(0.2, 1.0)) as u16;
                p.landing_lifetime = (16.0 / rng.range(0.2, 1.0)) as u16;
                // `DripstoneWaterHangProvider`'s (0.2, 0.3, 1).
                p.color = if kind == Kind::LavaDrip { [1.0, 1.0, 0.5, 1.0] } else { [0.2, 0.3, 1.0, 1.0] };
                p.size = 0.05;
                p.collision_size = 0.01;
                p.dripstone = kind == Kind::WaterDrip;
                if kind == Kind::DrippingWater {
                    p.style = Kind::WaterDrip;
                } else if kind == Kind::DrippingHoney {
                    p.style = Kind::LavaDrip;
                    p.honey = true;
                    p.lifetime = 100;
                    p.color = [0.622, 0.508, 0.082, 1.0];
                }
            }
            Kind::Splash | Kind::Rain => {
                p.motion = Motion::Splash;
                p.gravity = if kind == Kind::Rain { 0.06 } else { 0.04 };
                p.collision_size = 0.01;
                p.velocity *= 0.3;
                p.velocity.y = rng.range(0.1, 0.3) as f64;
                if velocity.y == 0.0 && (velocity.x != 0.0 || velocity.z != 0.0) {
                    p.velocity = DVec3::new(velocity.x, 0.1, velocity.z);
                }
                p.color = [0.45, 0.65, 1.0, 1.0];
                p.lifetime = (8.0 / rng.range(0.2, 1.0)) as u16;
                // `sprite.get(random)`.
                let set = super::sheet::Set::Splash;
                p.texture = Texture::Cell(set, rng.next_int(set.frames() as u32) as u8);
            }
            Kind::Bubble | Kind::BubbleColumnUp => {
                // `BubbleParticle` rises 0.002 a tick (`gravity` -0.05 here);
                // `BubbleColumnUpParticle`'s gravity -0.125 lifts it 0.005.
                p.motion = Motion::Bubble;
                p.gravity = if kind == Kind::Bubble { -0.05 } else { -0.125 };
                p.collision_size = 0.02;
                p.friction = 0.85;
                p.size *= rng.range(0.2, 0.8);
                p.velocity = velocity * 0.2 + (random_vec(rng) * 2.0 - DVec3::ONE) * 0.02;
                let span = if kind == Kind::Bubble { 8.0 } else { 40.0 };
                p.lifetime = (span / rng.range(0.2, 1.0)) as u16;
            }
            Kind::CurrentDown => {
                // `WaterCurrentDownParticle`: no physics, 30 to 89 ticks,
                // sinking 0.05 a tick while it spirals.
                p.motion = Motion::CurrentDown { angle: 0.0, radius: 0.5 };
                p.physics = false;
                p.friction = 1.0;
                p.collision_size = 0.02;
                p.size *= rng.range(0.2, 0.8);
                p.velocity = DVec3::new(0.0, -0.05, 0.0);
                p.lifetime = (rng.next_f32() * 60.0) as u16 + 30;
            }
            Kind::Explosion => {
                p.motion = Motion::Stationary;
                p.physics = false;
                p.emissive = true;
                let c = rng.range(0.4, 1.0);
                p.color = [c, c, c, 1.0];
                // `HugeExplosionParticle` reads its motion as how far to shrink.
                p.size = 2.0 * (1.0 - velocity.x as f32 * 0.5);
                p.lifetime = 6 + (rng.next_f32() * 4.0) as u16;
            }
            Kind::Portal => {
                p.motion = Motion::Portal;
                p.physics = false;
                p.velocity = velocity;
                p.size = 0.1 * rng.range(0.5, 0.7);
                let c = rng.range(0.4, 1.0);
                p.color = [c * 0.9, c * 0.3, c, 1.0];
                p.lifetime = 40 + (rng.next_f32() * 10.0) as u16;
            }
            Kind::Nautilus => {
                // `FlyTowardsPositionParticle`, like the glyphs.
                p.texture = Texture::Sheet(Set::Nautilus);
                p.motion = Motion::Glyph;
                p.physics = false;
                p.velocity = velocity;
                p.pos = pos + velocity;
                p.previous = p.pos;
                p.size = 0.1 * rng.range(0.2, 0.7);
                let c = rng.range(0.4, 1.0);
                p.color = [c * 0.9, c * 0.9, c, 1.0];
                p.lifetime = 30 + (rng.next_f32() * 10.0) as u16;
            }
            Kind::Glyph => {
                p.motion = Motion::Glyph;
                p.physics = false;
                p.velocity = velocity;
                p.pos = pos + velocity;
                p.previous = p.pos;
                p.size = 0.1 * rng.range(0.2, 0.7);
                let c = rng.range(0.4, 1.0);
                p.color = [c * 0.9, c * 0.9, c, 1.0];
                p.lifetime = 30 + (rng.next_f32() * 10.0) as u16;
            }
            // v1.14 Track 8: `SpellParticle` as the witch's and the others.
            Kind::Effect => super::providers::spell(rng, &mut p, velocity),
            Kind::DragonBreath => {
                p.physics = false;
                p.friction = 0.96;
                p.velocity = velocity;
                p.color = [rng.range(0.7176471, 0.8745098), 0.0, rng.range(0.8235294, 0.9764706), 1.0];
                p.size *= 0.75;
                p.lifetime = (20.0 / rng.range(0.2, 1.0)) as u16;
            }
            // v0.16 Track B: a rocket's white trail spark (`SparkParticle`
            // keeps the velocity it is given).
            Kind::FireworkSpark => return super::firework::trail_spark(rng, pos, velocity),
            Kind::FireworkFlash => {
                p.texture = Texture::Sheet(Set::Flash);
                p.motion = Motion::Stationary;
                p.physics = false;
                p.emissive = true;
                p.lifetime = 4;
                p.size = 0.0;
            }
            Kind::Note => {
                // NoteParticle: the base random drift at a hundredth plus a 0.2 rise, friction
                // 0.66, no collisions, 1.5 times the base size and six ticks of life.
                p.physics = false;
                p.friction = 0.66;
                p.velocity = java_velocity(rng, DVec3::ZERO) * 0.01 + DVec3::new(0.0, 0.2, 0.0);
                p.size *= 1.5;
                p.lifetime = 6;
            }
            Kind::EndRod => {
                // `EndRodParticle`: the given velocity, gravity 0.0125,
                // friction 0.91, 60–71 ticks, three-quarter size, white.
                p.texture = Texture::Sheet(Set::Spark);
                p.physics = false;
                p.friction = 0.91;
                p.gravity = 0.0125;
                p.velocity = velocity;
                p.size *= 0.75;
                p.lifetime = 60 + (rng.next_f32() * 12.0) as u16;
                p.color = [0.97, 0.97, 0.97, 1.0];
            }
            Kind::Totem => {
                // v1.14 Track 7: `TotemParticle`: the emitter's motion,
                // gravity 1.25 against friction 0.6, 60 to 71 ticks, full
                // bright and fading from halfway
                // (`SimpleAnimatedParticle`), one in four yellow.
                p.texture = Texture::Sheet(Set::Spark);
                p.friction = 0.6;
                p.gravity = 1.25;
                p.velocity = velocity;
                p.size *= 0.75;
                p.lifetime = 60 + rng.next_int(12) as u16;
                p.emissive = true;
                let yellow = rng.next_int(4) == 0;
                let mut r = |low: f32, spread: f32| low + rng.next_f32() * spread;
                p.color = if yellow {
                    [r(0.6, 0.2), r(0.6, 0.3), r(0.0, 0.2), 1.0]
                } else {
                    [r(0.1, 0.2), r(0.4, 0.3), r(0.0, 0.2), 1.0]
                };
            }
            Kind::Heart | Kind::Angry => {
                // `HeartParticle`: the given motion ignored, friction 0.86,
                // no collisions, half as big again as the base size (v1.14
                // Track 8; it was half that before); an angry villager's
                // half a block up.
                p.velocity = java_velocity(rng, DVec3::ZERO) * 0.01 + DVec3::Y * 0.1;
                p.friction = 0.86;
                p.physics = false;
                p.size *= 1.5;
                p.lifetime = 16;
                if kind == Kind::Angry {
                    p.pos.y += 0.5;
                    p.previous = p.pos;
                }
                p.color = if kind == Kind::Heart { [1.0, 0.1, 0.1, 1.0] } else { [1.0; 4] };
            }
            Kind::SweepAttack => {
                // v1.0 second gap round R3: `AttackSweepParticle`: still, no
                // physics, 4 ticks through its eight frames
                // (`setSpriteFromAge`), a grey of 0.4 to 1, quad size 1 (the
                // server sends it with no speed, so `1 - 0 * 0.5`), full
                // bright (`getLightCoords` 15728880).
                p.physics = false;
                p.gravity = 0.0;
                p.friction = 1.0;
                p.velocity = DVec3::ZERO;
                let c = rng.next_f32() * 0.6 + 0.4;
                p.color = [c, c, c, 1.0];
                p.size = 1.0;
                p.lifetime = 4;
                p.emissive = true;
            }
            Kind::HappyVillager | Kind::Composter | Kind::EggCrack => {
                // v1.0 gap Track 2h: `SuspendedTownParticle`: the base
                // random motion and the given one at a fiftieth, no
                // collisions or gravity, 0.99 drag, 0.5 to 1.1 of the base
                // size, white (the colour is the sprite's); a happy
                // villager lives 20 / (0.2..1.0) ticks, a composter's
                // particle 3 to 7 (`ComposterFillProvider`). v1.1 Track 4:
                // an egg crack (`EggCrackProvider`) as a happy villager.
                p.physics = false;
                p.friction = 0.99;
                p.velocity = java_velocity(rng, velocity) * 0.02;
                p.size *= rng.range(0.5, 1.1);
                p.color = [1.0; 4];
                p.lifetime = if kind == Kind::Composter {
                    3 + rng.next_int(5) as u16
                } else {
                    (20.0 / rng.range(0.2, 1.0)) as u16
                };
            }
            Kind::SquidInk | Kind::GlowSquidInk => {
                // v1.2 Track 7: `SquidInkParticle`: the given motion, no
                // collisions or gravity (it sinks 0.0074 a tick in air, in
                // `Particle::tick`), friction 0.92, quad size 0.5, opaque,
                // `0.5 × 12 / (r × 0.8 + 0.2)` ticks, fading from halfway,
                // full bright (`SimpleAnimatedParticle.getLightCoords`).
                p.physics = false;
                p.friction = 0.92;
                p.gravity = 0.0;
                p.velocity = velocity;
                p.size = 0.5;
                p.lifetime = (0.5f32 * 12.0 / (rng.next_f32() * 0.8 + 0.2)) as u16;
                p.color = if kind == Kind::SquidInk { [0.0, 0.0, 0.0, 1.0] } else { [0.2, 0.8, 0.6, 1.0] };
                p.emissive = true;
            }
            Kind::Freezing => {
                // v1.9 Track 3: `FreezingParticle`: its own small drift (the
                // given motion is ignored), a 0.81 quad, `max(0.9 × (int)
                // (32 / (r × 0.8 + 0.2)), 10)` ticks and a spin of
                // `(r - 0.5) × 0.1`, starting at five times that.
                let frame = rng.next_int(FREEZING_SPRITES as u32) as u16;
                p.texture = Texture::Frame(kind.sprite() * 8 + frame);
                let mut drift = || f64::from(rng.next_f32() * 2.0 - 1.0) * 0.01;
                p.velocity = DVec3::new(drift(), drift() * 0.25, drift());
                p.friction = 1.0;
                p.gravity = 0.0;
                p.size *= 0.81;
                let base = (32.0 / (f64::from(rng.next_f32()) * 0.8 + 0.2)) as i32;
                p.lifetime = (base as f32 * 0.9).max(10.0) as u16;
                let rot_speed = (rng.next_f32() - 0.5) * 0.1;
                p.roll = rot_speed * 5.0;
                p.roll_o = p.roll;
                p.motion = Motion::Freezing { rot_speed, landed: false };
            }
            Kind::FallingDust => {
                // v1.10 Track 5: `FallingDustParticle`: still at first (the
                // given motion is ignored), a 0.675 quad, `max(0.9 × (int)
                // (32 / (r × 0.8 + 0.2)), 1)` ticks, a random roll spinning
                // `(r - 0.5) × 0.1` turns a tick, white (snow's map colour)
                // until [`Particle::color`] says otherwise.
                p.velocity = DVec3::ZERO;
                p.friction = 1.0;
                p.gravity = 0.0;
                p.size *= 0.675;
                let base = (32.0 / (f64::from(rng.next_f32()) * 0.8 + 0.2)) as i32;
                p.lifetime = (base as f32 * 0.9).max(1.0) as u16;
                p.color = [1.0; 4];
                let rot_speed = (rng.next_f32() - 0.5) * 0.1;
                p.roll = rng.next_f32() * std::f32::consts::TAU;
                p.roll_o = p.roll;
                p.motion = Motion::FallingDust { rot_speed };
            }
            Kind::Gust => {
                // v1.2 Track 7: `GustParticle`: still, quad size 1, 12 to
                // 15 ticks through its frames, full bright.
                p.motion = Motion::Stationary;
                p.physics = false;
                p.velocity = DVec3::ZERO;
                p.size = 1.0;
                p.lifetime = 12 + rng.next_int(4) as u16;
                p.color = [1.0; 4];
                p.emissive = true;
            }
            Kind::CrimsonSpore | Kind::WarpedSpore => {
                // SuspendedParticle: hangs where it spawns (an eighth lower),
                // no physics or gravity, lifetime 16 / (0.2..1.0) ticks.
                p.physics = false;
                p.friction = 1.0;
                p.pos.y -= 0.125;
                p.previous = p.pos;
                p.size *= rng.range(0.6, 1.2);
                p.lifetime = (16.0 / rng.range(0.2, 1.0)) as u16;
                if kind == Kind::CrimsonSpore {
                    p.velocity = DVec3::new(gaussian(rng) * 1e-6, gaussian(rng) * 1e-4, gaussian(rng) * 1e-6);
                    p.color = [0.9, 0.4, 0.5, 1.0];
                } else {
                    p.velocity = DVec3::new(0.0, rng.next_f32() as f64 * -1.9 * rng.next_f32() as f64 * 0.1, 0.0);
                    p.color = [0.1, 0.1, 0.3, 1.0];
                }
            }
            Kind::Ash | Kind::WhiteAsh => {
                // BaseAshSmokeParticle: the base random drift scaled by
                // (0.1, -0.1, 0.1) plus the provider's velocity, friction 0.96.
                p.physics = false;
                p.friction = 0.96;
                p.velocity = java_velocity(rng, DVec3::ZERO) * DVec3::new(0.1, -0.1, 0.1) + velocity;
                p.size *= 0.75;
                p.lifetime = (20.0 / rng.range(0.2, 1.0)).max(1.0) as u16;
                if kind == Kind::Ash {
                    p.gravity = 0.1;
                    let c = rng.next_f32() * 0.5;
                    p.color = [c, c, c, 1.0];
                } else {
                    p.gravity = 0.0125;
                    p.color = [0.729_411_8, 0.694_117_67, 0.760_784_3, 1.0];
                }
            }
            // v1.14 Track 8.
            _ => super::providers::own(rng, &mut p, kind, velocity),
        }
        if matches!(kind, Kind::Crit | Kind::MagicCrit | Kind::DamageIndicator) {
            p.age = 1;
            p.velocity.y -= 0.02;
            p.pos += p.velocity;
            p.velocity *= 0.7;
            p.color[1] *= 0.96;
            p.color[2] *= 0.9;
        }
        p
    }

    /// v1.12 Track 6: `block_marker`, `dust_pillar` and `block_crumble`.
    /// `TerrainParticle.createTerrainParticle` draws nothing for air or a
    /// moving piston; `block_marker`'s type overrides the particle limiter
    /// (`ParticleType(true)`), so the particles setting never drops it.
    pub(super) fn block_option(&mut self, kind: BlockOption, pos: DVec3, vel: DVec3, block: Block, setting: Setting) {
        let forced = kind == BlockOption::Marker;
        if block == Block::AIR || block == crate::world::redstone_blocks::MOVING || !self.accept(setting, forced, false)
        {
            return;
        }
        let origin = pos.floor();
        let p = match kind {
            // `BlockMarker`: the block's particle sprite, whole, half a block
            // across, still for 80 ticks with no gravity or collision.
            BlockOption::Marker => {
                let mut p = Particle::new(pos, Texture::Block(block));
                p.origin = origin;
                p.motion = Motion::Stationary;
                p.physics = false;
                p.gravity = 0.0;
                p.velocity = DVec3::ZERO;
                p.size = 0.5;
                p.lifetime = 80;
                p.color = [1.0; 4];
                p
            }
            // `DustPillarProvider`: `setParticleSpeed(gauss / 30, yAux +
            // gauss / 2, gauss / 30)`, 20 to 39 ticks.
            BlockOption::Pillar => {
                let mut p = self.terrain(pos, origin, block, vel);
                let (gx, gy, gz) = (gaussian(&mut self.rng), gaussian(&mut self.rng), gaussian(&mut self.rng));
                p.velocity = DVec3::new(gx / 30.0, vel.y + gy / 2.0, gz / 30.0);
                p.lifetime = 20 + self.rng.next_int(20) as u16;
                p
            }
            // `CrumblingProvider`: still, 1 to 10 ticks.
            BlockOption::Crumble => {
                let mut p = self.terrain(pos, origin, block, vel);
                p.velocity = DVec3::ZERO;
                p.lifetime = 1 + self.rng.next_int(10) as u16;
                p
            }
        };
        self.pool.spawn(p);
    }

    pub(super) fn terrain(&mut self, pos: DVec3, origin: DVec3, block: Block, velocity: DVec3) -> Particle {
        let mut p = Particle::new(pos, Texture::Block(block));
        p.origin = origin;
        p.gravity = 1.0;
        p.color = [0.6, 0.6, 0.6, 1.0];
        p.size = 0.05 * self.rng.range(1.0, 2.0);
        p.velocity = java_velocity(&mut self.rng, velocity);
        p.lifetime = (4.0 / self.rng.range(0.1, 1.0)) as u16;
        let u = self.rng.range(0.0, 0.75);
        let v = self.rng.range(0.0, 0.75);
        p.uv = [u + 0.25, v, u, v + 0.25];
        p
    }

    /// v1.0 gap Track 2g: `BreakingItemParticle` (`ItemParticleOption`):
    /// the particle's own random velocity cut to a tenth plus `vel`,
    /// gravity 1, half the usual size, white, and a random quarter of the
    /// item's sprite (`uo`, `vo` up to 3 of 4); block items show their
    /// block's particle texture.
    pub(super) fn item_particle(&mut self, pos: DVec3, vel: DVec3, item: crate::item::Item) {
        if let Some(texture) = picture(item) {
            self.crumb(pos, Some(vel), texture, [1.0; 4]);
        }
    }

    /// `BreakingItemParticle.SlimeProvider` and `CobwebProvider`: a crumb of
    /// `item` that flies off its own way.
    pub(super) fn fling(&mut self, pos: DVec3, item: crate::item::Item) {
        if let Some(texture) = picture(item) {
            self.crumb(pos, None, texture, [1.0; 4]);
        }
    }

    /// `BreakingItemParticle` of `texture`, in `color`: a tenth of a
    /// particle's own motion and `vel`, or all of its own.
    pub(super) fn crumb(&mut self, pos: DVec3, vel: Option<DVec3>, texture: Texture, color: [f32; 4]) {
        let mut p = Particle::new(pos, texture);
        p.color = color;
        p.gravity = 1.0;
        p.size = 0.05 * self.rng.range(1.0, 2.0);
        let own = java_velocity(&mut self.rng, DVec3::ZERO);
        p.velocity = vel.map_or(own, |vel| own * 0.1 + vel);
        p.lifetime = (4.0 / self.rng.range(0.1, 1.0)) as u16;
        let u = self.rng.next_f32() * 3.0 / 4.0;
        let v = self.rng.next_f32() * 3.0 / 4.0;
        p.uv = [u + 0.25, v, u, v + 0.25];
        self.pool.spawn(p);
    }

    fn break_block(&mut self, cell: IVec3, block: Block, world: &World) {
        if block == Block::AIR || block.is_fluid() || block.is_nether_portal() {
            return;
        }
        // Selection boxes preserve stairs/slabs/doors and 64 crumbs for a cube.
        let neighbour = |side: crate::world::block::Facing| world.get_block(cell + side.offset()).unwrap_or(Block::AIR);
        let boxes = if crate::world::wall_torches::is_torch(block) || crate::world::petals::state(block).is_some() {
            // v1.14 Track 1: a torch's or a flower bed's own shape
            // (`ClientLevel.addDestroyBlockEffect`'s `getShape`), which is
            // much less than its cell.
            crate::world::shape::outline(block, neighbour, Block::AIR)
        } else if block.kind() == crate::world::block::RenderKind::Shaped {
            let below = world.get_block(cell - IVec3::Y).unwrap_or(Block::AIR);
            let boxes = crate::world::shape::shape(block, neighbour, below);
            // v0.16 Track B: blocks drawn only as models (shulker boxes)
            // crumble from their outline.
            if boxes.is_empty() { crate::world::shape::outline(block, neighbour, below) } else { boxes }
        } else {
            crate::world::shape::Boxes::from_box(crate::world::shape::Box16 {
                min: [0; 3],
                max: [16, (block.height() * 16.0) as u8, 16],
            })
        };
        for bx in boxes.as_slice() {
            let min = DVec3::from_array(bx.min.map(|v| v as f64 / 16.0));
            let size = DVec3::from_array(bx.max.map(|v| v as f64 / 16.0)) - min;
            let counts = (size / 0.25).ceil().max(DVec3::splat(2.0)).as_ivec3();
            for x in 0..counts.x {
                for y in 0..counts.y {
                    for z in 0..counts.z {
                        let fraction = DVec3::new(
                            (x as f64 + 0.5) / counts.x as f64,
                            (y as f64 + 0.5) / counts.y as f64,
                            (z as f64 + 0.5) / counts.z as f64,
                        );
                        let pos = cell.as_dvec3() + min + fraction * size;
                        let p = self.terrain(pos, cell.as_dvec3(), block, fraction - DVec3::splat(0.5));
                        self.pool.spawn(p);
                    }
                }
            }
        }
    }

    fn hit_block(&mut self, cell: IVec3, block: Block, face: IVec3, world: &World) {
        let (min, max) = world.outline(cell);
        let min = DVec3::from_array(min.map(|v| v as f64));
        let max = DVec3::from_array(max.map(|v| v as f64));
        let mut pos =
            cell.as_dvec3() + min + DVec3::splat(0.1) + random_vec(&mut self.rng) * (max - min - DVec3::splat(0.2));
        for axis in 0..3 {
            if face[axis] > 0 {
                pos[axis] = cell[axis] as f64 + max[axis] + 0.1;
            }
            if face[axis] < 0 {
                pos[axis] = cell[axis] as f64 + min[axis] - 0.1;
            }
        }
        let mut p = self.terrain(pos, cell.as_dvec3(), block, DVec3::ZERO);
        p.velocity.x *= 0.2;
        p.velocity.z *= 0.2;
        p.velocity.y = (p.velocity.y - 0.1) * 0.2 + 0.1;
        p.size *= 0.6;
        p.collision_size *= 0.6;
        self.pool.spawn(p);
    }
}

pub fn random_vec(rng: &mut Rng) -> DVec3 {
    DVec3::new(rng.next_f32() as f64, rng.next_f32() as f64, rng.next_f32() as f64)
}

/// `spawnParticleInBlock`'s height: a whole block over air, else the
/// block's shape's top.
fn in_block_height(world: &World, cell: IVec3) -> f64 {
    if world.get_block(cell).is_none_or(|b| b == Block::AIR) {
        return 1.0;
    }
    f64::from(world.outline(cell).1[1])
}

pub(super) fn java_velocity(rng: &mut Rng, supplied: DVec3) -> DVec3 {
    let v = supplied + (random_vec(rng) * 2.0 - DVec3::ONE) * 0.4;
    let speed = (rng.next_f32() + rng.next_f32() + 1.0) as f64 * 0.15 * 0.4;
    v.normalize_or(DVec3::Y) * speed + DVec3::Y * 0.1
}

pub(super) fn gaussian(rng: &mut Rng) -> f64 {
    let radius = (-2.0 * (1.0 - rng.next_f32() as f64).ln()).sqrt();
    radius * (std::f64::consts::TAU * rng.next_f32() as f64).cos()
}

/// The picture crumbs of `item` are cut from: its icon, or the block it is
/// drawn from.
fn picture(item: crate::item::Item) -> Option<Texture> {
    match item.icon_layer() {
        Some(layer) => Some(Texture::Item(layer)),
        None => item.block().filter(|&b| b != Block::AIR).map(Texture::Block),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn world() -> World {
        World::new_headless(std::sync::Arc::new(crate::world::terrain::Generator::new(42)), Default::default(), 2)
    }

    /// v1.14 Track 1: `ClientLevel.addDestroyBlockEffect` breaks up the
    /// block's shape, two crumbs at least each way: a torch's thin stick on
    /// the floor or its wall, and the quarter one petal lies in.
    #[test]
    fn torches_and_petals_crumble_from_their_own_shape() {
        use crate::world::{
            block::Facing, nether_biome_blocks::SOUL_TORCH, overworld_blocks::PINK_PETALS, petals, wall_torches,
        };
        let w = world();
        let cell = IVec3::new(8, 70, 8);
        let quarter = petals::block(PINK_PETALS, Facing::North, 1);
        for (block, crumbs, min, max) in [
            (Block::TORCH, 12, [6.0, 0.0, 6.0], [10.0, 10.0, 10.0]),
            (SOUL_TORCH, 12, [6.0, 0.0, 6.0], [10.0, 10.0, 10.0]),
            (wall_torches::block(false, Facing::North), 12, [5.0, 3.0, 11.0], [11.0, 13.0, 16.0]),
            (wall_torches::block(true, Facing::East), 12, [0.0, 3.0, 5.0], [5.0, 13.0, 11.0]),
            (quarter, 8, [0.0, 0.0, 0.0], [8.0, 3.0, 8.0]),
            (PINK_PETALS, 32, [0.0, 0.0, 0.0], [16.0, 3.0, 16.0]),
        ] {
            let mut system = System::new(9);
            system.request(Request::Break { cell, block }, Setting::All, &w);
            let at: Vec<DVec3> = system.pool.iter().map(|p| (p.pos - cell.as_dvec3()) * 16.0).collect();
            assert_eq!(at.len(), crumbs, "{block:?}");
            for p in at {
                let within = p.cmpge(DVec3::from_array(min)).all() && p.cmple(DVec3::from_array(max)).all();
                assert!(within, "{block:?} {p}");
            }
        }
    }

    /// v1.12 Track 7: `FallingDustParticle.getQuadSize` grows the dust from
    /// nothing over its first 32nd of life, as a crit's does; a still
    /// particle (the end rod's) keeps its size.
    #[test]
    fn falling_dust_grows_over_its_first_32nd() {
        assert_eq!(Kind::FallingDust.life_scale(0.0), 0.0);
        assert_eq!(Kind::FallingDust.life_scale(1.0 / 64.0), 0.5);
        assert_eq!(Kind::FallingDust.life_scale(1.0 / 32.0), 1.0);
        assert_eq!(Kind::FallingDust.life_scale(0.9), 1.0);
        assert_eq!(Kind::Crit.life_scale(1.0 / 64.0), 0.5);
        assert_eq!(Kind::EndRod.life_scale(0.0), 1.0);
    }

    /// v1.0 gap Track 2g: `BreakingItemParticle`: an item's sprite from the
    /// item icon array, a quarter of it, gravity 1, half size, white, its
    /// motion a tenth of the base plus the given velocity; a block item
    /// shows its block; Minimal drops them.
    #[test]
    fn item_particles_take_a_quarter_of_the_sprite() {
        let world = world();
        let mut system = System::new(3);
        let vel = DVec3::new(0.0, 0.2, 0.0);
        for _ in 0..20 {
            system.request(
                Request::Item { pos: DVec3::new(0.0, 150.0, 0.0), vel, item: crate::item::Item::SNOWBALL },
                Setting::All,
                &world,
            );
        }
        let layer = crate::item::Item::SNOWBALL.icon_layer().unwrap();
        let mut n = 0;
        for p in system.pool.iter() {
            assert!(matches!(p.texture, Texture::Item(l) if l == layer));
            assert_eq!((p.gravity, p.color), (1.0, [1.0; 4]));
            assert!((0.05..=0.1).contains(&p.size));
            assert!((p.uv[0] - p.uv[2] - 0.25).abs() < 1e-6 && (p.uv[3] - p.uv[1] - 0.25).abs() < 1e-6);
            assert!(p.uv[2] >= 0.0 && p.uv[0] <= 1.0);
            // A tenth of at most 0.06 across plus 0.1 up, and the given 0.2.
            assert!((p.velocity - vel).length() <= 0.03, "{}", p.velocity);
            n += 1;
        }
        assert_eq!(n, 20);
        let mut system = System::new(3);
        system.request(
            Request::Item { pos: DVec3::new(0.0, 150.0, 0.0), vel, item: crate::item::Item::from(Block::STONE) },
            Setting::All,
            &world,
        );
        assert!(system.pool.iter().all(|p| matches!(p.texture, Texture::Block(Block::STONE))));
        // v1.13 Track 8: an item drawn from a block layer (an End crystal, a
        // mod's items) crumbles into that picture, not the first icon.
        let mut system = System::new(3);
        let crystal = crate::entity::crystal::END_CRYSTAL;
        let layer = crystal.icon_layer().unwrap();
        assert!(layer < crate::world::block::tex::ITEM_BASE);
        system.request(Request::Item { pos: DVec3::new(0.0, 150.0, 0.0), vel, item: crystal }, Setting::All, &world);
        assert_eq!(system.pool.iter().count(), 1);
        assert!(system.pool.iter().all(|p| matches!(p.texture, Texture::Item(l) if l == layer)));
        let mut system = System::new(3);
        system.request(
            Request::Item { pos: DVec3::ZERO, vel, item: crate::item::Item::SNOWBALL },
            Setting::Minimal,
            &world,
        );
        assert_eq!(system.pool.iter().count(), 0);
    }

    #[test]
    fn full_cube_break_has_64_quarter_texture_crumbs() {
        let mut system = System::new(1);
        system.request(Request::Break { cell: IVec3::new(0, 150, 0), block: Block::STONE }, Setting::Minimal, &world());
        assert_eq!(system.pool.iter().count(), 64);
        for p in system.pool.iter() {
            assert_eq!(p.gravity, 1.0);
            assert!((p.uv[0] - p.uv[2] - 0.25).abs() < 1e-6);
            assert!((p.uv[3] - p.uv[1] - 0.25).abs() < 1e-6);
            assert!(p.pos.cmpge(DVec3::new(0.0, 150.0, 0.0)).all());
            assert!((4..=39).contains(&p.lifetime));
        }
    }

    #[test]
    fn settings_match_java_filter_probabilities_and_override() {
        let mut system = System::new(2);
        for _ in 0..100 {
            assert!(system.accept(Setting::All, false, false));
            assert!(!system.accept(Setting::Minimal, false, false));
            assert!(system.accept(Setting::Minimal, true, false));
        }
        let decreased = (0..3000).filter(|_| system.accept(Setting::Decreased, false, false)).count();
        assert!((1850..2150).contains(&decreased), "{decreased}");
        let rescued = (0..3000).filter(|_| system.accept(Setting::Minimal, false, true)).count();
        assert!((140..260).contains(&rescued), "{rescued}");
    }

    #[test]
    fn explosion_emitter_spawns_six_per_tick_for_eight_ticks() {
        let mut system = System::new(3);
        let world = world();
        system.request(Request::Explosion { pos: DVec3::Y * 150.0, large: true }, Setting::Minimal, &world);
        for _ in 0..8 {
            system.tick(&world, Setting::Minimal);
        }
        assert!(system.explosions.is_empty());
        assert!(system.pool.iter().count() <= 48);
        assert!(system.pool.iter().all(|p| p.emissive && p.motion == Motion::Stationary));
    }

    /// v1.2 Track 7: `GustSeedParticle`: the large emitter (`3.0, 7, 0`)
    /// makes three gusts a tick for eight ticks within 3 blocks each way,
    /// the small one (`1.0, 3, 2`) three at its first and fourth ticks
    /// within 1; they override the limiter, stand still, last 12 to 15
    /// ticks and are full bright.
    #[test]
    fn gust_emitters_follow_javas_seeds() {
        let world = world();
        for (large, count, reach) in [(true, 24, 3.0), (false, 6, 1.0)] {
            let mut system = System::new(9);
            let at = DVec3::new(0.5, 150.0, 0.5);
            system.request(Request::GustEmitter { pos: at, large }, Setting::Minimal, &world);
            for _ in 0..12 {
                system.tick(&world, Setting::Minimal);
            }
            assert!(system.gusts.is_empty());
            let gusts: Vec<_> = system.pool.iter().filter(|p| p.style == Kind::Gust).collect();
            assert_eq!(gusts.len(), count, "large {large}");
            for p in gusts {
                assert!((p.pos - at).abs().max_element() <= reach);
                assert!(p.emissive && p.motion == Motion::Stationary && p.size == 1.0);
                assert!((12..=15).contains(&p.lifetime));
            }
        }
    }

    /// v1.2 Track 7: `SquidInkParticle`: the motion it was sent with,
    /// friction 0.92, quad size 0.5, `6 / (r × 0.8 + 0.2)` ticks, black (or
    /// the glow squid's 0.2, 0.8, 0.6), sinking 0.0074 a tick in air but not
    /// in water, and fading from halfway.
    #[test]
    fn squid_ink_moves_sinks_and_fades_as_javas() {
        let mut system = System::new(5);
        let v = DVec3::new(0.01, -0.12, 0.03);
        for kind in [Kind::SquidInk, Kind::GlowSquidInk] {
            let p = system.make(kind, DVec3::new(0.5, 5.5, 0.5), v);
            assert_eq!(p.velocity, v);
            assert!((6..=30).contains(&p.lifetime), "{}", p.lifetime);
            assert!(p.emissive && !p.physics && p.size == 0.5);
            assert_eq!(p.color, if kind == Kind::SquidInk { [0.0, 0.0, 0.0, 1.0] } else { [0.2, 0.8, 0.6, 1.0] });
        }
        let mut grid = crate::physics::test_util::Grid::flat(0);
        grid.set(IVec3::new(0, 5, 0), Block::WATER);
        let mut wet = system.make(Kind::SquidInk, DVec3::new(0.5, 5.5, 0.5), DVec3::ZERO);
        let mut dry = system.make(Kind::SquidInk, DVec3::new(0.5, 9.5, 0.5), DVec3::ZERO);
        wet.lifetime = 20;
        dry.lifetime = 20;
        assert!(wet.tick(&grid) && dry.tick(&grid));
        assert_eq!(wet.velocity, DVec3::ZERO, "no sinking in water");
        assert!((dry.velocity.y + 0.0074).abs() < 1e-12, "{}", dry.velocity.y);
        for _ in 0..14 {
            dry.tick(&grid);
        }
        // Age 15 of 20: `1 - (15 - 10) / 20`.
        assert!((dry.color[3] - 0.75).abs() < 1e-6, "{}", dry.color[3]);
    }

    #[test]
    fn crit_emitter_has_three_ticks_and_obeys_minimal() {
        let mut system = System::new(4);
        let world = world();
        system.request(Request::Tracking(Burst::new(Kind::Crit, DVec3::Y * 150.0, 16)), Setting::Minimal, &world);
        for _ in 0..3 {
            system.tick(&world, Setting::Minimal);
        }
        assert!(system.tracking.is_empty());
        assert_eq!(system.pool.iter().count(), 0);
    }

    #[test]
    fn portal_and_glyph_lifetimes_and_paths() {
        let mut system = System::new(5);
        let portal = system.make(Kind::Portal, DVec3::ZERO, DVec3::X);
        assert!((40..=49).contains(&portal.lifetime));
        assert_eq!(portal.motion, Motion::Portal);
        let glyph = system.make(Kind::Glyph, DVec3::ZERO, DVec3::X * 2.0);
        assert!((30..=39).contains(&glyph.lifetime));
        assert_eq!(glyph.pos, DVec3::X * 2.0);
    }

    #[test]
    fn smoke_is_small_and_dark_and_large_smoke_is_bigger() {
        let mut system = System::new(11);
        for _ in 0..32 {
            let smoke = system.make(Kind::Smoke, DVec3::ZERO, DVec3::ZERO);
            // `random × 0.3` (`BaseAshSmokeParticle`).
            assert!((0.0..=0.3).contains(&smoke.color[0]), "{}", smoke.color[0]);
            assert!((8..=40).contains(&smoke.lifetime), "{}", smoke.lifetime);
            assert!((smoke.color[0] - smoke.color[1]).abs() < 1e-6);
            assert!((smoke.color[1] - smoke.color[2]).abs() < 1e-6);
            assert!((0.07..0.16).contains(&smoke.size), "{}", smoke.size);
            assert_eq!(smoke.friction, 0.96);
            assert!((smoke.gravity + 0.1).abs() < 1e-6);
            let large = system.make(Kind::LargeSmoke, DVec3::ZERO, DVec3::ZERO);
            assert!((0.0..=0.3).contains(&large.color[0]));
            assert!((20..=100).contains(&large.lifetime), "{}", large.lifetime);
            assert!((0.18..0.38).contains(&large.size), "{}", large.size);
            // It keeps its size; its sprites are what shrink.
            assert_eq!((large.style.life_scale(0.05), large.style.life_scale(0.9)), (1.0, 1.0));
        }
    }

    #[test]
    fn nether_ambient_particles_follow_java_providers() {
        let mut system = System::new(12);
        for _ in 0..64 {
            let crimson = system.make(Kind::CrimsonSpore, DVec3::Y * 10.0, DVec3::ZERO);
            assert_eq!(crimson.color, [0.9, 0.4, 0.5, 1.0]);
            assert!(!crimson.physics && crimson.gravity == 0.0 && crimson.friction == 1.0);
            assert!((crimson.pos.y - 9.875).abs() < 1e-9, "spores start an eighth lower");
            assert!((16..=80).contains(&crimson.lifetime), "{}", crimson.lifetime);
            assert!(crimson.velocity.length() < 1e-3, "spores hang in the air");
            let warped = system.make(Kind::WarpedSpore, DVec3::ZERO, DVec3::ZERO);
            assert!(warped.velocity.y <= 0.0 && warped.velocity.y > -0.2 && warped.color == [0.1, 0.1, 0.3, 1.0]);
            let ash = system.make(Kind::Ash, DVec3::ZERO, DVec3::ZERO);
            assert!(ash.color[0] <= 0.5 && ash.gravity == 0.1 && ash.friction == 0.96);
            let white = system.make(Kind::WhiteAsh, DVec3::ZERO, DVec3::new(-0.05, -0.1, -0.05));
            assert!(white.gravity == 0.0125 && white.color[2] > white.color[1]);
            assert!(white.velocity.y < 0.0, "white ash drifts down");
            let soul = system.make(Kind::SoulFlame, DVec3::ZERO, DVec3::ZERO);
            assert!(matches!(soul.texture, Texture::Sprite(14)));
        }
        for kind in [Kind::CrimsonSpore, Kind::WarpedSpore, Kind::Ash, Kind::WhiteAsh] {
            assert_eq!(kind.sprite(), 13);
        }
    }

    #[test]
    fn shattered_eye_draws_eighty_portal_particles() {
        let mut system = System::new(9);
        let world = world();
        let pos = DVec3::new(10.0, 80.0, 10.0);
        system.request(Request::EyeBreak { pos }, Setting::Minimal, &world);
        assert_eq!(system.pool.iter().count(), 0);
        system.request(Request::EyeBreak { pos }, Setting::All, &world);
        let particles: Vec<_> = system.pool.iter().filter(|p| p.style == Kind::Portal).collect();
        assert_eq!(particles.len(), 80);
        assert!(particles.iter().any(|p| (p.pos - pos).with_y(0.0).length() > 4.5));
    }
}
