//! v1.7 Track 2, v1.8 Track 2: the tags blocks, mobs and items behave by,
//! from the data packs.
//!
//! Java reads its block, item, entity type and biome tags wherever a
//! block, mob or item decides something: the tool rules (`mineable/*`,
//! `incorrect_for_*`), which blocks burn forever (`infiniburn_*`), which
//! mobs Smite hurts, what a plant stands on, what a pig eats. VoxelCraft
//! answers these from its own compact tables and matches. When a pack
//! changes one of the tags, `Tables::build` resolves it once per install into
//! a per-state, per-item, per-mob or per-biome table of what the pack
//! *changed* (the ids it added to Java's own tag and the ids it took
//! out), and the game's check asks that table first; an id whose
//! membership the packs left alone, and every id of a tag no pack
//! touches, keeps the game's own answer. So the vanilla pack alone
//! builds nothing and changes nothing.
//!
//! A check costs one atomic load while no pack changes a tag the game
//! reads. Otherwise it reads the relevant bits under a short shared lock.
//! Each install owns its tables.

use rustc_hash::{FxHashMap, FxHashSet};

use super::active::{self, Active};
use crate::entity::MobKind;
use crate::item::Item;
use crate::world::biome::Biome;
use crate::world::block::{Block, STATE_CAPACITY};

macro_rules! tag_enum {
    ($(#[$m:meta])* $name:ident { $($(#[$vm:meta])* $variant:ident => $tag:literal,)* }) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u16)]
        pub enum $name { $($(#[$vm])* $variant),* }

        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),*];

            /// Java's tag name.
            pub fn name(self) -> &'static str {
                match self { $($name::$variant => $tag),* }
            }
        }
    };
}

tag_enum! {
    /// The entity type tags the game's own code reads, where a pack's
    /// change takes effect (Java's `EntityTypeTags` uses).
    EntityTag {
        /// `Entity.causeFallDamage` / `LivingEntity.calculateFallDamage`.
        FallDamageImmune => "fall_damage_immune",
        /// The `smite` enchantment's damage effect.
        SensitiveToSmite => "sensitive_to_smite",
        /// The `bane_of_arthropods` enchantment's damage and Slowness.
        SensitiveToBaneOfArthropods => "sensitive_to_bane_of_arthropods",
        /// The `impaling` enchantment's damage.
        SensitiveToImpaling => "sensitive_to_impaling",
        /// `LivingEntity.isInvertedHealAndHarm` (Instant Health harms).
        InvertedHealingAndHarm => "inverted_healing_and_harm",
        // v1.9 Track 3: Java 26.4's `LivingEntity.canBeAffected` reads one
        // tag per effect; these replace `ignores_poison_and_regen` and the
        // subclasses' own refusals.
        /// `LivingEntity.canBeAffected`: Poison.
        ImmuneToPoison => "immune_to_poison",
        /// `LivingEntity.canBeAffected`: Regeneration.
        ImmuneToRegeneration => "immune_to_regeneration",
        /// `LivingEntity.canBeAffected`: Weakness.
        ImmuneToWeakness => "immune_to_weakness",
        /// `LivingEntity.canBeAffected`: Wither.
        ImmuneToWither => "immune_to_wither",
        /// `WitherBoss`: mobs it never targets or is hurt by.
        WitherFriends => "wither_friends",
        /// `Pufferfish`: mobs that don't make it puff up.
        NotScaryForPufferfish => "not_scary_for_pufferfish",
        /// `Mob.isSunBurnTick` callers: burning in daylight.
        BurnInDaylight => "burn_in_daylight",
        /// `Armadillo`: the undead that scare it.
        Undead => "undead",
        /// `entities/creeper`'s disc pool: killers of `#skeletons`.
        Skeletons => "skeletons",
        /// `Frog`: what its tongue takes.
        FrogFood => "frog_food",
        /// `PowderSnowBlock.canEntityWalkOnPowderSnow`.
        PowderSnowWalkableMobs => "powder_snow_walkable_mobs",
        // v1.8 Track 2: the rest of Java 26.3's 49 that its code reads.
        /// `BellBlockEntity`: who makes a rung bell resonate and glows;
        /// `Ravager.updateControlFlags`: a raider aboard doesn't steer it.
        Raiders => "raiders",
        /// `BeehiveBlockEntity.Occupant.createEntity`: who leaves a hive.
        BeehiveInhabitors => "beehive_inhabitors",
        /// Power's damage and Punch's knockback (`Enchantments`).
        Arrows => "arrows",
        /// `Projectile.mayBreak`: what breaks a pot, a chorus flower or
        /// pointed dripstone on impact.
        ImpactProjectiles => "impact_projectiles",
        /// `AxolotlAttackablesSensor.isHostileTarget`.
        AxolotlAlwaysHostiles => "axolotl_always_hostiles",
        /// `AxolotlAttackablesSensor.isHuntTarget`.
        AxolotlHuntTargets => "axolotl_hunt_targets",
        /// `Entity.canFreeze` and `LivingEntity.canBeAffected`: Freezing
        /// (v1.9 Track 3: 26.4's name for `freeze_immune_entity_types`).
        ImmuneToFreezing => "immune_to_freezing",
        /// `LivingEntity.hurtServer`: freezing damage times five.
        FreezeHurtsExtraTypes => "freeze_hurts_extra_types",
        /// `LivingEntity.canBreatheUnderwater`.
        CanBreatheUnderWater => "can_breathe_under_water",
        /// `Entity.canControlVehicle`.
        NonControllingRider => "non_controlling_rider",
        /// `Entity.deflection`, `Breeze.deflection`.
        DeflectsProjectiles => "deflects_projectiles",
        /// `AbstractBoat.positionRider`: who isn't turned with the boat.
        CanTurnInBoats => "can_turn_in_boats",
        /// `AbstractIllager.considersEntityAsAlly`.
        IllagerFriends => "illager_friends",
        /// `LivingEntity.resolveMobResponsibleForDamage`.
        NoAngerFromWindCharge => "no_anger_from_wind_charge",
        /// `LivingEntity.canBeAffected`: Oozing.
        ImmuneToOozing => "immune_to_oozing",
        /// `LivingEntity.canBeAffected`: Infested.
        ImmuneToInfested => "immune_to_infested",
        /// `Player.deflectProjectile`, `Projectile.isPickable`,
        /// `ServerExplosion`: what a punch or a blast sends back.
        RedirectableProjectile => "redirectable_projectile",
        /// `Equippable.saddle`'s allowed entities.
        CanEquipSaddle => "can_equip_saddle",
        /// `Equippable.harness`'s allowed entities.
        CanEquipHarness => "can_equip_harness",
        /// Horse armor's allowed entities (`Item.Properties.horseArmor`).
        CanWearHorseArmor => "can_wear_horse_armor",
        /// Nautilus armor's allowed entities.
        CanWearNautilusArmor => "can_wear_nautilus_armor",
        /// `AdultSensorAnyType`: the adults a ghastling follows.
        FollowableFriendlyMobs => "followable_friendly_mobs",
        /// `AbstractBoat.push`: who a boat doesn't scoop up.
        CannotBePushedOntoBoats => "cannot_be_pushed_onto_boats",
        /// `OfferFlowerGoal.stop`: who takes an iron golem's poppy.
        AcceptsIronGolemGift => "accepts_iron_golem_gift",
        /// `OfferFlowerGoal.canUse`: who an iron golem offers a poppy.
        CandidateForIronGolemGift => "candidate_for_iron_golem_gift",
        /// `NautilusAi.isHostileTarget`.
        NautilusHostiles => "nautilus_hostiles",
        /// `LivingEntity.floatInLiquidWhileRidden`.
        CanFloatWhileRidden => "can_float_while_ridden",
        /// `AgeableMob.canUseGoldenDandelion`.
        CannotBeAgeLocked => "cannot_be_age_locked",
        /// `PotentSulfurBlockEntity`: who a geyser doesn't lift.
        NotAffectedByGeysers => "not_affected_by_geysers",
        /// A spear's dismount (`LivingEntity.stabAttack`, `Player`).
        CannotBeDismountedByItemUsage => "cannot_be_dismounted_by_item_usage",
        // v1.9 Track 2 (Java 26.4).
        /// `BrittleIceBlock.shouldEntityIncreaseCracking`: who never cracks
        /// brittle ice.
        DoesNotBreakBrittleIce => "does_not_break_brittle_ice",
        // v1.14 Track 5.
        /// `Entity.dismountsUnderwater`: the vehicles a rider leaves once
        /// its eyes are under water.
        DismountsUnderwater => "dismounts_underwater",
    }
}

