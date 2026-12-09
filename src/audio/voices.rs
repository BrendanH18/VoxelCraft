//! Creature voices and combat sounds: mob calls, hurt cries and death
//! sounds, the player's "oof" and the thud of a melee hit.
//!
//! Voiced sounds use a tiny source-filter model: a band-limited sawtooth
//! "glottis" with a pitch contour, jitter and breath noise, run through
//! three parallel formant band-passes (the vowel). Skeletons and spiders
//! are made of clicks and hisses instead.

use super::dsp::{self, Biquad, Mode, RATE, Rng, add_mode, crackle, mix_into, noise, samples};
use super::source::SoundSource;

/// Who is making the sound.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Voice {
    Pig,
    Cow,
    Sheep,
    Chicken,
    Zombie,
    Skeleton,
    Creeper,
    Spider,
    Enderman,
    Blaze,
    Slime,
    Ghast,
    Witch,
    Villager,
    Piglin,
    Hoglin,
    Strider,
    Fish,
    Squid,
    Dolphin,
    Axolotl,
    Guardian,
    Cat,
    Pillager,
    Wolf,
    Fox,
    Parrot,
    Rabbit,
    Goat,
    Horse,
    Bee,
    Bat,
    Frog,
    PolarBear,
    Panda,
    Armadillo,
    Ocelot,
    Sniffer,
    Creaking,
    Allay,
    /// v0.16 Track C.
    Breeze,
    /// v0.14 (MOBN-26): `entity.endermite.ambient`, `.hurt` and `.death`.
    Endermite,
    /// v0.15 Track A: `entity.vindicator.*`, `entity.evoker.*`,
    /// `entity.vex.*`, `entity.ravager.*` and `entity.illusioner.*`.
    Vindicator,
    Evoker,
    Vex,
    Ravager,
    Illusioner,
    /// v0.15 Track C: `entity.happy_ghast.*` (ghastlings pitch it up).
    HappyGhast,
    /// v0.15 Track C: `entity.nautilus.*`.
    Nautilus,
    /// v0.15 Track C: `entity.zombie_nautilus.*`.
    ZombieNautilus,
    /// v0.15 Track C: `entity.camel_husk.*`.
    CamelHusk,
    /// v0.15 Track C: `entity.parched.*`.
    Parched,
    /// v0.16 Track C: `entity.wither.*`.
    Wither,
    /// v0.16 Track A: `entity.shulker.*`.
    Shulker,
    /// v0.16 Track D: `entity.sulfur_cube.hurt`/`death` (and the small
    /// cube's, pitched up). It has no ambient call.
    SulfurCube,
    /// v1.0 final Track F4: the mobs that borrowed another's voice get
    /// their own (`entity.iron_golem.*`, `entity.llama.*`, `entity.camel.*`,
    /// `entity.snow_golem.*`, `entity.phantom.*`, `entity.silverfish.*`,
    /// `entity.turtle.*` and the hatchling's `entity.turtle.*_baby`).
    IronGolem,
    Llama,
    Camel,
    SnowGolem,
    Phantom,
    Silverfish,
    Turtle,
    BabyTurtle,
    /// v1.0 final Track F4: kin's calls made their own
    /// ([`super::creatures::kin`]), for mobs with their own Java events.
    Husk,
    Drowned,
    ZombieVillager,
    ZombifiedPiglin,
    Stray,
    Bogged,
    WitherSkeleton,
    MagmaCube,
    WanderingTrader,
    SkeletonHorse,
    ZombieHorse,
    Donkey,
    Mule,
    PiglinBrute,
    Zoglin,
    GlowSquid,
    ElderGuardian,
    /// R11b: 26.3's sound variants (`cow_sound_variant`, `pig_sound_variant`,
    /// `chicken_sound_variant`): `entity.cow_moody.*`, `entity.pig_big.*`,
    /// `entity.pig_mini.*` and `entity.chicken_picky.*`, original sounds
    /// made from the classic voices.
    CowMoody,
    PigBig,
    PigMini,
    ChickenPicky,
    /// v1.0 second gap round R16: the fish that shared cod's voice
    /// (`entity.salmon.*`, `entity.tropical_fish.*`, `entity.puffer_fish.*`
    /// and `entity.tadpole.*`), and the babies with their own sound sets
    /// (`entity.baby_pig.*`, `baby_chicken`, `baby_wolf`, `baby_cat`,
    /// `baby_horse`, `baby_nautilus`, and the polar bear cub's
    /// `ambient_baby`).
    Salmon,
    TropicalFish,
    Pufferfish,
    Tadpole,
    BabyPig,
    BabyChicken,
    BabyWolf,
    BabyCat,
    BabyHorse,
    BabyNautilus,
    BabyPolarBear,
    /// v1.0 second gap round R16: tiny slimes' and magma cubes' own cries
    /// (`entity.slime.hurt_small`, `death_small`, and the magma cube's).
    SlimeSmall,
    MagmaCubeSmall,
    /// v1.9 Track 4: Java 26.4's `entity.frostbite.*`, an original kin of
    /// the zombie's voice under a frost layer.
    Frostbite,
}

/// What kind of sound a voice makes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Call {
    /// Idle noises (oinks, moos, groans).
    Ambient,
    Hurt,
    Death,
}

impl Voice {
    pub const ALL: [Voice; 98] = [
        Voice::Pig,
        Voice::Cow,
        Voice::Sheep,
        Voice::Chicken,
        Voice::Zombie,
        Voice::Skeleton,
        Voice::Creeper,
        Voice::Spider,
        Voice::Enderman,
        Voice::Blaze,
        Voice::Slime,
        Voice::Ghast,
        Voice::Witch,
        Voice::Villager,
        Voice::Piglin,
        Voice::Hoglin,
        Voice::Strider,
        Voice::Fish,
        Voice::Squid,
        Voice::Dolphin,
        Voice::Axolotl,
        Voice::Guardian,
        Voice::Cat,
        Voice::Pillager,
        Voice::Wolf,
        Voice::Fox,
        Voice::Parrot,
        Voice::Rabbit,
        Voice::Goat,
        Voice::Horse,
        Voice::Bee,
        Voice::Bat,
        Voice::Frog,
        Voice::PolarBear,
        Voice::Panda,
        Voice::Armadillo,
        Voice::Ocelot,
        Voice::Sniffer,
        Voice::Creaking,
        Voice::Allay,
        Voice::Breeze,
        Voice::Endermite,
        Voice::Vindicator,
        Voice::Evoker,
        Voice::Vex,
        Voice::Ravager,
        Voice::Illusioner,
        Voice::HappyGhast,
        Voice::Nautilus,
        Voice::ZombieNautilus,
        Voice::CamelHusk,
        Voice::Parched,
        Voice::Wither,
        Voice::Shulker,
        Voice::SulfurCube,
        Voice::IronGolem,
        Voice::Llama,
        Voice::Camel,
        Voice::SnowGolem,
        Voice::Phantom,
        Voice::Silverfish,
        Voice::Turtle,
        Voice::BabyTurtle,
        Voice::Husk,
        Voice::Drowned,
        Voice::ZombieVillager,
        Voice::ZombifiedPiglin,
        Voice::Stray,
        Voice::Bogged,
        Voice::WitherSkeleton,
        Voice::MagmaCube,
        Voice::WanderingTrader,
        Voice::SkeletonHorse,
        Voice::ZombieHorse,
        Voice::Donkey,
        Voice::Mule,
        Voice::PiglinBrute,
        Voice::Zoglin,
        Voice::GlowSquid,
        Voice::ElderGuardian,
        Voice::CowMoody,
        Voice::PigBig,
        Voice::PigMini,
        Voice::ChickenPicky,
        Voice::Salmon,
        Voice::TropicalFish,
        Voice::Pufferfish,
        Voice::Tadpole,
        Voice::BabyPig,
        Voice::BabyChicken,
        Voice::BabyWolf,
        Voice::BabyCat,
        Voice::BabyHorse,
        Voice::BabyNautilus,
        Voice::BabyPolarBear,
        Voice::SlimeSmall,
        Voice::MagmaCubeSmall,
        Voice::Frostbite,
    ];

