//! v1.0 second gap round R16: Java 26.3 sound events that used to play the
//! nearest shared sound (a stand-in that captioned as its own event), each
//! with Java's volume and pitch. The audio side gives each its own original
//! procedural sound (`audio::event_sounds`) and its category; every input
//! path plays them through the same game events.

/// How Java rolls a sound's pitch from its random source.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pitch {
    Fixed(f32),
    /// `lo + nextFloat() * (hi - lo)`.
    Uniform(f32, f32),
    /// `centre + (nextFloat() - nextFloat()) * width` (`triangle`).
    Triangle(f32, f32),
    /// `0.4 / (nextFloat() * 0.4 + 0.8)`: thrown items.
    Throw,
    /// `1 / (nextFloat() * 0.4 + 0.8)`: a skeleton's shot.
    Shot,
    /// `n / (nextFloat() * w + c)`.
    Ratio(f32, f32, f32),
}

impl Pitch {
    /// The pitch for two uniform rolls in `0..1`.
    pub fn roll(self, a: f32, b: f32) -> f32 {
        match self {
            Pitch::Fixed(p) => p,
            Pitch::Uniform(lo, hi) => lo + a * (hi - lo),
            Pitch::Triangle(centre, width) => centre + (a - b) * width,
            Pitch::Throw => 0.4 / (a * 0.4 + 0.8),
            Pitch::Shot => 1.0 / (a * 0.4 + 0.8),
            Pitch::Ratio(n, w, c) => n / (a * w + c),
        }
    }
}

/// Java's sound category for one of these events, as the audio side maps
/// it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    Ambient,
    Blocks,
    Neutral,
    Hostile,
    Players,
    /// R16c: the End flash's.
    Weather,
}

/// R16b: a wolf's or cat's sound set (`WolfSoundVariants.SoundSet`,
/// `CatSoundVariants.SoundSet`, and the babies' sets every variant shares).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum PetSet {
    Wolf,
    WolfPuglin,
    WolfSad,
    WolfAngry,
    WolfGrumpy,
    WolfBig,
    WolfCute,
    BabyWolf,
    Cat,
    CatRoyal,
    BabyCat,
}

/// R16b: one call of a wolf's or cat's sound set (`WolfSoundSet`,
/// `CatSoundSet`; steps are [`crate::entity::mob_steps`]').
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum PetCall {
    Ambient,
    Hurt,
    Death,
    Growl,
    Pant,
    Whine,
    StrayAmbient,
    Purr,
    Purreow,
    Hiss,
    Beg,
    Eat,
}

macro_rules! cues {
    ($($name:ident => $event:literal, $volume:expr, $pitch:expr, $cat:ident;)*) => {
        /// A Java sound event that had no sound of its own.
        #[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
        pub enum Cue { $($name,)* }

        impl Cue {
            pub const ALL: &'static [Cue] = &[$(Cue::$name,)*];

            /// The Java sound event.
            pub fn event(self) -> &'static str {
                match self { $(Cue::$name => $event,)* }
            }

            /// The volume Java plays it at (where it varies, its larger
            /// value; see [`Cue::volume_roll`]).
            pub fn volume(self) -> f32 {
                match self { $(Cue::$name => $volume,)* }
            }

            /// How Java rolls its pitch.
            pub fn pitch(self) -> Pitch {
                match self { $(Cue::$name => $pitch,)* }
            }

            /// The category Java plays it in (for the entity and item
            /// sounds, the player's or mob's own).
            pub fn category(self) -> Category {
                match self { $(Cue::$name => Category::$cat,)* }
            }
        }
    };
}

use Pitch::{Fixed, Ratio, Shot, Throw, Triangle, Uniform};