tag_enum! {
    /// The block tags the game's own code reads (Java's `BlockTags` uses),
    /// besides the tool rules and `infiniburn_*`.
    BlockTag {
        /// `LivingEntity.onClimbable`.
        Climbable => "climbable",
        /// `BeaconBlockEntity.updateBase`.
        BeaconBaseBlocks => "beacon_base_blocks",
        /// `ConduitBlockEntity.updateShape`: the frame.
        ConduitEffectBlock => "conduit_effect_block",
        /// `EnchantingTableBlock.isValidBookShelf`: the bookshelf.
        EnchantmentPowerProvider => "enchantment_power_provider",
        /// `EnchantingTableBlock.isValidBookShelf`: what lies between.
        EnchantmentPowerTransmitter => "enchantment_power_transmitter",
        /// `EatBlockGoal`: what a sheep grazes.
        EdibleForSheep => "edible_for_sheep",
        /// `Goat`'s ram: what snaps off a horn.
        SnapsGoatHorn => "snaps_goat_horn",
        /// `Bee.attractsBees`.
        BeeAttractive => "bee_attractive",
        /// `EnderDragon.checkWalls`: what it can't break.
        DragonImmune => "dragon_immune",
        /// `EnderDragon.checkWalls`: what it passes through.
        DragonTransparent => "dragon_transparent",
        /// `WitherBoss.canDestroy`.
        WitherImmune => "wither_immune",
        /// `EnderMan.EndermanTakeBlockGoal`.
        EndermanHoldable => "enderman_holdable",
        /// `PiglinAi.angerNearbyPiglins` callers.
        GuardedByPiglins => "guarded_by_piglins",
        /// `HoglinSpecificSensor`: what hoglins flee.
        HoglinRepellents => "hoglin_repellents",
        /// `PiglinSpecificSensor.findNearestRepellent`.
        PiglinRepellents => "piglin_repellents",
        /// Soul Speed's ground (`SoulSpeedCondition`, `movement_affected_by`).
        SoulSpeedBlocks => "soul_speed_blocks",
        /// `SoulFireBlock.canSurviveOnBlock`.
        SoulFireBaseBlocks => "soul_fire_base_blocks",
        /// `WallBlock.shouldRaisePost`.
        WallPostOverride => "wall_post_override",
        /// `CatSitOnBlockGoal.isValidTarget`.
        CatsCanSitOn => "cats_can_sit_on",
        /// `CatLieOnBlockGoal.isValidTarget`.
        CatsCanLieOn => "cats_can_lie_on",
        /// `Sniffer.canDig`.
        SnifferDiggableBlock => "sniffer_diggable_block",
        /// `VibrationSystem`: wool dampens what it hears.
        DampensVibrations => "dampens_vibrations",
        /// `SculkSpreader.ChargeCursor`: what sculk takes over.
        SculkReplaceable => "sculk_replaceable",
        /// `FarmlandBlock.shouldMaintainFarmland`.
        MaintainsFarmland => "maintains_farmland",
        /// `CropBlock.getGrowthSpeed`.
        GrowsCrops => "grows_crops",
        /// `LeavesBlock.getOptionalDistanceAt`: distance 0.
        PreventsNearbyLeafDecay => "prevents_nearby_leaf_decay",
        /// `DismountHelper`: where a rider isn't set down.
        InvalidSpawnInside => "invalid_spawn_inside",
        /// `HopperBlockEntity.suckInItems`.
        DoesNotBlockHoppers => "does_not_block_hoppers",
        /// The wind charge's explosion calculator.
        BlocksWindChargeExplosions => "blocks_wind_charge_explosions",
        /// The water bottle's `convertible_to_mud` use and dispense.
        ConvertibleToMud => "convertible_to_mud",
        /// `HappyGhast`'s landing check.
        HappyGhastAvoids => "happy_ghast_avoids",
        /// The shovel's block transformer.
        TurnsIntoDirtPath => "turns_into_dirt_path",
        /// The hoe's block transformer.
        TurnsIntoFarmland => "turns_into_farmland",
        /// `StemBlock.randomTick`: where a pumpkin grows.
        SupportsPumpkinStemFruit => "supports_pumpkin_stem_fruit",
        /// `StemBlock.randomTick`: where a melon grows.
        SupportsMelonStemFruit => "supports_melon_stem_fruit",
        /// `ChorusPlantBlock`.
        SupportsChorusPlant => "supports_chorus_plant",
        /// `ChorusFlowerBlock`.
        SupportsChorusFlower => "supports_chorus_flower",
        /// `SnowLayerBlock.canSurvive`: never on these.
        CannotSupportSnowLayer => "cannot_support_snow_layer",
        /// `SnowLayerBlock.canSurvive`: always on these.
        SupportOverrideSnowLayer => "support_override_snow_layer",
        /// `SugarCaneBlock.canSurvive`: what waters it from beside.
        SupportsSugarCaneAdjacently => "supports_sugar_cane_adjacently",
        // What each plant stands on (`mayPlaceOn`, `canSurvive`), read
        // through [`PLANT_SUPPORT`].
        SupportsVegetation => "supports_vegetation",
        SupportsDryVegetation => "supports_dry_vegetation",
        SupportsCrops => "supports_crops",
        SupportsPumpkinStem => "supports_pumpkin_stem",
        SupportsMelonStem => "supports_melon_stem",
        SupportsSugarCane => "supports_sugar_cane",
        SupportsCactus => "supports_cactus",
        SupportsBamboo => "supports_bamboo",
        SupportsBigDripleaf => "supports_big_dripleaf",
        SupportsSmallDripleaf => "supports_small_dripleaf",
        SupportsAzalea => "supports_azalea",
        SupportsMangrovePropagule => "supports_mangrove_propagule",
        SupportsNetherSprouts => "supports_nether_sprouts",
        SupportsNetherWart => "supports_nether_wart",
        SupportsWarpedFungus => "supports_warped_fungus",
        SupportsCrimsonFungus => "supports_crimson_fungus",
        SupportsWarpedRoots => "supports_warped_roots",
        SupportsCrimsonRoots => "supports_crimson_roots",
        SupportsWitherRose => "supports_wither_rose",
        SupportsLilyPad => "supports_lily_pad",
        SupportsFrogspawn => "supports_frogspawn",
        SupportOverrideCactusFlower => "support_override_cactus_flower",
        CannotSupportSeagrass => "cannot_support_seagrass",
        CannotSupportKelp => "cannot_support_kelp",
        // v1.9 Track 2 (Java 26.4).
        /// `IcicleBlock.isAboveMeltingBlock`.
        MeltsIcicleAbove => "melts_icicle_above",
        /// `IceBlock.skipRendering`: ice hides its faces against these.
        FaceOccludingIceBlocks => "face_occluding_ice_blocks",
        /// `AmbientIceBlockSoundsPlayer`: the ice around a singing block.
        TriggersAmbientIceBlockSounds => "triggers_ambient_ice_block_sounds",
        /// `AmbientIceCrystalBlockSoundsPlayer`: under a singing crystal.
        TriggersAmbientIceCrystalSounds => "triggers_ambient_ice_crystal_sounds",
        // v1.9 Track 7: Java 26.4's `PathType` tags (`PathType.isForState`,
        // in enum order) and the jukebox's chest playlist.
        /// `PathType.OPEN`.
        PathfindingOpen => "pathfinding/open",
        /// `PathType.DROP_DOWN` (26.3's `TRAPDOOR`).
        PathfindingDropDown => "pathfinding/drop_down",
        /// `PathType.POWDER_SNOW`.
        PathfindingPowderSnow => "pathfinding/powder_snow",
        /// `PathType.RAIL`.
        PathfindingRails => "pathfinding/rails",
        /// `PathType.DAMAGING`.
        PathfindingDamaging => "pathfinding/damaging",
        /// `PathType.LEAVES`.
        PathfindingLeaves => "pathfinding/leaves",
        /// `PathType.STICKY` (26.3's `STICKY_HONEY`).
        PathfindingSticky => "pathfinding/sticky",
        /// `PathType.AVOID_IN_AIR` (26.3's `COCOA`).
        PathfindingAvoidInAir => "pathfinding/avoid_in_air",
        /// `PathType.DAMAGE_CAUTIOUS`.
        PathfindingDamageCautious => "pathfinding/damage_cautious",
        /// `JukeboxBlockEntity`: the chest above a jukebox whose discs it
        /// plays (Track 6 reads it).
        JukeboxContainers => "jukebox_containers",
        /// v1.9 Track 1 (Java 26.4): `WallBlock.updateShape` tests the
        /// outline, not the collision shape, of a block above in this tag.
        WallSideShapeOverride => "wall_side_shape_override",
        // v1.10 Track 7: the spawning ground (`checkXSpawnRules`).
        /// `Animal.checkAnimalSpawnRules` (cows, pigs, sheep, chickens,
        /// horses, donkeys, llamas, polar bears off the alternate biomes).
        AnimalsSpawnableOn => "animals_spawnable_on",
        /// `Armadillo.checkArmadilloSpawnRules`.
        ArmadilloSpawnableOn => "armadillo_spawnable_on",
        /// `Axolotl.checkAxolotlSpawnRules`.
        AxolotlsSpawnableOn => "axolotls_spawnable_on",
        /// `Bat.checkBatSpawnRules`.
        BatsSpawnableOn => "bats_spawnable_on",
        /// `Fox.checkFoxSpawnRules`.
        FoxesSpawnableOn => "foxes_spawnable_on",
        /// `Frog.checkFrogSpawnRules`.
        FrogsSpawnableOn => "frogs_spawnable_on",
        /// `Goat.checkGoatSpawnRules`.
        GoatsSpawnableOn => "goats_spawnable_on",
        /// `MushroomCow.checkMushroomSpawnRules`.
        MooshroomsSpawnableOn => "mooshrooms_spawnable_on",
        /// `Parrot.checkParrotSpawnRules`.
        ParrotsSpawnableOn => "parrots_spawnable_on",
        /// `PolarBear.checkPolarBearSpawnRules` in the frozen oceans.
        PolarBearsSpawnableOnAlternate => "polar_bears_spawnable_on_alternate",
        /// `Rabbit.checkRabbitSpawnRules`.
        RabbitsSpawnableOn => "rabbits_spawnable_on",
        /// `Wolf.checkWolfSpawnRules`.
        WolvesSpawnableOn => "wolves_spawnable_on",
        /// `NaturalSpawner.isValidEmptySpawnBlock`.
        PreventMobSpawningInside => "prevent_mob_spawning_inside",
        // v1.10 Track 7: shape and physics.
        /// `Entity.onInsideBlock`: a block whose inside the player's
        /// centre passes through ends the fall.
        FallDamageResetting => "fall_damage_resetting",
        /// `LivingEntity.onClimbable`: what a gliding player doesn't climb.
        CanGlideThrough => "can_glide_through",
        /// `FenceBlock.isSameFence`.
        Fences => "fences",
        /// `FenceBlock.isSameFence`: wooden fences join only each other.
        WoodenFences => "wooden_fences",
        /// `WallBlock.connectsTo`, `IronBarsBlock.attachsTo`,
        /// `FenceGateBlock.isWall`.
        Walls => "walls",
        // v1.10 Track 7: fluids.
        /// `FlowingFluid.getFlow`: what a current doesn't reach down past.
        BlocksFluidFlow => "blocks_fluid_flow",
        /// `FlowingFluid.canHoldAnyFluid`: what flowing fluid replaces.
        WashedAwayByFluids => "washed_away_by_fluids",
        /// `LavaFluid.randomTick`: what stops lava's climb toward fuel.
        BlocksLavaFireSpread => "blocks_lava_fire_spread",
        /// v1.14 Track 8: `ClientLevel.trySpawnDripParticles`: what no drip
        /// comes through.
        Impermeable => "impermeable",
        /// `IceBlock.playerDestroy`: what broken ice leaves water over.
        IceMeltsWhenDestroyedAbove => "ice_melts_when_destroyed_above",
        // DEF-05: what blocks do to nearby mobs, sensors and fluids.
        OccludesVibrationSignals => "occludes_vibration_signals",
        VibrationResonators => "vibration_resonators",
        SnifferEggHatchBoost => "sniffer_egg_hatch_boost",
        BeeGrowables => "bee_growables",
        SpeedsUpZombieVillagerCuring => "speeds_up_zombie_villager_curing",
        WitherSummonBaseBlocks => "wither_summon_base_blocks",
        StriderWarmBlocks => "strider_warm_blocks",
        CamelSandStepSoundBlocks => "camel_sand_step_sound_blocks",
        CombinationStepSoundBlocks => "combination_step_sound_blocks",
        InsideStepSoundBlocks => "inside_step_sound_blocks",
        CrystalSoundBlocks => "crystal_sound_blocks",
        EnablesBubbleColumnPushUp => "enables_bubble_column_push_up",
        EnablesBubbleColumnDragDown => "enables_bubble_column_drag_down",
        CausesContinuousGeyserEruptions => "causes_continuous_geyser_eruptions",
        CausesPeriodicGeyserEruptions => "causes_periodic_geyser_eruptions",
        // LivingEntity.randomTeleport and Shulker.teleportSomewhere.
        EntitiesCanTeleportTo => "entities_can_teleport_to",
        /// Java declares this key without shipping a tag file.
        ConsumableDoesNotTeleportTo => "consumable_does_not_teleport_to",
        CatDoesNotTeleportTo => "cat_does_not_teleport_to",
        EndermanDoesNotTeleportTo => "enderman_does_not_teleport_to",
        ShulkerDoesNotTeleportTo => "shulker_does_not_teleport_to",
        // Block predicates, surfaces and movement.
        Air => "air",
        Snow => "snow",
        Rails => "rails",
        Campfires => "campfires",
        Candles => "candles",
        CandleCakes => "candle_cakes",
        VillagersCanSleepOnBed => "villagers_can_sleep_on_bed",
        VillagerBabiesCanJumpOnBed => "villager_babies_can_jump_on_bed",
        BlocksDolphinJump => "blocks_dolphin_jump",
        CausesSuffocation => "causes_suffocation",
        ShulkerBoxes => "shulker_boxes",
        Anvil => "anvil",
        Logs => "logs",
        Leaves => "leaves",
        Beds => "beds",
        Doors => "doors",
        // Spawn cells and dismounts.
        Fire => "fire",
        DefaultImmuneTo => "default_immune_to",
        FoxImmuneTo => "fox_immune_to",
        PolarBearImmuneTo => "polar_bear_immune_to",
        SnowGolemImmuneTo => "snow_golem_immune_to",
        StrayImmuneTo => "stray_immune_to",
        WitherImmuneTo => "wither_immune_to",
        WitherSkeletonImmuneTo => "wither_skeleton_immune_to",
        BlocksMotionInHeightmap => "blocks_motion_in_heightmap",
        BlocksMotionInHeightmapNoLeaves => "blocks_motion_in_heightmap_no_leaves",
    }
}

