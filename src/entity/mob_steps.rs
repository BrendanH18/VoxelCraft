//! Mobs' footsteps and swimming sounds as Java 26.3's `Entity.move` plays
//! them (`applyMovementEmissionAndPlaySound`).
//!
//! v1.0 final Track F4 gave five mobs their own step; v1.0 second gap round
//! R16 follows Java for every mob:
//!
//! - `moveDist` grows by 0.6 of each move (all of it while climbing, the
//!   horizontal part otherwise). When it passes `nextStep` over a block
//!   that isn't air, a mob on the ground (or climbing) that isn't swimming
//!   plays its `playStepSound` and `nextStep` moves on; one in water plays
//!   its swim sound instead (`waterSwimSound`).
//! - `nextStep` is `(int) moveDist + 1`, one step every 1.67 blocks, except
//!   for turtles (`moveDist + 0.15`), striders (`+ 0.6`) and the warden
//!   (`+ 0.55`).
//! - Bats, squids, guardians, endermites, silverfish and breezes emit
//!   `MovementEmission.EVENTS` only and shulkers nothing: no step or swim
//!   sound (their `playStepSound` overrides never run).
//! - `playStepSound`: [`Footstep`] per mob: the block's own step (`Entity`'s
//!   default, `volume * 0.15`), the mob's own event at its fixed volume,
//!   a horse's step at the block's volume and pitch, or nothing (allays,
//!   bees, fish and tadpoles, happy ghasts and nautiluses).

use super::MobKind;
use crate::world::block::Block;

/// `Player.playStepSound`: the primary sound, whether a muffled ground
/// sound accompanies it, and whether the ground can also chime.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PlayerStep {
    pub primary: Block,
    pub muffled_ground: bool,
    pub crystal: bool,
}

pub fn player_step(ground: Block, above: Block) -> PlayerStep {
    use crate::datapack::game_tags::{BlockTag, block_or};
    let muffled_ground = block_or(BlockTag::CombinationStepSoundBlocks, above, || {
        let name = above.name();
        name.ends_with(" carpet")
            || matches!(name, "snow layer" | "nether sprouts" | "warped roots" | "crimson roots" | "resin clump")
    });
    let use_above = muffled_ground
        || block_or(BlockTag::InsideStepSoundBlocks, above, || {
            matches!(
                above.name(),
                "powder snow"
                    | "sculk vein"
                    | "glow lichen"
                    | "lily pad"
                    | "small amethyst bud"
                    | "pink petals"
                    | "wildflowers"
                    | "leaf litter"
            )
        });
    let crystal = block_or(BlockTag::CrystalSoundBlocks, ground, || {
        matches!(ground.name(), "block of amethyst" | "budding amethyst")
    });
    PlayerStep { primary: if use_above { above } else { ground }, muffled_ground, crystal }
}

/// A mob's own footstep or swimming sound (`playStepSound`,
/// `getSwimSound`).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum StepCue {
    /// `entity.iron_golem.step`, volume 1.
    IronGolem,
    /// `entity.llama.step` (llamas and trader llamas), volume 0.15.
    Llama,
    /// `entity.camel.step`, volume 1.
    Camel,
    /// `entity.camel.step_sand`: on `camel_sand_step_sound_blocks`.
    CamelSand,
    /// `entity.turtle.shamble`, volume 0.15.
    Turtle,
    /// `entity.turtle.shamble_baby`.
    BabyTurtle,
    // v1.0 second gap round R16: every other mob's own step.
    Armadillo,
    /// `entity.camel_husk.step` and `.step_sand`, volume 0.4.
    CamelHusk,
    CamelHuskSand,
    Chicken,
    /// `entity.baby_chicken.step` (no subtitle in Java).
    BabyChicken,
    Cow,
    /// `entity.horse.step` at the block's volume and pitch.
    Horse,
    /// `entity.horse.step_wood`: on wood, and a ridden horse's first steps.
    HorseWood,
    /// `entity.baby_horse.step`.
    BabyHorse,
    /// `entity.horse.gallop`: a ridden horse's every third step after five.
    HorseGallop,
    Frog,
    Panda,
    /// `entity.parrot.step` (no subtitle in Java).
    Parrot,
    Pig,
    BabyPig,
    PolarBear,
    Sheep,
    Sniffer,
    Wolf,
    BabyWolf,
    Creaking,
    Hoglin,
    Piglin,
    PiglinBrute,
    Ravager,
    Skeleton,
    Stray,
    WitherSkeleton,
    Bogged,
    Parched,
    /// `entity.spider.step` (spiders and cave spiders).
    Spider,
    /// `entity.strider.step` and `.step_lava`, volume 1.
    Strider,
    StriderLava,
    Zoglin,
    /// `entity.zombie.step` (zombies and zombified piglins).
    Zombie,
    Husk,
    Drowned,
    ZombieVillager,
    // v1.0 second gap round R16: swimming (`getSwimSound`).
    /// `entity.generic.swim`: `Entity`'s default.
    GenericSwim,
    /// `entity.hostile.swim`: monsters' and hoglins'.
    HostileSwim,
    /// `entity.fish.swim`: cod, salmon, tropical fish, pufferfish and tadpoles.
    FishSwim,
    TurtleSwim,
    DolphinSwim,
    AxolotlSwim,
    DrownedSwim,
    NautilusSwim,
    BabyNautilusSwim,
    ZombieNautilusSwim,
    SkeletonHorseSwim,
    /// `entity.skeleton_horse.step_water`: walking on the bottom.
    SkeletonHorseStepWater,
    /// `entity.skeleton_horse.gallop_water`: ridden there.
    SkeletonHorseGallopWater,
    /// `entity.horse.breathe`: one gallop in ten (`Horse.playGallopSound`),
    /// at the block's volume × 0.6.
    HorseBreathe,
    /// `entity.horse.land` and `entity.baby_horse.land`: a horse falling
    /// more than a block (`AbstractHorse.causeFallDamage`), volume 0.4.
    HorseLand,
    BabyHorseLand,
    /// A fish or tadpole flopping on land (`AbstractFish.aiStep`'s
    /// `getFlopSound`), and a guardian's (`Guardian.aiStep`).
    CodFlop,
    SalmonFlop,
    TropicalFishFlop,
    PufferfishFlop,
    TadpoleFlop,
    GuardianFlop,
    ElderGuardianFlop,
    /// The slimes' landing squish and jump (`AbstractCubeMob.tick` and its
    /// `MoveControl`), small ones' (`isTiny`) apart, and a slime or magma
    /// cube's hit (`entity.slime.attack`).
    SlimeSquish,
    SlimeSquishSmall,
    SlimeJump,
    SlimeJumpSmall,
    MagmaCubeSquish,
    MagmaCubeSquishSmall,
    MagmaCubeJump,
    SlimeAttack,
    /// v1.9 Track 4: `entity.frostbite.step`.
    Frostbite,
}

