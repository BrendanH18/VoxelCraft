//! Java animal age, temptation and courtship. Add a food arm to
//! `MobKind::breeding_food` to opt another species into the shared baby API.
use crate::session::events::Trigger;
use glam::{DVec3, IVec3};
use serde_json::{Value, json};

use super::{Ctx, Entities, EntityEvent, Mob, MobKind, MobWorld, PlayerId, Rng};
use crate::{color::DyeColor, inventory::Stack, item::Item, particles};
mod lifecycle;
pub mod long_jump;
mod ram;

pub const BABY_AGE: i32 = -24000;
pub const BREEDING_COOLDOWN: i32 = 6000;
pub const LOVE_SECONDS: f32 = 30.0;
pub const COURTSHIP_SECONDS: f32 = 3.0;

#[derive(Clone, Debug)]
pub struct State {
    pub love: f32,
    pub love_by: Option<PlayerId>,
    pub courtship: f32,
    pub home: IVec3,
    pub pregnant: bool,
    pub owner: Option<PlayerId>,
    /// `TamableAnimal.orderedToSit` (saved as `sitting`, Java's `Sitting`).
    pub sitting: bool,
    /// `isInSittingPose`: set by `SitWhenOrderedToGoal` once an ordered pet
    /// is on the ground and out of water (never saved; a load sits it, as
    /// `readAdditionalSaveData` does).
    pub sit_pose: bool,
    pub collar: DyeColor,
    growth: f32,
    hearts: f32,
    pub grazing: f32,
    pub variant: u8,
    pub sleeping: bool,
    pub begging: bool,
    pub trusted: [Option<PlayerId>; 2],
    pub mouth: Option<Stack>,
    pub mouth_time: f32,
    pub perched: Option<u8>,
    pub dancing: bool,
    /// Goat head lowering (0..1) and the running RAM activity are transient.
    pub ramming: f32,
    ram: Option<ram::Ram>,
    pub ram_cooldown: f32,
    pub jump_cooldown: f32,
    /// v1.0 gap Track 2f: the goat's `Pose.LONG_JUMPING` (not saved:
    /// Java's `Pose` is written only as entity data the client reads).
    pub long_jumping: bool,
    /// v1.0 gap Track 2g: a running `LongJumpToRandomPos` and the ticks
    /// left of `LongJumpMidJump` (never saved, as Java's running behaviours
    /// aren't; `jump_cooldown` is `LONG_JUMP_COOLDOWN_TICKS`, saved).
    pub(crate) long_jump: Option<Box<long_jump::LongJump>>,
    pub(crate) mid_jump_left: i32,
    pub horns: u8,
    /// v1.14 Track 12: which horn a one-horned goat has: `hasLeftHorn` with
    /// `hasRightHorn` gone (saved as `left_horn`, only when set).
    pub left_horn: bool,
    pub horn_kind: u8,
    pub screaming: bool,
    /// `BreedGoal.partner`: its uid and latest position, kept by
    /// `tick_animals` while the partner can still mate (never saved).
    pub partner: Option<(u32, DVec3)>,
    /// `BreedGoal.tick` reached `breed()` with this partner this tick.
    pub breed_now: Option<u32>,
    /// R11b: a cow's, pig's or chicken's sound variant other than `classic`
    /// (saved as `sound_variant`, its registry name, only when set).
    pub sound_variant: Option<FarmVoice>,
    /// R11c: `Rabbit.moreCarrotTicks` (saved as `more_carrot_ticks`, Java's
    /// `MoreCarrotTicks`, only when set): a rabbit that ate a carrot waits
    /// before it raids again.
    pub more_carrot_ticks: i32,
    /// R16b: `Wolf.isWet`, `isShaking` and `shakeAnim` (never saved, as
    /// Java's aren't), and `Cat.tickCount` for its begging.
    pub wet: bool,
    pub shaking: bool,
    pub shake: f32,
    pub(crate) pet_ticks: u32,
    /// v1.14 Track 5: `Chicken.isChickenJockey` (saved as `chicken_jockey`,
    /// only when set).
    pub chicken_jockey: bool,
}

/// R11b: Java 26.3's non-classic sound variants (`cow_sound_variant`,
/// `pig_sound_variant`, `chicken_sound_variant`): `CowSoundVariants`'
/// `moody`, `PigSoundVariants`' `big` and `mini`, `ChickenSoundVariants`'
/// `picky`. `finalizeSpawn` picks one of a kind's variants at random
/// (`pickRandomSoundVariant`, classic included); a bred baby keeps the
/// classic default.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FarmVoice {
    CowMoody,
    PigBig,
    PigMini,
    ChickenPicky,
    /// R16b: `WolfSoundVariants`' `puglin`, `sad`, `angry`, `grumpy`, `big`
    /// and `cute`, and `CatSoundVariants`' `royal` (saved the same way).
    WolfPuglin,
    WolfSad,
    WolfAngry,
    WolfGrumpy,
    WolfBig,
    WolfCute,
    CatRoyal,
}

impl FarmVoice {
    /// The registry name, without `minecraft:`.
    pub fn name(self) -> &'static str {
        match self {
            FarmVoice::CowMoody => "moody",
            FarmVoice::PigBig => "big",
            FarmVoice::PigMini => "mini",
            FarmVoice::ChickenPicky => "picky",
            FarmVoice::WolfPuglin => "puglin",
            FarmVoice::WolfSad => "sad",
            FarmVoice::WolfAngry => "angry",
            FarmVoice::WolfGrumpy => "grumpy",
            FarmVoice::WolfBig => "big",
            FarmVoice::WolfCute => "cute",
            FarmVoice::CatRoyal => "royal",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        [FarmVoice::CowMoody, FarmVoice::PigBig, FarmVoice::PigMini, FarmVoice::ChickenPicky]
            .into_iter()
            .find(|v| v.name() == name)
    }

    /// R16b: `kind`'s variant called `name` (a wolf's `big` isn't a pig's).
    pub fn for_kind(kind: MobKind, name: &str) -> Option<Self> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        FarmVoice::of(kind).iter().flatten().copied().find(|v| v.name() == name)
    }

    /// A kind's sound variants in registry order, `None` for `classic`.
    pub fn of(kind: MobKind) -> &'static [Option<FarmVoice>] {
        match kind {
            MobKind::Cow => &[None, Some(FarmVoice::CowMoody)],
            MobKind::Pig => &[None, Some(FarmVoice::PigBig), Some(FarmVoice::PigMini)],
            MobKind::Chicken => &[None, Some(FarmVoice::ChickenPicky)],
            // R16b: `Wolf` and `Cat.finalizeSpawn`'s `pickRandomSoundVariant`.
            MobKind::Wolf => &[
                None,
                Some(FarmVoice::WolfPuglin),
                Some(FarmVoice::WolfSad),
                Some(FarmVoice::WolfAngry),
                Some(FarmVoice::WolfGrumpy),
                Some(FarmVoice::WolfBig),
                Some(FarmVoice::WolfCute),
            ],
            MobKind::Cat => &[None, Some(FarmVoice::CatRoyal)],
            _ => &[],
        }
    }

    /// Whether this variant's sounds belong to `kind` and age: pigs' and
    /// chickens' variants have their classic baby sounds (`baby_sounds`), a
    /// cow's have none.
    fn speaks(self, kind: MobKind, baby: bool) -> bool {
        FarmVoice::of(kind).contains(&Some(self)) && (kind == MobKind::Cow || !baby)
    }
}
impl State {
    pub fn new(pos: DVec3) -> Self {
        Self {
            love: 0.0,
            love_by: None,
            courtship: 0.0,
            home: pos.floor().as_ivec3(),
            pregnant: false,
            owner: None,
            sitting: false,
            sit_pose: false,
            collar: DyeColor::Red,
            growth: 0.0,
            hearts: 0.0,
            grazing: 0.0,
            variant: 0,
            sleeping: false,
            begging: false,
            trusted: [None; 2],
            mouth: None,
            mouth_time: 0.0,
            perched: None,
            dancing: false,
            ramming: 0.0,
            ram: None,
            ram_cooldown: 30.0,
            jump_cooldown: 30.0,
            long_jumping: false,
            long_jump: None,
            mid_jump_left: 0,
            horns: 2,
            left_horn: false,
            horn_kind: 0,
            screaming: false,
            partner: None,
            breed_now: None,
            sound_variant: None,
            more_carrot_ticks: 0,
            wet: false,
            shaking: false,
            shake: 0.0,
            pet_ticks: 0,
            chicken_jockey: false,
        }
    }
}
impl MobKind {
    /// Java 1.21 breeding food. A food predicate and `is_breedable` arm are
    /// the only registration needed for the generic mating/baby pipeline.
    pub fn breeding_food(self, food: Item) -> bool {
        // v1.8 Track 2: a pack's change to the mob's food tag.
        if let Some(v) =
            crate::datapack::game_tags::breeding_tag(self).and_then(|t| crate::datapack::game_tags::item(t, food))
        {
            return v;
        }
        match self {
            Self::Sniffer => food == Item::TORCHFLOWER_SEEDS,
            Self::Bee => food.block().is_some_and(super::bee::flower),
            Self::Cow | Self::Mooshroom | Self::Sheep => food == Item::WHEAT,
            Self::Frog | Self::Tadpole => food == Item::SLIME_BALL,
            Self::Panda => food == Item::from_block(crate::world::overworld_blocks::BAMBOO),
            Self::Armadillo => food == Item::SPIDER_EYE,
            Self::Ocelot => matches!(food, Item::COD | Item::SALMON),
            Self::Pig => matches!(food, Item::CARROT | Item::POTATO | Item::BEETROOT),
            Self::Chicken => seeds(food),
            Self::Wolf => wolf_food(food),
            Self::Fox => matches!(food, Item::SWEET_BERRIES | Item::GLOW_BERRIES),
            Self::Rabbit => {
                food == Item::CARROT
                    || food == Item::GOLDEN_CARROT
                    || food == Item::from_block(crate::world::block::Block::DANDELION)
            }
            Self::Goat => food == Item::WHEAT,
            Self::Cat => matches!(food, Item::COD | Item::SALMON),
            Self::Hoglin => food == Item::from_block(crate::world::nether_biome_blocks::CRIMSON_FUNGUS),
            Self::Strider => food == Item::from_block(crate::world::nether_biome_blocks::WARPED_FUNGUS),
            Self::Turtle => food == Item::from_block(crate::world::overworld_blocks::SEAGRASS),
            Self::Axolotl => food == Item::TROPICAL_FISH_BUCKET,
            Self::Horse | Self::Donkey => {
                matches!(food, Item::GOLDEN_CARROT | Item::GOLDEN_APPLE | Item::ENCHANTED_GOLDEN_APPLE)
                    && super::mounts::food(self, food).is_some()
            }
            Self::Llama | Self::TraderLlama => {
                food == Item::from_block(crate::world::block::Block::HAY_BALE)
                    && super::mounts::food(self, food).is_some()
            }
            Self::Camel => food == Item::from_block(crate::world::block::Block::CACTUS),
            Self::Nautilus => super::nautilus::food(food),
            _ => false,
        }
    }
    pub fn has_animal_state(self) -> bool {
        self.is_breedable() || matches!(self, Self::Parrot | Self::PolarBear)
    }
    pub fn is_breedable(self) -> bool {
        matches!(
            self,
            Self::Sniffer
                | Self::Bee
                | Self::Wolf
                | Self::Fox
                | Self::Rabbit
                | Self::Goat
                | Self::Cow
                | Self::Mooshroom
                | Self::Frog
                | Self::Panda
                | Self::Armadillo
                | Self::Ocelot
                | Self::Sheep
                | Self::Pig
                | Self::Chicken
                | Self::Cat
                | Self::Hoglin
                | Self::Strider
                | Self::Turtle
                | Self::Axolotl
                | Self::Horse
                | Self::Donkey
                | Self::Llama
                | Self::TraderLlama
                | Self::Camel
                | Self::Nautilus
        )
    }
    /// R11: Java's `Animal` class (`instanceof Animal`, which a boat's seat
    /// reads): the breedable kinds and the other `Animal` subclasses
    /// (mules, undead horses, camel husks, parrots, polar bears, zombie
    /// nautiluses, happy ghasts).
    pub fn is_java_animal(self) -> bool {
        self.is_breedable()
            || matches!(
                self,
                Self::Mule
                    | Self::SkeletonHorse
                    | Self::ZombieHorse
                    | Self::CamelHusk
                    | Self::Parrot
                    | Self::PolarBear
                    | Self::ZombieNautilus
                    | Self::HappyGhast
            )
    }
    /// Mates must match, except that a horse and a donkey make a mule. A
    /// llama courts trader llamas too, never the other way around
    /// (`BreedGoal`'s partner class is the animal's own).
    pub fn can_mate_with(self, other: MobKind) -> bool {
        self == other
            || matches!(
                (self, other),
                (Self::Horse, Self::Donkey) | (Self::Donkey, Self::Horse) | (Self::Llama, Self::TraderLlama)
            )
    }
}
/// `AgeableMob.getSpeedUpSecondsWhenFeeding`: `(int)(ticks / 20 * 0.1F)`.
pub(crate) fn speed_up_seconds(ticks_left: i32) -> i32 {
    ((ticks_left / 20) as f32 * 0.1) as i32
}