tag_enum! {
    /// The item tags the game's own code reads (Java's `ItemTags` uses).
    ItemTag {
        // The animals' foods (`Animal.isFood`) and what tempts them.
        SnifferFood => "sniffer_food",
        BeeFood => "bee_food",
        CowFood => "cow_food",
        SheepFood => "sheep_food",
        FrogFood => "frog_food",
        PandaFood => "panda_food",
        ArmadilloFood => "armadillo_food",
        OcelotFood => "ocelot_food",
        PigFood => "pig_food",
        ChickenFood => "chicken_food",
        WolfFood => "wolf_food",
        FoxFood => "fox_food",
        RabbitFood => "rabbit_food",
        GoatFood => "goat_food",
        CatFood => "cat_food",
        HoglinFood => "hoglin_food",
        StriderFood => "strider_food",
        TurtleFood => "turtle_food",
        AxolotlFood => "axolotl_food",
        CamelFood => "camel_food",
        NautilusFood => "nautilus_food",
        /// `Parrot.mobInteract`: what tames a parrot.
        ParrotFood => "parrot_food",
        /// `Parrot.mobInteract`: what kills one.
        ParrotPoisonousFood => "parrot_poisonous_food",
        HorseTemptItems => "horse_tempt_items",
        LlamaTemptItems => "llama_tempt_items",
        StriderTemptItems => "strider_tempt_items",
        ZombieHorseFood => "zombie_horse_food",
        HappyGhastFood => "happy_ghast_food",
        HappyGhastTemptItems => "happy_ghast_tempt_items",
        // `PiglinAi`.
        PiglinLoved => "piglin_loved",
        PiglinFood => "piglin_food",
        IgnoredByPiglinBabies => "ignored_by_piglin_babies",
        PiglinSafeArmor => "piglin_safe_armor",
        PiglinRepellents => "piglin_repellents",
        /// `BeaconMenu.PaymentSlot`.
        BeaconPaymentItems => "beacon_payment_items",
        /// `LecternBlock`: what goes on a lectern.
        LecternBooks => "lectern_books",
        /// `ChiseledBookShelfBlockEntity`.
        BookshelfBooks => "bookshelf_books",
        /// `MinecartFurnace.interact`.
        FurnaceMinecartFuel => "furnace_minecart_fuel",
        /// `AbstractFurnaceBlockEntity.canTakeItemThroughFace`.
        FurnaceFuelBottomTakeable => "furnace_fuel_bottom_takeable",
        /// `EnderMan.isBeingStaredBy`.
        GazeDisguiseEquipment => "gaze_disguise_equipment",
        /// `PotionIngredient.isPotionInput` (the brewing stand's bottles).
        BrewingPotionInputs => "brewing_potion_inputs",
        /// `MapExtendingRecipe` and the cartography table's zoom.
        ExtendableMaps => "extendable_maps",
        /// v1.9 Track 3: Java 26.4's `Player.hurtServer`: a hit of 0 from
        /// one of these still knocks the player back.
        KnocksBackPlayersEvenWithZeroDamage => "knocks_back_players_even_with_zero_damage",
        /// v1.9 Track 7: `Sheep.mobInteract`: what dyes a sheep (26.3
        /// took any `DyeItem`).
        SheepWoolDyes => "sheep_wool_dyes",
        /// v1.9 Track 7: the jukebox's chest playlist items (Track 6 reads it).
        JukeboxContainers => "jukebox_containers",
        // v1.10 Track 7: what each enchantment goes on (`Enchantments`'
        // `supported_items` and `primary_items`), in `enchant::ItemSet`
        // order.
        EnchantableArmor => "enchantable/armor",
        EnchantableHeadArmor => "enchantable/head_armor",
        EnchantableChestArmor => "enchantable/chest_armor",
        EnchantableFootArmor => "enchantable/foot_armor",
        EnchantableLegArmor => "enchantable/leg_armor",
        EnchantableSweeping => "enchantable/sweeping",
        EnchantableMeleeWeapon => "enchantable/melee_weapon",
        EnchantableSharpWeapon => "enchantable/sharp_weapon",
        EnchantableWeapon => "enchantable/weapon",
        EnchantableFireAspect => "enchantable/fire_aspect",
        EnchantableMining => "enchantable/mining",
        EnchantableMiningLoot => "enchantable/mining_loot",
        EnchantableBow => "enchantable/bow",
        EnchantableCrossbow => "enchantable/crossbow",
        EnchantableFishing => "enchantable/fishing",
        EnchantableTrident => "enchantable/trident",
        EnchantableMace => "enchantable/mace",
        EnchantableLunge => "enchantable/lunge",
        EnchantableDurability => "enchantable/durability",
        EnchantableEquippable => "enchantable/equippable",
        EnchantableVanishing => "enchantable/vanishing",
        // v1.10 Track 7: anvil repair materials (`ToolMaterial` and
        // `ArmorMaterials`' `repairIngredient`, the shield's
        // `repairable`).
        WoodenToolMaterials => "wooden_tool_materials",
        StoneToolMaterials => "stone_tool_materials",
        CopperToolMaterials => "copper_tool_materials",
        IronToolMaterials => "iron_tool_materials",
        GoldToolMaterials => "gold_tool_materials",
        DiamondToolMaterials => "diamond_tool_materials",
        NetheriteToolMaterials => "netherite_tool_materials",
        RepairsLeatherArmor => "repairs_leather_armor",
        RepairsChainArmor => "repairs_chain_armor",
        RepairsCopperArmor => "repairs_copper_armor",
        RepairsIronArmor => "repairs_iron_armor",
        RepairsGoldArmor => "repairs_gold_armor",
        RepairsDiamondArmor => "repairs_diamond_armor",
        RepairsNetheriteArmor => "repairs_netherite_armor",
        RepairsTurtleHelmet => "repairs_turtle_helmet",
        RepairsWolfArmor => "repairs_wolf_armor",
        // v1.10 Track 7: weapons.
        /// `Player.isSweepAttack`: what sweeps.
        Swords => "swords",
        /// `DecoratedPotBlock.playerWillDestroy`: what cracks a pot.
        BreaksDecoratedPots => "breaks_decorated_pots",
        /// `getPreferredWeaponType` of each mob that has one.
        PillagerPreferredWeapons => "pillager_preferred_weapons",
        SkeletonPreferredWeapons => "skeleton_preferred_weapons",
        DrownedPreferredWeapons => "drowned_preferred_weapons",
        PiglinPreferredWeapons => "piglin_preferred_weapons",
        FrostbitePreferredWeapons => "frostbite_preferred_weapons",
        // DEF-05: feeding and taming are distinct from breeding and temptation.
        HorseFood => "horse_food",
        LlamaFood => "llama_food",
        CamelHuskFood => "camel_husk_food",
        NautilusTamingItems => "nautilus_taming_items",
        NautilusBucketFood => "nautilus_bucket_food",
        Fishes => "fishes",
        SulfurCubeFood => "sulfur_cube_food",
        SulfurCubeSwallowable => "sulfur_cube_swallowable",
        // The built-in sulfur cube archetypes' item selectors.
        SulfurBouncy => "sulfur_cube_archetype/bouncy",
        SulfurCold => "sulfur_cube_archetype/cold",
        SulfurExplosive => "sulfur_cube_archetype/explosive",
        SulfurFastFlat => "sulfur_cube_archetype/fast_flat",
        SulfurFastSliding => "sulfur_cube_archetype/fast_sliding",
        SulfurHighResistance => "sulfur_cube_archetype/high_resistance",
        SulfurHot => "sulfur_cube_archetype/hot",
        SulfurLight => "sulfur_cube_archetype/light",
        SulfurRegular => "sulfur_cube_archetype/regular",
        SulfurSlowBouncy => "sulfur_cube_archetype/slow_bouncy",
        SulfurSlowFlat => "sulfur_cube_archetype/slow_flat",
        SulfurSlowSliding => "sulfur_cube_archetype/slow_sliding",
        SulfurSticky => "sulfur_cube_archetype/sticky",
        // Entity interactions, equipment pickup and farming.
        DuplicatesAllays => "duplicates_allays",
        Axes => "axes",
        Spears => "spears",
        VillagerPicksUp => "villager_picks_up",
        VillagerPlantableSeeds => "villager_plantable_seeds",
        PandaEatsFromGround => "panda_eats_from_ground",
        CatCollarDyes => "cat_collar_dyes",
        WolfCollarDyes => "wolf_collar_dyes",
        ShearableFromCopperGolem => "shearable_from_copper_golem",
        WitherSkeletonDislikedWeapons => "wither_skeleton_disliked_weapons",
        // Block use and loom input slots.
        NoteBlockTopInstruments => "noteblock_top_instruments",
        DousesCampfires => "douses_campfires",
        LoomDyes => "loom_dyes",
        LoomPatterns => "loom_patterns",
        // v1.14 Track 5: `Creeper.mobInteract`.
        CreeperIgniters => "creeper_igniters",
    }
}

