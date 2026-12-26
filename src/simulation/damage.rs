//! Java 26.3's damage types and damage type tags
//! (`data/minecraft/damage_type/*.json`, `data/minecraft/tags/damage_type/*.json`,
//! `net.minecraft.world.damagesource.DamageType`/`DamageTypes`/`DamageSources`).
//!
//! Every hit on a player carries a [`Cause`]: its Java [`DamageType`] and the
//! death message VoxelCraft shows ("Player <text>"). The damage rules read the
//! type's tags (armor, Resistance, Fire Resistance, the protection
//! enchantments, the totem and the player damage game rules), never the text.
//! `tests/java_damage_types.rs` checks the table against the extracted fixture.

/// `DamageScaling`: whether difficulty scales the damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DamageScaling {
    Never,
    WhenCausedByLivingNonPlayer,
    Always,
}

/// `DamageEffects`: the hurt sound family.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DamageEffects {
    Hurt,
    Thorns,
    Drowning,
    Burning,
    Poking,
    Freezing,
}

/// `DeathMessageType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum DeathMessageType {
    Default,
    FallVariants,
    IntentionalGameDesign,
}

macro_rules! ids {
    ($(#[$meta:meta])* $vis:vis enum $name:ident { $($variant:ident = $id:literal,)* }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
        $vis enum $name { $($variant,)* }

        impl $name {
            /// Every value, in Java registry id order.
            pub const ALL: &'static [$name] = &[$($name::$variant,)*];

            /// The Java registry id, without the `minecraft:` namespace.
            pub const fn id(self) -> &'static str {
                match self { $($name::$variant => $id,)* }
            }

            /// The value with this Java id (with or without `minecraft:`).
            pub fn from_id(id: &str) -> Option<Self> {
                let id = id.strip_prefix("minecraft:").unwrap_or(id);
                match id { $($id => Some($name::$variant),)* _ => None }
            }
        }
    };
}

ids! {
    /// A Java damage type (`Registries.DAMAGE_TYPE`). Not saved: a dead
    /// player's save keeps the death text, and the type is derived when hit.
    /// New Java types go at the end.
    pub enum DamageType {
        Arrow = "arrow",
        BadRespawnPoint = "bad_respawn_point",
        Cactus = "cactus",
        Campfire = "campfire",
        Cramming = "cramming",
        DragonBreath = "dragon_breath",
        Drown = "drown",
        DryOut = "dry_out",
        EnderPearl = "ender_pearl",
        Explosion = "explosion",
        Fall = "fall",
        FallingAnvil = "falling_anvil",
        FallingBlock = "falling_block",
        FallingStalactite = "falling_stalactite",
        Fireball = "fireball",
        Fireworks = "fireworks",
        FlyIntoWall = "fly_into_wall",
        Freeze = "freeze",
        Generic = "generic",
        GenericKill = "generic_kill",
        HotFloor = "hot_floor",
        InFire = "in_fire",
        InWall = "in_wall",
        IndirectMagic = "indirect_magic",
        Lava = "lava",
        LightningBolt = "lightning_bolt",
        MaceSmash = "mace_smash",
        Magic = "magic",
        MobAttack = "mob_attack",
        MobAttackNoAggro = "mob_attack_no_aggro",
        MobProjectile = "mob_projectile",
        OnFire = "on_fire",
        OutOfWorld = "out_of_world",
        OutsideBorder = "outside_border",
        PlayerAttack = "player_attack",
        PlayerExplosion = "player_explosion",
        SonicBoom = "sonic_boom",
        Spear = "spear",
        Spit = "spit",
        Stalagmite = "stalagmite",
        Starve = "starve",
        Sting = "sting",
        SulfurCubeHot = "sulfur_cube_hot",
        SweetBerryBush = "sweet_berry_bush",
        Thorns = "thorns",
        Thrown = "thrown",
        Trident = "trident",
        UnattributedFireball = "unattributed_fireball",
        WindCharge = "wind_charge",
        Wither = "wither",
        WitherSkull = "wither_skull",
    }
}

ids! {
    /// A Java damage type tag (`DamageTypeTags`).
    pub enum DamageTag {
        AlwaysHurtsEnderDragons = "always_hurts_ender_dragons",
        AlwaysKillsArmorStands = "always_kills_armor_stands",
        AlwaysMostSignificantFall = "always_most_significant_fall",
        AlwaysTriggersSilverfish = "always_triggers_silverfish",
        AvoidsGuardianThorns = "avoids_guardian_thorns",
        BurnFromStepping = "burn_from_stepping",
        BurnsArmorStands = "burns_armor_stands",
        BypassesArmor = "bypasses_armor",
        BypassesCooldown = "bypasses_cooldown",
        BypassesEffects = "bypasses_effects",
        BypassesEnchantments = "bypasses_enchantments",
        BypassesInvulnerability = "bypasses_invulnerability",
        BypassesResistance = "bypasses_resistance",
        BypassesShield = "bypasses_shield",
        BypassesWolfArmor = "bypasses_wolf_armor",
        CanBreakArmorStand = "can_break_armor_stand",
        // v1.9 Track 7: Java 26.4's, read by `AbstractDragonSittingPhase`.
        CannotHurtPerchingEnderDragon = "cannot_hurt_perching_ender_dragon",
        DamagesHelmet = "damages_helmet",
        IgnitesArmorStands = "ignites_armor_stands",
        IsDrowning = "is_drowning",
        IsExplosion = "is_explosion",
        IsFall = "is_fall",
        IsFire = "is_fire",
        IsFreezing = "is_freezing",
        IsLightning = "is_lightning",
        IsPlayerAttack = "is_player_attack",
        IsProjectile = "is_projectile",
        MaceSmash = "mace_smash",
        NoAnger = "no_anger",
        // v1.9 Track 7: Java 26.4's, empty in vanilla
        // (`LivingEntity.hurtServer` plays no hurt sound for its types).
        NoHurtSound = "no_hurt_sound",
        NoImpact = "no_impact",
        NoKnockback = "no_knockback",
        NoWolfRetaliation = "no_wolf_retaliation",
        PanicCauses = "panic_causes",
        PanicEnvironmentalCauses = "panic_environmental_causes",
        SulfurCubeWithBlockImmuneTo = "sulfur_cube_with_block_immune_to",
        WitchResistantTo = "witch_resistant_to",
        WitherImmuneTo = "wither_immune_to",
    }
}