    /// The category the creature plays in: `Monster`, `Ghast`, `Hoglin` and
    /// the slimes override `Entity.getSoundSource` to `HOSTILE`; every other
    /// mob uses the default `NEUTRAL`.
    pub fn source(self) -> SoundSource {
        match self {
            Voice::Creaking
            | Voice::Breeze
            | Voice::Endermite
            | Voice::Vindicator
            | Voice::Evoker
            | Voice::Vex
            | Voice::Ravager
            | Voice::Illusioner
            | Voice::Parched
            | Voice::Wither
            | Voice::Shulker
            | Voice::Zombie
            | Voice::Skeleton
            | Voice::Creeper
            | Voice::Spider
            | Voice::Enderman
            | Voice::Blaze
            | Voice::Slime
            | Voice::Ghast
            | Voice::Witch
            | Voice::Piglin
            | Voice::Hoglin
            | Voice::Guardian
            | Voice::Pillager
            // `Phantom.getSoundSource` is HOSTILE; the silverfish is a `Monster`.
            | Voice::Phantom
            | Voice::Silverfish
            | Voice::Husk
            | Voice::Drowned
            | Voice::ZombieVillager
            | Voice::ZombifiedPiglin
            | Voice::Stray
            | Voice::Bogged
            | Voice::WitherSkeleton
            | Voice::MagmaCube
            | Voice::SlimeSmall
            | Voice::MagmaCubeSmall
            | Voice::PiglinBrute
            | Voice::Zoglin
            | Voice::ElderGuardian
            | Voice::Frostbite
            => SoundSource::Hostile,
            Voice::Sniffer
            | Voice::Allay
            | Voice::Bat
            | Voice::Frog
            | Voice::PolarBear
            | Voice::Panda
            | Voice::Armadillo
            | Voice::Ocelot
            // `SulfurCube.getSoundSource` is NEUTRAL.
            | Voice::SulfurCube => SoundSource::Neutral,
            Voice::Pig
            | Voice::Cow
            | Voice::Sheep
            | Voice::Chicken
            | Voice::Villager
            | Voice::Strider
            | Voice::Fish
            | Voice::Squid
            | Voice::Dolphin
            | Voice::Axolotl
            | Voice::Cat
            | Voice::Wolf
            | Voice::Fox
            | Voice::Parrot
            | Voice::Rabbit
            | Voice::Goat
            | Voice::Horse
            | Voice::Bee
            // `HappyGhast.getSoundSource` is NEUTRAL; nautiluses and camel
            // husks are animals.
            | Voice::HappyGhast
            | Voice::Nautilus
            | Voice::ZombieNautilus
            | Voice::CamelHusk
            // Golems and the animals keep the default NEUTRAL.
            | Voice::IronGolem
            | Voice::Llama
            | Voice::Camel
            | Voice::SnowGolem
            | Voice::Turtle
            | Voice::BabyTurtle
            | Voice::WanderingTrader
            | Voice::SkeletonHorse
            | Voice::ZombieHorse
            | Voice::Donkey
            | Voice::Mule
            | Voice::GlowSquid
            | Voice::CowMoody
            | Voice::PigBig
            | Voice::PigMini
            | Voice::ChickenPicky
            | Voice::Salmon
            | Voice::TropicalFish
            | Voice::Pufferfish
            | Voice::Tadpole
            | Voice::BabyPig
            | Voice::BabyChicken
            | Voice::BabyWolf
            | Voice::BabyCat
            | Voice::BabyHorse
            | Voice::BabyNautilus
            | Voice::BabyPolarBear
            => SoundSource::Neutral,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Voice::Pig => "pig",
            Voice::Horse => "horse",
            Voice::Bat => "bat",
            Voice::Frog => "frog",
            Voice::PolarBear => "polar_bear",
            Voice::Panda => "panda",
            Voice::Armadillo => "armadillo",
            Voice::Ocelot => "ocelot",
            Voice::Sniffer => "sniffer",
            Voice::Creaking => "creaking",
            Voice::Allay => "allay",
            Voice::Breeze => "breeze",
            Voice::Endermite => "endermite",
            Voice::Vindicator => "vindicator",
            Voice::Evoker => "evoker",
            Voice::Vex => "vex",
            Voice::Ravager => "ravager",
            Voice::Illusioner => "illusioner",
            Voice::HappyGhast => "happy_ghast",
            Voice::Nautilus => "nautilus",
            Voice::ZombieNautilus => "zombie_nautilus",
            Voice::CamelHusk => "camel_husk",
            Voice::Parched => "parched",
            Voice::Wither => "wither",
            Voice::Shulker => "shulker",
            Voice::SulfurCube => "sulfur_cube",
            Voice::Cow => "cow",
            Voice::Sheep => "sheep",
            Voice::Chicken => "chicken",
            Voice::Zombie => "zombie",
            Voice::Skeleton => "skeleton",
            Voice::Creeper => "creeper",
            Voice::Spider => "spider",
            Voice::Enderman => "enderman",
            Voice::Blaze => "blaze",
            Voice::Slime => "slime",
            Voice::Ghast => "ghast",
            Voice::Witch => "witch",
            Voice::Villager => "villager",
            Voice::Piglin => "piglin",
            Voice::Hoglin => "hoglin",
            Voice::Strider => "strider",
            Voice::Fish => "fish",
            Voice::Squid => "squid",
            Voice::Dolphin => "dolphin",
            Voice::Axolotl => "axolotl",
            Voice::Guardian => "guardian",
            Voice::Cat => "cat",
            Voice::Pillager => "pillager",
            Voice::Wolf => "wolf",
            Voice::Fox => "fox",
            Voice::Parrot => "parrot",
            Voice::Bee => "bee",
            Voice::Rabbit => "rabbit",
            Voice::Goat => "goat",
            Voice::IronGolem => "iron_golem",
            Voice::Llama => "llama",
            Voice::Camel => "camel",
            Voice::SnowGolem => "snow_golem",
            Voice::Phantom => "phantom",
            Voice::Silverfish => "silverfish",
            Voice::Turtle => "turtle",
            Voice::BabyTurtle => "baby_turtle",
            Voice::Husk => "husk",
            Voice::Drowned => "drowned",
            Voice::ZombieVillager => "zombie_villager",
            Voice::ZombifiedPiglin => "zombified_piglin",
            Voice::Stray => "stray",
            Voice::Bogged => "bogged",
            Voice::WitherSkeleton => "wither_skeleton",
            Voice::MagmaCube => "magma_cube",
            Voice::WanderingTrader => "wandering_trader",
            Voice::SkeletonHorse => "skeleton_horse",
            Voice::ZombieHorse => "zombie_horse",
            Voice::Donkey => "donkey",
            Voice::Mule => "mule",
            Voice::PiglinBrute => "piglin_brute",
            Voice::Zoglin => "zoglin",
            Voice::GlowSquid => "glow_squid",
            Voice::ElderGuardian => "elder_guardian",
            Voice::CowMoody => "cow_moody",
            Voice::PigBig => "pig_big",
            Voice::PigMini => "pig_mini",
            Voice::ChickenPicky => "chicken_picky",
            Voice::Salmon => "salmon",
            Voice::TropicalFish => "tropical_fish",
            Voice::Pufferfish => "puffer_fish",
            Voice::Tadpole => "tadpole",
            Voice::BabyPig => "baby_pig",
            Voice::BabyChicken => "baby_chicken",
            Voice::BabyWolf => "baby_wolf",
            Voice::BabyCat => "baby_cat",
            Voice::BabyHorse => "baby_horse",
            Voice::BabyNautilus => "baby_nautilus",
            Voice::BabyPolarBear => "baby_polar_bear",
            Voice::SlimeSmall => "slime_small",
            Voice::MagmaCubeSmall => "magma_cube_small",
            Voice::Frostbite => "frostbite",
        }
    }
}

impl Call {
    pub const ALL: [Call; 3] = [Call::Ambient, Call::Hurt, Call::Death];

    pub fn name(self) -> &'static str {
        match self {
            Call::Ambient => "ambient",
            Call::Hurt => "hurt",
            Call::Death => "death",
        }
    }
}

/// A voiced utterance: `f0(t)` is the pitch, `env(t)` the loudness,
/// `formants` the vowel as (frequency, Q, gain), scaled over time by
/// `shift(t)` (1 = unchanged). `breath` mixes in aspiration noise.
pub(super) struct Utterance<'a> {
    pub(super) secs: f32,
    pub(super) f0: &'a dyn Fn(f32) -> f32,
    pub(super) env: &'a dyn Fn(f32) -> f32,
    pub(super) formants: [(f32, f32, f32); 3],
    pub(super) shift: &'a dyn Fn(f32) -> f32,
    pub(super) jitter: f32,
    pub(super) breath: f32,
}

pub(super) fn utter(rng: &mut Rng, u: &Utterance) -> Vec<f32> {
    let len = samples(u.secs);
    let mut filters: Vec<Biquad> = u.formants.iter().map(|&(f, q, _)| Biquad::bandpass(f, q)).collect();
    let mut phase = 0.0f32;
    let mut wobble = 0.0f32;
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let t = i as f32 / dsp::RATE;
        if i % 64 == 0 {
            let s = (u.shift)(t);
            for (filter, &(f, q, _)) in filters.iter_mut().zip(&u.formants) {
                filter.retune(Biquad::bandpass(f * s, q));
            }
            // Slowly wandering pitch error: rough, animal-like voices.
            wobble = wobble * 0.7 + rng.bi() * u.jitter;
        }
        let f = ((u.f0)(t) * (1.0 + wobble)).max(20.0);
        phase = (phase + f / dsp::RATE).fract();
        // Sawtooth softened with a polynomial ramp near the reset (cheap
        // anti-aliasing, enough for these low pitches).
        let dt = f / dsp::RATE;
        let mut saw = 2.0 * phase - 1.0;
        if phase < dt {
            let x = phase / dt;
            saw -= x + x - x * x - 1.0;
        } else if phase > 1.0 - dt {
            let x = (phase - 1.0) / dt;
            saw -= x * x + x + x + 1.0;
        }
        let src = saw + rng.bi() * u.breath;
        let y: f32 = filters.iter_mut().zip(&u.formants).map(|(filter, &(_, _, g))| filter.process(src) * g).sum();
        out.push(y * (u.env)(t));
    }
    out
}

/// A smooth rise over `a` seconds and fall over the last `r` of `len`.
pub(super) fn swell(t: f32, a: f32, r: f32, len: f32) -> f32 {
    let up = (t / a).min(1.0);
    let down = ((len - t) / r).clamp(0.0, 1.0);
    up * up * (3.0 - 2.0 * up) * down * down * (3.0 - 2.0 * down)
}

pub(super) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

pub(super) const FLAT: &dyn Fn(f32) -> f32 = &|_| 1.0;