impl StepCue {
    pub const ALL: [StepCue; 76] = [
        StepCue::IronGolem,
        StepCue::Llama,
        StepCue::Camel,
        StepCue::CamelSand,
        StepCue::Turtle,
        StepCue::BabyTurtle,
        StepCue::Armadillo,
        StepCue::CamelHusk,
        StepCue::CamelHuskSand,
        StepCue::Chicken,
        StepCue::BabyChicken,
        StepCue::Cow,
        StepCue::Horse,
        StepCue::HorseWood,
        StepCue::BabyHorse,
        StepCue::HorseGallop,
        StepCue::Frog,
        StepCue::Panda,
        StepCue::Parrot,
        StepCue::Pig,
        StepCue::BabyPig,
        StepCue::PolarBear,
        StepCue::Sheep,
        StepCue::Sniffer,
        StepCue::Wolf,
        StepCue::BabyWolf,
        StepCue::Creaking,
        StepCue::Hoglin,
        StepCue::Piglin,
        StepCue::PiglinBrute,
        StepCue::Ravager,
        StepCue::Skeleton,
        StepCue::Stray,
        StepCue::WitherSkeleton,
        StepCue::Bogged,
        StepCue::Parched,
        StepCue::Spider,
        StepCue::Strider,
        StepCue::StriderLava,
        StepCue::Zoglin,
        StepCue::Zombie,
        StepCue::Husk,
        StepCue::Drowned,
        StepCue::ZombieVillager,
        StepCue::GenericSwim,
        StepCue::HostileSwim,
        StepCue::FishSwim,
        StepCue::TurtleSwim,
        StepCue::DolphinSwim,
        StepCue::AxolotlSwim,
        StepCue::DrownedSwim,
        StepCue::NautilusSwim,
        StepCue::BabyNautilusSwim,
        StepCue::ZombieNautilusSwim,
        StepCue::SkeletonHorseSwim,
        StepCue::SkeletonHorseStepWater,
        StepCue::SkeletonHorseGallopWater,
        StepCue::HorseBreathe,
        StepCue::HorseLand,
        StepCue::BabyHorseLand,
        StepCue::CodFlop,
        StepCue::SalmonFlop,
        StepCue::TropicalFishFlop,
        StepCue::PufferfishFlop,
        StepCue::TadpoleFlop,
        StepCue::GuardianFlop,
        StepCue::ElderGuardianFlop,
        StepCue::SlimeSquish,
        StepCue::SlimeSquishSmall,
        StepCue::SlimeJump,
        StepCue::SlimeJumpSmall,
        StepCue::MagmaCubeSquish,
        StepCue::MagmaCubeSquishSmall,
        StepCue::MagmaCubeJump,
        StepCue::SlimeAttack,
        StepCue::Frostbite,
    ];