cues! {
    // Decorations (`ItemFrame`, `GlowItemFrame`, `Painting`: the hanging
    // entity's `playSound(…, 1, 1)` in `BLOCKS`; `ArmorStand` in its own
    // `NEUTRAL`, placed by `ArmorStandItem` in `BLOCKS`).
    ItemFramePlace => "entity.item_frame.place", 1.0, Fixed(1.0), Blocks;
    ItemFrameAddItem => "entity.item_frame.add_item", 1.0, Fixed(1.0), Blocks;
    ItemFrameRotateItem => "entity.item_frame.rotate_item", 1.0, Fixed(1.0), Blocks;
    ItemFrameRemoveItem => "entity.item_frame.remove_item", 1.0, Fixed(1.0), Blocks;
    ItemFrameBreak => "entity.item_frame.break", 1.0, Fixed(1.0), Blocks;
    GlowItemFramePlace => "entity.glow_item_frame.place", 1.0, Fixed(1.0), Blocks;
    GlowItemFrameAddItem => "entity.glow_item_frame.add_item", 1.0, Fixed(1.0), Blocks;
    GlowItemFrameRotateItem => "entity.glow_item_frame.rotate_item", 1.0, Fixed(1.0), Blocks;
    GlowItemFrameRemoveItem => "entity.glow_item_frame.remove_item", 1.0, Fixed(1.0), Blocks;
    GlowItemFrameBreak => "entity.glow_item_frame.break", 1.0, Fixed(1.0), Blocks;
    PaintingPlace => "entity.painting.place", 1.0, Fixed(1.0), Blocks;
    PaintingBreak => "entity.painting.break", 1.0, Fixed(1.0), Blocks;
    ArmorStandPlace => "entity.armor_stand.place", 0.75, Fixed(0.8), Blocks;
    ArmorStandHit => "entity.armor_stand.hit", 0.3, Fixed(1.0), Neutral;
    ArmorStandBreak => "entity.armor_stand.break", 1.0, Fixed(1.0), Neutral;
    // `RespawnAnchorBlock`: charge, set spawn and (`animateTick`, one time
    // in 100) its ambient; `PlayerList.respawn`: deplete.
    RespawnAnchorCharge => "block.respawn_anchor.charge", 1.0, Fixed(1.0), Blocks;
    RespawnAnchorSetSpawn => "block.respawn_anchor.set_spawn", 1.0, Fixed(1.0), Blocks;
    RespawnAnchorDeplete => "block.respawn_anchor.deplete", 1.0, Fixed(1.0), Blocks;
    RespawnAnchorAmbient => "block.respawn_anchor.ambient", 1.0, Fixed(1.0), Blocks;
    // Buckets and bottles (`BucketItem`, `SolidBucketItem`, `MobBucketItem`,
    // `BottleItem`, `PotionItem`, `CauldronInteraction`).
    BucketFill => "item.bucket.fill", 1.0, Fixed(1.0), Players;
    BucketFillLava => "item.bucket.fill_lava", 1.0, Fixed(1.0), Players;
    BucketFillPowderSnow => "item.bucket.fill_powder_snow", 1.0, Fixed(1.0), Players;
    BucketEmpty => "item.bucket.empty", 1.0, Fixed(1.0), Blocks;
    BucketEmptyLava => "item.bucket.empty_lava", 1.0, Fixed(1.0), Blocks;
    BucketEmptyPowderSnow => "item.bucket.empty_powder_snow", 1.0, Fixed(1.0), Blocks;
    BucketEmptyFish => "item.bucket.empty_fish", 1.0, Fixed(1.0), Neutral;
    BucketEmptyAxolotl => "item.bucket.empty_axolotl", 1.0, Fixed(1.0), Neutral;
    BucketEmptyTadpole => "item.bucket.empty_tadpole", 1.0, Fixed(1.0), Neutral;
    BottleFill => "item.bottle.fill", 1.0, Fixed(1.0), Neutral;
    BottleEmpty => "item.bottle.empty", 1.0, Fixed(1.0), Blocks;
    // `BeehiveBlock.useItemOn` with shears.
    BeehiveShear => "block.beehive.shear", 1.0, Fixed(1.0), Blocks;
    // Items in hand.
    ItemBreak => "entity.item.break", 0.8, Uniform(0.8, 1.2), Players;
    SpyglassUse => "item.spyglass.use", 1.0, Fixed(1.0), Players;
    SpyglassStopUsing => "item.spyglass.stop_using", 1.0, Fixed(1.0), Players;
    ChorusFruitTeleport => "item.chorus_fruit.teleport", 1.0, Fixed(1.0), Players;
    PlayerTeleport => "entity.player.teleport", 1.0, Fixed(1.0), Players;
    SnowballThrow => "entity.snowball.throw", 0.5, Throw, Neutral;
    EggThrow => "entity.egg.throw", 0.5, Throw, Players;
    EnderPearlThrow => "entity.ender_pearl.throw", 0.5, Throw, Neutral;
    SplashPotionThrow => "entity.splash_potion.throw", 0.5, Throw, Players;
    LingeringPotionThrow => "entity.lingering_potion.throw", 0.5, Throw, Neutral;
    ExperienceBottleThrow => "entity.experience_bottle.throw", 0.5, Throw, Neutral;
    FishingBobberThrow => "entity.fishing_bobber.throw", 0.5, Throw, Neutral;
    EnderEyeLaunch => "entity.ender_eye.launch", 1.0, Uniform(0.33, 0.5), Neutral;
    SweetBerryBushPickBerries => "block.sweet_berry_bush.pick_berries", 1.0, Uniform(0.8, 1.2), Blocks;
    CaveVinesPickBerries => "block.cave_vines.pick_berries", 1.0, Uniform(0.8, 1.2), Blocks;
    AxeStrip => "item.axe.strip", 1.0, Fixed(1.0), Blocks;
    HoeTill => "item.hoe.till", 1.0, Fixed(1.0), Blocks;
    LodestoneCompassLock => "item.lodestone_compass.lock", 1.0, Fixed(1.0), Players;
    PumpkinCarve => "block.pumpkin.carve", 1.0, Fixed(1.0), Blocks;
    TntPrimed => "entity.tnt.primed", 1.0, Fixed(1.0), Blocks;
    FlintAndSteelUse => "item.flintandsteel.use", 1.0, Uniform(0.8, 1.2), Blocks;
    FireChargeUse => "item.firecharge.use", 1.0, Triangle(1.0, 0.2), Blocks;
    // `DecoratedPotBlock.useItemOn`: `0.7 + 0.5 × pitchBend`, the share of a
    // full stack the pot then holds (the caller passes it).
    DecoratedPotInsert => "block.decorated_pot.insert", 1.0, Uniform(0.7, 1.2), Blocks;
    // `Consumable.emitParticlesAndSounds`: eating at 0.5 or 1 and
    // `triangle(1, 0.2)`, drinking at 0.5 and 0.9 to 1;
    // `FoodProperties.onConsume`'s burp.
    GenericEat => "entity.generic.eat", 1.0, Triangle(1.0, 0.2), Players;
    GenericDrink => "entity.generic.drink", 0.5, Uniform(0.9, 1.0), Players;
    PlayerBurp => "entity.player.burp", 0.5, Uniform(0.9, 1.0), Players;
    // Mobs.
    ShulkerOpen => "entity.shulker.open", 1.0, Fixed(1.0), Hostile;
    ShulkerClose => "entity.shulker.close", 1.0, Fixed(1.0), Hostile;
    ShulkerShoot => "entity.shulker.shoot", 2.0, Triangle(1.0, 0.2), Hostile;
    ShulkerTeleport => "entity.shulker.teleport", 1.0, Fixed(1.0), Hostile;
    ShulkerBulletHit => "entity.shulker_bullet.hit", 1.0, Fixed(1.0), Hostile;
    ShulkerBulletHurt => "entity.shulker_bullet.hurt", 1.0, Fixed(1.0), Hostile;
    FrogTongue => "entity.frog.tongue", 2.0, Fixed(1.0), Neutral;
    FrogEat => "entity.frog.eat", 2.0, Fixed(1.0), Neutral;
    FrogLongJump => "entity.frog.long_jump", 1.0, Fixed(1.0), Neutral;
    FrogLaySpawn => "entity.frog.lay_spawn", 1.0, Fixed(1.0), Blocks;
    FrogspawnHatch => "block.frogspawn.hatch", 1.0, Fixed(1.0), Blocks;
    TadpoleGrowUp => "entity.tadpole.grow_up", 0.15, Fixed(1.0), Neutral;
    WanderingTraderDisappeared => "entity.wandering_trader.disappeared", 1.0, Uniform(0.9, 1.1), Neutral;
    WanderingTraderReappeared => "entity.wandering_trader.reappeared", 1.0, Uniform(0.9, 1.1), Neutral;
    PandaEat => "entity.panda.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    // v1.0 second gap round R8c: `ClientPacketListener`'s
    // `GUARDIAN_ELDER_EFFECT` with a sound (a non-silent elder): 1, 1, at
    // the cursed player, in `HOSTILE`.
    ElderGuardianCurse => "entity.elder_guardian.curse", 1.0, Fixed(1.0), Hostile;
    SkeletonShoot => "entity.skeleton.shoot", 1.0, Shot, Hostile;
    // `AbstractArrow.onHitEntity`/`onHitBlock`: `ARROW_HIT`, 1,
    // `1.2 / (r × 0.2 + 0.9)`, the arrow's `NEUTRAL`.
    ArrowHit => "entity.arrow.hit", 1.0, Ratio(1.2, 0.2, 0.9), Neutral;
    // `ClientPacketListener` (entity event 35).
    TotemUse => "item.totem.use", 1.0, Fixed(1.0), Players;
    // Workstations (`StonecutterMenu`, `LoomMenu`, `CartographyTableMenu`
    // and level events 1029, 1030, 1044).
    StonecutterTakeResult => "ui.stonecutter.take_result", 1.0, Fixed(1.0), Blocks;
    LoomTakeResult => "ui.loom.take_result", 1.0, Fixed(1.0), Blocks;
    CartographyTableTakeResult => "ui.cartography_table.take_result", 1.0, Fixed(1.0), Blocks;
    SmithingTableUse => "block.smithing_table.use", 1.0, Uniform(0.9, 1.0), Blocks;
    AnvilUse => "block.anvil.use", 1.0, Uniform(0.9, 1.0), Blocks;
    AnvilDestroy => "block.anvil.destroy", 1.0, Uniform(0.9, 1.0), Blocks;
    // `LecternBlock.placeBook`; level events 1043, 1033, 1034, 1035, 1505.
    BookPut => "item.book.put", 1.0, Fixed(1.0), Blocks;
    BookPageTurn => "item.book.page_turn", 1.0, Uniform(0.9, 1.0), Blocks;
    ChorusFlowerGrow => "block.chorus_flower.grow", 1.0, Fixed(1.0), Blocks;
    ChorusFlowerDeath => "block.chorus_flower.death", 1.0, Fixed(1.0), Blocks;
    BrewingStandBrew => "block.brewing_stand.brew", 1.0, Fixed(1.0), Blocks;
    BoneMealUse => "item.bone_meal.use", 1.0, Fixed(1.0), Blocks;
    // `EnchantmentMenu.clickMenuButton`: 1, `0.9 + r × 0.1`.
    EnchantmentTableUse => "block.enchantment_table.use", 1.0, Uniform(0.9, 1.0), Blocks;
    // `BlockSetType` doors, trapdoors and gates (`DoorBlock`, `TrapDoorBlock`,
    // `FenceGateBlock`: 1, `0.9 + r × 0.1`); the oak set's door is the
    // game's own door sound, copper's are R4's.
    WoodenTrapdoorOpen => "block.wooden_trapdoor.open", 1.0, Uniform(0.9, 1.0), Blocks;
    WoodenTrapdoorClose => "block.wooden_trapdoor.close", 1.0, Uniform(0.9, 1.0), Blocks;
    FenceGateOpen => "block.fence_gate.open", 1.0, Uniform(0.9, 1.0), Blocks;
    FenceGateClose => "block.fence_gate.close", 1.0, Uniform(0.9, 1.0), Blocks;
    IronDoorOpen => "block.iron_door.open", 1.0, Uniform(0.9, 1.0), Blocks;
    IronDoorClose => "block.iron_door.close", 1.0, Uniform(0.9, 1.0), Blocks;
    IronTrapdoorOpen => "block.iron_trapdoor.open", 1.0, Uniform(0.9, 1.0), Blocks;
    IronTrapdoorClose => "block.iron_trapdoor.close", 1.0, Uniform(0.9, 1.0), Blocks;
    CherryDoorOpen => "block.cherry_wood_door.open", 1.0, Uniform(0.9, 1.0), Blocks;
    CherryDoorClose => "block.cherry_wood_door.close", 1.0, Uniform(0.9, 1.0), Blocks;
    CherryTrapdoorOpen => "block.cherry_wood_trapdoor.open", 1.0, Uniform(0.9, 1.0), Blocks;
    CherryTrapdoorClose => "block.cherry_wood_trapdoor.close", 1.0, Uniform(0.9, 1.0), Blocks;
    CherryFenceGateOpen => "block.cherry_wood_fence_gate.open", 1.0, Uniform(0.9, 1.0), Blocks;
    CherryFenceGateClose => "block.cherry_wood_fence_gate.close", 1.0, Uniform(0.9, 1.0), Blocks;
    BambooDoorOpen => "block.bamboo_wood_door.open", 1.0, Uniform(0.9, 1.0), Blocks;
    BambooDoorClose => "block.bamboo_wood_door.close", 1.0, Uniform(0.9, 1.0), Blocks;
    BambooTrapdoorOpen => "block.bamboo_wood_trapdoor.open", 1.0, Uniform(0.9, 1.0), Blocks;
    BambooTrapdoorClose => "block.bamboo_wood_trapdoor.close", 1.0, Uniform(0.9, 1.0), Blocks;
    BambooFenceGateOpen => "block.bamboo_wood_fence_gate.open", 1.0, Uniform(0.9, 1.0), Blocks;
    BambooFenceGateClose => "block.bamboo_wood_fence_gate.close", 1.0, Uniform(0.9, 1.0), Blocks;
    NetherDoorOpen => "block.nether_wood_door.open", 1.0, Uniform(0.9, 1.0), Blocks;
    NetherDoorClose => "block.nether_wood_door.close", 1.0, Uniform(0.9, 1.0), Blocks;
    NetherTrapdoorOpen => "block.nether_wood_trapdoor.open", 1.0, Uniform(0.9, 1.0), Blocks;
    NetherTrapdoorClose => "block.nether_wood_trapdoor.close", 1.0, Uniform(0.9, 1.0), Blocks;
    NetherFenceGateOpen => "block.nether_wood_fence_gate.open", 1.0, Uniform(0.9, 1.0), Blocks;
    NetherFenceGateClose => "block.nether_wood_fence_gate.close", 1.0, Uniform(0.9, 1.0), Blocks;
    // `Player.getHurtSound` by damage type.
    PlayerHurtDrown => "entity.player.hurt_drown", 1.0, Fixed(1.0), Players;
    PlayerHurtOnFire => "entity.player.hurt_on_fire", 1.0, Fixed(1.0), Players;
    PlayerHurtFreeze => "entity.player.hurt_freeze", 1.0, Fixed(1.0), Players;
    PlayerHurtSweetBerryBush => "entity.player.hurt_sweet_berry_bush", 1.0, Fixed(1.0), Players;
    // Blocks' `animateTick` sounds (the caller rolls the volume and pitch
    // where Java's vary): `AmbientDesertBlockSoundsPlayer`,
    // `FireflyBushBlock`, `AmbientLeavesBlockSoundPlayer`, the furnaces,
    // campfires, fire and the fluids.
    SandIdle => "block.sand.idle", 1.0, Fixed(1.0), Ambient;
    DeadBushIdle => "block.deadbush.idle", 1.0, Fixed(1.0), Ambient;
    DryGrassAmbient => "block.dry_grass.ambient", 1.0, Fixed(1.0), Ambient;
    FireflyBushIdle => "block.firefly_bush.idle", 1.0, Fixed(1.0), Ambient;
    PoplarLeavesAmbient => "block.poplar_leaves.ambient", 1.0, Fixed(1.0), Ambient;
    FurnaceFireCrackle => "block.furnace.fire_crackle", 1.0, Fixed(1.0), Blocks;
    BlastFurnaceFireCrackle => "block.blastfurnace.fire_crackle", 1.0, Fixed(1.0), Blocks;
    SmokerSmoke => "block.smoker.smoke", 1.0, Fixed(1.0), Blocks;
    CampfireCrackle => "block.campfire.crackle", 1.5, Uniform(0.6, 1.3), Blocks;
    FireAmbient => "block.fire.ambient", 2.0, Uniform(0.3, 1.0), Blocks;
    LavaPop => "block.lava.pop", 0.4, Uniform(0.9, 1.05), Ambient;
    LavaAmbient => "block.lava.ambient", 0.4, Uniform(0.9, 1.05), Ambient;
    WaterAmbient => "block.water.ambient", 1.0, Uniform(0.5, 1.5), Ambient;
    // The `CROP`, `HARD_CROP` and `NETHER_WART` sound types' place event
    // (outside `block.*`), played with the block's place volume and pitch.
    CropPlant => "item.crop.plant", 1.0, Fixed(0.8), Blocks;
    // The cracked decorated pot's break (`SoundType.DECORATED_POT_CRACKED`).
    DecoratedPotShatter => "block.decorated_pot.shatter", 1.0, Fixed(0.8), Blocks;
    // The player's own movement: `causeFallDamage`'s small fall (the big one
    // is the game's landing sound), `doWaterSplashEffect`'s fast splash and
    // the amethyst chime of `playAmethystStepSound` (rolled by the caller).
    PlayerSmallFall => "entity.player.small_fall", 1.0, Fixed(1.0), Players;
    PlayerSplashHighSpeed => "entity.player.splash.high_speed", 1.0, Triangle(1.0, 0.4), Players;
    AmethystChime => "block.amethyst_block.chime", 1.3, Uniform(0.5, 1.7), Players;
    NetherWartPlant => "item.nether_wart.plant", 1.0, Fixed(0.8), Blocks;
    // R16b: wolves' and cats' sound sets (`WolfSoundVariant`, `CatSoundVariant`):
    // every call at `getSoundVolume` (a wolf's 0.4, a cat's 1) and
    // `getVoicePitch` (a baby's 1.5 ± 0.2), the shake at the wolf's volume
    // and 1 ± 0.2 (`Wolf.tick`), a cat's begging and eating at 1 and 1.
    WolfGrowl => "entity.wolf.growl", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfPant => "entity.wolf.pant", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfWhine => "entity.wolf.whine", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfShake => "entity.wolf.shake", 0.4, Triangle(1.0, 0.2), Neutral;
    BabyWolfGrowl => "entity.baby_wolf.growl", 0.4, Triangle(1.5, 0.2), Neutral;
    BabyWolfPant => "entity.baby_wolf.pant", 0.4, Triangle(1.5, 0.2), Neutral;
    BabyWolfWhine => "entity.baby_wolf.whine", 0.4, Triangle(1.5, 0.2), Neutral;
    WolfPuglinAmbient => "entity.wolf_puglin.ambient", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfPuglinHurt => "entity.wolf_puglin.hurt", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfPuglinDeath => "entity.wolf_puglin.death", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfPuglinGrowl => "entity.wolf_puglin.growl", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfPuglinPant => "entity.wolf_puglin.pant", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfPuglinWhine => "entity.wolf_puglin.whine", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfSadAmbient => "entity.wolf_sad.ambient", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfSadHurt => "entity.wolf_sad.hurt", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfSadDeath => "entity.wolf_sad.death", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfSadGrowl => "entity.wolf_sad.growl", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfSadPant => "entity.wolf_sad.pant", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfSadWhine => "entity.wolf_sad.whine", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfAngryAmbient => "entity.wolf_angry.ambient", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfAngryHurt => "entity.wolf_angry.hurt", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfAngryDeath => "entity.wolf_angry.death", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfAngryGrowl => "entity.wolf_angry.growl", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfAngryPant => "entity.wolf_angry.pant", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfAngryWhine => "entity.wolf_angry.whine", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfGrumpyAmbient => "entity.wolf_grumpy.ambient", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfGrumpyHurt => "entity.wolf_grumpy.hurt", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfGrumpyDeath => "entity.wolf_grumpy.death", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfGrumpyGrowl => "entity.wolf_grumpy.growl", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfGrumpyPant => "entity.wolf_grumpy.pant", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfGrumpyWhine => "entity.wolf_grumpy.whine", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfBigAmbient => "entity.wolf_big.ambient", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfBigHurt => "entity.wolf_big.hurt", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfBigDeath => "entity.wolf_big.death", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfBigGrowl => "entity.wolf_big.growl", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfBigPant => "entity.wolf_big.pant", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfBigWhine => "entity.wolf_big.whine", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfCuteAmbient => "entity.wolf_cute.ambient", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfCuteHurt => "entity.wolf_cute.hurt", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfCuteDeath => "entity.wolf_cute.death", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfCuteGrowl => "entity.wolf_cute.growl", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfCutePant => "entity.wolf_cute.pant", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfCuteWhine => "entity.wolf_cute.whine", 0.4, Triangle(1.0, 0.2), Neutral;
    CatStrayAmbient => "entity.cat.stray_ambient", 1.0, Triangle(1.0, 0.2), Neutral;
    CatPurr => "entity.cat.purr", 1.0, Triangle(1.0, 0.2), Neutral;
    CatPurreow => "entity.cat.purreow", 1.0, Triangle(1.0, 0.2), Neutral;
    CatHiss => "entity.cat.hiss", 1.0, Triangle(1.0, 0.2), Neutral;
    CatBegForFood => "entity.cat.beg_for_food", 1.0, Fixed(1.0), Neutral;
    CatEat => "entity.cat.eat", 1.0, Fixed(1.0), Neutral;
    CatRoyalAmbient => "entity.cat_royal.ambient", 1.0, Triangle(1.0, 0.2), Neutral;
    CatRoyalHurt => "entity.cat_royal.hurt", 1.0, Triangle(1.0, 0.2), Neutral;
    CatRoyalDeath => "entity.cat_royal.death", 1.0, Triangle(1.0, 0.2), Neutral;
    CatRoyalStrayAmbient => "entity.cat_royal.stray_ambient", 1.0, Triangle(1.0, 0.2), Neutral;
    CatRoyalPurr => "entity.cat_royal.purr", 1.0, Triangle(1.0, 0.2), Neutral;
    CatRoyalPurreow => "entity.cat_royal.purreow", 1.0, Triangle(1.0, 0.2), Neutral;
    CatRoyalHiss => "entity.cat_royal.hiss", 1.0, Triangle(1.0, 0.2), Neutral;
    CatRoyalBegForFood => "entity.cat_royal.beg_for_food", 1.0, Fixed(1.0), Neutral;
    CatRoyalEat => "entity.cat_royal.eat", 1.0, Fixed(1.0), Neutral;
    BabyCatStrayAmbient => "entity.baby_cat.stray_ambient", 1.0, Triangle(1.5, 0.2), Neutral;
    BabyCatPurr => "entity.baby_cat.purr", 1.0, Triangle(1.5, 0.2), Neutral;
    BabyCatPurreow => "entity.baby_cat.purreow", 1.0, Triangle(1.5, 0.2), Neutral;
    BabyCatHiss => "entity.baby_cat.hiss", 1.0, Triangle(1.5, 0.2), Neutral;
    BabyCatBegForFood => "entity.baby_cat.beg_for_food", 1.0, Fixed(1.0), Neutral;
    BabyCatEat => "entity.baby_cat.eat", 1.0, Fixed(1.0), Neutral;
    // R16b: `Pufferfish.tick`'s puffing (`makeSound`: volume 1, the voice
    // pitch) and its sting (`touch`, at the fish; on a player the client's
    // `PUFFER_FISH_STING` game event, at the player).
    PufferFishBlowUp => "entity.puffer_fish.blow_up", 1.0, Triangle(1.0, 0.2), Neutral;
    PufferFishBlowOut => "entity.puffer_fish.blow_out", 1.0, Triangle(1.0, 0.2), Neutral;
    PufferFishSting => "entity.puffer_fish.sting", 1.0, Fixed(1.0), Neutral;
    // R16b: animated blocks and block entities. `BeehiveBlockEntity`
    // (`addOccupant`, `releaseOccupant`, `serverTick`'s work one tick in
    // 200) and the honey drop's landing (`HoneyFallAndLandParticle`, 0.3 to
    // 1); `BubbleColumnBlock.animateTick` (0.2 to 0.4, 0.9 to 1.05) and
    // `BubbleColumnAmbientSoundHandler` (entering one, at the player);
    // `EyeblossomBlock` (random tick: long; scheduled: short; `animateTick`'s
    // idle on pale moss); `TrialSpawner.tickClient` and `VaultBlockEntity`'s
    // client tick (2%, 0.75 to 1, 0.5 to 1.5); `DriedGhastBlock`;
    // `CreakingHeartBlock.animateTick` and `CreakingHeartBlockEntity`.
    BeehiveEnter => "block.beehive.enter", 1.0, Fixed(1.0), Blocks;
    BeehiveExit => "block.beehive.exit", 1.0, Fixed(1.0), Blocks;
    BeehiveWork => "block.beehive.work", 1.0, Fixed(1.0), Blocks;
    BeehiveDrip => "block.beehive.drip", 1.0, Fixed(1.0), Blocks;
    BubbleColumnUpwardsAmbient => "block.bubble_column.upwards_ambient", 0.4, Uniform(0.9, 1.05), Blocks;
    BubbleColumnWhirlpoolAmbient => "block.bubble_column.whirlpool_ambient", 0.4, Uniform(0.9, 1.05), Blocks;
    BubbleColumnUpwardsInside => "block.bubble_column.upwards_inside", 1.0, Fixed(1.0), Players;
    BubbleColumnWhirlpoolInside => "block.bubble_column.whirlpool_inside", 1.0, Fixed(1.0), Players;
    EyeblossomOpen => "block.eyeblossom.open", 1.0, Fixed(1.0), Blocks;
    EyeblossomClose => "block.eyeblossom.close", 1.0, Fixed(1.0), Blocks;
    EyeblossomOpenLong => "block.eyeblossom.open_long", 1.0, Fixed(1.0), Blocks;
    EyeblossomCloseLong => "block.eyeblossom.close_long", 1.0, Fixed(1.0), Blocks;
    EyeblossomIdle => "block.eyeblossom.idle", 1.0, Fixed(1.0), Ambient;
    TrialSpawnerAmbient => "block.trial_spawner.ambient", 1.0, Uniform(0.5, 1.5), Blocks;
    TrialSpawnerAmbientOminous => "block.trial_spawner.ambient_ominous", 1.0, Uniform(0.5, 1.5), Blocks;
    VaultAmbient => "block.vault.ambient", 1.0, Uniform(0.5, 1.5), Blocks;
    DriedGhastAmbient => "block.dried_ghast.ambient", 1.0, Fixed(1.0), Blocks;
    DriedGhastAmbientWater => "block.dried_ghast.ambient_water", 1.0, Fixed(1.0), Blocks;
    DriedGhastPlaceInWater => "block.dried_ghast.place_in_water", 1.0, Fixed(1.0), Blocks;
    DriedGhastTransition => "block.dried_ghast.transition", 1.0, Fixed(1.0), Blocks;
    GhastlingSpawn => "entity.ghastling.spawn", 1.0, Fixed(1.0), Blocks;
    // R16b: `HappyGhast`'s baby calls (`getAmbientSound`, `getHurtSound`,
    // `getDeathSound`; `getSoundVolume` 1 for a ghastling, `getVoicePitch` 1).
    GhastlingAmbient => "entity.ghastling.ambient", 1.0, Fixed(1.0), Neutral;
    GhastlingHurt => "entity.ghastling.hurt", 1.0, Fixed(1.0), Neutral;
    GhastlingDeath => "entity.ghastling.death", 1.0, Fixed(1.0), Neutral;
    // R16b: `Parrot.imitateNearbyMobs` (volume 0.7) and `getAmbient`'s
    // rare imitation, at the parrot's `getPitch`, in `NEUTRAL`.
    ParrotImitateBlaze => "entity.parrot.imitate.blaze", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateBogged => "entity.parrot.imitate.bogged", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateBreeze => "entity.parrot.imitate.breeze", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateCamelHusk => "entity.parrot.imitate.camel_husk", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateCreaking => "entity.parrot.imitate.creaking", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateCreeper => "entity.parrot.imitate.creeper", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateDrowned => "entity.parrot.imitate.drowned", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateElderGuardian => "entity.parrot.imitate.elder_guardian", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateEnderDragon => "entity.parrot.imitate.ender_dragon", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateEndermite => "entity.parrot.imitate.endermite", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateEvoker => "entity.parrot.imitate.evoker", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateGhast => "entity.parrot.imitate.ghast", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateGuardian => "entity.parrot.imitate.guardian", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateHoglin => "entity.parrot.imitate.hoglin", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateHusk => "entity.parrot.imitate.husk", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateIllusioner => "entity.parrot.imitate.illusioner", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateMagmaCube => "entity.parrot.imitate.magma_cube", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateParched => "entity.parrot.imitate.parched", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitatePhantom => "entity.parrot.imitate.phantom", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitatePiglin => "entity.parrot.imitate.piglin", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitatePiglinBrute => "entity.parrot.imitate.piglin_brute", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitatePillager => "entity.parrot.imitate.pillager", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateRavager => "entity.parrot.imitate.ravager", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateShulker => "entity.parrot.imitate.shulker", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateSilverfish => "entity.parrot.imitate.silverfish", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateSkeleton => "entity.parrot.imitate.skeleton", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateSlime => "entity.parrot.imitate.slime", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateSpider => "entity.parrot.imitate.spider", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateStray => "entity.parrot.imitate.stray", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateVex => "entity.parrot.imitate.vex", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateVindicator => "entity.parrot.imitate.vindicator", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateWarden => "entity.parrot.imitate.warden", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateWitch => "entity.parrot.imitate.witch", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateWither => "entity.parrot.imitate.wither", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateWitherSkeleton => "entity.parrot.imitate.wither_skeleton", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateZoglin => "entity.parrot.imitate.zoglin", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateZombie => "entity.parrot.imitate.zombie", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateZombieHorse => "entity.parrot.imitate.zombie_horse", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateZombieNautilus => "entity.parrot.imitate.zombie_nautilus", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotImitateZombieVillager => "entity.parrot.imitate.zombie_villager", 0.7, Triangle(1.0, 0.2), Neutral;
    ParrotEat => "entity.parrot.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    // R16b: milking (`AbstractCow.mobInteract`: at the player; `MushroomCow`'s
    // stew, plain or suspicious, at the mooshroom), a brown mooshroom fed a
    // flower (2, 1), and `Bucketable.bucketMobPickup` (at the creature).
    CowMilk => "entity.cow.milk", 1.0, Fixed(1.0), Players;
    MooshroomMilk => "entity.mooshroom.milk", 1.0, Fixed(1.0), Neutral;
    MooshroomSuspiciousMilk => "entity.mooshroom.suspicious_milk", 1.0, Fixed(1.0), Neutral;
    MooshroomEat => "entity.mooshroom.eat", 2.0, Fixed(1.0), Neutral;
    BucketFillFish => "item.bucket.fill_fish", 1.0, Fixed(1.0), Neutral;
    BucketFillAxolotl => "item.bucket.fill_axolotl", 1.0, Fixed(1.0), Neutral;
    BucketFillTadpole => "item.bucket.fill_tadpole", 1.0, Fixed(1.0), Neutral;
    // R16b: `ShovelItem.useOn`'s path (`BlockTransformers`), 1, 1.
    ShovelFlatten => "item.shovel.flatten", 1.0, Fixed(1.0), Blocks;
    ChickenEgg => "entity.chicken.egg", 1.0, Triangle(1.0, 0.2), Neutral;
    // R16b: `Player.getDeathSound` (the lethal hit's, at the voice pitch)
    // and the angry enderman's call (`Enderman.getAmbientSound` while
    // `isCreepy`).
    PlayerDeath => "entity.player.death", 1.0, Triangle(1.0, 0.2), Players;
    // R16b: fishing (`FishingHook.catchingFish`; `FishingRodItem.use`:
    // `0.4 / (r × 0.4 + 0.8)`).
    FishingBobberSplash => "entity.fishing_bobber.splash", 0.25, Triangle(1.0, 0.4), Neutral;
    // R16b: level events 2002 and 2007 (`SPLASH_POTION_BREAK`, 1, 0.9 to 1).
    SplashPotionBreak => "entity.splash_potion.break", 1.0, Uniform(0.9, 1.0), Neutral;
    // R16b: the calls Java picks by the mob's state (`getAmbientSound`,
    // `getHurtSound`, `getDeathSound`, `PiglinAi`/`HoglinAi`'s
    // `getSoundForCurrentActivity`): in water or out of it, in the air,
    // a screaming goat, angry, retreating, admiring or celebrating; at
    // the voice pitch (the caller adds a baby's half).
    DolphinAmbientWater => "entity.dolphin.ambient_water", 1.0, Triangle(1.0, 0.2), Neutral;
    DrownedAmbientWater => "entity.drowned.ambient_water", 1.0, Triangle(1.0, 0.2), Hostile;
    GuardianAmbientLand => "entity.guardian.ambient_land", 1.0, Triangle(1.0, 0.2), Hostile;
    ElderGuardianAmbientLand => "entity.elder_guardian.ambient_land", 1.0, Triangle(1.0, 0.2), Hostile;
    AxolotlIdleAir => "entity.axolotl.idle_air", 1.0, Triangle(1.0, 0.2), Neutral;
    BreezeIdleAir => "entity.breeze.idle_air", 1.0, Triangle(1.0, 0.2), Hostile;
    GoatScreamingAmbient => "entity.goat.screaming.ambient", 1.0, Triangle(1.0, 0.2), Neutral;
    GoatScreamingHurt => "entity.goat.screaming.hurt", 1.0, Triangle(1.0, 0.2), Neutral;
    GoatScreamingDeath => "entity.goat.screaming.death", 1.0, Triangle(1.0, 0.2), Neutral;
    NautilusAmbientLand => "entity.nautilus.ambient_land", 1.0, Triangle(1.0, 0.2), Neutral;
    NautilusHurtLand => "entity.nautilus.hurt_land", 1.0, Triangle(1.0, 0.2), Neutral;
    NautilusDeathLand => "entity.nautilus.death_land", 1.0, Triangle(1.0, 0.2), Neutral;
    BabyNautilusAmbientLand => "entity.baby_nautilus.ambient_land", 1.0, Triangle(1.0, 0.2), Neutral;
    BabyNautilusHurtLand => "entity.baby_nautilus.hurt_land", 1.0, Triangle(1.0, 0.2), Neutral;
    BabyNautilusDeathLand => "entity.baby_nautilus.death_land", 1.0, Triangle(1.0, 0.2), Neutral;
    ZombieNautilusAmbientLand => "entity.zombie_nautilus.ambient_land", 1.0, Triangle(1.0, 0.2), Hostile;
    ZombieNautilusHurtLand => "entity.zombie_nautilus.hurt_land", 1.0, Triangle(1.0, 0.2), Hostile;
    ZombieNautilusDeathLand => "entity.zombie_nautilus.death_land", 1.0, Triangle(1.0, 0.2), Hostile;
    ZoglinAngry => "entity.zoglin.angry", 1.0, Triangle(1.0, 0.2), Hostile;
    ZombifiedPiglinAngry => "entity.zombified_piglin.angry", 1.0, Triangle(1.0, 0.2), Hostile;
    PiglinAngry => "entity.piglin.angry", 1.0, Triangle(1.0, 0.2), Hostile;
    PiglinRetreat => "entity.piglin.retreat", 1.0, Triangle(1.0, 0.2), Hostile;
    PiglinAdmiringItem => "entity.piglin.admiring_item", 1.0, Triangle(1.0, 0.2), Hostile;
    PiglinCelebrate => "entity.piglin.celebrate", 1.0, Triangle(1.0, 0.2), Hostile;
    PiglinBruteAngry => "entity.piglin_brute.angry", 1.0, Triangle(1.0, 0.2), Hostile;
    HoglinAngry => "entity.hoglin.angry", 1.0, Triangle(1.0, 0.2), Hostile;
    HoglinRetreat => "entity.hoglin.retreat", 1.0, Triangle(1.0, 0.2), Hostile;
    // R16b: the armadillo's own (`Armadillo`, `ArmadilloAi`), where its call
    // stood in: brushed, shedding (`1 ± 0.2`), rolling up and out (the voice
    // pitch), landing rolled, starting to unroll, peeking, and the hurt it
    // takes rolled up.
    ArmadilloBrush => "entity.armadillo.brush", 1.0, Fixed(1.0), Neutral;
    // R16b: `AbstractHorse.handleEating`'s `getEatingSound` and
    // `AbstractChestedHorse.playChestEquipsSound` (1, `1 ± 0.2`).
    HorseEat => "entity.horse.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    BabyHorseEat => "entity.baby_horse.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    DonkeyEat => "entity.donkey.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    MuleEat => "entity.mule.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    ZombieHorseEat => "entity.zombie_horse.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    LlamaEat => "entity.llama.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    CamelEat => "entity.camel.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    CamelHuskEat => "entity.camel_husk.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    DonkeyChest => "entity.donkey.chest", 1.0, Triangle(1.0, 0.2), Neutral;
    MuleChest => "entity.mule.chest", 1.0, Triangle(1.0, 0.2), Neutral;
    LlamaChest => "entity.llama.chest", 1.0, Triangle(1.0, 0.2), Neutral;
    // R16b: `Rabbit.startJumping`: `((r - r) × 0.2 + 1) × 0.8`.
    RabbitJump => "entity.rabbit.jump", 1.0, Triangle(0.8, 0.16), Neutral;
    ArmadilloScuteDrop => "entity.armadillo.scute_drop", 1.0, Triangle(1.0, 0.2), Neutral;
    ArmadilloRoll => "entity.armadillo.roll", 1.0, Triangle(1.0, 0.2), Neutral;
    ArmadilloUnrollFinish => "entity.armadillo.unroll_finish", 1.0, Triangle(1.0, 0.2), Neutral;
    ArmadilloUnrollStart => "entity.armadillo.unroll_start", 1.0, Fixed(1.0), Neutral;
    ArmadilloLand => "entity.armadillo.land", 1.0, Fixed(1.0), Neutral;
    ArmadilloPeek => "entity.armadillo.peek", 1.0, Fixed(1.0), Neutral;
    ArmadilloHurtReduced => "entity.armadillo.hurt_reduced", 1.0, Triangle(1.0, 0.2), Neutral;
    FishingBobberRetrieve => "entity.fishing_bobber.retrieve", 1.0, Throw, Neutral;
    EndermanScream => "entity.enderman.scream", 1.0, Triangle(1.0, 0.2), Hostile;
    CreakingHeartIdle => "block.creaking_heart.idle", 1.0, Fixed(1.0), Blocks;
    CreakingHeartHurt => "block.creaking_heart.hurt", 1.0, Fixed(1.0), Blocks;
    CreakingHeartSpawn => "block.creaking_heart.spawn", 1.0, Fixed(1.0), Blocks;
    CreakingSpawn => "entity.creaking.spawn", 1.0, Triangle(1.0, 0.2), Hostile;
    // R16b: `playEatingSound` (`Animal.mobInteract`, `TamableAnimal.feed`):
    // `makeSound` (volume 1, the voice pitch; a baby's 1.5) for pigs (by
    // sound set), armadillos and nautiluses; the goat and sniffer at 1 and
    // 0.8 to 1.2.
    PigEat => "entity.pig.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    PigBigEat => "entity.pig_big.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    PigMiniEat => "entity.pig_mini.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    BabyPigEat => "entity.baby_pig.eat", 1.0, Triangle(1.5, 0.2), Neutral;
    GoatEat => "entity.goat.eat", 1.0, Uniform(0.8, 1.2), Neutral;
    GoatScreamingEat => "entity.goat.screaming.eat", 1.0, Uniform(0.8, 1.2), Neutral;
    SnifferEat => "entity.sniffer.eat", 1.0, Uniform(0.8, 1.2), Neutral;
    ArmadilloEat => "entity.armadillo.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    NautilusEat => "entity.nautilus.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    BabyNautilusEat => "entity.baby_nautilus.eat", 1.0, Triangle(1.5, 0.2), Neutral;
    ZombieNautilusEat => "entity.zombie_nautilus.eat", 1.0, Triangle(1.0, 0.2), Hostile;
    // R16b: wolf armor (`Wolf.getHurtSound` while it absorbs the hit,
    // `actuallyHurt`'s crack, the item's break sound from
    // `onEquippedItemBroken`, the repair, and shearing it off).
    WolfArmorDamage => "item.wolf_armor.damage", 0.4, Triangle(1.0, 0.2), Neutral;
    WolfArmorCrack => "item.wolf_armor.crack", 1.0, Fixed(1.0), Neutral;
    WolfArmorBreak => "item.wolf_armor.break", 0.8, Uniform(0.8, 1.2), Neutral;
    WolfArmorRepair => "item.wolf_armor.repair", 1.0, Fixed(1.0), Neutral;
    ArmorUnequipWolf => "item.armor.unequip_wolf", 1.0, Fixed(1.0), Neutral;
    // R16c: redstone parts. Buttons and pressure plates play their block
    // set's `BlockSetType` sounds (`ButtonBlock.playSound`,
    // `BasePressurePlateBlock.checkPressed`: `BLOCKS`, 1, 1); the lever
    // (`LeverBlock.playSound`: 0.3, 0.6 on, 0.5 off) and comparator
    // (`ComparatorBlock.useWithoutItem`: 0.3, 0.55 subtract, 0.5 compare)
    // pass their pitch with the sound.
    StoneButtonClickOn => "block.stone_button.click_on", 1.0, Fixed(1.0), Blocks;
    StoneButtonClickOff => "block.stone_button.click_off", 1.0, Fixed(1.0), Blocks;
    WoodenButtonClickOn => "block.wooden_button.click_on", 1.0, Fixed(1.0), Blocks;
    WoodenButtonClickOff => "block.wooden_button.click_off", 1.0, Fixed(1.0), Blocks;
    CherryWoodButtonClickOn => "block.cherry_wood_button.click_on", 1.0, Fixed(1.0), Blocks;
    CherryWoodButtonClickOff => "block.cherry_wood_button.click_off", 1.0, Fixed(1.0), Blocks;
    BambooWoodButtonClickOn => "block.bamboo_wood_button.click_on", 1.0, Fixed(1.0), Blocks;
    BambooWoodButtonClickOff => "block.bamboo_wood_button.click_off", 1.0, Fixed(1.0), Blocks;
    NetherWoodButtonClickOn => "block.nether_wood_button.click_on", 1.0, Fixed(1.0), Blocks;
    NetherWoodButtonClickOff => "block.nether_wood_button.click_off", 1.0, Fixed(1.0), Blocks;
    StonePressurePlateClickOn => "block.stone_pressure_plate.click_on", 1.0, Fixed(1.0), Blocks;
    StonePressurePlateClickOff => "block.stone_pressure_plate.click_off", 1.0, Fixed(1.0), Blocks;
    WoodenPressurePlateClickOn => "block.wooden_pressure_plate.click_on", 1.0, Fixed(1.0), Blocks;
    WoodenPressurePlateClickOff => "block.wooden_pressure_plate.click_off", 1.0, Fixed(1.0), Blocks;
    MetalPressurePlateClickOn => "block.metal_pressure_plate.click_on", 1.0, Fixed(1.0), Blocks;
    MetalPressurePlateClickOff => "block.metal_pressure_plate.click_off", 1.0, Fixed(1.0), Blocks;
    CherryWoodPressurePlateClickOn => "block.cherry_wood_pressure_plate.click_on", 1.0, Fixed(1.0), Blocks;
    CherryWoodPressurePlateClickOff => "block.cherry_wood_pressure_plate.click_off", 1.0, Fixed(1.0), Blocks;
    BambooWoodPressurePlateClickOn => "block.bamboo_wood_pressure_plate.click_on", 1.0, Fixed(1.0), Blocks;
    BambooWoodPressurePlateClickOff => "block.bamboo_wood_pressure_plate.click_off", 1.0, Fixed(1.0), Blocks;
    NetherWoodPressurePlateClickOn => "block.nether_wood_pressure_plate.click_on", 1.0, Fixed(1.0), Blocks;
    NetherWoodPressurePlateClickOff => "block.nether_wood_pressure_plate.click_off", 1.0, Fixed(1.0), Blocks;
    LeverClick => "block.lever.click", 0.3, Fixed(0.6), Blocks;
    ComparatorClick => "block.comparator.click", 0.3, Fixed(0.5), Blocks;
    // `PistonBaseBlock.triggerEvent`: 0.5, `0.6 + r × 0.25` out, `× 0.15` in.
    PistonExtend => "block.piston.extend", 0.5, Uniform(0.6, 0.85), Blocks;
    PistonContract => "block.piston.contract", 0.5, Uniform(0.6, 0.75), Blocks;
    // `TripWireHookBlock.emitState`'s `playSound`: 0.4 and fixed pitches;
    // the detach's `1.2 / (r × 0.2 + 0.9)`.
    TripwireClickOn => "block.tripwire.click_on", 0.4, Fixed(0.6), Blocks;
    TripwireClickOff => "block.tripwire.click_off", 0.4, Fixed(0.5), Blocks;
    TripwireAttach => "block.tripwire.attach", 0.4, Fixed(0.7), Blocks;
    TripwireDetach => "block.tripwire.detach", 0.4, Ratio(1.2, 0.2, 0.9), Blocks;
    // Level events 1000, 1001 and 1002 (`LevelEventHandler`).
    DispenserDispense => "block.dispenser.dispense", 1.0, Fixed(1.0), Blocks;
    DispenserFail => "block.dispenser.fail", 1.0, Fixed(1.2), Blocks;
    DispenserLaunch => "block.dispenser.launch", 1.0, Fixed(1.2), Blocks;
    // Level event 1502: 0.5, `2.6 + (r - r) × 0.8`.
    RedstoneTorchBurnout => "block.redstone_torch.burnout", 0.5, Triangle(2.6, 0.8), Blocks;
    // R16c: the dragon's `getAmbientSound` and `getHurtSound` at its
    // `getSoundVolume` of 5 and the voice pitch; its killing blow's
    // `getDeathSound`, which it leaves `LivingEntity`'s; its shot (level
    // event 1017) and the ghast's warning and shot (1015, 1016): 10,
    // `(r - r) × 0.2 + 1`.
    EnderDragonAmbient => "entity.ender_dragon.ambient", 5.0, Triangle(1.0, 0.2), Hostile;
    EnderDragonHurt => "entity.ender_dragon.hurt", 5.0, Triangle(1.0, 0.2), Hostile;
    GenericDeath => "entity.generic.death", 5.0, Triangle(1.0, 0.2), Hostile;
    EnderDragonShoot => "entity.ender_dragon.shoot", 10.0, Triangle(1.0, 0.2), Hostile;
    GhastWarn => "entity.ghast.warn", 10.0, Triangle(1.0, 0.2), Hostile;
    GhastShoot => "entity.ghast.shoot", 10.0, Triangle(1.0, 0.2), Hostile;
    // `IronGolem.doHurtTarget` and `hurtServer` (1, 1, `NEUTRAL`).
    IronGolemAttack => "entity.iron_golem.attack", 1.0, Fixed(1.0), Neutral;
    IronGolemDamage => "entity.iron_golem.damage", 1.0, Fixed(1.0), Neutral;
    // Conversions: level events 1026, 1027, 1040, 1041 and 1048 (2,
    // `(r - r) × 0.2 + 1`, `HOSTILE`); the cure's entity event 16 (`1 + r`,
    // `0.3 + r × 0.7`); the piglins' and hoglin's `makeSound`; a struck
    // mooshroom's `MOOSHROOM_CONVERT` (2, 1).
    ZombieInfect => "entity.zombie.infect", 2.0, Triangle(1.0, 0.2), Hostile;
    ZombieVillagerConverted => "entity.zombie_villager.converted", 2.0, Triangle(1.0, 0.2), Hostile;
    ZombieVillagerCure => "entity.zombie_villager.cure", 2.0, Uniform(0.3, 1.0), Hostile;
    ZombieConvertedToDrowned => "entity.zombie.converted_to_drowned", 2.0, Triangle(1.0, 0.2), Hostile;
    HuskConvertedToZombie => "entity.husk.converted_to_zombie", 2.0, Triangle(1.0, 0.2), Hostile;
    SkeletonConvertedToStray => "entity.skeleton.converted_to_stray", 2.0, Triangle(1.0, 0.2), Hostile;
    PiglinConvertedToZombified => "entity.piglin.converted_to_zombified", 1.0, Triangle(1.0, 0.2), Hostile;
    PiglinBruteConvertedToZombified => "entity.piglin_brute.converted_to_zombified", 1.0, Triangle(1.0, 0.2), Hostile;
    HoglinConvertedToZombified => "entity.hoglin.converted_to_zombified", 1.0, Triangle(1.0, 0.2), Hostile;
    MooshroomConvert => "entity.mooshroom.convert", 2.0, Fixed(1.0), Neutral;
    // `playSecondaryHurtSound`: thorns damage, at the mob (`HOSTILE`).
    ThornsHit => "enchant.thorns.hit", 1.0, Fixed(1.0), Hostile;
    // Turtle eggs (`TurtleEggBlock.decreaseEggs` and `randomTick`: 0.7,
    // `0.9 + r × 0.2`), the turtle laying (0.3) and a zombie at an egg
    // (`Zombie.playDestroyProgressSound`: 0.5, `HOSTILE`).
    TurtleEggBreak => "entity.turtle.egg_break", 0.7, Uniform(0.9, 1.1), Blocks;
    TurtleEggCrack => "entity.turtle.egg_crack", 0.7, Uniform(0.9, 1.1), Blocks;
    TurtleEggHatch => "entity.turtle.egg_hatch", 0.7, Uniform(0.9, 1.1), Blocks;
    TurtleLayEgg => "entity.turtle.lay_egg", 0.3, Uniform(0.9, 1.1), Blocks;
    ZombieDestroyEgg => "entity.zombie.destroy_egg", 0.5, Uniform(0.9, 1.1), Hostile;
    // Trading: `getTradeUpdatedSound` and the ambient call while trading
    // (`makeSound`: 1, the voice pitch); the wandering trader's drinks
    // (`getConsumeSound`: 0.5, `0.9 + r × 0.1`).
    VillagerYes => "entity.villager.yes", 1.0, Triangle(1.0, 0.2), Neutral;
    VillagerTrade => "entity.villager.trade", 1.0, Triangle(1.0, 0.2), Neutral;
    WanderingTraderYes => "entity.wandering_trader.yes", 1.0, Triangle(1.0, 0.2), Neutral;
    WanderingTraderNo => "entity.wandering_trader.no", 1.0, Triangle(1.0, 0.2), Neutral;
    WanderingTraderTrade => "entity.wandering_trader.trade", 1.0, Triangle(1.0, 0.2), Neutral;
    WanderingTraderDrinkPotion => "entity.wandering_trader.drink_potion", 0.5, Uniform(0.9, 1.0), Neutral;
    WanderingTraderDrinkMilk => "entity.wandering_trader.drink_milk", 0.5, Uniform(0.9, 1.0), Neutral;
    // The creaking's `makeSound` (1, the voice pitch): `activate`,
    // `deactivate`, freezing and unfreezing as `canMove` changes, its
    // attack, and the hurt it sways with while bound to its heart.
    CreakingActivate => "entity.creaking.activate", 1.0, Triangle(1.0, 0.2), Hostile;
    CreakingDeactivate => "entity.creaking.deactivate", 1.0, Triangle(1.0, 0.2), Hostile;
    CreakingFreeze => "entity.creaking.freeze", 1.0, Triangle(1.0, 0.2), Hostile;
    CreakingUnfreeze => "entity.creaking.unfreeze", 1.0, Triangle(1.0, 0.2), Hostile;
    CreakingAttack => "entity.creaking.attack", 1.0, Triangle(1.0, 0.2), Hostile;
    CreakingSway => "entity.creaking.sway", 1.0, Triangle(1.0, 0.2), Hostile;
    // Pandas (`Panda`: 1, 1, the calls at the voice pitch), bees (`Bee`:
    // the sting and pollinating at 1, 1; the angry loop as its call) and
    // the `playAttackSound`s of dolphins and axolotls; the dolphin's
    // eating, breaching and play (1, 1).
    PandaAggressiveAmbient => "entity.panda.aggressive_ambient", 1.0, Triangle(1.0, 0.2), Neutral;
    PandaWorriedAmbient => "entity.panda.worried_ambient", 1.0, Triangle(1.0, 0.2), Neutral;
    PandaCantBreed => "entity.panda.cant_breed", 1.0, Fixed(1.0), Neutral;
    PandaPreSneeze => "entity.panda.pre_sneeze", 1.0, Fixed(1.0), Neutral;
    PandaSneeze => "entity.panda.sneeze", 1.0, Fixed(1.0), Neutral;
    PandaBite => "entity.panda.bite", 1.0, Fixed(1.0), Neutral;
    BeeLoopAggressive => "entity.bee.loop_aggressive", 1.0, Triangle(1.0, 0.2), Neutral;
    BeePollinate => "entity.bee.pollinate", 1.0, Fixed(1.0), Neutral;
    BeeSting => "entity.bee.sting", 1.0, Fixed(1.0), Neutral;
    DolphinAttack => "entity.dolphin.attack", 1.0, Fixed(1.0), Neutral;
    DolphinEat => "entity.dolphin.eat", 1.0, Fixed(1.0), Neutral;
    DolphinJump => "entity.dolphin.jump", 1.0, Fixed(1.0), Neutral;
    DolphinPlay => "entity.dolphin.play", 1.0, Fixed(1.0), Neutral;
    AxolotlAttack => "entity.axolotl.attack", 1.0, Fixed(1.0), Neutral;
    // Hoglins' and zoglins' attacks, the polar bear's warning, the
    // ravager's and witch's celebrations (`makeSound`: 1, the voice
    // pitch); the illusioner's spell (1, 1); the witch drinking and
    // throwing (1, `0.8 + r × 0.4`).
    HoglinAttack => "entity.hoglin.attack", 1.0, Triangle(1.0, 0.2), Hostile;
    ZoglinAttack => "entity.zoglin.attack", 1.0, Triangle(1.0, 0.2), Hostile;
    PolarBearWarning => "entity.polar_bear.warning", 1.0, Triangle(1.0, 0.2), Neutral;
    RavagerCelebrate => "entity.ravager.celebrate", 1.0, Triangle(1.0, 0.2), Hostile;
    WitchCelebrate => "entity.witch.celebrate", 1.0, Triangle(1.0, 0.2), Hostile;
    IllusionerCastSpell => "entity.illusioner.cast_spell", 1.0, Fixed(1.0), Hostile;
    WitchDrink => "entity.witch.drink", 1.0, Uniform(0.8, 1.2), Hostile;
    WitchThrow => "entity.witch.throw", 1.0, Uniform(0.8, 1.2), Hostile;
    // The llama's spit (1, `1 ± 0.2`), the squids' ink (`makeSound`), the
    // strider fed (1, `1 ± 0.2`), tempted and panicking (`makeSound`).
    LlamaSpit => "entity.llama.spit", 1.0, Triangle(1.0, 0.2), Neutral;
    SquidSquirt => "entity.squid.squirt", 1.0, Triangle(1.0, 0.2), Neutral;
    GlowSquidSquirt => "entity.glow_squid.squirt", 1.0, Triangle(1.0, 0.2), Neutral;
    StriderEat => "entity.strider.eat", 1.0, Triangle(1.0, 0.2), Neutral;
    StriderHappy => "entity.strider.happy", 1.0, Triangle(1.0, 0.2), Neutral;
    StriderRetreat => "entity.strider.retreat", 1.0, Triangle(1.0, 0.2), Neutral;
    // Goats ramming (`RamTarget`: impact and horn 1, 1;
    // `PrepareRamNearestTarget`: 1, the voice pitch).
    GoatPrepareRam => "entity.goat.prepare_ram", 1.0, Triangle(1.0, 0.2), Neutral;
    GoatScreamingPrepareRam => "entity.goat.screaming.prepare_ram", 1.0, Triangle(1.0, 0.2), Neutral;
    GoatRamImpact => "entity.goat.ram_impact", 1.0, Fixed(1.0), Neutral;
    GoatScreamingRamImpact => "entity.goat.screaming.ram_impact", 1.0, Fixed(1.0), Neutral;
    GoatHornBreak => "entity.goat.horn_break", 1.0, Fixed(1.0), Neutral;
    // Phantoms (`Phantom`: the wing beat, `0.95 + r × 0.05` both; the
    // swoop at 10; the bite's level event 1039, 0.3, `0.9 + r × 0.1`).
    PhantomFlap => "entity.phantom.flap", 1.0, Uniform(0.95, 1.0), Hostile;
    PhantomSwoop => "entity.phantom.swoop", 10.0, Uniform(0.95, 1.05), Hostile;
    PhantomBite => "entity.phantom.bite", 0.3, Uniform(0.9, 1.0), Hostile;
    // Saddles and mount gear (`onEquipItem`'s `getEquipSound`, a llama
    // carpet's `Equippable` sound; shearing's `shearingSound`; the happy
    // ghast's harness and goggles; all 1, 1, in the animal's category).
    HorseSaddle => "entity.horse.saddle", 1.0, Fixed(1.0), Neutral;
    CamelSaddle => "entity.camel.saddle", 1.0, Fixed(1.0), Neutral;
    CamelHuskSaddle => "entity.camel_husk.saddle", 1.0, Fixed(1.0), Neutral;
    PigSaddle => "entity.pig.saddle", 1.0, Fixed(1.0), Neutral;
    NautilusSaddleEquip => "item.nautilus_saddle_equip", 1.0, Fixed(1.0), Neutral;
    NautilusSaddleUnderwaterEquip => "item.nautilus_saddle_underwater_equip", 1.0, Fixed(1.0), Neutral;
    LlamaSwag => "entity.llama.swag", 1.0, Fixed(1.0), Neutral;
    SaddleUnequip => "item.saddle.unequip", 1.0, Fixed(1.0), Neutral;
    HappyGhastEquip => "entity.happy_ghast.equip", 1.0, Fixed(1.0), Neutral;
    HappyGhastUnequip => "entity.happy_ghast.unequip", 1.0, Fixed(1.0), Neutral;
    HappyGhastHarnessGogglesDown => "entity.happy_ghast.harness_goggles_down", 1.0, Fixed(1.0), Neutral;
    HappyGhastHarnessGogglesUp => "entity.happy_ghast.harness_goggles_up", 1.0, Fixed(1.0), Neutral;
    // Nautiluses dashing (`handleStartJump`, `makeSound`; `ChargeAttack`'s
    // charge sound, 1, 1) and ready to dash again (`makeSound`), in water
    // and on land; riding a happy ghast or a nautilus
    // (`RidingEntitySoundInstance`, up to 5 by speed).
    NautilusDash => "entity.nautilus.dash", 1.0, Fixed(1.0), Neutral;
    NautilusDashLand => "entity.nautilus.dash_land", 1.0, Fixed(1.0), Neutral;
    NautilusDashReady => "entity.nautilus.dash_ready", 1.0, Fixed(1.0), Neutral;
    NautilusDashReadyLand => "entity.nautilus.dash_ready_land", 1.0, Fixed(1.0), Neutral;
    ZombieNautilusDash => "entity.zombie_nautilus.dash", 1.0, Fixed(1.0), Hostile;
    ZombieNautilusDashLand => "entity.zombie_nautilus.dash_land", 1.0, Fixed(1.0), Hostile;
    ZombieNautilusDashReady => "entity.zombie_nautilus.dash_ready", 1.0, Fixed(1.0), Hostile;
    ZombieNautilusDashReadyLand => "entity.zombie_nautilus.dash_ready_land", 1.0, Fixed(1.0), Hostile;
    HappyGhastRiding => "entity.happy_ghast.riding", 5.0, Fixed(1.0), Neutral;
    NautilusRiding => "entity.nautilus.riding", 5.0, Fixed(1.0), Neutral;
    // Blocks: sponges (`SpongeBlock.tryAbsorbWater`, 1, 1;
    // `WetSpongeBlock.onPlace`, 1, `(1 + r × 0.2) × 0.7`), big dripleaves
    // tilting (1, 0.8–1.2), candles (`addParticlesAndSound`: `1 + r`,
    // `0.3 + r × 0.7`), drips landing in cauldrons (level events 1046 and
    // 1047: 2, `0.9 + r × 0.1`) and lava hardening (1501: 0.5,
    // `2.6 + (r - r) × 0.8`).
    SpongeAbsorb => "block.sponge.absorb", 1.0, Fixed(1.0), Blocks;
    WetSpongeDries => "block.wet_sponge.dries", 1.0, Uniform(0.7, 0.84), Blocks;
    BigDripleafTiltDown => "block.big_dripleaf.tilt_down", 1.0, Uniform(0.8, 1.2), Blocks;
    BigDripleafTiltUp => "block.big_dripleaf.tilt_up", 1.0, Uniform(0.8, 1.2), Blocks;
    CandleAmbient => "block.candle.ambient", 2.0, Uniform(0.3, 1.0), Blocks;
    PointedDripstoneDripLavaIntoCauldron => "block.pointed_dripstone.drip_lava_into_cauldron", 2.0, Uniform(0.9, 1.0), Blocks;
    PointedDripstoneDripWaterIntoCauldron => "block.pointed_dripstone.drip_water_into_cauldron", 2.0, Uniform(0.9, 1.0), Blocks;
    LavaExtinguish => "block.lava.extinguish", 0.5, Triangle(2.6, 0.8), Blocks;
    // A bat waking (level event 1025: 0.05, `(r - r) × 0.2 + 1`) and a
    // blaze's burning (`1 + r`, `0.3 + r × 0.7`).
    BatTakeoff => "entity.bat.takeoff", 0.05, Triangle(1.0, 0.2), Neutral;
    BlazeBurn => "entity.blaze.burn", 2.0, Uniform(0.3, 1.0), Hostile;
    // Any entity burning in lava (`lavaHurt`: 0.4, `2 + r × 0.4`) or its
    // fire put out (0.7, `1.6 + (r - r) × 0.4`), in its own category; the
    // shooter's arrow hitting a player (`PLAYERS`, 0.18, 0.45); a boat's
    // paddles (1, `0.8 + r × 0.4`).
    GenericBurn => "entity.generic.burn", 0.4, Uniform(2.0, 2.4), Neutral;
    GenericExtinguishFire => "entity.generic.extinguish_fire", 0.7, Triangle(1.6, 0.4), Neutral;
    ArrowHitPlayer => "entity.arrow.hit_player", 0.18, Fixed(0.45), Players;
    BoatPaddleWater => "entity.boat.paddle_water", 1.0, Uniform(0.8, 1.2), Neutral;
    BoatPaddleLand => "entity.boat.paddle_land", 1.0, Uniform(0.8, 1.2), Neutral;
    // Dolphins and axolotls splashing into water (`doWaterSplashEffect`:
    // the move's volume, `1 ± 0.4`); the breeze's slide (1, 1) and its
    // charge's burst (the wind charge's volume and pitch).
    DolphinSplash => "entity.dolphin.splash", 1.0, Triangle(1.0, 0.4), Neutral;
    AxolotlSplash => "entity.axolotl.splash", 1.0, Triangle(1.0, 0.4), Neutral;
    BreezeSlide => "entity.breeze.slide", 1.0, Fixed(1.0), Hostile;
    BreezeWindBurst => "entity.breeze.wind_burst", 1.0, Uniform(0.9, 1.1), Neutral;
    // A parrot's wing beat (`onFlap`: 0.15, 1), an armor stand's hard
    // landing (`getFallDamageSound`: 1, 1), a crossbow charging
    // (`onUseTick`: `PLAYERS`, 0.5, 1), a golden dandelion locking or
    // freeing a baby's age (`PLAYERS`, 1, 1) and Bad Omen or Raid Omen
    // given (`onEffectAdded`: 1, 1).
    ParrotFly => "entity.parrot.fly", 0.15, Fixed(1.0), Neutral;
    ArmorStandFall => "entity.armor_stand.fall", 1.0, Fixed(1.0), Neutral;
    CrossbowLoadingStart => "item.crossbow.loading_start", 0.5, Fixed(1.0), Players;
    CrossbowLoadingMiddle => "item.crossbow.loading_middle", 0.5, Fixed(1.0), Players;
    CrossbowQuickCharge1 => "item.crossbow.quick_charge_1", 0.5, Fixed(1.0), Players;
    CrossbowQuickCharge2 => "item.crossbow.quick_charge_2", 0.5, Fixed(1.0), Players;
    CrossbowQuickCharge3 => "item.crossbow.quick_charge_3", 0.5, Fixed(1.0), Players;
    GoldenDandelionUse => "item.golden_dandelion.use", 1.0, Fixed(1.0), Players;
    GoldenDandelionUnuse => "item.golden_dandelion.unuse", 1.0, Fixed(1.0), Players;
    BadOmenAdded => "event.mob_effect.bad_omen", 1.0, Fixed(1.0), Players;
    RaidOmenAdded => "event.mob_effect.raid_omen", 1.0, Fixed(1.0), Players;
    // The air bar's pop (`Hud.playAirBubblePoppedSound`, its own volume
    // and pitch, `PLAYERS`).
    HudBubblePop => "ui.hud.bubble_pop", 1.0, Fixed(1.0), Players;
    // A tiny sulfur cube's hurt, death (`makeSound`: `getSoundVolume`'s
    // 0.4, the voice pitch) and hop.
    SmallSulfurCubeHurt => "entity.small_sulfur_cube.hurt", 0.4, Triangle(1.5, 0.2), Neutral;
    SmallSulfurCubeDeath => "entity.small_sulfur_cube.death", 0.4, Triangle(1.5, 0.2), Neutral;
    SmallSulfurCubeJump => "entity.small_sulfur_cube.jump", 0.4, Triangle(1.4, 0.28), Neutral;
    // A piglin's jealous call (`makeSound`), a foal's breath at a gallop
    // (`playGallopSound`: the step's volume × 0.6, its pitch).
    PiglinJealous => "entity.piglin.jealous", 1.0, Triangle(1.0, 0.2), Hostile;
    BabyHorseBreathe => "entity.baby_horse.breathe", 0.6, Fixed(1.0), Neutral;
    // A decorated pot refusing an item (`useWithoutItem`: 1, 1) and a shelf
    // mushroom bouncing someone (`bounceOn`: 1, 1).
    DecoratedPotInsertFail => "block.decorated_pot.insert_fail", 1.0, Fixed(1.0), Blocks;
    ShelfMushroomBounce => "block.shelf_mushroom.bounce", 1.0, Fixed(1.0), Blocks;
    // The ominous item spawner's warning (`NEUTRAL`, 1, 1) and nautilus
    // armor sheared off (`shearingSound`, 1, 1).
    TrialSpawnerAboutToSpawnItem => "block.trial_spawner.about_to_spawn_item", 1.0, Fixed(1.0), Neutral;
    ArmorUnequipNautilus => "item.armor.unequip_nautilus", 1.0, Fixed(1.0), Neutral;
    // A guardian's beam charging (`GuardianAttackSoundInstance`, `HOSTILE`:
    // `scale²`, `0.7 + 0.5 × scale`).
    GuardianAttack => "entity.guardian.attack", 1.0, Fixed(1.0), Hostile;
    // An invisible illusioner's images moving (`aiStep`: 1, 1).
    IllusionerMirrorMove => "entity.illusioner.mirror_move", 1.0, Fixed(1.0), Hostile;
    // The End's flash (`DirectionalSoundInstance`, `WEATHER`, 1, 1).
    WeatherEndFlash => "weather.end_flash", 1.0, Fixed(1.0), Weather;
    // v1.1 Track 3 (appended): a crossbow's arrow hitting
    // (`CrossbowItem.createProjectile`'s `setSoundEvent(CROSSBOW_HIT)`,
    // played as `ARROW_HIT` is: 1, `1.2 / (r × 0.2 + 0.9)`, `NEUTRAL`).
    CrossbowHit => "item.crossbow.hit", 1.0, Ratio(1.2, 0.2, 0.9), Neutral;
    // v1.1 Track 4: a goat milked (`Goat.mobInteract`: `player.playSound`,
    // the player's `PLAYERS`, 1, 1; the screaming goat's own event), the
    // killer bunny's bite (`Rabbit.playAttackSound`: 1 and
    // `(r - r) × 0.2 + 1`, in its `HOSTILE`), a fox's chorus fruit
    // (`TeleportRandomlyConsumeEffect.apply`: `NEUTRAL`, 1, 1) and shears
    // on a growing plant's tip (`ShearsItem.useOn`: `BLOCKS`, 1, 1).
    GoatMilk => "entity.goat.milk", 1.0, Fixed(1.0), Players;
    GoatScreamingMilk => "entity.goat.screaming.milk", 1.0, Fixed(1.0), Players;
    RabbitAttack => "entity.rabbit.attack", 1.0, Triangle(1.0, 0.2), Hostile;
    FoxTeleport => "entity.fox.teleport", 1.0, Fixed(1.0), Neutral;
    GrowingPlantCrop => "block.growing_plant.crop", 1.0, Fixed(1.0), Blocks;
    // v1.1 Track 4: `SnowGolem.performRangedAttack` (1, `0.4 / (r × 0.4 +
    // 0.8)`, its `NEUTRAL`).
    SnowGolemShoot => "entity.snow_golem.shoot", 1.0, Throw, Neutral;
    // v1.1 Track 5: a lock refusing a player
    // (`BaseContainerBlockEntity.sendChestLockedNotifications`: 1, 1).
    ChestLocked => "block.chest.locked", 1.0, Fixed(1.0), Blocks;
    // v1.2 Track 6: shears taking horse armor or a llama's carpet off
    // (`Mob.attemptToShearEquipment`: the piece's `shearingSound`,
    // `Entity.playSound`'s 1, 1, in the animal's `NEUTRAL`).
    HorseArmorUnequip => "item.horse_armor.unequip", 1.0, Fixed(1.0), Neutral;
    LlamaCarpetUnequip => "item.llama_carpet.unequip", 1.0, Fixed(1.0), Neutral;
    // v1.2 Track 7: a monster's (and a hoglin's) slow splash into water
    // (`Monster.getSwimSplashSound`, `doWaterSplashEffect`: the move's
    // volume, `1 ± 0.4`).
    HostileSplash => "entity.hostile.splash", 1.0, Triangle(1.0, 0.4), Hostile;
    // v1.9 Track 3 (Java 26.4): the ice ball's throw (`IceBallItem.use`:
    // `PLAYERS`, 0.5, `0.4 / (r × 0.4 + 0.8)`, at the thrower) and its hit
    // (`ThrowableBallProjectile.onHit`: `NEUTRAL`, 0.5, the same pitch, where
    // it hit), and Freezing's `withSoundOnAdded` (`MobEffect.onEffectAdded`:
    // the bearer's category, 1, 1).
    IceBallThrow => "entity.ice_ball.throw", 0.5, Throw, Players;
    IceBallBreak => "entity.ice_ball.break", 0.5, Throw, Neutral;
    FreezingAdded => "event.mob_effect.freezing", 1.0, Fixed(1.0), Players;
    // v1.9 Track 2 (Java 26.4): a fallen icicle shattering (`LevelEvent`
    // 1055: `playLocalSound(…, 2, 0.9 + nextFloat() * 0.1)`), brittle ice
    // cracking (`CrackingIceBlock.slightlyMelt`: `playSound(null, pos, …,
    // BLOCKS)`, 1 and 1), and the ice and ice crystal ambiences
    // (`AmbientIceBlockSoundsPlayer`, `AmbientIceCrystalBlockSoundsPlayer`:
    // `playLocalSound(…, AMBIENT, 1, 1)`).
    IcicleLand => "block.icicle.land", 2.0, Uniform(0.9, 1.0), Blocks;
    BrittleIceCrack => "block.brittle_ice.crack", 1.0, Fixed(1.0), Blocks;
    IceAmbient => "block.ice.ambient", 1.0, Fixed(1.0), Ambient;
    IceCrystalAmbient => "block.ice_crystal.ambient", 1.0, Fixed(1.0), Ambient;
    // v1.9 Track 4: Java 26.4's frostbite conversions (`LevelEventHandler`:
    // 1056 and 1057 at 2 and `r × 0.1 + 0.9`, 1058 at 2 and `1 ± 0.2`) and
    // the parrot's imitation of the frostbite.
    ZombieConvertedToFrostbite => "entity.zombie.converted_to_frostbite", 2.0, Uniform(0.9, 1.0), Hostile;
    FrostbiteConvertedToZombie => "entity.frostbite.converted_to_zombie", 2.0, Uniform(0.9, 1.0), Hostile;
    DrownedConvertedToZombie => "entity.drowned.converted_to_zombie", 2.0, Triangle(1.0, 0.2), Hostile;
    ParrotImitateFrostbite => "entity.parrot.imitate.frostbite", 0.7, Triangle(1.0, 0.2), Neutral;
    // v1.9 Track 4: `RangedZombie.performRangedAttack`'s throw (1, `0.4 /
    // (r × 0.4 + 0.8)`, the frostbite's `HOSTILE`).
    FrostbiteThrow => "entity.frostbite.throw", 1.0, Throw, Hostile;
    // v1.10 Track 5: Trial Omen's `withSoundOnAdded`
    // (`MobEffect.onEffectAdded`: the bearer's category, 1, 1).
    TrialOmenAdded => "event.mob_effect.trial_omen", 1.0, Fixed(1.0), Players;
    // v1.14 Track 8: `BubbleColumnUpParticle.tick`'s pop (1, 1).
    BubbleColumnBubblePop => "block.bubble_column.bubble_pop", 1.0, Fixed(1.0), Blocks;
    // v1.14 leftovers: a fallen stalactite and sulfur spike shattering
    // (`LevelEvent` 1045 and 1052: `playLocalSound(…, 2, nextFloat() * 0.1 +
    // 0.9)`).
    PointedDripstoneLand => "block.pointed_dripstone.land", 2.0, Uniform(0.9, 1.0), Blocks;
    SulfurSpikeLand => "block.sulfur_spike.land", 2.0, Uniform(0.9, 1.0), Blocks;
}