pub fn render(voice: Voice, call: Call, rng: &mut Rng) -> Vec<f32> {
    match voice {
        Voice::Allay => allay(call),
        Voice::Bee => bee(call, rng),
        Voice::Bat => bat(call, rng),
        Voice::Frog => frog(call, rng),
        Voice::PolarBear => polar_bear(call, rng),
        Voice::Panda => panda(call, rng),
        Voice::Armadillo => armadillo(call, rng),
        Voice::Ocelot => ocelot(call, rng),
        Voice::Sniffer => sniffer(call, rng),
        Voice::Creaking => creaking(call, rng),
        Voice::Pig => pig(call, rng),
        Voice::Horse => horse(call, rng),
        Voice::Cow => cow(call, rng),
        Voice::Sheep => sheep(call, rng),
        Voice::Chicken => chicken(call, rng),
        Voice::Zombie => zombie(call, rng),
        Voice::Skeleton => skeleton(call, rng),
        Voice::Creeper => creeper(call, rng),
        Voice::Spider => spider(call, rng),
        Voice::Enderman => enderman(call, rng),
        Voice::Blaze => blaze(call, rng),
        Voice::Breeze => breeze(call, rng),
        Voice::Endermite => endermite(call, rng),
        Voice::Vindicator | Voice::Evoker | Voice::Illusioner => illager(voice, call, rng),
        Voice::Vex => vex(call, rng),
        Voice::Ravager => ravager(call, rng),
        Voice::HappyGhast => happy_ghast(call, rng),
        Voice::Nautilus => nautilus(call, rng, false),
        Voice::ZombieNautilus => nautilus(call, rng, true),
        Voice::CamelHusk => camel_husk(call, rng),
        Voice::Parched => parched(call, rng),
        Voice::Wither => wither(call, rng),
        Voice::Shulker => shulker(call, rng),
        Voice::Slime => slime(call, rng),
        Voice::SulfurCube => sulfur_cube(call, rng),
        Voice::Ghast => ghast(call, rng),
        Voice::Witch => witch(call, rng),
        Voice::Villager => villager(call, rng),
        Voice::Piglin => piglin(call, rng),
        Voice::Hoglin => hoglin(call, rng),
        Voice::Strider => strider(call, rng),
        Voice::Pillager => villager(call, rng),
        Voice::IronGolem => super::creatures::iron_golem(call, rng),
        Voice::Llama => super::creatures::llama(call, rng),
        Voice::Camel => super::creatures::camel(call, rng),
        Voice::SnowGolem => super::creatures::snow_golem(call, rng),
        Voice::Phantom => super::creatures::phantom(call, rng),
        Voice::Silverfish => super::creatures::silverfish(call, rng),
        Voice::Turtle => super::creatures::turtle(call, rng, false),
        Voice::BabyTurtle => super::creatures::turtle(call, rng, true),
        Voice::Husk => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Zombie,
                rate: 0.88,
                low: 3200.0,
                high: 0.0,
                layer: super::creatures::Layer::Sand,
            },
            call,
            rng,
        ),
        Voice::Drowned => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Zombie,
                rate: 0.95,
                low: 1800.0,
                high: 0.0,
                layer: super::creatures::Layer::Water,
            },
            call,
            rng,
        ),
        Voice::ZombieVillager => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Villager,
                rate: 0.8,
                low: 2600.0,
                high: 0.0,
                layer: super::creatures::Layer::None,
            },
            call,
            rng,
        ),
        Voice::ZombifiedPiglin => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Piglin,
                rate: 0.85,
                low: 2400.0,
                high: 0.0,
                layer: super::creatures::Layer::Moss,
            },
            call,
            rng,
        ),
        Voice::Stray => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Skeleton,
                rate: 1.1,
                low: 0.0,
                high: 900.0,
                layer: super::creatures::Layer::Frost,
            },
            call,
            rng,
        ),
        Voice::Bogged => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Skeleton,
                rate: 0.85,
                low: 2500.0,
                high: 0.0,
                layer: super::creatures::Layer::Moss,
            },
            call,
            rng,
        ),
        Voice::WitherSkeleton => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Skeleton,
                rate: 0.7,
                low: 3000.0,
                high: 0.0,
                layer: super::creatures::Layer::Hollow,
            },
            call,
            rng,
        ),
        Voice::MagmaCube => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Slime,
                rate: 0.8,
                low: 0.0,
                high: 0.0,
                layer: super::creatures::Layer::Sizzle,
            },
            call,
            rng,
        ),
        Voice::WanderingTrader => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Villager,
                rate: 1.08,
                low: 0.0,
                high: 250.0,
                layer: super::creatures::Layer::Hum,
            },
            call,
            rng,
        ),
        Voice::SkeletonHorse => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Horse,
                rate: 1.05,
                low: 0.0,
                high: 600.0,
                layer: super::creatures::Layer::Hollow,
            },
            call,
            rng,
        ),
        Voice::ZombieHorse => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Horse,
                rate: 0.82,
                low: 2200.0,
                high: 0.0,
                layer: super::creatures::Layer::Moss,
            },
            call,
            rng,
        ),
        Voice::Donkey => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Horse,
                rate: 0.9,
                low: 3000.0,
                high: 0.0,
                layer: super::creatures::Layer::None,
            },
            call,
            rng,
        ),
        Voice::Mule => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Horse,
                rate: 0.95,
                low: 2800.0,
                high: 0.0,
                layer: super::creatures::Layer::Hum,
            },
            call,
            rng,
        ),
        Voice::PiglinBrute => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Piglin,
                rate: 0.77,
                low: 2800.0,
                high: 0.0,
                layer: super::creatures::Layer::None,
            },
            call,
            rng,
        ),
        Voice::Zoglin => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Hoglin,
                rate: 0.77,
                low: 2600.0,
                high: 0.0,
                layer: super::creatures::Layer::Moss,
            },
            call,
            rng,
        ),
        Voice::GlowSquid => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Squid,
                rate: 1.12,
                low: 0.0,
                high: 0.0,
                layer: super::creatures::Layer::Frost,
            },
            call,
            rng,
        ),
        Voice::ElderGuardian => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Guardian,
                rate: 0.75,
                low: 2600.0,
                high: 0.0,
                layer: super::creatures::Layer::Hollow,
            },
            call,
            rng,
        ),
        // R11b: the moody cow lows deeper and longer with a breathy hum; the
        // big pig grunts lower and slower, the mini pig higher and quicker;
        // the picky chicken clucks higher and thinner.
        Voice::CowMoody => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Cow,
                rate: 0.82,
                low: 1800.0,
                high: 0.0,
                layer: super::creatures::Layer::Hum,
            },
            call,
            rng,
        ),
        Voice::PigBig => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Pig,
                rate: 0.78,
                low: 2200.0,
                high: 0.0,
                layer: super::creatures::Layer::None,
            },
            call,
            rng,
        ),
        Voice::PigMini => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Pig,
                rate: 1.38,
                low: 0.0,
                high: 220.0,
                layer: super::creatures::Layer::None,
            },
            call,
            rng,
        ),
        Voice::ChickenPicky => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Chicken,
                rate: 1.15,
                low: 0.0,
                high: 500.0,
                layer: super::creatures::Layer::None,
            },
            call,
            rng,
        ),

        Voice::Salmon => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Fish,
                rate: 0.9,
                low: 2800.0,
                high: 0.0,
                layer: super::creatures::Layer::Water,
            },
            call,
            rng,
        ),
        Voice::TropicalFish => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Fish,
                rate: 1.18,
                low: 0.0,
                high: 600.0,
                layer: super::creatures::Layer::Frost,
            },
            call,
            rng,
        ),
        Voice::Pufferfish => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Fish,
                rate: 0.82,
                low: 0.0,
                high: 0.0,
                layer: super::creatures::Layer::Hollow,
            },
            call,
            rng,
        ),
        Voice::Tadpole => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Fish,
                rate: 1.45,
                low: 0.0,
                high: 900.0,
                layer: super::creatures::Layer::Water,
            },
            call,
            rng,
        ),
        Voice::BabyPig => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Pig,
                rate: 1.3,
                low: 0.0,
                high: 400.0,
                layer: super::creatures::Layer::None,
            },
            call,
            rng,
        ),
        Voice::BabyChicken => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Chicken,
                rate: 1.35,
                low: 0.0,
                high: 900.0,
                layer: super::creatures::Layer::None,
            },
            call,
            rng,
        ),
        Voice::BabyWolf => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Wolf,
                rate: 1.3,
                low: 0.0,
                high: 500.0,
                layer: super::creatures::Layer::None,
            },
            call,
            rng,
        ),
        Voice::BabyCat => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Cat,
                rate: 1.3,
                low: 0.0,
                high: 600.0,
                layer: super::creatures::Layer::None,
            },
            call,
            rng,
        ),
        Voice::BabyHorse => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Horse,
                rate: 1.25,
                low: 0.0,
                high: 350.0,
                layer: super::creatures::Layer::Hum,
            },
            call,
            rng,
        ),
        Voice::BabyNautilus => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Nautilus,
                rate: 1.3,
                low: 0.0,
                high: 500.0,
                layer: super::creatures::Layer::Water,
            },
            call,
            rng,
        ),
        Voice::BabyPolarBear => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::PolarBear,
                rate: 1.3,
                low: 0.0,
                high: 300.0,
                layer: super::creatures::Layer::Moss,
            },
            call,
            rng,
        ),
        Voice::SlimeSmall => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Slime,
                rate: 1.4,
                low: 0.0,
                high: 500.0,
                layer: super::creatures::Layer::None,
            },
            call,
            rng,
        ),
        Voice::MagmaCubeSmall => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::MagmaCube,
                rate: 1.4,
                low: 0.0,
                high: 500.0,
                layer: super::creatures::Layer::Sizzle,
            },
            call,
            rng,
        ),
        Voice::Frostbite => super::creatures::kin(
            super::creatures::Kin {
                base: Voice::Zombie,
                rate: 0.92,
                low: 0.0,
                high: 700.0,
                layer: super::creatures::Layer::Frost,
            },
            call,
            rng,
        ),
        Voice::Wolf | Voice::Fox | Voice::Parrot | Voice::Rabbit | Voice::Goat => animal_voice(voice, call, rng),
        Voice::Fish | Voice::Squid | Voice::Dolphin | Voice::Axolotl | Voice::Guardian | Voice::Cat => {
            aquatic(voice, call, rng)
        }
    }
}