impl Mob {
    pub fn ready_to_breed(&self) -> bool {
        self.alive()
            && self.armadillo.as_ref().is_none_or(|s| !s.scared())
            && self.age == 0
            && !self.baby
            && self.animal.as_ref().is_some_and(|a| {
                a.love > 0.0
                    && !a.sitting
                    && !a.pregnant
                    && (!matches!(self.kind, MobKind::Cat | MobKind::Wolf) || a.owner.is_some())
                    // `AbstractHorse.canParent`: tamed and at full health.
                    && (!super::mounts::equine(self.kind)
                        || self.mount.as_ref().is_some_and(|s| s.tame) && self.health >= self.max_health())
            })
    }
    /// Feeding a baby removes 10% of its remaining growth time, rounded to
    /// whole seconds as Java's ageUp does. Never starts love mode.
    /// v1.0 gap Track 2c: `Animal.mobInteract` ages it up *forced*
    /// (`ageUp(getSpeedUpSecondsWhenFeeding(-age), true)`), so the time
    /// it skipped is kept as [`Mob::forced_age`], carried into adulthood
    /// as its starting age, with the 40 ticks of particles.
    pub fn feed_growth(&mut self) {
        if self.kind == MobKind::Turtle {
            self.grow = (self.grow + ((1200.0 - self.grow) * 0.1).floor()).min(1200.0);
            self.age = -((1200.0 - self.grow) * 20.0) as i32;
        } else if self.age < 0 {
            // `getSpeedUpSecondsWhenFeeding`: `(int)(ticks / 20 * 0.1F)`.
            self.age_up(((self.age.saturating_neg() / 20) as f32 * 0.1) as i32, true);
        }
    }
    /// v1.0 gap Track 3b: `AgeableMob.ageUp(seconds, forced)`: older by
    /// `seconds`, at most to adulthood; forced growth adds to
    /// [`Mob::forced_age`] and starts 40 ticks of particles; coming of age
    /// this way, the adult takes the forced age as its age (counting down).
    pub fn age_up(&mut self, seconds: i32, forced: bool) {
        let old = self.age;
        let age = (old + seconds * 20).min(0);
        self.age = age;
        if forced {
            self.forced_age += age - old;
            if self.forced_age_timer == 0 {
                self.forced_age_timer = 40;
            }
        }
        if self.age == 0 {
            self.age = self.forced_age;
        }
        self.baby = self.age < 0;
    }
    pub(super) fn advance_animal_age(&mut self, dt: f32) {
        // v1.0 gap Track 3b: `AgeableMob.aiStep` for a dolphin (no animal
        // state): the forced-growth particle every fourth tick, then a
        // baby a tick older a tick (unless age-locked) and a forced adult
        // a tick younger, down to 0.
        if self.kind == MobKind::Dolphin && self.alive() && (self.age != 0 || self.forced_age_timer > 0) {
            self.grow += dt * 20.0;
            let ticks = self.grow.floor() as i32;
            self.grow -= ticks as f32;
            for _ in 0..ticks {
                if self.forced_age_timer > 0 {
                    if self.forced_age_timer.is_multiple_of(4) {
                        self.forced_sparkles = self.forced_sparkles.saturating_add(1);
                    }
                    self.forced_age_timer -= 1;
                }
            }
            if !(self.age_locked && self.baby) {
                self.age = if self.age < 0 { (self.age + ticks).min(0) } else { (self.age - ticks).max(0) };
            }
            self.baby = self.age < 0;
            return;
        }
        // `AgeableMob.canAgeUp`: an age-locked baby stays one.
        if !self.alive() || self.kind == MobKind::Turtle && self.baby || self.age_locked && self.baby {
            return;
        }
        if self.baby && self.age == 0 {
            self.age = if self.kind == MobKind::Sniffer { -48000 } else { BABY_AGE };
        }
        if let Some(a) = &mut self.animal {
            a.growth += dt * 20.0;
            let ticks = a.growth.floor() as i32;
            a.growth -= ticks as f32;
            // v1.0 gap Track 2c: `AgeableMob.aiStep`'s forced-growth
            // particle every fourth tick of its 40.
            for _ in 0..ticks {
                if self.forced_age_timer > 0 {
                    if self.forced_age_timer.is_multiple_of(4) {
                        self.forced_sparkles = self.forced_sparkles.saturating_add(1);
                    }
                    self.forced_age_timer -= 1;
                }
            }
            self.age = if self.age < 0 { (self.age + ticks).min(0) } else { (self.age - ticks).max(0) };
            self.baby = self.age < 0;
        }
    }
}
impl Entities {
    /// Java 26.3 `AgeableMob.mobInteract` with a golden dandelion (v0.16
    /// Track D): on a baby animal outside `#cannot_be_age_locked` it toggles
    /// the age lock, resets the baby to its youngest age, uses up the flower
    /// and keeps a locked baby from despawning.
    fn use_golden_dandelion(&mut self, index: usize, held: Option<Stack>) -> Option<bool> {
        if held?.item != Item::from_block(crate::world::gen5_blocks::GOLDEN_DANDELION) {
            return None;
        }
        let m = self.mobs.get_mut(index)?;
        if !m.alive()
            || !m.baby
            || m.age_lock_ticks > 0
            || (m.animal.is_none() && !matches!(m.kind, MobKind::SulfurCube | MobKind::Dolphin))
            // v1.8 Track 2: `#cannot_be_age_locked`, a pack's change first.
            || crate::datapack::game_tags::entity(crate::datapack::game_tags::EntityTag::CannotBeAgeLocked, m.kind)
                .unwrap_or(matches!(m.kind, MobKind::ZombieHorse | MobKind::SkeletonHorse | MobKind::Villager))
        {
            return None;
        }
        m.age_locked = !m.age_locked;
        m.age_lock_ticks = 40;
        m.age = if m.kind == MobKind::Sniffer { -48000 } else { BABY_AGE };
        // A turtle's age is this clock.
        m.grow = 0.0;
        if m.age_locked {
            m.persistent = true;
        }
        // R16c: `AgeableMob`'s `GOLDEN_DANDELION_USE` as it locks the age,
        // `GOLDEN_DANDELION_UNUSE` as it frees it (`PLAYERS`, 1, 1, at the
        // mob's block).
        let cue = if m.age_locked {
            crate::event_cues::Cue::GoldenDandelionUse
        } else {
            crate::event_cues::Cue::GoldenDandelionUnuse
        };
        let at = m.pos.floor() + DVec3::splat(0.5);
        self.pending_sounds.push(super::EntityEvent::Sound { sound: super::MobSound::Event(cue), pos: at });
        Some(true)
    }

    /// Shared action. `Some(true)` consumes food; `Some(false)` uses an
    /// empty hand/owner command; `None` permits ordinary item actions.
    pub fn use_animal(&mut self, index: usize, held: Option<Stack>, player: PlayerId) -> Option<bool> {
        self.use_animal_with_materials(index, held, player, false)
    }
    pub fn use_animal_with_materials(
        &mut self,
        index: usize,
        held: Option<Stack>,
        player: PlayerId,
        infinite: bool,
    ) -> Option<bool> {
        if let Some(result) = self.use_lead_or_name(index, held, player, infinite) {
            return Some(result);
        }
        if let Some(result) = self.use_golden_dandelion(index, held) {
            return Some(result);
        }
        if let Some(result) = self.feed_dolphin(index, held) {
            return Some(result);
        }
        if self.mobs.get(index).is_some_and(|m| m.kind == MobKind::Panda) {
            return self.use_panda(index, held, player, infinite);
        }
        let m = self.mobs.get_mut(index)?;
        if !m.alive() {
            return None;
        }
        let food = held.map(|s| s.item);
        if m.kind == MobKind::Parrot
            && food.is_some_and(|f| {
                crate::datapack::game_tags::item_or(crate::datapack::game_tags::ItemTag::ParrotPoisonousFood, f, || {
                    f == Item::COOKIE
                })
            })
        {
            let kind = m.kind;
            let pos = m.pos;
            m.expect_hit("player_attack", Some(super::trident::Owner::Player(player)));
            m.damage(f32::MAX, None, &mut self.rng);
            // v1.14 Track 8: `LivingEntity.tickEffects` of the poison over
            // the twenty ticks it takes to die: one tick in four.
            let shape = kind.shape();
            let mut b = particles::Burst::one(particles::Kind::Effect, pos + DVec3::Y * shape.height * 0.5, DVec3::ONE);
            b.count = 5;
            b.spread = DVec3::new(shape.half_width, shape.height * 0.5, shape.half_width);
            let [r, g, b2] = crate::simulation::effects::Effect::Poison.colour().map(|c| f32::from(c) / 255.0);
            b.color = Some([r, g, b2, 1.0]);
            self.particles.push(particles::Request::Burst(b));
            self.drop_loot_with_fire(kind, pos, 0, false, false);
            return Some(true);
        }
        // Untamed horses and foals take food through the mount rules (temper, healing, growth).
        if super::mounts::equine(m.kind) && (m.baby || !m.mount.as_ref().is_some_and(|s| s.tame)) {
            return None;
        }
        // v1.14 Track 5: and grown ones too, unless somebody rides them
        // (`Animal.mobInteract` then).
        if super::mount_feeding::feeds(m.kind)
            && let Some(item) = food
            && !m.mount.as_ref().is_some_and(|s| s.ridden())
        {
            return self.feed_mount(index, item, player).filter(|used| *used);
        }
        let (tame, owned) = {
            let a = m.animal.as_ref()?;
            (a.owner.is_some(), a.owner == Some(player))
        };
        let dye = food.and_then(|item| {
            use crate::datapack::game_tags::{ItemTag, item_or};
            let color = item.dye_color()?;
            let tag = match m.kind {
                MobKind::Cat => ItemTag::CatCollarDyes,
                MobKind::Wolf => ItemTag::WolfCollarDyes,
                _ => return None,
            };
            item_or(tag, item, || true).then_some(color)
        });
        // Java 26.3 `Wolf`, `Cat` and `Parrot.mobInteract` (v1.0 Track 6).
        match m.kind {
            // Untamed: a bone tames a wolf that isn't angry, cat food a cat,
            // parrot food a parrot; anything else is `Animal.mobInteract`.
            MobKind::Wolf if !tame && food == Some(Item::BONE) && m.angry_player.is_none() => {
                return Some(self.try_to_tame(index, player));
            }
            MobKind::Cat if !tame && food.is_some_and(cat_food) => {
                self.mobs[index].persistent = true;
                let result = self.try_to_tame(index, player);
                // R16b: `Cat.mobInteract`'s `playEatingSound`.
                self.eating_sound(index);
                return Some(result);
            }
            MobKind::Parrot
                if !tame
                    && food.is_some_and(|f| {
                        crate::datapack::game_tags::item_or(crate::datapack::game_tags::ItemTag::ParrotFood, f, || {
                            seeds(f)
                        })
                    }) =>
            {
                // R16b: `Parrot.mobInteract`'s `PARROT_EAT`.
                self.eating_sound(index);
                return Some(self.try_to_tame(index, player));
            }
            MobKind::Parrot if tame => {
                // `!isFlying() && isOwnedBy(player)` toggles the order to sit.
                if owned && m.on_ground {
                    self.toggle_sit(index);
                    return Some(false);
                }
                return None;
            }
            MobKind::Wolf if tame => {
                // `feed(player, hand, stack, 2, 2)`: any player heals a hurt wolf.
                if food.is_some_and(wolf_food) && m.health < m.max_health() {
                    let heal = food.and_then(Item::food).map_or(2.0, |f| 2.0 * f.0 as f32);
                    m.health = (m.health + heal).min(m.max_health());
                    return Some(true);
                }
                // Only the owner dyes the collar; the same colour does nothing.
                if let Some(c) = dye
                    && owned
                {
                    let a = m.animal.as_mut()?;
                    if c == a.collar {
                        return None;
                    }
                    a.collar = c;
                    return Some(true);
                }
                if let Some(result) = self.feed_for_love(index, food, player) {
                    return Some(result);
                }
                if owned {
                    self.toggle_sit(index);
                    return Some(false);
                }
                return None;
            }
            MobKind::Cat if tame => {
                if !owned {
                    return self.feed_for_love(index, food, player);
                }
                if let Some(c) = dye {
                    let a = m.animal.as_mut()?;
                    if c != a.collar {
                        a.collar = c;
                        m.persistent = true;
                        return Some(true);
                    }
                } else if food.is_some_and(cat_food) && m.health < m.max_health() {
                    // `feed(player, hand, stack, 1, 1)`.
                    let heal = food.and_then(Item::food).map_or(1.0, |f| f.0 as f32);
                    m.health = (m.health + heal).min(m.max_health());
                    // R16b: `feed`'s `playEatingSound`.
                    self.eating_sound(index);
                    return Some(true);
                }
                if let Some(result) = self.feed_for_love(index, food, player) {
                    return Some(result);
                }
                self.toggle_sit(index);
                return Some(false);
            }
            // An untamed cat takes nothing but its food.
            MobKind::Cat => return None,
            _ => {}
        }
        self.feed_for_love(index, food, player)
    }

    /// `TamableAnimal.setOrderedToSit(!isOrderedToSit())` from the owner,
    /// which also stops the pet (`navigation.stop`, `setTarget(null)`).
    fn toggle_sit(&mut self, index: usize) {
        let m = &mut self.mobs[index];
        m.nav.stop();
        let a = m.animal.as_mut().unwrap();
        a.sitting = !a.sitting;
        a.perched = None;
        m.set_wolf_target(None);
    }

    /// `tryToTame`: one in three for wolves and cats, one in ten for
    /// parrots. A tamed wolf or cat is ordered to sit (a parrot isn't), and
    /// a wolf's `applyTamingSideEffects` raises its health to 40. Always
    /// uses the item.
    fn try_to_tame(&mut self, index: usize, player: PlayerId) -> bool {
        let kind = self.mobs[index].kind;
        let bound = if kind == MobKind::Parrot { 10 } else { 3 };
        if self.rng.next_int(bound) == 0 {
            let m = &mut self.mobs[index];
            m.nav.stop();
            let a = m.animal.as_mut().unwrap();
            a.owner = Some(player);
            // `setTarget(null)`.
            m.set_wolf_target(None);
            let a = m.animal.as_mut().unwrap();
            if kind != MobKind::Parrot {
                a.sitting = true;
            }
            if kind == MobKind::Wolf {
                m.health = m.own_max_health();
            }
            m.persistent = true;
            m.reports.push((player, Trigger::TameAnimal.entity(m.subject())));
            self.animal_hearts(index);
        } else {
            let m = &self.mobs[index];
            self.particles.push(particles::about_body(particles::Kind::Smoke, m.pos, m.shape(), 7, 0.5));
        }
        true
    }

    /// `Animal.mobInteract` with food: a baby grows, a grown animal free to
    /// fall in love does. `None` passes the interaction on.
    fn feed_for_love(&mut self, index: usize, food: Option<Item>, player: PlayerId) -> Option<bool> {
        let m = self.mobs.get_mut(index)?;
        let food = food?;
        if !m.kind.breeding_food(food) {
            return None;
        }
        let baby = m.baby || m.age < 0;
        if baby {
            m.feed_growth();
        } else {
            let a = m.animal.as_mut()?;
            if m.age != 0 || a.love > 0.0 || a.pregnant || m.armadillo.as_ref().is_some_and(|s| s.scared()) {
                return None;
            }
            a.love = LOVE_SECONDS;
            a.love_by = Some(player);
            let max_health = m.max_health();
            if let (Some(_), Some((heal, _, _))) = (m.mount.as_ref(), super::mounts::food(m.kind, food)) {
                m.health = (m.health + heal).min(max_health);
            }
        }
        m.keep();
        // v1.0 Track 9: `Camel.handleEating` posts `eat`.
        if super::mounts::camel_like(m.kind) {
            self.post_mob_event(index, crate::world::vibration::GameEvent::Eat);
        }
        // v1.0 gap Track 2c: hearts only for love (`setInLove`); a fed
        // baby shows the forced growth's particles instead.
        if !baby {
            self.animal_hearts(index);
        }
        // R16b: `Animal.mobInteract`'s `playEatingSound`.
        self.eating_sound(index);
        Some(true)
    }
    /// Entity events 7 and 18 (`TamableAnimal.spawnTamingParticles`,
    /// `Animal.handleEntityEvent`): seven hearts about it.
    pub(super) fn animal_hearts(&mut self, index: usize) {
        let m = &self.mobs[index];
        self.particles.push(particles::about_body(particles::Kind::Heart, m.pos, m.shape(), 7, 0.5));
    }
    /// Creates a species-appropriate baby; mounts can reuse this and then
    /// apply their own attribute/variant inheritance. Does not feed parents.
    pub fn animal_child(&mut self, first: usize, second: usize) -> Mob {
        self.animal_child_in_biome(first, second, None)
    }