impl DamageType {
    /// `message_id`: the `death.attack.<id>` translation key suffix.
    pub const fn message_id(self) -> &'static str {
        use DamageType as T;
        match self {
            T::Arrow => "arrow",
            T::BadRespawnPoint => "badRespawnPoint",
            T::Cactus => "cactus",
            T::Campfire | T::InFire => "inFire",
            T::Cramming => "cramming",
            T::DragonBreath => "dragonBreath",
            T::Drown => "drown",
            T::DryOut => "dryout",
            T::EnderPearl | T::Fall => "fall",
            T::Explosion => "explosion",
            T::FallingAnvil => "anvil",
            T::FallingBlock => "fallingBlock",
            T::FallingStalactite => "fallingStalactite",
            T::Fireball => "fireball",
            T::Fireworks => "fireworks",
            T::FlyIntoWall => "flyIntoWall",
            T::Freeze => "freeze",
            T::Generic => "generic",
            T::GenericKill => "genericKill",
            T::HotFloor => "hotFloor",
            T::InWall => "inWall",
            T::IndirectMagic => "indirectMagic",
            T::Lava => "lava",
            T::LightningBolt => "lightningBolt",
            T::MaceSmash => "mace_smash",
            T::Magic => "magic",
            T::MobAttack | T::MobAttackNoAggro | T::MobProjectile | T::Spit | T::WindCharge => "mob",
            T::OnFire | T::UnattributedFireball => "onFire",
            T::OutOfWorld => "outOfWorld",
            T::OutsideBorder => "outsideBorder",
            T::PlayerAttack => "player",
            T::PlayerExplosion => "explosion.player",
            T::SonicBoom => "sonic_boom",
            T::Spear => "spear",
            T::Stalagmite => "stalagmite",
            T::Starve => "starve",
            T::Sting => "sting",
            T::SulfurCubeHot => "sulfurCubeHot",
            T::SweetBerryBush => "sweetBerryBush",
            T::Thorns => "thorns",
            T::Thrown => "thrown",
            T::Trident => "trident",
            T::Wither => "wither",
            T::WitherSkull => "witherSkull",
        }
    }

    /// Food exhaustion a hit costs when it takes health (`Player.actuallyHurt`).
    pub const fn exhaustion(self) -> f32 {
        use DamageType as T;
        match self {
            T::OnFire
            | T::InWall
            | T::Cramming
            | T::Drown
            | T::Starve
            | T::Fall
            | T::EnderPearl
            | T::FlyIntoWall
            | T::OutOfWorld
            | T::Generic
            | T::Magic
            | T::Wither
            | T::DragonBreath
            | T::Freeze
            | T::Stalagmite
            | T::IndirectMagic
            | T::SonicBoom
            | T::OutsideBorder
            | T::GenericKill => 0.0,
            _ => 0.1,
        }
    }

    pub const fn scaling(self) -> DamageScaling {
        use DamageType as T;
        match self {
            T::Explosion | T::PlayerExplosion | T::SonicBoom | T::BadRespawnPoint => DamageScaling::Always,
            _ => DamageScaling::WhenCausedByLivingNonPlayer,
        }
    }

    pub const fn effects(self) -> DamageEffects {
        use DamageType as T;
        match self {
            T::InFire
            | T::Campfire
            | T::OnFire
            | T::Lava
            | T::HotFloor
            | T::SulfurCubeHot
            | T::UnattributedFireball
            | T::Fireball => DamageEffects::Burning,
            T::Drown => DamageEffects::Drowning,
            T::SweetBerryBush => DamageEffects::Poking,
            T::Freeze => DamageEffects::Freezing,
            T::Thorns => DamageEffects::Thorns,
            _ => DamageEffects::Hurt,
        }
    }

    pub const fn death_message_type(self) -> DeathMessageType {
        match self {
            DamageType::Fall | DamageType::EnderPearl => DeathMessageType::FallVariants,
            DamageType::BadRespawnPoint => DeathMessageType::IntentionalGameDesign,
            _ => DeathMessageType::Default,
        }
    }

    /// Whether this type is in `tag` (`DamageSource.is(TagKey)`), with the
    /// tags' `#tag` references expanded.
    pub fn is(self, tag: DamageTag) -> bool {
        use DamageTag as G;
        use DamageType as T;
        match tag {
            G::AlwaysHurtsEnderDragons => self.is(G::IsExplosion),
            G::AlwaysKillsArmorStands => {
                matches!(self, T::Arrow | T::Trident | T::Fireball | T::WitherSkull | T::WindCharge)
            }
            G::AlwaysMostSignificantFall => self == T::OutOfWorld,
            G::AlwaysTriggersSilverfish => self == T::Magic,
            G::AvoidsGuardianThorns => matches!(self, T::Magic | T::Thorns) || self.is(G::IsExplosion),
            G::BurnFromStepping => matches!(self, T::Campfire | T::HotFloor | T::SulfurCubeHot),
            G::BurnsArmorStands => self == T::OnFire,
            G::BypassesArmor => matches!(
                self,
                T::OnFire
                    | T::InWall
                    | T::Cramming
                    | T::Drown
                    | T::FlyIntoWall
                    | T::Generic
                    | T::Wither
                    | T::DragonBreath
                    | T::Starve
                    | T::Fall
                    | T::EnderPearl
                    | T::Freeze
                    | T::Stalagmite
                    | T::Magic
                    | T::IndirectMagic
                    | T::OutOfWorld
                    | T::GenericKill
                    | T::SonicBoom
                    | T::OutsideBorder
            ),
            // v1.9 Track 7: Java 26.4 put `generic_kill` here (empty in 26.3).
            G::BypassesCooldown => self == T::GenericKill,
            G::CannotHurtPerchingEnderDragon => matches!(self, T::Arrow | T::Thrown | T::Trident | T::WindCharge),
            G::NoHurtSound => false,
            G::BypassesEffects => self == T::Starve,
            G::BypassesEnchantments => self == T::SonicBoom,
            G::BypassesInvulnerability | G::BypassesResistance => matches!(self, T::OutOfWorld | T::GenericKill),
            G::BypassesShield => {
                self.is(G::BypassesArmor)
                    || matches!(
                        self,
                        T::Cactus
                            | T::Campfire
                            | T::DryOut
                            | T::FallingAnvil
                            | T::FallingStalactite
                            | T::HotFloor
                            | T::SulfurCubeHot
                            | T::InFire
                            | T::Lava
                            | T::LightningBolt
                            | T::SweetBerryBush
                    )
            }
            G::BypassesWolfArmor => {
                self.is(G::BypassesInvulnerability)
                    || matches!(
                        self,
                        T::Cramming
                            | T::Drown
                            | T::DryOut
                            | T::Freeze
                            | T::InWall
                            | T::IndirectMagic
                            | T::Magic
                            | T::OutsideBorder
                            | T::Starve
                            | T::Thorns
                            | T::Wither
                    )
            }
            G::CanBreakArmorStand => self == T::PlayerExplosion || self.is(G::IsPlayerAttack),
            G::DamagesHelmet => matches!(self, T::FallingAnvil | T::FallingBlock | T::FallingStalactite),
            G::IgnitesArmorStands => matches!(self, T::InFire | T::Campfire),
            G::IsDrowning => self == T::Drown,
            G::IsExplosion => matches!(self, T::Fireworks | T::Explosion | T::PlayerExplosion | T::BadRespawnPoint),
            G::IsFall => matches!(self, T::Fall | T::EnderPearl | T::Stalagmite),
            G::IsFire => matches!(
                self,
                T::InFire
                    | T::Campfire
                    | T::OnFire
                    | T::Lava
                    | T::HotFloor
                    | T::SulfurCubeHot
                    | T::UnattributedFireball
                    | T::Fireball
            ),
            G::IsFreezing => self == T::Freeze,
            G::IsLightning => self == T::LightningBolt,
            G::IsPlayerAttack => matches!(self, T::PlayerAttack | T::Spear | T::MaceSmash),
            G::IsProjectile => matches!(
                self,
                T::Arrow
                    | T::Trident
                    | T::MobProjectile
                    | T::UnattributedFireball
                    | T::Fireball
                    | T::WitherSkull
                    | T::Thrown
                    | T::WindCharge
            ),
            G::MaceSmash => self == T::MaceSmash,
            G::NoAnger => self == T::MobAttackNoAggro,
            G::NoImpact => self == T::Drown,
            G::NoKnockback => matches!(
                self,
                T::Explosion
                    | T::PlayerExplosion
                    | T::BadRespawnPoint
                    | T::InFire
                    | T::LightningBolt
                    | T::OnFire
                    | T::Lava
                    | T::HotFloor
                    | T::SulfurCubeHot
                    | T::InWall
                    | T::Cramming
                    | T::Drown
                    | T::Starve
                    | T::Cactus
                    | T::Fall
                    | T::EnderPearl
                    | T::FlyIntoWall
                    | T::OutOfWorld
                    | T::Generic
                    | T::Magic
                    | T::Wither
                    | T::DragonBreath
                    | T::DryOut
                    | T::SweetBerryBush
                    | T::Freeze
                    | T::Stalagmite
                    | T::OutsideBorder
                    | T::GenericKill
                    | T::Campfire
                    | T::Spear
            ),
            G::NoWolfRetaliation => self == T::SulfurCubeHot,
            G::PanicCauses => {
                self.is(G::PanicEnvironmentalCauses)
                    || self.is(G::IsPlayerAttack)
                    || matches!(
                        self,
                        T::Arrow
                            | T::DragonBreath
                            | T::Explosion
                            | T::Fireball
                            | T::Fireworks
                            | T::IndirectMagic
                            | T::Magic
                            | T::MobAttack
                            | T::MobProjectile
                            | T::PlayerExplosion
                            | T::SonicBoom
                            | T::Sting
                            | T::Thrown
                            | T::Trident
                            | T::UnattributedFireball
                            | T::WindCharge
                            | T::Wither
                            | T::WitherSkull
                    )
            }
            G::PanicEnvironmentalCauses => matches!(
                self,
                T::Cactus
                    | T::Freeze
                    | T::HotFloor
                    | T::SulfurCubeHot
                    | T::InFire
                    | T::Lava
                    | T::LightningBolt
                    | T::OnFire
            ),
            G::SulfurCubeWithBlockImmuneTo => {
                self.is(G::IsExplosion)
                    || matches!(
                        self,
                        T::Arrow
                            | T::Cactus
                            | T::DryOut
                            | T::Fall
                            | T::FallingAnvil
                            | T::FallingBlock
                            | T::FallingStalactite
                            | T::Freeze
                            | T::MaceSmash
                            | T::HotFloor
                            | T::MobAttack
                            | T::MobAttackNoAggro
                            | T::MobProjectile
                            | T::PlayerAttack
                            | T::Spear
                            | T::Spit
                            | T::Stalagmite
                            | T::Sting
                            | T::SulfurCubeHot
                            | T::SweetBerryBush
                            | T::Thrown
                            | T::Trident
                            | T::WindCharge
                    )
            }
            G::WitchResistantTo => matches!(self, T::Magic | T::IndirectMagic | T::SonicBoom | T::Thorns),
            G::WitherImmuneTo => self == T::Drown,
        }
    }
}