    /// The Java 26.3 sound event.
    pub fn event(self) -> &'static str {
        match self {
            StepCue::IronGolem => "entity.iron_golem.step",
            StepCue::Llama => "entity.llama.step",
            StepCue::Camel => "entity.camel.step",
            StepCue::CamelSand => "entity.camel.step_sand",
            StepCue::Turtle => "entity.turtle.shamble",
            StepCue::BabyTurtle => "entity.turtle.shamble_baby",
            StepCue::Armadillo => "entity.armadillo.step",
            StepCue::CamelHusk => "entity.camel_husk.step",
            StepCue::CamelHuskSand => "entity.camel_husk.step_sand",
            StepCue::Chicken => "entity.chicken.step",
            StepCue::BabyChicken => "entity.baby_chicken.step",
            StepCue::Cow => "entity.cow.step",
            StepCue::Horse => "entity.horse.step",
            StepCue::HorseWood => "entity.horse.step_wood",
            StepCue::BabyHorse => "entity.baby_horse.step",
            StepCue::HorseGallop => "entity.horse.gallop",
            StepCue::Frog => "entity.frog.step",
            StepCue::Panda => "entity.panda.step",
            StepCue::Parrot => "entity.parrot.step",
            StepCue::Pig => "entity.pig.step",
            StepCue::BabyPig => "entity.baby_pig.step",
            StepCue::PolarBear => "entity.polar_bear.step",
            StepCue::Sheep => "entity.sheep.step",
            StepCue::Sniffer => "entity.sniffer.step",
            StepCue::Wolf => "entity.wolf.step",
            StepCue::BabyWolf => "entity.baby_wolf.step",
            StepCue::Creaking => "entity.creaking.step",
            StepCue::Hoglin => "entity.hoglin.step",
            StepCue::Piglin => "entity.piglin.step",
            StepCue::PiglinBrute => "entity.piglin_brute.step",
            StepCue::Ravager => "entity.ravager.step",
            StepCue::Skeleton => "entity.skeleton.step",
            StepCue::Stray => "entity.stray.step",
            StepCue::WitherSkeleton => "entity.wither_skeleton.step",
            StepCue::Bogged => "entity.bogged.step",
            StepCue::Parched => "entity.parched.step",
            StepCue::Spider => "entity.spider.step",
            StepCue::Strider => "entity.strider.step",
            StepCue::StriderLava => "entity.strider.step_lava",
            StepCue::Zoglin => "entity.zoglin.step",
            StepCue::Zombie => "entity.zombie.step",
            StepCue::Husk => "entity.husk.step",
            StepCue::Drowned => "entity.drowned.step",
            StepCue::ZombieVillager => "entity.zombie_villager.step",
            StepCue::Frostbite => "entity.frostbite.step",
            StepCue::GenericSwim => "entity.generic.swim",
            StepCue::HostileSwim => "entity.hostile.swim",
            StepCue::FishSwim => "entity.fish.swim",
            StepCue::TurtleSwim => "entity.turtle.swim",
            StepCue::DolphinSwim => "entity.dolphin.swim",
            StepCue::AxolotlSwim => "entity.axolotl.swim",
            StepCue::DrownedSwim => "entity.drowned.swim",
            StepCue::NautilusSwim => "entity.nautilus.swim",
            StepCue::BabyNautilusSwim => "entity.baby_nautilus.swim",
            StepCue::ZombieNautilusSwim => "entity.zombie_nautilus.swim",
            StepCue::SkeletonHorseSwim => "entity.skeleton_horse.swim",
            StepCue::SkeletonHorseStepWater => "entity.skeleton_horse.step_water",
            StepCue::SkeletonHorseGallopWater => "entity.skeleton_horse.gallop_water",
            StepCue::HorseBreathe => "entity.horse.breathe",
            StepCue::HorseLand => "entity.horse.land",
            StepCue::BabyHorseLand => "entity.baby_horse.land",
            StepCue::CodFlop => "entity.cod.flop",
            StepCue::SalmonFlop => "entity.salmon.flop",
            StepCue::TropicalFishFlop => "entity.tropical_fish.flop",
            StepCue::PufferfishFlop => "entity.puffer_fish.flop",
            StepCue::TadpoleFlop => "entity.tadpole.flop",
            StepCue::GuardianFlop => "entity.guardian.flop",
            StepCue::ElderGuardianFlop => "entity.elder_guardian.flop",
            StepCue::SlimeSquish => "entity.slime.squish",
            StepCue::SlimeSquishSmall => "entity.slime.squish_small",
            StepCue::SlimeJump => "entity.slime.jump",
            StepCue::SlimeJumpSmall => "entity.slime.jump_small",
            StepCue::MagmaCubeSquish => "entity.magma_cube.squish",
            StepCue::MagmaCubeSquishSmall => "entity.magma_cube.squish_small",
            StepCue::MagmaCubeJump => "entity.magma_cube.jump",
            StepCue::SlimeAttack => "entity.slime.attack",
        }
    }

    /// The volume the mob's `playStepSound` passes (a horse's steps take
    /// the block's instead; swims are played at their speed's volume).
    pub fn volume(self) -> f32 {
        match self {
            StepCue::IronGolem | StepCue::Camel | StepCue::CamelSand | StepCue::Strider | StepCue::StriderLava => 1.0,
            StepCue::CamelHusk | StepCue::CamelHuskSand | StepCue::HorseLand | StepCue::BabyHorseLand => 0.4,
            StepCue::CodFlop
            | StepCue::SalmonFlop
            | StepCue::TropicalFishFlop
            | StepCue::PufferfishFlop
            | StepCue::TadpoleFlop
            | StepCue::GuardianFlop
            | StepCue::ElderGuardianFlop
            | StepCue::SlimeAttack => 1.0,
            _ => 0.15,
        }
    }

    /// A swimming sound rather than a footstep.
    pub fn is_swim(self) -> bool {
        matches!(
            self,
            StepCue::GenericSwim
                | StepCue::HostileSwim
                | StepCue::FishSwim
                | StepCue::TurtleSwim
                | StepCue::DolphinSwim
                | StepCue::AxolotlSwim
                | StepCue::DrownedSwim
                | StepCue::NautilusSwim
                | StepCue::BabyNautilusSwim
                | StepCue::ZombieNautilusSwim
                | StepCue::SkeletonHorseSwim
                | StepCue::SkeletonHorseStepWater
                | StepCue::SkeletonHorseGallopWater
        )
    }

    /// The mob's own step `kind` plays (`sand`: the block under it is in
    /// `camel_sand_step_sound_blocks`), or `None` where it plays the
    /// block's or nothing (see [`footstep`]).
    pub fn of(kind: MobKind, baby: bool, sand: bool) -> Option<StepCue> {
        match footstep(kind, baby, sand, false) {
            Footstep::Own(cue) => Some(cue),
            _ => None,
        }
    }
}