    /// `AgeableMob.getBreedOffspring` with the breeding cell's `biome` (when
    /// available, for `Rabbit.getBreedOffspring`'s 1-in-20 biome roll).
    pub fn animal_child_in_biome(
        &mut self,
        first: usize,
        second: usize,
        biome: Option<crate::world::terrain::Biome>,
    ) -> Mob {
        let (a, b) = (&self.mobs[first], &self.mobs[second]);
        // `Llama.makeNewLlama`: the courting parent's own kind.
        let kind = if a.kind == b.kind || a.kind.is_llama() { a.kind } else { MobKind::Mule };
        let mut child = Mob::new(kind, a.pos, self.rng.range(0.0, std::f32::consts::TAU));
        child.inherit_custom(a, b);
        super::mounts::inherit(&mut child, a, b, &mut self.rng);
        child.age = BABY_AGE;
        child.baby = true;
        child.keep();
        child.wool_color = inherit_color(a.wool_color, b.wool_color, &mut self.rng);
        let tame_wolf_health = child.custom_health().unwrap_or(40.0);
        if let Some(c) = child.animal.as_mut() {
            let chosen = if self.rng.chance(0.5) { a } else { b };
            c.owner = chosen.animal.as_ref().and_then(|a| a.owner);
            c.variant = chosen.animal.as_ref().map_or(0, |a| a.variant);
            if child.kind == MobKind::Fox {
                c.trusted = [a.animal.as_ref().and_then(|a| a.love_by), b.animal.as_ref().and_then(|a| a.love_by)];
            }
            if child.kind == MobKind::Goat {
                c.init_goat_cooldowns(&mut self.rng);
                c.screaming = chosen.animal.as_ref().is_some_and(|a| a.screaming) || self.rng.chance(0.02);
                c.horn_kind = self.rng.next_int(4) as u8 + if c.screaming { 4 } else { 0 };
            }
            if child.kind == MobKind::Wolf && c.owner.is_some() {
                child.health = tame_wolf_health;
            }
            // R16b: `Wolf.getBreedOffspring` picks the pup a sound variant
            // (a cat's kitten keeps the classic set), from a roll of its own
            // so the shared stream is unchanged.
            if child.kind == MobKind::Wolf {
                let voices = FarmVoice::of(MobKind::Wolf);
                let mut roll = Rng::new(a.pos.x.to_bits() ^ b.pos.z.to_bits().rotate_left(23) ^ 0x3F0F);
                c.sound_variant = voices[roll.next_int(voices.len() as u32) as usize];
            }
            c.collar = inherit_color(
                a.animal.as_ref().map_or(DyeColor::Red, |a| a.collar),
                b.animal.as_ref().map_or(DyeColor::Red, |a| a.collar),
                &mut self.rng,
            );
        }
        if let Some(c) = child.aquatic.as_mut() {
            c.variant = if self.rng.chance(1.0 / 1200.0) {
                4
            } else if self.rng.chance(0.5) {
                a.aquatic.as_ref().unwrap().variant
            } else {
                b.aquatic.as_ref().unwrap().variant
            };
        }
        // `Nautilus.getBreedOffspring`: a tame parent's baby is tame, with its owner.
        if let (Some(c), Some(p)) = (child.mount.as_mut(), a.mount.as_ref())
            && super::nautilus::is_nautilus(child.kind)
            && p.tame
        {
            c.tame = true;
            c.owner = p.owner;
            c.owner_uuid = p.owner_uuid;
        }
        // v1.1 Track 4 + v1.3 Track 1: `Rabbit.getBreedOffspring` rolls
        // `getRandomRabbitVariant(level, blockPosition)` and uses it 1 in 20
        // times (`random.nextInt(20) == 0`), otherwise inherits one of the
        // parents' variants (50/50), then calls `setVariant` (so a killer
        // bunny's kit is named as one).
        if child.kind == MobKind::Rabbit {
            let biome_variant = biome.map(|b| rabbit_variant_for(b, self.rng.next_int(100)));
            let v = if let Some(bv) = biome_variant
                && self.rng.next_int(20) == 0
            {
                bv
            } else {
                child.animal.as_ref().map_or(0, |c| c.variant)
            };
            child.set_rabbit_variant(v);
        }
        super::mooshroom::inherit(&mut child, a, b, &mut self.rng);
        super::panda::inherit(&mut child, a, b, &mut self.rng);
        super::armadillo::fresh(&mut child, &mut self.rng);
        child
    }
    /// Love timers and hearts, then `BreedGoal`'s partner: an animal not yet
    /// courting looks for the nearest mate within 8 blocks
    /// (`getFreePartner`: in love, not panicking); one courting keeps its
    /// partner while that partner is alive, in love and not panicking. The
    /// goal itself runs in the mob's goal selector.
    pub(super) fn tick_animals<W: MobWorld + ?Sized>(
        &mut self,
        dt: f32,
        world: &W,
        _ctx: &Ctx,
        events: &mut Vec<EntityEvent>,
    ) {
        // Partners, parents and avoided mobs are tracked by uid.
        self.ensure_mob_ids();
        self.mob_index.rebuild(&self.mobs);
        let n = self.mobs.len();
        for i in 0..n {
            let m = &mut self.mobs[i];
            if !m.alive() || !world.entity_ticking(m.pos.floor().as_ivec3()) {
                continue;
            }
            // v1.0 gap Track 2c: forced growth's `HAPPY_VILLAGER` particles
            // (`getRandomX(1)`, `getRandomY() + 0.5`), as the dolphin's.
            let sparkles = std::mem::take(&mut m.forced_sparkles);
            let (pos, shape) = (m.pos, m.shape());
            for _ in 0..sparkles {
                let mut b = particles::Burst::new(
                    particles::Kind::HappyVillager,
                    pos + DVec3::Y * (shape.height * 0.5 + 0.5),
                    1,
                );
                b.spread = DVec3::new(shape.half_width * 2.0, shape.height * 0.5, shape.half_width * 2.0);
                self.particles.push(particles::Request::Burst(b));
            }
            // v1.14 Track 8: `AgeableMob.makeAgeLockedParticle`: every other
            // tick after a golden dandelion, sinking from over its head as it
            // locks and rising from there as it unlocks.
            let m = &mut self.mobs[i];
            if m.age_lock_ticks > 0 {
                if m.age_lock_ticks.is_multiple_of(2) {
                    use particles::Kind;
                    let (kind, up) = if m.age_locked { (Kind::PauseGrowth, 0.2) } else { (Kind::ResetGrowth, 0.0) };
                    let mut b = particles::Burst::new(kind, pos + DVec3::Y * (shape.height * 1.1 + up), 1);
                    b.spread = DVec3::new(shape.half_width * 2.0, shape.height * 0.1, shape.half_width * 2.0);
                    self.particles.push(particles::Request::Burst(b));
                }
                m.age_lock_ticks -= 1;
            }
            let Some(a) = m.animal.as_mut() else { continue };
            a.love = (a.love - dt).max(0.0);
            a.hearts -= dt;
            let hearts = a.love > 0.0 && a.hearts <= 0.0;
            if hearts {
                a.hearts = 0.5;
                self.animal_hearts(i);
            }
            if self.mobs[i].no_ai() {
                continue;
            }
            let courting = self.mobs[i].breeding();
            let m = &self.mobs[i];
            let mate = |b: &Mob| {
                b.simulation_active
                    && b.uid != m.uid
                    && m.kind.can_mate_with(b.kind)
                    && b.ready_to_breed()
                    && b.ai != super::mob::Ai::Panic
            };
            let partner = if !m.ready_to_breed() {
                None
            } else if let Some((uid, _)) = m.animal.as_ref().unwrap().partner.filter(|_| courting) {
                self.mobs.iter().find(|b| b.uid == uid && b.alive() && mate(b)).map(|b| (uid, b.pos))
            } else {
                self.mob_index.nearest(&self.mobs, m.pos, 8.0, mate).map(|j| (self.mobs[j].uid, self.mobs[j].pos))
            };
            self.mobs[i].animal.as_mut().unwrap().partner = partner;
        }
        self.tick_animal_lifecycle(dt, world, _ctx, events);
        self.tick_companions(dt, world, _ctx, events);
    }

    /// `BreedGoal.breed` / `Animal.spawnChildFromBreeding` for the pairs whose
    /// goal finished courting this tick: both parents cool down for 6000
    /// ticks and lose their love, a baby appears (turtles get pregnant
    /// instead; sniffers drop an egg item with `SNIFFER_EGG_PLOP`), and 1–7
    /// experience drops.
    #[cfg(test)]
    pub(super) fn resolve_breeding(&mut self) {
        self.resolve_breeding_with(|_| None);
    }

    pub(super) fn resolve_breeding_in<W: MobWorld + ?Sized>(&mut self, world: &W) {
        self.resolve_breeding_with(|pos| Some(world.cave_biome(pos.floor().as_ivec3())));
    }

    fn resolve_breeding_with(&mut self, mut biome_of: impl FnMut(DVec3) -> Option<crate::world::terrain::Biome>) {
        for i in 0..self.mobs.len() {
            let Some(uid) = self.mobs[i].animal.as_mut().and_then(|a| a.breed_now.take()) else { continue };
            let Some(j) = self.mobs.iter().position(|b| b.uid == uid) else { continue };
            if i == j || !self.mobs[i].ready_to_breed() || !self.mobs[j].ready_to_breed() {
                continue;
            }
            let turtle = matches!(self.mobs[i].kind, MobKind::Turtle | MobKind::Frog);
            let sniffer = self.mobs[i].kind == MobKind::Sniffer;
            let biome = biome_of(self.mobs[i].pos);
            let child = (!turtle && !sniffer).then(|| self.animal_child_in_biome(i, j, biome));
            if sniffer {
                self.items.push(super::ItemEntity::new(
                    Stack::new(Item::SNIFFER_EGG, 1),
                    self.mobs[i].pos,
                    DVec3::ZERO,
                    0.5,
                    &mut self.rng,
                ));
                let pos = self.mobs[i].pos;
                let sound = super::MobSound::Sniffer(super::sniffer::Cue::EggPlop);
                self.pending_sounds.push(EntityEvent::Sound { sound, pos });
            }
            // v1.4: `finalizeSpawnChildFromBreeding`'s statistic.
            let cause = [i, j].into_iter().find_map(|k| self.mobs[k].animal.as_ref()?.love_by);
            if let Some(player) = cause {
                let deed = crate::session::events::Deed::Stat(crate::session::stats::Custom::AnimalsBred);
                self.deeds.push(player, deed);
            }
            for k in [i, j] {
                self.mobs[k].age = BREEDING_COOLDOWN;
                let a = self.mobs[k].animal.as_mut().unwrap();
                a.love = 0.0;
                a.partner = None;
                a.breed_now = None;
                self.animal_hearts(k);
            }
            if turtle {
                self.mobs[i].animal.as_mut().unwrap().pregnant = true;
            }
            // `Animal.finalizeSpawnChildFromBreeding`: whoever fed the first,
            // or else the other.
            let fed = |k: usize| self.mobs[k].animal.as_ref().and_then(|a| a.love_by);
            if let Some(player) = fed(i).or_else(|| fed(j)) {
                let mut fact = Trigger::BredAnimals.fact();
                fact.entity = child.as_ref().map(Mob::subject);
                fact.others = vec![self.mobs[i].subject(), self.mobs[j].subject()];
                self.mobs[i].reports.push((player, fact));
            }
            if let Some(child) = child {
                self.mobs.push(child);
            }
            if self.mob_loot {
                let points = 1 + self.rng.next_int(7);
                self.spawn_xp(self.mobs[i].pos, points);
            }
        }
    }
}
/// Sheep and collars use a two-dye crafting result when one exists.
pub fn inherit_color(a: DyeColor, b: DyeColor, rng: &mut Rng) -> DyeColor {
    if a == b {
        return a;
    }
    let mut grid = crate::crafting::Grid::new(2);
    grid.cells[0] = Some(Stack::new(a.dye(), 1));
    grid.cells[1] = Some(Stack::new(b.dye(), 1));
    if let Some(c) = grid.result().and_then(|s| s.item.dye_color()) {
        c
    } else if rng.chance(0.5) {
        a
    } else {
        b
    }
}
pub(super) fn save(a: &State) -> Value {
    let mut v = json!({"love":a.love,"love_by":a.love_by.map(|p|p.0),"courtship":a.courtship,"home":a.home.to_array(),"pregnant":a.pregnant,"owner":a.owner.map(|p|p.0),"sitting":a.sitting,"collar":a.collar as u8,"growth":a.growth,"grazing":a.grazing,"variant":a.variant, "trusted":a.trusted.map(|p|p.map(|p|p.0)), "mouth":a.mouth.map(|s|crate::inventory::stack_to_string(Some(s))), "mouth_time":a.mouth_time, "perched":a.perched, "horns":a.horns, "horn_kind":a.horn_kind, "screaming":a.screaming, "ram_cooldown":a.ram_cooldown, "jump_cooldown":a.jump_cooldown});
    // R11b: written only when set.
    if let Some(s) = a.sound_variant {
        v["sound_variant"] = json!(s.name());
    }
    // v1.14 Track 12: written only when set.
    if a.left_horn {
        v["left_horn"] = json!(true);
    }
    // R11c: written only when set.
    if a.more_carrot_ticks > 0 {
        v["more_carrot_ticks"] = json!(a.more_carrot_ticks);
    }
    // v1.14 Track 5: written only when set.
    if a.chicken_jockey {
        v["chicken_jockey"] = json!(true);
    }
    v
}
pub(super) fn load(a: &mut State, v: &Value) {
    a.sound_variant = v["sound_variant"].as_str().and_then(FarmVoice::from_name);
    a.chicken_jockey = v["chicken_jockey"].as_bool().unwrap_or(false);
    a.more_carrot_ticks = v["more_carrot_ticks"].as_i64().unwrap_or(0).clamp(0, 1 << 20) as i32;
    let timer =
        |key: &str, max: f32| v[key].as_f64().filter(|f| f.is_finite()).unwrap_or(0.0).clamp(0.0, max as f64) as f32;
    // v1.1 Track 4: a rabbit's `Variant.EVIL` is 99.
    a.variant = match v["variant"].as_u64().unwrap_or(0) {
        99 => 99,
        n => n.min(8) as u8,
    };
    if let Some(t) = v["trusted"].as_array() {
        for (slot, id) in a.trusted.iter_mut().zip(t) {
            *slot = id.as_u64().and_then(|n| u32::try_from(n).ok()).map(PlayerId);
        }
    }
    a.mouth = v["mouth"].as_str().and_then(|s| crate::inventory::stack_from_str(s).flatten());
    a.mouth_time = timer("mouth_time", 30.0);
    a.perched = v["perched"].as_u64().filter(|n| *n < 2).map(|n| n as u8);
    a.horns = v["horns"].as_u64().unwrap_or(2).min(2) as u8;
    a.left_horn = a.horns == 1 && v["left_horn"] == true;
    a.horn_kind = v["horn_kind"].as_u64().unwrap_or(0).min(7) as u8;
    a.screaming = v["screaming"].as_bool().unwrap_or(false);
    a.ram_cooldown = v["ram_cooldown"].as_f64().filter(|f| f.is_finite()).unwrap_or(30.0).clamp(0.0, 300.0) as f32;
    a.jump_cooldown = v["jump_cooldown"].as_f64().filter(|f| f.is_finite()).unwrap_or(30.0).clamp(0.0, 60.0) as f32;
    a.love = timer("love", LOVE_SECONDS);
    a.courtship = timer("courtship", COURTSHIP_SECONDS);
    a.love_by = v["love_by"].as_u64().and_then(|n| u32::try_from(n).ok()).map(PlayerId);
    a.owner = v["owner"].as_u64().and_then(|n| u32::try_from(n).ok()).map(PlayerId);
    a.sitting = v["sitting"].as_bool().unwrap_or(false);
    a.sit_pose = a.sitting;
    a.pregnant = v["pregnant"].as_bool().unwrap_or(false);
    a.collar = DyeColor::ALL.get(v["collar"].as_u64().unwrap_or(14) as usize).copied().unwrap_or(DyeColor::Red);
    a.growth = timer("growth", 1.0);
    a.grazing = timer("grazing", 2.0);
    if let Some(p) = v["home"].as_array().filter(|p| p.len() == 3) {
        let coord = |i: usize| p[i].as_i64().and_then(|n| i32::try_from(n).ok());
        if let (Some(x), Some(y), Some(z)) = (coord(0), coord(1), coord(2)) {
            a.home = IVec3::new(x, y, z);
        }
    }
}