/// v1.0 gap Track 8f: how a cause's text stands for the player behind it
/// (`%2$s`) until the game puts in their name ([`with_player_name`]).
pub const PLAYER: &str = "a player";

/// v1.0 gap Track 8f: `text` (a death message ending in [`PLAYER`]) with
/// the player's profile name in its place, as Java names them by their
/// display name ("was slain by Alex"). Other texts come back unchanged.
pub fn with_player_name(text: &str, name: &str) -> String {
    match text.strip_suffix(PLAYER) {
        Some(head) if !name.is_empty() => format!("{head}{name}"),
        _ => text.to_string(),
    }
}

/// What hurt a player: the Java damage type and the death message
/// VoxelCraft shows for it ("Player <text>"). The text is what a dead
/// player's save keeps; the rules only read `kind`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Cause {
    pub kind: DamageType,
    pub text: &'static str,
    /// v1.0 gap Track 8d: primed TNT's blast, which `ServerLevel.explode`
    /// gives `ExplosionInteraction.TNT` though its message is the plain
    /// `death.attack.explosion` of any ownerless blast. Never saved.
    pub tnt: bool,
    /// v1.0 gap Track 8e: the living entity behind the damage (Java's
    /// `DamageSource.getEntity`, for a blast `Explosion.getIndirectSourceEntity`),
    /// which TNT the blast primes takes as its owner (`TntBlock.wasExploded`).
    /// Never saved; the death message is `text`.
    pub by: Option<crate::entity::trident::Owner>,
    /// `DamageSource.isCreativePlayer`: bypasses the persistent
    /// Invulnerable flag, leaving other immunities and cooldowns in place.
    pub creative_player: bool,
    /// v1.0 gap Track 8f: the player the message names when that isn't
    /// `by` (an End crystal a player broke: `explosion(crystal, player)`,
    /// whose blast has no indirect source). Never saved.
    pub names: Option<crate::entity::PlayerId>,
    /// v1.0 final F8: the player a tamed wolf's hit gives the kill credit
    /// to, its owner (`LivingEntity.resolvePlayerResponsibleForDamage`).
    /// Never saved.
    pub credit: Option<crate::entity::PlayerId>,
    /// v1.1 Track 3: the Breach level of the weapon behind the hit
    /// (`DamageSource.getWeaponItem`, which `CombatRules.getDamageAfterAbsorb`
    /// gives `EnchantmentHelper.modifyArmorEffectiveness`): -0.15 of the
    /// armor's fraction a level. Never saved.
    pub breach: u8,
}