/// What a mob's `playStepSound` does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Footstep {
    /// Nothing: an empty override, or no movement sounds at all.
    Silent,
    /// `Entity.playStepSound`: the block's own step sound at its
    /// `SoundType` volume times 0.15 and its pitch.
    Block,
    /// The mob's own event at [`StepCue::volume`], pitch 1.
    Own(StepCue),
    /// `AbstractHorse.playStepSound`: see [`horse_step`].
    Horse,
    /// `Goat.playStepSound`: `entity.goat.step` (the long jump's landing
    /// cue), volume 0.15.
    Goat,
    /// `Warden.playStepSound`: `entity.warden.step` at volume 10.
    Warden,
}

/// `Entity.getMovementEmission().emitsSounds()`: bats, squids, glow squids,
/// guardians, elder guardians, endermites, silverfish and breezes emit
/// events only, and shulkers nothing.
pub fn emits_sounds(kind: MobKind) -> bool {
    !matches!(
        kind,
        MobKind::Bat
            | MobKind::Squid
            | MobKind::GlowSquid
            | MobKind::Guardian
            | MobKind::ElderGuardian
            | MobKind::Endermite
            | MobKind::Silverfish
            | MobKind::Breeze
            | MobKind::Shulker
    )
}

/// `playStepSound` for `kind` (`sand` as in [`StepCue::of`]; `lava`: a
/// strider in lava). Copper golems play their own steps
/// (`crate::entity::copper_golem`), so they are [`Footstep::Silent`] here.
pub fn footstep(kind: MobKind, baby: bool, sand: bool, lava: bool) -> Footstep {
    use Footstep::{Block, Own, Silent};
    use MobKind as K;
    if !emits_sounds(kind) {
        return Silent;
    }
    match kind {
        K::IronGolem => Own(StepCue::IronGolem),
        K::Llama | K::TraderLlama => Own(StepCue::Llama),
        K::Camel if sand => Own(StepCue::CamelSand),
        K::Camel => Own(StepCue::Camel),
        K::CamelHusk if sand => Own(StepCue::CamelHuskSand),
        K::CamelHusk => Own(StepCue::CamelHusk),
        K::Turtle if baby => Own(StepCue::BabyTurtle),
        K::Turtle => Own(StepCue::Turtle),
        K::Armadillo => Own(StepCue::Armadillo),
        K::Chicken if baby => Own(StepCue::BabyChicken),
        K::Chicken => Own(StepCue::Chicken),
        // `AbstractCow`: mooshrooms keep the classic cow's sound set.
        K::Cow | K::Mooshroom => Own(StepCue::Cow),
        K::Horse | K::Donkey | K::Mule | K::SkeletonHorse | K::ZombieHorse => Footstep::Horse,
        K::Frog => Own(StepCue::Frog),
        K::Goat => Footstep::Goat,
        K::Panda => Own(StepCue::Panda),
        K::Parrot => Own(StepCue::Parrot),
        K::Pig if baby => Own(StepCue::BabyPig),
        K::Pig => Own(StepCue::Pig),
        K::PolarBear => Own(StepCue::PolarBear),
        K::Sheep => Own(StepCue::Sheep),
        K::Sniffer => Own(StepCue::Sniffer),
        K::Wolf if baby => Own(StepCue::BabyWolf),
        K::Wolf => Own(StepCue::Wolf),
        K::Creaking => Own(StepCue::Creaking),
        K::Hoglin => Own(StepCue::Hoglin),
        K::Piglin => Own(StepCue::Piglin),
        K::PiglinBrute => Own(StepCue::PiglinBrute),
        K::Ravager => Own(StepCue::Ravager),
        K::Skeleton => Own(StepCue::Skeleton),
        K::Stray => Own(StepCue::Stray),
        K::WitherSkeleton => Own(StepCue::WitherSkeleton),
        K::Bogged => Own(StepCue::Bogged),
        K::Parched => Own(StepCue::Parched),
        K::Spider | K::CaveSpider => Own(StepCue::Spider),
        K::Strider if lava => Own(StepCue::StriderLava),
        K::Strider => Own(StepCue::Strider),
        K::Zoglin => Own(StepCue::Zoglin),
        K::Zombie | K::ZombifiedPiglin => Own(StepCue::Zombie),
        K::Husk => Own(StepCue::Husk),
        K::Drowned => Own(StepCue::Drowned),
        K::ZombieVillager => Own(StepCue::ZombieVillager),
        K::Frostbite => Own(StepCue::Frostbite),
        K::Warden => Footstep::Warden,
        // Empty overrides.
        K::Allay
        | K::Bee
        | K::Cod
        | K::Salmon
        | K::TropicalFish
        | K::Pufferfish
        | K::Tadpole
        | K::HappyGhast
        | K::Nautilus
        | K::ZombieNautilus
        | K::CopperGolem => Silent,
        _ => Block,
    }
}