impl Cue {
    /// The cue whose event is `event`, if it is one of these.
    pub fn from_event(event: &str) -> Option<Cue> {
        Cue::ALL.iter().copied().find(|c| c.event() == event)
    }

    /// For a door, trapdoor or gate cue: (kind 0 door, 1 trapdoor, 2 gate;
    /// set 0 oak, 1 iron, 2 cherry, 3 bamboo, 4 nether; open).
    pub fn door(self) -> Option<(u8, u8, bool)> {
        let e = self.event();
        let kind = if e.contains("trapdoor") {
            1
        } else if e.contains("door") {
            0
        } else if e.contains("fence_gate") {
            2
        } else {
            return None;
        };
        let set = if e.contains("iron") {
            1
        } else if e.contains("cherry") {
            2
        } else if e.contains("bamboo") {
            3
        } else if e.contains("nether") {
            4
        } else {
            0
        };
        Some((kind, set, e.ends_with(".open")))
    }
}

impl Cue {
    /// The volume for a roll `a` in `0..1` where Java's varies (eating's
    /// `nextBoolean() ? 0.5 : 1` and the panda's `0.5 + 0.5 * nextInt(2)`).
    pub fn volume_roll(self, a: f32) -> f32 {
        match self {
            Cue::GenericEat | Cue::PandaEat if a < 0.5 => 0.5,
            _ => self.volume(),
        }
    }