pub fn seeds(food: Item) -> bool {
    matches!(
        food,
        Item::WHEAT_SEEDS
            | Item::PUMPKIN_SEEDS
            | Item::MELON_SEEDS
            | Item::BEETROOT_SEEDS
            | Item::TORCHFLOWER_SEEDS
            | Item::PITCHER_POD
    )
}
/// `#cat_food`: what tames, heals and breeds cats.
/// R11c: one roll of `gameplay/cat_morning_gift` (rabbit hide, rabbit
/// foot, raw chicken, feather, rotten flesh and string at weight 10 each,
/// phantom membrane at 2).
pub(crate) fn cat_gift_roll(rng: &mut Rng) -> Item {
    let roll = rng.next_int(62);
    match roll / 10 {
        0 => Item::RABBIT_HIDE,
        1 => Item::RABBIT_FOOT,
        2 => Item::RAW_CHICKEN,
        3 => Item::FEATHER,
        4 => Item::ROTTEN_FLESH,
        5 => Item::STRING,
        _ => Item::PHANTOM_MEMBRANE,
    }
}
pub fn cat_food(food: Item) -> bool {
    if let Some(v) = crate::datapack::game_tags::item(crate::datapack::game_tags::ItemTag::CatFood, food) {
        return v;
    }
    matches!(food, Item::COD | Item::SALMON)
}
pub fn wolf_food(food: Item) -> bool {
    if let Some(v) = crate::datapack::game_tags::item(crate::datapack::game_tags::ItemTag::WolfFood, food) {
        return v;
    }
    matches!(
        food,
        Item::RAW_BEEF
            | Item::STEAK
            | Item::RAW_PORKCHOP
            | Item::COOKED_PORKCHOP
            | Item::RAW_CHICKEN
            | Item::COOKED_CHICKEN
            | Item::RAW_RABBIT
            | Item::COOKED_RABBIT
            | Item::RAW_MUTTON
            | Item::COOKED_MUTTON
            | Item::ROTTEN_FLESH
            | Item::COD
            | Item::SALMON
            | Item::COOKED_COD
            | Item::COOKED_SALMON
            | Item::TROPICAL_FISH
            | Item::PUFFERFISH
            | Item::RABBIT_STEW
    )
}
/// v0.15 Track D: the mobs with Java's climate variants.
pub fn has_farm_variant(kind: MobKind) -> bool {
    matches!(kind, MobKind::Chicken | MobKind::Cow | MobKind::Pig)
}

impl Mob {
    /// The climate variant of a chicken, cow or pig (temperate otherwise).
    pub fn farm_variant(&self) -> crate::content::farm_variant::FarmVariant {
        match &self.animal {
            Some(a) if has_farm_variant(self.kind) => crate::content::farm_variant::FarmVariant::from_index(a.variant),
            _ => Default::default(),
        }
    }

    /// R11b: `sound` in this mob's sound variant: a moody cow's, big or mini
    /// pig's or picky chicken's ambient, hurt and death calls (`getSoundSet`;
    /// babies of pigs and chickens keep the classic baby sounds).
    pub(crate) fn voiced(&self, sound: super::MobSound) -> super::MobSound {
        use super::MobSound as S;
        // v1.3 Track 1 (MOB-03a): `Rabbit.getSoundSource` returns `HOSTILE`
        // for `Variant.EVIL` (ambient, hurt and death).
        if self.is_killer_bunny() {
            return match sound {
                S::Ambient(MobKind::Rabbit) => S::KillerBunny { baby: self.is_baby(), cry: Some(super::Cry::Ambient) },
                S::Hurt(MobKind::Rabbit) => S::KillerBunny { baby: self.is_baby(), cry: Some(super::Cry::Hurt) },
                S::Death(MobKind::Rabbit) => S::KillerBunny { baby: self.is_baby(), cry: Some(super::Cry::Death) },
                other => other,
            };
        }
        // R16b: wolves' and cats' variants play their own events.
        if matches!(self.kind, MobKind::Wolf | MobKind::Cat) {
            return self.pet_voiced(sound);
        }
        let Some(v) = self.animal.as_ref().and_then(|a| a.sound_variant) else { return sound };
        if !v.speaks(self.kind, self.is_baby()) {
            return sound;
        }
        match sound {
            S::Ambient(k) if k == self.kind => S::Farm(v, 0),
            S::Hurt(k) if k == self.kind => S::Farm(v, 1),
            S::Death(k) if k == self.kind => S::Farm(v, 2),
            other => other,
        }
    }

    /// Sets a chicken's, cow's or pig's climate variant; other mobs keep theirs.
    pub fn set_farm_variant(&mut self, variant: crate::content::farm_variant::FarmVariant) {
        if has_farm_variant(self.kind)
            && let Some(a) = &mut self.animal
        {
            a.variant = variant as u8;
        }
    }

    /// v1.5 Track 1: a wolf's coat (`Wolf.getVariant`); pale for other mobs.
    pub fn wolf_variant(&self) -> crate::content::wolf_variant::WolfVariant {
        match &self.animal {
            Some(a) if self.kind == MobKind::Wolf => crate::content::wolf_variant::WolfVariant::from_index(a.variant),
            _ => Default::default(),
        }
    }

    /// Sets a wolf's coat; other mobs keep their variants.
    pub fn set_wolf_variant(&mut self, variant: crate::content::wolf_variant::WolfVariant) {
        if self.kind == MobKind::Wolf
            && let Some(a) = &mut self.animal
        {
            a.variant = variant as u8;
        }
    }

    /// v1.5 Track 1: `Wolf.isAngry` (`NeutralMob`'s anger timer running),
    /// which picks the angry texture and stills the tail.
    pub fn wolf_angry(&self) -> bool {
        self.kind == MobKind::Wolf && self.provoked > 0.0
    }

    /// v1.5 Track 1: a wolf for the capture scenes, from
    /// `variant[:tame|:angry]` (`--spawn wolf,x,y,z,rusty:tame`): its coat,
    /// then the host's tame wolf or one angry for as long as the capture
    /// runs. False when the spec names no coat.
    pub fn pose_wolf_for_capture(&mut self, spec: &str) -> bool {
        let (name, mood) = spec.split_once(':').unwrap_or((spec, ""));
        let Some(variant) = crate::content::wolf_variant::WolfVariant::from_name(name) else {
            return false;
        };
        if self.kind != MobKind::Wolf || !matches!(mood, "" | "tame" | "angry") {
            return false;
        }
        self.set_wolf_variant(variant);
        if mood == "tame"
            && let Some(a) = &mut self.animal
        {
            a.owner = Some(crate::entity::PlayerId::HOST);
        }
        if mood == "angry" {
            self.provoked = 1.0e6;
        }
        true
    }
}

/// v1.1 Track 4 (MOB-03a): `Rabbit.getRandomRabbitVariant` for a roll in
/// `0..100`, as `Rabbit.Variant` ids: `#spawns_white_rabbits` 80% white
/// (1) and 20% white splotched (3), `#spawns_gold_rabbits` gold (4), and
/// elsewhere 50% brown (0), 40% salt (5) and 10% black (2).
pub(crate) fn rabbit_variant_for(biome: crate::world::terrain::Biome, roll: u32) -> u8 {
    use crate::world::terrain::Biome::*;
    // v1.8 Track 2: the packs' `#spawns_white_rabbits` and
    // `#spawns_gold_rabbits`: 1 white, 2 gold, 0 elsewhere.
    let builtin = if matches!(
        biome,
        SnowyPlains
            | IceSpikes
            | FrozenOcean
            | SnowyTaiga
            | FrozenRiver
            | SnowyBeach
            | FrozenPeaks
            | JaggedPeaks
            | SnowySlopes
            | Grove
            | IceCaves
    ) {
        1
    } else if biome == Desert {
        2
    } else {
        0
    };
    let tags = [
        (crate::datapack::game_tags::BiomeTag::SpawnsWhiteRabbits, 1),
        (crate::datapack::game_tags::BiomeTag::SpawnsGoldRabbits, 2),
    ];
    match crate::datapack::game_tags::biome_pick(biome, builtin, &tags, 0) {
        1 => {
            if roll < 80 {
                1
            } else {
                3
            }
        }
        2 => 4,
        _ => elsewhere_rabbit(roll),
    }
}

/// The rabbit variant outside the white and gold rabbits' biomes.
fn elsewhere_rabbit(roll: u32) -> u8 {
    if roll < 50 {
        0
    } else if roll < 90 {
        5
    } else {
        2
    }
}

impl State {
    /// GoatAi.initMemories uses the regular interval for all newly
    /// spawned or bred goats, including screamers.
    fn init_goat_cooldowns(&mut self, rng: &mut Rng) {
        self.jump_cooldown = long_jump::cooldown_seconds(rng);
        self.ram_cooldown = ram::cooldown_seconds(rng, false);
    }

    /// `Goat.dropHorn`: either horn while it has both, then the other.
    fn lose_horn(&mut self, rng: &mut Rng) {
        self.left_horn = self.horns == 2 && rng.chance(0.5);
        self.horns = self.horns.saturating_sub(1);
    }
}

pub(super) fn on_spawn(m: &mut Mob, rng: &mut Rng) {
    super::armadillo::fresh(m, rng);
    // v1.14 Track 12: `Goat.finalizeSpawn` takes one horn or the other off
    // one grown goat in ten, here by a roll of its own so the shared
    // stream is unchanged.
    let seed = m.pos.x.to_bits().rotate_left(29) ^ m.pos.z.to_bits() ^ u64::from(m.yaw.to_bits()) ^ 0x60A7;
    let mut horn = Rng::new(seed);
    let loses_one = m.kind == MobKind::Goat && !m.is_baby() && horn.next_f32() < 0.1;
    let Some(a) = m.animal.as_mut() else { return };
    a.variant = if m.kind == MobKind::Parrot {
        rng.next_int(5) as u8
    } else if m.kind == MobKind::Rabbit {
        rng.next_int(6) as u8
    } else {
        0
    };
    if m.kind == MobKind::Goat {
        a.init_goat_cooldowns(rng);
        a.screaming = rng.chance(0.02);
        a.horn_kind = rng.next_int(4) as u8 + if a.screaming { 4 } else { 0 };
        if loses_one {
            a.lose_horn(&mut horn);
        }
    }
}
impl Mob {
    /// v1.7 Track 6: the `max_health` base the game gives this mob, before
    /// `/attribute` and Health Boost. Java 1.21 tamed wolves have 40
    /// health; wild wolves have eight.
    pub fn own_max_health(&self) -> f32 {
        if let Some(health) = self.custom_health() {
            health
        } else if let Some(s) = &self.mount {
            // A horse's own rolled maximum (`AbstractHorse.randomizeAttributes`).
            s.max_health
        } else if self.panda.as_ref().is_some_and(|s| s.variant() == super::panda::Gene::Weak) {
            10.0
        } else if self.kind == MobKind::Wolf && self.animal.as_ref().is_some_and(|a| a.owner.is_some()) {
            40.0
        } else if self.kind == MobKind::SulfurCube {
            super::sulfur_cube::HEALTH_PER_SIZE * f32::from(self.size)
        } else if matches!(self.kind, MobKind::Slime | MobKind::MagmaCube) {
            // v1.1 Track 3: `AbstractCubeMob.setCubeMobHealth`, `size²`.
            f32::from(self.size).powi(2)
        } else {
            self.leader_max_health(self.kind.max_health())
        }
    }

    /// v1.8 Track 6: this mob's attribute holder for `/attribute`: its
    /// type's Java defaults, with the health, speed and jump the game gave it.
    pub fn attribute_holder(&self) -> super::attributes::Holder {
        super::attributes::Holder::Mob {
            kind: self.kind.name(),
            max_health: f64::from(self.own_max_health()),
            movement_speed: Some(self.custom_speed_base()),
            jump_strength: self.mount.as_ref().map(|s| s.jump),
            custom: self.custom_def(),
        }
    }