tag_enum! {
    /// The biome tags the game's own code reads (Java's `BiomeTags` uses).
    BiomeTag {
        /// The wolf variants' spawn conditions (`wolf_variant/*.json`).
        IsJungle => "is_jungle",
        IsSavanna => "is_savanna",
        IsBadlands => "is_badlands",
        /// The cow, pig and chicken variants' spawn conditions.
        SpawnsWarmVariantFarmAnimals => "spawns_warm_variant_farm_animals",
        SpawnsColdVariantFarmAnimals => "spawns_cold_variant_farm_animals",
        /// The frog variants' spawn conditions.
        SpawnsWarmVariantFrogs => "spawns_warm_variant_frogs",
        SpawnsColdVariantFrogs => "spawns_cold_variant_frogs",
        /// `Rabbit.getRandomRabbitVariant`.
        SpawnsWhiteRabbits => "spawns_white_rabbits",
        SpawnsGoldRabbits => "spawns_gold_rabbits",
        /// `Fox.finalizeSpawn`.
        SpawnsSnowFoxes => "spawns_snow_foxes",
        /// v1.14 Track 4: `VillageSiege.tryToSetupSiege`.
        WithoutZombieSieges => "without_zombie_sieges",
    }
}

/// How a plant reads its support tag.
#[derive(Clone, Copy)]
enum Reads {
    /// The tag decides (`mayPlaceOn` is `state.is(tag)`).
    Only,
    /// The tag, or the plant's own test (an override tag).
    Or,
    /// Never on the tag, else the plant's own test.
    Not,
}