    /// An item frame's (or glow item frame's) cue.
    pub fn frame(glow: bool, plain: Cue) -> Cue {
        if !glow {
            return plain;
        }
        match plain {
            Cue::ItemFramePlace => Cue::GlowItemFramePlace,
            Cue::ItemFrameAddItem => Cue::GlowItemFrameAddItem,
            Cue::ItemFrameRotateItem => Cue::GlowItemFrameRotateItem,
            Cue::ItemFrameRemoveItem => Cue::GlowItemFrameRemoveItem,
            Cue::ItemFrameBreak => Cue::GlowItemFrameBreak,
            other => other,
        }
    }

    /// R16b: a wolf's or cat's call: its sound set and which call.
    pub fn pet(self) -> Option<(PetSet, PetCall)> {
        let (entity, call) = self.event().strip_prefix("entity.")?.split_once('.')?;
        let set = match entity {
            "wolf" => PetSet::Wolf,
            "wolf_puglin" => PetSet::WolfPuglin,
            "wolf_sad" => PetSet::WolfSad,
            "wolf_angry" => PetSet::WolfAngry,
            "wolf_grumpy" => PetSet::WolfGrumpy,
            "wolf_big" => PetSet::WolfBig,
            "wolf_cute" => PetSet::WolfCute,
            "baby_wolf" => PetSet::BabyWolf,
            "cat" => PetSet::Cat,
            "cat_royal" => PetSet::CatRoyal,
            "baby_cat" => PetSet::BabyCat,
            _ => return None,
        };
        let call = match call {
            "ambient" => PetCall::Ambient,
            "hurt" => PetCall::Hurt,
            "death" => PetCall::Death,
            "growl" => PetCall::Growl,
            "pant" => PetCall::Pant,
            "whine" => PetCall::Whine,
            "stray_ambient" => PetCall::StrayAmbient,
            "purr" => PetCall::Purr,
            "purreow" => PetCall::Purreow,
            "hiss" => PetCall::Hiss,
            "beg_for_food" => PetCall::Beg,
            "eat" => PetCall::Eat,
            _ => return None,
        };
        Some((set, call))
    }