    /// v1.8 Track 6: `getAttributeValue`: the base ([`Mob::attribute_holder`]'s,
    /// or `/attribute`'s), the active effects' modifiers and the command's.
    /// An attribute the mob lacks reads as its registry default.
    pub fn attribute_value(&self, id: &str) -> f64 {
        let d = super::attributes::by_id(id).expect("an attribute");
        let default = self.attribute_holder().default_base(d).unwrap_or(d.default);
        self.attribute_with_base(d, default)
    }

    /// Evaluate the same modifiers when the mob has its own base value
    /// (for example, the weaker ram of a baby goat).
    fn attribute_with_base(&self, d: &super::attributes::Def, default: f64) -> f64 {
        let mut own = self.effects.attribute_modifiers(d.id);
        if d.id == "movement_speed" {
            own.push((self.speed_extra(), super::attributes::Operation::AddValue));
        }
        match self.attributes.as_deref() {
            None => super::attributes::calculate(d, default, own.into_iter()),
            Some(a) => a.value(d, default, &own),
        }
    }

    /// v1.8 Track 6: `game`, the game's own value of an attribute (the kind's
    /// base and its own modifiers), with `/attribute`'s changes: a set base
    /// replaces the kind's and the command's modifiers follow in Java's
    /// order. The game's own modifiers count as one `add_value`, which is
    /// exact where they all are (armour, spawn bonuses on knockback
    /// resistance) and close otherwise.
    pub fn with_attribute_changes(&self, id: &str, game: f64) -> f64 {
        let Some(a) = self.attributes.as_deref().filter(|a| a.touches(id)) else { return game };
        let d = super::attributes::by_id(id).expect("an attribute");
        let base = self.attribute_holder().default_base(d).unwrap_or(d.default);
        a.value(d, base, &[(game - base, super::attributes::Operation::AddValue)])
    }

    /// v1.8 Track 6: [`Mob::attribute_value`] when `/attribute` changed the
    /// attribute, else `None` (the game's own code, Java's defaults).
    pub fn changed_attribute(&self, id: &str) -> Option<f64> {
        self.attributes.as_deref().filter(|a| a.touches(id)).map(|_| self.attribute_value(id))
    }

    /// `getMaxHealth`.
    pub fn max_health(&self) -> f32 {
        let base = self.own_max_health();
        // v0.15 Track D: Health Boost's `max_health` modifier.
        let boost = self.effects.max_health_bonus();
        match self.attributes.as_deref() {
            None => base + boost,
            // v1.7 Track 6: with `/attribute`'s base and modifiers.
            Some(a) => {
                let d = super::attributes::by_id("max_health").expect("an attribute");
                a.value(d, f64::from(base), &[(f64::from(boost), super::attributes::Operation::AddValue)]) as f32
            }
        }
    }
    pub(super) fn companion_think<W: MobWorld + ?Sized>(
        &mut self,
        _dt: f32,
        w: &W,
        ctx: &Ctx,
        rng: &mut Rng,
        events: &mut Vec<EntityEvent>,
    ) -> Option<(Option<DVec3>, f64)> {
        // `SitWhenOrderedToGoal` (2) and the wolf's `MeleeAttackGoal` (5)
        // outrank following the owner, breeding and strolling. The goal
        // starts only on the ground and out of water (`canUse`) and runs
        // while the order stands (`canContinueToUse`).
        let (on_ground, in_water) = (self.on_ground, self.in_water);
        // R10: a registered table (wolves) runs `SitWhenOrderedToGoal` and
        // `MeleeAttackGoal` in its selector; their bodies are here.
        let registered = super::mob::registered::registered(self.kind);
        let a = self.animal.as_mut()?;
        if !registered {
            if !a.sitting {
                a.sit_pose = false;
            } else if !a.sit_pose && on_ground && !in_water {
                a.sit_pose = true;
            }
        }
        let a = self.animal.as_ref()?;
        if a.sit_pose || a.sleeping {
            self.stop_goal(w);
            return Some((None, 0.0));
        }
        // R11: the wolf's `LeapAtTargetGoal` (4) flies until it lands
        // (`travelInAir`'s 0.91 a tick, which the air steering leaves
        // undamped), and its `MeleeAttackGoal` (5) chases and bites its
        // target (`mob::wolf`).
        // v1.1 Track 4: the killer bunny's `MeleeAttackGoal` (4) too.
        if (self.kind == MobKind::Wolf || self.is_killer_bunny()) && registered {
            use super::mob::registered::Slot;
            if self.slot_running(Slot::Leap) {
                if !self.on_ground {
                    self.vel.x *= 0.91;
                    self.vel.z *= 0.91;
                }
                self.stop_goal(w);
                return Some((None, 0.0));
            }
            if self.slot_running(Slot::Melee) {
                self.stop_goal(w);
                return Some(self.wolf_melee_tick(w, ctx, rng, events));
            }
        }
        // v1.0 gap Track 2g: a goat readying or flying a long jump stands
        // (the jump carries it).
        if self.kind == MobKind::Goat && self.goat_jump_busy() {
            self.stop_goal(w);
            return Some((None, 0.0));
        }
        if a.ram.is_some() {
            return Some(self.walk_sink(w, ctx, rng, (150, 250)).unwrap_or((None, 0.0)));
        }
        // Following the owner is `FollowOwnerGoal` in the goal selector.
        None
    }
}
impl Entities {
    /// Player `owner` hurt mob `index` (`setLastHurtMob`, with a fresh
    /// timestamp): their wolves' `OwnerHurtTargetGoal` takes it
    /// (`mob::wolf`; R11). The profile is the attacking player's, never an
    /// active pad slot.
    pub(super) fn animals_owner_attack(&mut self, index: usize, owner: PlayerId) {
        self.ensure_mob_ids();
        let Some(target) = self.mobs.get(index) else { return };
        let uid = target.uid;
        self.player_hurts = self.player_hurts.wrapping_add(1);
        self.player_hurt_mob.insert(owner, (uid, self.player_hurts));
    }
    /// The bed code's morning wake of `owner` (`stopSleepInBed(false,
    /// true)`, which leaves `getSleepTimer()` at 100 for ten ticks). R11c:
    /// Java's gift comes from each cat whose `CatRelaxOnOwnerGoal` stops
    /// then (`mob::feline`); `_pos` is no longer needed.
    pub fn cat_morning_gifts(&mut self, owner: PlayerId, _pos: DVec3) {
        self.cat_wake_with_chance(owner, 0.7);
    }

    /// Remember the chance at the wake-up tick for cats whose goal stops later.
    pub fn cat_wake_with_chance(&mut self, owner: PlayerId, chance: f32) {
        self.cat_wake.insert(owner, (10, chance));
    }
    pub(super) fn tick_companions<W: MobWorld + ?Sized>(
        &mut self,
        dt: f32,
        w: &W,
        _ctx: &Ctx,
        events: &mut Vec<EntityEvent>,
    ) {
        self.mob_index.rebuild(&self.mobs);
        let n = self.mobs.len();
        for i in 0..n {
            if !self.mobs[i].alive() || !w.entity_ticking(self.mobs[i].pos.floor().as_ivec3()) {
                continue;
            }
            if self.mobs[i].animal.is_none() || self.mobs[i].no_ai() {
                continue;
            }
            let start = events.len();
            // R16b: `Parrot.aiStep`: one tick in 400, `imitateNearbyMobs`: one
            // time in two, a random mob it knows within its box grown by 20
            // (`MOB_SOUND_MAP`), from the parrot's own sound stream.
            let imitation = if self.mobs[i].kind == MobKind::Parrot {
                let ticks = ((dt / 0.05).round() as u32).max(1);
                let parrot = &mut self.mobs[i];
                if (0..ticks).any(|_| parrot.sound_roll(400) == 0) && parrot.sound_roll(2) == 0 {
                    let (lo, hi) = parrot.shape().aabb(parrot.pos);
                    let (lo, hi) = (lo - DVec3::splat(20.0), hi + DVec3::splat(20.0));
                    let near: Vec<Option<crate::event_cues::Cue>> = self
                        .mobs
                        .iter()
                        .filter(|b| b.alive() && b.kind != MobKind::Parrot)
                        .filter(|b| {
                            let (a0, a1) = b.shape().aabb(b.pos);
                            a0.cmplt(hi).all() && lo.cmplt(a1).all()
                        })
                        .filter_map(|b| super::pets::imitation(b.kind))
                        .collect();
                    if near.is_empty() {
                        None
                    } else {
                        let pick = near[self.mobs[i].sound_roll(near.len() as u32) as usize];
                        Some(pick)
                    }
                } else {
                    None
                }
            } else {
                None
            };
            let mut ate_chorus = false;
            let m = &mut self.mobs[i];
            let a = m.animal.as_mut().unwrap();
            // R10: a wolf begs while its `BegGoal` runs (`mob::registered`).
            if m.kind == MobKind::Fox {
                // v1.0 gap Track 2e: `SleepGoal` (`mob::fox`) puts it to sleep.
                a.mouth_time += dt;
                // v1.0 gap Track 2f: `canHoldItem`: an empty mouth, or food
                // over something that isn't once it has held that a tick;
                // what it held is spat out (`spitOutItem`, `FOX_SPIT`).
                let food = |s: &Stack| s.item.food().is_some();
                let held = a.mouth;
                let holds =
                    |s: &Stack| held.is_none() || a.mouth_time > 0.0 && food(s) && !held.is_some_and(|h| food(&h));
                let at = m.pos + DVec3::Y * (m.kind.shape().height * 0.8);
                if self.villager_griefing
                    && let Some(j) = self.items.iter().position(|it| {
                        it.pickup_delay <= 0.0 && it.pos.distance_squared(m.pos) < 2.25 && holds(&it.stack)
                    })
                {
                    let s = self.items[j].stack;
                    if let Some(old) = held {
                        // At its look direction, a block up, 40 ticks before
                        // it can be picked up.
                        let ahead = crate::entity::mob::spear::view_vector(0.0, m.yaw.to_degrees() - 90.0);
                        let spot = m.pos + DVec3::new(ahead.x, 1.0, ahead.z);
                        // `ItemEntity`'s own toss: up to 0.1 a tick across, 0.2 up.
                        let mut toss = || f64::from(self.rng.range(-0.1, 0.1)) * 20.0;
                        let vel = DVec3::new(toss(), 4.0, toss());
                        self.items.push(super::item::ItemEntity::new(old, spot, vel, 2.0, &mut self.rng));
                        events.push(EntityEvent::Sound { sound: super::MobSound::Fox(super::fox::Cue::Spit), pos: at });
                    }
                    a.mouth = Some(Stack { count: 1, ..s });
                    a.mouth_time = 0.0;
                    m.persistent = true;
                    self.items[j].stack.count -= 1;
                }
                // `canEat`: food, no target, on the ground and awake; past 28
                // seconds it chews (`FOX_EAT`, one tick in ten), past 30 it
                // eats.
                let fox_target = m.fox.as_ref().is_some_and(|s| s.target.is_some());
                let on_ground = m.on_ground;
                let can_eat = a.mouth.is_some_and(|s| food(&s)) && !fox_target && on_ground && !a.sleeping;
                if can_eat && a.mouth_time >= 30.0 {
                    // v1.1 Track 4 (MOB-03e): `finishUsingItem` applies the
                    // food's consume effects: chorus fruit teleports it.
                    let chorus = a.mouth.is_some_and(|s| s.item == crate::content::chorus::CHORUS_FRUIT);
                    a.mouth = None;
                    a.mouth_time = 0.0;
                    ate_chorus = chorus;
                } else if can_eat && a.mouth_time > 28.0 && self.rng.chance(0.1) {
                    events.push(EntityEvent::Sound { sound: super::MobSound::Fox(super::fox::Cue::Eat), pos: at });
                    // v1.0 gap Track 2g: entity event 45: eight particles of
                    // the mouth item, half a block ahead at its feet, up to
                    // 0.05 aside and 0.15 to 0.25 up a tick (the client's
                    // random; the fox doesn't pitch while eating).
                    if let Some(item) = a.mouth.map(|s| s.item) {
                        let yaw = (m.yaw.to_degrees() - 90.0).to_radians() as f64;
                        let look = crate::entity::mob::spear::view_vector(0.0, m.yaw.to_degrees() - 90.0);
                        let from = m.pos + DVec3::new(look.x / 2.0, 0.0, look.z / 2.0);
                        let mut local = super::Rng::new(u64::from(m.uid) ^ u64::from(a.mouth_time.to_bits()) << 17);
                        for _ in 0..8 {
                            let dx = (f64::from(local.next_f32()) - 0.5) * 0.1;
                            let dy = f64::from(local.next_f32()) * 0.1 + 0.1;
                            // `Vec3.yRot(-yRot)` of (dx, dy, 0).
                            let vel = DVec3::new(dx * (-yaw).cos(), dy + 0.05, -dx * (-yaw).sin());
                            events.push(EntityEvent::ItemParticle { pos: from, vel, item });
                        }
                    }
                }
            }
            if m.kind == MobKind::Parrot {
                // R16b: the imitation, at 0.7 and `getPitch` (the happy
                // ghast's is empty).
                if let Some(Some(cue)) = imitation {
                    events.push(EntityEvent::Sound { sound: super::MobSound::Event(cue), pos: m.pos });
                }
                // R11f: the landing on and leaving of the owner's shoulder
                // are `Entities::shoulder_pass`'s (`entity::shoulder`).
            }
            if ate_chorus {
                self.fox_chorus_teleport(i, w, events);
            }
            self.mobs[i].filter_sounds(events, start);
        }
        self.items.retain(|i| i.stack.count > 0);
    }
}