/// Each plant's support tag (Java 26.3's `Blocks` registrations and their
/// `mayPlaceOn`/`canSurvive`), with the blocks it also stands on whatever
/// the tag says: itself for the upper half of a double plant, a cane or
/// cactus on its own kind, and so on.
const PLANT_SUPPORT: &[(&str, BlockTag, Reads, &[&str])] = {
    use BlockTag::*;
    use Reads::*;
    const SELF: &[&str] = &[];
    &[
        ("dandelion", SupportsVegetation, Only, SELF),
        ("golden_dandelion", SupportsVegetation, Only, SELF),
        ("torchflower", SupportsVegetation, Only, SELF),
        ("poppy", SupportsVegetation, Only, SELF),
        ("blue_orchid", SupportsVegetation, Only, SELF),
        ("allium", SupportsVegetation, Only, SELF),
        ("azure_bluet", SupportsVegetation, Only, SELF),
        ("red_tulip", SupportsVegetation, Only, SELF),
        ("orange_tulip", SupportsVegetation, Only, SELF),
        ("white_tulip", SupportsVegetation, Only, SELF),
        ("pink_tulip", SupportsVegetation, Only, SELF),
        ("oxeye_daisy", SupportsVegetation, Only, SELF),
        ("cornflower", SupportsVegetation, Only, SELF),
        ("lily_of_the_valley", SupportsVegetation, Only, SELF),
        ("open_eyeblossom", SupportsVegetation, Only, SELF),
        ("closed_eyeblossom", SupportsVegetation, Only, SELF),
        ("oak_sapling", SupportsVegetation, Only, SELF),
        ("spruce_sapling", SupportsVegetation, Only, SELF),
        ("birch_sapling", SupportsVegetation, Only, SELF),
        ("jungle_sapling", SupportsVegetation, Only, SELF),
        ("acacia_sapling", SupportsVegetation, Only, SELF),
        ("cherry_sapling", SupportsVegetation, Only, SELF),
        ("dark_oak_sapling", SupportsVegetation, Only, SELF),
        ("pale_oak_sapling", SupportsVegetation, Only, SELF),
        ("poplar_sapling", SupportsVegetation, Only, SELF),
        ("short_grass", SupportsVegetation, Only, SELF),
        ("fern", SupportsVegetation, Only, SELF),
        ("tall_grass", SupportsVegetation, Only, SELF),
        ("large_fern", SupportsVegetation, Only, SELF),
        ("pitcher_plant", SupportsVegetation, Only, SELF),
        ("sunflower", SupportsVegetation, Only, SELF),
        ("lilac", SupportsVegetation, Only, SELF),
        ("rose_bush", SupportsVegetation, Only, SELF),
        ("peony", SupportsVegetation, Only, SELF),
        ("bush", SupportsVegetation, Only, SELF),
        ("red_shrub", SupportsVegetation, Only, SELF),
        ("firefly_bush", SupportsVegetation, Only, SELF),
        ("sweet_berry_bush", SupportsVegetation, Only, SELF),
        ("pink_petals", SupportsVegetation, Only, SELF),
        ("wildflowers", SupportsVegetation, Only, SELF),
        ("dead_bush", SupportsDryVegetation, Only, SELF),
        ("short_dry_grass", SupportsDryVegetation, Only, SELF),
        ("tall_dry_grass", SupportsDryVegetation, Only, SELF),
        ("wheat", SupportsCrops, Only, SELF),
        ("carrots", SupportsCrops, Only, SELF),
        ("potatoes", SupportsCrops, Only, SELF),
        ("beetroots", SupportsCrops, Only, SELF),
        ("torchflower_crop", SupportsCrops, Only, SELF),
        ("pitcher_crop", SupportsCrops, Only, SELF),
        ("pumpkin_stem", SupportsPumpkinStem, Only, SELF),
        ("attached_pumpkin_stem", SupportsPumpkinStem, Only, SELF),
        ("melon_stem", SupportsMelonStem, Only, SELF),
        ("attached_melon_stem", SupportsMelonStem, Only, SELF),
        ("sugar_cane", SupportsSugarCane, Only, SELF),
        ("cactus", SupportsCactus, Only, SELF),
        // `BambooStalkBlock.canSurvive` reads only the tag, which holds
        // bamboo itself.
        ("bamboo", SupportsBamboo, Only, &["-"]),
        ("bamboo_sapling", SupportsBamboo, Only, &["-"]),
        ("big_dripleaf", SupportsBigDripleaf, Only, &["big_dripleaf", "big_dripleaf_stem"]),
        ("big_dripleaf_stem", SupportsBigDripleaf, Only, SELF),
        ("small_dripleaf", SupportsSmallDripleaf, Or, SELF),
        ("azalea", SupportsAzalea, Only, SELF),
        ("flowering_azalea", SupportsAzalea, Only, SELF),
        ("mangrove_propagule", SupportsMangrovePropagule, Only, SELF),
        ("nether_sprouts", SupportsNetherSprouts, Only, SELF),
        ("nether_wart", SupportsNetherWart, Only, SELF),
        ("warped_fungus", SupportsWarpedFungus, Only, SELF),
        ("crimson_fungus", SupportsCrimsonFungus, Only, SELF),
        ("warped_roots", SupportsWarpedRoots, Only, SELF),
        ("crimson_roots", SupportsCrimsonRoots, Only, SELF),
        ("wither_rose", SupportsWitherRose, Only, SELF),
        ("lily_pad", SupportsLilyPad, Only, SELF),
        ("frogspawn", SupportsFrogspawn, Only, SELF),
        ("cactus_flower", SupportOverrideCactusFlower, Or, SELF),
        ("seagrass", CannotSupportSeagrass, Not, SELF),
        ("tall_seagrass", CannotSupportSeagrass, Not, SELF),
        ("kelp", CannotSupportKelp, Not, &["kelp", "kelp_plant"]),
        ("kelp_plant", CannotSupportKelp, Not, &["kelp", "kelp_plant"]),
    ]
};