    /// R16b: the cue for `call` in sound set `set`, where Java has one.
    pub fn of_pet(set: PetSet, call: PetCall) -> Option<Cue> {
        Cue::ALL.iter().copied().find(|c| c.pet() == Some((set, call)))
    }

    /// R16c: a button's click (`BlockSetType.buttonClickOn`/`Off`) by the
    /// block's name: stone and polished blackstone (and the metal sets)
    /// click as stone, cherry, bamboo and the nether woods as their own
    /// woods, every other wood as wood.
    pub fn button(name: &str, on: bool) -> Cue {
        let pair = match set_of(name) {
            Set::Stone | Set::Metal => (Cue::StoneButtonClickOn, Cue::StoneButtonClickOff),
            Set::Cherry => (Cue::CherryWoodButtonClickOn, Cue::CherryWoodButtonClickOff),
            Set::Bamboo => (Cue::BambooWoodButtonClickOn, Cue::BambooWoodButtonClickOff),
            Set::Nether => (Cue::NetherWoodButtonClickOn, Cue::NetherWoodButtonClickOff),
            Set::Wood => (Cue::WoodenButtonClickOn, Cue::WoodenButtonClickOff),
        };
        if on { pair.0 } else { pair.1 }
    }

    /// R16c: a pressure plate's click (`BlockSetType.pressurePlateClickOn`/
    /// `Off`) by the block's name; the weighted plates are iron and gold,
    /// whose sets click as metal.
    pub fn pressure_plate(name: &str, on: bool) -> Cue {
        let pair = match set_of(name) {
            Set::Stone => (Cue::StonePressurePlateClickOn, Cue::StonePressurePlateClickOff),
            Set::Metal => (Cue::MetalPressurePlateClickOn, Cue::MetalPressurePlateClickOff),
            Set::Cherry => (Cue::CherryWoodPressurePlateClickOn, Cue::CherryWoodPressurePlateClickOff),
            Set::Bamboo => (Cue::BambooWoodPressurePlateClickOn, Cue::BambooWoodPressurePlateClickOff),
            Set::Nether => (Cue::NetherWoodPressurePlateClickOn, Cue::NetherWoodPressurePlateClickOff),
            Set::Wood => (Cue::WoodenPressurePlateClickOn, Cue::WoodenPressurePlateClickOff),
        };
        if on { pair.0 } else { pair.1 }
    }