fn pig(call: Call, rng: &mut Rng) -> Vec<f32> {
    let nasal = [(520.0, 5.0, 1.0), (1500.0, 6.0, 0.6), (2700.0, 8.0, 0.25)];
    match call {
        Call::Ambient => {
            // Two or three snorty grunts.
            let mut out = vec![0.0; samples(0.6)];
            let grunts = 2 + rng.next_u32() % 2;
            for g in 0..grunts {
                let base = rng.range(130.0, 170.0);
                let len = rng.range(0.1, 0.15);
                let grunt = utter(
                    rng,
                    &Utterance {
                        secs: len,
                        f0: &|t| base * (1.0 - t * 1.5),
                        env: &|t| swell(t, 0.015, 0.05, len),
                        formants: nasal,
                        shift: FLAT,
                        jitter: 0.12,
                        breath: 0.5,
                    },
                );
                mix_into(&mut out, &grunt, 1.0, samples(g as f32 * 0.17));
            }
            dsp::finish(out, 0.5)
        }
        Call::Hurt | Call::Death => {
            // A squeal: high, rising then falling.
            let (secs, top) = if call == Call::Hurt { (0.32, 650.0) } else { (0.7, 560.0) };
            let start = rng.range(380.0, 440.0);
            let out = utter(
                rng,
                &Utterance {
                    secs,
                    f0: &|t| {
                        let x = t / secs;
                        if x < 0.3 { lerp(start, top, x / 0.3) } else { lerp(top, start * 0.6, (x - 0.3) / 0.7) }
                    },
                    env: &|t| swell(t, 0.02, secs * 0.4, secs),
                    formants: [(950.0, 4.0, 1.0), (2100.0, 5.0, 0.7), (3200.0, 6.0, 0.3)],
                    shift: FLAT,
                    jitter: 0.04,
                    breath: 0.25,
                },
            );
            dsp::finish(out, 0.55)
        }
    }
}

fn cow(call: Call, rng: &mut Rng) -> Vec<f32> {
    let (secs, base, fall) = match call {
        Call::Ambient => (rng.range(1.1, 1.4), rng.range(105.0, 125.0), 0.85),
        Call::Hurt => (0.5, rng.range(150.0, 170.0), 0.8),
        Call::Death => (1.1, rng.range(130.0, 145.0), 0.55),
    };
    // "Mmm-ooo": the formants open up after the closed-mouth start.
    let out = utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| {
                let x = t / secs;
                base * (1.0 + 0.15 * (x * 3.0).min(1.0)) * lerp(1.0, fall, (x - 0.4) / 0.6)
            },
            env: &|t| swell(t, secs * 0.2, secs * 0.35, secs),
            formants: [(420.0, 4.0, 1.0), (850.0, 5.0, 0.55), (2400.0, 7.0, 0.15)],
            shift: &|t| lerp(0.55, 1.0, t / (secs * 0.35)),
            jitter: 0.03,
            breath: 0.15,
        },
    );
    dsp::finish(out, 0.6)
}

fn sheep(call: Call, rng: &mut Rng) -> Vec<f32> {
    let (secs, base) = match call {
        Call::Ambient => (rng.range(0.6, 0.8), rng.range(280.0, 320.0)),
        Call::Hurt => (0.35, rng.range(360.0, 400.0)),
        Call::Death => (0.85, rng.range(300.0, 330.0)),
    };
    let rate = rng.range(16.0, 20.0);
    // "Baa": a bleat with a strong, fast vibrato.
    let out = utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| {
                let droop = if call == Call::Death { lerp(1.0, 0.6, t / secs) } else { 1.0 };
                base * (1.0 + 0.11 * (std::f32::consts::TAU * rate * t).sin()) * droop
            },
            env: &|t| swell(t, 0.04, secs * 0.4, secs),
            formants: [(780.0, 4.0, 1.0), (1650.0, 5.0, 0.6), (2800.0, 7.0, 0.25)],
            shift: &|t| lerp(0.7, 1.0, t / 0.08),
            jitter: 0.02,
            breath: 0.2,
        },
    );
    dsp::finish(out, 0.5)
}

fn chicken(call: Call, rng: &mut Rng) -> Vec<f32> {
    let formants = [(1100.0, 4.0, 1.0), (2300.0, 5.0, 0.6), (3600.0, 6.0, 0.3)];
    match call {
        Call::Ambient => {
            // A few quick clucks, the last one drawn out.
            let clucks = 3 + rng.next_u32() % 3;
            let mut out = vec![0.0; samples(0.12 * clucks as f32 + 0.3)];
            for c in 0..clucks {
                let last = c + 1 == clucks;
                let len = if last { 0.16 } else { 0.06 };
                let base = rng.range(550.0, 700.0) * if last { 1.25 } else { 1.0 };
                let cluck = utter(
                    rng,
                    &Utterance {
                        secs: len,
                        f0: &|t| base * (1.0 + t * 2.0),
                        env: &|t| swell(t, 0.008, len * 0.6, len),
                        formants,
                        shift: FLAT,
                        jitter: 0.05,
                        breath: 0.35,
                    },
                );
                mix_into(&mut out, &cluck, 1.0, samples(c as f32 * 0.11 + rng.range(0.0, 0.02)));
            }
            dsp::finish(out, 0.4)
        }
        Call::Hurt | Call::Death => {
            let secs = if call == Call::Hurt { 0.25 } else { 0.5 };
            let base = rng.range(850.0, 950.0);
            let out = utter(
                rng,
                &Utterance {
                    secs,
                    f0: &|t| base * (1.0 + 0.5 * (t / secs * 4.0).min(1.0) - 0.6 * (t / secs)),
                    env: &|t| swell(t, 0.01, secs * 0.5, secs),
                    formants,
                    shift: FLAT,
                    jitter: 0.1,
                    breath: 0.6,
                },
            );
            dsp::finish(out, 0.45)
        }
    }
}

/// A nasal cackle: a high voice with a fast vibrato, "heh-heh-heh".
fn witch(call: Call, rng: &mut Rng) -> Vec<f32> {
    let (secs, base, fall, jitter) = match call {
        Call::Ambient => (rng.range(0.9, 1.3), rng.range(300.0, 340.0), 0.9, 0.25),
        Call::Hurt => (0.35, rng.range(360.0, 400.0), 0.7, 0.3),
        Call::Death => (1.1, rng.range(330.0, 360.0), 0.45, 0.3),
    };
    let rate = rng.range(7.0, 9.0);
    let out = utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| base * lerp(1.0, fall, t / secs) * (1.0 + 0.12 * (rate * std::f32::consts::TAU * t).sin()),
            env: &|t| {
                swell(t, secs * 0.1, secs * 0.5, secs) * (0.55 + 0.45 * (rate * std::f32::consts::TAU * t).sin().abs())
            },
            formants: [(650.0, 4.0, 1.0), (1700.0, 5.0, 0.7), (2600.0, 6.0, 0.3)],
            shift: &|_| 1.0,
            jitter,
            breath: 0.5,
        },
    );
    dsp::finish(out, 0.6)
}

/// Piglins snort like a pig an octave down, with a gruff, growly voice:
/// "hrmph" grunts at rest, a squealing snarl when hurt.
fn piglin(call: Call, rng: &mut Rng) -> Vec<f32> {
    let gruff = [(460.0, 4.0, 1.0), (1250.0, 5.0, 0.55), (2500.0, 7.0, 0.2)];
    match call {
        Call::Ambient => {
            let mut out = vec![0.0; samples(0.9)];
            let grunts = 2 + rng.next_u32() % 2;
            for g in 0..grunts {
                let base = rng.range(85.0, 115.0);
                let len = rng.range(0.14, 0.22);
                let grunt = utter(
                    rng,
                    &Utterance {
                        secs: len,
                        f0: &|t| base * (1.15 - t * 1.2),
                        env: &|t| swell(t, 0.02, len * 0.5, len),
                        formants: gruff,
                        shift: &|t| lerp(0.8, 1.05, t / len),
                        jitter: 0.2,
                        breath: 0.7,
                    },
                );
                mix_into(&mut out, &grunt, 1.0, samples(g as f32 * 0.24 + rng.range(0.0, 0.04)));
            }
            dsp::finish(out, 0.55)
        }
        Call::Hurt | Call::Death => {
            let (secs, top) = if call == Call::Hurt { (0.35, 260.0) } else { (0.9, 230.0) };
            let start = rng.range(150.0, 175.0);
            let out = utter(
                rng,
                &Utterance {
                    secs,
                    f0: &|t| {
                        let x = t / secs;
                        if x < 0.25 { lerp(start, top, x / 0.25) } else { lerp(top, start * 0.55, (x - 0.25) / 0.75) }
                    },
                    env: &|t| swell(t, 0.02, secs * 0.45, secs),
                    formants: [(700.0, 4.0, 1.0), (1600.0, 5.0, 0.6), (2700.0, 6.0, 0.25)],
                    shift: FLAT,
                    jitter: 0.12,
                    breath: 0.45,
                },
            );
            dsp::finish(out, 0.55)
        }
    }
}

/// Hoglins: a deep, wet snort over a rumbling growl; hurt, a hoarse squeal.
fn hoglin(call: Call, rng: &mut Rng) -> Vec<f32> {
    let (secs, base, fall, breath) = match call {
        Call::Ambient => (rng.range(0.7, 0.95), rng.range(62.0, 75.0), 0.8, 1.1),
        Call::Hurt => (0.4, rng.range(150.0, 175.0), 0.6, 0.8),
        Call::Death => (1.1, rng.range(120.0, 140.0), 0.35, 0.9),
    };
    let rate = rng.range(9.0, 13.0);
    let mut out = utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| base * lerp(1.0, fall, t / secs) * (1.0 + 0.08 * (rate * std::f32::consts::TAU * t).sin()),
            env: &|t| swell(t, 0.03, secs * 0.5, secs),
            formants: [(380.0, 3.0, 1.0), (880.0, 4.0, 0.55), (2100.0, 5.0, 0.2)],
            shift: &|t| lerp(0.75, 1.0, t / secs),
            jitter: 0.22,
            breath,
        },
    );
    if call == Call::Ambient {
        // The snort: a short burst of nasal noise up front.
        let mut snort = noise(rng, samples(0.12), |t| swell(t, 0.01, 0.08, 0.12));
        Biquad::bandpass(1100.0, 1.5).run(&mut snort);
        mix_into(&mut out, &snort, 0.8, 0);
    }
    dsp::finish(out, 0.6)
}