/// `getSwimSound` for `kind`, as `Entity.waterSwimSound` plays it; the
/// skeleton horse's depends on the ground and its rider (`gallop`: its
/// gallop counter after counting this step, `None` when not ridden).
pub fn swim(kind: MobKind, baby: bool, on_ground: bool, gallop: Option<u32>) -> Option<StepCue> {
    use MobKind as K;
    if !emits_sounds(kind) {
        return None;
    }
    Some(match kind {
        K::Cod | K::Salmon | K::TropicalFish | K::Pufferfish | K::Tadpole => StepCue::FishSwim,
        K::Turtle => StepCue::TurtleSwim,
        K::Dolphin => StepCue::DolphinSwim,
        K::Axolotl => StepCue::AxolotlSwim,
        K::Drowned => StepCue::DrownedSwim,
        K::Nautilus if baby => StepCue::BabyNautilusSwim,
        K::Nautilus => StepCue::NautilusSwim,
        K::ZombieNautilus => StepCue::ZombieNautilusSwim,
        K::SkeletonHorse if on_ground => match gallop {
            None => StepCue::SkeletonHorseStepWater,
            Some(n) if n > 5 && n % 3 == 0 => StepCue::SkeletonHorseGallopWater,
            Some(n) if n <= 5 => StepCue::SkeletonHorseStepWater,
            Some(_) => StepCue::SkeletonHorseSwim,
        },
        K::SkeletonHorse => StepCue::SkeletonHorseSwim,
        _ if monster_swim(kind) => StepCue::HostileSwim,
        _ => StepCue::GenericSwim,
    })
}

/// A slime's or magma cube's landing squish (`landing`) or jump sound, by
/// size (`isTiny`: size 1), and its `getSoundVolume` (0.4 × size) and pitch
/// centre (the squish's `1 / 0.8`; the jump's `getSoundPitch`, 1.4 for a
/// tiny cube and 0.8 otherwise), or `None` for other mobs.
pub fn cube_hop(kind: MobKind, size: u8, landing: bool) -> Option<(StepCue, f32, f32)> {
    let tiny = size <= 1;
    let cue = match (kind, landing, tiny) {
        (MobKind::Slime, true, false) => StepCue::SlimeSquish,
        (MobKind::Slime, true, true) => StepCue::SlimeSquishSmall,
        (MobKind::Slime, false, false) => StepCue::SlimeJump,
        (MobKind::Slime, false, true) => StepCue::SlimeJumpSmall,
        (MobKind::MagmaCube, true, false) => StepCue::MagmaCubeSquish,
        (MobKind::MagmaCube, true, true) => StepCue::MagmaCubeSquishSmall,
        (MobKind::MagmaCube, false, _) => StepCue::MagmaCubeJump,
        _ => return None,
    };
    let pitch = if landing {
        1.0 / 0.8
    } else if tiny {
        1.4
    } else {
        0.8
    };
    Some((cue, 0.4 * f32::from(size), pitch))
}

/// `getFlopSound` for a mob that flops on land, or `None`.
pub fn flop(kind: MobKind) -> Option<StepCue> {
    Some(match kind {
        MobKind::Cod => StepCue::CodFlop,
        MobKind::Salmon => StepCue::SalmonFlop,
        MobKind::TropicalFish => StepCue::TropicalFishFlop,
        MobKind::Pufferfish => StepCue::PufferfishFlop,
        MobKind::Tadpole => StepCue::TadpoleFlop,
        MobKind::Guardian => StepCue::GuardianFlop,
        MobKind::ElderGuardian => StepCue::ElderGuardianFlop,
        _ => return None,
    })
}

/// v1.2 Track 7: `Monster.getSwimSplashSound` and `Hoglin`'s:
/// `entity.hostile.splash`, for every kind whose Java class extends
/// `Monster` (checked against the 26.3 class tree: the illagers and
/// raiders, piglins, skeletons, zombies and their kin, spiders, the
/// guardians, silverfish, endermites, the breeze, creaking, warden, vex,
/// witch, blaze, enderman, creeper, zoglin and the Wither) and the hoglin.
/// The strider, slimes, ghast, phantom and shulker aren't monsters there.
pub(crate) fn monster_splash(kind: MobKind) -> bool {
    use MobKind as K;
    matches!(
        kind,
        K::Zombie
            | K::Husk
            | K::Drowned
            | K::ZombieVillager
            | K::ZombifiedPiglin
            | K::Skeleton
            | K::Stray
            | K::Bogged
            | K::Parched
            | K::WitherSkeleton
            | K::Creeper
            | K::Spider
            | K::CaveSpider
            | K::Enderman
            | K::Endermite
            | K::Silverfish
            | K::Blaze
            | K::Witch
            | K::Guardian
            | K::ElderGuardian
            | K::Piglin
            | K::PiglinBrute
            | K::Hoglin
            | K::Zoglin
            | K::Pillager
            | K::Vindicator
            | K::Evoker
            | K::Illusioner
            | K::Ravager
            | K::Vex
            | K::Breeze
            | K::Creaking
            | K::Warden
            | K::Wither
            | K::Frostbite
            | K::Giant
    )
}