impl Cause {
    pub const fn new(kind: DamageType, text: &'static str) -> Self {
        Self { kind, text, tnt: false, by: None, creative_player: false, names: None, credit: None, breach: 0 }
    }

    /// v1.0 final F8: this cause crediting `player` with the hit (a tamed
    /// wolf's owner).
    pub const fn credited(self, player: Option<crate::entity::PlayerId>) -> Self {
        Self { credit: player, ..self }
    }

    /// v1.0 gap Track 8f: this cause naming `player` in its message.
    pub const fn naming(self, player: crate::entity::PlayerId) -> Self {
        Self { names: Some(player), ..self }
    }

    /// v1.0 gap Track 8e: this cause with `by` as the entity behind it.
    pub const fn by(self, by: Option<crate::entity::trident::Owner>) -> Self {
        Self { by, ..self }
    }

    /// v1.1 Track 3: the hit's weapon has Breach `level` (a mace's).
    pub const fn with_breach(self, level: u8) -> Self {
        Self { breach: level, ..self }
    }

    /// v1.0 gap Track 8g: a thrown potion's or (`cloud`) its lingering
    /// cloud's harm, owned by `by` (a player or a witch).
    pub const fn potion_magic(by: Option<crate::entity::trident::Owner>, cloud: bool) -> Self {
        use crate::entity::trident::Owner;
        match by {
            Some(Owner::Player(_)) => Cause::PLAYER_POTION.by(by),
            Some(Owner::Mob(_)) => Cause::WITCH_POTION.by(by),
            None if cloud => Cause::CLOUD,
            None => Cause::SPLASH_POTION,
        }
    }

    /// A mob's melee hit (`DamageSources.mobAttack`).
    pub const fn mob(text: &'static str) -> Self {
        Self::new(DamageType::MobAttack, text)
    }

    /// Whether the damage type is in `tag`.
    pub fn is(self, tag: DamageTag) -> bool {
        self.kind.is(tag)
    }