/// Striders warble: a throaty trill with a fast flutter, squeaking when hurt.
fn strider(call: Call, rng: &mut Rng) -> Vec<f32> {
    let (secs, base, fall, flutter) = match call {
        Call::Ambient => (rng.range(0.5, 0.8), rng.range(230.0, 290.0), 0.85, rng.range(22.0, 28.0)),
        Call::Hurt => (0.3, rng.range(420.0, 480.0), 0.7, 30.0),
        Call::Death => (0.9, rng.range(330.0, 370.0), 0.4, 18.0),
    };
    let out = utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| base * lerp(1.0, fall, t / secs) * (1.0 + 0.1 * (flutter * std::f32::consts::TAU * t).sin()),
            env: &|t| {
                let gate = 0.6 + 0.4 * (flutter * 0.5 * std::f32::consts::TAU * t).sin().abs();
                swell(t, 0.02, secs * 0.4, secs) * gate
            },
            formants: [(820.0, 5.0, 1.0), (1500.0, 6.0, 0.5), (2600.0, 7.0, 0.2)],
            shift: FLAT,
            jitter: 0.06,
            breath: 0.3,
        },
    );
    dsp::finish(out, 0.5)
}

fn zombie(call: Call, rng: &mut Rng) -> Vec<f32> {
    let (secs, base, fall, jitter) = match call {
        Call::Ambient => (rng.range(1.1, 1.5), rng.range(80.0, 95.0), 0.85, 0.18),
        Call::Hurt => (0.4, rng.range(105.0, 120.0), 0.8, 0.25),
        Call::Death => (1.3, rng.range(95.0, 105.0), 0.5, 0.2),
    };
    let wob = rng.range(2.0, 3.5);
    // A low, rough, breathy groan: "uuurgh".
    let out = utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| base * lerp(1.0, fall, t / secs),
            env: &|t| swell(t, secs * 0.15, secs * 0.4, secs) * (0.8 + 0.2 * (wob * std::f32::consts::TAU * t).sin()),
            formants: [(480.0, 3.0, 1.0), (950.0, 4.0, 0.6), (2300.0, 5.0, 0.2)],
            shift: &|t| 0.85 + 0.15 * (wob * 0.7 * std::f32::consts::TAU * t).sin(),
            jitter,
            breath: 0.9,
        },
    );
    dsp::finish(out, 0.6)
}

/// Dry bone clacks: short bright resonances fired at `rate(t)` per second.
fn clatter(rng: &mut Rng, secs: f32, rate: impl Fn(f32) -> f32) -> Vec<f32> {
    let mut out = vec![0.0; samples(secs + 0.05)];
    let mut t = 0.0;
    while t < secs {
        let f = rng.range(1400.0, 3200.0);
        let amp = rng.range(0.4, 1.0);
        add_mode(&mut out, samples(t), Mode { freq: f, amp, tau: 0.006, glide: 1.0, glide_tau: 1.0 });
        add_mode(&mut out, samples(t), Mode { freq: f * 1.7, amp: amp * 0.4, tau: 0.003, glide: 1.0, glide_tau: 1.0 });
        t += rng.range(0.6, 1.4) / rate(t).max(1.0);
    }
    out
}

fn skeleton(call: Call, rng: &mut Rng) -> Vec<f32> {
    let out = match call {
        Call::Ambient => clatter(rng, 0.45, |t| 30.0 * (1.0 - t / 0.5)),
        Call::Hurt => clatter(rng, 0.25, |_| 45.0),
        // A collapse: fast rattling that slows as the bones settle.
        Call::Death => clatter(rng, 0.9, |t| 50.0 * (-t / 0.35).exp() + 6.0),
    };
    dsp::finish(out, 0.5)
}

fn creeper(call: Call, rng: &mut Rng) -> Vec<f32> {
    // Creepers have no voice: a papery leaf rustle.
    let secs = match call {
        Call::Ambient => 0.3,
        Call::Hurt => 0.25,
        Call::Death => 0.5,
    };
    let mut out = crackle(rng, samples(secs), (1.0, 4.0), |t| 900.0 * dsp::ad(t, 0.02, secs * 0.4));
    Biquad::bandpass(2600.0, 0.9).run(&mut out);
    if call == Call::Hurt {
        // The thump of the hit itself.
        add_mode(&mut out, 0, Mode { freq: 140.0, amp: 0.8, tau: 0.03, glide: 0.7, glide_tau: 0.02 });
    }
    dsp::finish(out, 0.4)
}

fn spider(call: Call, rng: &mut Rng) -> Vec<f32> {
    let (secs, rate, bright) = match call {
        Call::Ambient => (0.6, 22.0, 3200.0),
        Call::Hurt => (0.3, 35.0, 4200.0),
        Call::Death => (0.8, 28.0, 3600.0),
    };
    // A hiss chopped into a chitter.
    let mut out = noise(rng, samples(secs), |t| {
        let chop = 0.5 + 0.5 * (std::f32::consts::TAU * rate * t).sin();
        chop * chop * swell(t, 0.03, secs * 0.4, secs)
    });
    Biquad::bandpass(bright, 1.2).run(&mut out);
    let mut clicks = clatter(rng, secs * 0.8, |_| rate * 0.7);
    Biquad::highpass(1800.0, 0.7).run(&mut clicks);
    mix_into(&mut out, &clicks, 0.3, 0);
    if call == Call::Death {
        Biquad::lowpass(5000.0, 0.7).run(&mut out);
    }
    dsp::finish(out, 0.45)
}

/// An endermite: a tiny, high chitter of clicks over a thin, wavering
/// hiss, shriller when hurt and fading into a falling rattle as it dies.
fn endermite(call: Call, rng: &mut Rng) -> Vec<f32> {
    let (secs, rate, bright) = match call {
        Call::Ambient => (rng.range(0.35, 0.5), rng.range(30.0, 38.0), 5200.0),
        Call::Hurt => (0.22, 46.0, 6400.0),
        Call::Death => (0.7, 34.0, 5600.0),
    };
    let fall = if call == Call::Death { 0.45 } else { 1.0 };
    let mut out = noise(rng, samples(secs), |t| {
        let chop = 0.5 + 0.5 * (std::f32::consts::TAU * rate * lerp(1.0, fall, t / secs) * t).sin();
        chop * chop * chop * swell(t, 0.02, secs * 0.35, secs)
    });
    Biquad::bandpass(bright, 2.5).run(&mut out);
    let mut clicks = clatter(rng, secs * 0.9, |t| rate * 1.2 * lerp(1.0, fall, t / secs));
    Biquad::highpass(3000.0, 0.7).run(&mut clicks);
    mix_into(&mut out, &clicks, 0.45, 0);
    dsp::finish(out, 0.4)
}

/// Synthesizes an Enderman's ambient, hurt or death call as a warbling murmur.
fn enderman(call: Call, rng: &mut Rng) -> Vec<f32> {
    let (secs, base, fall, wob) = match call {
        Call::Ambient => (rng.range(0.7, 1.0), rng.range(70.0, 90.0), 0.7, rng.range(6.0, 9.0)),
        Call::Hurt => (0.45, rng.range(180.0, 220.0), 0.6, 14.0),
        Call::Death => (1.6, rng.range(220.0, 250.0), 0.25, 9.0),
    };
    // A garbled, warbling murmur: fast vibrato and a vowel that sweeps
    // back and forth, swelling in like reversed speech.
    let mut out = utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| base * lerp(1.0, fall, t / secs) * (1.0 + 0.12 * (wob * std::f32::consts::TAU * t).sin()),
            env: &|t| swell(t, secs * 0.6, secs * 0.15, secs),
            formants: [(420.0, 3.0, 1.0), (1100.0, 4.0, 0.7), (2600.0, 5.0, 0.3)],
            shift: &|t| 1.0 + 0.35 * (wob * 0.45 * std::f32::consts::TAU * t).sin(),
            jitter: 0.25,
            breath: 0.6,
        },
    );
    for s in &mut out {
        *s = (*s * 2.5).tanh();
    }
    dsp::finish(out, 0.55)
}

/// Synthesizes a blaze's call using breath noise and resonant metallic tones.
/// An original breeze voice: hollow, whistling air.
fn breeze(call: Call, rng: &mut Rng) -> Vec<f32> {
    let (secs, fc) = match call {
        Call::Ambient => (1.0, 700.0),
        Call::Hurt => (0.3, 1300.0),
        Call::Death => (1.2, 500.0),
    };
    let len = samples(secs);
    let mut out = noise(rng, len, |t| {
        let p = t / secs;
        (p * std::f32::consts::PI).sin() * if call == Call::Death { 1.0 - p } else { 1.0 }
    });
    Biquad::bandpass(fc, 3.0).run(&mut out);
    add_mode(&mut out, 0, Mode { freq: fc * 1.5, amp: 0.12, tau: secs * 0.5, glide: 0.85, glide_tau: secs });
    dsp::finish(out, 0.45)
}