/// What the packs changed of one tag: a bit per index for "the packs
/// changed this id's membership" and a bit for what it now is.
struct Delta {
    changed: Box<[u64]>,
    value: Box<[u64]>,
}

impl Delta {
    fn new(bits: usize) -> Self {
        let words = bits.div_ceil(64);
        Self { changed: vec![0; words].into_boxed_slice(), value: vec![0; words].into_boxed_slice() }
    }

    fn set(&mut self, i: usize, value: bool) {
        let (w, bit) = (i / 64, 1u64 << (i % 64));
        if let (Some(c), Some(v)) = (self.changed.get_mut(w), self.value.get_mut(w)) {
            *c |= bit;
            if value {
                *v |= bit;
            }
        }
    }

    #[inline]
    fn get(&self, i: usize) -> Option<bool> {
        let (w, bit) = (i / 64, 1u64 << (i % 64));
        (self.changed.get(w)? & bit != 0).then(|| self.value[w] & bit != 0)
    }
}

/// The ids a pack's resolution of a tag adds to and takes out of Java's.
struct Diff<'a> {
    added: FxHashSet<&'a str>,
    removed: FxHashSet<&'a str>,
}

impl<'a> Diff<'a> {
    fn of(ours: &'a [String], builtin: &'a [String]) -> Self {
        let o: FxHashSet<&str> = ours.iter().map(String::as_str).collect();
        let b: FxHashSet<&str> = builtin.iter().map(String::as_str).collect();
        Self { added: o.difference(&b).copied().collect(), removed: b.difference(&o).copied().collect() }
    }

    /// `Some(now in the tag)` for an id whose membership changed.
    fn get(&self, id: &str) -> Option<bool> {
        if self.added.contains(id) {
            Some(true)
        } else if self.removed.contains(id) {
            Some(false)
        } else {
            None
        }
    }
}

/// An entity tag's changes: mobs by kind, and the changed ids themselves
/// for the entity types that aren't mobs (arrows, boats, the player).
struct EntityDelta {
    mobs: Delta,
    ids: FxHashMap<String, bool>,
}

/// The installed tables.
#[derive(Default)]
pub(super) struct Tables {
    entity: Vec<Option<EntityDelta>>,
    block: Vec<Option<Delta>>,
    item: Vec<Option<Delta>>,
    biome: Vec<Option<Delta>>,
    /// Bit 0 overworld, 1 nether, 2 end.
    infiniburn: Option<Box<[u8]>>,
    /// Per state, 1 + the plant's [`PLANT_SUPPORT`] row, or 0; built when a
    /// pack changes a support tag.
    plant: Option<Box<[u8]>>,
    /// v1.9 Track 7: `#swimmable` (water, lava) when a pack changed it.
    swimmable: Option<[bool; 2]>,
}

#[inline]
fn lookup<T>(f: impl FnOnce(&Tables) -> Option<T>) -> Option<T> {
    active::read(active::TAGS, |a| f(a.tables.as_ref()?))
}