    /// Dense index in [`Cue::ALL`].
    pub fn index(self) -> usize {
        Cue::ALL.iter().position(|&c| c == self).unwrap_or(0)
    }
}

/// R16c: the sound family of a button's or plate's `BlockSetType`.
enum Set {
    Stone,
    Metal,
    Wood,
    Cherry,
    Bamboo,
    Nether,
}

fn set_of(name: &str) -> Set {
    if name.contains("weighted") || name.contains("iron") || name.contains("gold") || name.contains("copper") {
        Set::Metal
    } else if name.contains("stone") {
        Set::Stone
    } else if name.contains("cherry") {
        Set::Cherry
    } else if name.contains("bamboo") {
        Set::Bamboo
    } else if name.contains("crimson") || name.contains("warped") {
        Set::Nether
    } else {
        Set::Wood
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cue_names_its_own_event_and_java_s_pitch() {
        let events: std::collections::HashSet<_> = Cue::ALL.iter().map(|c| c.event()).collect();
        assert_eq!(events.len(), Cue::ALL.len());
        for (i, c) in Cue::ALL.iter().enumerate() {
            assert_eq!(c.index(), i);
        }
        assert!((Pitch::Throw.roll(0.0, 0.0) - 0.5).abs() < 1e-6);
        assert!((Pitch::Throw.roll(1.0, 0.0) - 1.0 / 3.0).abs() < 1e-6);
        assert_eq!(Pitch::Triangle(1.0, 0.2).roll(1.0, 0.0), 1.2);
        assert_eq!(Cue::frame(true, Cue::ItemFrameBreak), Cue::GlowItemFrameBreak);
        assert_eq!(Cue::GenericEat.volume_roll(0.2), 0.5);
        assert_eq!(Cue::GenericEat.volume_roll(0.7), 1.0);
        // R16c: each block set's button and plate.
        assert_eq!(Cue::button("polished blackstone button", true), Cue::StoneButtonClickOn);
        assert_eq!(Cue::button("cherry button", false), Cue::CherryWoodButtonClickOff);
        assert_eq!(Cue::button("warped button", true), Cue::NetherWoodButtonClickOn);
        assert_eq!(Cue::button("spruce button", true), Cue::WoodenButtonClickOn);
        assert_eq!(Cue::pressure_plate("heavy weighted pressure plate", true), Cue::MetalPressurePlateClickOn);
        assert_eq!(Cue::pressure_plate("stone pressure plate", false), Cue::StonePressurePlateClickOff);
        assert_eq!(Cue::pressure_plate("bamboo pressure plate", true), Cue::BambooWoodPressurePlateClickOn);
        assert_eq!(Cue::pressure_plate("oak pressure plate", false), Cue::WoodenPressurePlateClickOff);
    }
}