fn blaze(call: Call, rng: &mut Rng) -> Vec<f32> {
    // Java's blaze breathes: hollow, metallic rasps through its rods.
    let (secs, breaths, bright) = match call {
        Call::Ambient => (1.2, 2, 900.0),
        Call::Hurt => (0.35, 1, 1600.0),
        Call::Death => (1.6, 1, 700.0),
    };
    let len = samples(secs);
    let each = secs / breaths as f32;
    let mut out = noise(rng, len, |t| {
        let p = (t % each) / each;
        let swell = (p * std::f32::consts::PI).sin().powi(2);
        if call == Call::Death { swell * (1.0 - t / secs) } else { swell }
    });
    Biquad::bandpass(bright, 2.5).run(&mut out);
    // A ring of resonant "pipe" tones gives the metallic edge.
    let mut pipes = vec![0.0; len];
    for k in 1..=3 {
        let f = bright * 0.5 * k as f32 * rng.range(0.97, 1.03);
        add_mode(&mut pipes, 0, Mode { freq: f, amp: 0.15 / k as f32, tau: secs * 0.6, glide: 0.9, glide_tau: secs });
    }
    for (i, p) in pipes.iter_mut().enumerate() {
        *p *= out[i].abs() * 6.0;
    }
    mix_into(&mut out, &pipes, 1.0, 0);
    if call != Call::Ambient {
        let mut crack = crackle(rng, len, (0.3, 1.2), |t| 900.0 * (-t / 0.2).exp());
        Biquad::highpass(1500.0, 0.7).run(&mut crack);
        mix_into(&mut out, &crack, 0.4, 0);
    }
    dsp::finish(out, 0.45)
}

/// An enderman stared at: a loud, rasping shriek.
pub fn scream(rng: &mut Rng) -> Vec<f32> {
    let secs = 1.3;
    let base = rng.range(330.0, 380.0);
    let mut out = utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| base * (1.0 + 0.25 * (t / secs)) * (1.0 + 0.06 * (37.0 * t).sin()),
            env: &|t| swell(t, 0.08, 0.5, secs),
            formants: [(1300.0, 3.0, 1.0), (2700.0, 4.0, 0.8), (4100.0, 5.0, 0.4)],
            shift: &|t| 1.0 + 0.2 * (t * 9.0).sin(),
            jitter: 0.5,
            breath: 1.4,
        },
    );
    for s in &mut out {
        *s = (*s * 4.0).tanh();
    }
    dsp::finish(out, 0.6)
}

/// The player taking damage: a short, punchy "oof".
pub fn player_hurt(rng: &mut Rng) -> Vec<f32> {
    let base = rng.range(200.0, 230.0);
    let mut out = utter(
        rng,
        &Utterance {
            secs: 0.2,
            f0: &|t| base * lerp(1.0, 0.72, t / 0.2),
            env: &|t| dsp::ad(t, 0.006, 0.06),
            formants: [(620.0, 4.0, 1.0), (1050.0, 5.0, 0.6), (2500.0, 6.0, 0.2)],
            shift: &|t| lerp(1.0, 0.75, t / 0.2),
            jitter: 0.05,
            breath: 0.35,
        },
    );
    add_mode(&mut out, 0, Mode { freq: 95.0, amp: 0.5, tau: 0.03, glide: 0.7, glide_tau: 0.02 });
    dsp::finish(out, 0.6)
}

/// A melee blow landing: a dull thud with a bit of slap on top.
pub fn hit(rng: &mut Rng) -> Vec<f32> {
    let len = samples(0.18);
    let mut out = noise(rng, len, |t| dsp::ad(t, 0.001, 0.02));
    Biquad::lowpass(rng.range(500.0, 650.0), 0.8).run(&mut out);
    for s in out.iter_mut() {
        *s *= 2.0;
    }
    add_mode(&mut out, 0, Mode { freq: rng.range(140.0, 170.0), amp: 1.0, tau: 0.035, glide: 0.65, glide_tau: 0.02 });
    let mut slap = noise(rng, samples(0.02), |t| (-t / 0.003).exp());
    Biquad::bandpass(2400.0, 1.0).run(&mut slap);
    mix_into(&mut out, &slap, 0.4, 0);
    dsp::finish(out, 0.6)
}

fn ghast(call: Call, rng: &mut Rng) -> Vec<f32> {
    let secs = match call {
        Call::Ambient => 1.4,
        Call::Hurt => 0.5,
        Call::Death => 1.2,
    };
    let base = match call {
        Call::Ambient => 108.0,
        Call::Hurt => 150.0,
        Call::Death => 86.0,
    };
    let out = utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| base * lerp(1.2, 0.62, t / secs),
            env: &|t| swell(t, 0.15, 0.4, secs),
            formants: [(260.0, 2.5, 1.0), (820.0, 4.0, 0.4), (2100.0, 5.0, 0.12)],
            shift: FLAT,
            jitter: 0.09,
            breath: 0.9,
        },
    );
    dsp::finish(out, 0.55)
}

/// A happy ghast: a soft, contented hum that lifts at the end, gentler
/// and higher than a ghast's wail; a short squeak when hurt.
fn happy_ghast(call: Call, rng: &mut Rng) -> Vec<f32> {
    let (secs, base, lift) = match call {
        Call::Ambient => (rng.range(0.9, 1.3), rng.range(170.0, 200.0), 1.35),
        Call::Hurt => (0.35, 260.0, 1.1),
        Call::Death => (1.1, 180.0, 0.6),
    };
    let out = utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| base * lerp(1.0, lift, (t / secs).powi(2)),
            env: &|t| swell(t, 0.12, 0.35, secs) * 0.8,
            formants: [(380.0, 2.5, 1.0), (1100.0, 4.0, 0.35), (2600.0, 5.0, 0.1)],
            shift: FLAT,
            jitter: 0.03,
            breath: 0.35,
        },
    );
    dsp::finish(out, 0.5)
}

/// A nautilus: a hollow, bubbling click from inside the shell; the zombie
/// one lower and rougher.
fn nautilus(call: Call, rng: &mut Rng, zombie: bool) -> Vec<f32> {
    let secs = match call {
        Call::Ambient => rng.range(0.4, 0.6),
        Call::Hurt => 0.25,
        Call::Death => 0.8,
    };
    let rate = if zombie { 14.0 } else { 22.0 };
    let mut out = clatter(rng, secs, |t| rate * (1.0 - 0.5 * t / secs));
    Biquad::lowpass(if zombie { 900.0 } else { 1600.0 }, 1.2).run(&mut out);
    let mut hum = noise(rng, samples(secs), |t| swell(t, 0.03, secs * 0.3, secs) * 0.5);
    Biquad::bandpass(if zombie { 220.0 } else { 420.0 }, 4.0).run(&mut hum);
    mix_into(&mut out, &hum, 0.6, 0);
    dsp::finish(out, 0.45)
}

/// A camel husk: a dry, rasping groan through a long throat.
fn camel_husk(call: Call, rng: &mut Rng) -> Vec<f32> {
    let (secs, base) = match call {
        Call::Ambient => (rng.range(0.9, 1.2), rng.range(70.0, 85.0)),
        Call::Hurt => (0.45, 110.0),
        Call::Death => (1.3, 80.0),
    };
    let out = utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| base * lerp(1.1, 0.7, t / secs),
            env: &|t| swell(t, 0.1, 0.4, secs),
            formants: [(420.0, 3.0, 1.0), (880.0, 4.0, 0.5), (2000.0, 5.0, 0.25)],
            shift: FLAT,
            jitter: 0.22,
            breath: 1.0,
        },
    );
    dsp::finish(out, 0.55)
}

/// A parched: dry bones with a papery hiss of sand.
fn parched(call: Call, rng: &mut Rng) -> Vec<f32> {
    let secs = match call {
        Call::Ambient => 0.5,
        Call::Hurt => 0.3,
        Call::Death => 0.9,
    };
    let mut out = clatter(rng, secs, |t| 28.0 * (1.0 - 0.4 * t / secs));
    let mut sand = noise(rng, samples(secs), |t| swell(t, 0.02, secs * 0.5, secs) * 0.4);
    Biquad::highpass(2500.0, 0.7).run(&mut sand);
    mix_into(&mut out, &sand, 0.5, 0);
    dsp::finish(out, 0.5)
}

/// v0.16 Track C: an original rasping, layered growl for the Wither: three
/// detuned throats over a rattling undertone, falling for its death.
fn wither(call: Call, rng: &mut Rng) -> Vec<f32> {
    let secs = match call {
        Call::Ambient => 1.6,
        Call::Hurt => 0.6,
        Call::Death => 2.4,
    };
    let base = match call {
        Call::Ambient => 72.0,
        Call::Hurt => 110.0,
        Call::Death => 64.0,
    };
    let mut out = vec![0.0; samples(secs)];
    for (k, detune) in [1.0f32, 1.19, 0.84].into_iter().enumerate() {
        let voice = utter(
            rng,
            &Utterance {
                secs,
                f0: &|t| base * detune * lerp(1.15, if call == Call::Death { 0.45 } else { 0.8 }, t / secs),
                env: &|t| swell(t, 0.12, secs * 0.45, secs),
                formants: [(300.0, 2.0, 1.0), (760.0, 3.5, 0.45), (1900.0, 5.0, 0.15)],
                shift: FLAT,
                jitter: 0.14,
                breath: 1.2,
            },
        );
        mix_into(&mut out, &voice, 0.45 - k as f32 * 0.08, 0);
    }
    let mut rattle = crackle(rng, samples(secs), (14.0, 40.0), |t| 24.0 * swell(t, 0.05, secs * 0.6, secs));
    Biquad::bandpass(900.0, 0.8).run(&mut rattle);
    mix_into(&mut out, &rattle, 0.35, 0);
    dsp::finish(out, 0.6)
}

/// v0.16 Track A: a hollow knock inside a shell with a soft, wet chirp
/// (original synthesized audio).
fn shulker(call: Call, rng: &mut Rng) -> Vec<f32> {
    let secs = match call {
        Call::Ambient => rng.range(0.3, 0.45),
        Call::Hurt => 0.25,
        Call::Death => 0.8,
    };
    let mut out = noise(rng, samples(secs), |t| swell(t, 0.01, secs * 0.3, secs) * 0.5);
    Biquad::bandpass(if call == Call::Hurt { 1400.0 } else { 900.0 }, 3.0).run(&mut out);
    let base = rng.range(170.0, 210.0) * if call == Call::Death { 0.7 } else { 1.0 };
    add_mode(&mut out, 0, Mode { freq: base, amp: 0.7, tau: secs * 0.4, glide: 0.8, glide_tau: secs * 0.5 });
    dsp::finish(out, 0.45)
}