    // Environment (`DamageSources`' fixed sources).
    pub const FALL: Cause = Cause::new(DamageType::Fall, super::survival::CAUSE_FALL);
    /// The agent's landing message (Java's `death.attack.fall`).
    pub const FALL_HARD: Cause = Cause::new(DamageType::Fall, "hit the ground too hard");
    /// `ThrownEnderpearl.onHit`'s 5 damage (`enderPearl()`).
    pub const ENDER_PEARL: Cause = Cause::new(DamageType::EnderPearl, super::survival::CAUSE_FALL);
    pub const DROWN: Cause = Cause::new(DamageType::Drown, super::survival::CAUSE_DROWN);
    pub const LAVA: Cause = Cause::new(DamageType::Lava, super::survival::CAUSE_LAVA);
    /// Burning after leaving the fire (`onFire()`).
    pub const ON_FIRE: Cause = Cause::new(DamageType::OnFire, super::survival::CAUSE_FIRE);
    /// Standing in a fire block (`BaseFireBlock.entityInside`, `inFire()`).
    pub const IN_FIRE: Cause = Cause::new(DamageType::InFire, "went up in flames");
    /// Standing on magma (`MagmaBlock.stepOn`, `hotFloor()`).
    pub const HOT_FLOOR: Cause = Cause::new(DamageType::HotFloor, "discovered the floor was lava");
    /// A lit campfire (`CampfireBlock.entityInside`, `campfire()`).
    pub const CAMPFIRE: Cause = Cause::new(DamageType::Campfire, "went up in flames");
    /// v1.14 Track 3: a cactus (`CactusBlock.entityInside`).
    pub const CACTUS: Cause = Cause::new(DamageType::Cactus, "was pricked to death");
    /// A sweet berry bush moved through (`SweetBerryBushBlock.entityInside`).
    pub const SWEET_BERRY_BUSH: Cause =
        Cause::new(DamageType::SweetBerryBush, "was poked to death by a sweet berry bush");
    /// The eyes inside a suffocating block (`Entity.isInWall`).
    pub const IN_WALL: Cause = Cause::new(DamageType::InWall, "suffocated in a wall");
    pub const STARVE: Cause = Cause::new(DamageType::Starve, super::survival::CAUSE_STARVE);
    /// v1.7 Track 5: beyond the world border's safe zone
    /// (`LivingEntity.baseTick`, `outOfBorder()`).
    pub const OUTSIDE_BORDER: Cause = Cause::new(DamageType::OutsideBorder, "left the confines of this world");
    pub const FALLING_STALACTITE: Cause = Cause::new(DamageType::FallingStalactite, super::survival::CAUSE_STALACTITE);
    /// v1.0 second gap round R15: a falling anvil (`DamageSources.anvil`):
    /// `death.attack.anvil`.
    pub const FALLING_ANVIL: Cause = Cause::new(DamageType::FallingAnvil, "was squashed by a falling anvil");
    pub const FALLING_BLOCK: Cause = Cause::new(DamageType::FallingBlock, "was squashed by a falling block");
    /// Landing on an upward pointed dripstone tip (`PointedDripstoneBlock.fallOn`,
    /// `stalagmite()`): `death.attack.stalagmite`.
    pub const STALAGMITE: Cause = Cause::new(DamageType::Stalagmite, "was impaled on a stalagmite");
    pub const FREEZE: Cause = Cause::new(DamageType::Freeze, super::survival::CAUSE_FREEZE);
    /// Drunk or commanded Instant Damage (`magic()`). VoxelCraft also uses it
    /// for splash potions, which Java types `indirect_magic`.
    pub const MAGIC: Cause = Cause::new(DamageType::Magic, super::survival::CAUSE_MAGIC);
    /// v1.0 gap Track 8g: a splash or lingering potion's Instant Damage
    /// (`HealOrHarmMobEffect.applyInstantaneousEffect`: `indirectMagic`,
    /// the potion or cloud the direct source and its owner the causing
    /// one), naming the player or witch that threw it, else the potion or
    /// cloud itself.
    pub const PLAYER_POTION: Cause = Cause::new(DamageType::IndirectMagic, "was killed by a player using magic");
    pub const WITCH_POTION: Cause = Cause::new(DamageType::IndirectMagic, "was killed by a witch using magic");
    pub const SPLASH_POTION: Cause = Cause::new(DamageType::IndirectMagic, "was killed by a splash potion using magic");
    pub const CLOUD: Cause = Cause::new(DamageType::IndirectMagic, "was killed by an area effect cloud using magic");
    pub const WITHER: Cause = Cause::new(DamageType::Wither, "withered away");
    /// v1.0 R2: `cramming()` from `LivingEntity.pushEntities`.
    pub const CRAMMING: Cause = Cause::new(DamageType::Cramming, "was squished too much");
    /// `/kill` (`genericKill()`).
    pub const GENERIC_KILL: Cause = Cause::new(DamageType::GenericKill, "was killed");
    pub const OUT_OF_WORLD: Cause = Cause::new(DamageType::OutOfWorld, "fell out of the world");
    pub const LIGHTNING: Cause = Cause::new(DamageType::LightningBolt, "was struck by lightning");

    // Projectiles.
    pub const ARROW: Cause = Cause::new(DamageType::Arrow, "was shot by an arrow");
    pub const PLAYER_ARROW: Cause = Cause::new(DamageType::Arrow, "was shot by a player");
    pub const SKELETON_ARROW: Cause = Cause::new(DamageType::Arrow, "was shot by a skeleton");
    pub const STRAY_ARROW: Cause = Cause::new(DamageType::Arrow, "was shot by a stray");
    pub const BOGGED_ARROW: Cause = Cause::new(DamageType::Arrow, "was shot by a bogged");
    pub const PARCHED_ARROW: Cause = Cause::new(DamageType::Arrow, "was shot by a parched");
    pub const PIGLIN_ARROW: Cause = Cause::new(DamageType::Arrow, "was shot by a piglin");
    pub const PILLAGER_ARROW: Cause = Cause::new(DamageType::Arrow, "was shot by a pillager");
    pub const DROWNED_TRIDENT: Cause = Cause::new(DamageType::Trident, "was impaled by a drowned");
    pub const PLAYER_TRIDENT: Cause = Cause::new(DamageType::Trident, "was impaled by a player");
    pub const BREEZE_WIND_CHARGE: Cause = Cause::new(DamageType::WindCharge, "was slain by a breeze");
    /// An ownerless wind charge names itself (`windCharge(charge, null)`,
    /// message id `mob`, v1.0 gap Track 8g): "was slain by Wind Charge".
    pub const WIND_CHARGE: Cause = Cause::new(DamageType::WindCharge, "was slain by a wind charge");
    /// v1.0 gap Track 8f: a player's wind charge (`windCharge(charge,
    /// owner)`, message id `mob`): "was slain by" its thrower.
    pub const PLAYER_WIND_CHARGE: Cause = Cause::new(DamageType::WindCharge, "was slain by a player");
    /// v1.9 Track 3: a player's ice ball (`thrown(ball, owner)`, message
    /// id `thrown`): "was pummeled by" its thrower.
    pub const PLAYER_THROWN: Cause = Cause::new(DamageType::Thrown, "was pummeled by a player");
    /// v1.9 Track 3: an ownerless ice ball (a dispenser's) names itself.
    pub const ICE_BALL: Cause = Cause::new(DamageType::Thrown, "was pummeled by an ice ball");
    /// v1.9 Track 4: a frostbite's ice ball (`thrown(ball, frostbite)`).
    pub const FROSTBITE_ICE_BALL: Cause = Cause::new(DamageType::Thrown, "was pummeled by a frostbite");
    /// `spit(spit, llama)`, message id `mob` (v1.0 gap Track 8g).
    pub const LLAMA_SPIT: Cause = Cause::new(DamageType::Spit, "was slain by a llama");
    /// A small fireball's direct hit (`fireball(fireball, blaze)`).
    pub const BLAZE_FIREBALL: Cause = Cause::new(DamageType::Fireball, "was fireballed by a blaze");
    /// v1.0 final F8: a ghast fireball's direct hit before its blast
    /// (`LargeFireball.onHitEntity`, `fireball(fireball, ghast)`), "was
    /// fireballed by" its owner.
    pub const GHAST_FIREBALL_HIT: Cause = Cause::new(DamageType::Fireball, "was fireballed by a ghast");
    /// v1.0 final F8: a fireball's direct hit with no owner
    /// (`unattributed_fireball`, message id `onFire`).
    pub const UNATTRIBUTED_FIREBALL: Cause = Cause::new(DamageType::UnattributedFireball, super::survival::CAUSE_FIRE);