/// `Monster.getSwimSound` (and `Hoglin`'s): `entity.hostile.swim`.
fn monster_swim(kind: MobKind) -> bool {
    use MobKind as K;
    matches!(
        kind,
        K::Zombie
            | K::Skeleton
            | K::Creeper
            | K::Spider
            | K::CaveSpider
            | K::ZombifiedPiglin
            | K::Enderman
            | K::Blaze
            | K::WitherSkeleton
            | K::Husk
            | K::Witch
            | K::ZombieVillager
            | K::Piglin
            | K::PiglinBrute
            | K::Hoglin
            | K::Zoglin
            | K::Strider
            | K::Pillager
            | K::Stray
            | K::Bogged
            | K::Parched
            | K::Creaking
            | K::Warden
            | K::Vindicator
            | K::Evoker
            | K::Vex
            | K::Ravager
            | K::Illusioner
            | K::Wither
            | K::Frostbite
            | K::Giant
    )
}

/// `Entity.waterSwimSound`'s volume: `min(1, sqrt(x² 0.2 + y² + z² 0.2)
/// × 0.35)` of the move this tick (blocks a tick), or 0.4 for a ridden
/// mount (its rider's motion); then `Turtle` (× 1.5) and `SkeletonHorse`
/// (0.3 on the bottom, else `min(0.1, v × 25)`) adjust it.
pub fn swim_volume(kind: MobKind, delta: glam::DVec3, ridden: bool, on_ground: bool) -> f32 {
    let scale = if ridden { 0.4 } else { 0.35 };
    let v = ((delta.x * delta.x * 0.2 + delta.y * delta.y + delta.z * delta.z * 0.2).sqrt() as f32 * scale).min(1.0);
    match kind {
        MobKind::Turtle => v * 1.5,
        MobKind::SkeletonHorse if on_ground => 0.3,
        MobKind::SkeletonHorse => (v * 25.0).min(0.1),
        _ => v,
    }
}

/// `AbstractHorse.playStepSound`'s choice, with the block's sound type
/// already known (`wood`: Java's `isWoodSoundType`, the WOOD, NETHER_WOOD,
/// STEM, CHERRY_WOOD and BAMBOO_WOOD types). `gallop` is the ridden
/// horse's counter after counting this step (`None` when it isn't ridden
/// or can't gallop: donkeys and mules); `None` back is a skipped step.
pub fn horse_step(baby: bool, wood: bool, gallop: Option<u32>) -> Option<StepCue> {
    match gallop {
        Some(n) if n > 5 && n % 3 == 0 => Some(StepCue::HorseGallop),
        Some(n) if n <= 5 => Some(StepCue::HorseWood),
        Some(_) => None,
        None if wood => Some(StepCue::HorseWood),
        None if baby => Some(StepCue::BabyHorse),
        None => Some(StepCue::Horse),
    }
}

/// `AbstractHorse.canGallop`: not donkeys and mules (`AbstractChestedHorse`).
pub fn can_gallop(kind: MobKind) -> bool {
    matches!(kind, MobKind::Horse | MobKind::SkeletonHorse | MobKind::ZombieHorse)
}

/// `BlockTags.CAMEL_SAND_STEP_SOUND_BLOCKS` (26.3: `#sand`, which is
/// sand, red sand and suspicious sand, and `#concrete_powders`).
pub fn camel_sand(block: Block) -> bool {
    use crate::datapack::game_tags::{BlockTag, block_or};
    block_or(BlockTag::CamelSandStepSoundBlocks, block, || {
        matches!(block, Block::SAND | Block::RED_SAND)
            || crate::world::archaeology::decode(block).is_some_and(|(gravel, _)| !gravel)
            || block.concrete_powder_color().is_some()
    })
}

/// `Entity.nextStep` and its overrides, from the current `moveDist`.
pub fn next_step(kind: MobKind, move_dist: f32) -> f32 {
    match kind {
        MobKind::Turtle => move_dist + 0.15,
        MobKind::Strider => move_dist + 0.6,
        MobKind::Warden => move_dist + 0.55,
        _ => move_dist.floor() + 1.0,
    }
}

/// Java's `moveDist` and `nextStep` for one plain mob (`nextStep` is
/// `(int) moveDist + 1`); true when a step plays.
pub fn advance(move_dist: &mut f32, next_step: &mut f32, horizontal: f32) -> bool {
    *move_dist += horizontal * 0.6;
    if *move_dist > *next_step {
        *next_step = move_dist.floor() + 1.0;
        return true;
    }
    false
}