impl Entities {
    /// Biome variants and babies for the next natural pack member, after
    /// `pack_size` others (Java's `AgeableMobGroupData`).
    pub(super) fn natural_animal(&mut self, biome: crate::world::terrain::Biome, pack_size: u32) {
        use crate::world::terrain::Biome::*;
        let m = self.mobs.last_mut().unwrap();
        if m.animal.is_none() {
            return;
        }
        if let Some(s) = &mut m.panda {
            s.main = super::panda::Gene::random(&mut self.rng);
            s.hidden = super::panda::Gene::random(&mut self.rng);
            m.health = m.max_health();
        }
        // v0.15 Track D: `VariantUtils.selectVariantToSpawn` by biome.
        let climate = crate::content::farm_variant::for_biome(biome.name());
        m.set_farm_variant(climate);
        // v1.14 Track 5: `Sheep.finalizeSpawn`'s wool, by the same climates.
        if m.kind == MobKind::Sheep {
            m.wool_color = m.wool_color.in_climate(climate);
        }
        let a = m.animal.as_mut().unwrap();
        if m.kind == MobKind::Fox {
            let builtin = matches!(biome, SnowyTaiga | Grove | IceCaves) as u8;
            a.variant = crate::datapack::game_tags::biome_pick(
                biome,
                builtin,
                &[(crate::datapack::game_tags::BiomeTag::SpawnsSnowFoxes, 1)],
                0,
            );
        }
        if m.kind == MobKind::Rabbit {
            a.variant = rabbit_variant_for(biome, self.rng.next_int(100));
        }
        // v1.5 Track 1: `Wolf.finalizeSpawn`'s `selectVariantToSpawn` (the
        // pack's later wolves copy the first's: `spawn_natural`).
        if m.kind == MobKind::Wolf {
            a.variant = crate::content::wolf_variant::for_biome(biome.name()) as u8;
        }
        if (m.kind.is_breedable() || m.kind == MobKind::PolarBear) && m.kind != MobKind::Hoglin {
            let baby = match m.kind {
                // FoxGroupData never rolls babies; the third fox on is one.
                // v1.14 Track 13: nor does AxolotlGroupData.
                MobKind::Fox | MobKind::Axolotl => pack_size >= 2,
                // R11d: `Strider.finalizeSpawn` hands every adult a fresh
                // `AgeableMobGroupData(0.5F)` (or a jockey's `(0.0F)`) of
                // size 0, so no pack member is rolled a baby.
                MobKind::Strider => false,
                // The first member of a pack is always an adult.
                _ if pack_size == 0 => false,
                // RabbitGroupData's baby chance is 1.
                MobKind::Rabbit | MobKind::PolarBear | MobKind::Ocelot => true,
                MobKind::Panda => self.rng.chance(0.2),
                _ => self.rng.chance(0.05),
            };
            if baby {
                m.baby = true;
                m.age = BABY_AGE;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        physics::{BlockSource, test_util::Grid},
        world::{block::Block, terrain::Dimension},
    };
    struct Flat(Grid);
    impl BlockSource for Flat {
        fn block(&self, p: IVec3) -> Option<Block> {
            self.0.block(p)
        }
    }
    impl MobWorld for Flat {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(0)
        }
        fn exposed(&self, _: IVec3) -> bool {
            true
        }
    }
    fn ctx() -> Ctx {
        Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            players: vec![super::super::Target::new(PlayerId::HOST, DVec3::new(0.0, 1.0, 0.0), false)],
            daylight: 1.0,
            spawning: false,
            raining: false,
            dimension: Dimension::Overworld,
        }
    }
    #[test]
    fn food_and_baby_growth_match_java() {
        for (kind, food) in [
            (MobKind::Cow, Item::WHEAT),
            (MobKind::Sheep, Item::WHEAT),
            (MobKind::Pig, Item::CARROT),
            (MobKind::Chicken, Item::WHEAT_SEEDS),
            (MobKind::Cat, Item::COD),
            (MobKind::Axolotl, Item::TROPICAL_FISH_BUCKET),
        ] {
            assert!(kind.breeding_food(food));
            assert!(!kind.breeding_food(Item::STRING));
            let mut e = Entities::new(1);
            e.spawn(kind, DVec3::Y);
            if kind == MobKind::Cat {
                e.mobs[0].animal.as_mut().unwrap().owner = Some(PlayerId(19));
            }
            e.mobs[0].age = BABY_AGE;
            e.mobs[0].baby = true;
            assert_eq!(e.use_animal(0, Some(Stack::new(food, 1)), PlayerId(19)), Some(true));
            assert_eq!(e.mobs[0].age, -21600);
            assert_eq!(e.mobs[0].animal.as_ref().unwrap().love, 0.0);
            e.mobs[0].advance_animal_age(1080.0);
            assert_eq!(e.mobs[0].age, 0);
            assert!(!e.mobs[0].baby);
        }
    }
    #[test]
    fn a_golden_dandelion_locks_and_unlocks_a_babys_age_and_saves() {
        let dandelion = Stack::new(crate::world::gen5_blocks::GOLDEN_DANDELION, 1);
        let mut e = Entities::new(7);
        e.spawn(MobKind::Cow, DVec3::new(0.0, 1.0, 0.0));
        // Grown animals ignore it.
        assert_eq!(e.use_animal(0, Some(dandelion), PlayerId(4)), None);
        e.mobs[0].age = -1200;
        e.mobs[0].baby = true;
        assert_eq!(e.use_animal(0, Some(dandelion), PlayerId(4)), Some(true));
        assert!(e.mobs[0].age_locked && e.mobs[0].persistent);
        assert_eq!(e.mobs[0].age, BABY_AGE, "`setAge(getBabyStartAge())`");
        e.mobs[0].advance_animal_age(10_000.0);
        assert_eq!((e.mobs[0].age, e.mobs[0].baby), (BABY_AGE, true), "a locked baby stays one");
        let saved = super::super::nether::save_mob(&e.mobs[0]);
        assert_eq!(saved["age_locked"], true);
        // `canUseGoldenDandelion`: not again while its 40 ticks of particles
        // run (v1.14 Track 8).
        assert_eq!(e.use_animal(0, Some(dandelion), PlayerId(4)), None);
        e.mobs[0].age_lock_ticks = 0;
        assert_eq!(e.use_animal(0, Some(dandelion), PlayerId(4)), Some(true));
        assert!(!e.mobs[0].age_locked);
        e.mobs[0].advance_animal_age(1200.0);
        assert!(!e.mobs[0].baby, "unlocked, it grows up");
    }
    /// `AgeableMob.makeAgeLockedParticle`: twenty over the 40 ticks after a
    /// golden dandelion, `PAUSE_MOB_GROWTH` as it locks the age and
    /// `RESET_MOB_GROWTH` as it frees it, from just over the baby's head.
    #[test]
    fn a_golden_dandelion_shows_what_it_did() {
        use crate::particles::{Kind, Request};
        let dandelion = Stack::new(crate::world::gen5_blocks::GOLDEN_DANDELION, 1);
        let ctx = Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            players: Vec::new(),
            daylight: 1.0,
            spawning: false,
            raining: false,
            dimension: crate::world::terrain::Dimension::Overworld,
        };
        let world = crate::physics::test_util::Grid::flat(1);
        let mut e = Entities::new(7);
        e.spawn(MobKind::Cow, DVec3::new(0.5, 1.0, 0.5));
        (e.mobs[0].age, e.mobs[0].baby) = (BABY_AGE, true);
        for (kind, up) in [(Kind::PauseGrowth, 0.2), (Kind::ResetGrowth, 0.0)] {
            assert_eq!(e.use_animal(0, Some(dandelion), PlayerId(4)), Some(true));
            let mut shown = Vec::new();
            for _ in 0..60 {
                e.tick_animals(0.05, &world, &ctx, &mut Vec::new());
                let (pos, height) = (e.mobs[0].pos, e.mobs[0].shape().height);
                shown.extend(e.particles.drain().filter_map(|r| match r {
                    Request::Burst(b) if b.kind == kind => Some((b.pos.y - pos.y) - height * 1.1),
                    _ => None,
                }));
            }
            assert_eq!(shown.len(), 20, "{kind:?}");
            assert!(shown.iter().all(|y| (y - up).abs() < 1e-6), "{kind:?} {shown:?}");
        }
    }

    /// `AgeableMob.aiStep`'s `!isAgeLocked()` holds for a turtle, whose
    /// growing is counted elsewhere.
    #[test]
    fn a_golden_dandelion_keeps_a_turtle_young() {
        let dandelion = Stack::new(crate::world::gen5_blocks::GOLDEN_DANDELION, 1);
        let mut e = Entities::new(7);
        e.hatch_turtles(glam::IVec3::Y, 1);
        e.grow_turtles(600.0);
        assert_eq!(e.use_animal(0, Some(dandelion), PlayerId(4)), Some(true));
        e.grow_turtles(10_000.0);
        assert_eq!((e.mobs[0].age, e.mobs[0].baby, e.items.len()), (BABY_AGE, true, 0));
        // Unlocked, it has its whole youth before it. A second flower waits
        // for the first one's particles (`ageLockParticleTimer`).
        assert_eq!(e.use_animal(0, Some(dandelion), PlayerId(4)), None);
        e.mobs[0].age_lock_ticks = 0;
        assert_eq!(e.use_animal(0, Some(dandelion), PlayerId(4)), Some(true));
        e.grow_turtles(1_199.0);
        assert!(e.mobs[0].baby);
        e.grow_turtles(2.0);
        assert!(!e.mobs[0].baby);
    }
    #[test]
    fn tiny_steps_do_not_accelerate_growth() {
        let mut m = Mob::new(MobKind::Chicken, DVec3::Y, 0.0);
        m.age = BABY_AGE;
        m.baby = true;
        for _ in 0..1000 {
            m.advance_animal_age(0.001);
        }
        assert!((m.age - (BABY_AGE + 20)).abs() <= 1);
    }
    #[test]
    fn parents_court_then_cool_down_and_do_not_breed_twice() {
        let mut e = Entities::new(7);
        for x in [0.0, 2.0] {
            e.spawn(MobKind::Cow, DVec3::new(x, 1.0, 0.0));
        }
        for i in 0..2 {
            e.mobs[i].uid = i as u32 + 1;
            assert_eq!(e.use_animal(i, Some(Stack::new(Item::WHEAT, 1)), PlayerId(8)), Some(true));
        }
        let w = Flat(Grid::flat(0));
        let c = ctx();
        // `BreedGoal`: `loveTime` reaches `adjustedTickDelay(60)` = 30 goal
        // updates, every other tick, within 3 blocks.
        let mut bred = None;
        for tick in 0..200 {
            e.update(0.05, &w, &c);
            if bred.is_none() && e.mobs.len() == 3 {
                bred = Some(tick);
            }
        }
        let bred = bred.expect("the pair breeds");
        assert!((56..=62).contains(&bred), "courting takes about 60 ticks, not {bred}");
        assert_eq!(e.mobs.len(), 3);
        assert_eq!(e.mobs[2].age, BABY_AGE + (199 - bred));
        for i in 0..2 {
            assert_eq!(e.mobs[i].age, BREEDING_COOLDOWN - (199 - bred));
            assert_eq!(e.use_animal(i, Some(Stack::new(Item::WHEAT, 1)), PlayerId(8)), None);
        }
        let xp: u32 = e.orbs.iter().map(|o| o.value).sum();
        assert!((1..=7).contains(&xp));
    }
    #[test]
    fn animal_save_roundtrip_and_old_saves() {
        let mut e = Entities::new(1);
        e.spawn(MobKind::Sheep, DVec3::Y);
        let m = &mut e.mobs[0];
        m.age = -1200;
        m.baby = true;
        m.sheared = true;
        m.wool_color = DyeColor::Blue;
        let a = m.animal.as_mut().unwrap();
        a.owner = Some(PlayerId(55));
        a.sitting = true;
        a.love = 18.0;
        a.collar = DyeColor::Pink;
        let mut restored = Entities::new(2);
        restored.load_nether_mobs(&e.nether_mobs_to_string());
        let m = &restored.mobs[0];
        assert_eq!(m.age, -1200);
        assert!(m.sheared);
        assert_eq!(m.wool_color, DyeColor::Blue);
        let a = m.animal.as_ref().unwrap();
        assert_eq!(a.owner, Some(PlayerId(55)));
        assert!(a.sitting);
        assert_eq!(a.love, 18.0);
        restored.load_nether_mobs(r#"{"mobs":[{"kind":"cow","pos":[1,2,3]}]}"#);
        assert_eq!(restored.mobs[1].age, 0);
    }
    #[test]
    fn sheep_inherit_craftable_colours_or_a_parent() {
        let mut rng = Rng(9);
        assert_eq!(inherit_color(DyeColor::Red, DyeColor::Yellow, &mut rng), DyeColor::Orange);
        for _ in 0..20 {
            assert!([DyeColor::Green, DyeColor::Black].contains(&inherit_color(
                DyeColor::Green,
                DyeColor::Black,
                &mut rng
            )));
        }
    }
    #[test]
    fn turtle_breeding_produces_pregnancy_and_growth_uses_scute_clock() {
        let mut e = Entities::new(9);
        for x in [0.0, 2.0] {
            e.spawn(MobKind::Turtle, DVec3::new(x, 1.0, 0.0));
        }
        for i in 0..2 {
            e.mobs[i].uid = i as u32 + 1;
            e.use_animal(i, Some(Stack::new(crate::world::overworld_blocks::SEAGRASS, 1)), PlayerId::HOST);
        }
        for _ in 0..80 {
            e.update(0.05, &Flat(Grid::flat(0)), &ctx());
        }
        assert_eq!(e.mobs.len(), 2);
        assert!(e.mobs.iter().any(|m| m.animal.as_ref().unwrap().pregnant));
        e.hatch_turtles(IVec3::new(4, 1, 0), 1);
        e.mobs[2].feed_growth();
        assert_eq!(e.mobs[2].grow, 120.0);
        e.grow_turtles(1080.0);
        assert!(!e.mobs[2].baby);
        assert_eq!(e.items.iter().filter(|i| i.stack.item == Item::TURTLE_SCUTE).count(), 1);
    }
    #[test]
    fn tameable_animals_keep_owner_and_only_owner_can_order_them() {
        for (kind, food) in
            [(MobKind::Wolf, Item::BONE), (MobKind::Cat, Item::COD), (MobKind::Parrot, Item::WHEAT_SEEDS)]
        {
            let mut e = Entities::new(91);
            e.spawn(kind, DVec3::Y);
            for _ in 0..1000 {
                e.use_animal(0, Some(Stack::new(food, 1)), PlayerId(42));
                if e.mobs[0].animal.as_ref().unwrap().owner.is_some() {
                    break;
                }
            }
            assert_eq!(e.mobs[0].animal.as_ref().unwrap().owner, Some(PlayerId(42)));
            // Parrots aren't ordered to sit when tamed (v1.0 Track 6).
            let sits = kind != MobKind::Parrot;
            assert_eq!(e.mobs[0].animal.as_ref().unwrap().sitting, sits);
            assert_eq!(e.use_animal(0, None, PlayerId(7)), None);
            // A parrot takes the order only while it isn't flying.
            e.mobs[0].on_ground = true;
            assert_eq!(e.use_animal(0, None, PlayerId(42)), Some(false));
            assert_eq!(e.mobs[0].animal.as_ref().unwrap().sitting, !sits);
            let mut restored = Entities::new(1);
            restored.load_nether_mobs(&e.nether_mobs_to_string());
            assert_eq!(restored.mobs[0].animal.as_ref().unwrap().owner, Some(PlayerId(42)));
            assert_eq!(restored.mobs[0].health, e.mobs[0].health);
            if kind == MobKind::Wolf {
                assert_eq!(e.mobs[0].health, 40.0);
            }
        }
    }
    #[test]
    fn wolves_heal_before_breeding_and_defend_their_profile() {
        let mut e = Entities::new(6);
        e.spawn(MobKind::Wolf, DVec3::Y);
        e.spawn(MobKind::Zombie, DVec3::new(2.0, 1.0, 0.0));
        e.mobs[0].uid = 1;
        e.mobs[1].uid = 2;
        e.mobs[0].health = 36.0;
        e.mobs[0].animal.as_mut().unwrap().owner = Some(PlayerId(71));
        assert_eq!(e.use_animal(0, Some(Stack::new(Item::ROTTEN_FLESH, 1)), PlayerId(71)), Some(true));
        assert_eq!(e.mobs[0].health, 40.0);
        assert_eq!(e.mobs[0].animal.as_ref().unwrap().love, 0.0);
        // R11: the hit is the attacking profile's `lastHurtMob`, which only
        // that player's wolves' `OwnerHurtTargetGoal` takes (`mob::wolf`).
        e.animals_owner_attack(1, PlayerId(72));
        assert_eq!(e.player_hurt_mob.get(&PlayerId(72)).map(|h| h.0), Some(2));
        assert!(!e.player_hurt_mob.contains_key(&PlayerId(71)));
        e.animals_owner_attack(1, PlayerId(71));
        assert_eq!(e.player_hurt_mob.get(&PlayerId(71)).map(|h| h.0), Some(2));
    }
    #[test]
    fn fox_babies_trust_both_feeders_without_becoming_tame() {
        let mut e = Entities::new(1);
        for _ in 0..2 {
            e.spawn(MobKind::Fox, DVec3::Y);
        }
        for (i, p) in [(0, 12), (1, 37)] {
            e.use_animal(i, Some(Stack::new(Item::SWEET_BERRIES, 1)), PlayerId(p));
        }
        let child = e.animal_child(0, 1);
        let a = child.animal.as_ref().unwrap();
        assert_eq!(a.trusted, [Some(PlayerId(12)), Some(PlayerId(37))]);
        assert_eq!(a.owner, None);
        let trusted = a.trusted;
        e.mobs.push(child);
        let mut restored = Entities::new(2);
        restored.load_nether_mobs(&e.nether_mobs_to_string());
        assert_eq!(restored.mobs[2].animal.as_ref().unwrap().trusted, trusted);
    }
    #[test]
    fn parrots_perch_and_release_when_owner_jumps_and_cookies_are_lethal() {
        let mut e = Entities::new(11);
        e.spawn(MobKind::Parrot, DVec3::Y);
        e.mobs[0].animal.as_mut().unwrap().owner = Some(PlayerId::HOST);
        let mut c = ctx();
        let w = Flat(Grid::flat(0));
        // R11c: `LandOnOwnersShoulderGoal` (`mob::parrot`) wants the
        // shoulder; R11f: it lands when its box touches the owner's, into
        // the player's shoulder data (`entity::shoulder`).
        let mut sh = super::super::shoulder::Shoulders::default();
        let mut ev = Vec::new();
        e.tick_companions(0.05, &w, &c, &mut ev);
        e.shoulder_pass(&c.players[0], &mut sh, &mut ev);
        assert_eq!((e.mobs.len(), sh.is_empty()), (1, true), "not without the goal");
        e.mobs[0].goals.parrot.wants_shoulder = true;
        e.mobs[0].pos = c.players[0].pos + DVec3::Y;
        e.shoulder_pass(&c.players[0], &mut sh, &mut ev);
        assert!(e.mobs.is_empty() && sh.records[0].is_some(), "on the left shoulder, out of the world");
        // R11e: a jump doesn't shake it off; past half a block of fall it
        // leaves, but only once it has sat for more than 20 ticks
        // (`removeEntitiesOnShoulder`), 0.7 above the player's feet.
        c.players[0].on_ground = false;
        e.shoulder_pass(&c.players[0], &mut sh, &mut ev);
        assert!(e.mobs.is_empty(), "a jump keeps it");
        c.players[0].fall_distance = 1.0;
        for _ in 0..19 {
            e.shoulder_pass(&c.players[0], &mut sh, &mut ev);
            assert!(e.mobs.is_empty(), "held for 20 ticks");
        }
        e.shoulder_pass(&c.players[0], &mut sh, &mut ev);
        assert!(sh.is_empty());
        assert_eq!(e.mobs.len(), 1);
        assert_eq!(e.mobs[0].pos, c.players[0].pos + DVec3::Y * f64::from(0.7_f32));
        assert_eq!(e.mobs[0].animal.as_ref().unwrap().owner, Some(PlayerId::HOST));
        // An owner off the ground can't take it.
        e.mobs[0].goals.parrot.wants_shoulder = true;
        e.mobs[0].pos = c.players[0].pos + DVec3::Y;
        e.shoulder_pass(&c.players[0], &mut sh, &mut ev);
        assert!(sh.is_empty() && e.mobs.len() == 1, "not on a falling owner");
        assert_eq!(e.use_animal(0, Some(Stack::new(Item::COOKIE, 1)), PlayerId::HOST), Some(true));
        assert!(!e.mobs[0].alive());
        assert!(e.items.iter().any(|i| i.stack.item == Item::FEATHER));
    }
    #[test]
    fn sheep_grazing_regrows_wool_and_honours_griefing() {
        let mut e = Entities::new(2);
        e.spawn(MobKind::Sheep, DVec3::Y);
        e.mobs[0].sheared = true;
        e.mobs[0].animal.as_mut().unwrap().grazing = 0.25;
        let mut grid = Grid::flat(0);
        grid.set(IVec3::ZERO, Block::GRASS);
        let w = Flat(grid);
        let mut events = Vec::new();
        e.tick_animal_lifecycle(0.05, &w, &ctx(), &mut events);
        assert!(!e.mobs[0].sheared);
        assert!(
            events.iter().any(|e| matches!(e, EntityEvent::AnimalBlock { from: Block::GRASS, to: Block::DIRT, .. }))
        );
        e.villager_griefing = false;
        e.mobs[0].sheared = true;
        e.mobs[0].animal.as_mut().unwrap().grazing = 0.25;
        events.clear();
        e.tick_animal_lifecycle(0.05, &w, &ctx(), &mut events);
        assert!(!e.mobs[0].sheared);
        // No block change, but `Mob.ate` still posts `eat` (v0.17 Track E1).
        assert!(!events.iter().any(|e| matches!(e, EntityEvent::AnimalBlock { .. })));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, EntityEvent::Vibration { event: crate::world::vibration::GameEvent::Eat, .. }))
        );
    }
    #[test]
    fn turtle_egg_stages_keep_count() {
        for count in 1..=4 {
            for stage in 0..=2 {
                let b = crate::world::overworld_blocks::turtle_eggs_stage(count, stage);
                assert_eq!(crate::world::overworld_blocks::egg_count(b), Some(count));
                assert_eq!(crate::world::overworld_blocks::egg_stage(b), Some(stage));
                assert_eq!(b.name(), "turtle egg");
                assert_eq!(crate::world::shape::item_shape(b).as_slice().len(), count as usize);
            }
        }
    }

    // ------------------------------------------------------- v1.0 Track 6

    fn tame(e: &mut Entities, kind: MobKind, at: DVec3, owner: u32) -> usize {
        e.spawn(kind, at);
        e.ensure_mob_ids();
        let i = e.mobs.len() - 1;
        e.mobs[i].animal.as_mut().unwrap().owner = Some(PlayerId(owner));
        if kind == MobKind::Wolf {
            e.mobs[i].health = 40.0;
        }
        i
    }

    /// `tryToTame`: wolves and cats are ordered to sit, parrots aren't;
    /// only a wolf's health changes (`applyTamingSideEffects`).
    #[test]
    fn taming_orders_wolves_and_cats_to_sit_but_not_parrots() {
        for (kind, food, sits) in [
            (MobKind::Wolf, Item::BONE, true),
            (MobKind::Cat, Item::SALMON, true),
            (MobKind::Parrot, Item::PUMPKIN_SEEDS, false),
        ] {
            let mut e = Entities::new(5);
            e.spawn(kind, DVec3::Y);
            e.mobs[0].health = 3.0;
            let mut tries = 0;
            while e.mobs[0].animal.as_ref().unwrap().owner.is_none() {
                assert_eq!(e.use_animal(0, Some(Stack::new(food, 1)), PlayerId(4)), Some(true), "{kind:?}");
                tries += 1;
                assert!(tries < 200);
            }
            assert_eq!(e.mobs[0].animal.as_ref().unwrap().sitting, sits, "{kind:?}");
            let health = if kind == MobKind::Wolf { 40.0 } else { 3.0 };
            assert_eq!(e.mobs[0].health, health, "{kind:?}");
        }
        // An angry wolf takes no bone.
        let mut e = Entities::new(5);
        e.spawn(MobKind::Wolf, DVec3::Y);
        e.mobs[0].angry_player = Some(PlayerId(4));
        assert_ne!(e.use_animal(0, Some(Stack::new(Item::BONE, 1)), PlayerId(4)), Some(true));
    }

    /// The tame rolls are `nextInt(3)` and `nextInt(10)`.
    #[test]
    fn taming_takes_about_three_tries_for_wolves_and_ten_for_parrots() {
        for (kind, food, expected) in [(MobKind::Wolf, Item::BONE, 3.0), (MobKind::Parrot, Item::WHEAT_SEEDS, 10.0)] {
            let mut total = 0;
            for seed in 0..400 {
                let mut e = Entities::new(seed);
                e.spawn(kind, DVec3::Y);
                while e.mobs[0].animal.as_ref().unwrap().owner.is_none() {
                    e.use_animal(0, Some(Stack::new(food, 1)), PlayerId(4));
                    total += 1;
                }
            }
            let mean = total as f64 / 400.0;
            assert!((mean - expected).abs() < expected * 0.2, "{kind:?}: {mean}");
        }
    }

    /// `Wolf.mobInteract`: food heals twice its nutrition, for anyone; only
    /// the owner dyes the collar, and the same colour doesn't toggle sitting.
    /// `Cat.mobInteract`: the owner heals it by the food's nutrition.
    #[test]
    fn pets_heal_by_their_java_factor_and_only_owners_dye_them() {
        let mut e = Entities::new(8);
        let wolf = tame(&mut e, MobKind::Wolf, DVec3::Y, 1);
        e.mobs[wolf].health = 20.0;
        assert_eq!(e.use_animal(wolf, Some(Stack::new(Item::STEAK, 1)), PlayerId(2)), Some(true));
        assert_eq!(e.mobs[wolf].health, 36.0, "steak's 8 nutrition heals 16");
        let blue = Stack::new(crate::color::DyeColor::Blue.dye(), 1);
        assert_eq!(e.use_animal(wolf, Some(blue), PlayerId(2)), None, "a stranger can't dye it");
        assert_eq!(e.mobs[wolf].animal.as_ref().unwrap().collar, DyeColor::Red);
        let red = Stack::new(DyeColor::Red.dye(), 1);
        let sitting = e.mobs[wolf].animal.as_ref().unwrap().sitting;
        assert_eq!(e.use_animal(wolf, Some(red), PlayerId(1)), None, "the same colour does nothing");
        assert_eq!(e.mobs[wolf].animal.as_ref().unwrap().sitting, sitting);
        assert_eq!(e.use_animal(wolf, Some(blue), PlayerId(1)), Some(true));
        assert_eq!(e.mobs[wolf].animal.as_ref().unwrap().collar, DyeColor::Blue);
        // Full health: food is breeding food, and a wolf in love passes it
        // on to the owner's order to sit.
        e.mobs[wolf].health = 40.0;
        assert_eq!(e.use_animal(wolf, Some(Stack::new(Item::STEAK, 1)), PlayerId(1)), Some(true));
        assert!(e.mobs[wolf].animal.as_ref().unwrap().love > 0.0);
        assert_eq!(e.use_animal(wolf, Some(Stack::new(Item::STEAK, 1)), PlayerId(1)), Some(false));
        assert_eq!(e.mobs[wolf].animal.as_ref().unwrap().sitting, !sitting);

        let cat = tame(&mut e, MobKind::Cat, DVec3::new(4.0, 1.0, 0.0), 1);
        e.mobs[cat].health = 5.0;
        assert_eq!(e.use_animal(cat, Some(Stack::new(Item::COD, 1)), PlayerId(1)), Some(true));
        assert_eq!(e.mobs[cat].health, 7.0, "cod's 2 nutrition heals 2");
        // A stranger's cod breeds it instead of healing it.
        assert_eq!(e.use_animal(cat, Some(Stack::new(Item::COD, 1)), PlayerId(2)), Some(true));
        assert_eq!(e.mobs[cat].health, 7.0);
        assert!(e.mobs[cat].animal.as_ref().unwrap().love > 0.0);
        // A wild wolf eats meat and falls in love, but can't breed untamed.
        let mut e = Entities::new(9);
        e.spawn(MobKind::Wolf, DVec3::Y);
        assert_eq!(e.use_animal(0, Some(Stack::new(Item::RAW_BEEF, 1)), PlayerId(2)), Some(true));
        assert!(e.mobs[0].animal.as_ref().unwrap().love > 0.0);
        assert!(!e.mobs[0].ready_to_breed());
    }

    /// `SitWhenOrderedToGoal`: an ordered pet sits only on the ground and
    /// out of water; the order survives a save and the pose comes back with
    /// it. Wolves and parrots stand when hurt, cats don't.
    #[test]
    fn ordered_pets_sit_on_dry_ground_and_wolves_stand_when_hurt() {
        let w = Flat(Grid::flat(0));
        let c = ctx();
        let mut e = Entities::new(3);
        let wolf = tame(&mut e, MobKind::Wolf, DVec3::new(0.5, 1.0, 0.5), 0);
        e.mobs[wolf].animal.as_mut().unwrap().owner = Some(PlayerId::HOST);
        e.mobs[wolf].animal.as_mut().unwrap().sitting = true;
        e.mobs[wolf].in_water = true;
        e.mobs[wolf].on_ground = true;
        let mut rng = Rng(1);
        // R10: the wolf's goal selector runs the goal (the first two ticks
        // are full updates).
        e.mobs[wolf].run_goals(&w, &c, &mut rng);
        assert!(!e.mobs[wolf].animal.as_ref().unwrap().sit_pose, "no sitting in water");
        e.mobs[wolf].in_water = false;
        e.mobs[wolf].run_goals(&w, &c, &mut rng);
        assert!(e.mobs[wolf].animal.as_ref().unwrap().sit_pose);
        let mut back = Entities::new(4);
        back.load_nether_mobs(&e.nether_mobs_to_string());
        let a = back.mobs[0].animal.as_ref().unwrap();
        assert!(a.sitting && a.sit_pose, "`readAdditionalSaveData` sits a loaded pet");
        for (kind, stands) in [(MobKind::Wolf, true), (MobKind::Parrot, true), (MobKind::Cat, false)] {
            let mut e = Entities::new(5);
            let i = tame(&mut e, kind, DVec3::Y, 1);
            e.mobs[i].animal.as_mut().unwrap().sitting = true;
            e.mobs[i].damage(1.0, None, &mut rng);
            assert_eq!(!e.mobs[i].animal.as_ref().unwrap().sitting, stands, "{kind:?}");
        }
    }

    /// `FollowOwnerGoal` with `tryToTeleportToOwner`: an owner 12 or more
    /// blocks away pulls the pet to a free spot 2–3 blocks from them; a
    /// sitting or leashed pet stays (`unableToMoveToOwner`).
    #[test]
    fn pets_teleport_to_a_far_owner_unless_sitting_or_leashed() {
        let mut grid = Grid::flat(0);
        grid.set(IVec3::new(3, 1, 3), Block::OAK_FENCE);
        let w = Flat(grid);
        for (kind, sitting, leashed, follows) in [
            (MobKind::Wolf, false, false, true),
            (MobKind::Cat, false, false, true),
            (MobKind::Wolf, true, false, false),
            (MobKind::Wolf, false, true, false),
        ] {
            let mut e = Entities::new(17);
            let i = tame(&mut e, kind, DVec3::new(0.5, 1.0, 0.5), 0);
            e.mobs[i].animal.as_mut().unwrap().owner = Some(PlayerId::HOST);
            e.mobs[i].animal.as_mut().unwrap().sitting = sitting;
            if leashed {
                e.mobs[i].leash = Some(super::super::leash::Leash::Fence(IVec3::new(3, 1, 3)));
            }
            let owner = DVec3::new(30.5, 1.0, 0.5);
            let mut c = ctx();
            c.players[0].pos = owner;
            // R11c: where the teleport lands (a cat's `FollowOwnerGoal` stops
            // within 5, so it may stroll off afterwards).
            let mut landed = None;
            for _ in 0..40 {
                let before = e.mobs[i].pos;
                e.update(0.05, &w, &c);
                if landed.is_none() && (e.mobs[i].pos - before).length() > 8.0 {
                    landed = Some((e.mobs[i].pos - owner).with_y(0.0).length());
                }
            }
            let d = (e.mobs[i].pos - owner).with_y(0.0).length();
            if follows {
                let d = landed.unwrap_or(d);
                assert!(d <= 4.5, "{kind:?} is {d} from its owner");
                assert!(d >= 1.5, "{kind:?} landed {d} from its owner");
            } else {
                assert!(d > 25.0, "{kind:?} (sitting {sitting}, leashed {leashed}) moved to {d}");
            }
        }
    }

    /// `TamableAnimalPanicGoal.tick`: a panicking cat far from its owner
    /// teleports to it.
    #[test]
    fn a_panicking_cat_teleports_to_a_far_owner() {
        let w = Flat(Grid::flat(0));
        let mut e = Entities::new(23);
        let i = tame(&mut e, MobKind::Cat, DVec3::new(0.5, 1.0, 0.5), 0);
        e.mobs[i].animal.as_mut().unwrap().owner = Some(PlayerId::HOST);
        let mut rng = Rng(3);
        e.mobs[i].damage(1.0, Some(DVec3::X), &mut rng);
        assert_eq!(e.mobs[i].ai, crate::entity::mob::Ai::Panic);
        let owner = DVec3::new(20.5, 1.0, 0.5);
        let mut c = ctx();
        c.players[0].pos = owner;
        e.update(0.05, &w, &c);
        assert!((e.mobs[i].pos - owner).with_y(0.0).length() <= 4.5);
    }

    /// v1.0 Track 6: the 26.3 jar's food tags and farm-animal loot tables
    /// (`tests/fixtures/java/26.3/companions_villages.json`, from
    /// `tools/extract_java_companion_fixtures.py`), both ways.
    #[test]
    fn foods_temptations_and_drops_match_the_jar() {
        let v: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/companions_villages.json")).unwrap();
        let names: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/registry_names.json")).unwrap();
        let item = |id: &str| {
            let english = names["items"][id].as_str().or_else(|| names["blocks"][id].as_str()).unwrap_or_default();
            crate::java_registry::item(id, english).unwrap_or_else(|| panic!("{id}"))
        };
        let tag = |name: &str| -> Vec<Item> {
            v["tags"][name].as_array().unwrap().iter().map(|n| item(n.as_str().unwrap())).collect()
        };
        let every: Vec<Item> = v["tags"].as_object().unwrap().keys().flat_map(|k| tag(k)).collect();
        let check = |what: &str, wanted: &[Item], has: &dyn Fn(Item) -> bool| {
            for &food in &every {
                assert_eq!(has(food), wanted.contains(&food), "{what}: {}", food.name());
            }
        };
        use MobKind as K;
        for (kind, name) in [
            (K::Cow, "cow_food"),
            (K::Mooshroom, "cow_food"),
            (K::Pig, "pig_food"),
            (K::Sheep, "sheep_food"),
            (K::Chicken, "chicken_food"),
            (K::Rabbit, "rabbit_food"),
            (K::Goat, "goat_food"),
            (K::Wolf, "wolf_food"),
            (K::Cat, "cat_food"),
            (K::Camel, "camel_food"),
        ] {
            check(&format!("{kind:?} breeds with {name}"), &tag(name), &|f| kind.breeding_food(f));
        }
        // `TemptGoal`s follow the same tags (the pig also its carrot on a
        // stick); horses and llamas follow their own tempt tags.
        for (kind, name) in [
            (K::Cow, "cow_food"),
            (K::Sheep, "sheep_food"),
            (K::Chicken, "chicken_food"),
            (K::Rabbit, "rabbit_food"),
            (K::Goat, "goat_food"),
            (K::Horse, "horse_tempt_items"),
            (K::Llama, "llama_tempt_items"),
        ] {
            check(&format!("{kind:?} follows {name}"), &tag(name), &|f| super::super::mob::goals::tempted_by(kind, f));
        }
        check("parrots tame with parrot_food", &tag("parrot_food"), &|f| seeds(f));
        check("cats tame with cat_food", &tag("cat_food"), &|f| cat_food(f));
        assert_eq!(tag("parrot_poisonous_food"), vec![Item::COOKIE]);
        assert_eq!(tag("llama_food"), vec![Item::WHEAT, Item::from_block(crate::world::block::Block::HAY_BALE)]);
        for (kind, name) in
            [(K::Cow, "cow"), (K::Pig, "pig"), (K::Sheep, "sheep"), (K::Chicken, "chicken"), (K::Rabbit, "rabbit")]
        {
            for entry in v["loot"][name].as_array().unwrap() {
                let id = entry["item"].as_str().unwrap();
                // The rabbit's foot is the killed-by-player pool, rolled in `drops`.
                if id == "rabbit_foot" {
                    continue;
                }
                let drop = item(id);
                let count = (entry["count"][0].as_i64().unwrap(), entry["count"][1].as_i64().unwrap());
                let ours = kind.loot().iter().find(|(i, ..)| *i == drop).unwrap_or_else(|| panic!("{kind:?} {id}"));
                assert_eq!((i64::from(ours.1), i64::from(ours.2)), count, "{kind:?} {id}");
            }
        }
    }

    /// v1.0 gap Track 2c: `Animal.mobInteract` feeds a baby with
    /// `ageUp(getSpeedUpSecondsWhenFeeding(-age), true)`: the skipped time
    /// is kept as `forcedAge` (and saved), with the 40 ticks of particles,
    /// for every animal fed its food, not only calves.
    #[test]
    fn fed_babies_keep_their_forced_age() {
        let mut e = Entities::new(3);
        for (i, (kind, food)) in
            [(MobKind::Cow, Item::WHEAT), (MobKind::Pig, Item::CARROT), (MobKind::Chicken, Item::WHEAT_SEEDS)]
                .into_iter()
                .enumerate()
        {
            e.spawn(kind, DVec3::new(i as f64 * 4.0 + 0.5, 64.0, 0.5));
            let j = e.mobs.len() - 1;
            e.mobs[j].baby = true;
            e.mobs[j].age = -24000;
            assert_eq!(e.feed_for_love(j, Some(food), PlayerId::HOST), Some(true), "{kind:?}");
            let m = &e.mobs[j];
            assert_eq!((m.age, m.forced_age, m.forced_age_timer), (-21600, 2400, 40), "{kind:?}");
            assert_eq!(super::super::nether::save_mob(m)["forced_age"], 2400);
            let m = &mut e.mobs[j];
            for _ in 0..40 {
                m.advance_animal_age(0.05);
            }
            assert_eq!(m.forced_sparkles, 10, "{kind:?}");
        }
    }

    /// v1.0 gap Track 3b: `AgeableMob.ageUp(seconds, forced)` and
    /// `forcedAge`: a fed calf keeps the time it was forced through (and
    /// saves it); coming of age through `ageUp` makes that its age; 40
    /// ticks of particles, one every fourth.
    #[test]
    fn forced_growth_is_kept_saved_and_given_back_on_coming_of_age() {
        let mut m = Mob::new(MobKind::Dolphin, DVec3::ZERO, 0.0);
        m.baby = true;
        m.age = -24000;
        m.age_up(speed_up_seconds(24000), true);
        assert_eq!((m.age, m.forced_age, m.forced_age_timer), (-21600, 2400, 40));
        // A feeding is a tenth of the time left, so it never reaches 0
        // itself; a bigger, unforced `ageUp` does, and gives the forced age.
        let saved = super::super::nether::save_mob(&m);
        assert_eq!(saved["forced_age"], 2400);
        let loaded = super::super::nether::load_mob(&saved).unwrap();
        assert_eq!((loaded.forced_age, loaded.age), (2400, -21600));
        m.age_up(1200, false);
        assert_eq!(m.age, 2400);
        assert!(!m.baby);
        for _ in 0..40 {
            m.advance_animal_age(0.05);
        }
        assert_eq!(m.forced_sparkles, 10);
        assert_eq!(m.age, 2360, "an adult's positive age counts down");
        // Unforced, untouched mobs still save as before.
        let plain = Mob::new(MobKind::Dolphin, DVec3::ZERO, 0.0);
        assert!(super::super::nether::save_mob(&plain).get("forced_age").is_none());
    }

    /// R11: a boat seats Java's `Animal` subclasses 0.2 further forward,
    /// breedable or not; water animals, villagers and golems aren't.
    #[test]
    fn java_animals_include_the_unbreedable_subclasses() {
        for k in [MobKind::Mule, MobKind::Parrot, MobKind::PolarBear, MobKind::ZombieHorse, MobKind::HappyGhast] {
            assert!(k.is_java_animal() && !k.is_breedable(), "{k:?}");
        }
        for k in [MobKind::Cow, MobKind::Hoglin, MobKind::Camel] {
            assert!(k.is_java_animal(), "{k:?}");
        }
        for k in [MobKind::Dolphin, MobKind::Villager, MobKind::IronGolem, MobKind::Tadpole, MobKind::Allay] {
            assert!(!k.is_java_animal(), "{k:?}");
        }
    }
}