    // Explosions (`DamageSources.explosion`: `player_explosion` when the
    // blast has both a direct and an indirect living source).
    pub const CREEPER: Cause = Cause::new(DamageType::PlayerExplosion, "was blown up by a creeper");
    /// A ghast fireball's blast (`LargeFireball.onHit`'s explosion, owned by the ghast).
    /// v1.0 gap Track 8g: `death.attack.explosion.player`, "was blown up by"
    /// the fireball's owner (a player who punched it back is named instead).
    pub const GHAST_FIREBALL: Cause = Cause::new(DamageType::PlayerExplosion, "was blown up by a ghast");
    /// Unowned primed TNT: `explosion(tnt, null)`, a direct entity and no
    /// causing one, worded `death.attack.explosion` ("%1$s blew up"), which
    /// names no one (v1.0 gap Track 8d). `ServerLevel.explode` still treats
    /// it as TNT (`ExplosionInteraction.TNT`).
    pub const TNT: Cause = Cause { tnt: true, ..Cause::new(DamageType::Explosion, "blew up") };
    /// An End crystal's blast with nobody behind the blow (`explosion(crystal,
    /// null)`, v1.0 gap Track 8c): `death.attack.explosion`, which names
    /// no one ("blew up"), as [`Cause::EXPLOSION`].
    pub const END_CRYSTAL: Cause = Cause::new(DamageType::Explosion, "blew up");
    /// v1.0 gap Track 8c: a blast a player set off (`explosion(crystal,
    /// player)` for an End crystal they broke), `player_explosion`'s
    /// `death.attack.explosion.player`, "was blown up by" the player.
    pub const PLAYER_EXPLOSION: Cause = Cause::new(DamageType::PlayerExplosion, "was blown up by a player");
    /// v0.16 Track G: a blast with no source (`death.attack.explosion`),
    /// the dragon respawn ritual's pillar blasts.
    pub const EXPLOSION: Cause = Cause::new(DamageType::Explosion, "blew up");
    /// `death.attack.dryout`: a water mob out of water (`dryOut`).
    /// v1.0 gap Track 8d: a guardian's beam's first hit
    /// (`indirectMagic`, `death.attack.indirectMagic`).
    pub const GUARDIAN_MAGIC: Cause = Cause::new(DamageType::IndirectMagic, "was killed by a guardian using magic");
    pub const DRY_OUT: Cause = Cause::new(DamageType::DryOut, "died from dehydration");
    /// v0.16 Track B: `death.attack.fireworks` and `death.attack.flyIntoWall`.
    pub const FIREWORKS: Cause = Cause::new(DamageType::Fireworks, "went off with a bang");
    pub const FLY_INTO_WALL: Cause = Cause::new(DamageType::FlyIntoWall, "experienced kinetic energy");
    /// Beds outside the Overworld and respawn anchors outside the Nether.
    pub const BAD_RESPAWN_POINT: Cause =
        Cause::new(DamageType::BadRespawnPoint, "was killed by [Intentional Game Design]");

    // Mobs.
    /// `Guardian.hurtServer`'s spikes (`thorns(guardian)`).
    pub const GUARDIAN_SPIKES: Cause = Cause::new(DamageType::Thorns, "was killed while trying to hurt a guardian");
    /// The laser's attack (`doHurtTarget`); VoxelCraft folds its
    /// `indirect_magic` part into the same hit.
    pub const GUARDIAN_BEAM: Cause = Cause::mob("was slain by a guardian");
    /// `sting(bee)`: `death.attack.sting`, which doesn't name the bee.
    pub const BEE_STING: Cause = Cause::new(DamageType::Sting, "was stung to death");
    pub const PUFFERFISH: Cause = Cause::mob("was slain by a pufferfish");
    /// `RamTarget.tick`'s `noAggroMobAttack(goat)` (v1.0 final F8: typed
    /// `mob_attack_no_aggro`, so it starts no kill credit but names the goat).
    pub const GOAT_RAM: Cause = Cause::new(DamageType::MobAttackNoAggro, "was slain by a goat");
    pub const ENDER_DRAGON: Cause = Cause::mob("was slain by the Ender Dragon");
    /// The dragon's breath cloud: Instant Damage from an owned area effect
    /// cloud, which `HealOrHarmMobEffect` types `indirect_magic`.
    /// v1.0 gap Track 8g: `indirectMagic(cloud, dragon)`, "was killed by
    /// Ender Dragon using magic".
    pub const DRAGON_BREATH: Cause =
        Cause::new(DamageType::IndirectMagic, "was killed by the Ender Dragon using magic");
    pub const WARDEN: Cause = Cause::mob("was slain by a warden");
    pub const SONIC_BOOM: Cause = Cause::new(DamageType::SonicBoom, "was obliterated by a sonically-charged shriek");