/// v1.0 second gap round R16: `getAmbientSoundInterval` in ticks: `Mob`'s
/// 80, 120 for animals, golems, water animals and cats (`Animal`,
/// `AbstractGolem`, `WaterAnimal`, `AgeableWaterCreature`), 160 for
/// guardians, 200 for turtles, 400 for horses, llamas and camels
/// (`AbstractHorse`), 900 for ocelots, and a happy ghast's 120 six times
/// over while ridden.
pub fn ambient_interval(kind: MobKind, ridden: bool) -> i32 {
    use MobKind as K;
    match kind {
        K::Ocelot => 900,
        K::Turtle => 200,
        K::Guardian | K::ElderGuardian => 160,
        K::Horse
        | K::Donkey
        | K::Mule
        | K::SkeletonHorse
        | K::ZombieHorse
        | K::Llama
        | K::TraderLlama
        | K::Camel
        | K::CamelHusk => 400,
        K::HappyGhast if ridden => 720,
        K::Pig
        | K::Cow
        | K::Sheep
        | K::Chicken
        | K::Mooshroom
        | K::Rabbit
        | K::Goat
        | K::Wolf
        | K::Cat
        | K::Fox
        | K::Parrot
        | K::Bee
        | K::Frog
        | K::PolarBear
        | K::Panda
        | K::Armadillo
        | K::Sniffer
        | K::Axolotl
        | K::Hoglin
        | K::Strider
        | K::HappyGhast
        | K::Nautilus
        | K::ZombieNautilus
        | K::IronGolem
        | K::SnowGolem
        | K::CopperGolem
        | K::Shulker
        | K::Cod
        | K::Salmon
        | K::TropicalFish
        | K::Pufferfish
        | K::Tadpole
        | K::Squid
        | K::GlowSquid
        | K::Dolphin => 120,
        _ => 80,
    }
}

impl super::mob::Mob {
    /// v1.0 second gap round R16: `random.nextInt(bound)` from the mob's
    /// own stream (a splitmix64 seeded from its uid), for its sound rolls.
    pub(crate) fn sound_roll(&mut self, bound: u32) -> u32 {
        if self.sound_rng == 0 {
            self.sound_rng = (u64::from(self.uid) << 1 | 1) ^ 0x5D0D_5EED_A3B1_9C47;
        }
        self.sound_rng = self.sound_rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.sound_rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (((z >> 32) * u64::from(bound)) >> 32) as u32
    }