impl Tables {
    #[inline]
    fn block(&self, tag: BlockTag, block: Block) -> Option<bool> {
        self.block.get(tag as usize)?.as_ref()?.get(usize::from(block.0))
    }

    #[inline]
    fn biome(&self, tag: BiomeTag, biome: Biome) -> Option<bool> {
        self.biome.get(tag as usize)?.as_ref()?.get(biome as usize)
    }
}

/// A pack's answer for whether `kind` is in `tag`: `Some` when the packs
/// added the mob to the tag or took it out, `None` while they left its
/// membership as built in (the caller's own table stands).
#[inline]
pub fn entity(tag: EntityTag, kind: MobKind) -> Option<bool> {
    lookup(|t| t.entity.get(tag as usize)?.as_ref()?.mobs.get(kind as usize))
}

/// [`entity`] for an entity type by its Java id (`arrow`, `player`,
/// `oak_boat`): the types that aren't mobs.
pub fn entity_id(tag: EntityTag, id: &str) -> Option<bool> {
    lookup(|t| t.entity.get(tag as usize)?.as_ref()?.ids.get(id).copied())
}

/// [`entity`] for the player's entity type (`player`).
pub fn player(tag: EntityTag) -> Option<bool> {
    entity_id(tag, "player")
}

/// Whether a spear's contact may take the mob off its mount: not one a
/// pack put in `#cannot_be_dismounted_by_item_usage`.
pub fn spear_dismounts(kind: MobKind) -> bool {
    entity(EntityTag::CannotBeDismountedByItemUsage, kind) != Some(true)
}

/// [`spear_dismounts`] for a player.
pub fn spear_dismounts_player() -> bool {
    player(EntityTag::CannotBeDismountedByItemUsage) != Some(true)
}

/// `Projectile.mayBreak`'s `#impact_projectiles` for the projectile with
/// Java id `id`: a pack's change, else the game's own `builtin`.
pub fn impact_projectile(id: &str, builtin: bool) -> bool {
    entity_id(EntityTag::ImpactProjectiles, id).unwrap_or(builtin)
}

/// A pack's answer for whether `block` is in `tag`: `Some` when the packs
/// added its Java block to the tag or took it out, `None` while they left
/// it as built in.
#[inline]
pub fn block(tag: BlockTag, block: Block) -> Option<bool> {
    lookup(|t| t.block(tag, block))
}

/// Whether a pack changed any block's membership of `tag`.
#[inline]
pub fn block_changed(tag: BlockTag) -> bool {
    lookup(|t| t.block.get(tag as usize)?.as_ref().map(|_| ())).is_some()
}

/// `game_tags::block(tag, b)`, else `builtin`.
#[inline]
pub fn block_or(tag: BlockTag, b: Block, builtin: impl FnOnce() -> bool) -> bool {
    block(tag, b).unwrap_or_else(builtin)
}

/// v1.14 Track 2: the tag of the blocks Java's plant `id` stands on, if no
/// other test of the plant's decides too.
pub fn support_tag(id: &str) -> Option<BlockTag> {
    PLANT_SUPPORT.iter().find(|(plant, _, reads, _)| *plant == id && matches!(reads, Reads::Only)).map(|row| row.1)
}

/// A pack's answer for whether `plant` can stand on `below`, from the
/// plant's support tag (`VegetationBlock.mayPlaceOn` and the other
/// plants'), or `None` for the game's own rule: the packs left that
/// membership alone, `below` is a block the plant stands on whatever the
/// tag says, or the plant reads no tag.
pub fn plant_support(plant: Block, below: Block) -> Option<bool> {
    let a = active::snapshot(active::TAGS)?;
    let tables = a.tables.as_ref()?;
    let row = *tables.plant.as_ref()?.get(usize::from(plant.0))?;
    let (id, tag, reads, also) = *PLANT_SUPPORT.get(usize::from(row).checked_sub(1)?)?;
    let under = crate::commands::blocks::state_java_id(below);
    if under.is_some_and(|u| (also.is_empty() && u == id) || also.contains(&u)) {
        return None;
    }
    match (reads, tables.block(tag, below)?) {
        (Reads::Only, v) => Some(v),
        (Reads::Or, v) => v.then_some(true),
        (Reads::Not, v) => v.then_some(false),
    }
}

/// v1.9 Track 7: whether the player swims in water (`lava` false) or
/// lava: Java 26.4's `#swimmable` fluid tag (`Entity.updateSwimming`), as a
/// pack changes it, else water only.
#[inline]
pub fn swimmable(lava: bool) -> bool {
    match lookup(|t| t.swimmable) {
        Some(s) => s[usize::from(lava)],
        None => !lava,
    }
}

/// A pack's answer for whether `item` is in `tag`, as [`block`].
#[inline]
pub fn item(tag: ItemTag, item: Item) -> Option<bool> {
    lookup(|t| t.item.get(tag as usize)?.as_ref()?.get(usize::from(item.0)))
}

/// `game_tags::item(tag, item)`, else `builtin`.
#[inline]
pub fn item_or(tag: ItemTag, item: Item, builtin: impl FnOnce() -> bool) -> bool {
    self::item(tag, item).unwrap_or_else(builtin)
}

/// The food tag `Animal.isFood` reads for a mob of `kind`, where the game's
/// breeding item is that tag (horses and llamas eat more than they breed
/// with, so they aren't here).
pub fn breeding_tag(kind: MobKind) -> Option<ItemTag> {
    use ItemTag::*;
    Some(match kind {
        MobKind::Sniffer => SnifferFood,
        MobKind::Bee => BeeFood,
        MobKind::Cow | MobKind::Mooshroom => CowFood,
        MobKind::Sheep => SheepFood,
        MobKind::Frog | MobKind::Tadpole => FrogFood,
        MobKind::Panda => PandaFood,
        MobKind::Armadillo => ArmadilloFood,
        MobKind::Ocelot => OcelotFood,
        MobKind::Pig => PigFood,
        MobKind::Chicken => ChickenFood,
        MobKind::Wolf => WolfFood,
        MobKind::Fox => FoxFood,
        MobKind::Rabbit => RabbitFood,
        MobKind::Goat => GoatFood,
        MobKind::Cat => CatFood,
        MobKind::Hoglin => HoglinFood,
        MobKind::Strider => StriderFood,
        MobKind::Turtle => TurtleFood,
        MobKind::Axolotl => AxolotlFood,
        MobKind::Camel => CamelFood,
        MobKind::Nautilus => NautilusFood,
        _ => return None,
    })
}

/// A pack's answer for whether `biome` is in `tag`, as [`block`].
#[inline]
pub fn biome(tag: BiomeTag, biome: Biome) -> Option<bool> {
    lookup(|t| t.biome(tag, biome))
}

/// [`biome`] for a biome by its Java id (`minecraft:` optional).
pub fn biome_named(tag: BiomeTag, name: &str) -> Option<bool> {
    lookup(|t| t.biome(tag, Biome::from_name(name.strip_prefix("minecraft:").unwrap_or(name))?))
}