/// R11b: the cow, pig and chicken sound variants.
#[cfg(test)]
mod sound_variants {
    use super::*;
    use crate::entity::{Entities, MobSound as S};

    #[test]
    fn spawns_pick_a_sound_variant_and_bred_babies_keep_the_classic() {
        for kind in [MobKind::Cow, MobKind::Pig, MobKind::Chicken] {
            let mut e = Entities::new(3);
            for i in 0..120 {
                e.spawn(kind, DVec3::new(i as f64 * 1.37, 64.0, i as f64 * 0.91));
            }
            for v in FarmVoice::of(kind) {
                let n = e.mobs.iter().filter(|m| m.animal.as_ref().unwrap().sound_variant == *v).count();
                // `getRandom`: each of the kind's variants about equally often.
                let share = 120 / FarmVoice::of(kind).len();
                assert!(n > share / 3, "{kind:?} {v:?}: {n} of 120");
            }
            e.spawn_baby(kind, DVec3::ZERO);
            assert_eq!(e.mobs.last().unwrap().animal.as_ref().unwrap().sound_variant, None, "bred: classic");
        }
        assert!(FarmVoice::of(MobKind::Sheep).is_empty() && FarmVoice::of(MobKind::Mooshroom).is_empty());
    }

    #[test]
    fn sound_variants_save_only_when_set_and_voice_their_calls() {
        let mut a = State::new(DVec3::ZERO);
        assert!(save(&a).get("sound_variant").is_none(), "written only when set");
        a.sound_variant = Some(FarmVoice::PigMini);
        let v = save(&a);
        assert_eq!(v["sound_variant"], "mini");
        let mut back = State::new(DVec3::ZERO);
        load(&mut back, &v);
        assert_eq!(back.sound_variant, Some(FarmVoice::PigMini));
        let mut old = State::new(DVec3::ZERO);
        load(&mut old, &serde_json::json!({"variant": 1}));
        assert_eq!(old.sound_variant, None, "an older save is classic");
        // Calls.
        let mut pig = Mob::new(MobKind::Pig, DVec3::ZERO, 0.0);
        pig.animal.as_mut().unwrap().sound_variant = Some(FarmVoice::PigBig);
        assert_eq!(pig.voiced(S::Ambient(MobKind::Pig)), S::Farm(FarmVoice::PigBig, 0));
        assert_eq!(pig.voiced(S::Hurt(MobKind::Pig)), S::Farm(FarmVoice::PigBig, 1));
        assert_eq!(pig.voiced(S::Death(MobKind::Pig)), S::Farm(FarmVoice::PigBig, 2));
        pig.baby = true;
        pig.age = -24000;
        assert_eq!(pig.voiced(S::Ambient(MobKind::Pig)), S::Ambient(MobKind::Pig), "a piglet's baby sounds");
        let mut calf = Mob::new(MobKind::Cow, DVec3::ZERO, 0.0);
        calf.baby = true;
        calf.age = -24000;
        calf.animal.as_mut().unwrap().sound_variant = Some(FarmVoice::CowMoody);
        assert_eq!(calf.voiced(S::Ambient(MobKind::Cow)), S::Farm(FarmVoice::CowMoody, 0), "cows have no baby set");
        assert_eq!(FarmVoice::from_name("minecraft:picky"), Some(FarmVoice::ChickenPicky));
    }
}