    /// Carrying a rider (`isVehicle`).
    pub(crate) fn ridden(&self) -> bool {
        self.mount.as_ref().is_some_and(|s| s.rider.is_some() || s.passenger.is_some())
    }
    /// `Entity.applyMovementEmissionAndPlaySound` after this update's move
    /// (`moved`, the whole update's displacement): the step or swim sound
    /// it plays, if any, pushed to `events`.
    pub(crate) fn step_sounds<W: super::MobWorld + ?Sized>(
        &mut self,
        world: &W,
        moved: glam::DVec3,
        events: &mut Vec<super::EntityEvent>,
    ) {
        use super::{EntityEvent, MobSound};
        use crate::world::block::Block;
        // `getOnPos`: the block 0.2 below the feet.
        let below = (self.pos - glam::DVec3::Y * 0.2).floor().as_ivec3();
        let supporting = world.block(below).unwrap_or(Block::AIR);
        let climbing = supporting.is_climbable();
        let distance = if climbing { moved.length() } else { moved.with_y(0.0).length() } as f32;
        self.move_dist += distance * 0.6;
        if self.move_dist <= self.next_step || supporting == Block::AIR {
            return;
        }
        let ridden = self.ridden();
        let baby = self.is_baby();
        if self.on_ground || climbing {
            self.next_step = next_step(self.kind, self.move_dist);
            let lava = world.block(self.pos.floor().as_ivec3()).is_some_and(|b| b.is_lava());
            let sound = match footstep(self.kind, baby, camel_sand(supporting), lava) {
                Footstep::Silent => return,
                // `SulfurCube.playStepSound`: nothing while it carries a block.
                Footstep::Block if self.kind == MobKind::SulfurCube && self.sulfur_has_block() => return,
                Footstep::Block => MobSound::BlockStep(self.kind, supporting),
                Footstep::Own(cue) => MobSound::Step(self.kind, cue),
                Footstep::Goat => MobSound::GoatStep,
                Footstep::Warden => MobSound::Warden(crate::entity::warden::Cue::Step),
                Footstep::Horse => {
                    // `if (!blockState.liquid())`, and a snow layer above
                    // gives its sound type.
                    if supporting.is_fluid() {
                        return;
                    }
                    let above = world.block(below + glam::IVec3::Y).unwrap_or(Block::AIR);
                    use crate::world::overworld_blocks::{SNOW_LAYER, SNOW_LAYERS_2, SNOW_LAYERS_8};
                    let snow = above == SNOW_LAYER || (SNOW_LAYERS_2..=SNOW_LAYERS_8).contains(&above.0);
                    let block = if snow { above } else { supporting };
                    let gallop = (ridden && can_gallop(self.kind)).then(|| {
                        self.gallop_steps += 1;
                        self.gallop_steps
                    });
                    MobSound::HorseStep { baby, horse: self.kind == MobKind::Horse, gallop, block }
                }
            };
            events.push(EntityEvent::Sound { sound, pos: self.pos });
        } else if self.in_water {
            self.next_step = next_step(self.kind, self.move_dist);
            let gallop = (self.kind == MobKind::SkeletonHorse && ridden && self.on_ground).then(|| {
                self.gallop_steps += 1;
                self.gallop_steps
            });
            let gallop = if ridden { gallop.or(Some(self.gallop_steps)) } else { None };
            if let Some(cue) = swim(self.kind, baby, self.on_ground, gallop) {
                // Blocks a tick: the update's move over its ticks.
                let delta = if ridden { self.vel / 20.0 } else { moved };
                let volume = swim_volume(self.kind, delta, ridden, self.on_ground);
                let hundredths = (volume * 100.0).round().clamp(0.0, 255.0) as u8;
                if hundredths > 0 {
                    events
                        .push(EntityEvent::Sound { sound: MobSound::Swim(self.kind, cue, hundredths), pos: self.pos });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_every_five_thirds_of_a_block() {
        let (mut dist, mut next) = (0.0, 0.0);
        let steps = (0..990).filter(|_| advance(&mut dist, &mut next, 0.01)).count();
        // 9.9 blocks: moveDist 5.94; a step passing 0, then each whole number.
        assert_eq!(steps, 6);
        assert_eq!(StepCue::of(MobKind::Turtle, true, false), Some(StepCue::BabyTurtle));
        assert_eq!(StepCue::of(MobKind::Camel, false, true), Some(StepCue::CamelSand));
        assert_eq!(StepCue::of(MobKind::Cow, false, false), Some(StepCue::Cow));
        assert!(camel_sand(crate::world::block::Block::RED_SAND));
    }

    #[test]
    fn every_mob_steps_as_java_s_play_step_sound() {
        use Footstep::*;
        // `MovementEmission.EVENTS`: silverfish and endermites override
        // `playStepSound` but never reach it.
        assert_eq!(footstep(MobKind::Silverfish, false, false, false), Silent);
        assert_eq!(footstep(MobKind::Endermite, false, false, false), Silent);
        assert_eq!(swim(MobKind::Squid, false, false, None), None);
        // The block's own step for mobs without an override.
        for k in [MobKind::Creeper, MobKind::Villager, MobKind::Fox, MobKind::Cat, MobKind::Witch, MobKind::SnowGolem] {
            assert_eq!(footstep(k, false, false, false), Block, "{k:?}");
        }
        assert_eq!(footstep(MobKind::Bee, false, false, false), Silent);
        assert_eq!(footstep(MobKind::Tadpole, false, false, false), Silent);
        assert_eq!(footstep(MobKind::CaveSpider, false, false, false), Own(StepCue::Spider));
        assert_eq!(footstep(MobKind::ZombifiedPiglin, false, false, false), Own(StepCue::Zombie));
        assert_eq!(footstep(MobKind::Mooshroom, false, false, false), Own(StepCue::Cow));
        assert_eq!(footstep(MobKind::Strider, false, false, true), Own(StepCue::StriderLava));
        assert_eq!(footstep(MobKind::Pig, true, false, false), Own(StepCue::BabyPig));
        assert_eq!(footstep(MobKind::Warden, false, false, false), Warden);
        assert_eq!(footstep(MobKind::Mule, false, false, false), Horse);
        // Every own cue names a different Java event.
        let events: std::collections::HashSet<_> = StepCue::ALL.iter().map(|c| c.event()).collect();
        assert_eq!(events.len(), StepCue::ALL.len());
    }

    #[test]
    fn horses_step_on_wood_and_gallop_when_ridden() {
        assert_eq!(horse_step(false, false, None), Some(StepCue::Horse));
        assert_eq!(horse_step(true, false, None), Some(StepCue::BabyHorse));
        assert_eq!(horse_step(true, true, None), Some(StepCue::HorseWood));
        let ridden: Vec<_> = (1..=12).map(|n| horse_step(false, false, Some(n))).collect();
        assert!(ridden[..5].iter().all(|s| *s == Some(StepCue::HorseWood)));
        assert_eq!(ridden[5], Some(StepCue::HorseGallop)); // 6
        assert_eq!(ridden[6], None);
        assert_eq!(ridden[8], Some(StepCue::HorseGallop)); // 9
        assert!(!can_gallop(MobKind::Donkey));
    }

    #[test]
    fn turtles_striders_and_wardens_step_more_often() {
        assert_eq!(next_step(MobKind::Turtle, 2.5), 2.65);
        assert_eq!(next_step(MobKind::Strider, 2.5), 3.1);
        assert_eq!(next_step(MobKind::Warden, 2.5), 3.05);
        assert_eq!(next_step(MobKind::Cow, 2.5), 3.0);
        assert_eq!(swim(MobKind::Zombie, false, false, None), Some(StepCue::HostileSwim));
        assert_eq!(swim(MobKind::Cow, false, false, None), Some(StepCue::GenericSwim));
        assert_eq!(swim(MobKind::Salmon, false, false, None), Some(StepCue::FishSwim));
        assert_eq!(swim(MobKind::SkeletonHorse, false, true, None), Some(StepCue::SkeletonHorseStepWater));
        assert!((swim_volume(MobKind::Turtle, glam::DVec3::new(0.0, 0.1, 0.0), false, false) - 0.0525).abs() < 1e-6);
    }
}