/// A spawn choice between biome tags that share no biome: the value of
/// the tag the packs put `biome` in, `fallback` when they took it out of
/// the tag that gave the game's own choice `builtin`, else `builtin`.
pub fn biome_pick<T: Copy + PartialEq>(biome: Biome, builtin: T, tags: &[(BiomeTag, T)], fallback: T) -> T {
    let Some(a) = active::snapshot(active::TAGS) else { return builtin };
    let Some(tables) = &a.tables else { return builtin };
    if let Some((_, v)) = tags.iter().find(|(t, _)| tables.biome(*t, biome) == Some(true)) {
        return *v;
    }
    if tags.iter().any(|(t, v)| *v == builtin && tables.biome(*t, biome) == Some(false)) {
        return fallback;
    }
    builtin
}

/// A pack's answer for whether fire on `below` burns forever in
/// `dimension` (`DimensionType.infiniburn`), or `None` while the
/// `infiniburn_*` tags are as built in.
pub fn infiniburn(below: Block, dimension: crate::world::terrain::Dimension) -> Option<bool> {
    let bit = match dimension.environment() {
        crate::world::terrain::Dimension::Nether => 2,
        crate::world::terrain::Dimension::End => 4,
        _ => 1,
    };
    lookup(|t| Some(t.infiniburn.as_ref()?.get(usize::from(below.0)).is_some_and(|b| b & bit != 0)))
}

const INFINIBURN: [&str; 3] = ["infiniburn_overworld", "infiniburn_nether", "infiniburn_end"];

/// Every tag the game's behaviour reads, by kind: what a LAN guest needs
/// of its host's packs (v1.8 Track 2, LAN tag 22).
pub fn read_tags() -> Vec<(&'static str, &'static str)> {
    let mut out: Vec<(&'static str, &'static str)> = Vec::new();
    out.extend(crate::content::mining::TOOL_TAGS.iter().map(|t| ("block", *t)));
    out.extend(crate::content::mining::TIER_TAGS.iter().map(|(_, t)| ("block", *t)));
    out.extend(INFINIBURN.iter().map(|t| ("block", *t)));
    out.extend(BlockTag::ALL.iter().map(|t| ("block", t.name())));
    out.extend(ItemTag::ALL.iter().map(|t| ("item", t.name())));
    out.extend(EntityTag::ALL.iter().map(|t| ("entity_type", t.name())));
    out.extend(BiomeTag::ALL.iter().map(|t| ("worldgen/biome", t.name())));
    out.push(("fluid", "swimmable"));
    out.push(("block_sound_set", "sounds_wooden"));
    out
}

/// One tag's [`Delta`] over `bits` indices, `id_of` naming each index's
/// Java id (`None` for an index that is nothing).
fn delta<'a>(diff: &Diff<'_>, bits: usize, id_of: impl Fn(usize) -> Option<&'a str>) -> Delta {
    let mut out = Delta::new(bits);
    for i in 0..bits {
        if let Some(v) = id_of(i).and_then(|id| diff.get(id)) {
            out.set(i, v);
        }
    }
    out
}

impl Tables {
    /// Resolve behaviour tables before publishing this install.
    pub(super) fn build(a: &Active) -> Option<Self> {
        crate::mods::content::seal();
        let changed = |kind: &str, tag: &str| !a.tag_unchanged(kind, tag);
        let mut out = Self::default();
        let diff = |kind: &'static str, tag: &'static str| {
            changed(kind, tag).then(|| {
                Diff::of(a.tag(kind, tag).unwrap_or(&[]), super::active::builtin_tag(kind, tag).unwrap_or(&[]))
            })
        };
        out.entity = EntityTag::ALL
            .iter()
            .map(|tag| {
                let d = diff("entity_type", tag.name())?;
                let names: Vec<String> =
                    MobKind::ALL.iter().map(|k| crate::entity::draw_distance::java_name(*k)).collect();
                let mut mobs = Delta::new(MobKind::ALL.len().max(256));
                for (kind, name) in MobKind::ALL.iter().zip(&names) {
                    if let Some(v) = d.get(name) {
                        mobs.set(*kind as usize, v);
                    }
                }
                let ids = d
                    .added
                    .iter()
                    .map(|id| (id.to_string(), true))
                    .chain(d.removed.iter().map(|id| (id.to_string(), false)))
                    .collect();
                Some(EntityDelta { mobs, ids })
            })
            .collect();
        out.block = BlockTag::ALL
            .iter()
            .map(|tag| {
                let d = diff("block", tag.name())?;
                Some(delta(&d, STATE_CAPACITY, |i| crate::commands::blocks::state_java_id(Block(i as u16))))
            })
            .collect();
        if ItemTag::ALL.iter().any(|t| changed("item", t.name())) {
            let item_ids: Vec<Option<String>> = (0..=u16::MAX)
                .map(|i| Item(i).is_valid().then(|| crate::content::advanced_tooltip::item_java_id(Item(i))))
                .collect();
            out.item = ItemTag::ALL
                .iter()
                .map(|tag| {
                    let d = diff("item", tag.name())?;
                    Some(delta(&d, usize::from(u16::MAX) + 1, |i| item_ids[i].as_deref()))
                })
                .collect();
        }
        out.biome = BiomeTag::ALL
            .iter()
            .map(|tag| {
                let d = diff("worldgen/biome", tag.name())?;
                Some(delta(&d, Biome::ALL.len(), |i| Biome::ALL.get(i).map(|b| b.name())))
            })
            .collect();
        if PLANT_SUPPORT.iter().any(|(_, t, _, _)| changed("block", t.name())) {
            let rows: rustc_hash::FxHashMap<&str, u8> =
                PLANT_SUPPORT.iter().enumerate().map(|(i, (id, ..))| (*id, i as u8 + 1)).collect();
            let table: Vec<u8> = (0..STATE_CAPACITY)
                .map(|i| {
                    let b = Block(i as u16);
                    // A hanging propagule reads the block above it.
                    if b.name().starts_with("hanging") {
                        return 0;
                    }
                    crate::commands::blocks::state_java_id(b).and_then(|id| rows.get(id).copied()).unwrap_or(0)
                })
                .collect();
            out.plant = Some(table.into_boxed_slice());
        }
        if changed("fluid", "swimmable") {
            let s = a.tag("fluid", "swimmable").unwrap_or(&[]);
            out.swimmable = Some([s.iter().any(|f| f == "water"), s.iter().any(|f| f == "lava")]);
        }
        let mut any = out.swimmable.is_some()
            || out.plant.is_some()
            || out.entity.iter().any(Option::is_some)
            || out.block.iter().any(Option::is_some)
            || out.item.iter().any(Option::is_some)
            || out.biome.iter().any(Option::is_some);
        if INFINIBURN.iter().any(|t| changed("block", t)) {
            let sets: Vec<&[String]> = INFINIBURN.iter().map(|t| a.tag("block", t).unwrap_or(&[])).collect();
            let table: Vec<u8> = (0..STATE_CAPACITY)
                .map(|id| {
                    let name = crate::commands::blocks::java_id(Block(id as u16));
                    sets.iter()
                        .enumerate()
                        .fold(0u8, |acc, (i, set)| if set.iter().any(|s| s == name) { acc | (1 << i) } else { acc })
                })
                .collect();
            out.infiniburn = Some(table.into_boxed_slice());
            any = true;
        }
        any.then_some(out)
    }
}