    // Players.
    pub const PLAYER_ATTACK: Cause = Cause::new(DamageType::PlayerAttack, "was slain by a player");
    /// `death.attack.thorns` ("%1$s was killed while trying to hurt %2$s"),
    /// the Thorns wearer named (v1.0 gap Track 8f).
    pub const THORNS: Cause = Cause::new(DamageType::Thorns, "was killed while trying to hurt a player");

    /// Every named cause, for the reference test and for [`Cause::legacy`]
    /// (the first cause with a text wins).
    pub const KNOWN: &'static [Cause] = &[
        Cause::FALL,
        Cause::FALL_HARD,
        Cause::ENDER_PEARL,
        Cause::DROWN,
        Cause::LAVA,
        Cause::ON_FIRE,
        Cause::IN_FIRE,
        Cause::HOT_FLOOR,
        Cause::CAMPFIRE,
        Cause::STARVE,
        Cause::FALLING_STALACTITE,
        Cause::FALLING_ANVIL,
        Cause::FALLING_BLOCK,
        Cause::STALAGMITE,
        Cause::FREEZE,
        Cause::MAGIC,
        Cause::PLAYER_POTION,
        Cause::WITCH_POTION,
        Cause::SPLASH_POTION,
        Cause::CLOUD,
        Cause::WITHER,
        Cause::GENERIC_KILL,
        Cause::OUT_OF_WORLD,
        Cause::LIGHTNING,
        Cause::ARROW,
        Cause::PLAYER_ARROW,
        Cause::SKELETON_ARROW,
        Cause::STRAY_ARROW,
        Cause::BOGGED_ARROW,
        Cause::PARCHED_ARROW,
        Cause::PIGLIN_ARROW,
        Cause::PILLAGER_ARROW,
        Cause::DROWNED_TRIDENT,
        Cause::PLAYER_TRIDENT,
        Cause::BREEZE_WIND_CHARGE,
        Cause::WIND_CHARGE,
        Cause::PLAYER_WIND_CHARGE,
        Cause::LLAMA_SPIT,
        Cause::PLAYER_THROWN,
        Cause::ICE_BALL,
        Cause::FROSTBITE_ICE_BALL,
        Cause::BLAZE_FIREBALL,
        Cause::GHAST_FIREBALL_HIT,
        Cause::UNATTRIBUTED_FIREBALL,
        Cause::CREEPER,
        Cause::GHAST_FIREBALL,
        // TNT's and an ownerless End crystal's blasts are worded as the plain
        // `explosion` (v1.0 gap Tracks 8c and 8d), which stands for all
        // three when a saved text is looked up.
        Cause::PLAYER_EXPLOSION,
        Cause::EXPLOSION,
        Cause::DRY_OUT,
        Cause::GUARDIAN_MAGIC,
        Cause::BAD_RESPAWN_POINT,
        Cause::GUARDIAN_SPIKES,
        Cause::GUARDIAN_BEAM,
        Cause::BEE_STING,
        Cause::PUFFERFISH,
        Cause::GOAT_RAM,
        Cause::ENDER_DRAGON,
        Cause::DRAGON_BREATH,
        Cause::WARDEN,
        Cause::SONIC_BOOM,
        Cause::PLAYER_ATTACK,
        Cause::THORNS,
    ];

    /// v1.0 gap Track 8e: death messages older saves may hold that the
    /// game no longer words that way, with the cause that now stands for
    /// them: TNT's and an ownerless End crystal's blasts said "was blown up
    /// by TNT" and "was blown up by an End crystal" before Java's
    /// `death.attack.explosion` ("blew up", v1.0 gap Tracks 8c and 8d).
    /// v1.0 gap Track 8f: Thorns said "was killed trying to hurt a player"
    /// before Java's "while trying to hurt".
    pub const RETIRED: &'static [(&'static str, Cause)] = &[
        ("was blown up by TNT", Cause::TNT),
        ("was blown up by an End crystal", Cause::END_CRYSTAL),
        ("was killed trying to hurt a player", Cause::THORNS),
        // v1.0 gap Track 8g: Java's words for these.
        ("was fireballed by a ghast", Cause::GHAST_FIREBALL),
        ("was spat on by a llama", Cause::LLAMA_SPIT),
        ("was blasted by a wind charge", Cause::WIND_CHARGE),
        ("was pricked by a guardian", Cause::GUARDIAN_SPIKES),
        ("was stung by a bee", Cause::BEE_STING),
        ("was stung by a pufferfish", Cause::PUFFERFISH),
        ("was rammed by a goat", Cause::GOAT_RAM),
        ("was killed by dragon's breath", Cause::DRAGON_BREATH),
    ];

    /// v1.0 gap Track 8f: the player this cause names in its message
    /// (`DamageSource.getEntity` as `%2$s`): the one in `by`, when its text
    /// stands for them with [`PLAYER`].
    pub fn named_player(self) -> Option<crate::entity::PlayerId> {
        let by = match self.by {
            Some(crate::entity::trident::Owner::Player(id)) => Some(id),
            _ => None,
        };
        self.names.or(by).filter(|_| self.text.ends_with(PLAYER))
    }

    /// The named cause a saved death message stands for: one of
    /// [`Cause::KNOWN`] with exactly this text, or the cause a
    /// [`Cause::RETIRED`] text now has.
    /// v1.0 gap Track 8g: a message saved in Java's words ("was slain by
    /// Zombie") reads back as the cause it was worded from.
    /// v1.0 final F8: a retired text first, since the ghast fireball's
    /// direct hit says what its blast once did (and is saved only in Java's
    /// words, "was fireballed by Ghast").
    pub fn saved(text: &str) -> Option<Self> {
        Self::RETIRED
            .iter()
            .find(|(old, _)| *old == text)
            .map(|&(_, c)| c)
            .or_else(|| Self::KNOWN.iter().copied().find(|c| c.text == text))
            .or_else(|| Self::KNOWN.iter().copied().find(|c| super::death_message::java_words(c.text).text == text))
    }

    /// The cause for a bare death message, for callers that still pass
    /// text: a named cause with exactly this text (or a retired text's,
    /// [`Cause::saved`]), otherwise a mob's melee hit. New damage should
    /// name its [`Cause`] instead.
    pub fn legacy(text: &'static str) -> Self {
        Self::saved(text).unwrap_or(Self::mob(text))
    }
}