fn slime(call: Call, rng: &mut Rng) -> Vec<f32> {
    let secs = if call == Call::Death { 0.45 } else { 0.2 };
    let mut buf = noise(rng, samples(secs), |t| dsp::ad(t, 0.01, 0.07));
    Biquad::lowpass(650.0, 1.5).run(&mut buf);
    add_mode(&mut buf, 0, Mode { freq: 140.0, amp: 0.6, tau: 0.08, glide: 0.5, glide_tau: 0.03 });
    dsp::finish(buf, 0.5)
}

/// A sulfur cube: a thick, wet, crackling squelch, lower and grittier than
/// a slime's, sagging as it dies.
fn sulfur_cube(call: Call, rng: &mut Rng) -> Vec<f32> {
    let secs = if call == Call::Death { 0.6 } else { 0.25 };
    let mut buf = noise(rng, samples(secs), |t| dsp::ad(t, 0.01, if call == Call::Death { 0.2 } else { 0.08 }));
    Biquad::lowpass(520.0, 1.8).run(&mut buf);
    let mut grit = noise(rng, samples(secs), |t| 0.25 * dsp::ad(t, 0.005, 0.05));
    Biquad::bandpass(2400.0, 3.0).run(&mut grit);
    dsp::mix_into(&mut buf, &grit, 1.0, 0);
    let glide = if call == Call::Death { 0.4 } else { 0.7 };
    add_mode(&mut buf, 0, Mode { freq: 110.0, amp: 0.7, tau: 0.1, glide, glide_tau: 0.05 });
    dsp::finish(buf, 0.5)
}

// A short nasal "hmm", with original synthesized audio.
fn villager(call: Call, rng: &mut Rng) -> Vec<f32> {
    let secs = match call {
        Call::Ambient => 0.42,
        Call::Hurt => 0.28,
        Call::Death => 0.65,
    };
    let base = rng.range(115.0, 145.0);
    let out = utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| base * (1.0 + 0.15 * (t / secs * std::f32::consts::PI).sin() - 0.18 * t / secs),
            env: &|t| swell(t, 0.04, secs * 0.55, secs),
            formants: [(280.0, 6.0, 1.0), (1100.0, 7.0, 0.35), (2200.0, 8.0, 0.15)],
            shift: FLAT,
            jitter: 0.025,
            breath: 0.08,
        },
    );
    dsp::finish(out, 0.5)
}

/// v1.0 gap Track 8f: `entity.villager.no`, original synthesized audio in
/// the villager's voice: the same nasal "hmm" tract, two short closed-mouth
/// syllables ("hm-mm"), the second lower and falling, as a refusal.
pub(super) fn villager_no(rng: &mut Rng) -> Vec<f32> {
    let base = rng.range(118.0, 142.0);
    let mut out = vec![0.0; samples(0.5)];
    for (start, secs, rise, fall) in [(0.0f32, 0.17f32, 1.12f32, 0.05f32), (0.2, 0.26, 0.98, 0.3)] {
        let syllable = utter(
            rng,
            &Utterance {
                secs,
                f0: &|t| base * rise * (1.0 - fall * t / secs),
                env: &|t| swell(t, 0.025, secs * 0.5, secs),
                formants: [(260.0, 7.0, 1.0), (1000.0, 8.0, 0.3), (2150.0, 9.0, 0.12)],
                shift: FLAT,
                jitter: 0.025,
                breath: 0.06,
            },
        );
        mix_into(&mut out, &syllable, 1.0, samples(start));
    }
    dsp::finish(out, 0.5)
}

/// An illager's grumble: the villager's nasal tract pitched down and
/// rougher, scowling for the vindicator, reedier for the evoker and
/// breathier for the illusioner.
fn illager(voice: Voice, call: Call, rng: &mut Rng) -> Vec<f32> {
    let secs = match call {
        Call::Ambient => 0.5,
        Call::Hurt => 0.3,
        Call::Death => 0.8,
    };
    let (lo, hi, breath, f2) = match voice {
        Voice::Vindicator => (88.0, 104.0, 0.12, 950.0),
        Voice::Evoker => (100.0, 120.0, 0.08, 1250.0),
        _ => (110.0, 128.0, 0.2, 1150.0),
    };
    let base = rng.range(lo, hi) * if call == Call::Hurt { 1.25 } else { 1.0 };
    let fall = if call == Call::Death { 0.45 } else { 0.12 };
    let out = utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| base * (1.0 + 0.12 * (t / secs * std::f32::consts::PI * 2.0).sin() - fall * t / secs),
            env: &|t| swell(t, 0.03, secs * 0.6, secs),
            formants: [(300.0, 5.0, 1.0), (f2, 7.0, 0.4), (2350.0, 8.0, 0.18)],
            shift: FLAT,
            jitter: 0.04,
            breath,
        },
    );
    dsp::finish(out, 0.5)
}

/// A vex: a thin, glassy whine that bends up when hurt and spirals down
/// as it dies, with a faint shimmer of wing noise.
fn vex(call: Call, rng: &mut Rng) -> Vec<f32> {
    let (secs, from, to) = match call {
        Call::Ambient => (0.45, rng.range(1300.0, 1500.0), 1650.0),
        Call::Hurt => (0.25, 1500.0, 2300.0),
        Call::Death => (0.9, 1800.0, 500.0),
    };
    let mut out = vec![0.0; samples(secs)];
    let mut phase = 0.0f32;
    for (i, v) in out.iter_mut().enumerate() {
        let t = i as f32 / RATE;
        let f = lerp(from, to, t / secs) * (1.0 + 0.02 * (t * 37.0).sin());
        phase += std::f32::consts::TAU * f / RATE;
        *v = (phase.sin() * 0.6 + (phase * 2.01).sin() * 0.15) * swell(t, 0.02, secs * 0.5, secs);
    }
    let mut air = noise(rng, out.len(), |t| swell(t, 0.05, secs * 0.6, secs) * 0.25);
    Biquad::bandpass(4200.0, 2.0).run(&mut air);
    mix_into(&mut out, &air, 0.5, 0);
    dsp::finish(out, 0.4)
}

/// A ravager: a deep, wet bellow of low formants over rumbling noise.
fn ravager(call: Call, rng: &mut Rng) -> Vec<f32> {
    let secs = match call {
        Call::Ambient => 0.9,
        Call::Hurt => 0.4,
        Call::Death => 1.3,
    };
    let base = rng.range(52.0, 60.0) * if call == Call::Hurt { 1.4 } else { 1.0 };
    let fall = if call == Call::Death { 0.5 } else { 0.15 };
    let mut out = utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| base * (1.0 + 0.1 * (t / secs * std::f32::consts::PI).sin() - fall * t / secs),
            env: &|t| swell(t, 0.06, secs * 0.6, secs),
            formants: [(180.0, 4.0, 1.0), (520.0, 5.0, 0.5), (1300.0, 6.0, 0.15)],
            shift: FLAT,
            jitter: 0.06,
            breath: 0.25,
        },
    );
    let mut rumble = noise(rng, out.len(), |t| swell(t, 0.05, secs * 0.7, secs) * 0.4);
    Biquad::lowpass(240.0, 0.7).run(&mut rumble);
    mix_into(&mut out, &rumble, 0.6, 0);
    dsp::finish(out, 0.6)
}

/// Water clicks, dolphin whistles, guardian rasps and cats' tonal meows.
fn aquatic(voice: Voice, call: Call, rng: &mut Rng) -> Vec<f32> {
    let secs = if call == Call::Death { 0.6 } else { 0.3 };
    let pitch = match voice {
        Voice::Dolphin => 1700.0,
        Voice::Cat => 520.0,
        Voice::Guardian => 110.0,
        Voice::Axolotl => 700.0,
        _ => 300.0,
    };
    let seed = rng.range(0.0, 6.0);
    let mut out = vec![0.0; samples(secs)];
    for (i, v) in out.iter_mut().enumerate() {
        let t = i as f32 / dsp::RATE;
        let env = (t / 0.02).min(1.0) * (1.0 - t / secs).max(0.0).powi(2);
        let whistle = (std::f32::consts::TAU * (pitch * t + pitch * 0.25 * t * t) + seed).sin();
        let tone = match voice {
            Voice::Dolphin | Voice::Cat => whistle * 0.35,
            Voice::Guardian => whistle * 0.2 + rng.bi() * 0.2,
            _ => rng.bi() * 0.3 * (t * 90.0).sin().abs(),
        };
        *v = tone * env;
    }
    out
}

/// Original companion calls using the same formant synthesis as farm mobs.
fn animal_voice(voice: Voice, call: Call, rng: &mut Rng) -> Vec<f32> {
    let (base, length, breath, formants) = match voice {
        Voice::Wolf => (180.0, 0.3, 0.45, [(550.0, 4.0, 1.0), (1150.0, 4.0, 0.7), (2500.0, 6.0, 0.3)]),
        Voice::Fox => (580.0, 0.4, 0.4, [(950.0, 4.0, 1.0), (1800.0, 5.0, 0.6), (3200.0, 7.0, 0.25)]),
        Voice::Parrot => (1100.0, 0.24, 0.35, [(1400.0, 5.0, 1.0), (2600.0, 6.0, 0.6), (3800.0, 7.0, 0.3)]),
        Voice::Rabbit => (900.0, 0.2, 0.65, [(1100.0, 5.0, 1.0), (2100.0, 5.0, 0.6), (3300.0, 6.0, 0.25)]),
        _ => (220.0, 0.8, 0.35, [(600.0, 4.0, 1.0), (1600.0, 5.0, 0.6), (2600.0, 6.0, 0.3)]),
    };
    let secs = length * if call == Call::Death { 1.6 } else { 1.0 };
    let pitch = base * rng.range(0.9, 1.1) * if call == Call::Hurt { 1.4 } else { 1.0 };
    let out = utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| pitch * (1.0 - 0.35 * t / secs) * (1.0 + 0.06 * (t * 45.0).sin()),
            env: &|t| swell(t, 0.01, secs * 0.6, secs),
            formants,
            shift: FLAT,
            jitter: 0.06,
            breath,
        },
    );
    dsp::finish(out, 0.45)
}