impl From<&'static str> for Cause {
    fn from(text: &'static str) -> Self {
        Self::legacy(text)
    }
}

impl std::fmt::Display for Cause {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.text)
    }
}

/// Armor's share of a hit (`LivingEntity.getDamageAfterArmorAbsorb`):
/// `bypasses_armor` damage keeps its full amount and wears nothing.
/// Returns the damage left and whether the armor takes wear. v1.1 Track 3:
/// the weapon's Breach lowers the armor's fraction
/// (`CombatRules.getDamageAfterAbsorb`), on players as on mobs.
pub fn after_armor(amount: f32, cause: Cause, points: u32, toughness: f32) -> (f32, bool) {
    if cause.is(DamageTag::BypassesArmor) {
        (amount, false)
    } else {
        let effectiveness = crate::weapons::mace::BREACH_PER_LEVEL * f32::from(cause.breach);
        (super::survival::armor_reduce_with(amount, points, toughness, effectiveness), true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// v1.1 Track 3: a weapon's Breach lowers a player's armor fraction
    /// (`CombatRules.getDamageAfterAbsorb`), by 0.15 a level, down to none.
    #[test]
    fn breach_lowers_a_player_s_armor() {
        // 20 points against 10: max(20 - 10 / 2, 4) = 15 points, 60% blocked.
        let (plain, worn) = after_armor(10.0, Cause::PLAYER_ATTACK, 20, 0.0);
        assert!((plain - 4.0).abs() < 1e-5 && worn, "{plain}");
        let (breach_ii, _) = after_armor(10.0, Cause::PLAYER_ATTACK.with_breach(2), 20, 0.0);
        assert!((breach_ii - 7.0).abs() < 1e-5, "{breach_ii}");
        let (breach_iv, _) = after_armor(10.0, Cause::PLAYER_ATTACK.with_breach(4), 20, 0.0);
        assert!((breach_iv - 10.0).abs() < 1e-5, "{breach_iv}");
        assert_eq!(Cause::PLAYER_ATTACK.breach, 0);
    }

    #[test]
    fn ids_round_trip_and_known_texts_resolve() {
        for &t in DamageType::ALL {
            assert_eq!(DamageType::from_id(t.id()), Some(t));
            assert_eq!(DamageType::from_id(&format!("minecraft:{}", t.id())), Some(t));
        }
        for &g in DamageTag::ALL {
            assert_eq!(DamageTag::from_id(g.id()), Some(g));
        }
        assert_eq!(Cause::from("was killed"), Cause::GENERIC_KILL);
        assert_eq!(Cause::from("fell from a high place"), Cause::FALL);
        assert_eq!(Cause::from("was slain by a zombie"), Cause::mob("was slain by a zombie"));
    }

    /// v1.0 gap Track 8e: an old save's TNT and End crystal deaths read
    /// back as the blasts they were, not as a mob's hit.
    #[test]
    fn retired_blast_texts_read_back_as_blasts() {
        assert_eq!(Cause::from("was blown up by TNT"), Cause::TNT);
        assert_eq!(Cause::saved("was blown up by TNT").map(|c| c.text), Some("blew up"));
        assert_eq!(Cause::from("was blown up by an End crystal").kind, DamageType::Explosion);
        assert_eq!(Cause::saved("blew up"), Some(Cause::EXPLOSION));
        assert_eq!(Cause::saved("was slain by a zombie"), None);
        // v1.0 final F8: the ghast fireball's direct hit reuses its blast's
        // old words; an old save's text still reads back as the blast.
        for (old, retired) in Cause::RETIRED {
            assert_eq!(Cause::saved(old), Some(*retired), "{old}");
            let reused = Cause::KNOWN.iter().any(|c| c.text == *old);
            assert!(!reused || *old == Cause::GHAST_FIREBALL_HIT.text, "{old} is still a cause's text");
        }
        assert_eq!(Cause::saved("was killed trying to hurt a player"), Some(Cause::THORNS));
    }

    /// v1.0 gap Track 8f: a cause names the player in `by` only when its
    /// text stands for a player, and the name goes where "a player" was.
    #[test]
    fn player_causes_name_the_player_behind_them() {
        use crate::entity::{PlayerId, trident::Owner};
        let by = Some(Owner::Player(PlayerId(3)));
        assert_eq!(Cause::PLAYER_ATTACK.by(by).named_player(), Some(PlayerId(3)));
        assert_eq!(Cause::THORNS.by(by).named_player(), Some(PlayerId(3)));
        assert_eq!(Cause::PLAYER_ATTACK.named_player(), None);
        assert_eq!(Cause::PLAYER_EXPLOSION.naming(PlayerId(5)).named_player(), Some(PlayerId(5)));
        // A player's ghast fireball keeps the ghast's wording.
        assert_eq!(Cause::GHAST_FIREBALL.by(by).named_player(), None);
        assert_eq!(Cause::SKELETON_ARROW.by(Some(Owner::Mob(4))).named_player(), None);
        assert_eq!(with_player_name("was slain by a player", "Alex"), "was slain by Alex");
        assert_eq!(
            with_player_name("was killed while trying to hurt a player", "Steve"),
            "was killed while trying to hurt Steve"
        );
        assert_eq!(with_player_name("was slain by a zombie", "Alex"), "was slain by a zombie");
        assert_eq!(with_player_name("was slain by a player", ""), "was slain by a player");
    }
}