/// A rising whinny with a short vibrating tail, synthesized without assets.
fn horse(call: Call, rng: &mut Rng) -> Vec<f32> {
    let secs = match call {
        Call::Ambient => 1.1,
        Call::Hurt => 0.55,
        Call::Death => 1.25,
    };
    utter(
        rng,
        &Utterance {
            secs,
            f0: &|t| {
                let base = if t < 0.3 { lerp(160., 430., t / 0.3) } else { lerp(430., 160., (t - 0.3) / (secs - 0.3)) };
                base * (1. + 0.12 * (t * 65.).sin())
            },
            env: &|t| swell(t, 0.04, 0.25, secs) * 0.6,
            formants: [(650., 4., 0.7), (1500., 5., 0.5), (2800., 5., 0.2)],
            shift: FLAT,
            jitter: 0.03,
            breath: 0.12,
        },
    )
}

/// Original harmonic wing buzz with a slow amplitude beat and noisy edges.
/// R18: the bee's buzz as a one-second loop (`entity.bee.loop`, played by
/// `BeeFlyingSoundInstance`): whole cycles of its tone and its 13 Hz
/// flutter, `factor` times higher; not yet normalised.
pub(super) fn bee_loop(rng: &mut Rng, factor: f32) -> Vec<f32> {
    let hz = (rng.range(180., 210.) * factor).round();
    (0..samples(1.0))
        .map(|i| {
            let t = i as f32 / RATE;
            let phase = t * hz * std::f32::consts::TAU;
            (phase.sin() * 0.55 + (phase * 2.).sin() * 0.25 + (phase * 3.).sin() * 0.1)
                * (0.65 + 0.2 * (t * std::f32::consts::TAU * 13.).sin())
        })
        .collect()
}

fn bee(call: Call, rng: &mut Rng) -> Vec<f32> {
    if call == Call::Ambient {
        // R18: a seamless loop.
        let n = samples(1.0);
        return dsp::finish_loop(bee_loop(rng, 1.0), 0, n, 0, 0.35);
    }
    let duration = match call {
        Call::Ambient => 0.9,
        Call::Hurt => 0.3,
        Call::Death => 0.55,
    };
    let hz = rng.range(180., 210.);
    let n = samples(duration);
    let v = (0..n)
        .map(|i| {
            let t = i as f32 / RATE;
            let phase = t * hz * std::f32::consts::TAU;
            let envelope = (t / 0.03).min(1.) * ((duration - t) / 0.08).min(1.);
            (phase.sin() * 0.55 + (phase * 2.).sin() * 0.25 + (phase * 3.).sin() * 0.1)
                * envelope
                * (0.65 + 0.2 * (t * std::f32::consts::TAU * 13.).sin())
        })
        .collect();
    dsp::finish(v, 0.35)
}

// Original high squeak pair; no sampled reference audio.
fn bat(call: Call, rng: &mut Rng) -> Vec<f32> {
    let len = if call == Call::Death { 0.32 } else { 0.18 };
    let mut out = vec![0.0; samples(len)];
    let pitch = rng.range(2100.0, 2700.0);
    add_mode(&mut out, 0, Mode { freq: pitch, amp: 0.6, tau: 0.045, glide: -0.35, glide_tau: 0.09 });
    add_mode(&mut out, samples(0.07), Mode { freq: pitch * 1.2, amp: 0.45, tau: 0.035, glide: -0.4, glide_tau: 0.06 });
    dsp::finish(out, 0.5)
}

// Original hollow two-pulse croak; no sampled reference audio.
fn frog(call: Call, rng: &mut Rng) -> Vec<f32> {
    let len = if call == Call::Death { 0.55 } else { 0.4 };
    let mut out = vec![0.0; samples(len)];
    let pitch = rng.range(110.0, 155.0) * if call == Call::Hurt { 1.7 } else { 1.0 };
    for (at, amp) in [(0.0, 0.7), (0.14, 0.55)] {
        add_mode(&mut out, samples(at), Mode { freq: pitch, amp, tau: 0.075, glide: -0.18, glide_tau: 0.1 });
        add_mode(
            &mut out,
            samples(at),
            Mode { freq: pitch * 3.7, amp: amp * 0.3, tau: 0.045, glide: -0.1, glide_tau: 0.08 },
        );
    }
    dsp::finish(out, 0.5)
}

// Original low, breathy growl, assembled from synthesized resonances.
fn polar_bear(call: Call, rng: &mut Rng) -> Vec<f32> {
    let mut out = vec![0.0; samples(if call == Call::Death { 0.7 } else { 0.45 })];
    let freq = rng.range(65.0, 95.0) * if call == Call::Hurt { 1.4 } else { 1.0 };
    for (harm, amp) in [(1.0, 0.65), (2.7, 0.3), (5.3, 0.15)] {
        add_mode(&mut out, 0, Mode { freq: freq * harm, amp, tau: 0.2, glide: -0.15, glide_tau: 0.2 });
    }
    dsp::finish(out, 0.5)
}

// Original rounded, nasal chatter, distinct from the bear growl.
fn panda(call: Call, rng: &mut Rng) -> Vec<f32> {
    let mut out = vec![0.0; samples(if call == Call::Death { 0.65 } else { 0.42 })];
    let pitch = rng.range(155.0, 205.0) * if call == Call::Hurt { 1.4 } else { 1.0 };
    for (at, amp) in [(0.0, 0.6), (0.12, 0.35)] {
        for (harm, gain) in [(1.0, 1.0), (3.4, 0.35), (6.1, 0.1)] {
            add_mode(
                &mut out,
                samples(at),
                Mode { freq: pitch * harm, amp: amp * gain, tau: 0.11, glide: -0.2, glide_tau: 0.15 },
            );
        }
    }
    dsp::finish(out, 0.5)
}

// Original soft shell rattle and small chirp.
fn armadillo(call: Call, rng: &mut Rng) -> Vec<f32> {
    let mut out = vec![0.0; samples(if call == Call::Death { 0.4 } else { 0.25 })];
    for n in 0..5 {
        add_mode(
            &mut out,
            samples(n as f32 * 0.025),
            Mode { freq: rng.range(650.0, 1100.0), amp: 0.35, tau: 0.018, glide: -0.2, glide_tau: 0.04 },
        );
    }
    add_mode(&mut out, 0, Mode { freq: rng.range(280.0, 370.0), amp: 0.4, tau: 0.09, glide: 0.2, glide_tau: 0.07 });
    dsp::finish(out, 0.5)
}

// Original short, breathy wild-feline chirr, independent of the cat bank.
fn ocelot(call: Call, rng: &mut Rng) -> Vec<f32> {
    let mut out = vec![0.0; samples(if call == Call::Death { 0.55 } else { 0.32 })];
    let pitch = rng.range(330.0, 430.0) * if call == Call::Hurt { 1.4 } else { 1.0 };
    for (harm, gain) in [(1.0, 0.65), (2.03, 0.25), (4.2, 0.1)] {
        add_mode(&mut out, 0, Mode { freq: pitch * harm, amp: gain, tau: 0.12, glide: 0.3, glide_tau: 0.09 });
    }
    dsp::finish(out, 0.5)
}

// Original low nasal breath and resonant snort, authored from oscillators.
fn sniffer(call: Call, rng: &mut Rng) -> Vec<f32> {
    let mut out = vec![0.; samples(if call == Call::Death { 0.9 } else { 0.65 })];
    let freq = rng.range(46., 63.) * if call == Call::Hurt { 1.5 } else { 1. };
    for (harm, amp) in [(1., 0.6), (2.2, 0.25), (5.1, 0.08)] {
        add_mode(&mut out, 0, Mode { freq: freq * harm, amp, tau: 0.3, glide: -0.12, glide_tau: 0.2 });
    }
    dsp::finish(out, 0.48)
}

// Original strained wood resonance with dry crackling transients.
fn creaking(call: Call, rng: &mut Rng) -> Vec<f32> {
    let duration = match call {
        Call::Ambient => 0.9,
        Call::Hurt => 0.35,
        Call::Death => 1.2,
    };
    let mut out = crackle(rng, samples(duration), (0.7, 3.0), |t| 160.0 * (-t / duration).exp());
    Biquad::bandpass(640.0, 1.2).run(&mut out);
    for f in [93., 151., 237.] {
        add_mode(&mut out, 0, Mode { freq: f, amp: 0.24, tau: duration * 0.6, glide: 0.6, glide_tau: duration });
    }
    dsp::finish(out, 0.65)
}

// Original airy bell voice, synthesized without sampled game assets.
fn allay(call: Call) -> Vec<f32> {
    let (secs, base, end) = match call {
        Call::Ambient => (0.65, 780., 1130.),
        Call::Hurt => (0.3, 1370., 620.),
        Call::Death => (0.9, 960., 240.),
    };
    let mut phase = 0.;
    (0..samples(secs))
        .map(|i| {
            let t = i as f32 / RATE;
            let u = t / secs;
            phase += std::f32::consts::TAU * (base + (end - base) * u) / RATE;
            (phase.sin() * 0.45 + (phase * 1.503).sin() * 0.2 + (phase * 2.01).sin() * 0.1)
                * (std::f32::consts::PI * u).sin().powi(2)
        })
        .collect()
}
