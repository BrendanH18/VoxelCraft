//! Entities: passive pigs, cows, sheep and chickens; hostile zombies,
//! skeletons, creepers and spiders; skeleton arrows, dropped items and
//! explosion smoke.
//!
//! Mobs live in a flat `Vec` (removal is `swap_remove`). Each frame
//! [`Entities::update`] spawns new mobs around the player, runs AI and
//! physics, moves arrows, and despawns far-away or dead ones. Things that
//! affect the rest of the game (a hit on the player, an explosion, a sound)
//! come back as [`EntityEvent`]s so this module stays independent of the
//! player, world edits, health and audio code.
//!
//! Rendering: [`model`] turns mobs, arrows and smoke into camera-relative
//! box-model vertices.

pub mod allay;
pub(crate) mod allies;
pub mod animals;
pub mod aquatic;
pub mod armor;
pub mod attributes;
pub mod bat;
pub mod bedside;
pub mod bee;
mod bell;
mod bobber;
pub mod breeze;
pub mod brew;
mod bubble_splash;
mod bucket;
pub mod capture_look;
mod capture_monster;
pub(crate) mod cat_spawner;
pub mod category;
mod chunk_storage;
mod conversion;
pub mod debug_grid;
pub mod decor;
pub mod dispensed;
pub mod display;
pub mod draw_distance;
pub mod path;
pub use bobber::{CatchContext, roll_catch, set_damage};
pub mod armadillo;
pub mod camel_husk;
pub mod conduit_hunt;
pub mod copper_golem;
pub mod creaking;
pub mod creeper;
pub mod crystal;
pub mod custom;
mod diagnostics;
pub mod dragon;
mod dragon_model;
mod effect_triggers;
pub mod endermite;
pub mod equipment;
pub mod eye;
pub mod fireball;
pub mod firework;
pub mod flags;
#[cfg(test)]
mod flat_worlds;
pub mod fox;
pub mod frog;
pub mod frostbite;
pub mod golem;
pub mod happy_ghast;
pub mod holder;
pub mod hostiles;
pub mod illager;
pub mod in_flight;
pub mod item;
pub mod jockeys;
pub mod land_air_look;
pub mod leash;
mod lifecycle;
pub mod lightning;
pub mod lingering;
mod look;
pub(crate) mod loot_context;
#[cfg(test)]
mod m3_restart_tests;
pub mod minecart;
mod mob;
pub use mob::Illusion;
pub use mob::intent;
pub use mob::spear::MobSpearHit;
pub mod mob_anim;
pub mod mob_combat;
mod mob_index;
pub mod mob_steps;
pub(crate) mod mod_events;
pub mod model;
mod monster_spawns;
pub(crate) use monster_spawns::legacy_solid;
pub mod mooshroom;
pub mod motion;
mod mount_feeding;
pub mod mounts;
pub mod nautilus;
pub mod nether;
pub mod neutral;
#[cfg(test)]
mod noise_world_tests;
pub mod objects;
pub mod ocelot;
pub mod orb;
pub mod panda;
pub mod passengers;
pub mod passing;
pub mod pearl;
pub mod pets;
pub mod phantom;
pub mod piglin_ride;
mod piston_push;
pub mod player_model;
mod player_pose;
pub mod player_skin;
pub mod polar_bear;
mod portal_piglins;
pub mod portal_travel;
pub mod potion;
mod projectile;
mod projectile_tick;
pub mod pufferfish;
pub mod raid;
/// v1.6 Track 2: `/execute on`'s relations.
pub mod relations;
mod replica;
pub mod saved_projectiles;
pub mod sculk_events;
mod settle;
pub mod shadow;
pub mod shoulder;
pub mod shulker;
pub mod siege;
pub mod silverfish;
mod slime;
pub mod sniffer;
mod soul_speed;
pub mod spawn_egg;
mod spawn_lists;
mod spawn_rules;
mod spawning;
pub mod spear_pose;
pub mod sulfur_cube;
pub mod tags;
mod target_state;
pub mod targets;
pub mod thrown;
mod tipped_arrow;
pub mod tnt;
mod trader_llama;
pub mod trial;
pub mod trident;
pub mod undead_mounts;
pub mod underwater;
#[cfg(test)]
mod v11_track4_tests;
#[cfg(test)]
mod v12_track2_tests;
#[cfg(test)]
mod v12_track4_tests;
#[cfg(test)]
mod v12_track7_tests;
pub mod villager;
mod villager_breeding;
mod villager_gossip;
mod villager_poi;
pub mod wandering_trader;
pub mod warden;
mod water_splash;
pub mod weapon_hits;
pub mod wind;
pub mod wither;
pub mod wolf_armor;
mod worn_gear;
pub mod zombie;
mod zombie_villager;
// v1.0 round 2 R1: the entities players collide with.
mod solid;
// v1.0 round 2 R1: the motion and fall of items, orbs and armor stands.
pub(crate) mod saved_motion;

use crate::session::events::Trigger;
use std::f32::consts::TAU;

use glam::{DVec3, IVec3, Vec3};

use crate::physics::{self, BlockSource};
use crate::world::World;
use crate::world::block::Block;
use crate::world::heightmap::Heightmap;
use crate::world::noise::splitmix64;
use crate::world::terrain::Dimension;
use crate::world::vibration::EventSource;

pub use item::ItemEntity;
pub use loot_context::{effect_views, player_handle};
pub use mob::{Mob, MobKind, sky_light};
pub use monster_spawns::valid_empty_cell;
pub use orb::XpOrb;
pub use projectile::Arrow;
pub use tipped_arrow::{ArrowEffectGate, SPECTRAL_BOLT};

/// Spawns happen this far from the player (blocks).
pub const SPAWN_MIN_DIST: f64 = 24.0;
/// Spawners run while a player is this close (Java's required range), try
/// this many mobs at a time within `SPAWNER_REACH` blocks, and hold off
/// while `SPAWNER_CROWD` of their mob are nearby.
const SPAWNER_RANGE: f64 = 16.0;
const SPAWNER_TRIES: usize = 4;
const SPAWNER_REACH: f64 = 4.0;
const SPAWNER_CROWD: usize = 6;
/// Seconds between a spawner's spawns (Java's 200-799 ticks).
const SPAWNER_DELAY: (f32, f32) = (10.0, 40.0);
/// Seconds between passes that merge dropped items lying together.
const MERGE_INTERVAL: f32 = 0.5;

/// v1.0 second gap round R16: which of a mob's voice sounds
/// (`getAmbientSound`, `getHurtSound`, `getDeathSound`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cry {
    Ambient,
    Hurt,
    Death,
}

/// Player sounds, at the position and in the level where they
/// happened. Players keep ticking while the rest of the level is frozen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerSound {
    Hurt { player: PlayerId, effects: crate::simulation::damage::DamageEffects, lethal: bool },
    Event(crate::event_cues::Cue),
}

/// Sounds entities make (the game maps them to audio).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MobSound {
    FrogAction(frog::FrogSound),
    Bell,
    Thunder,
    /// A wandering trader finished its Invisibility potion (true) or milk (false).
    TraderDrink(bool),
    BoatPaddle(bool),
    /// v1.0 second gap round R15: a boat's splash over a bubble column
    /// (`getSwimSplashSound`, `entity.generic.splash`).
    BoatSplash,
    /// v1.2 Track 7: `Entity.doWaterSplashEffect`'s `entity.generic.splash`
    /// (`GENERIC_SPLASH`, any mob's fast splash and the slow one of mobs
    /// without their own) at Java's volume and pitch (thousandths), in the
    /// mob's category (`HOSTILE` for a monster).
    Splash {
        hostile: bool,
        volume: u16,
        pitch: u16,
    },
    /// v1.10 Track 5 (UX-02): a non-mob entity's `doWaterSplashEffect`:
    /// `entity.generic.splash` at Java's volume and pitch (thousandths),
    /// `AMBIENT` for an item, otherwise `NEUTRAL`.
    EntitySplash {
        ambient: bool,
        volume: u16,
        pitch: u16,
    },
    /// A creeper lit its fuse.
    Fuse,
    /// A skeleton loosed an arrow.
    Bow,
    /// An idle call (oink, moo, groan).
    Ambient(MobKind),
    Hurt(MobKind),
    Death(MobKind),
    /// An enderman someone looked in the eye.
    Scream,
    /// An enderman (or a pearl's thrower) vanishing or appearing.
    Teleport,
    /// A blaze shooting a fireball.
    Fireball,
    /// A thrown eye of ender dropping or shattering.
    EyeDeath,
    DragonFlap,
    /// The dragon's growl as Java's client plays it (`playLocalSound` at
    /// the dragon, volume 2.5, pitch 0.8 to 1.1): now and then in flight,
    /// and every tick of the sitting roar.
    DragonRoar,
    DragonGrowl,
    /// The dragon spitting a fireball or breathing fire.
    DragonShoot,
    DragonDeath,
    CopperGolem(copper_golem::Sound, u8),
    Sniffer(sniffer::Cue),
    /// The dug block's hit sound while a sniffer digs (`emitDiggingParticles`).
    SnifferDigHit(crate::world::block::Block),
    Allay(allay::Sound),
    Warden(warden::Cue),
    /// v0.16 weapons: tridents hitting and returning, Channeling's thunder, drowned throws.
    Weapon(crate::weapons::Cue),
    /// v0.16 Track C: breeze, wind charge, trial spawner and vault cues.
    Breeze(breeze::Cue),
    /// v0.15 Track A: spells, fangs, vex charges, ravager and crossbow cues.
    Illager(illager::Cue),
    /// v0.15 Track E: the raid horn, a bell resonating, villagers cheering.
    Raid(raid::Cue),
    /// v0.16 Track B: shulker boxes, rockets and elytra.
    Flight(crate::content::fireworks::Cue),
    /// v0.16 Track C: the Wither's spawn, shots and block breaking.
    Wither(wither::Cue),
    /// v0.16 Track A: a shulker's lid, shot and teleport, and its bullets.
    Shulker(shulker::Cue),
    /// v0.16 Track D: sulfur cube squishes, swallowed and ejected blocks,
    /// hits, pushes and buckets.
    SulfurCube(sulfur_cube::Cue),
    /// v1.0 gap Track 3b: camels sitting, standing and dashing, and
    /// horses, donkeys, mules, zombie horses and llamas made mad.
    Mount(mounts::Cue),
    /// v1.0 final Track F4: a mob's own footstep (`playStepSound`), in
    /// the mob's sound category (v1.0 second gap round R16: every mob).
    Step(MobKind, mob_steps::StepCue),
    /// v1.0 second gap round R16: a mob swimming (`waterSwimSound`), at
    /// this volume in hundredths, in the mob's sound category.
    Swim(MobKind, mob_steps::StepCue, u8),
    /// v1.0 second gap round R16: `Entity.playStepSound`, the block's own
    /// step sound, for a mob without its own.
    BlockStep(MobKind, crate::world::block::Block),
    /// v1.0 second gap round R16: `AbstractHorse.playStepSound` on this
    /// block (a snow layer above counts), with the ridden horse's gallop
    /// counter after this step; `horse` for a horse proper, which breathes
    /// on one gallop in ten (`Horse.playGallopSound`).
    HorseStep {
        baby: bool,
        horse: bool,
        gallop: Option<u32>,
        block: crate::world::block::Block,
    },
    /// v1.0 second gap round R16: a slime or magma cube of this size
    /// landing (true: its squish) or jumping ([`mob_steps::cube_hop`]).
    CubeHop(MobKind, u8, bool),
    /// v1.0 second gap round R16: a tiny slime's or magma cube's
    /// `hurt_small` or `death_small`.
    SmallCube(MobKind, Cry),
    /// v1.0 second gap round R16: a baby's call or cry: its own sound set
    /// where Java gives it one, at `getVoicePitch`'s baby pitch.
    Baby(MobKind, Cry),
    /// v1.0 second gap round R16: `Goat.playStepSound` (`entity.goat.step`
    /// at volume 0.15; the long jump's landing is [`MobSound::Goat`]).
    GoatStep,
    /// v1.0 final Track F4: a baby turtle's hurt (false) or death (true)
    /// cry (`entity.turtle.hurt_baby`, `death_baby`).
    BabyTurtle(bool),
    /// v1.0 gap Track 2f: the fox's own sounds (aggro, bite, eat, screech,
    /// sleep, sniff, spit).
    Fox(fox::Cue),
    /// v1.0 gap Track 2g: the goat's long jump and landing.
    Goat(animals::long_jump::Cue),
    /// v1.0 gap Track 8f: `Villager.setUnhappy`'s `entity.villager.no`
    /// with the head shake; true for a child (`getVoicePitch` 0.5 higher).
    VillagerNo(bool),
    /// v1.0 gap Track 2h: a panda eating what it holds
    /// (`Panda.addEatingParticles`' `PANDA_EAT`).
    PandaEat,
    /// v1.0 gap Track 2h: a villager starting work at its job site
    /// (`WorkAtPoi.start`'s `playWorkSound`).
    VillagerWork(villager::Profession),
    /// v1.0 final F9: an item frame or painting a piston broke
    /// (`ITEM_FRAME_BREAK`, `GLOW_ITEM_FRAME_BREAK` or `PAINTING_BREAK`).
    DecorBroken(decor::Kind),
    /// v1.0 second gap round R3: a player's attack sounds, a shield's block
    /// and break, and equip sounds, played at the player or mob in the
    /// player's sound category (`crate::combat_cues`).
    Combat(crate::combat_cues::Cue),
    /// v1.14 Track 6: the sound event a stack's component names, in the
    /// player's sound category; silent where neither the game nor a pack
    /// has it.
    Named(&'static str),
    /// A named event from a neutral entity, including a mannequin's fall.
    NamedNeutral(&'static str),
    /// v1.0 second gap round R3: a mob's equip sound (`onEquipItem`), in
    /// its category: hostile for monsters, neutral for animals.
    MobEquip(crate::combat_cues::Cue, bool),
    /// v1.0 second gap round R3: what a sweep did to an armor stand (a
    /// wobble or a break), heard as a punch on one is.
    Decor(decor::Effect),
    /// R4: a cushion of this `DyeColor` index broke (`Cushion.dropItem`:
    /// `CUSHION_BREAK` and its wool's breaking particles).
    CushionBroken(u8),
    /// R11: leads tied, untied, breaking and sheared off.
    Lead(leash::Cue),
    /// R11b: a cow's, pig's or chicken's call in its sound variant: the
    /// variant and the call (0 ambient, 1 hurt, 2 death).
    Farm(animals::FarmVoice, u8),
    /// R16b: a Java event with its own sound ([`crate::event_cues`]) at
    /// its Java volume and pitch roll: wolves' and cats' sound sets, the
    /// pufferfish's puffing and stings, block entities' ambience.
    Event(crate::event_cues::Cue),
    /// R16b: an event cue at a volume and pitch the entity rolled, in
    /// thousandths (a lying cat's purr: `0.6 + 0.4 × (r - r)`, pitch 1).
    EventWith(crate::event_cues::Cue, u16, u16),
    /// R16c: an event cue in this mob's own sound category
    /// (`getSoundSource`), for events any entity plays: burning in lava,
    /// its fire put out.
    EventFrom(crate::event_cues::Cue, MobKind),
    /// v1.3 Track 1 (MOB-03a): `Rabbit.getSoundSource` returns `HOSTILE` for
    /// `Variant.EVIL` (ambient/hurt/death when `cry` is `Some`, jump when
    /// `None`).
    KillerBunny {
        baby: bool,
        cry: Option<Cry>,
    },
    /// Level event 2006 when the dragon fireball was audible.
    DragonFireballExplode,
}

/// v1.2 Track 7 (PLY-03d): a tamed pet's death for its owner's chat
/// (`TamableAnimal.die`): the pet's display name, the death message and
/// whom it still names (the game finishes it with its players' names, as
/// for a player's death).
#[derive(Clone, Debug, PartialEq)]
pub struct PetDeath {
    pub owner: PlayerId,
    pub name: String,
    pub death: Option<String>,
    pub pending: Option<crate::simulation::death_message::Pending>,
}

/// Special behaviour of the entity that exploded, independent of who
/// gets credit for the damage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlastOrigin {
    Ordinary,
    Cart { spares_rails: bool },
    PortalTnt,
}

impl BlastOrigin {
    /// The cart is the direct entity even when its blast names a player or mob.
    pub fn direct_cart(self) -> Option<&'static str> {
        matches!(self, Self::Cart { .. }).then_some("tnt minecart")
    }

    /// Java 26.4.1 Explosion.getIndirectSourceEntity resolves a TNT block's
    /// owner but never a cart's ignitionSource. VehicleEntity.ignoreExplosion
    /// and TntBlock.wasExploded both use that distinction.
    pub fn indirect_source(self, cause: crate::simulation::damage::Cause) -> Option<trident::Owner> {
        match self {
            Self::Cart { .. } => None,
            _ => cause.by,
        }
    }
}

/// Something an entity did that the game needs to react to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EntityEvent {
    /// v0.17 Track E1: a game event a mob posted where only the event list
    /// is at hand (`Entity.gameEvent`); the entity update queues it for the
    /// world and doesn't return it.
    Vibration {
        pos: DVec3,
        event: crate::world::vibration::GameEvent,
        source: crate::world::vibration::EventSource,
    },
    /// v1.1 Track 6 (AUT-01b): a projectile hit an entity here
    /// (`EntityHitResult.getLocation`: where its move met the entity's
    /// box). The entity pass takes it straight after that projectile's
    /// update and posts `projectile_land` at it (`Projectile.onHit`), with
    /// the projectile's source; it is never returned.
    ProjectileLanded {
        pos: DVec3,
        /// v1.13 Track 5: the mob or player it hit, for `projectile.hit`.
        on: Option<trident::Owner>,
    },
    /// Shared block impact for target blocks, touched redstone ore and
    /// candles a burning arrow lights.
    ProjectileBlockHit {
        cell: IVec3,
        pos: DVec3,
        normal: IVec3,
        arrow: bool,
        /// The projectile is on fire (a Flame arrow, or one set alight),
        /// which lights candles and (v1.0 gap Track 8b) campfires and
        /// primes TNT.
        burning: bool,
        /// v1.0 gap Track 8b: a mob's projectile, which lights campfires
        /// and primes TNT only with `mob_griefing` on (`Projectile.mayInteract`).
        mob_owned: bool,
        /// v1.0 gap Track 8e: the projectile's owner, whom TNT it primes
        /// names (`TntBlock.onProjectileHit`).
        by: Option<trident::Owner>,
        /// v1.0 R2: an `#impact_projectiles` projectile (arrows, tridents,
        /// snowballs, eggs, fireballs, wither skulls, firework rockets and
        /// wind charges), which `Projectile.mayBreak` lets break chorus
        /// flowers and decorated pots.
        impact: bool,
    },
    /// A mob or arrow hit `player`: apply `damage` and add `knockback` to
    /// their velocity; `cause` is the death message. A hit with `java` set
    /// delivers Java's `LivingEntity.knockback` sequence instead (and
    /// `knockback` is only an estimate of the first push for readers).
    PlayerHit {
        player: PlayerId,
        damage: f32,
        knockback: Vec3,
        java: Option<crate::knockback::Hit>,
        cause: crate::simulation::damage::Cause,
    },
    /// A warden's sonic boom hit `player`: `damage` that armor and
    /// enchantments don't reduce (difficulty scales it), then the boom's
    /// `push` (blocks per tick, before knockback resistance) away from the
    /// warden at `from`.
    PlayerSonicBoom {
        player: PlayerId,
        damage: f32,
        push: Vec3,
        from: DVec3,
    },
    /// Lightning deals five armored points, unaffected by difficulty.
    PlayerLightning {
        player: PlayerId,
    },
    /// v1.2 Track 7 (PLY-03d): `pushEntities`' cramming: 6 `cramming`
    /// damage (no knockback, `#no_knockback`), unaffected by difficulty.
    PlayerCrammed {
        player: PlayerId,
    },
    /// An equine's landing applies the same fall damage to its rider.
    PlayerFall {
        player: PlayerId,
        damage: f32,
    },
    /// Guardian laser: apply the armor-reduced physical and armor-bypassing
    /// magic components as one hit, so hurt immunity doesn't discard either.
    PlayerBeam {
        player: PlayerId,
        physical: f32,
        magic: f32,
        /// v1.0 final F8: the guardian (`Mob::uid`), both hits' attacker.
        guardian: u32,
    },
    /// Fixed, armored contact damage (guardian spikes and pufferfish).
    /// `poison` ticks of Poison follow only when the sting hurts, as in
    /// `Pufferfish.playerTouch`, which gates the effect on `hurtServer`.
    BeeSting {
        uid: u32,
        player: PlayerId,
        poison: u32,
    },
    /// R18: the arrow just before it (a `PlayerHit`) had no Piercing: if
    /// that hit hurt, it stays stuck in the player
    /// (`AbstractArrow.onHitEntity`'s `setArrowCount(getArrowCount() + 1)`).
    ArrowStuck {
        player: PlayerId,
    },
    PlayerSting {
        player: PlayerId,
        damage: f32,
        cause: crate::simulation::damage::Cause,
        poison: u32,
    },
    /// Tipped status events between these markers require the immediately
    /// preceding physical hit to have landed (including shield/hurt immunity).
    ArrowEffectsStart {
        player: PlayerId,
    },
    ArrowEffectsEnd,
    /// ElderGuardian.customServerAiStep. The player checks their existing
    /// fatigue before applying the effect and receiving the private cue.
    ElderGuardianCurse {
        player: PlayerId,
        silent: bool,
    },
    /// A mob or splash potion applied a status effect to this player.
    PlayerEffect {
        player: PlayerId,
        effect: crate::simulation::effects::Effect,
        amplifier: u8,
        ticks: u32,
    },
    /// v1.14 Track 6: the same for an effect that hides its swirls or its
    /// icon, as a stack's own effects may.
    PlayerActive {
        player: PlayerId,
        active: crate::simulation::effects::Active,
    },
    /// v1.4: `Axolotl.onStopAttacking`: the axolotl at `pos` was fighting
    /// the mob `player` killed.
    AxolotlSupport {
        player: PlayerId,
        pos: DVec3,
    },
    /// A witch threw a splash potion with this velocity (turned into a
    /// projectile internally).
    ThrowPotion {
        from: DVec3,
        vel: DVec3,
        potion: crate::potion::Potion,
        /// v1.0 gap Track 8g: the witch, the potion's owner.
        thrower: u32,
    },
    LingeringCloud {
        pos: DVec3,
        potion: crate::potion::Potion,
        /// v1.14 Track 6: the potion's stack, where it holds more.
        own: Option<crate::inventory::Stack>,
        owner: Option<PlayerId>,
    },
    /// A splash potion shattered: glass sound and coloured particles.
    PotionSplashed {
        pos: DVec3,
        colour: [u8; 3],
        silent: bool,
        /// v1.14 Track 8: `Potion.hasInstantEffects`: the brighter burst.
        instant: bool,
    },
    /// R14: a splash or lingering water bottle hit the solid `cell` on its
    /// `face` (`AbstractThrownPotion.onHitBlock`): the world puts out fire,
    /// lit candles and lit campfires in front of that face
    /// ([`crate::world::World::splash_water_on_block`]).
    SplashWater {
        cell: IVec3,
        face: IVec3,
        /// v1.0 R15b: the thrower, the campfire's `block_change` source.
        owner: Option<PlayerId>,
    },
    /// R14: a splash or lingering water bottle broke within reach of this
    /// burning player (`AbstractThrownPotion.affectEntitiesAround`'s
    /// `extinguishFire`).
    PlayerDoused {
        player: PlayerId,
    },
    /// Magic damage (positive) or healing (negative) a splash potion dealt
    /// to this player, after distance falloff.
    PlayerMagic {
        player: PlayerId,
        amount: f32,
        /// v1.0 gap Track 8g: Java's source for the harm: `indirectMagic`
        /// naming the thrower (or the potion, or the cloud) for a splash
        /// or lingering potion, `magic` for a tipped arrow's effect.
        cause: crate::simulation::damage::Cause,
    },
    /// A creeper, ghast fireball or TNT exploded: break blocks and hurt
    /// everything nearby (see [`explosion_damage`]). [`Entities::explode`]
    /// handles the mobs; `cause` is the death message. `credit_player` marks
    /// a deflected ghast fireball so the mobs it kills drop loot.
    Explosion {
        center: DVec3,
        power: f32,
        silent: bool,
        cause: crate::simulation::damage::Cause,
        credit_player: bool,
    },
    /// v1.0 second gap round R8b: an [`EntityEvent::Explosion`] of primed
    /// TNT that came through a portal (`PrimedTnt.usedPortal`): its blast
    /// neither breaks Nether portal blocks nor is slowed by them
    /// (`USED_PORTAL_DAMAGE_CALCULATOR`).
    PortalTntExplosion {
        center: DVec3,
        power: f32,
        silent: bool,
        cause: crate::simulation::damage::Cause,
        credit_player: bool,
    },
    /// v0.17 Track D1: a TNT minecart's blast (`MinecartTNT.explode`, a TNT
    /// explosion). A cart that had been primed spares rails and the blocks
    /// under them (`getBlockExplosionResistance`, `shouldBlockExplode`).
    CartExplosion {
        center: DVec3,
        power: f32,
        spares_rails: bool,
        /// MinecartTNT's explicit damage source, independent of the cart's
        /// lack of an owner for TNT blocks it sets off.
        cause: crate::simulation::damage::Cause,
        credit_player: bool,
    },
    Sound {
        sound: MobSound,
        pos: DVec3,
    },
    /// v1.2 Track 7: `Mob.doHurtTarget`'s `playAttackSound`, which plays
    /// only when `hurtServer` says the hit just before it (this attacker's
    /// `PlayerHit` or `MobHit` on `target`) landed: a hit a shield, the
    /// hurt cooldown or creative refuses is silent. Resolved into a
    /// [`EntityEvent::Sound`] by whoever resolves the hit.
    AttackSound {
        attacker: u32,
        target: nether::Foe,
        sound: MobSound,
        pos: DVec3,
    },
    /// R11f: a shoulder parrot's call at its player, in the player's sound
    /// category (`playShoulderEntityAmbientSound`, `imitateNearbyMobs`):
    /// `Ambient(Parrot)`, or an imitation as `EventWith`.
    ShoulderSound {
        sound: MobSound,
        pos: DVec3,
    },
    /// A mob shot at `target` (turned into an arrow internally).
    Shoot {
        from: DVec3,
        target: DVec3,
        cause: crate::simulation::damage::Cause,
        /// The shooting mob's uid, so its target's wolves can retaliate.
        shooter: u32,
    },
    /// v0.15 Track A: a mob loosed an arrow Java's way (a pillager's
    /// crossbow, an illusioner's bow) at `vel` blocks a second, with the
    /// weapon's enchantments (turned into an arrow internally).
    MobArrow {
        from: DVec3,
        vel: DVec3,
        cause: crate::simulation::damage::Cause,
        shooter: u32,
        enchants: crate::enchant::Enchants,
    },
    /// v0.15 Track A: a ravager breaks leaves or a crop it pushes into or
    /// walks through (with drops), or a vindicator a wooden door in a raid
    /// (without), when `mobGriefing` allows; `block` is what it found there.
    MobGrief {
        cell: IVec3,
        block: Block,
        drops: bool,
        /// v1.0 R15b: the mob (`Mob::uid`); a break with drops is
        /// `destroyBlock(pos, true, mob)` and posts `block_destroy` from it.
        by: u32,
    },
    /// v1.0 gap Track 2: `BreakDoorGoal` finished on the door at `cell`
    /// (a zombie's or a vindicator's): `removeBlock(cell)`, whose shape
    /// update destroys the door's other half with particles, its break sound
    /// and (for a lower half) the door item, then `zombie.break_wooden_door`.
    DoorBroken {
        cell: IVec3,
    },
    /// A drowned threw its trident at `target` (turned into a thrown trident internally).
    ThrowTrident {
        from: DVec3,
        target: DVec3,
        shooter: u32,
    },
    /// A blaze or ghast shot a fireball (turned into a projectile internally).
    /// `large` is a ghast fireball: slower, explosive, and punchable.
    Fireball {
        from: DVec3,
        dir: DVec3,
        large: bool,
        /// v1.0 gap Track 8e: the blaze or ghast (`Mob::uid`), its owner.
        shooter: u32,
    },
    /// A fireball set `player` alight for `secs`.
    Ignite {
        player: PlayerId,
        secs: f32,
    },
    /// A fireball hit a block next to the empty `cell`: light a fire there.
    /// v1.0 gap Track 8f: `mob_owned` when a mob shot it, which needs
    /// `mob_griefing` (`SmallFireball.onHitBlock`); a dispensed fire charge
    /// sets its fire whatever the rule.
    IgniteBlock {
        cell: IVec3,
        mob_owned: bool,
    },
    /// A thrown ender pearl landed at `pos`: teleport its thrower there.
    PearlLanded {
        owner: PlayerId,
        pos: DVec3,
    },
    /// Mob `attacker` hurt `player` (handled internally: their wolves retaliate).
    OwnerHurt {
        player: PlayerId,
        attacker: u32,
    },
    /// v1.0 gap Track 4c: a projectile other than an arrow struck an End
    /// crystal or a dragon part with `blow`, thrown by player `by`;
    /// [`Entities::update`] applies it once the projectiles have moved
    /// (none of them acts on whether the hit landed).
    DragonStruck {
        hit: dragon::Hit,
        blow: dragon::Blow,
        by: Option<PlayerId>,
    },
    /// v1.0 gap Track 4c: a splash or cloud of Healing reached the dragon
    /// `hit` names (`LivingEntity.heal`).
    DragonHealed {
        hit: dragon::Hit,
        amount: f32,
    },
    /// An arrow or small fireball hit a vehicle, cushion or decoration.
    /// [`Entities::update`] applies it.
    EntityShot {
        struck: projectile::Struck,
        /// Where the projectile hit.
        pos: DVec3,
        damage: f32,
        projectile: projectile::ProjectileHit,
        owner: Option<trident::Owner>,
    },
    /// An arrow or player potion hit a mob (loot is dropped internally).
    MobShot {
        kind: MobKind,
        pos: DVec3,
        killed: bool,
        burning: bool,
        player_kill: bool,
        owner: Option<PlayerId>,
    },
    /// Thorns or the environment killed a mob (loot is dropped internally).
    MobKilled {
        kind: MobKind,
        pos: DVec3,
        burning: bool,
        player_kill: bool,
        looting: u8,
    },
    /// R11: a mob landed on the farmland at `cell` after falling `fall`
    /// blocks (`FarmlandBlock.fallOn`): with chance `fall - 0.5`, a mob
    /// bigger than 0.512 cubic blocks tramples it under `mobGriefing`
    /// ([`crate::world::World::trample_farmland`]).
    MobTrample {
        cell: IVec3,
        fall: f64,
        width: f32,
        height: f32,
    },
    /// The Ender Dragon flew through this block: remove it, without drops.
    BreakBlock {
        cell: IVec3,
    },
    /// v1.0 second gap round R12b: a zombie's `ZombieAttackTurtleEggGoal`
    /// broke the turtle egg at `cell` (`removeBlock`, no drops; poof
    /// particles and the egg's break sound).
    ZombieBrokeEgg {
        cell: IVec3,
    },
    /// v1.0 gap Track 2f: level event 2001 (`addDestroyBlockEffect` and the
    /// block's break sound) for the block at `cell`, which stays: a
    /// faceplanted fox kicking up the snow it is in.
    DestroyEffect {
        cell: IVec3,
    },
    /// v1.0 gap Track 8: a dragon's part broke blocks this tick
    /// (`EnderDragon.checkWalls`' level event 2008): one explosion particle
    /// at the middle of `cell`.
    DragonSmashed {
        cell: IVec3,
    },
    /// A trident faster than 0.6 blocks a tick hit pointed dripstone
    /// (`SpeleothemBlock.onProjectileHit`): destroy it with drops, if the
    /// thrower may (`mob_owned` needs `mobGriefing`) and projectiles may break
    /// blocks.
    TridentBrokeDripstone {
        cell: IVec3,
        mob_owned: bool,
    },
    /// A villager needs this closed wooden door opened.
    AnimalBlock {
        cell: IVec3,
        from: Block,
        to: Block,
        /// v1.0 R15b: the mob that broke it (`Mob::uid`) where Java's
        /// `destroyBlock` names one (a silverfish waking its friends);
        /// `None` posts from no one.
        by: Option<u32>,
    },
    VillagerDoor {
        cell: IVec3,
    },
    /// A farmer villager breaks the ripe crop at `cell` (Java
    /// `HarvestFarmland`'s `destroyBlock`, which drops its items).
    VillagerHarvest {
        cell: IVec3,
        /// R15d (AUT-01b): the farmer, by [`Mob::uid`], `block_destroy`'s source.
        villager: u32,
    },
    /// v1.0 gap Track 2g: a farmer plants `block` from its inventory on the
    /// farmland under `cell` (`HarvestFarmland`, `item.crop.plant`).
    VillagerPlant {
        cell: IVec3,
        block: crate::world::block::Block,
        /// R15d (AUT-01b): the farmer, `block_place`'s source.
        villager: u32,
    },
    /// v1.0 gap Track 2g: a villager uses bone meal on the crop at `cell`
    /// (`UseBonemeal`: `BoneMealItem.growCrop`, level event 1505).
    VillagerBonemeal {
        cell: IVec3,
    },
    /// v1.0 gap Track 2g: a farmer's `WorkAtComposter` took the composter at
    /// `cell` from level `from` (8: emptied first) to `to`.
    VillagerCompost {
        cell: IVec3,
        from: u8,
        to: u8,
    },
    /// v1.0 gap Track 2g: an `ItemParticleOption` particle from a pass that
    /// only has the event list (thrown snowballs and eggs breaking, a fox
    /// eating); handled internally into [`Entities::particles`].
    ItemParticle {
        pos: DVec3,
        vel: DVec3,
        item: crate::item::Item,
    },
    /// v1.0 gap Track 2g: a mob throws or drops `stack` from `pos` at `vel`
    /// (blocks a second), 10 ticks before it can be picked up
    /// (`BehaviorUtils.throwItem`, `spawnAtLocation`); handled internally.
    ThrowItem {
        stack: crate::inventory::Stack,
        pos: DVec3,
        vel: DVec3,
    },
    /// v1.0 Track 6: a villager rings its meeting bell before a raid
    /// (`RingBell`, `BellBlock.attemptToRing` with the villager as source).
    RingBell {
        pos: IVec3,
        mob: u32,
    },
    /// No villager is near a door they opened any more: close it again.
    VillagerDoorClose {
        cell: IVec3,
    },
    /// A chicken laid an egg at its feet (v0.15 Track D: brown for a warm
    /// chicken, blue for a cold one).
    LaidEgg {
        pos: DVec3,
        variant: crate::content::farm_variant::FarmVariant,
        /// R15d (AUT-01b): the hen, by [`Mob::uid`], the event's source.
        hen: u32,
    },
    /// A thrown egg hatched `count` chicks (one or four) of the egg's
    /// variant at `pos`.
    Hatched {
        pos: DVec3,
        count: u8,
        variant: crate::content::farm_variant::FarmVariant,
    },
    /// A thrown Bottle o' Enchanting broke at `pos`: `points` of experience
    /// as orbs thrown roughly along `toward` (`ExperienceOrb.awardWithDirection`).
    ExperienceBurst {
        pos: DVec3,
        toward: DVec3,
        points: u32,
    },
    /// The dragon's death is over: open the exit portal, and on the `first`
    /// kill put the egg on top.
    DragonKilled {
        first: bool,
    },
    /// Push `player` away at no less than `velocity` (the perched dragon's
    /// wings), without hurting them.
    Shove {
        player: PlayerId,
        velocity: Vec3,
    },
    /// A kill opened an End gateway here: build it.
    BuildGateway {
        pos: IVec3,
    },
    /// `owner`'s ender pearl flew into the End gateway at `cell`, from
    /// `pos` just outside it.
    PearlGateway {
        owner: PlayerId,
        cell: IVec3,
        pos: DVec3,
    },
    /// The dying dragon spills experience (turned into orbs internally).
    DragonXp {
        pos: DVec3,
        points: u32,
    },
    /// A breeze shot a wind charge (turned into a projectile internally).
    ShootWindCharge {
        from: DVec3,
        dir: DVec3,
        inaccuracy: f64,
        shooter: u32,
    },
    /// A wind charge burst: the game pushes players and mobs and works
    /// blocks ([`wind::wind_burst`]).
    WindBurst(wind::WindBurst),
    /// A mob struck the mob with uid `target` (handled internally).
    MobHit {
        target: u32,
        attacker: u32,
        damage: f32,
        knockback: DVec3,
        /// A direct melee hit (`Mob.doHurtTarget`), whose main-hand weapon's
        /// Smite or Bane of Arthropods the target's kind decides; projectiles
        /// and the warden's sonic boom aren't.
        melee: bool,
    },
    /// v1.0 gap Track 2b: a mob's lowered spear struck another mob
    /// (`LivingEntity.stabAttack`; handled internally with the mob hits).
    MobStab(weapon_hits::MobStab),
    /// Resolve the whole spear contact against the player's live defenses.
    PlayerStab(MobSpearHit),
    /// v1.0 second gap round R12: `Entity.push(x, y, z)` on `player`:
    /// `motion` (blocks per tick) added to theirs, which knockback
    /// resistance doesn't reduce (the dragon's wings).
    PlayerPushed {
        player: PlayerId,
        motion: DVec3,
    },
    /// A push on `player` without damage, such as a goat's ram.
    PlayerShove {
        player: PlayerId,
        pushes: [Option<crate::knockback::Push>; 2],
        /// v1.10 Track 5: a hit of 0 by this cause (a snowball's), which
        /// pushes only if it gets past the hurt cooldown, and then flashes
        /// and sounds as a hurt does; `None` for a plain push.
        hurt: Option<crate::simulation::damage::Cause>,
    },
    /// A mob's equipment drops at `pos` outside a death (`Mob.spawnAtLocation`,
    /// e.g. preserved gear on a zombie villager's cure; handled internally).
    DropEquipment {
        stack: crate::inventory::Stack,
        pos: DVec3,
    },
    /// v0.16 Track B: a rocket held by gliding `player` pushes it this tick
    /// (`FireworkRocketEntity.tick`).
    RocketBoost {
        player: PlayerId,
    },
    /// v0.16 Track B: a rocket burst (entity event 17): its particles and
    /// sounds, from its `fireworks` (`None`: no stars).
    FireworkBurst {
        pos: DVec3,
        vel: DVec3,
        fireworks: Option<crate::inventory::components::StackPayload>,
    },
    /// v0.16 Track B: a burst hurt `player` (`fireworks` damage, an
    /// explosion type never scaled by difficulty) from a rocket at `from`.
    PlayerFirework {
        player: PlayerId,
        damage: f32,
        from: DVec3,
    },
    /// v0.16 Track C: the Wither's charge-up blast or a skull's, as a mob
    /// explosion (`mobGriefing`); a `dangerous` skull's caps block
    /// resistance at 0.8 (`WitherSkull.getBlockExplosionResistance`).
    WitherBlast {
        center: DVec3,
        power: f32,
        silent: bool,
        dangerous: bool,
        /// v1.0 gap Track 8e: the Wither behind the blast (`Mob::uid`).
        owner: Option<u32>,
    },
    /// v0.16 Track C: a hurt Wither breaks every breakable block in the box
    /// (`destroyBlocksTick`, under `mobGriefing`), with drops.
    WitherBreak {
        min: IVec3,
        max: IVec3,
        pos: DVec3,
        /// v1.0 R15b: the Wither (`Mob::uid`), each break's
        /// `block_destroy` source (`destroyBlock(pos, true, this)`).
        uid: u32,
    },
    /// v0.16 Track C: a charged creeper is about to explode at `center`;
    /// the first mob its blast kills that has a head drops it
    /// (`Creeper.killedEntity`, `loot_table/charged_creeper/*`). Handled
    /// internally.
    ChargedBlast {
        center: DVec3,
    },
    /// v0.16 Track C: something the Wither killed died here: a wither rose
    /// grows if the cell is air and can hold one (`mobGriefing`), else one drops.
    WitherRose {
        pos: DVec3,
    },
    /// v0.16 Track G: an End crystal in the End keeps fire in its own air
    /// cell (`EndCrystal.tick`, not under `mobGriefing`).
    CrystalFire {
        cell: IVec3,
    },
    /// v0.16 Track G: the exit portal goes out for the respawn ritual
    /// (`respawnDragon`, `active: false`) or opens again when the ritual is
    /// broken off (`abortRespawnSequence`), with no egg.
    ExitPortal {
        active: bool,
    },
    /// v0.16 Track G: the ritual rebuilds pillar `index`
    /// (`DragonRespawnStage.SUMMONING_PILLARS`): its top cleared, a power 5
    /// blast, the spike rebuilt with an invulnerable crystal beaming at
    /// (0, 128, 0).
    RespawnPillar {
        index: usize,
    },
    /// v0.16 Track G: a blast that hurts entities but breaks no blocks
    /// (`ExplosionInteraction.NONE`): the ritual's crystals at its end.
    QuietBlast {
        center: DVec3,
        power: f32,
    },
    /// v1.9 Track 4: a `replace_disk` of frosted ice around `feet` (Frost
    /// Walker's at `level`, [`crate::world::World::frost_walk_by`]) from the
    /// mob `by`: a sulfur cube holding blue ice (26.4's `cold` archetype).
    FrostWalk {
        feet: DVec3,
        level: u8,
        by: u32,
    },
    /// v1.9 Track 4: a frostbite threw an ice ball from `from` along `dir`
    /// (`shoot(dir, 1.6, uncertainty)`; turned into a thrown ice ball
    /// internally).
    ThrowIceBall {
        from: DVec3,
        dir: DVec3,
        uncertainty: f32,
        shooter: u32,
    },
}

impl EntityEvent {
    /// A potion's effect on this player.
    fn potion_effect(player: PlayerId, active: crate::simulation::effects::Active) -> Self {
        let crate::simulation::effects::Active { effect, amplifier, ticks, .. } = active;
        if active == crate::simulation::effects::Active::new(effect, amplifier, ticks) {
            return Self::PlayerEffect { player, effect, amplifier, ticks };
        }
        Self::PlayerActive { player, active }
    }
}

/// Java 26.3 `ServerExplosion.hurtEntities` for an entity standing `dist`
/// blocks from a blast of `power`, `exposure` of it in view
/// ([`crate::world::explosion::seen_percent`]): the damage
/// (`ExplosionDamageCalculator.getEntityDamageAmount`) and the knockback
/// strength in blocks per tick, `(1 - dist / (2 * power)) * exposure`.
/// `None` beyond `2 * power` blocks.
pub fn explosion_damage(power: f32, dist: f64, exposure: f32) -> Option<(f32, f64)> {
    let diameter = power * 2.0;
    let d = dist / f64::from(diameter);
    if power < 1.0e-5 || d > 1.0 {
        return None;
    }
    let impact = (1.0 - d) * f64::from(exposure);
    Some((((impact * impact + impact) / 2.0 * 7.0 * f64::from(diameter) + 1.0) as f32, impact))
}

/// Java's `Level.clip` from `from` to `to` against collision shapes with
/// fluids ignored: whether nothing is in the way.
pub fn clear_line<W: BlockSource + ?Sized>(world: &W, from: DVec3, to: DVec3) -> bool {
    mob::line_of_sight(world, from, to)
}

/// World queries mobs need beyond plain block access.
pub trait MobWorld: BlockSource {
    /// The real level for a pack's fishing conditions, where available.
    fn loot_world(&self) -> Option<&World> {
        None
    }

    /// Whether a gateway without a saved link can use a generated return
    /// destination or search for an exit in this level.
    fn unlinked_gateway_leads(&self, _cell: IVec3) -> bool {
        false
    }

    /// Edits since this navigator's cursor, current cursor and history overflow.
    /// Immutable reads let all navigators consume changes independently.
    fn navigation_updates(&self, since: u64, _visit: &mut dyn FnMut(IVec3)) -> (u64, bool) {
        (since, false)
    }

    /// Whether the chunk containing `p` is loaded.
    fn loaded(&self, p: IVec3) -> bool;
    /// Entity-ticking ticket, distinct from terrain loaded for rendering.
    fn entity_ticking(&self, p: IVec3) -> bool {
        self.loaded(p)
    }
    /// Highest light-blocking block in a loaded column.
    fn surface(&self, x: i32, z: i32) -> Option<i32>;
    /// Nothing light-blocking above this cell.
    fn exposed(&self, p: IVec3) -> bool;
    /// Rain reaching the entity; dry biomes and roofs keep it alight.
    fn rains_on(&self, _p: IVec3) -> bool {
        false
    }
    /// Torch light in this cell, 0..=15.
    fn block_light(&self, _p: IVec3) -> u8 {
        0
    }
    /// Skylight in this cell, 0..=15 (Java's `LightLayer.SKY`), or `None`
    /// where it is not known exactly. This default is exact only for open
    /// test terrain whose unexposed cells are all enclosed; [`World`]
    /// answers from its authoritative propagated skylight.
    fn sky_light_level(&self, p: IVec3) -> Option<u8> {
        Some(if self.exposed(p) { 15 } else { 0 })
    }
    /// Whether queued light work is finished; natural spawning waits for it
    /// because unresolved cells would read darker than they are.
    fn light_settled(&self) -> bool {
        true
    }
    /// Whether the light natural spawning reads, around the players, is
    /// settled; light still spreading farther out can't change a spawn
    /// (v1.0 Track 2, [`World::light_settled_for_ticks`]).
    fn spawn_light_settled(&self) -> bool {
        self.light_settled()
    }
    /// Java's `WORLD_SURFACE` heightmap: the highest non-air block of a
    /// loaded column. Defaults to the light-blocking surface.
    fn world_surface(&self, x: i32, z: i32) -> Option<i32> {
        self.surface(x, z)
    }
    /// Java 26.4.1 `Level.getHeight` for loaded ground targets. Return
    /// the y above the highest match, or `None` for an incomplete column
    /// or one without a matching block.
    fn loaded_heightmap(&self, map: Heightmap, x: i32, z: i32) -> Option<i32> {
        let top = self.world_surface(x, z)?;
        for y in (self.min_y()..=top).rev() {
            if map.includes(self.block(IVec3::new(x, y, z))?) {
                return Some(y + 1);
            }
        }
        None
    }
    /// Flight targets use the level bottom for unloaded or empty columns.
    fn motion_blocking_height(&self, x: i32, z: i32) -> i32 {
        self.loaded_heightmap(Heightmap::MotionBlocking, x, z).unwrap_or_else(|| self.min_y())
    }
    /// `world_surface(x, z).is_some()`, which a world may answer faster.
    fn has_world_surface(&self, x: i32, z: i32) -> bool {
        self.world_surface(x, z).is_some()
    }
    /// Fully loaded 16-block columns eligible for the one-time generation pass.
    /// Synthetic worlds opt in explicitly rather than inventing new chunks every tick.
    fn generation_columns(&self, _visit: &mut dyn FnMut(glam::IVec2)) {}
    /// The level for direct chunk-population calls outside the entity tick.
    fn generation_dimension(&self) -> Dimension {
        Dimension::Overworld
    }
    /// Preserve a saved world's choice of heightmaps for its initial herds.
    fn terrain_generation(&self) -> crate::world::terrain::Generation {
        crate::world::terrain::Generation::LATEST
    }
    /// SpawnPlacements checks the candidate block before centring a herd member.
    fn spawn_inside_border(&self, _cell: IVec3) -> bool {
        true
    }
    /// While this stays the same, [`MobWorld::generation_columns`] has no
    /// column it didn't have before. `None` always asks it.
    fn generation_columns_revision(&self) -> Option<u64> {
        None
    }
    /// Synthetic worlds can supply just daylight. Real levels also have
    /// the clock tick of the built-in day timeline.
    fn day_ticks(&self) -> Option<u32> {
        None
    }
    fn bee_night(&self, daylight: f32) -> bool {
        daylight < 0.35
    }
    /// R18: every loaded column's inhabited time (Java chunk column, ticks)
    /// for local difficulty; a synthetic world has none.
    fn inhabited_columns(&self, _visit: &mut dyn FnMut(glam::IVec2, i64)) {}
    /// R18: `BEES_STAY_IN_HIVE`'s rain layer (the rain level above 0); a
    /// synthetic world has only the pass's raining flag.
    fn bees_stay_for_rain(&self, raining: bool) -> bool {
        raining
    }
    fn bee_hive_full(&self, _p: IVec3) -> bool {
        false
    }
    fn bee_hives(&self, _center: IVec3, _visit: &mut dyn FnMut(IVec3, bool)) {}
    /// R11c: `ChestBlockEntity.getOpenCount` at `p` (players and copper
    /// golems looking in); cats sit only on closed chests.
    fn chest_open_count(&self, _p: IVec3) -> u8 {
        0
    }
    /// Loaded spawner cages and the mob each makes.
    fn spawners(&self) -> Vec<(IVec3, MobKind)> {
        Vec::new()
    }
    fn village_pois(&self, _visit: &mut dyn FnMut(IVec3, Block)) {}
    fn village_homes(&self, _visit: &mut dyn FnMut(IVec3, IVec3)) {}
    /// Generation 4 village residents (v0.15 Track G): spawn cells of
    /// Java's villager, cat, golem and animal pieces.
    fn village_residents(&self, _visit: &mut dyn FnMut(IVec3, crate::world::village::Resident)) {}
    /// v1.0 second gap round R8c: generation 7's structure entities (village
    /// residents, mineshaft chest carts) arrive with their chunk, as Java
    /// adds them in the structure's `postProcess`; earlier generations wait
    /// for the cell to tick.
    fn structure_entities_with_chunk(&self) -> bool {
        false
    }
    /// v1.0 final F5: generation 7 mineshafts' chest minecarts (rail cell,
    /// `abandoned_mineshaft` loot seed) still to spawn.
    fn mineshaft_carts(&self, _visit: &mut dyn FnMut(IVec3, u64)) {}
    /// v1.10 Track 8: generation 12 campsites' cushions (cell, colour,
    /// height in the cell) still to spawn.
    fn camp_cushions(&self, _visit: &mut dyn FnMut(IVec3, u8, f64)) {}
    fn seed(&self) -> u64 {
        0
    }
    fn biome(&self, _x: i32, _z: i32) -> crate::world::terrain::Biome {
        crate::world::terrain::Biome::Plains
    }
    /// The Nether biome of a column (`None` outside the Nether, read as
    /// nether wastes by Nether spawning).
    fn nether_biome(&self, _x: i32, _z: i32) -> Option<crate::world::nether_biome::NetherBiome> {
        None
    }
    /// The Nether biome at a block with Java's fuzzy zoom (`getBiome`).
    fn nether_biome_at(&self, p: IVec3) -> Option<crate::world::nether_biome::NetherBiome> {
        self.nether_biome(p.x, p.z)
    }
    /// `getBestOwnOrNeighbourSignal` at `p`: what primes an explosive
    /// sulfur cube standing there.
    fn redstone_signal(&self, _p: IVec3) -> u8 {
        0
    }
    /// Java's position-sensitive conduction predicate. Only an open
    /// shulker box needs information beyond the state.
    fn redstone_conductor_at(&self, _p: IVec3, b: Block) -> bool {
        crate::world::redstone_blocks::conductor(b)
    }
    /// Java moon brightness; clients set this from their saved day count.
    /// Inside a Nether fortress piece, where fortress mobs spawn.
    fn in_fortress(&self, _p: IVec3) -> bool {
        false
    }
    /// v0.16 Track E: inside a Nether fortress's whole bounding box
    /// (`StructureManager.getStructureAt`), for `isInNetherFortressBounds`.
    fn in_fortress_bounds(&self, _p: IVec3) -> bool {
        false
    }
    /// Inside an ancient city's bounding box, where its empty
    /// `spawn_overrides` stop every natural spawn.
    fn in_ancient_city(&self, _p: IVec3) -> bool {
        false
    }
    /// Inside a trial chamber piece, where nothing spawns naturally.
    fn in_trial_chamber(&self, _p: IVec3) -> bool {
        false
    }
    fn structures_near(&self, _p: IVec3, _r: i32) -> Vec<std::sync::Arc<crate::world::temples::Built>> {
        Vec::new()
    }
    /// v1.1 Track 6 (GEN-05h): the End cities' structure entities in the
    /// loaded chunks, registered with their chunks: each shulker's cell
    /// (`Sentry` marker, `None`) and the ships' elytra item frames (cell,
    /// `Some` facing out of the wall).
    fn end_city_entities(&self, _visit: &mut dyn FnMut(IVec3, Option<IVec3>)) {}
    /// v1.14 Track 15: the End crystals that come with the land of an
    /// Overworld made of `the_end`, one to a pillar.
    fn spike_crystals(&self) -> &[DVec3] {
        &[]
    }
    /// `findNearestMapStructure(DOLPHIN_LOCATED, p, 50, false)`: the nearest
    /// ocean ruin or shipwreck a fed dolphin leads to.
    fn dolphin_treasure(&self, _p: IVec3) -> Option<IVec3> {
        None
    }
    /// The biome at a block, including underground cave biomes; defaults
    /// to the column's biome.
    fn cave_biome(&self, p: IVec3) -> crate::world::terrain::Biome {
        self.biome(p.x, p.z)
    }
    /// v1.13 Track 3: the id of the biome at a block in any dimension, with
    /// what `/fillbiome` set.
    fn biome_id(&self, p: IVec3) -> &'static str {
        self.nether_biome_at(p).map_or_else(|| self.cave_biome(p).name(), |b| b.name())
    }
    /// Java 26.3's gameplay/snow_golem_melts environment attribute.
    fn snow_golem_melts(&self, p: IVec3) -> bool {
        self.nether_biome(p.x, p.z).is_some() || self.cave_biome(p).snow_golem_melts()
    }
    /// Bastion remnants near `p`, whose residents spawn once.
    fn bastions_near(&self, _p: IVec3, _r: i32) -> Vec<std::sync::Arc<crate::world::bastion::Bastion>> {
        Vec::new()
    }
}

impl MobWorld for World {
    fn loot_world(&self) -> Option<&World> {
        Some(self)
    }

    fn unlinked_gateway_leads(&self, cell: IVec3) -> bool {
        self.generator.dimension == crate::world::terrain::Dimension::End || self.return_gateway_exit(cell).is_some()
    }

    fn redstone_signal(&self, p: IVec3) -> u8 {
        self.redstone_power(p)
    }
    fn redstone_conductor_at(&self, p: IVec3, b: Block) -> bool {
        World::redstone_conductor_at(self, p, b)
    }
    fn chest_open_count(&self, p: IVec3) -> u8 {
        self.chest_viewers(self.chest_halves(p).0)
    }
    fn day_ticks(&self) -> Option<u32> {
        Some(self.gameplay_day_tick())
    }
    fn bee_night(&self, daylight: f32) -> bool {
        self.beehives.night.unwrap_or(daylight < 0.35)
    }
    fn bees_stay_for_rain(&self, _raining: bool) -> bool {
        World::bees_stay_for_rain(self)
    }
    fn inhabited_columns(&self, visit: &mut dyn FnMut(glam::IVec2, i64)) {
        World::inhabited_columns(self, visit);
    }
    fn bee_hive_full(&self, p: IVec3) -> bool {
        self.beehive(p).is_some_and(|h| h.bees.iter().all(Option::is_some))
    }
    fn bee_hives(&self, center: IVec3, visit: &mut dyn FnMut(IVec3, bool)) {
        // At most 41*41 short ordered ranges; distant saved nests are not scanned.
        for x in center.x - 20..=center.x + 20 {
            for y in center.y - 20..=center.y + 20 {
                for p in self.beehives.active.range([x, y, center.z - 20]..=[x, y, center.z + 20]) {
                    if let Some(h) = self.beehives.hives.get(p) {
                        visit(IVec3::from_array(*p), h.bees.iter().all(Option::is_some));
                    }
                }
            }
        }
    }
    fn generation_columns(&self, visit: &mut dyn FnMut(glam::IVec2)) {
        // v1.14 Track 14: `FlatLevelSource.spawnOriginalMobs` does nothing,
        // and a debug world's places its own.
        if !self.generator.is_flat() && !self.generator.is_debug() {
            self.visit_spawn_columns(visit);
        }
    }
    fn generation_columns_revision(&self) -> Option<u64> {
        Some(self.spawn_columns_revision())
    }
    fn generation_dimension(&self) -> Dimension {
        self.generator.dimension
    }
    fn terrain_generation(&self) -> crate::world::terrain::Generation {
        self.generator.generation
    }
    fn spawn_inside_border(&self, cell: IVec3) -> bool {
        self.border.contains_block(cell)
    }
    fn navigation_updates(&self, since: u64, visit: &mut dyn FnMut(IVec3)) -> (u64, bool) {
        World::navigation_updates(self, since, visit)
    }

    fn village_pois(&self, visit: &mut dyn FnMut(IVec3, Block)) {
        self.visit_village_pois(visit);
    }
    fn village_homes(&self, visit: &mut dyn FnMut(IVec3, IVec3)) {
        self.visit_village_homes(visit);
    }
    fn village_residents(&self, visit: &mut dyn FnMut(IVec3, crate::world::village::Resident)) {
        self.visit_village_residents(visit);
    }
    fn structure_entities_with_chunk(&self) -> bool {
        self.generator.generation >= crate::world::terrain::Generation::V7
    }
    fn mineshaft_carts(&self, visit: &mut dyn FnMut(IVec3, u64)) {
        self.visit_mineshaft_carts(visit);
    }
    fn camp_cushions(&self, visit: &mut dyn FnMut(IVec3, u8, f64)) {
        self.visit_camp_cushions(visit);
    }
    fn seed(&self) -> u64 {
        self.generator.seed
    }
    fn biome(&self, x: i32, z: i32) -> crate::world::terrain::Biome {
        self.generator.surface_biome(x, z)
    }
    fn snow_golem_melts(&self, p: IVec3) -> bool {
        self.snow_golem_melts_at(p)
    }
    fn nether_biome(&self, x: i32, z: i32) -> Option<crate::world::nether_biome::NetherBiome> {
        self.generator.nether_biome(x, z)
    }
    fn nether_biome_at(&self, p: IVec3) -> Option<crate::world::nether_biome::NetherBiome> {
        if matches!(self.generator.dimension, Dimension::Custom(_))
            && let Some(name) = self.biome_edits.get(p)
        {
            return crate::world::terrain::Biome::from_name(name)?.nether();
        }
        self.generator.nether_biome_at(p)
    }
    fn rains_on(&self, p: IVec3) -> bool {
        World::rains_on(self, p)
    }
    fn loaded(&self, p: IVec3) -> bool {
        self.is_loaded(p)
    }
    fn entity_ticking(&self, p: IVec3) -> bool {
        self.is_entity_ticking(p)
    }
    fn block_light(&self, p: IVec3) -> u8 {
        World::block_light(self, p)
    }
    fn sky_light_level(&self, p: IVec3) -> Option<u8> {
        World::sky_light(self, p)
    }
    fn world_surface(&self, x: i32, z: i32) -> Option<i32> {
        self.world_surface_height(x, z)
    }
    fn loaded_heightmap(&self, map: Heightmap, x: i32, z: i32) -> Option<i32> {
        // World::heightmap skips missing rows. Require the whole column
        // before the one scan so a missing roof can't expose a lower floor.
        if !self.column_loaded(x, z) {
            return None;
        }
        let y = self.heightmap(map, x, z);
        (y > self.min_y()).then_some(y)
    }
    fn has_world_surface(&self, x: i32, z: i32) -> bool {
        World::has_world_surface(self, x, z)
    }
    fn light_settled(&self) -> bool {
        World::light_settled(self)
    }
    fn spawn_light_settled(&self) -> bool {
        World::light_settled_for_ticks(self)
    }
    fn surface(&self, x: i32, z: i32) -> Option<i32> {
        self.surface_height(x, z)
    }
    fn exposed(&self, p: IVec3) -> bool {
        self.sky_exposed(p)
    }
    fn spawners(&self) -> Vec<(IVec3, MobKind)> {
        World::spawners(self)
    }
    fn structures_near(&self, p: IVec3, r: i32) -> Vec<std::sync::Arc<crate::world::temples::Built>> {
        self.generator.temples.near(&self.generator, p, r)
    }
    fn end_city_entities(&self, visit: &mut dyn FnMut(IVec3, Option<IVec3>)) {
        self.visit_end_city_entities(visit);
    }
    fn spike_crystals(&self) -> &[DVec3] {
        self.generator.spike_crystals()
    }
    fn dolphin_treasure(&self, p: IVec3) -> Option<IVec3> {
        use crate::world::structure_search::{DOLPHIN_RADIUS, Target, find};
        use crate::world::temples::Kind;
        // `#dolphin_located`.
        let treasure = [Target::Temple(Kind::OceanRuin), Target::Temple(Kind::Shipwreck)];
        find(&self.generator, &treasure, p, DOLPHIN_RADIUS, &|_| false)
    }
    fn cave_biome(&self, p: IVec3) -> crate::world::terrain::Biome {
        self.biome_at(p)
    }
    fn biome_id(&self, p: IVec3) -> &'static str {
        self.biome_name_at(p)
    }
    fn in_fortress(&self, p: IVec3) -> bool {
        self.generator.in_fortress(p)
    }
    fn in_fortress_bounds(&self, p: IVec3) -> bool {
        self.generator.in_fortress_bounds(p)
    }
    fn in_ancient_city(&self, p: IVec3) -> bool {
        self.generator.in_ancient_city(p)
    }
    fn in_trial_chamber(&self, p: IVec3) -> bool {
        self.generator.trial_chambers.holds(&self.generator, p)
    }
    fn bastions_near(&self, p: IVec3, r: i32) -> Vec<std::sync::Arc<crate::world::bastion::Bastion>> {
        self.generator.bastions_near(p, r)
    }
}

/// Stable identity of a player within a world. The local player is
/// [`PlayerId::HOST`]; hosted agent profiles keep their own IDs in saves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PlayerId(pub u32);

impl PlayerId {
    pub const HOST: Self = Self(0);
}

/// A player as the entity simulation sees them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Target {
    pub id: PlayerId,
    /// Feet position.
    pub pos: DVec3,
    /// Hostile mobs chase and attack (false in creative or while dead).
    pub targetable: bool,
    /// Spectators neither drive natural spawning nor prevent despawning.
    pub spectator: bool,
    /// Experience orbs fly to living players only.
    pub alive: bool,
    /// Unit view direction (zero if unknown): endermen notice stares.
    pub look: DVec3,
    /// Horizontal facing in radians, retained even while looking straight up or down.
    pub yaw: f32,
    /// Which arm carries the selected item (`Player.getMainArm`).
    pub left_handed: bool,
    /// Thorns level of each worn armor piece: melee attackers get hurt.
    pub thorns: [u8; 4],
    /// Mainhand enchantments apply to kills caused by this player's Thorns.
    pub held_enchants: crate::enchant::Enchants,
    /// Current collision box (pose-dependent).
    pub shape: crate::physics::Shape,
    /// Wears a piece of golden armor, which keeps piglins calm.
    pub gold_armor: bool,
    /// A raised shield (`isBlocking`): a ravager it stops may be stunned.
    pub blocking: bool,
    /// Selected food for animal temptation, shared by every input device.
    pub held_item: Option<crate::item::Item>,
    /// R11b: the off-hand item, which `TemptGoal.shouldFollow` and
    /// `BegGoal.playerHoldingInteresting` read as well as the main hand.
    pub offhand_item: Option<crate::item::Item>,
    pub on_ground: bool,
    pub in_water: bool,
    /// `Player.isSwimming`: sprint-swimming (dolphins swim along).
    pub swimming: bool,
    pub sprinting: bool,
    pub passenger: bool,
    /// R15c (ENV-01a): `abilities.flying` (a creative player in flight):
    /// `Player.onAboveBubbleColumn` sends no splashes, and (R11c) a parrot
    /// won't land on the player's shoulder.
    pub flying: bool,
    /// Current health in half hearts (witches choose potions from it).
    pub health: f32,
    /// Bit set of the target's active [`crate::simulation::effects::Effect`]s.
    pub effects: u64,
    /// Occupied humanoid armor slots, for Java invisibility detection.
    pub armor_pieces: u8,
    pub sneaking: bool,
    pub time_since_rest: u32,
    /// R11c: `isSleeping`, and `getSleepTimer()` while asleep (ticks in bed);
    /// cats relax on a sleeping owner.
    pub sleeping: bool,
    pub sleep_ticks: u32,
    /// R11c: `isInPowderSnow` (a parrot won't land on the shoulder of a
    /// player in powder snow, or one [`Self::flying`]).
    pub in_powder_snow: bool,
    /// Ticks of Darkness left (0 without it): wardens and shriekers only
    /// renew it once under 200.
    pub darkness_ticks: u32,
    /// v0.16 Track B: gliding on elytra (`isFallFlying`): a held rocket pushes.
    pub fall_flying: bool,
    /// R11e: `fallDistance` (a shoulder parrot leaves past 0.5).
    pub fall_distance: f64,
    /// R11f: Riptide's spin (`isAutoSpinAttack`; `startAutoSpinAttack`
    /// lets shoulder parrots go).
    pub spin_attack: bool,
    /// Velocity in blocks a second (a lead's spring reads its movement).
    pub vel: DVec3,
    /// v0.16 Track C: the mob head worn in the helmet slot, which halves
    /// how far its own kind sees this player (`MobVisibility`).
    pub head: Option<crate::world::skulls::Kind>,
    /// v1.0 gap Track 8d: `abilities.invulnerable` (creative), which
    /// refuses every hit but `#bypasses_invulnerability`.
    pub invulnerable: bool,
    /// v1.0 gap Track 8d: the hurt cooldown's `lastHurt` while it is in
    /// its first half, when a hit no harder is refused.
    pub last_hurt: Option<f32>,
    /// The world's difficulty, which scales a mob's hit on a player
    /// (`Player.hurtServer`'s `scalesWithDifficulty`).
    pub difficulty: crate::simulation::difficulty::Difficulty,
    /// v1.0 second gap round R12d: a helmet in `#gaze_disguise_equipment`
    /// (a carved pumpkin), which endermen don't see a stare through
    /// (`LivingEntity.PLAYER_NOT_WEARING_DISGUISE_ITEM`).
    pub gaze_disguise: bool,
    /// v1.5 Track 2: the player's team (its place among the scoreboard's
    /// teams) and whether it allows friendly fire.
    pub team: Option<(u16, bool)>,
}

impl Target {
    /// v1.5 Track 2: `Player.canHarmPlayer` (`Entity.doTeamsAllowDamage`):
    /// a teammate's hit is refused unless the team allows friendly fire.
    pub fn teams_allow(&self, attacker: Option<&Target>) -> bool {
        match (self.team, attacker.and_then(|a| a.team)) {
            (Some((mine, friendly_fire)), Some((theirs, _))) if mine == theirs => friendly_fire,
            _ => true,
        }
    }

    /// v1.0 second gap round R12d: whether `helmet` is in
    /// `#gaze_disguise_equipment` (26.3: the carved pumpkin).
    pub fn gaze_disguise_of(helmet: Option<crate::inventory::Stack>) -> bool {
        helmet.is_some_and(|s| {
            crate::datapack::game_tags::item_or(
                crate::datapack::game_tags::ItemTag::GazeDisguiseEquipment,
                s.item,
                || s.item.block().is_some_and(|b| b.base() == crate::world::block::Block::CARVED_PUMPKIN),
            )
        })
    }

    /// v1.0 gap Track 8d: whether this player's `hurtServer` refuses a hit of
    /// `damage` outright (creative, or a hit no harder than the last within
    /// the hurt cooldown), after the difficulty scales a mob's hit (`scaled`).
    /// A refused arrow or trident bounces off.
    pub fn refuses_hit(&self, damage: f32, scaled: bool) -> bool {
        let damage = if scaled { self.difficulty.mob_damage(damage) } else { damage };
        self.invulnerable || damage <= 0.0 || self.last_hurt.is_some_and(|last| damage <= last)
    }

    /// `getEyeHeight` for the player's pose: 1.62 standing, 1.27 crouching,
    /// 0.4 swimming, gliding or crawling (Track 2d: the eye mobs look at).
    pub fn eye_height(&self) -> f64 {
        match self.shape.height {
            h if h < 1.0 => 0.4,
            h if h < 1.6 => 1.27,
            _ => crate::player::EYE_HEIGHT,
        }
    }

    /// R11b: whether either hand holds an item `wanted` accepts (Java's
    /// `getItemInHand` over both `InteractionHand`s).
    pub fn holds(&self, wanted: impl Fn(crate::item::Item) -> bool) -> bool {
        self.held_item.is_some_and(&wanted) || self.offhand_item.is_some_and(&wanted)
    }

    /// The player's eye position.
    pub fn eye(&self) -> DVec3 {
        self.pos + DVec3::Y * self.eye_height()
    }

    /// Whether the target has `effect` active.
    pub fn has_effect(&self, effect: crate::simulation::effects::Effect) -> bool {
        self.effects & (1u64 << effect as u32) != 0
    }

    /// LivingEntity.getVisibilityPercent, before equipment-specific mob disguises.
    pub fn visibility_percent(&self) -> f64 {
        let discrete = if self.sneaking { 0.8 } else { 1.0 };
        if self.has_effect(crate::simulation::effects::Effect::Invisibility) {
            discrete * 0.7 * f64::from((f32::from(self.armor_pieces.min(4)) / 4.).max(0.1))
        } else {
            discrete
        }
    }

    /// TargetingConditions.test has a two-block minimum acquisition range.
    pub fn detection_range(&self, range: f64) -> f64 {
        (range * self.visibility_percent()).max(2.)
    }

    /// v0.16 Track C: [`Target::visibility_percent`] as `mob` sees it: a
    /// head of its own kind in the helmet slot halves it (`Items.*_HEAD`'s
    /// `loweredMobVisibility`).
    pub fn visibility_percent_for(&self, mob: MobKind) -> f64 {
        let disguise = self.head.is_some_and(|k| k.disguises_from(mob));
        (self.visibility_percent() * if disguise { 0.5 } else { 1.0 }).clamp(0.0, 10.0)
    }

    /// [`Target::detection_range`] for `mob`, heads included.
    pub fn detection_range_for(&self, range: f64, mob: MobKind) -> f64 {
        (range * self.visibility_percent_for(mob)).max(2.)
    }

    /// A living player; set [`Target::alive`] for one waiting to respawn.
    pub fn new(id: PlayerId, pos: DVec3, targetable: bool) -> Self {
        Self {
            id,
            pos,
            targetable,
            alive: true,
            spectator: false,
            look: DVec3::ZERO,
            yaw: 0.0,
            left_handed: false,
            thorns: [0; 4],
            held_enchants: Default::default(),
            shape: crate::player::SHAPE,
            gold_armor: false,
            held_item: None,
            offhand_item: None,
            on_ground: true,
            in_water: false,
            swimming: false,
            sprinting: false,
            passenger: false,
            health: crate::simulation::survival::MAX_HEALTH,
            effects: 0,
            armor_pieces: 0,
            sneaking: false,
            time_since_rest: 0,
            sleeping: false,
            sleep_ticks: 0,
            flying: false,
            in_powder_snow: false,
            darkness_ticks: 0,
            head: None,
            invulnerable: false,
            last_hurt: None,
            difficulty: crate::simulation::difficulty::Difficulty::Normal,
            gaze_disguise: false,
            team: None,
            blocking: false,
            fall_flying: false,
            fall_distance: 0.0,
            spin_attack: false,
            vel: DVec3::ZERO,
        }
    }

    /// Thorns levels from worn armor.
    pub fn thorns_of(armor: &[Option<crate::inventory::Stack>; 4]) -> [u8; 4] {
        armor.map(|s| s.map_or(0, |s| s.enchants.level(crate::enchant::Enchantment::Thorns)))
    }

    /// This player's collision box.
    pub fn aabb(&self) -> (DVec3, DVec3) {
        let (w, h) = (self.shape.half_width, self.shape.height);
        (self.pos - DVec3::new(w, 0.0, w), self.pos + DVec3::new(w, h, w))
    }

    /// Whether `p` is inside this player's collision box.
    pub fn contains(&self, p: DVec3) -> bool {
        let d = p - self.pos;
        d.x.abs() < self.shape.half_width
            && d.z.abs() < self.shape.half_width
            && (0.0..self.shape.height).contains(&d.y)
    }
}

/// Per-tick inputs for the entity update.
pub struct Ctx {
    /// Every player in this world. Mobs spawn around, despawn away from and
    /// chase any of them.
    pub players: Vec<Target>,
    /// Skylight multiplier, 1 at noon.
    pub daylight: f32,
    /// Gameplay light from the reference day clock and weather attributes.
    pub spawn_light: crate::simulation::lighting::SpawnLight,
    /// Natural spawning on/off.
    pub spawning: bool,
    /// Rain keeps undead mobs from burning in the sun.
    pub raining: bool,
    /// Which mobs spawn, and where: on the surface under the Overworld sky,
    /// on cavern and island floors elsewhere.
    pub dimension: Dimension,
}

impl Ctx {
    /// The unit tests' context: a dry Overworld with nothing spawning and
    /// full daylight or night to match `daylight`.
    #[cfg(test)]
    pub(crate) fn overworld(players: Vec<Target>, daylight: f32) -> Self {
        use crate::simulation::lighting::SpawnLight;
        Self {
            players,
            daylight,
            spawn_light: if daylight > 0.5 { SpawnLight::DAY } else { SpawnLight::NIGHT },
            spawning: false,
            raining: false,
            dimension: Dimension::Overworld,
        }
    }

    /// Fox, zombie and sun-avoidance goals historically test the adapter's
    /// daylight fraction. For custom types they need `Level.isBrightOutside`
    /// even with no sun, a ceiling, or fixed time.
    fn bright_for_goals(&self) -> bool {
        match self.dimension {
            Dimension::Custom(_) => self.dimension.is_bright_outside(self.spawn_light.sky_darken),
            _ => self.daylight > 0.5,
        }
    }

    /// Squared distance from `pos` to the closest player, if there is any.
    pub fn nearest_player_dist2(&self, pos: DVec3) -> Option<f64> {
        self.players.iter().filter(|t| !t.spectator).map(|t| t.pos.distance_squared(pos)).min_by(f64::total_cmp)
    }

    /// Nearest player inside its visibility-scaled acquisition range.
    pub fn nearest_detectable_target(&self, pos: DVec3, range: f64) -> Option<&Target> {
        self.players
            .iter()
            .filter(|t| t.targetable && t.alive && t.pos.distance_squared(pos) <= t.detection_range(range).powi(2))
            .min_by(|a, b| a.pos.distance_squared(pos).total_cmp(&b.pos.distance_squared(pos)))
    }

    /// The closest player hostile mobs may attack, like Minecraft's
    /// nearest-attackable-player targeting.
    pub fn nearest_target(&self, pos: DVec3) -> Option<&Target> {
        self.players
            .iter()
            .filter(|t| t.targetable)
            .min_by(|a, b| a.pos.distance_squared(pos).total_cmp(&b.pos.distance_squared(pos)))
    }
}

/// [`Entities::honey_slide_effects`] on the fields it uses.
pub(super) fn honey_effects(rng: &mut Rng, particles: &mut crate::particles::Requests, pos: DVec3) {
    let sound = rng.next_int(5) == 0;
    let count = if rng.next_int(5) == 0 { 5 } else { 0 };
    if sound || count != 0 {
        particles.push(crate::particles::Request::Honey { pos, count, sound });
    }
}

/// Small deterministic RNG (splitmix64). R11d: `Clone` and `Debug`, so a
/// mob's goal state can keep its own (`mob::bee_goals`).
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed)
    }

    /// Unbiased bounded integer draw for Java-style spawn/drop rolls.
    pub fn next_int(&mut self, bound: u32) -> u32 {
        assert!(bound > 0);
        let threshold = bound.wrapping_neg() % bound;
        loop {
            let n = splitmix64(&mut self.0) as u32;
            if n >= threshold {
                return n % bound;
            }
        }
    }

    pub fn next_f32(&mut self) -> f32 {
        (splitmix64(&mut self.0) >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn next_u64(&mut self) -> u64 {
        splitmix64(&mut self.0)
    }

    /// A double in `[0, 1)` (Java's `nextDouble`, 53 bits).
    pub fn next_f64(&mut self) -> f64 {
        (splitmix64(&mut self.0) >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next_f32()
    }

    pub fn chance(&mut self, p: f32) -> bool {
        self.next_f32() < p
    }

    /// Java's `RandomSource.triangle(center, deviation)`.
    pub fn triangle(&mut self, center: f64, deviation: f64) -> f64 {
        center + deviation * (self.next_f32() as f64 - self.next_f32() as f64)
    }
}

/// v1.0 final F8: how long a departed mob is remembered for a death
/// message, in seconds: the combat tracker's longest memory
/// (`RESET_COMBAT_STATUS_TIME`) and a few seconds more.
pub const DEPARTED_MEMORY: f32 = 20.0;
/// v1.0 final F8: at most this many departed mobs are remembered.
pub const DEPARTED_MAX: usize = 64;

pub struct Entities {
    pub mobs: Vec<Mob>,
    /// v1.13 Track 3: the intents mods gave this level's mobs.
    steering: mob::intent::Steering,
    /// v1.4: what mobs and projectiles saw players do, for the players'
    /// advancements.
    pub reports: crate::session::events::Reports,
    /// Evoker fangs, including command-created ones waiting to bite.
    pub fangs: Vec<illager::Fang>,
    fang_carry: f64,
    pub phantom_spawning: bool,
    pub(super) phantom_next: i32,
    pub(super) phantom_clock: f64,
    /// Visual requests shared by local, controller and agent combat.
    pub particles: crate::particles::Requests,
    pub arrows: Vec<Arrow>,
    pub pearls: Vec<pearl::Pearl>,
    /// v1.0 final F11: Java chunks where a pearl renewed its owner's
    /// `ENDER_PEARL` ticket this tick ([`pearl::Pearl::ticket`]); the game
    /// takes them into its level's tickets.
    pub pearl_tickets: Vec<glam::IVec2>,
    pub potions: Vec<potion::ThrownPotion>,
    pub clouds: Vec<lingering::Cloud>,
    pub thrown: Vec<thrown::Thrown>,
    /// Thrown tridents (v0.16), saved with the dimension.
    pub tridents: Vec<trident::Trident>,
    pub bobbers: Vec<bobber::Bobber>,
    pub eyes: Vec<eye::EnderEye>,
    pub fireballs: Vec<fireball::Fireball>,
    /// v0.16 Track B: firework rockets (not saved; each lives under four seconds).
    pub fireworks: Vec<firework::Rocket>,
    /// Bursts whose twinkle is still to sound, and the ticks until it does.
    firework_twinkles: Vec<(DVec3, u32)>,
    /// v0.16 Track C: the Wither's flying skulls.
    pub wither_skulls: Vec<wither::Skull>,
    /// v0.16 Track C: charged creeper blasts about to go off (never saved).
    pub(crate) charged_blasts: Vec<DVec3>,
    /// v0.16 Track A: shulker bullets (saved since v1.0 second gap round R12).
    pub shulker_bullets: Vec<shulker::Bullet>,
    /// v1.0 Track 9: the vehicle stores each player has open, one entry per
    /// viewer ([`Entities::set_vehicle_viewers`]). Not saved.
    vehicle_viewers: Vec<u32>,
    /// Ominous item spawners over trial chamber fights (see [`trial`]).
    pub item_spawners: Vec<trial::ItemSpawner>,
    pub lightning: Vec<lightning::Bolt>,
    lightning_remainder: f64,
    pub tnt: Vec<tnt::PrimedTnt>,
    /// Dropped items. They stay put (and don't age) while their chunk is
    /// unloaded, and are saved with the world.
    pub items: Vec<ItemEntity>,
    /// Experience orbs, kept and saved like dropped items.
    pub orbs: Vec<XpOrb>,
    pub minecarts: Vec<minecart::Minecart>,
    next_cart: u32,
    /// Item frames, paintings and armor stands (see [`decor`]).
    pub decor: Vec<decor::Decor>,
    /// Command-created displays, markers and interaction boxes.
    pub displays: Vec<display::DisplayEntity>,
    /// Ticks the decorations have run, for an armor stand's double hit.
    decor_clock: u64,
    /// Entities of unloaded chunks, out of the level until their chunk loads.
    storage: chunk_storage::EntityStorage,
    /// The dragon fight, in levels whose type enables it.
    pub fight: Option<dragon::Fight>,
    /// Gateways of a level without a dragon fight. See [`Entities::gateways`].
    standalone_gateways: dragon::gateway::Gateways,
    /// v1.0 Track 7: Ender Dragons no fight owns (spawn eggs), in any dimension.
    pub wild_dragons: dragon::Wild,
    /// v0.16 Track G: End crystals, in any dimension (the End's tick with
    /// the fight).
    pub crystals: crystal::Crystals,
    /// Partial tick for crystals and gateways in levels without a fight.
    crystal_time: f64,
    /// Java `doMobLoot`; set by the world before each update.
    pub mob_loot: bool,
    pub neutral_forgive_dead_players: bool,
    pub neutral_universal_anger: bool,
    /// v1.10 Track 3: the scoreboard teams of entities (`Entity.getTeam`),
    /// by UUID and the team's place among the scoreboard's teams, sorted by
    /// UUID; with the scoreboard revision they were read at
    /// ([`Entities::set_mob_teams`]). Not saved: the scoreboard is.
    mob_teams: Vec<(holder::Uuid, u16)>,
    mob_teams_revision: Option<u64>,
    /// Some mob was given a team by [`Entities::refresh_mob_teams`].
    mob_teams_given: bool,
    /// UUID changes awaiting the world's shared scoreboard.
    conversions: conversion::Conversions,
    /// v1.12 Track 5: each player's scoreboard team at the last update
    /// (from its `Ctx`), for hits made between updates (a piglin's
    /// `maybeRetaliate`). Not saved.
    player_teams: Vec<(PlayerId, u16)>,
    /// Global thunder state, independent of local rain precipitation.
    pub thundering: bool,
    pub moon_brightness: f32,
    /// R18: the loaded columns' inhabited time (Java chunk column, ticks),
    /// copied from the world at the start of each update
    /// ([`MobWorld::inhabited_columns`]) for local difficulty.
    inhabited: rustc_hash::FxHashMap<glam::IVec2, i64>,
    /// The overworld clock in ticks (Java's `getOverworldClockTime`), for local difficulty.
    pub clock_time: i64,
    /// The world's difficulty as of the latest update (Java's
    /// `Level.getDifficulty()`, which equipment rolls read at spawn).
    pub difficulty: crate::simulation::difficulty::Difficulty,
    pub village_time: f64,
    pub village_day: i64,
    /// v1.0 second gap round R13: the level's game time
    /// (`Level.getGameTime()`, `maps.game_ticks`), which villagers' restocks,
    /// gossip, sleep and golem checks read; the day clock is only the day
    /// number `shouldRestock` compares.
    pub game_time: i64,
    /// R13: the boxes of the living, non-spectating players as of the
    /// latest update, which a summoned golem's `isUnobstructed` reads (and,
    /// v1.1 Track 2, a boat's collisions).
    pub(super) player_boxes: Vec<(PlayerId, (DVec3, DVec3))>,
    /// R13: this level's dimension (set by the host), which tags villagers'
    /// POI memories through portals.
    pub dimension: Dimension,
    /// R13: beds players sleep in (`BedBlock.OCCUPIED`), set by the host.
    pub player_beds: Vec<IVec3>,
    /// v1.14 Track 4: `VillageSiege`. Not saved, as Java's isn't.
    pub siege: siege::Siege,
    /// R13: the villagers' brain clock for `AcquirePoi` and the job-site
    /// walk (ticks counted by the village pass; Java reads the game time,
    /// and only intervals matter).
    pub(super) poi_clock: i64,
    /// R13b: the world's random sequences and seed, lent to the entity
    /// pass by `update_world` so a villager draws its offers when Java's
    /// `getOffers` first reads them (`None` outside that pass).
    pub(crate) trade_sequences: Option<(crate::world::loot::RandomSequences, u64)>,
    /// v1.8 Track 1: the players as loot contexts see them
    /// ([`Entities::set_loot_players`]). Not saved.
    pub(crate) loot_players: Vec<(PlayerId, crate::loot_data::EntityView)>,
    /// Shared with the level only while a pack resolves loot text.
    pub loot_text: Option<std::sync::Arc<crate::loot_data::lore::GameText>>,
    loot_level: Option<loot_context::LootLevel>,
    /// v1.13 Track 0: what the entities tell the mods and ask them.
    pub mods: crate::mods::Mods,
    /// v1.13 Track 5: the entities the mods were told of.
    told: Option<mod_events::Census>,
    /// R13b: the POI tickets villagers in other dimensions hold here.
    pub(super) foreign_claims: Vec<villager_poi::AwayClaim>,
    next_villager_id: u64,
    /// v0.15 Track E: this dimension's raids, the patrol spawner, bell
    /// resonances and hero gifts (saved as the `raids` property).
    pub raids: raid::Raids,
    /// Set while a raid or patrol spawns a mob (`EVENT` or `PATROL`), which
    /// skips the natural captain roll.
    pub(crate) raids_event_spawn: bool,
    /// v1.14 Track 5: `SpecialDates.isHalloween`, set by whoever knows the
    /// date ([`crate::special_dates`]); off in simulations of their own.
    pub halloween: bool,
    villager_births: rustc_hash::FxHashSet<IVec3>,
    village_timer: f32,
    cat_spawner: cat_spawner::Spawner,
    mob_index: mob_index::MobIndex,
    golem_index: mob_index::BoxIndex,
    separation: mob_index::Separation,
    claimed_beds: rustc_hash::FxHashSet<IVec3>,
    claimed_jobs: rustc_hash::FxHashSet<IVec3>,
    /// Villagers meeting at each bell (Java `PoiTypes.MEETING`: 32 tickets).
    claimed_meetings: rustc_hash::FxHashMap<IVec3, u8>,
    pending_sounds: Vec<EntityEvent>,
    player_sounds: Vec<(DVec3, PlayerSound)>,
    /// R11: each fence knot's `checkInterval` (`leash::tick_knots`), not saved.
    knot_checks: rustc_hash::FxHashMap<IVec3, u8>,
    /// Independently summoned knots, including ones with no leads yet.
    pub knots: Vec<objects::Knot>,
    /// Doors villagers opened, with seconds since a villager was last close by.
    door_watch: Vec<(IVec3, f32)>,
    trader_spawner: wandering_trader::Spawner,
    /// Where each is, how long it stays and where it holds a lead.
    trader_leaders: rustc_hash::FxHashMap<u64, (DVec3, f32, DVec3)>,
    /// R11c: each wandering trader's (by villager id) last attacker and its
    /// hurt stamp, for its trader llamas' defend goal (`mob::llama`).
    pub(crate) trader_hurt_by: rustc_hash::FxHashMap<u64, (mob::goals::Foe, u32)>,
    pub trader_spawning: bool,
    /// The spawn_monsters gamerule: hostile categories join natural spawning.
    pub monster_spawning: bool,
    /// The spawn_mobs rule for first-time chunk population. A custom
    /// level can generate chunks even when no player is there.
    pub generation_spawning: bool,
    /// The tnt_explodes gamerule: primed TNT and lit carts detonate.
    pub tnt_explodes: bool,
    /// v1.2 Track 4 (GEN-04c): the `allow_entering_nether_using_portals`
    /// rule for a trip from this level, for the portal steps entities take
    /// inside their own tick (shulker bullets).
    pub nether_trips: bool,
    /// v1.2 Track 4: Nether trips refused inside entities' ticks, which
    /// still owe the Nether its exit portal (taken with
    /// [`Entities::bound_bullet_departures`]).
    pub(crate) refused_trips: Vec<portal_travel::Refused>,
    /// The entity_drops gamerule: destroyed boats and minecarts drop their
    /// item and contents.
    pub entity_drops: bool,
    /// v1.0 R2: the block_drops gamerule, for armor stands, whose item and
    /// equipment drop through `Block.popResource` (`ArmorStand.brokenByPlayer`).
    pub block_drops: bool,
    /// The spawner_blocks_work gamerule: monster spawners tick.
    pub spawner_blocks: bool,
    /// The world spawn point when it lies in this dimension (Java's
    /// `ServerLevel.getRespawnData`); natural spawns keep 24 blocks clear of
    /// its block centre. Set by the world before each update.
    pub world_spawn: Option<IVec3>,
    /// The mobGriefing gamerule, shared by villager, piglin and allay item pickup.
    pub villager_griefing: bool,
    /// v1.0 gap Track 2f: each player's `lastHurtByMob` (a mob's uid), the
    /// hurt's number and its age in ticks, for the foxes'
    /// `DefendTrustedTargetGoal`.
    pub(crate) player_hurt_by: rustc_hash::FxHashMap<PlayerId, (fox::Attacker, u32, u32)>,
    /// v1.0 second gap round R12c: ticks since a living attacker's hit on
    /// each player was accepted by its hurt cooldown (Java's
    /// `lastHurtByMobTimestamp`, which `hurtServer` sets only then), for the
    /// dragon's wings.
    pub(crate) player_mob_hurt_age: rustc_hash::FxHashMap<PlayerId, u32>,
    /// R11: each player's `lastHurtMob` (a mob uid) and its timestamp (the
    /// hurt counter), which their wolves' `OwnerHurtTargetGoal` takes.
    pub(crate) player_hurt_mob: rustc_hash::FxHashMap<PlayerId, (u32, u32)>,
    pub(crate) player_hurts: u32,
    /// R11c: owners the bed code woke in the morning, with the ticks left of
    /// the ten their `getSleepTimer()` stays at 100 or more (cats' morning
    /// gifts, [`mob::feline`]).
    pub(crate) cat_wake: rustc_hash::FxHashMap<PlayerId, (u8, f32)>,
    /// v0.15 Track D: the `max_entity_cramming` gamerule, which caps
    /// Oozing's slimes.
    pub max_entity_cramming: i32,
    /// v1.2 Track 7 (PLY-03d): tamed pets' deaths since the game last
    /// asked: the owner and the death line (`TamableAnimal.die` sends
    /// `getCombatTracker().getDeathMessage()` to its owner under
    /// `show_death_messages`, which the game checks).
    pub pet_deaths: Vec<PetDeath>,
    /// v1.4: what players did here, for their statistics and advancements.
    pub deeds: crate::session::stats::Deeds,
    /// v0.15 Track D: bodies killed with Wind Charged, Weaving or Oozing,
    /// waiting for the world step.
    effect_deaths: Vec<effect_triggers::EffectDeath>,
    /// Seconds until another iron golem may be summoned.
    /// Seconds until the next gossip summon roll.
    gossip_timer: f32,
    rng: Rng,
    /// Players may hurt each other (a LAN world's PvP setting): their arrows hit players.
    pub pvp: bool,
    /// Seconds until each active spawner tries again (not saved, like a
    /// fresh Java spawner's short first delay).
    spawner_delays: rustc_hash::FxHashMap<IVec3, f32>,
    /// The spawners that began a new wait since the last client tick
    /// (`BaseSpawner.delay`'s block event), for the mobs drawn in them.
    pub spawner_waits: Vec<IVec3>,
    spawn_timer: f64,
    spawn_ticks: u64,
    generation_populated: rustc_hash::FxHashSet<glam::IVec2>,
    /// The world's [`MobWorld::generation_columns_revision`] when every
    /// column it had was populated.
    generation_seen: Option<u64>,
    merge_timer: f32,
    /// Next [`Mob::uid`] to hand out.
    next_uid: u32,
    /// v1.0 R15b: the last [`XpOrb::id`] handed out (not saved).
    last_orb_id: u32,
    /// v1.0 final F8: mobs gone from the level in the last
    /// [`DEPARTED_MEMORY`] seconds, as a death message names them: Java's
    /// `DamageSource` holds its entity, so a creeper's own blast (or a
    /// zombie that died or despawned since its hit) still names it by its
    /// custom name. Not saved; at most [`DEPARTED_MAX`].
    departed: Vec<(u32, crate::simulation::death_message::Attacker, f32)>,
    /// Living mobs as nether mobs saw them this update (reused buffer).
    nether_view: Vec<nether::Seen>,
    /// Players at the last update, to credit melee hits on nether mobs.
    player_spots: Vec<(PlayerId, DVec3)>,
    /// v1.1 Track 3: the collision boxes of the players who weren't
    /// spectators at the last update (`EntitySelector.NO_SPECTATORS`), for
    /// `BeehiveBlock.angerNearbyBees`.
    bee_box_players: Vec<(PlayerId, DVec3, DVec3)>,
    /// v1.1 Track 3: the section each player and dragon is in and when it
    /// entered it, by its cloud dose key ([`Entities::stamp_sections`]);
    /// mobs keep theirs. Never saved.
    section_stamps: Vec<(u64, IVec3, u64)>,
    /// The last section-entry stamp handed out.
    section_clock: u64,
    /// Player hits waiting for the hurt mob's `HurtByTargetGoal.canUse`
    /// (mob uid, attacker), resolved against the next update's players.
    hurt_by: Vec<(u32, PlayerId)>,
    /// Sculk bookkeeping: loaded catalysts, deaths whose experience a
    /// catalyst takes, and what each mob last did (see `sculk_events`).
    pub(crate) sculk: sculk_events::Sculk,
    /// R15c (ENV-01b): while a rider's use runs, the vehicle it rides:
    /// `ProjectileUtil.getEntityHitResult` skips entities in the rider's
    /// own root vehicle (the vehicle, and mobs riding it), so the crosshair
    /// picks past them.
    pub rider_pick: Option<u32>,
    /// The other players aren't part of `Entities`. Their nearest hit
    /// applies only while this player's hands are being simulated.
    pub(crate) interaction_cover: Option<crate::spectating::PlayerCover>,
    /// Bastion remnants (by their bounds' low corner) whose residents have
    /// spawned; saved with the nether mobs.
    bastions_populated: rustc_hash::FxHashSet<IVec3>,
    bastion_timer: f32,
    structures_populated: rustc_hash::FxHashSet<IVec3>,
    structure_timer: f32,
    /// Mobs drawn last frame (F3).
    pub rendered: usize,
    /// v1.14 Track 9: the entity the next view looks out of
    /// (`Camera.entity`), which that view leaves out. Taken by
    /// [`Entities::mesh`].
    pub seen_through: Option<targets::Key>,
    /// v1.14: whether the game is frozen, so that a view draws what has no
    /// player aboard as its last tick left it
    /// (`TickRateManager.isEntityFrozen`).
    pub frozen: bool,
    /// What the latest mesh left out, which has no shadow in it either.
    undrawn: Option<targets::Key>,
    mesh: model::EntityMesh,
    /// v0.18 Track 6: `--still-mobs`, for comparison captures. A mob that has
    /// landed stops updating (no AI, movement, burning or sounds), faces this
    /// point and keeps its lighting fresh, so its pose is the same in every run.
    pub still: Option<DVec3>,
    /// v1.0 gap Track 8d: `--burning`: still mobs hold still on fire.
    pub still_burning: bool,
    /// v1.14 Tracks 10 and 12: the look (`capture_look`, [`land_air_look`])
    /// each still mob (by uid) holds from its first update.
    still_looks: Vec<(u32, String)>,
    /// Updates since `still` was set, after which fliers hold still too.
    still_ticks: u32,
    /// v0.18 Track 6: this frame's shadow casters, kept to reuse the allocation.
    casters: Vec<shadow::Caster>,
    /// v0.18 Track 6: the mobs' simulation poses while `mesh` draws interpolated ones.
    poses: Vec<mob::Pose>,
    /// v1.0 gap Track 2c: each mob's heading and body while it is drawn.
    headings: Vec<(f32, f32)>,
}

impl Entities {
    /// v1.0 gap Track 2: the cracks of the doors mobs are breaking
    /// (`BreakDoorGoal`'s `destroyBlockProgress`), as crack fractions.
    pub fn door_cracks(&self) -> impl Iterator<Item = (IVec3, f32)> + '_ {
        self.mobs.iter().filter(|m| m.alive()).filter_map(|m| m.door_crack())
    }

    /// v1.10 Track 3: the entity members of the scoreboard's teams, read
    /// again only when the scoreboard's `revision` has moved
    /// ([`crate::scoreboard::Scoreboard::entity_teams`]).
    pub fn set_mob_teams(&mut self, revision: u64, teams: impl FnOnce() -> Vec<(holder::Uuid, u16)>) {
        if self.mob_teams_revision != Some(revision) {
            self.mob_teams = teams();
            self.mob_teams.sort_unstable();
            self.mob_teams_revision = Some(revision);
        }
    }

    /// v1.10 Track 3: each mob's `getTeam` for this update, from the
    /// scoreboard's entity members (nothing to do while no entity is on a
    /// team).
    pub(crate) fn refresh_mob_teams(&mut self) {
        if self.mob_teams.is_empty() && !self.mob_teams_given {
            return;
        }
        for i in 0..self.mobs.len() {
            let team = self.mob_team(self.mobs[i].uuid);
            self.mobs[i].team = team;
        }
        self.mob_teams_given = !self.mob_teams.is_empty();
    }

    /// v1.12 Track 5: the players' teams from this update's `ctx`.
    pub(crate) fn refresh_player_teams(&mut self, ctx: &Ctx) {
        self.player_teams.clear();
        self.player_teams.extend(ctx.players.iter().filter_map(|t| t.team.map(|(team, _)| (t.id, team))));
    }

    /// v1.12 Track 5: player `id`'s scoreboard team at the last update.
    pub(crate) fn player_team(&self, id: PlayerId) -> Option<u16> {
        self.player_teams.iter().find(|&&(p, _)| p == id).map(|&(_, team)| team)
    }

    /// v1.10 Track 3: `Entity.getTeam` of a mob with this UUID: its team's
    /// place among the scoreboard's teams, or none (a mob without a UUID
    /// holds no scores and is on no team).
    pub(crate) fn mob_team(&self, uuid: holder::Uuid) -> Option<u16> {
        if self.mob_teams.is_empty() || !uuid.is_some() {
            return None;
        }
        self.mob_teams.binary_search_by_key(&uuid, |&(u, _)| u).ok().map(|i| self.mob_teams[i].1)
    }
}

impl Entities {
    /// Drops sounds no frame will play (the headless harness has no audio,
    /// and nobody hears a background level, v1.0 final F11).
    pub fn clear_pending_sounds(&mut self) {
        self.pending_sounds.clear();
        self.player_sounds.clear();
    }

    /// Keep the same bound as the level's LAN sound tap.
    pub fn player_sound(&mut self, pos: DVec3, sound: PlayerSound) {
        if self.player_sounds.len() < 512 {
            self.player_sounds.push((pos, sound));
        }
    }

    pub fn take_player_sounds(&mut self) -> Vec<(DVec3, PlayerSound)> {
        std::mem::take(&mut self.player_sounds)
    }

    /// Creates an empty entity simulation with deterministic randomness from `seed`.
    pub fn new(seed: u64) -> Self {
        Self {
            steering: Default::default(),
            mobs: Vec::new(),
            reports: Default::default(),
            fangs: Vec::new(),
            fang_carry: 0.0,
            phantom_spawning: true,
            phantom_next: 0,
            phantom_clock: 0.,
            particles: Default::default(),
            arrows: Vec::new(),
            pearls: Vec::new(),
            pearl_tickets: Vec::new(),
            potions: Vec::new(),
            clouds: Vec::new(),
            thrown: Vec::new(),
            tridents: Vec::new(),
            bobbers: Vec::new(),
            eyes: Vec::new(),
            fireballs: Vec::new(),
            fireworks: Vec::new(),
            firework_twinkles: Vec::new(),
            wither_skulls: Vec::new(),
            charged_blasts: Vec::new(),
            shulker_bullets: Vec::new(),
            vehicle_viewers: Vec::new(),
            item_spawners: Vec::new(),
            lightning: Vec::new(),
            lightning_remainder: 0.,
            tnt: Vec::new(),
            items: Vec::new(),
            orbs: Vec::new(),
            minecarts: Vec::new(),
            next_cart: 1,
            decor: Vec::new(),
            displays: Vec::new(),
            decor_clock: 0,
            storage: Default::default(),
            fight: None,
            standalone_gateways: Default::default(),
            wild_dragons: dragon::Wild::default(),
            crystals: crystal::Crystals::default(),
            crystal_time: 0.0,
            mob_loot: true,
            neutral_forgive_dead_players: true,
            neutral_universal_anger: false,
            mob_teams: Vec::new(),
            mob_teams_revision: None,
            mob_teams_given: false,
            conversions: Default::default(),
            player_teams: Vec::new(),
            thundering: false,
            moon_brightness: 1.0,
            inhabited: Default::default(),
            clock_time: 0,
            difficulty: Default::default(),
            village_time: 0.25,
            village_day: 0,
            game_time: 0,
            player_boxes: Vec::new(),
            dimension: Dimension::Overworld,
            player_beds: Vec::new(),
            siege: siege::Siege::default(),
            poi_clock: 0,
            trade_sequences: None,
            loot_players: Vec::new(),
            loot_text: None,
            loot_level: None,
            mods: Default::default(),
            told: None,
            foreign_claims: Vec::new(),
            next_villager_id: 1,
            raids: Default::default(),
            raids_event_spawn: false,
            halloween: false,
            villager_births: Default::default(),
            village_timer: 0.0,
            cat_spawner: Default::default(),
            mob_index: Default::default(),
            golem_index: Default::default(),
            separation: Default::default(),
            claimed_beds: Default::default(),
            claimed_jobs: Default::default(),
            claimed_meetings: Default::default(),
            pending_sounds: Vec::new(),
            player_sounds: Vec::new(),
            knot_checks: rustc_hash::FxHashMap::default(),
            knots: Vec::new(),
            door_watch: Vec::new(),
            trader_spawner: Default::default(),
            trader_leaders: Default::default(),
            trader_hurt_by: Default::default(),
            trader_spawning: true,
            monster_spawning: true,
            generation_spawning: true,
            tnt_explodes: true,
            nether_trips: true,
            refused_trips: Vec::new(),
            entity_drops: true,
            block_drops: true,
            spawner_blocks: true,
            world_spawn: None,
            villager_griefing: true,
            player_hurt_by: rustc_hash::FxHashMap::default(),
            player_mob_hurt_age: rustc_hash::FxHashMap::default(),
            player_hurt_mob: rustc_hash::FxHashMap::default(),
            cat_wake: rustc_hash::FxHashMap::default(),
            player_hurts: 0,
            max_entity_cramming: 24,
            pet_deaths: Vec::new(),
            deeds: Default::default(),
            effect_deaths: Vec::new(),
            gossip_timer: 5.0,
            rng: Rng::new(seed ^ 0x6d6f_6273),
            pvp: false,
            spawner_delays: Default::default(),
            spawner_waits: Vec::new(),
            spawn_timer: 0.0,
            spawn_ticks: 0,
            generation_populated: Default::default(),
            generation_seen: None,
            merge_timer: 0.0,
            next_uid: 1,
            last_orb_id: 0,
            departed: Vec::new(),
            nether_view: Vec::new(),
            player_spots: Vec::new(),
            bee_box_players: Vec::new(),
            section_stamps: Vec::new(),
            section_clock: 0,
            hurt_by: Vec::new(),
            sculk: Default::default(),
            rider_pick: None,
            interaction_cover: None,
            bastions_populated: Default::default(),
            bastion_timer: 0.0,
            structures_populated: Default::default(),
            structure_timer: 0.0,
            rendered: 0,
            seen_through: None,
            frozen: false,
            undrawn: None,
            mesh: model::EntityMesh::default(),
            still: None,
            still_burning: false,
            still_looks: Vec::new(),
            still_ticks: 0,
            casters: Vec::new(),
            poses: Vec::new(),
            headings: Vec::new(),
        }
    }

    /// Shared host, gamepad and CLI sheep action. `true`: shears, `false`: dye.
    pub fn use_on_sheep(&mut self, index: usize, item: crate::item::Item) -> Option<bool> {
        self.use_on_sheep_with(index, crate::inventory::Stack::new(item, 1))
    }

    /// [`Entities::use_on_sheep`] with the stack used: shears are the
    /// shearing table's `TOOL` (v1.8 Track 1).
    pub fn use_on_sheep_with(&mut self, index: usize, tool: crate::inventory::Stack) -> Option<bool> {
        let item = tool.item;
        let mob = self.mobs.get_mut(index)?;
        if mob.kind != MobKind::Sheep || !mob.alive() {
            return None;
        }
        // `Sheep.mobInteract`: shears first, then (v1.9 Track 7) Java 26.4's
        // `#sheep_wool_dyes` on an unsheared sheep, by the item's dye.
        let dye = item != crate::item::Item::SHEARS
            && crate::datapack::game_tags::item_or(crate::datapack::game_tags::ItemTag::SheepWoolDyes, item, || {
                item.dye_color().is_some()
            });
        if dye {
            let color = item.dye_color().filter(|&c| !mob.sheared && mob.wool_color != c)?;
            mob.wool_color = color;
            return Some(false);
        }
        if item != crate::item::Item::SHEARS || mob.sheared || mob.baby || mob.age < 0 {
            return None;
        }
        let color = mob.wool_color;
        let pos = mob.pos;
        // v1.8 Track 1: a pack's `shearing/sheep` rolls while the sheep is
        // still unsheared (`Sheep.shear`), each item dropped alone.
        if let Some(stacks) = self.pack_entity_table("minecraft:shearing/sheep", Some(index), pos, Some(tool)) {
            self.mobs[index].sheared = true;
            for stack in stacks {
                for _ in 0..stack.count {
                    self.scatter(crate::inventory::Stack { count: 1, ..stack }, pos);
                }
            }
            return Some(true);
        }
        self.mobs[index].sheared = true;
        let count = 1 + self.rng.next_int(3) as u8;
        self.scatter(crate::inventory::Stack::new(Block::wool(color), count), pos);
        Some(true)
    }

    pub fn count(&self, kind: MobKind) -> usize {
        self.mobs.iter().filter(|m| m.kind == kind && m.alive()).count()
    }

    /// v1.0 gap Track 8g: the mob `uid` as a death message names it
    /// (`Entity.getDisplayName`: its custom name, else its kind's Java
    /// name) with its main-hand item's custom name; None once it's gone.
    /// v1.0 final F8: the Ender Dragon ([`dragon::DRAGON_UID`]) as
    /// "Ender Dragon", alive while one is; a mob gone from the level since
    /// as it was ([`Entities::depart`]), no longer alive.
    pub fn attacker(&self, uid: u32) -> Option<crate::simulation::death_message::Attacker> {
        use crate::simulation::death_message::Attacker;
        if uid == dragon::DRAGON_UID {
            let fight = self.fight.as_ref().and_then(|f| f.dragon.as_ref()).is_some_and(|d| d.health > 0.0);
            let wild = self.wild_dragons.dragons.iter().any(|w| w.dragon.health > 0.0);
            return Some(Attacker { name: "Ender Dragon".into(), weapon: None, alive: fight || wild });
        }
        let Some(m) = self.mobs.iter().find(|m| m.uid == uid) else {
            return self.departed.iter().find(|(u, ..)| *u == uid).map(|(_, a, _)| a.clone());
        };
        Some(Self::attacker_of(m))
    }

    fn attacker_of(m: &Mob) -> crate::simulation::death_message::Attacker {
        crate::simulation::death_message::Attacker {
            name: m.shown_name(),
            weapon: m.equipment.main_hand().and_then(|s| s.name.as_str()).map(str::to_string),
            alive: m.alive(),
        }
    }

    /// v1.0 final F8: remembers `m`, leaving the level, for
    /// [`Entities::attacker`].
    pub(crate) fn depart(&mut self, m: &Mob) {
        let attacker = crate::simulation::death_message::Attacker { alive: false, ..Self::attacker_of(m) };
        self.remember_attacker(m.uid, attacker);
    }

    /// Commands can name an attacker in a different level. Reserve a
    /// local identity for its name and weapon, just as a mob leaving
    /// the level leaves those behind. Reusing the source uid could
    /// instead credit or anger an unrelated mob in this level.
    pub(crate) fn remote_attacker(&mut self, attacker: crate::simulation::death_message::Attacker) -> Option<u32> {
        let uid = self.next_uid.max(1);
        if uid >= mounts::MOB_VEHICLE {
            return None;
        }
        self.next_uid = uid + 1;
        self.remember_attacker(uid, attacker);
        Some(uid)
    }

    fn remember_attacker(&mut self, uid: u32, attacker: crate::simulation::death_message::Attacker) {
        if self.departed.len() >= DEPARTED_MAX {
            self.departed.remove(0);
        }
        self.departed.push((uid, attacker, DEPARTED_MEMORY));
    }

    /// v1.0 final F8: forgets departed mobs [`DEPARTED_MEMORY`] seconds on.
    pub(crate) fn age_departed(&mut self, dt: f32) {
        if !self.departed.is_empty() {
            self.departed.retain_mut(|(_, _, t)| {
                *t -= dt;
                *t > 0.0
            });
        }
    }

    /// R18: the inhabited time of the column holding `pos`, as of this
    /// update (`getCurrentDifficultyAt`; 0 where it isn't loaded).
    pub fn inhabited_time(&self, pos: DVec3) -> i64 {
        let c = glam::IVec2::new((pos.x.floor() as i32) >> 4, (pos.z.floor() as i32) >> 4);
        self.inhabited.get(&c).copied().unwrap_or(0)
    }

    /// R18: Java's `DifficultyInstance.getEffectiveDifficulty` at `pos`.
    pub fn local_difficulty_at(&self, pos: DVec3) -> f32 {
        self.difficulty.effective(self.clock_time, self.inhabited_time(pos), self.moon_brightness)
    }

    pub fn spawn(&mut self, kind: MobKind, pos: DVec3) {
        // The command-only giant keeps Entity.load's default Rotation.
        let yaw = if kind == MobKind::Giant { portal_travel::yaw_of_java(0.0) } else { self.rng.range(0.0, TAU) };
        self.spawn_facing(kind, pos, yaw);
    }

    fn spawn_facing(&mut self, kind: MobKind, pos: DVec3, yaw: f32) {
        let mut mob = Mob::new(kind, pos, yaw);
        mob.persistent = kind.has_animal_state() && kind != MobKind::TraderLlama
            || matches!(kind, MobKind::Tadpole | MobKind::CopperGolem | MobKind::Allay);
        if let Some(s) = &mut mob.mount {
            **s = mounts::State::new(kind, &mut self.rng);
            mob.health = s.max_health;
        }
        if matches!(kind, MobKind::Villager | MobKind::ZombieVillager | MobKind::WanderingTrader) {
            **mob.villager.as_mut().unwrap() =
                villager::Villager::new(self.next_villager_id, self.rng.next_int(u32::MAX) as u64);
            // `lastGossipDecayTime` starts at 0: the first check sets it.
            mob.villager.as_mut().unwrap().gossip.last_decay = 0;
            self.next_villager_id = self.next_villager_id.saturating_add(1);
        }
        if kind == MobKind::WanderingTrader {
            mob.villager.as_mut().unwrap().trader_stock(&mut self.rng);
        }
        if kind == MobKind::Sheep {
            let roll = self.rng.next_int(100);
            let rare = if roll >= 18 { self.rng.next_int(500) } else { 1 };
            mob.wool_color = crate::color::DyeColor::natural_sheep(roll, rare);
        }
        if kind.is_zombie() && self.rng.chance(0.05) {
            mob.baby = true;
            if kind == MobKind::ZombieVillager {
                mob.age = -24000;
            }
        }
        // Java's local difficulty at the spawn (R18: with its column's inhabited time).
        let special = crate::simulation::difficulty::special_multiplier(self.difficulty.effective(
            self.clock_time,
            self.inhabited_time(pos),
            self.moon_brightness,
        ));
        // `Mob.populateDefaultEquipmentSlots` (zombies, husks, zombie
        // villagers and bow skeletons, whose bow `Mob::new` gives), or the
        // drowned's override, which skips armor: above 0.9, 10 in 16 a
        // trident, else a fishing rod. Then `populateDefaultEquipmentEnchantments`.
        // v1.9 Track 4: the frostbite's override skips both too.
        if (kind.is_zombie() && !matches!(kind, MobKind::Drowned | MobKind::Frostbite)) || kind.is_bow_skeleton() {
            let armor = armor::roll_monster_armor(
                &mut self.rng,
                self.difficulty == crate::simulation::difficulty::Difficulty::Hard,
                special,
            );
            for (piece, worn) in crate::item::ArmorPiece::ALL.into_iter().zip(armor) {
                if let Some(kind) = worn {
                    mob.equipment.wear(piece, kind, crate::enchant::Enchants::NONE);
                }
            }
            // `Zombie.populateDefaultEquipmentSlots` (husks and zombie
            // villagers too): 5% on Hard, else 1%, an iron sword, iron
            // spear or iron shovel (1, 1 and 4 in 6).
            let hard = self.difficulty == crate::simulation::difficulty::Difficulty::Hard;
            if kind.is_zombie() && self.rng.next_f32() < if hard { 0.05 } else { 0.01 } {
                use crate::item::{Item, Tier, ToolKind};
                let item = match self.rng.next_int(6) {
                    0 => Item::tool(ToolKind::Sword, Tier::Iron),
                    1 => crate::weapons::spear(Tier::Iron),
                    _ => Item::tool(ToolKind::Shovel, Tier::Iron),
                };
                mob.equipment.set(equipment::Slot::MainHand, Some(crate::inventory::Stack::new(item, 1)));
            }
        }
        // v1.9 Track 4: `Frostbite.populateDefaultEquipmentSlots`.
        if kind == MobKind::Frostbite
            && let Some(item) = frostbite::roll_ice_ball(&mut self.rng)
        {
            mob.equipment.set(equipment::Slot::MainHand, Some(crate::inventory::Stack::new(item, 1)));
        }
        if kind == MobKind::Drowned && self.rng.next_f32() > 0.9 {
            let item =
                if self.rng.next_int(16) < 10 { crate::weapons::TRIDENT } else { crate::item::Item::FISHING_ROD };
            mob.equipment.set(equipment::Slot::MainHand, Some(crate::inventory::Stack::new(item, 1)));
        }
        if kind.is_zombie() || kind.is_bow_skeleton() {
            mob.equipment.enchant_spawned(&mut self.rng, special);
        }
        if kind == MobKind::SulfurCube {
            // `SulfurCube.setSpawnSize`: an adult is size 2.
            mob.set_sulfur_size(sulfur_cube::ADULT_SIZE);
        } else if kind.is_cube() {
            // `AbstractCubeMob.setSpawnSize`: sizes 1, 2 and 4 from nextInt(3),
            // and the smaller two grow one step with chance 0.5 x the local
            // difficulty's special multiplier.
            let mut exponent = self.rng.next_int(3);
            if exponent < 2 && self.rng.next_f32() < 0.5 * special {
                exponent += 1;
            }
            mob.set_size(1 << exponent);
        }
        nether::on_spawn(&mut mob, &mut self.rng);
        // v0.15 Track E: raid witches carry the raider state; natural
        // witches can't join raids (`Raider.finalizeSpawn`).
        if kind == MobKind::Witch && self.raids_event_spawn {
            mob.illager = Some(Box::default());
        }
        illager::finalize_spawn(&mut mob, special, &mut self.rng);
        // `PatrollingMonster.finalizeSpawn`: outside patrols, raids and
        // structures, one in 17 raiders that can lead becomes a captain. A
        // roll of its own keeps the shared random stream unchanged.
        if !self.raids_event_spawn && raid::can_lead(kind) {
            let mut roll = Rng::new(pos.x.to_bits().rotate_left(13) ^ pos.z.to_bits() ^ yaw.to_bits() as u64 ^ 0xCA97);
            raid::natural_captain(&mut mob, &mut roll);
        }
        aquatic::on_spawn(&mut mob, &mut self.rng);
        animals::on_spawn(&mut mob, &mut self.rng);
        // R11b: `Cow`, `Pig` and `Chicken.finalizeSpawn`'s
        // `pickRandomSoundVariant` (any of the kind's variants, classic
        // included), from a roll of its own so the shared stream is unchanged.
        let voices = animals::FarmVoice::of(kind);
        if !voices.is_empty()
            && let Some(a) = mob.animal.as_mut()
        {
            let mut roll = Rng::new(pos.x.to_bits().rotate_left(19) ^ pos.z.to_bits() ^ yaw.to_bits() as u64 ^ 0x50D);
            a.sound_variant = voices[roll.next_int(voices.len() as u32) as usize];
        }
        // v1.14 Track 5: `Zombie` and `AbstractSkeleton.finalizeSpawn` on
        // Halloween: a quarter of those with a bare head wear a carved
        // pumpkin, one in ten of them a jack o'lantern, which never drops.
        if self.halloween
            && (zombie::calls_reinforcements(kind) || kind.is_bow_skeleton() || kind == MobKind::WitherSkeleton)
            && mob.equipment.get(equipment::Slot::Head).is_none()
            && self.rng.next_f32() < 0.25
        {
            use crate::world::pumpkin_blocks::{CARVED, JACK_O_LANTERN};
            let pumpkin = if self.rng.next_f32() < 0.1 { JACK_O_LANTERN } else { CARVED };
            mob.equipment.set(equipment::Slot::Head, Some(crate::inventory::Stack::new(pumpkin, 1)));
            mob.equipment.set_drop_chance(equipment::Slot::Head, 0.0);
        }
        // `Mob.finalizeSpawn`'s follow-range bonus and the zombie family's
        // `handleAttributes`, drawn last so earlier rolls keep their order.
        zombie::finalize_spawn(&mut mob, special, true, &mut self.rng);
        // `Zombie` and `AbstractSkeleton.finalizeSpawn`: `CanPickUpLoot`
        // with chance 0.55 x the special multiplier (drawn last here).
        // A roll of its own, seeded by the spawn, so the shared random
        // stream (and every seeded spawn sequence) is unchanged.
        if kind.is_zombie() || kind.is_bow_skeleton() || kind == MobKind::WitherSkeleton {
            let mut roll = Rng::new(pos.x.to_bits().rotate_left(7) ^ pos.z.to_bits() ^ yaw.to_bits() as u64 ^ 0x55);
            mob.can_pick_up_loot = roll.next_f32() < mob_combat::CAN_PICK_UP_LOOT_CHANCE * special;
        }
        self.mobs.push(mob);
        if nautilus::is_nautilus(kind) {
            self.nautilus_on_spawn(false);
        }
    }

    /// Removes the mobs Java discards on Peaceful (`Mob.checkDespawn` with a
    /// `notInPeaceful` entity type); piglins stay.
    pub fn despawn_hostiles(&mut self) {
        self.mobs.retain(|mob| !mob.kind.despawns_in_peaceful());
    }

    /// Snapshot positions and advance entity simulation on Normal difficulty.
    /// Return events for the caller to apply world edits, damage, loot and sounds.
    /// Hurts and flings mobs caught in an explosion. Call
    /// it before the blast breaks any blocks: Java hurts entities first, so
    /// the walls about to go still shield them.
    pub fn explode<W: BlockSource + ?Sized>(&mut self, world: &W, center: DVec3, power: f32) {
        self.explode_by(world, center, power, (false, true), None);
    }

    /// [`Entities::explode`] with its source's rules: `credit_player` counts
    /// the mobs it kills as the player's (a ghast fireball punched back), and
    /// `breaks_blocks` is whether the blast breaks blocks (a mob's doesn't
    /// without `mob_griefing`), which decides whether dropped items are hurt
    /// and pushed (`ServerExplosion.shouldAffectBlocklikeEntities`). v1.0 gap
    /// Track 8f: `by` is behind the blast (`DamageSource.getEntity`: primed TNT's owner, a ghast for its
    /// fireball's), whom every mob it hurts takes as its attacker.
    pub fn explode_by<W: BlockSource + ?Sized>(
        &mut self,
        world: &W,
        center: DVec3,
        power: f32,
        flags: (bool, bool),
        by: Option<trident::Owner>,
    ) {
        let cause = crate::simulation::damage::Cause::EXPLOSION.by(by);
        self.explode_from(world, center, power, flags, cause, BlastOrigin::Ordinary);
    }

    /// [`Entities::explode_by`] with the direct source of the blast and
    /// the explicit damage source passed to ServerExplosion.hurtEntities.
    pub fn explode_from<W: BlockSource + ?Sized>(
        &mut self,
        world: &W,
        center: DVec3,
        power: f32,
        (credit_player, breaks_blocks): (bool, bool),
        cause: crate::simulation::damage::Cause,
        origin: BlastOrigin,
    ) {
        // DamageSource.getEntity supplies the source of item and vehicle
        // damage and a broken frame's block change, even for a TNT cart
        // whose Explosion.getIndirectSourceEntity is null.
        let source = match crate::simulation::death_message::attacker(cause) {
            Some(trident::Owner::Mob(uid)) => EventSource::mob(uid),
            Some(trident::Owner::Player(id)) => EventSource::player(id, false),
            None => EventSource::NONE,
        };
        // Java gathers the entities before hurting any, so drops from what
        // this blast breaks or kills are spared.
        self.blast_drops(world, center, power, breaks_blocks, source);
        self.blast_carts(world, center, power, cause, origin.indirect_source(cause), source);
        self.blast_decor(world, center, power, breaks_blocks, source);
        let by = cause.by;
        // A cart ignited by an ownerless arrow names the arrow, so its
        // damage type can be player_explosion even without a living attacker.
        let cart = origin.direct_cart();
        let striker = loot_context::Striker {
            attacker: by,
            direct: match (cart, by) {
                (Some(name), _) => Some(loot_context::Direct::Projectile(name, Some(loot_context::Shot::at(center)))),
                (None, Some(trident::Owner::Mob(_))) => Some(loot_context::Direct::Attacker),
                (None, Some(trident::Owner::Player(_))) => {
                    Some(loot_context::Direct::Projectile("tnt", Some(loot_context::Shot::at(center))))
                }
                (None, None) => None,
            },
            damage: if cart.is_some() {
                cause.kind.id()
            } else if by.is_some() {
                "player_explosion"
            } else {
                "explosion"
            },
            weapon: None,
        };
        if let Some(fight) = &mut self.fight {
            fight.explode(world, center, power);
        }
        self.wild_dragons.explode(world, center, power);
        self.crystals.explode(center, power);
        // v0.16 Track C: a charged creeper's blast knocks one head off.
        let charged = self
            .charged_blasts
            .iter()
            .position(|c| c.distance_squared(center) < 1e-6)
            .map(|i| self.charged_blasts.swap_remove(i))
            .is_some();
        let mut killed = Vec::new();
        let mut hurt = Vec::new();
        for (i, m) in self.mobs.iter_mut().enumerate() {
            if m.ignores_explosion() || m.pos.distance(center) > f64::from(power) * 2.0 {
                continue;
            }
            let (min, max) = m.aabb();
            let exposure = crate::world::explosion::seen_percent(world, center, min, max);
            let Some((damage, knockback)) = explosion_damage(power, m.pos.distance(center), exposure) else {
                continue;
            };
            let eye = m.look_eye();
            let push = (eye - center).normalize_or_zero() * knockback;
            // `SulfurCube.hurtServer` primes a short fuse even when the
            // block makes the cube immune to the damage.
            if m.prime_sulfur_cube(true, self.tnt_explodes, &mut self.rng) && !m.silent() {
                self.pending_sounds.push(EntityEvent::Sound { sound: MobSound::Fuse, pos: m.pos });
            }
            if !m.immune_to_blast_damage() {
                if credit_player {
                    m.player_hit();
                }
                // R13b: the player behind the blast (`DamageSource.getEntity`).
                if let Some(trident::Owner::Player(p)) = by {
                    m.hit_player = Some(p);
                }
                m.striker = Some(striker);
                m.expect_hit(striker.damage, by);
            }
            let before = m.health;
            let dead = m.blast_from(damage, push, cart.map(|cart| (cause, cart)), &mut self.rng);
            if dead {
                killed.push((i, m.kind, m.pos, m.burning, m.player_hit_left > 0.0));
            }
            if dead || m.health < before {
                hurt.push((i, dead));
            }
        }
        if let Some(by) = by {
            for (i, dead) in hurt {
                self.blamed_for_blast(i, by, dead);
            }
        }
        self.particles.push(crate::particles::explosion(center, power >= 2.0 && breaks_blocks));
        let mut headless = charged && self.mob_loot;
        let pack = crate::datapack::game_loot::lookup("minecraft:charged_creeper/root");
        for &(i, kind, pos, ..) in &killed {
            if !headless {
                break;
            }
            // v1.8 Track 1: a pack's `charged_creeper/root`, rolled for each
            // mob killed (`Creeper.killedEntity`: the mob's `ENTITY`
            // context, no player kill) until one drops something.
            if let Some(over) = &pack {
                let death = self.death_context(Some(i), kind, pos, false, 0);
                let stacks = self.roll_death(over, &death, pos);
                headless = stacks.is_empty();
                for stack in stacks {
                    self.items.push(ItemEntity::new(stack, pos, DVec3::ZERO, item::PICKUP_DELAY, &mut self.rng));
                }
            } else if let Some(head) = crate::world::skulls::Kind::of_mob(kind) {
                let stack = crate::inventory::Stack::new(crate::world::skulls::item(head), 1);
                self.items.push(ItemEntity::new(stack, pos, DVec3::ZERO, item::PICKUP_DELAY, &mut self.rng));
                headless = false;
            }
        }
        // `LivingEntity.dropAllDeathLoot` whoever was behind it: only the
        // experience and the player pools need a player's recent hit.
        for (_, kind, pos, burning, player_kill) in killed {
            self.drop_loot_with_fire(kind, pos, 0, burning, player_kill);
        }
    }

    /// `ServerExplosion.hurtEntities` for dropped items and experience
    /// orbs: each takes the blast's damage from its 5 health and is pushed
    /// away from `center`. Items ignore blasts that break no blocks
    /// (`ItemEntity.ignoreExplosion`); orbs never do.
    fn blast_drops<W: BlockSource + ?Sized>(
        &mut self,
        world: &W,
        center: DVec3,
        power: f32,
        items: bool,
        source: EventSource,
    ) {
        let reach = f64::from(power) * 2.0;
        let hit = |pos: DVec3, (min, max): (DVec3, DVec3), eye: f64| {
            if pos.distance(center) > reach {
                return None;
            }
            let exposure = crate::world::explosion::seen_percent(world, center, min, max);
            let (damage, knockback) = explosion_damage(power, pos.distance(center), exposure)?;
            let push = (pos + DVec3::Y * eye - center).normalize_or_zero() * knockback;
            Some((damage, push * crate::knockback::TICK_RATE))
        };
        if items {
            let sculk = &mut self.sculk;
            let mut destroyed = Vec::new();
            self.items.retain_mut(|item| match hit(item.pos, item.aabb(), item::ItemEntity::EYE) {
                // v0.16 Track C: the Nether star's `damage_resistant`
                // (v1.14 Track 6: or the stack's own) spares it the damage,
                // not the push.
                Some((_, push))
                    if item.map_data.has(flags::Flag::Invulnerable)
                        || !item.stack.hurt_by(crate::simulation::damage::DamageType::Explosion) =>
                {
                    item.vel += push;
                    true
                }
                Some((damage, push)) => {
                    item.vel += push;
                    // v1.0 Track 9: `ItemEntity.hurtServer` posts `entity_damage`.
                    sculk.post(item.pos, crate::world::vibration::GameEvent::EntityDamage, source, None);
                    let alive = item.hurt(damage);
                    if !alive {
                        destroyed.push(*item);
                    }
                    alive
                }
                None => true,
            });
            for item in destroyed {
                self.spill_destroyed(&item);
            }
        }
        self.orbs.retain_mut(|orb| match hit(orb.pos, orb.aabb(), orb::XpOrb::EYE) {
            Some((damage, push)) => {
                orb.vel += push;
                orb.hurt(damage)
            }
            None => true,
        });
    }

    /// `entities/creeper.json`'s second pool: a creeper killed by a member
    /// of `#skeletons` (its arrow's shooter, or its own hit) drops one of
    /// the twelve `#creeper_drop_music_discs`, each equally likely.
    pub(super) fn creeper_disc(&mut self, kind: MobKind, pos: DVec3, attacker: u32) {
        use crate::world::jukebox;
        // v1.7 Track 2: a pack's `entities/creeper` table rolls its own.
        if kind != MobKind::Creeper
            || !self.mob_loot
            || crate::datapack::game_loot::lookup(&crate::datapack::game_loot::mob_table(kind)).is_some()
            || !self.mobs.iter().any(|m| m.uid == attacker && jukebox::is_skeleton(m.kind))
        {
            return;
        }
        let name = jukebox::CREEPER_DISCS[self.rng.next_int(jukebox::CREEPER_DISCS.len() as u32) as usize];
        if let Some(disc) = jukebox::disc_named(&format!("music_disc_{name}")) {
            self.scatter(crate::inventory::Stack::new(disc, 1), pos);
        }
    }

    /// v1.7 Track 2: a data pack's table for a mob of `kind` dying at
    /// `pos`, rolled as `LivingEntity.dropFromLootTable` rolls it
    /// (`LootContextParamSets.ENTITY`: the mob, its position, the damage,
    /// the killer and the last player to hurt it, with the killer's
    /// weapon's Looting), or `None` when the built-in drops stand. A baby
    /// that `shouldDropLoot` refuses rolls nothing.
    fn pack_mob_loot(
        &mut self,
        kind: MobKind,
        pos: DVec3,
        looting: u8,
        burning: bool,
        player_kill: bool,
        baby: bool,
    ) -> Option<Vec<crate::inventory::Stack>> {
        use crate::datapack::game_loot as pack;
        // v1.13 Track 3: a custom mob's own table. As for a mob summoned
        // with a `DeathLootTable`, one nothing defines drops nothing; one of
        // the game's own drops what that kind does (below).
        let own = self.custom_loot_table(kind, pos);
        let over = match own {
            Some(id) => match pack::lookup(id) {
                None if custom::drops_of(id).is_some() => return None,
                None => return Some(Vec::new()),
                Some(over) => over,
            },
            None if !pack::any_under("entities") => return None,
            None => pack::lookup(&pack::mob_table(kind))?,
        };
        if baby && nether::babies_drop_nothing(kind) {
            return Some(Vec::new());
        }
        // v1.8 Track 1: the whole context: the mob, the killing damage's
        // type and entities (a mob, a projectile's shooter, a player) with
        // their equipment and effects, the player who last hurt it.
        let i = self.dead_mob_at(kind, pos);
        let mut death = self.death_context(i, kind, pos, player_kill, looting);
        death.this.flags.on_fire |= burning;
        death.this.flags.baby |= baby;
        Some(self.roll_death(&over, &death, pos))
    }

    /// v1.7 Track 2: a data pack's gameplay table (`gameplay/…`,
    /// `brush/…`) in place of the built-in roll, with the mob at `this` as
    /// the context's entity at `origin` (`LootContextParamSets.GIFT`,
    /// `PIGLIN_BARTER`), or `None` when the built-in table stands.
    pub(crate) fn pack_gift(
        &mut self,
        id: &str,
        this: Option<usize>,
        origin: DVec3,
    ) -> Option<Vec<crate::inventory::Stack>> {
        // v1.8 Track 1: the mob's whole view, and the table's random
        // sequence from the world's while the entities hold them.
        self.pack_entity_table(id, this, origin, None)
    }

    /// Drops the loot and experience of a mob of `kind` the player killed
    /// at `pos`.
    pub fn drop_loot(&mut self, kind: MobKind, pos: DVec3) {
        self.drop_loot_with(kind, pos, 0);
    }

    /// [`Entities::drop_loot`] for a kill with a looting weapon: each drop
    /// gains up to `looting` more.
    pub fn drop_loot_with(&mut self, kind: MobKind, pos: DVec3, looting: u8) {
        self.drop_loot_with_fire(kind, pos, looting, false, true);
    }

    /// [`Entities::drop_loot_with`] for any death: `player_kill` is Java's
    /// `lastHurtByPlayerMemoryTime > 0` (false for a death to another mob
    /// or the environment with no player hit in the last five seconds).
    pub fn drop_loot_killed(&mut self, kind: MobKind, pos: DVec3, looting: u8, player_kill: bool) {
        self.drop_loot_with_fire(kind, pos, looting, false, player_kill);
    }

    fn drop_loot_with_fire(&mut self, kind: MobKind, pos: DVec3, looting: u8, burning: bool, player_kill: bool) {
        self.allay_equipment_drops(kind, pos);
        self.copper_equipment_drops(kind, pos);
        // `CatalystListener.handleGameEvent` hears the death before the loot
        // drops: a catalyst within 8 blocks takes the experience (none when
        // nothing would drop) and blooms.
        let catalyst = self.sculk.catalyst_near(pos);
        if !self.mob_loot {
            if catalyst {
                self.sculk.deaths.push((pos, 0));
            }
            return;
        }
        let size = self
            .mobs
            .iter()
            .find(|m| m.kind == kind && !m.alive() && m.pos.distance_squared(pos) < 0.01)
            .map_or((1, false), |m| (m.size, m.baby));
        let (size, baby) = size;
        if baby && (kind.is_breedable() || kind == MobKind::PolarBear) && kind != MobKind::Hoglin {
            if catalyst {
                self.sculk.deaths.push((pos, 0));
            }
            return;
        }
        if !player_kill && catalyst {
            self.sculk.deaths.push((pos, 0));
        }
        // v1.7 Track 2: a data pack's `entities/<id>` table replaces every
        // drop below that the built-in table gives (Java's
        // `dropFromLootTable`, before the custom and equipment drops).
        let pack = self.pack_mob_loot(kind, pos, looting, burning, player_kill, baby);
        if let Some(stacks) = &pack {
            for &stack in stacks {
                self.scatter(stack, pos);
            }
        }
        // v0.15 Track E: `entities/pillager`'s captain pool, read while the
        // banner is still on the head (Java's loot table precedes the
        // equipment drops).
        let captain = pack.is_none()
            && self
                .mobs
                .iter()
                .find(|m| m.kind == kind && !m.alive() && m.pos.distance_squared(pos) < 0.01)
                .is_some_and(raid::is_captain);
        if captain && let Some(bottle) = raid::captain_loot(kind, &mut self.rng) {
            self.scatter(bottle, pos);
        }
        // v0.16 Track C: `WitherBoss.dropCustomDeathLoot`, kill or not.
        if kind == MobKind::Wither {
            self.wither_star(pos);
        }
        // `LivingEntity.dropAllDeathLoot`: equipment drops before the experience.
        self.equipment_drops(kind, pos, looting, player_kill);
        self.mob_equipment_drops(kind, pos, looting, player_kill);
        // v1.0 second gap round R12d: `Enderman.dropCustomDeathLoot`: the
        // carried block's drops as a Silk Touch diamond axe breaks it
        // (`enderman_loot_drop`): the block itself.
        if kind == MobKind::Enderman
            && let Some(block) = self
                .mobs
                .iter_mut()
                .find(|m| m.kind == kind && !m.alive() && m.pos.distance_squared(pos) < 0.01)
                .and_then(|m| m.carried_block.take())
        {
            let item = crate::mining::silk_drop(block).unwrap_or_else(|| crate::item::Item::from_block(block));
            self.scatter(crate::inventory::Stack::new(item, 1), pos);
        }
        if player_kill {
            let xp = if kind == MobKind::SulfurCube {
                // `SulfurCube.getBaseExperienceReward`: babies give none.
                if baby { 0 } else { 1 + self.rng.next_int(2) }
            } else if kind.is_cube() {
                size as u32
            } else if let Some(xp) = nether::xp(kind, baby) {
                xp
            } else if kind == MobKind::Chicken
                && !baby
                && self.mobs.iter().any(|m| m.chicken_jockey() && !m.alive() && m.pos.distance_squared(pos) < 0.01)
            {
                jockeys::CHICKEN_JOCKEY_XP
            } else {
                // Java gives baby zombies 2.5 times the base experience.
                let base = if baby { 12 } else { kind.xp(&mut self.rng) };
                // `Mob.getBaseExperienceReward`: 1–3 more per slot still filled.
                let bonus = if base > 0 && kind.is_hostile() {
                    let i = self
                        .mobs
                        .iter()
                        .position(|m| m.kind == kind && !m.alive() && m.pos.distance_squared(pos) < 0.01);
                    i.map_or(0, |i| self.mobs[i].equipment.experience_bonus(&mut self.rng))
                } else {
                    0
                };
                base + bonus
            };
            if catalyst {
                // `CatalystListener.tryAwardItSpreadsAdvancement`.
                let dead = |m: &&Mob| m.kind == kind && !m.alive() && m.pos.distance_squared(pos) < 0.01;
                let by = self.mobs.iter().find(dead).and_then(|m| m.killed_by());
                if let Some((player, _)) = by.filter(|_| xp > 0) {
                    self.reports.to(player, Trigger::KillMobNearSculkCatalyst.fact());
                }
                self.sculk.deaths.push((pos, xp));
            } else {
                self.spawn_xp(pos, xp);
            }
        }
        if pack.is_some() || (baby && nether::babies_drop_nothing(kind)) {
            return;
        }
        // v1.13 Track 3: a custom mob whose table is another kind's.
        let kind = self.custom_loot_table(kind, pos).and_then(custom::drops_of).unwrap_or(kind);
        // Large slimes only split. Tiny magma cubes drop nothing; sizes 2 and 4 drop cream.
        if (kind == MobKind::Slime && size > 1) || (kind == MobKind::MagmaCube && size == 1) {
            return;
        }
        let sheep = (kind == MobKind::Sheep).then(|| {
            self.mobs
                .iter()
                .find(|m| m.kind == kind && m.pos == pos && !m.alive())
                .map_or((crate::color::DyeColor::White, false), |m| (m.wool_color, m.sheared))
        });
        if player_kill && let Some(potion) = kind.arrow_potion() {
            let base = self.rng.next_int(2);
            let extra = (f32::from(looting) * self.rng.next_f32()).round() as u32;
            if base + extra > 0 {
                self.scatter(crate::inventory::Stack::tipped_arrow(potion, 1), pos);
            }
        }
        let mut drops = kind.drops(&mut self.rng, looting);
        illager::loot(kind, player_kill, looting, &mut self.rng, &mut drops);
        // v0.15 Track D: `entities/elder_guardian`'s last pool, empty
        // (weight 4) or the tide armor trim template (weight 1).
        if kind == MobKind::ElderGuardian && self.rng.next_int(5) == 4 {
            drops.push((crate::content::trim::template(crate::inventory::components::TrimPattern::Tide), 1));
        }
        // `entities/breeze`: killed by a player, 1-2 rods.
        if kind == MobKind::Breeze && player_kill {
            // `enchanted_count_increase`: round(level * uniform(1, 2)).
            let mut n = 1 + self.rng.next_int(2);
            if looting > 0 {
                n += (f32::from(looting) * (1.0 + self.rng.next_f32())).round() as u32;
            }
            drops.push((crate::world::trial::BREEZE_ROD, n.min(64) as u8));
        }
        // v0.16 Track A: `entities/shulker`: a shell with chance 0.5, or
        // 0.5625 + 0.0625 per Looting level above I.
        if kind == MobKind::Shulker {
            let chance = if looting == 0 { 0.5 } else { 0.5625 + 0.0625 * f32::from(looting - 1) };
            if self.rng.next_f32() < chance {
                drops.push((crate::content::chorus::SHULKER_SHELL, 1));
            }
        }
        // `entities/nautilus`: `random_chance_with_enchanted_bonus`, 0.05
        // unenchanted, 0.06 + 0.01 per Looting level above I.
        if kind == MobKind::Nautilus && player_kill {
            let chance = if looting == 0 { 0.05 } else { 0.06 + 0.01 * f32::from(looting - 1) };
            if self.rng.next_f32() < chance {
                drops.push((crate::item::Item::NAUTILUS_SHELL, 1));
            }
        }
        if kind == MobKind::Rabbit && player_kill && self.rng.chance(0.1 + looting as f32 * 0.03) {
            drops.push((crate::item::Item::RABBIT_FOOT, 1));
        }
        if player_kill
            && matches!(kind, MobKind::Guardian | MobKind::ElderGuardian)
            && self.rng.chance(0.025 + 0.01 * looting as f32)
        {
            let roll = self.rng.next_int(100);
            drops.push((
                if roll < 60 {
                    crate::item::Item::COD
                } else if roll < 85 {
                    crate::item::Item::SALMON
                } else if roll < 87 {
                    crate::item::Item::TROPICAL_FISH
                } else {
                    crate::item::Item::PUFFERFISH
                },
                1,
            ));
        }
        for (item, count) in drops {
            if !player_kill
                && (matches!(kind, MobKind::Zombie | MobKind::Husk | MobKind::ZombieVillager)
                    && matches!(
                        item,
                        crate::item::Item::IRON_INGOT | crate::item::Item::CARROT | crate::item::Item::POTATO
                    )
                    || kind == MobKind::Drowned && item == crate::item::Item::COPPER_INGOT
                    // `entities/zombie_nautilus` is `killed_by_player`.
                    || kind == MobKind::ZombieNautilus)
            {
                continue;
            }
            let item = if let Some((color, sheared)) = sheep {
                if item == crate::item::Item::from(Block::WOOL) {
                    if sheared {
                        continue;
                    }
                    crate::item::Item::from(Block::wool(color))
                } else {
                    item
                }
            } else {
                item
            };
            if !player_kill && item == crate::item::Item::from(crate::world::overworld_blocks::WET_SPONGE) {
                continue;
            }
            if !player_kill
                && matches!(
                    item,
                    // v0.16 Track G: `entities/ghast`'s tear has no
                    // `killed_by_player` condition (its music disc does).
                    crate::item::Item::SPIDER_EYE
                        | crate::item::Item::BLAZE_ROD
                        | crate::item::Item::WITHER_SKULL
                        | crate::item::Item::PHANTOM_MEMBRANE
                )
            {
                continue;
            }
            let item = if burning {
                match item {
                    crate::item::Item::RAW_PORKCHOP => crate::item::Item::COOKED_PORKCHOP,
                    crate::item::Item::RAW_BEEF => crate::item::Item::STEAK,
                    crate::item::Item::RAW_MUTTON => crate::item::Item::COOKED_MUTTON,
                    crate::item::Item::RAW_RABBIT => crate::item::Item::COOKED_RABBIT,
                    crate::item::Item::RAW_CHICKEN => crate::item::Item::COOKED_CHICKEN,
                    crate::item::Item::COD => crate::item::Item::COOKED_COD,
                    crate::item::Item::SALMON => crate::item::Item::COOKED_SALMON,
                    crate::item::Item::POTATO => crate::item::Item::BAKED_POTATO,
                    i => i,
                }
            } else {
                item
            };
            let vel = DVec3::new(self.rng.range(-1.5, 1.5) as f64, 4.0, self.rng.range(-1.5, 1.5) as f64);
            let stack = crate::inventory::Stack::new(item, count);
            self.items.push(ItemEntity::new(stack, pos + DVec3::Y * 0.5, vel, item::PICKUP_DELAY, &mut self.rng));
        }
    }

    /// v1.0 gap track 6: `Item.onDestroyed` for an item entity that burnt or
    /// was blown up: a bundle's contents (and since track 6b a shulker box's,
    /// `BlockItem.onDestroyed`) come out where it was
    /// (`ItemUtils.onContainerDestroyed`), each as a fresh item entity with
    /// `ItemEntity`'s own random start, 0.2 up and up to 0.1 sideways a tick,
    /// and no pickup delay.
    pub(crate) fn spill_destroyed(&mut self, item: &item::ItemEntity) {
        for stack in crate::content::bundle::destroyed_contents(&item.stack) {
            let mut side = || f64::from(self.rng.next_f32()) * 0.2 - 0.1;
            let vel = DVec3::new(side(), 0.2, side()) * 20.0;
            self.items.push(item::ItemEntity::new(stack, item.pos, vel, 0.0, &mut self.rng));
        }
    }

    /// v1.8 Track 1: `Block.popResourceFromFace`: a stack popping out of
    /// the `face` (a unit normal) of the block at `cell`, just outside it,
    /// moving out of that face. The caller checks `block_drops`.
    pub fn pop_from_face(&mut self, stack: crate::inventory::Stack, cell: IVec3, face: IVec3) {
        // `EntityTypes.ITEM`: 0.25 wide and high.
        let half = 0.125;
        let mut along = |step: i32, spread: f32| {
            if step == 0 { f64::from(self.rng.range(-spread, spread)) } else { f64::from(step) * (0.5 + half) }
        };
        let x = f64::from(cell.x) + 0.5 + along(face.x, 0.25);
        let y = f64::from(cell.y) + 0.5 + along(face.y, 0.25) - half;
        let z = f64::from(cell.z) + 0.5 + along(face.z, 0.25);
        let dx = if face.x == 0 { f64::from(self.rng.range(-0.1, 0.1)) } else { f64::from(face.x) * 0.1 };
        let dy = if face.y == 0 { f64::from(self.rng.range(0.0, 0.1)) } else { f64::from(face.y) * 0.1 + 0.1 };
        let dz = if face.z == 0 { f64::from(self.rng.range(-0.1, 0.1)) } else { f64::from(face.z) * 0.1 };
        // Ticks to seconds; `setDefaultPickUpDelay`.
        let vel = DVec3::new(dx, dy, dz) * 20.0;
        self.items.push(ItemEntity::new(stack, DVec3::new(x, y, z), vel, item::PICKUP_DELAY, &mut self.rng));
    }

    /// Drops a stack that popped out of the block at `cell` (mined, spilled
    /// from a container, blown up).
    pub fn drop_from_block(&mut self, stack: crate::inventory::Stack, cell: IVec3) {
        self.items.push(item::block_drop(stack, cell, &mut self.rng));
    }

    /// v1.9 Track 6: `new ItemEntity(level, x, y, z, stack)` at `pos` with
    /// that constructor's random motion (up to 0.1 either way across, 0.2
    /// up, per tick) and `setDefaultPickUpDelay` (a jukebox's record).
    pub fn pop_item_at(&mut self, stack: crate::inventory::Stack, pos: DVec3) {
        let mut side = || f64::from(self.rng.range(-0.1, 0.1));
        let vel = DVec3::new(side(), 0.2, side()) * 20.0;
        self.items.push(ItemEntity::new(stack, pos, vel, item::PICKUP_DELAY, &mut self.rng));
    }

    /// Item entities a player standing at `player` touches go into
    /// `inventory`; what doesn't fit stays on the ground. Returns the
    /// stacks of which anything was taken, as they were. Items with an
    /// [owner](item::ItemEntity::owner) stay for that player: pass a session
    /// to take UUID-owned items. A bare player number can claim numeric
    /// rewards but cannot identify the owner of an explicit UUID.
    pub fn pick_up_items_by(
        &mut self,
        by: impl Into<item::Picker>,
        player: DVec3,
        inventory: &mut crate::inventory::Inventory,
    ) -> Vec<crate::inventory::Stack> {
        let by = by.into();
        let mut picked = Vec::new();
        let (mods, level) = (&self.mods, self.dimension);
        self.items.retain_mut(|item| {
            if item.pickup_delay > 0.0 || !item.touches_player(player) || !item.allows_pickup(by) {
                return true;
            }
            let left = inventory.add_stack(item.stack);
            if left < item.stack.count {
                picked.push(item.stack);
                Self::tell_pickup(mods, level, by.id, item, item.stack.count - left);
            }
            item.stack.count = left;
            left > 0
        });
        picked
    }

    /// Throws a stack from `eye` along `dir` (the player dropping items).
    pub fn throw(&mut self, stack: crate::inventory::Stack, eye: DVec3, dir: DVec3) {
        let spread = DVec3::new(self.rng.range(-0.3, 0.3) as f64, 0.0, self.rng.range(-0.3, 0.3) as f64);
        let vel = dir * 6.0 + DVec3::Y * 2.0 + spread;
        let pos = eye - DVec3::Y * 0.3;
        self.items.push(ItemEntity::new(stack, pos, vel, item::THROWN_PICKUP_DELAY, &mut self.rng));
    }

    /// [`Entities::throw`] of an item the player `by` dropped themselves
    /// (`ServerPlayer.drop` with `thrownFromHand`).
    pub fn throw_by(&mut self, by: PlayerId, stack: crate::inventory::Stack, eye: DVec3, dir: DVec3) {
        self.throw(stack, eye, dir);
        if let Some(item) = self.items.last_mut() {
            item.thrower = Some(trident::Owner::Player(by));
        }
    }

    /// Report allay gifts for `THROWN_ITEM_PICKED_UP_BY_PLAYER` before
    /// the player at `feet` takes them.
    pub fn report_pickups(
        &mut self,
        by: impl Into<item::Picker>,
        feet: DVec3,
        inventory: &crate::inventory::Inventory,
    ) {
        let by = by.into();
        for i in &self.items {
            let Some(trident::Owner::Mob(uid)) = i.thrower else { continue };
            if i.pickup_delay > 0.0
                || !i.touches_player(feet)
                || !i.allows_pickup(by)
                || inventory.clone().add_stack(i.stack) == i.stack.count
            {
                continue;
            }
            if let Some(m) = self.mobs.iter().find(|m| m.uid == uid) {
                let mut fact = Trigger::ThrownItemPickedUpByPlayer.entity(m.subject());
                fact.item = Some(i.stack);
                self.reports.to(by.id, fact);
            }
        }
    }

    /// Java 26.3 `DefaultDispenseItemBehavior.spawnItem` for a dispenser or dropper at
    /// `block` facing `step`: an item 0.7 blocks out (dropped 0.125/0.15625 lower), pushed
    /// at 0.2-0.3 blocks per tick along the facing with `triangle` noise of
    /// `0.0172275 * 6` on every axis, and Java's ordinary 10-tick pickup delay.
    pub fn dispense_item(&mut self, stack: crate::inventory::Stack, block: IVec3, step: IVec3) {
        let d = step.as_dvec3();
        let pos = block.as_dvec3() + DVec3::splat(0.5) + d * 0.7 - DVec3::Y * if step.y != 0 { 0.125 } else { 0.15625 };
        const NOISE: f64 = 0.0172275 * 6.0;
        let g = self.rng.next_f32() as f64 * 0.1 + 0.2;
        let vel = DVec3::new(
            self.rng.triangle(d.x * g, NOISE),
            self.rng.triangle(0.2, NOISE),
            self.rng.triangle(d.z * g, NOISE),
        ) * 20.0;
        self.items.push(ItemEntity::new(stack, pos, vel, 0.5, &mut self.rng));
    }

    /// Java 26.3 `ProjectileDispenseBehavior` for an arrow: spawned at the block centre
    /// plus 0.7 along the facing and 0.1 up, flying at power 1.1 blocks per tick along the
    /// facing perturbed by `triangle` noise of `0.0172275 * 6` per axis (no upward bias).
    pub fn dispense_arrow(&mut self, block: IVec3, step: IVec3) {
        self.dispense_arrow_stack(crate::inventory::Stack::new(crate::item::Item::ARROW, 1), block, step);
    }

    /// v0.15 Track D: `ProjectileDispenseBehavior` for any arrow item: a
    /// spectral arrow keeps its glow and a tipped arrow its potion
    /// (`ArrowItem.asProjectile`).
    pub fn dispense_arrow_stack(&mut self, stack: crate::inventory::Stack, block: IVec3, step: IVec3) {
        let heading = self.dispense_heading(step, 6.0);
        let pos = block.as_dvec3() + DVec3::splat(0.5) + step.as_dvec3() * 0.7 + DVec3::Y * 0.1;
        let mut arrow = Arrow::dispensed(pos, heading * 1.1 * 20.0);
        arrow.spectral = stack.item == crate::item::Item::SPECTRAL_ARROW;
        arrow.tipped = stack.item == crate::item::Item::TIPPED_ARROW;
        arrow.potion = stack.arrow_potion();
        arrow.with_own(&stack);
        self.arrows.push(arrow);
        // `Projectile.tick`'s first tick; a dispenser is no owner.
        self.sculk.shot(pos, crate::world::vibration::EventSource::NONE);
    }

    /// Java 26.3 `FireChargeItem.asProjectile`: a small fireball one block out whose
    /// heading is the facing plus `triangle(0.11485)` noise, then normalized.
    pub fn dispense_fire_charge(&mut self, block: IVec3, step: IVec3) {
        let heading = self.dispense_heading(step, 6.6666665);
        let pos = block.as_dvec3() + DVec3::splat(0.5) + step.as_dvec3();
        self.fireballs.push(fireball::Fireball::new(pos, heading));
        self.sculk.shot(pos, crate::world::vibration::EventSource::NONE);
    }

    fn dispense_heading(&mut self, step: IVec3, uncertainty: f64) -> DVec3 {
        let noise = 0.0172275 * uncertainty;
        let d = step.as_dvec3();
        DVec3::new(self.rng.triangle(d.x, noise), self.rng.triangle(d.y, noise), self.rng.triangle(d.z, noise))
    }

    /// v1.7 Track 1: an advancement reward that didn't fit the player's
    /// inventory. v1.8 Track 1: as `AdvancementRewards.grant` drops it,
    /// `ServerPlayer.drop(stack, false)` (`createItemStackToDrop` with
    /// neither `randomly` nor a thrower): from `eye` less 0.3, at 0.3 a tick
    /// along the look `dir` and 0.1 up, with a little random spread; then
    /// `setNoPickUpDelay` and `setTarget(player)`, so only `owner` may pick
    /// it up.
    pub fn drop_reward(&mut self, stack: crate::inventory::Stack, eye: DVec3, dir: DVec3, owner: PlayerId) {
        let turn = self.rng.next_f32() * TAU;
        let pow = 0.02 * self.rng.next_f32();
        let rise = (self.rng.next_f32() - self.rng.next_f32()) * 0.1;
        let tick = DVec3::new(
            dir.x * 0.3 + f64::from(turn.cos() * pow),
            dir.y * 0.3 + 0.1 + f64::from(rise),
            dir.z * 0.3 + f64::from(turn.sin() * pow),
        );
        let mut item = ItemEntity::new(stack, eye - DVec3::Y * 0.3, tick * 20.0, 0.0, &mut self.rng);
        item.owner = Some(owner);
        self.items.push(item);
    }

    /// Scatters a stack around `pos` in a random direction (a dying
    /// player's inventory).
    pub fn scatter(&mut self, stack: crate::inventory::Stack, pos: DVec3) {
        let a = self.rng.range(0.0, TAU);
        let speed = self.rng.range(0.5, 3.0) as f64;
        let vel = DVec3::new(a.cos() as f64 * speed, 4.0, a.sin() as f64 * speed);
        self.items.push(ItemEntity::new(stack, pos + DVec3::Y, vel, item::THROWN_PICKUP_DELAY, &mut self.rng));
    }

    /// Experience orbs worth `points` in all, split into Java's orb sizes,
    /// popping out at `pos` (`ExperienceOrb.award`).
    pub fn spawn_xp(&mut self, pos: DVec3, points: u32) {
        self.spawn_xp_toward(pos, DVec3::ZERO, points);
    }

    /// `ExperienceOrb.awardWithDirection`: orbs worth `points` in all, each
    /// popping out on the side of `toward`. v1.0 R15b (AUT-04a): each
    /// share first tries `tryMergeToExisting`, joining an orb in the block
    /// around `pos` whose id matches the random's `nextInt(40)`.
    pub fn spawn_xp_toward(&mut self, pos: DVec3, toward: DVec3, points: u32) {
        for value in crate::simulation::experience::orb_values(points) {
            let id = self.rng.next_int(orb::MERGE_ID_MODULUS);
            if orb::try_merge_to_existing(&mut self.orbs, pos, value, id) {
                continue;
            }
            let mut orb = XpOrb::toward(value, pos, toward, &mut self.rng);
            orb.id = self.fresh_orb_id();
            self.orbs.push(orb);
        }
    }

    /// v1.0 R15b: a new orb's entity id. Java's ids count every entity the
    /// session creates; orbs count among themselves here, which keeps the
    /// one-in-40 chance `canMerge` gives two orbs.
    pub(crate) fn fresh_orb_id(&mut self) -> u32 {
        self.last_orb_id = self.last_orb_id.wrapping_add(1).max(1);
        self.last_orb_id
    }

    /// Block experience after applying the mining tool's enchantments.
    pub fn drop_mined_xp(&mut self, block: Block, cell: IVec3, tool: crate::enchant::Enchants) {
        let xp = crate::mining::mined_xp(block, tool, &mut self.rng);
        self.spawn_xp(cell.as_dvec3() + DVec3::new(0.5, 0.25, 0.5), xp);
    }

    /// A uniform number in 0..1 for rounding fractional awards.
    pub fn roll(&mut self) -> f32 {
        self.rng.next_f32()
    }

    /// `;`-separated experience orbs for the level file, stored ones included.
    pub fn orbs_to_string(&self) -> String {
        let stored = self.storage.chunks();
        self.orbs.iter().chain(stored.iter().flat_map(|c| &c.orbs)).map(XpOrb::serialize).collect::<Vec<_>>().join(";")
    }

    /// `;`-separated dropped items for the level file, stored ones included.
    pub fn items_to_string(&self) -> String {
        let stored = self.storage.chunks();
        let items = self.items.iter().chain(stored.iter().flat_map(|c| &c.items));
        items.map(ItemEntity::serialize).collect::<Vec<_>>().join(";")
    }

    /// Writes this dimension's entity properties (`items`, `orbs`, `minecarts`,
    /// `decor`, `villagers` and `nether_mobs`), including entities stored in unloaded chunks.
    pub fn save_props(&self, props: &mut std::collections::BTreeMap<String, String>) {
        props.insert("potion_clouds".into(), self.cloud_json());
        props.insert("items".to_string(), self.items_to_string());
        props.insert("orbs".to_string(), self.orbs_to_string());
        props.insert("minecarts".to_string(), self.minecarts_to_string());
        self.save_portal_boat_leashes(props);
        props.insert("decor".to_string(), self.decor_to_string());
        self.save_displays(props);
        props.insert("villagers".to_string(), self.villagers_to_string());
        props.insert("nether_mobs".to_string(), self.nether_mobs_to_string());
        props.insert("tridents".to_string(), self.tridents_json());
        props.insert("ominous_item_spawners".to_string(), self.item_spawners_to_value().to_string());
        props.insert("raids".to_string(), self.raids.save());
        // v0.16 Track H.
        props.insert("wither_skulls".to_string(), self.wither_skulls_json());
        // v1.0 second gap round R12.
        self.save_shulker_bullets(props);
        // v0.16 Track G: End crystals, saved even when there are none, so
        // a load knows the pillars' crystals are among them.
        props.insert("end_crystals".to_string(), self.crystals.serialize());
        // v1.0 Track 7: dragons no fight owns.
        if !self.wild_dragons.dragons.is_empty() {
            props.insert("ender_dragons".to_string(), self.wild_dragons.serialize());
        }
        // v1.0 second gap round R8c: dragon fireballs no fight owns (one
        // that went through a portal, or a wild dragon's).
        if !self.wild_dragons.fireballs.is_empty() {
            let list = self.wild_dragons.fireballs.iter().map(dragon::DragonFireball::save).collect();
            props.insert(portal_travel::DRAGON_FIREBALLS_KEY.to_string(), serde_json::Value::Array(list).to_string());
        }
        // v1.0 gap Track 8e: projectiles with their fire, and primed TNT.
        self.save_projectiles(props);
        // v1.0 round 2 R1.
        self.save_motion(props);
        // v1.4 Track 5.
        self.save_tags(props);
        // v1.6 Track 5.
        self.save_uuids(props);
    }

    /// Restores [`Entities::save_props`]. Every entity starts in the level;
    /// the next [`Entities::sync_chunk_entities`] stores those whose chunk
    /// hasn't loaded, so saves from before per-chunk storage load unchanged.
    pub fn load_props(&mut self, props: &std::collections::BTreeMap<String, String>) {
        if let Some(clouds) = props.get("potion_clouds") {
            self.load_cloud_json(clouds);
        }
        if let Some(v) = props.get("ominous_item_spawners").and_then(|t| serde_json::from_str(t).ok()) {
            self.load_item_spawners(&v);
        }
        // v1.0 round 2 R1: `items`, `orbs` and `decor` with their motion.
        self.load_with_motion(props);
        self.load_displays(props);
        if let Some(carts) = props.get("minecarts") {
            let uuids = holder::read(props, holder::KEYS[3]);
            self.load_tagged_minecarts(carts, &tags::read(props, saved_motion::TAG_KEYS[3]), &uuids);
            if let Some(text) = props.get(portal_travel::PORTAL_BOAT_LEASHES_KEY) {
                self.load_portal_boat_leashes(text);
            }
        }
        if let Some(v) = props.get("villagers") {
            self.load_villagers(v);
        }
        if let Some(n) = props.get("nether_mobs") {
            self.load_nether_mobs(n);
        }
        if !self.minecarts.is_empty() {
            let mut riders = passengers::PassengerIndex::new(&self.mobs);
            for cart in &mut self.minecarts {
                cart.update_seats(riders.take_direct(cart.id).len());
            }
        }
        if let Some(t) = props.get("tridents") {
            self.load_tridents_json(t);
        }
        if let Some(r) = props.get("raids") {
            self.raids.load(r);
        }
        // v1.0 second gap round R12.
        self.load_shulker_bullets(props);
        if let Some(w) = props.get("wither_skulls") {
            self.load_wither_skulls_json(w);
        }
        if let Some(c) = props.get("end_crystals") {
            self.crystals.load(c);
            // v1.10 Track 6.
            self.load_crystal_uuids(props);
        }
        self.wild_dragons = props.get("ender_dragons").map(|d| dragon::Wild::load(d)).unwrap_or_default();
        // v1.0 second gap round R8c.
        if let Some(Ok(serde_json::Value::Array(list))) =
            props.get(portal_travel::DRAGON_FIREBALLS_KEY).map(|t| serde_json::from_str::<serde_json::Value>(t))
        {
            let wild = &mut self.wild_dragons;
            wild.fireballs.extend(
                list.iter()
                    .filter_map(|v| dragon::DragonFireball::load_in_level(v, self.fight.as_mut(), &mut wild.dragons)),
            );
        }
        self.load_projectiles(props);
        self.refresh_mob_references();
    }

    pub fn load_items(&mut self, text: &str) {
        let rng = &mut self.rng;
        self.items.extend(text.split(';').filter(|s| !s.is_empty()).filter_map(|s| ItemEntity::deserialize(s, rng)));
    }

    /// v1.1 Track 2 (PLY-02c): `HoneyBlock.maybeDoSlideEffects` for an
    /// entity that does them (living, minecarts, primed TNT, boats) sliding
    /// down honey at `pos`: one time in five the slide sound, and one in
    /// five the five slide particles (entity event 53).
    pub(super) fn honey_slide_effects(&mut self, pos: DVec3) {
        honey_effects(&mut self.rng, &mut self.particles, pos);
    }

    /// Gently pushes overlapping mobs apart, and crams them (R10, MOB-02a).
    fn separate(&mut self, dt: f64, ctx: &Ctx, events: &mut Vec<EntityEvent>) {
        self.separation.run(&mut self.mobs, dt);
        self.cram(dt, ctx, events);
        self.cram_players(dt, ctx, events);
    }

    /// v1.2 Track 7 (PLY-03d): `LivingEntity.pushEntities`' cramming for
    /// players (`ServerPlayer.pushEntities` runs it while the tick rate runs
    /// normally): a living player whose box meets more than
    /// `maxEntityCramming - 1` pushable entities that aren't passengers
    /// (mobs, other players, minecarts and boats) takes 6 `cramming` damage
    /// one tick in four ([`EntityEvent::PlayerCrammed`]; creative and
    /// spectators take none, as `hurtServer` refuses them).
    fn cram_players(&mut self, dt: f64, ctx: &Ctx, events: &mut Vec<EntityEvent>) {
        let max = i64::from(self.max_entity_cramming);
        if max <= 0 || (self.mobs.len() + ctx.players.len() + self.minecarts.len()) < max as usize {
            return;
        }
        let ticks = ((dt / 0.05).round() as u32).max(1);
        for t in &ctx.players {
            if !t.alive || t.spectator {
                continue;
            }
            let (min, max_corner) = t.shape.aabb(t.pos);
            let meets = |a: DVec3, b: DVec3| a.cmplt(max_corner).all() && b.cmpgt(min).all();
            let mobs = self
                .mobs
                .iter()
                .filter(|m| m.alive() && m.riding.is_none() && m.kind != MobKind::Bat && !m.climbing)
                .filter(|m| {
                    let (a, b) = m.aabb();
                    meets(a, b)
                })
                .count() as i64;
            let players = ctx
                .players
                .iter()
                .filter(|o| o.id != t.id && o.alive && !o.spectator && !o.passenger)
                .filter(|o| {
                    let (a, b) = o.shape.aabb(o.pos);
                    meets(a, b)
                })
                .count() as i64;
            let carts = self
                .minecarts
                .iter()
                .filter(|c| {
                    let (a, b) = c.aabb();
                    c.kind.cushion().is_none() && meets(a, b)
                })
                .count() as i64;
            if mobs + players + carts < max {
                continue;
            }
            for _ in 0..ticks {
                if self.rng.next_int(4) == 0 {
                    events.push(EntityEvent::PlayerCrammed { player: t.id });
                }
            }
        }
    }

    /// R10 (MOB-02a): `LivingEntity.pushEntities`' cramming. A mob whose box
    /// meets more than `maxEntityCramming - 1` pushable entities that aren't
    /// passengers (mobs, players, minecarts and boats) takes 6 `cramming`
    /// damage one tick in four (`random.nextInt(4) == 0`).
    fn cram(&mut self, dt: f64, ctx: &Ctx, events: &mut Vec<EntityEvent>) {
        let max = self.max_entity_cramming;
        if max <= 0 {
            return;
        }
        let ticks = ((dt / 0.05).round() as u32).max(1);
        for i in 0..self.mobs.len() {
            let m = &self.mobs[i];
            let crowd = i64::from(self.separation.crowd.get(i).copied().unwrap_or(0));
            // Players and carts can only add their own numbers: most mobs
            // are ruled out without looking at them.
            let others = (ctx.players.len() + self.minecarts.len()) as i64;
            if !m.alive() || !m.ticking() || m.kind == MobKind::Bat || crowd + others < i64::from(max) {
                continue;
            }
            let (min, max_corner) = m.aabb();
            let meets = |a: DVec3, b: DVec3| a.cmplt(max_corner).all() && b.cmpgt(min).all();
            let players = ctx
                .players
                .iter()
                .filter(|t| {
                    let (a, b) = t.shape.aabb(t.pos);
                    t.alive && !t.spectator && !t.passenger && meets(a, b)
                })
                .count() as i64;
            let carts = self
                .minecarts
                .iter()
                .filter(|c| {
                    let (a, b) = c.aabb();
                    c.kind.cushion().is_none() && meets(a, b)
                })
                .count() as i64;
            if crowd + players + carts < i64::from(max) {
                continue;
            }
            for _ in 0..ticks {
                if self.rng.next_int(4) == 0 && self.mobs[i].alive() {
                    let rng = &mut self.rng;
                    let m = &mut self.mobs[i];
                    m.hit_cause = Some(crate::simulation::damage::Cause::CRAMMING);
                    // v1.0 R2: a crammed mob's death drops its loot.
                    if m.damage_bypassing_wolf_armor(6.0, None, rng) {
                        events.push(EntityEvent::MobKilled {
                            kind: m.kind,
                            pos: m.pos,
                            burning: m.burning,
                            player_kill: m.player_hit_left > 0.0,
                            looting: 0,
                        });
                    }
                }
            }
        }
    }

    /// One spawn attempt per mob type around each player whose local cap
    /// isn't full. Like Java Edition's per-player mob caps, mobs only count
    /// against the players they are near, so distant players don't starve
    /// each other's spawns. Mobs never appear close to any player.
    /// Capture positions before a game tick, or snap them while paused.
    pub fn snapshot_positions(&mut self) {
        for m in &mut self.mobs {
            if m.riding.is_none() {
                m.previous_pos = m.pos;
            }
            m.previous_pose = m.pose_values();
            if let Some(a) = &mut m.aquatic {
                a.beam_was = a.beam;
            }
        }
        for a in &mut self.arrows {
            a.previous_pos = a.pos;
            a.previous_dir = a.dir;
        }
        for t in &mut self.tridents {
            t.previous_pos = t.pos;
            t.previous_dir = t.dir;
        }
        for p in &mut self.pearls {
            p.previous_pos = p.pos;
        }
        for p in &mut self.potions {
            p.previous_pos = p.pos;
        }
        for t in &mut self.thrown {
            t.previous_pos = t.pos;
            t.turn = t.turn.map(|[_, now]| [now; 2]);
        }
        for b in &mut self.bobbers {
            b.previous_pos = b.pos;
        }
        for e in &mut self.eyes {
            e.previous_pos = e.pos;
        }
        for f in &mut self.fireballs {
            f.previous_pos = f.pos;
        }
        for k in &mut self.wither_skulls {
            k.previous_pos = k.pos;
        }
        for item in &mut self.items {
            item.previous_pos = item.pos;
        }
        for orb in &mut self.orbs {
            orb.previous_pos = orb.pos;
        }
        for t in &mut self.tnt {
            t.previous_pos = t.pos;
        }
        for b in &mut self.shulker_bullets {
            b.previous_pos = b.pos;
        }
        for d in &mut self.decor {
            d.previous_pos = d.pos;
        }
        let dragon = self.fight.as_mut().and_then(|f| f.dragon.as_mut());
        for d in dragon.into_iter().chain(self.wild_dragons.dragons.iter_mut().map(|w| &mut w.dragon)) {
            d.previous_pos = d.pos;
        }
    }

    /// How far through its tick what has no player aboard is drawn: at its
    /// end in a frozen game (`getGameTimeDeltaPartialTick`), or what goes by
    /// its age would sway for as long as that lasts.
    fn resting(&self, alpha: f64) -> f64 {
        if self.frozen { 1.0 } else { alpha }
    }

    /// Camera-relative geometry for every visible mob and other entity,
    /// rebuilt for this view. `view` is Java's draw distances for the view
    /// ([`draw_distance::DrawDistance`]); a plain `f32` draws everything
    /// within that many blocks.
    pub fn mesh<'a>(
        &mut self,
        maps: &crate::world::maps::MapStorage,
        camera: DVec3,
        sight: impl Into<model::MobView<'a>>,
        view: impl Into<draw_distance::DrawDistance>,
        time: f32,
        alpha: f64,
    ) -> &mut model::EntityMesh {
        let view = view.into();
        self.mesh.clear();
        let (aboard, alpha) = (alpha, self.resting(alpha));
        // v0.18 Track 6: draw each mob turned and mid-stride as of `alpha`,
        // then put the simulation's values back.
        self.poses.clear();
        self.headings.clear();
        // v1.14 Track 12: `--still-mobs` holds them between ticks too.
        let mob_alpha = if self.still.is_some() { 0.0 } else { alpha };
        for m in &mut self.mobs {
            self.poses.push(m.pose_values());
            // v1.0 gap Track 2c: the models draw `yaw` as the body; the
            // simulation's heading (`yRot`) and body come back after.
            self.headings.push((m.yaw, m.body_yaw));
            m.set_pose_values(m.render_pose(mob_alpha as f32));
        }
        let sight = sight.into();
        let forward = sight.forward;
        let watched = self.seen_through.take();
        self.undrawn = watched;
        let mob = watched.and_then(|k| if let targets::Key::Mob(i) = k { Some(i) } else { None });
        self.rendered = all_but(mob, self.mobs.len())
            .map(|run| model::build(&self.mobs[run], camera, sight, view, mob_alpha, &mut self.mesh))
            .iter()
            .sum();
        for ((m, &pose), &(yaw, body)) in self.mobs.iter_mut().zip(&self.poses).zip(&self.headings) {
            m.set_pose_values(pose);
            (m.yaw, m.body_yaw) = (yaw, body);
        }
        // v1.14 Track 19: what flies, on Java's models and pictures.
        let scene = model::flying::Scene { camera, sight, view, time, alpha };
        let arrow = watched.and_then(|k| if let targets::Key::Arrow(i) = k { Some(i) } else { None });
        for run in all_but(arrow, self.arrows.len()) {
            model::flying::build_arrows(&self.arrows[run], &scene, &mut self.mesh);
        }
        let trident = watched.and_then(|k| if let targets::Key::Trident(i) = k { Some(i) } else { None });
        for run in all_but(trident, self.tridents.len()) {
            model::flying::build_tridents(&self.tridents[run], &scene, &mut self.mesh);
        }
        use passing::Passing;
        let passing = watched.and_then(|k| if let targets::Key::Passing(p) = k { Some(p) } else { None });
        self.mesh.objects(&self.fangs, |f| &f.identity, |batch, out| model::build_fangs(batch, camera, alpha, out));
        for (i, k) in self.knots.iter().enumerate() {
            let glowing = k.identity.map_data.has(flags::Flag::Glowing);
            if passing == Some(Passing::Knot(i)) || k.tied && !glowing {
                continue;
            }
            let rope = leash::Holder::knot(k.cell).rope - camera;
            if rope.length_squared() < 32. * 32. {
                let mark = self.mesh.glow_start().in_color(self.mesh.outline_of(k.identity.uuid));
                model::fence_knot(&mut self.mesh, rope.as_vec3(), (1., 0.));
                if k.tied {
                    // The lead draws the knot itself.
                    self.mesh.glow_only(mark);
                } else {
                    self.mesh.glow_end(mark, glowing);
                }
            }
        }
        self.mesh.objects(&self.pearls, |p| &p.identity, |batch, out| model::flying::build_pearls(batch, &scene, out));
        self.mesh.objects(
            &self.fireworks,
            |r| &r.identity,
            |batch, out| model::flying::build_fireworks(batch, &scene, out),
        );
        self.mesh.objects(
            &self.potions,
            |p| &p.identity,
            |batch, out| model::flying::build_potions(batch, &scene, out),
        );
        model::build_clouds(&self.clouds, camera, &mut self.mesh);
        self.mesh.objects(
            &self.item_spawners,
            |s| &s.identity,
            |batch, out| model::flying::build_spawners(batch, &scene, out),
        );
        // v1.14 leftovers: what only a spectator's crosshair finds.
        let charge = passing.and_then(|p| if let Passing::Thrown(i) = p { Some(i) } else { None });
        for run in all_but(charge, self.thrown.len()) {
            self.mesh.objects(
                &self.thrown[run],
                |t| &t.identity,
                |batch, out| {
                    model::flying::build_thrown(batch, &scene, out);
                    model::build_wind_charges(batch, &scene, out);
                },
            );
        }
        model::flying::build_bobbers(&self.bobbers, &scene, &mut self.mesh);
        self.mesh.objects(&self.eyes, |e| &e.identity, |batch, out| model::flying::build_eyes(batch, &scene, out));
        let ball = passing.and_then(|p| if let Passing::Fireball(i) = p { Some(i) } else { None });
        for run in all_but(ball, self.fireballs.len()) {
            self.mesh.objects(
                &self.fireballs[run],
                |f| &f.identity,
                |batch, out| model::build_fireballs(batch, camera, forward, alpha, out),
            );
        }
        self.mesh.objects(
            &self.wither_skulls,
            |s| &s.identity,
            |batch, out| model::build_wither_skulls(batch, camera, alpha, out),
        );
        let bullet = passing.and_then(|p| if let Passing::Bullet(i) = p { Some(i) } else { None });
        for run in all_but(bullet, self.shulker_bullets.len()) {
            self.mesh.objects(
                &self.shulker_bullets[run],
                |b| &b.identity,
                |batch, out| model::build_shulker_bullets(batch, camera, time, alpha, out),
            );
        }
        // v1.0 gap Track 8d: Java's flame on fireballs, always alight
        // (`shouldBurn`), over their boxes. v1.14 Track 19: what `flying`
        // draws brings its own. Wither skulls and shulker bullets are never
        // `isOnFire`.
        // A fireball's position is Java's, the bottom of its box.
        for (_, f) in self.fireballs.iter().enumerate().filter(|&(i, _)| ball != Some(i)) {
            let (rel, size) = ((f.previous_pos.lerp(f.pos, alpha) - camera).as_vec3(), f.size() as f32);
            model::flame(&mut self.mesh, rel, (size, size), forward, 230, time);
        }
        model::build_lightning(&self.lightning, camera, &mut self.mesh);
        let orb = watched.and_then(|k| if let targets::Key::Orb(i) = k { Some(i) } else { None });
        for run in all_but(orb, self.orbs.len()) {
            model::flying::build_orbs(&self.orbs[run], &scene, &mut self.mesh);
        }
        let cart = watched.and_then(|k| if let targets::Key::Cart(i) = k { Some(i) } else { None });
        for run in all_but(cart, self.minecarts.len()) {
            for carts in self.minecarts[run].chunk_by(|a, b| a.occupied() == b.occupied()) {
                let alpha = if carts[0].occupied() { aboard } else { alpha };
                model::build_minecarts(carts, camera, &view, alpha, &mut self.mesh);
            }
        }
        let decor = watched.and_then(|k| if let targets::Key::Decor(i) = k { Some(i) } else { None });
        for run in all_but(decor, self.decor.len()) {
            decor::build(&self.decor[run], maps, camera, forward, &view, alpha, &mut self.mesh);
        }
        model::displays::build(&self.displays, watched, &scene, &mut self.mesh);
        self.map_visuals(&scene, watched);
        model::crystals::build_crystals(&self.crystals, watched, camera, alpha, &mut self.mesh);
        if let Some(fight) = &self.fight {
            dragon_model::build_fight(fight, &self.crystals, watched, &scene, &mut self.mesh);
        }
        dragon_model::build_wild(&self.wild_dragons, &self.crystals, watched, &scene, &mut self.mesh);
        &mut self.mesh
    }

    /// v0.18 Track 6: restarts the entity random sequence from `seed`, so
    /// `--still-mobs` captures throw their items and roll their spawns
    /// (wool colour, babies, variants) the same way in every run, however
    /// many ticks ran before the scene was placed.
    pub fn reseed_for_capture(&mut self, seed: u64) {
        self.rng = Rng::new(seed ^ 0x7374_696c_6c00);
    }

    /// v0.18 Track 6: adds ground shadows to the mesh [`Entities::mesh`]
    /// built for this view, when `enabled` (the Entity Shadows option): for
    /// the mobs, dropped items, experience orbs, minecarts and boats, primed
    /// TNT, End crystals and the dragon here, and for `others` (players and
    /// falling blocks, which live elsewhere). Returns the mesh.
    pub fn shadows<G: shadow::Ground + ?Sized>(
        &mut self,
        ground: &G,
        camera: DVec3,
        alpha: f64,
        others: &[shadow::Caster],
        enabled: bool,
    ) -> &mut model::EntityMesh {
        if !enabled {
            return &mut self.mesh;
        }
        let (aboard, alpha) = (alpha, self.resting(alpha));
        let mut casters = std::mem::take(&mut self.casters);
        casters.clear();
        casters.extend_from_slice(&self.mesh.display_shadows);
        use targets::Key;
        let undrawn = self.undrawn;
        let mob = undrawn.and_then(|k| if let Key::Mob(i) = k { Some(i) } else { None });
        for run in all_but(mob, self.mobs.len()) {
            shadow::mob_casters(&self.mobs[run], camera, alpha, &mut casters);
        }
        let near = |c: &shadow::Caster| c.pos.distance_squared(camera) < shadow::FADE_DISTANCE_SQ;
        let at = |radius: f32, strength: f32| move |pos: DVec3| shadow::Caster { pos, radius, strength };
        let (radius, strength) = shadow::ITEM;
        let drawn = |key: Key| undrawn != Some(key);
        let items = self.items.iter().enumerate().filter(|&(i, _)| drawn(Key::Item(i)));
        let items = items.map(|(_, i)| i.previous_pos.lerp(i.pos, alpha)).map(at(radius, strength));
        let orbs = self.orbs.iter().enumerate().filter(|&(i, _)| drawn(Key::Orb(i)));
        let orbs = orbs.map(|(_, o)| o.previous_pos.lerp(o.pos, alpha)).map(at(radius, strength));
        let carts = self.minecarts.iter().enumerate().filter(|&(i, _)| drawn(Key::Cart(i))).map(|(_, c)| {
            let pos = c.previous_pos.lerp(c.pos, if c.occupied() { aboard } else { alpha });
            shadow::Caster { pos, radius: shadow::cart_radius(c.kind), strength: 1.0 }
        });
        let tnt = self.tnt.iter().enumerate().filter(|&(i, _)| drawn(Key::Tnt(i)));
        let tnt = tnt.map(|(_, t)| t.previous_pos.lerp(t.pos, alpha)).map(at(shadow::BLOCK_RADIUS, 1.0));
        let crystals = self.crystals.list.iter().enumerate().filter(|&(i, _)| drawn(Key::Crystal(i)));
        let crystals = crystals.map(|(_, c)| c.pos).map(at(shadow::CRYSTAL_RADIUS, 1.0));
        let dragon = self.fight.as_ref().and_then(|f| f.dragon.as_ref()).filter(|_| drawn(Key::Dragon));
        let wild = self.wild_dragons.dragons.iter().enumerate();
        let wild = wild.filter(|&(i, _)| drawn(Key::Passing(passing::Passing::Dragon(i)))).map(|(_, w)| &w.dragon);
        let dragon = dragon
            .into_iter()
            .chain(wild)
            .map(|d| d.previous_pos.lerp(d.pos, alpha))
            .map(at(shadow::DRAGON_RADIUS, 1.0));
        let all = items.chain(orbs).chain(carts).chain(tnt).chain(crystals).chain(dragon);
        casters.extend(all.chain(others.iter().copied()).filter(|c| c.radius > 0.0 && near(c)));
        shadow::build(ground, &casters, camera, &mut self.mesh);
        self.casters = casters;
        &mut self.mesh
    }

    /// Nearest living mob hit by a ray within `max_dist` (in units of
    /// `dir`), with the hit distance.
    pub fn raycast(&self, origin: DVec3, dir: DVec3, max_dist: f64) -> Option<(usize, f64)> {
        let own = |m: &Mob| self.rider_pick.is_some_and(|v| v == mounts::MOB_VEHICLE | m.uid || m.riding == Some(v));
        self.mobs
            .iter()
            .enumerate()
            .filter(|(_, m)| m.alive() && !own(m))
            .filter_map(|(i, m)| {
                let (min, max) = m.selection_shape().aabb(m.pos);
                physics::ray_aabb(origin, dir, min, max).map(|t| (i, t))
            })
            .filter(|&(_, t)| t <= max_dist)
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }

    /// Index of a ghast fireball along the look ray, when it is closer than
    /// any mob or End-fight target.
    pub fn large_fireball(&self, eye: DVec3, dir: DVec3, max_dist: f64) -> Option<usize> {
        // v1.8 Track 2: `#redirectable_projectile` as a pack changes it
        // (a blaze's `small_fireball` added, the ghast's `fireball` taken out).
        use crate::datapack::game_tags::{EntityTag, entity_id};
        let large = entity_id(EntityTag::RedirectableProjectile, "fireball") != Some(false);
        let small = entity_id(EntityTag::RedirectableProjectile, "small_fireball") == Some(true);
        let list = self
            .fireballs
            .iter()
            .enumerate()
            .filter(|(_, f)| if f.is_large() { large } else { small })
            .map(|(i, f)| (i, f.pos));
        self.redirectable(list, eye, dir, max_dist)
    }

    fn redirectable(
        &self,
        list: impl Iterator<Item = (usize, DVec3)>,
        eye: DVec3,
        dir: DVec3,
        max_dist: f64,
    ) -> Option<usize> {
        let dir = dir.normalize_or_zero();
        if dir == DVec3::ZERO {
            return None;
        }
        let (i, t) = list
            .map(|(i, pos)| (i, pos, (pos - eye).dot(dir)))
            .filter(|&(_, pos, t)| (0.0..=max_dist).contains(&t) && (eye + dir * t - pos).length_squared() <= 1.0)
            .map(|(i, _, t)| (i, t))
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        let nearer = |hit: Option<f64>| hit.is_some_and(|h| h < t);
        let blocked = nearer(self.raycast(eye, dir, max_dist).map(|h| h.1))
            || nearer(self.fight_raycast_all(eye, dir, max_dist).map(|h| h.1));
        (!blocked).then_some(i)
    }

    /// Player `by` punches the `#redirectable_projectile` under the crosshair
    /// (a ghast fireball or, v1.4, a wind charge) back along `dir`.
    pub fn punch_fireball(&mut self, eye: DVec3, dir: DVec3, max_dist: f64, by: PlayerId) -> bool {
        if let Some(i) = self.large_fireball(eye, dir, max_dist) {
            self.fireballs[i].deflect(dir, by);
            return true;
        }
        let winds = self.thrown.iter().enumerate().filter(|(_, t)| t.kind.redirectable()).map(|(i, t)| (i, t.pos));
        let Some(i) = self.redirectable(winds, eye, dir, max_dist) else { return false };
        self.thrown[i].deflect(dir, by);
        true
    }

    /// The End crystal or dragon part a ray hits within `max_dist`.
    fn fight_raycast_all(&self, origin: DVec3, dir: DVec3, max_dist: f64) -> Option<(dragon::Hit, f64)> {
        dragon::raycast(self.fight.as_ref(), &self.wild_dragons, &self.crystals, origin, dir, max_dist)
    }

    /// The End crystal (in any dimension) or dragon part a ray hits within
    /// `max_dist`, if it's nearer than any mob.
    pub fn fight_raycast(&self, origin: DVec3, dir: DVec3, max_dist: f64) -> Option<(dragon::Hit, f64)> {
        let hit = self.fight_raycast_all(origin, dir, max_dist)?;
        let mob = self.raycast(origin, dir, max_dist).map_or(f64::INFINITY, |(_, t)| t);
        (hit.1 < mob).then_some(hit)
    }

    /// v1.0 second gap round R3: the box of an End crystal or dragon part,
    /// which a sword's sweep spreads from (`Player.doSweepAttack`).
    pub fn fight_box(&self, hit: dragon::Hit) -> Option<(DVec3, DVec3)> {
        dragon::Boxes::new(self.fight.as_ref(), &self.wild_dragons, &self.crystals)
            .list
            .into_iter()
            .find(|&(h, ..)| h == hit)
            .map(|(_, min, max)| (min, max))
    }

    /// A player's melee `hit` on a crystal or the dragon for `damage`.
    pub fn strike(&mut self, hit: dragon::Hit, damage: f32, by: PlayerId) -> bool {
        self.strike_as(hit, damage, by, false)
    }

    /// Java resolves an End crystal's hit at once; here it lands on the next
    /// crystal tick. Before a save, the hits still queued are resolved:
    /// the crystals go, the fight hears of it, and the blasts are returned
    /// for the caller to set off (which may hit more crystals).
    pub fn settle_crystal_hits(&mut self, ctx: &Ctx, events: &mut Vec<EntityEvent>) {
        if let Some(fight) = &mut self.fight {
            fight.restore_ritual(&self.crystals);
        }
        self.crystals.settle(events);
        match &mut self.fight {
            Some(fight) => fight.settle_destroyed(ctx, &mut self.crystals, events),
            None => self.crystals.destroyed.clear(),
        }
    }

    /// v1.0 gap Track 2d: `blow` on a dragon part (fight or wild), as
    /// `EnderDragonPart.hurtServer`; returns whether it landed.
    pub fn strike_blow(&mut self, hit: dragon::Hit, blow: dragon::Blow) -> bool {
        match hit {
            dragon::Hit::Crystal(_) => false,
            dragon::Hit::Dragon(_) => self.fight.as_mut().is_some_and(|f| f.strike(hit, blow)),
            dragon::Hit::Wild(id, part) => self.wild_dragons.strike(id, part, blow),
        }
    }

    /// [`Entities::strike`] by a player who may be in Creative (whose hits
    /// get through the ritual crystals' invulnerability).
    pub fn strike_as(&mut self, hit: dragon::Hit, damage: f32, by: PlayerId, creative: bool) -> bool {
        self.try_strike_as(hit, dragon::Blow::melee(damage), by, creative).unwrap_or(false)
    }

    /// Like [`Self::strike_as`], retaining a mod's veto as `None` for
    /// weapons whose contact effects are independent of damage.
    pub(crate) fn try_strike_as(
        &mut self,
        hit: dragon::Hit,
        blow: dragon::Blow,
        by: PlayerId,
        creative: bool,
    ) -> Option<bool> {
        let (fight, wild, crystals) = (self.fight.as_mut(), &mut self.wild_dragons, &mut self.crystals);
        dragon::Targets { fight, wild, crystals }.try_strike(hit, dragon::Blow { creative, ..blow }, Some(by))
    }

    /// v0.16 Track G: `EndCrystalItem.useOn` on the block `clicked`. Places
    /// a crystal (and in the End lets the fight try the respawn ritual);
    /// `players` are the feet of every player, who also block it. Returns
    /// whether one was placed.
    pub fn place_crystal<W: BlockSource + ?Sized>(&mut self, world: &W, clicked: IVec3, players: &[DVec3]) -> bool {
        let overlaps = |(a, b): (DVec3, DVec3), (min, max): (DVec3, DVec3)| a.cmplt(max).all() && b.cmpgt(min).all();
        let occupied = |min: DVec3, max: DVec3| {
            let player = crate::player::SHAPE;
            players.iter().any(|&p| overlaps(player.aabb(p), (min, max)))
                || self.mobs.iter().any(|m| m.alive() && overlaps(m.aabb(), (min, max)))
                || self.decor.iter().any(|d| overlaps(d.aabb(), (min, max)))
                || self.items.iter().any(|i| overlaps(i.aabb(), (min, max)))
                || self.minecarts.iter().any(|c| overlaps(c.aabb(), (min, max)))
                || self.tnt.iter().any(|t| {
                    overlaps((t.pos - DVec3::new(0.49, 0.0, 0.49), t.pos + DVec3::new(0.49, 0.98, 0.49)), (min, max))
                })
        };
        let Some(at) = self.crystals.placement(world, clicked, occupied) else { return false };
        self.crystals.place(at);
        if let Some(fight) = &mut self.fight {
            fight.crystal_placed();
        }
        true
    }

    /// Lights the TNT block at `cell` (now gone from the world): a short
    /// random fuse if a blast `chained` it, the full four seconds otherwise.
    /// v1.0 gap Track 8e: `owner` is who lit it (`PrimedTnt.owner`), whom
    /// its blast names.
    pub fn prime_tnt(&mut self, cell: IVec3, chained: bool, owner: Option<trident::Owner>) {
        // PrimedTnt launches at 0.02 blocks sideways and 0.2F up per tick.
        let (sin, cos) = (self.rng.next_f64() * f64::from(TAU)).sin_cos();
        let vel = DVec3::new(-sin * 0.02, f64::from(0.2_f32), -cos * 0.02) * crate::knockback::TICK_RATE;
        // TntBlock.wasExploded shortens the fuse only after the launch.
        let fuse = if chained { (10 + self.rng.next_int(20)) as f32 / 20.0 } else { tnt::FUSE };
        let mut primed = tnt::PrimedTnt::new(cell.as_dvec3() + DVec3::new(0.5, 0.0, 0.5), vel, fuse);
        primed.owner = owner;
        self.tnt.push(primed);
    }

    /// `ThrownEnderpearl.tick` under `ender_pearls_vanish_on_death`: pearls
    /// whose owner is dead are discarded.
    pub fn discard_pearls_of_dead(&mut self, is_dead: impl Fn(PlayerId) -> bool) {
        self.pearls.retain(|p| !p.owner.is_some_and(&is_dead));
    }

    /// Player `owner` throws an ender pearl from `eye` along `dir`, carrying
    /// their velocity `carry`.
    /// v1.14 Track 6: a player throws `stack`, a splash or lingering
    /// potion, from `eye` along `dir`, with whatever it holds.
    pub fn throw_potion_stack(
        &mut self,
        owner: PlayerId,
        stack: &crate::inventory::Stack,
        eye: DVec3,
        dir: DVec3,
        carry: DVec3,
    ) {
        let potion = stack.base_potion().unwrap_or(crate::potion::Potion::WATER);
        let mut thrown = potion::ThrownPotion::thrown(potion, owner, eye, dir, carry);
        thrown.lingering = stack.item == crate::item::Item::LINGERING_POTION;
        self.potions.push(thrown.of(stack));
    }

    pub fn throw_pearl(&mut self, owner: PlayerId, eye: DVec3, dir: DVec3, carry: DVec3) {
        self.pearls.push(pearl::Pearl::thrown(owner, eye, dir, carry, &mut self.rng));
    }

    /// v1.14 Track 19: [`Entities::throw_pearl`] of `stack`.
    pub fn throw_pearl_stack(
        &mut self,
        stack: &crate::inventory::Stack,
        owner: PlayerId,
        eye: DVec3,
        dir: DVec3,
        carry: DVec3,
    ) {
        let pearl = pearl::Pearl::thrown(owner, eye, dir, carry, &mut self.rng);
        self.pearls.push(pearl.of(stack));
    }

    /// Casts this player's bobber. A bobber they already had is replaced.
    pub fn cast_bobber(&mut self, owner: PlayerId, eye: DVec3, dir: DVec3, lure: u8, luck: u8) {
        self.bobbers.retain(|b| b.owner != owner);
        self.bobbers.push(bobber::Bobber::cast(owner, eye, dir, lure, luck, &mut self.rng));
    }

    /// Reels this player's bobber, spawning the catch and its experience.
    /// The number is how many uses the rod spends.
    /// `owner_luck` is the player's Luck attribute (the Luck and Bad Luck
    /// effects); the biome at the hook is read now, as Java's loot context does.
    /// v1.0 second gap round R13: `loot` is the world's
    /// `minecraft:gameplay/fishing` random sequence.
    pub fn reel<W: MobWorld + ?Sized, R: crate::world::loot::Random>(
        &mut self,
        owner: PlayerId,
        player_pos: DVec3,
        owner_luck: i32,
        world: &W,
        loot: &mut R,
    ) -> Option<u16> {
        self.reel_with(owner, player_pos, owner_luck, world, loot, None)
    }

    /// [`Entities::reel`] with the rod in the player's hand, which a data
    /// pack's fishing table sees as its tool (v1.8 Track 1, Java's
    /// `FishingHook.retrieve(rod)`).
    pub fn reel_with<W: MobWorld + ?Sized, R: crate::world::loot::Random>(
        &mut self,
        owner: PlayerId,
        player_pos: DVec3,
        owner_luck: i32,
        world: &W,
        loot: &mut R,
        rod: Option<crate::inventory::Stack>,
    ) -> Option<u16> {
        let index = self.bobbers.iter().position(|b| b.owner == owner)?;
        let bobber = self.bobbers.swap_remove(index);
        // R16b: `FishingRodItem.use`'s `FISHING_BOBBER_RETRIEVE` at the player.
        self.play_cue_at(crate::event_cues::Cue::FishingBobberRetrieve, player_pos + DVec3::Y);
        let pos = bobber.pos.floor().as_ivec3();
        let biome = world.loot_world().map_or_else(|| world.cave_biome(pos).name(), |w| w.biome_name_at(pos));
        let level = world.loot_world().map(loot_context::LootLevel::new);
        let env = loot_context::EntityEnv {
            dimension: self.dimension,
            text: self.loot_text.as_deref(),
            biome: Some(biome),
            level: level.as_ref().or(self.loot_level.as_ref()),
        };
        let got = bobber.retrieve_in_level(&mut self.rng, loot, owner_luck, &env, rod);
        // Java's `pullEntity`: a snagged mob gains a tenth of the way to the
        // owner a tick, in blocks a second here.
        if let Some(uid) = bobber.hooked_mob()
            && let Some(mob) = self.mobs.iter_mut().find(|m| m.uid == uid && m.alive())
        {
            mob.vel += (player_pos - bobber.pos) * 2.0;
        }
        if let Some(stack) = got.catch {
            self.reports.to(owner, Trigger::FishingRodHooked.item(stack));
            let delta = player_pos - bobber.pos;
            let lift = delta.length().sqrt() * 0.08;
            // Java's blocks a tick; items move in blocks a second.
            let vel = (delta * 0.1 + DVec3::Y * lift) * crate::knockback::TICK_RATE;
            self.items.push(item::ItemEntity::new(stack, bobber.pos, vel, 0.1, &mut self.rng));
            self.spawn_xp(player_pos + DVec3::Y * 0.5, got.xp);
            // v1.4: `#fishes` (of which fishing catches the raw ones).
            use crate::item::Item;
            if [Item::COD, Item::SALMON, Item::TROPICAL_FISH, Item::PUFFERFISH].contains(&stack.item) {
                let deed = crate::session::events::Deed::Stat(crate::session::stats::Custom::FishCaught);
                self.deeds.push(owner, deed);
            }
            // v1.7 Track 2: the rest of a pack table's catch flies in too.
            for &more in &got.more {
                self.items.push(item::ItemEntity::new(more, bobber.pos, vel, 0.1, &mut self.rng));
            }
        }
        Some(got.wear)
    }

    /// Forgets this player's bobber (they put the rod away, or died).
    pub fn drop_bobber(&mut self, owner: PlayerId) {
        self.bobbers.retain(|b| b.owner != owner);
    }

    pub fn has_bobber(&self, owner: PlayerId) -> bool {
        self.bobbers.iter().any(|b| b.owner == owner)
    }

    /// Throws a snowball or egg from `eye` along `dir`.
    pub fn throw_projectile(&mut self, item: crate::item::Item, owner: PlayerId, eye: DVec3, dir: DVec3, carry: DVec3) {
        let Some(kind) = thrown::Kind::from_item(item) else { return };
        self.thrown.push(thrown::Thrown::launch(kind, owner, eye, dir, carry, &mut self.rng));
    }

    /// v1.14 Track 19: [`Entities::throw_projectile`] of `stack`.
    pub fn throw_stack(
        &mut self,
        stack: &crate::inventory::Stack,
        owner: PlayerId,
        eye: DVec3,
        dir: DVec3,
        carry: DVec3,
    ) {
        let Some(kind) = thrown::Kind::from_item(stack.item) else { return };
        self.thrown.push(thrown::Thrown::launch(kind, owner, eye, dir, carry, &mut self.rng).of(stack));
    }

    /// Spawns a baby that grows up after Java's 24000 ticks.
    pub fn spawn_baby(&mut self, kind: MobKind, pos: DVec3) {
        let yaw = self.rng.range(0.0, TAU);
        let mut mob = Mob::new(kind, pos, yaw);
        mob.age = if matches!(kind, MobKind::Frog | MobKind::Tadpole) { 0 } else { -24000 };
        mob.baby = !matches!(kind, MobKind::Frog | MobKind::Tadpole);
        mob.persistent = kind.is_breedable() || kind == MobKind::Tadpole;
        if kind == MobKind::Goat {
            animals::on_spawn(&mut mob, &mut self.rng);
        }
        self.mobs.push(mob);
    }

    /// An eye of ender, `stack`, released at `pos` to fly toward the
    /// stronghold at `stronghold`; it survives four times in five (Java).
    pub fn release_eye_stack(&mut self, stack: &crate::inventory::Stack, pos: DVec3, stronghold: DVec3) {
        let survives = self.rng.next_f32() >= 0.2;
        self.eyes.push(eye::EnderEye::signalled(pos, stronghold, survives).of(stack));
    }

    /// Flies thrown eyes; those done drop back as an item or shatter.
    fn update_eyes<W: MobWorld + ?Sized>(&mut self, dt: f64, world: &W, events: &mut Vec<EntityEvent>) {
        let mut i = 0;
        while i < self.eyes.len() {
            if !world.entity_ticking(self.eyes[i].pos.floor().as_ivec3()) || self.eyes[i].update(dt) {
                i += 1;
                continue;
            }
            let e = self.eyes.swap_remove(i);
            if !e.identity.silent() {
                events.push(EntityEvent::Sound { sound: MobSound::EyeDeath, pos: e.pos });
            }
            if e.survives {
                let stack = e.shown();
                self.items.push(ItemEntity::new(stack, e.pos, DVec3::ZERO, item::PICKUP_DELAY, &mut self.rng));
            } else {
                // The old shatter puffs drew eight random scatters. Keep those
                // rolls so a broken eye does not shift later mob randomness.
                for _ in 0..8 {
                    self.rng.range(-1.0, 1.0);
                    self.rng.range(0.0, 1.0);
                    self.rng.range(-1.0, 1.0);
                }
                self.particles.push(crate::particles::Request::EyeBreak { pos: e.pos });
            }
        }
    }

    /// The player looses an arrow with bow `power` 0..1.
    pub fn shoot_arrow(&mut self, eye: DVec3, dir: DVec3, power: f32, pickup: bool) {
        self.shoot_enchanted(eye, dir, power, pickup, Default::default());
    }

    /// [`Entities::shoot_arrow`] from a bow with `enchants` (power, punch,
    /// flame).
    pub fn shoot_enchanted(
        &mut self,
        eye: DVec3,
        dir: DVec3,
        power: f32,
        pickup: bool,
        enchants: crate::enchant::Enchants,
    ) {
        self.shoot_enchanted_for(eye, dir, power, pickup, enchants, PlayerId::HOST);
    }

    /// A bow or crossbow shot retaining the actual player's identity.
    pub fn shoot_enchanted_for(
        &mut self,
        eye: DVec3,
        dir: DVec3,
        power: f32,
        pickup: bool,
        enchants: crate::enchant::Enchants,
        owner: PlayerId,
    ) {
        let mut arrow = Arrow::shot(eye, dir, power, pickup);
        arrow.enchants = enchants;
        arrow.owner = Some(owner);
        arrow.pvp = self.pvp;
        // `Projectile.tick`'s first tick: `projectile_shoot` from its owner.
        let source = crate::world::vibration::EventSource::player(owner, false);
        self.sculk.post(eye, crate::world::vibration::GameEvent::ProjectileShoot, source, None);
        self.arrows.push(arrow);
    }

    /// A shared random roll (`p` chance), for host rules outside the entity simulation.
    pub fn roll_chance(&mut self, p: f32) -> bool {
        self.rng.chance(p)
    }
    /// A shared uniform draw in `lo..hi`.
    pub fn roll_range(&mut self, lo: f32, hi: f32) -> f32 {
        self.rng.range(lo, hi)
    }

    /// Player melee hit for `damage` on mob `index`, by an attacker standing
    /// behind it and facing along `dir`. Returns the kind of mob if this killed it.
    pub fn attack(&mut self, index: usize, dir: DVec3, damage: f32) -> Option<MobKind> {
        let (origin, yaw) = self.attacker_behind(index, dir);
        self.hurt_by_player(
            index,
            damage,
            &crate::knockback::Hit::melee(origin, self.mob_pos(index), yaw, 0.0).pushes,
            PlayerId::HOST,
        )
        .0
    }

    fn mob_pos(&self, index: usize) -> DVec3 {
        self.mobs.get(index).map_or(DVec3::ZERO, |m| m.pos)
    }

    /// An attacker one block behind mob `index` along `dir` (feet position) and its Java yaw.
    fn attacker_behind(&self, index: usize, dir: DVec3) -> (DVec3, f32) {
        let flat = DVec3::new(dir.x, 0.0, dir.z).normalize_or_zero();
        let pos = self.mobs.get(index).map_or(DVec3::ZERO, |m| m.pos);
        (pos - flat, (-flat.x).atan2(flat.z).to_degrees() as f32)
    }

    /// Hits mob `index` for `damage` as a player's attack does after the damage is
    /// computed, delivering Java's `pushes` in order (`hurtServer`'s push away from the
    /// attacker, then the extra or sweep push along its facing), each halving the
    /// motion left by the one before, with the reactions every player hit has.
    /// Return the kill and whether `hurtServer` accepted the hit. Absorption
    /// and Resistance can leave health unchanged even on an accepted hit.
    fn hurt_by_player(
        &mut self,
        index: usize,
        damage: f32,
        pushes: &[Option<crate::knockback::Push>; 2],
        owner: PlayerId,
    ) -> (Option<MobKind>, bool) {
        let Some(mob) = self.mobs.get_mut(index) else { return (None, false) };
        if mob.allay.as_ref().is_some_and(|s| s.player == Some(owner)) {
            return (None, false);
        }
        // v1.0 gap Track 8d: a hit the hurt cooldown refuses (no harder than
        // the last within its first ten ticks) does nothing: `hurtServer`
        // returns false before blaming anyone (v1.10 Track 3: after the
        // kind's own entry, the guardian's stroll).
        mob.hurt_server_entry();
        mob.expect_hit(mob.blow.map_or("player_attack", |b| b.damage), Some(trident::Owner::Player(owner)));
        if mob.turns_hit_away(damage, true) {
            return (None, false);
        }
        mob.expect_hit(mob.blow.map_or("player_attack", |b| b.damage), Some(trident::Owner::Player(owner)));
        let kind = mob.kind;
        // v0.15 Track E: the killer a raid credits as a hero.
        mob.player_hit_by(owner);
        // `hurtServer`'s own push lands only with a full hit; the attack's
        // extra or sweep push with any hit that lands.
        let killed = mob.damage_knocked(damage, pushes[0], pushes[1].as_slice(), &mut self.rng);
        // The hit's attacker, for `Zombie.hurtServer`'s reinforcement call.
        if mob.reinforce_call.is_some() {
            mob.reinforce_call = Some(Some(owner));
        }
        self.warden_hurt(index, crate::world::vibration::EntityRef::Player(owner), true);
        self.nether_hurt(index, nether::Foe::Player(owner));
        self.hurt_by_player_target(index, owner);
        (killed.then_some(kind), true)
    }

    /// `Guardian.hurtServer` answers a direct player hit before the hurt
    /// cooldown check. Only swimming under move control retracts the spikes.
    fn guardian_spikes(&mut self, index: usize, owner: PlayerId) {
        let mob = &self.mobs[index];
        if matches!(mob.kind, MobKind::Guardian | MobKind::ElderGuardian) && !mob.move_ctl.moving {
            // A jab can land before the new guardian's first tick. Its
            // spikes answer even a refused hit, before damage assigns IDs.
            if mob.uid == 0 {
                self.ensure_mob_ids();
            }
            let guardian = trident::Owner::Mob(self.mobs[index].uid);
            self.pending_sounds.push(EntityEvent::PlayerSting {
                player: owner,
                damage: 2.0,
                cause: crate::simulation::damage::Cause::GUARDIAN_SPIKES.by(Some(guardian)),
                poison: 0,
            });
        }
    }

    /// A player's melee hit on mob `index` with `held`, Java's way: the
    /// weapon's damage plus `bonus` (strength), times 1.5 if `critical`,
    /// then the enchantment bonus for that mob; knockback and fire aspect
    /// apply, and a kill drops loot with looting. When `sweep` (a sword
    /// swung on the ground, not critical), mobs right next to
    /// the target and within three blocks of the player's feet take
    /// `1 + ratio * base damage` plus their own enchantment bonus.
    /// `sweep` supplies the player's feet when sweeping is allowed.
    /// Returns the kind killed, if it was.
    pub fn melee(
        &mut self,
        index: usize,
        dir: DVec3,
        held: Option<crate::inventory::Stack>,
        bonus: f32,
        critical: bool,
        sweep: Option<DVec3>,
    ) -> Option<MobKind> {
        self.melee_for(index, dir, held, bonus, critical, sweep, PlayerId::HOST)
    }

    /// A fully charged [`Entities::melee`] by player `owner`.
    #[allow(clippy::too_many_arguments)]
    pub fn melee_for(
        &mut self,
        index: usize,
        dir: DVec3,
        held: Option<crate::inventory::Stack>,
        bonus: f32,
        critical: bool,
        sweep: Option<DVec3>,
        owner: PlayerId,
    ) -> Option<MobKind> {
        let (behind, yaw) = self.attacker_behind(index, dir);
        let hit = PlayerMelee {
            held,
            bonus,
            strength: 1.0,
            critical,
            sprint_knockback: false,
            origin: sweep.unwrap_or(behind),
            yaw,
            sweep: sweep.is_some(),
            owner,
            smash: 0.0,
            armor_effectiveness: 0.0,
            pitch: 0.0,
            sweep_ratio: None,
        };
        self.player_melee(index, hit)
    }

    /// A player's melee hit following Java `Player.attack`: the base
    /// damage is scaled by `0.2 + 0.8 * strength^2` and the enchantment bonus
    /// by `strength`. Without a session, use the default attack knockback
    /// attribute with the weapon and sprint bonuses.
    pub fn player_melee(&mut self, index: usize, hit: PlayerMelee) -> Option<MobKind> {
        self.player_melee_landed(index, hit).0
    }

    /// v1.0 second gap round R3: [`Entities::player_melee`], also returning
    /// whether the target's `hurtServer` took the hit (`Player.attack`'s
    /// `wasHurt`): false when the mob was already dead, refused it (the hurt
    /// cooldown, a charging Wither, an allay hit by its own player), which
    /// plays `entity.player.attack.nodamage` instead of the attack sounds.
    pub fn player_melee_landed(&mut self, index: usize, hit: PlayerMelee) -> (Option<MobKind>, bool) {
        let level = crate::mining::weapon_extras(hit.held).0;
        let extra = crate::knockback::attack_strength(0.0, u32::from(level), hit.sprint_knockback);
        self.player_melee_as(index, hit, false, extra)
    }

    /// The session supplies the same extra push it uses for attacker slowdown.
    pub(crate) fn player_melee_as(
        &mut self,
        index: usize,
        hit: PlayerMelee,
        creative: bool,
        extra: f32,
    ) -> (Option<MobKind>, bool) {
        let Some(m) = self.mobs.get_mut(index) else { return (None, false) };
        if m.flags.has(flags::Flag::Invulnerable) && !creative {
            return (None, false);
        }
        if creative {
            m.hit_cause = Some(flags::creative_attack(hit.owner));
        }
        let result = self.melee_hit(index, hit, creative, extra);
        if creative {
            self.mobs[index].hit_cause = None;
        }
        result
    }

    fn melee_hit(&mut self, index: usize, hit: PlayerMelee, creative: bool, extra: f32) -> (Option<MobKind>, bool) {
        use crate::enchant::Enchantment;
        let PlayerMelee {
            held,
            bonus,
            strength,
            critical,
            sprint_knockback: _,
            origin,
            yaw,
            sweep,
            owner,
            smash,
            armor_effectiveness,
            pitch,
            sweep_ratio,
        } = hit;
        let Some(target) = self.mobs.get(index).filter(|m| m.alive()) else { return (None, false) };
        if target.allay.as_ref().is_some_and(|s| s.player == Some(owner)) {
            return (None, false);
        }
        let (kind, pos, shape) = (target.kind, target.pos, target.shape());
        // `Player.attack`: the item's `getAttackDamageBonus` (the mace's smash)
        // joins after the charge scaling and before the critical multiplier.
        let base = ((crate::mining::attack_damage(held.map(|s| s.item)) + bonus).max(0.0)
            * (0.2 + strength * strength * 0.8)
            + smash)
            * if critical { 1.5 } else { 1.0 };
        let enchants = held.map_or(Default::default(), |s| s.active_enchants());
        let magic = crate::weapons::melee_enchantment_bonus(enchants, kind);
        let damage = base + magic * strength;
        let fire = crate::mining::weapon_extras(held).1;
        // Fire Aspect is a post-attack effect: a hit `hurtServer` refuses
        // (the hurt cooldown, v1.0 gap Track 8d) sets nothing alight.
        // v1.13 Track 5: nor does a hit a mod refuses do anything else.
        let blow = if smash > 0.0 { "mace_smash" } else { "player_attack" };
        if self.mobs[index].refused_by_mods(damage, blow, Some(trident::Owner::Player(owner))) {
            return (None, false);
        }
        let landed = !self.mobs[index].refuses_hit_itself(damage);
        if fire > 0.0 && landed {
            self.mobs[index].ignite(fire);
        }
        self.animals_owner_attack(index, owner);
        self.guardian_spikes(index, owner);
        let old_health = self.mobs[index].health;
        // v0.16 Track D: a sulfur cube with a block takes the hit only as
        // its archetype's angled knockback (`SulfurCube.hurtServer` and
        // `knockback`, from `dealDefaultKnockback`).
        if self.mobs[index].sulfur_has_block() {
            let (sy, cy) = (-yaw).to_radians().sin_cos();
            let (sp, cp) = pitch.to_radians().sin_cos();
            let look = DVec3::new(f64::from(sy * cp), f64::from(-sp), f64::from(cy * cp));
            let eye = origin + DVec3::Y * crate::player::EYE_HEIGHT;
            let m = &mut self.mobs[index];
            m.player_hit_by(owner);
            m.sulfur_knockback(eye, look, origin, damage, origin.x - pos.x, origin.z - pos.z);
            if landed && extra > 0.0 {
                // `SulfurCube.knockback` scales an effect's push by a quarter of its power.
                m.sulfur_push(eye, look, origin, damage.sqrt() * (extra * 0.25), crate::knockback::facing_vector(yaw));
            }
            self.sulfur_sound(sulfur_cube::Cue::Hit, pos);
            return (None, landed);
        }
        let hit = crate::knockback::Hit::melee(origin, pos, yaw, extra);
        self.mobs[index].blow = Some(crate::session::events::Blow {
            weapon: held,
            ..crate::session::events::Blow::new(if smash > 0.0 { "mace_smash" } else { "player_attack" }, "player")
        });
        self.mobs[index].armor_effectiveness = armor_effectiveness;
        let (killed, _) = self.hurt_by_player(index, damage, &hit.pushes, owner);
        self.mobs[index].armor_effectiveness = 0.0;
        if self.mobs[index].health < old_health {
            self.player_hurt_mob(index, owner, killed.is_some());
            self.bane_slowness(index, enchants);
        }
        if self.mobs[index].health < old_health {
            for effect in [
                critical.then_some(crate::particles::Kind::Crit),
                (magic > 0.0).then_some(crate::particles::Kind::MagicCrit),
            ]
            .into_iter()
            .flatten()
            {
                let mut burst = crate::particles::Burst::new(effect, pos + DVec3::Y * shape.height * 0.5, 32);
                burst.spread = DVec3::new(shape.half_width * 0.5, shape.height * 0.25, shape.half_width * 0.5);
                burst.velocity = self.mobs[index].vel / 20.0;
                self.particles.push(crate::particles::Request::Tracking(burst));
            }
        }
        if let Some(kind) = killed {
            self.drop_loot_with_fire(
                kind,
                pos,
                enchants.level(Enchantment::Looting),
                self.mobs[index].burning || fire > 0.0,
                true,
            );
        }
        let sword = held.and_then(|s| s.item.as_tool()).is_some_and(|(k, _)| k == crate::item::ToolKind::Sword);
        // `doSweepAttack` runs only after a hit `hurtOrSimulate` took.
        if sweep && sword && landed {
            let target_box = self.mobs[index].aabb();
            self.player_sweep_as(
                target_box,
                Some(index),
                PlayerSweep { held, base, strength, origin, yaw, owner, ratio: sweep_ratio },
                creative,
            );
        }
        (killed, landed)
    }

    /// `Player.doSweepAttack` around the box of the entity a player's sword
    /// hit (a mob, or since v1.0 second gap round R3 a minecart, an End
    /// crystal or a dragon part): every living mob but the target (`exclude`)
    /// whose box meets the target's grown by (1, 0.25, 1) and whose feet are
    /// within three blocks of the attacker takes `1 + ratio * base` plus its
    /// own enchantment bonus, scaled by the charge, then the hurt push and the
    /// sweep's 0.4 push along the attacker's facing; Fire Aspect and the
    /// other post-attack effects follow only a hit the mob took.
    /// `creative` is the attacker's damage exemption.
    pub fn player_sweep_as(
        &mut self,
        target_box: (DVec3, DVec3),
        exclude: Option<usize>,
        sweep: PlayerSweep,
        creative: bool,
    ) {
        use crate::enchant::Enchantment;
        use crate::knockback::{Push, SWEEP_RANGE_SQR, SWEEP_STRENGTH, in_sweep_box, sweep_damage};
        let PlayerSweep { held, base, strength, origin, yaw, owner, ratio } = sweep;
        let enchants = held.map_or(Default::default(), |s| s.active_enchants());
        let fire = crate::mining::weapon_extras(held).1;
        let level = u32::from(enchants.level(Enchantment::SweepingEdge));
        let near: Vec<usize> = (0..self.mobs.len())
            .filter(|&i| {
                let m = &self.mobs[i];
                Some(i) != exclude
                    && (creative || !m.flags.has(flags::Flag::Invulnerable))
                    && m.allay.as_ref().is_none_or(|s| s.player != Some(owner))
                    && m.alive()
                    && in_sweep_box(target_box, m.aabb())
                    && m.pos.distance_squared(origin) < SWEEP_RANGE_SQR
            })
            .collect();
        for i in near {
            let bonus = crate::weapons::melee_enchantment_bonus(enchants, self.mobs[i].kind);
            let damage = match ratio {
                Some(ratio) => crate::knockback::sweep_damage_at(base, ratio, bonus, strength),
                None => sweep_damage(base, level, bonus, strength),
            };
            if creative {
                self.mobs[i].hit_cause = Some(flags::creative_attack(owner));
            }
            if self.mobs[i].refused_by_mods(damage, "player_attack", Some(trident::Owner::Player(owner))) {
                self.mobs[i].hit_cause = None;
                continue;
            }
            if fire > 0.0 && !self.mobs[i].refuses_hit_itself(damage) {
                self.mobs[i].ignite(fire);
            }
            // `hurtServer`'s push away from the attacker, then the sweep's along its facing.
            let pushes = [Some(Push::hurt(origin, self.mobs[i].pos)), Some(Push::facing(SWEEP_STRENGTH, yaw))];
            let old_health = self.mobs[i].health;
            let (killed, _) = self.hurt_by_player(i, damage, &pushes, owner);
            if creative {
                self.mobs[i].hit_cause = None;
            }
            // The sweep hurts with the player's damage source, so swept mobs
            // retaliate and remember it like the main target.
            if self.mobs[i].health < old_health {
                self.player_hurt_mob(i, owner, killed.is_some());
                self.bane_slowness(i, enchants);
            }
            if let Some(kind) = killed {
                let at = self.mobs[i].pos;
                self.drop_loot_with_fire(
                    kind,
                    at,
                    enchants.level(Enchantment::Looting),
                    self.mobs[i].burning || fire > 0.0,
                    true,
                );
            }
        }
    }

    /// `bane_of_arthropods`' `post_attack` effect on a direct hit: a mob in
    /// `#sensitive_to_bane_of_arthropods` gets Slowness IV for a uniform
    /// 1.5 to 1.5 + 0.5 per level above I seconds (`ApplyMobEffect`).
    fn bane_slowness(&mut self, index: usize, enchants: crate::enchant::Enchants) {
        let level = enchants.level(crate::enchant::Enchantment::BaneOfArthropods);
        let m = &mut self.mobs[index];
        if level == 0 || m.kind.enchant_target() != crate::enchant::Creature::Arthropod || !m.alive() {
            return;
        }
        let max = 1.5 + 0.5 * f32::from(level - 1);
        let seconds = self.rng.next_f32() * (max - 1.5) + 1.5;
        m.effects.add(crate::simulation::effects::Effect::Slowness, 3, (seconds * 20.0).round() as u32);
    }

    /// What a player's hit that hurt mob `index` leaves behind: villager
    /// gossip, and wild wolves, unbuilt iron golems and llamas turning on them.
    fn player_hurt_mob(&mut self, index: usize, owner: PlayerId, killed: bool) {
        self.note_villager_hurt(index, owner, killed);
        // R11: a wolf answers through its `HurtByTargetGoal` (`mob::wolf`);
        // v1.2 Track 2: an iron golem through its own (`mob::hostile::golem`).
        // R11c: llamas and trader llamas answer through their
        // `LlamaHurtByTargetGoal` (`mob::llama`); a wandering trader's trader
        // llamas through `TraderLlamaDefendWanderingTraderGoal`.
        self.player_hurts = self.player_hurts.wrapping_add(1);
        let stamp = self.player_hurts;
        let m = &mut self.mobs[index];
        m.llama_hurt_by(mob::goals::Foe::Player(owner), stamp);
        if m.kind == MobKind::WanderingTrader
            && let Some(id) = m.villager.as_ref().map(|v| v.id)
        {
            self.trader_hurt_by.insert(id, (mob::goals::Foe::Player(owner), stamp));
        }
        let m = &mut self.mobs[index];
        // `AbstractNautilus.hurtServer` → `NautilusAi.setAngerTarget` for 400 ticks.
        if let Some(s) = m.nautilus.as_mut() {
            s.anger = Some((owner, nautilus::ANGER_DURATION));
        }
    }

    /// Hitting one zombified piglin angers every one nearby at `player`
    /// (`HurtByTargetGoal.alertOthers` sets only those without a target).
    pub(super) fn anger_piglins(&mut self, at: DVec3, player: PlayerId) {
        for m in &mut self.mobs {
            if m.kind == MobKind::ZombifiedPiglin && m.pos.distance_squared(at) < 32.0 * 32.0 {
                m.anger(mob::PIGLIN_ANGER_TIME);
                if m.pos == at || m.angry_player.is_none() {
                    m.angry_player = Some(player);
                    m.neutral_universal = false;
                }
            }
        }
    }
}

/// v1.0 second gap round R3: a player's sword sweep; see
/// [`Entities::player_sweep_as`].
#[derive(Clone, Copy, Debug)]
pub struct PlayerSweep {
    pub held: Option<crate::inventory::Stack>,
    /// The hit's charge-scaled base damage (`Player.attack`'s `baseDamage`).
    pub base: f32,
    /// Attack-strength charge, 0..=1.
    pub strength: f32,
    /// The attacker's feet.
    pub origin: DVec3,
    /// The attacker's Java yaw in degrees.
    pub yaw: f32,
    pub owner: PlayerId,
    /// v1.8 Track 6: the `sweeping_damage_ratio` `/attribute` changed
    /// (`None`: the held weapon's Sweeping Edge).
    pub ratio: Option<f32>,
}

/// A player's melee hit on a mob; see [`Entities::player_melee`].
#[derive(Clone, Copy, Debug)]
pub struct PlayerMelee {
    pub held: Option<crate::inventory::Stack>,
    /// Strength/Weakness attack-damage change.
    pub bonus: f32,
    /// Attack-strength charge, 0..=1.
    pub strength: f32,
    pub critical: bool,
    pub sprint_knockback: bool,
    /// The attacker's feet position (the source of `hurtServer`'s knockback and the sweep's range).
    pub origin: DVec3,
    /// The attacker's Java yaw in degrees, the direction of the attack knockback.
    pub yaw: f32,
    /// Whether `Player.isSweepAttack` holds, for a sword.
    pub sweep: bool,
    pub owner: PlayerId,
    /// The held item's `getAttackDamageBonus` (the mace's smash), added
    /// after the charge scaling and before the critical multiplier.
    pub smash: f32,
    /// The weapon's armor-effectiveness change (Breach), applied to this hit.
    pub armor_effectiveness: f32,
    /// The attacker's Java pitch in degrees (positive looks down): a sulfur
    /// cube with a block takes its knockback along the attacker's aim.
    pub pitch: f32,
    /// v1.8 Track 6: see [`PlayerSweep::ratio`].
    pub sweep_ratio: Option<f32>,
}

/// No player is closer than [`SPAWN_MIN_DIST`] to `pos`, and `pos` is not
/// within 24 blocks of the world spawn point.
/// Java's minimum distance of natural spawns from the world spawn point.
pub const SPAWN_POINT_MIN_DIST: f64 = 24.0;

/// The spawn-point half of Java's
/// `NaturalSpawner.isRightDistanceToPlayerAndSpawnPoint`:
/// `spawn.closerToCenterThan(pos, 24.0)`, i.e. the squared distance from the
/// spawn block's centre (each axis + 0.5) to `pos` is strictly below 24².
pub fn near_world_spawn(world_spawn: Option<IVec3>, pos: DVec3) -> bool {
    world_spawn.is_some_and(|s| {
        (s.as_dvec3() + DVec3::splat(0.5)).distance_squared(pos) < SPAWN_POINT_MIN_DIST * SPAWN_POINT_MIN_DIST
    })
}

/// The places of a list of `all`, in two runs around the one `at`.
fn all_but(at: Option<usize>, all: usize) -> [std::ops::Range<usize>; 2] {
    at.map_or([0..all, 0..0], |i| [0..i.min(all), (i + 1).min(all)..all])
}

/// The Nether spawn-cost key of `kind`, if it has one.
fn nether_mob(kind: MobKind) -> Option<crate::world::nether_biome::NetherMob> {
    use crate::world::nether_biome::NetherMob;
    Some(match kind {
        MobKind::ZombifiedPiglin => NetherMob::ZombifiedPiglin,
        MobKind::Ghast => NetherMob::Ghast,
        MobKind::MagmaCube => NetherMob::MagmaCube,
        MobKind::Enderman => NetherMob::Enderman,
        MobKind::Skeleton => NetherMob::Skeleton,
        MobKind::Piglin => NetherMob::Piglin,
        MobKind::Hoglin => NetherMob::Hoglin,
        MobKind::Strider => NetherMob::Strider,
        _ => return None,
    })
}

/// The biome with the spawn costs at `p`, if one of the Nether's is there:
/// in the Nether, or in an Overworld made of one.
fn cost_biome<W: MobWorld + ?Sized>(world: &W, p: IVec3) -> Option<crate::world::nether_biome::NetherBiome> {
    world.nether_biome_at(p).or_else(|| world.cave_biome(p).nether())
}

/// Java's `SpawnState` `PotentialCalculator`: the position and charge of
/// every non-persistent mob whose biome has a spawn cost for its type,
/// read once per spawn pass and extended as mobs spawn.
#[derive(Default)]
pub(crate) struct NetherPotential {
    charges: Vec<(IVec3, f64)>,
    /// How many of `Entities::mobs` `charges` has read.
    seen: usize,
}

impl NetherPotential {
    pub(crate) fn invalidate(&mut self) {
        self.charges.clear();
        self.seen = 0;
    }

    fn extend<W: MobWorld + ?Sized>(&mut self, world: &W, mobs: &[Mob]) {
        if mobs.len() < self.seen {
            self.invalidate();
        }
        for m in &mobs[self.seen..] {
            if m.persistent {
                continue;
            }
            let p = m.pos.floor().as_ivec3();
            if let Some(cost) = nether_mob(m.kind).and_then(|mob| cost_biome(world, p)?.spawn_cost(mob)) {
                self.charges.push((p, cost.charge));
            }
        }
        self.seen = mobs.len();
    }
}

impl Entities {
    /// Java's `NaturalSpawner.SpawnState.canSpawn` spawn-cost test. Every
    /// non-persistent mob whose biome has a cost for its type contributes
    /// `charge / distance` to the potential at `at`; a new mob with a cost of
    /// its own may spawn only if its charge times that potential stays within
    /// the biome's energy budget. This is what spaces out soul sand valley
    /// skeletons, ghasts, endermen and striders (and warped forest endermen).
    pub(super) fn nether_cost_allows_in<W: MobWorld + ?Sized>(
        &self,
        world: &W,
        potential: &mut NetherPotential,
        kind: MobKind,
        at: IVec3,
    ) -> bool {
        let Some(cost) = nether_mob(kind).and_then(|mob| cost_biome(world, at)?.spawn_cost(mob)) else { return true };
        potential.extend(world, &self.mobs);
        let mut total = 0.0;
        for &(p, charge) in &potential.charges {
            let d = p - at;
            let d2 = f64::from(d.x).powi(2) + f64::from(d.y).powi(2) + f64::from(d.z).powi(2);
            total += if d2 == 0.0 { f64::INFINITY } else { charge / d2.sqrt() };
        }
        total * cost.charge <= cost.energy_budget
    }

    #[cfg(test)]
    fn nether_cost_allows<W: MobWorld + ?Sized>(&self, world: &W, kind: MobKind, at: IVec3) -> bool {
        self.nether_cost_allows_in(world, &mut NetherPotential::default(), kind, at)
    }
}

#[cfg(test)]
mod tests {
    use super::mob::{Ai, is_cliff};
    use super::projectile_tick::ProjectileTick;
    use super::*;
    use crate::physics::test_util::Grid;

    impl MobWorld for Grid {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(self.floor_y - 1)
        }
        fn exposed(&self, p: IVec3) -> bool {
            p.y >= self.floor_y
        }
        /// WORLD_SURFACE counts explicit non-air blocks such as glass roofs.
        fn world_surface(&self, x: i32, z: i32) -> Option<i32> {
            Some(self.surface_height(x, z))
        }
    }

    #[test]
    fn grid_world_surface_tracks_roof_edits_per_column() {
        let mut grid = Grid::flat(41);
        let roof = IVec3::new(-2, 60, 3);
        assert_eq!(grid.world_surface(-2, 3), Some(40));
        grid.set(roof, Block::GLASS);
        grid.set(roof - IVec3::Y * 5, Block::STONE);
        grid.set(roof + IVec3::X + IVec3::Y, Block::STONE);
        assert_eq!(grid.world_surface(-2, 3), Some(60));
        assert_eq!(grid.surface(-2, 3), Some(40));
        grid.set(roof, Block::AIR);
        assert_eq!(grid.world_surface(-2, 3), Some(55));
        grid.set(roof - IVec3::Y * 5, Block::AIR);
        grid.set(roof - IVec3::Y * 30, Block::STONE);
        assert_eq!(grid.world_surface(-2, 3), Some(40));
        assert_eq!(grid.world_surface(-1, 3), Some(61));
    }

    #[test]
    fn mob_heightmaps_require_a_complete_column_and_a_matching_block() {
        use crate::world::{heightmap::Heightmap::MotionBlockingNoLeaves, redstone_order::flags::STRICT};

        let column = glam::IVec2::new(-1, 0);
        let mut w = crate::world::lighting::flat_test_world([column], crate::world::chunk::WORLD_MIN_Y - 1);
        let bottom = IVec3::new(-2, w.min_y(), 3);
        let ground = |w: &World| w.loaded_heightmap(MotionBlockingNoLeaves, bottom.x, bottom.z);
        assert_eq!(ground(&w), None);
        assert!(w.edit_exact_flags(bottom, Block::GLASS, STRICT));
        let canopy = bottom.with_y(220);
        assert!(w.edit_exact_flags(canopy, Block::LEAVES, STRICT));
        assert_eq!(ground(&w), Some(bottom.y + 1));
        assert_eq!(w.motion_blocking_height(-2, 3), 221);
        assert!(w.edit_exact_flags(canopy, Block::LEAVES.with_water(true), STRICT));
        assert_eq!(ground(&w), Some(221));
        w.unload_test_column(column);
        assert_eq!(ground(&w), None);
        let chunk = crate::world::chunk::chunk_of(bottom);
        w.insert_chunk(chunk, World::flat_test_chunk(chunk.y, bottom.y), true);
        assert_eq!(w.heightmap(MotionBlockingNoLeaves, -2, 3), bottom.y + 1);
        assert_eq!(ground(&w), None, "the floor alone cannot rule out a higher roof");
        assert_eq!(w.motion_blocking_height(-2, 3), w.min_y());
    }

    /// v1.0 final F8: a named creeper gone in its own blast is still named
    /// by its custom name (Java's `DamageSource` holds the creeper), no
    /// longer alive, and forgotten after [`DEPARTED_MEMORY`]; the dragon's
    /// uid names the Ender Dragon.
    #[test]
    fn a_departed_attacker_keeps_its_name_for_the_message() {
        let world = Grid::flat(0);
        let mut e = Entities::new(3);
        e.spawn(MobKind::Creeper, DVec3::new(0.5, 0.0, 0.5));
        let uid = 42;
        e.mobs[0].uid = uid;
        e.mobs[0].name = crate::inventory::StackName::new("Boom").unwrap();
        e.mobs[0].health = 0.0;
        e.mobs[0].dying = Some(mob::DEATH_TIME);
        let c = ctx(DVec3::new(0.5, 0.0, 0.5));
        e.update(0.05, &world, &c);
        assert!(e.mobs.iter().all(|m| m.uid != uid), "gone");
        let a = e.attacker(uid).expect("remembered");
        assert_eq!((a.name.as_str(), a.alive), ("Boom", false));
        for _ in 0..((DEPARTED_MEMORY / 0.5) as usize + 1) {
            e.update(0.5, &world, &c);
        }
        assert_eq!(e.attacker(uid), None);
        let dragon = e.attacker(dragon::DRAGON_UID).unwrap();
        assert_eq!((dragon.name.as_str(), dragon.alive), ("Ender Dragon", false), "no dragon about");
    }

    fn ctx(player: DVec3) -> Ctx {
        Ctx::overworld(vec![Target::new(PlayerId::HOST, player, false)], 1.0)
    }

    #[test]
    fn spawned_monster_gear_follows_the_local_difficulty() {
        use crate::simulation::difficulty::Difficulty;
        let armored = |difficulty: Difficulty, clock: i64| {
            let mut e = Entities::new(11);
            e.difficulty = difficulty;
            e.clock_time = clock;
            e.moon_brightness = 1.0;
            for _ in 0..4000 {
                e.spawn(MobKind::Zombie, DVec3::new(0.5, 10.0, 0.5));
            }
            e.mobs.iter().filter(|m| m.equipment.worn().iter().any(Option::is_some)).count()
        };
        assert_eq!(armored(Difficulty::Normal, 0), 0, "effective difficulty 1.5 is below Java's threshold");
        assert_eq!(armored(Difficulty::Peaceful, 10_000_000), 0);
        // Hard at the start: 3 * 0.75 = 2.25, a special multiplier of 0.125.
        let hard = armored(Difficulty::Hard, 0) as f64 / 4000.0;
        assert!((hard - 0.15 * 0.125).abs() < 0.008, "{hard}");
        let late = armored(Difficulty::Normal, 10_000_000) as f64 / 4000.0;
        assert!((late - 0.15 * 0.25).abs() < 0.01, "{late}");
    }

    #[test]
    fn cube_spawn_sizes_lean_large_with_the_local_difficulty() {
        use crate::simulation::difficulty::Difficulty;
        // `AbstractCubeMob.setSpawnSize`: sizes 1/2/4 at 1/3 each with a zero
        // special multiplier; one half chance of growing a step at 1.0 makes
        // them 1/6, 1/3 and 1/2.
        let shares = |difficulty: Difficulty, clock: i64| {
            let mut e = Entities::new(11);
            e.difficulty = difficulty;
            e.clock_time = clock;
            for _ in 0..1200 {
                e.spawn(MobKind::Slime, DVec3::new(0.5, 10.0, 0.5));
            }
            [1, 2, 4].map(|size| e.mobs.iter().filter(|m| m.size == size).count() as f64 / 1200.0)
        };
        let fresh = shares(Difficulty::Normal, 0);
        for share in fresh {
            assert!((share - 1.0 / 3.0).abs() < 0.05, "{fresh:?}");
        }
        let late = shares(Difficulty::Hard, 10_000_000);
        for (share, expected) in late.into_iter().zip([1.0 / 6.0, 1.0 / 3.0, 0.5]) {
            assert!((share - expected).abs() < 0.05, "{late:?}");
        }
    }

    #[test]
    fn cave_spider_poison_matches_difficulty_and_target_id() {
        use crate::simulation::{difficulty::Difficulty, effects::Effect};
        for (difficulty, ticks) in [(Difficulty::Easy, 0), (Difficulty::Normal, 140), (Difficulty::Hard, 300)] {
            let mut e = Entities::new(1);
            e.spawn(MobKind::CaveSpider, DVec3::new(0.5, 10.0, 0.5));
            let mut c = ctx(DVec3::new(100.0, 10.0, 0.5));
            c.daylight = 0.0;
            // R12d: the spider reads the light at its eyes (the night's sky).
            c.spawn_light = crate::simulation::lighting::SpawnLight::NIGHT;
            c.players.push(Target::new(PlayerId(2), DVec3::new(1.0, 10.0, 0.5), true));
            // R12c: the spider's target goal rolls one full update in five
            // (`reducedTickDelay(10)`) before it bites, so give it a few.
            let mut events = Vec::new();
            for _ in 0..60 {
                events = e.update_difficulty(0.05, &Grid::flat(10), &c, difficulty);
                if events.iter().any(|e| matches!(e, EntityEvent::PlayerHit { .. })) {
                    break;
                }
            }
            let poison = events.iter().find(|e| matches!(e, EntityEvent::PlayerEffect { .. }));
            assert_eq!(
                poison.copied(),
                (ticks > 0).then_some(EntityEvent::PlayerEffect {
                    player: PlayerId(2),
                    effect: Effect::Poison,
                    amplifier: 0,
                    ticks
                })
            );
            assert_eq!(e.mobs[0].health, 12.0);
        }
    }

    #[test]
    fn husks_inflict_hunger_and_zombie_variants_follow_biome_rules() {
        use crate::simulation::{difficulty::Difficulty, effects::Effect};
        // `Husk.doHurtTarget`: 140 ticks x the whole part of the effective local
        // difficulty. A new world is 0.75 x the difficulty id (0.75, 1.5, 2.25);
        // at full moon late in the world it reaches 1.125, 2.5 and 3.75.
        for (difficulty, clock, ticks) in [
            (Difficulty::Easy, 0, 0),
            (Difficulty::Normal, 0, 140),
            (Difficulty::Hard, 0, 280),
            (Difficulty::Easy, 10_000_000, 140),
            (Difficulty::Normal, 10_000_000, 280),
            (Difficulty::Hard, 10_000_000, 420),
        ] {
            let mut e = Entities::new(1);
            e.clock_time = clock;
            e.moon_brightness = 1.0;
            e.spawn(MobKind::Husk, DVec3::new(0.5, 10.0, 0.5));
            let mut c = ctx(DVec3::new(100.0, 10.0, 0.5));
            c.players.push(Target::new(PlayerId(2), DVec3::new(1.0, 10.0, 0.5), true));
            // The husk finds its target on Java's schedule (`chase`), then hits.
            let mut events = Vec::new();
            for _ in 0..200 {
                events.extend(e.update_difficulty(0.05, &Grid::flat(10), &c, difficulty));
                if events.iter().any(|ev| matches!(ev, EntityEvent::PlayerHit { .. })) {
                    break;
                }
            }
            let hunger = events.iter().find_map(|ev| match ev {
                EntityEvent::PlayerEffect { player: PlayerId(2), effect: Effect::Hunger, ticks, .. } => Some(*ticks),
                _ => None,
            });
            assert_eq!(hunger, (ticks > 0).then_some(ticks), "{difficulty:?} at {clock}");
        }
        assert!(!MobKind::Husk.burns_in_sun() && MobKind::Drowned.burns_in_sun());
        // About one in twenty zombies is a baby: `Zombie.BABY_DIMENSIONS`
        // (0.49 by 0.98, v1.0 gap Track 2e), 50% faster.
        let mut e = Entities::new(5);
        for _ in 0..2000 {
            e.spawn(MobKind::Zombie, DVec3::ZERO);
        }
        let babies = e.mobs.iter().filter(|m| m.baby).count();
        assert!((60..140).contains(&babies), "{babies}");
        let baby = e.mobs.iter().find(|m| m.baby).unwrap();
        assert_eq!(baby.shape().height, 0.98);
    }

    #[test]
    fn witches_throw_splash_potions_drink_when_hurt_and_resist_magic() {
        let world = Grid::flat(10);
        let mut c = ctx(DVec3::new(7.5, 10.0, 0.5));
        c.daylight = 0.0;
        c.players[0].targetable = true;
        let mut e = Entities::new(2);
        e.spawn(MobKind::Witch, DVec3::new(0.5, 10.0, 0.5));
        assert_eq!(MobKind::Witch.max_health(), 26.0);
        let mut hits = Vec::new();
        let mut nearest = f64::INFINITY;
        for _ in 0..400 {
            for ev in e.update(0.05, &world, &c) {
                if let EntityEvent::PlayerMagic { amount, .. } | EntityEvent::PlayerHit { damage: amount, .. } = ev {
                    hits.push(amount);
                }
                if let EntityEvent::PlayerEffect { ticks, .. } = ev {
                    hits.push(ticks as f32);
                }
            }
            nearest = nearest.min(e.mobs[0].pos.distance(DVec3::new(7.5, 10.0, 0.5)));
        }
        // R12d: `RangedAttackGoal` walks until it has seen its target for 5
        // ticks within 10 blocks, then holds; it never closes in to melee.
        assert!(nearest > 3.0, "witches stand off at range: {nearest}");
        assert!(!e.potions.is_empty() || !hits.is_empty(), "a potion was thrown");
        // Hurt witches drink healing.
        let mut e = Entities::new(2);
        e.spawn(MobKind::Witch, DVec3::new(0.5, 10.0, 0.5));
        e.mobs[0].health = 10.0;
        let far = ctx(DVec3::new(50.0, 10.0, 0.5));
        for _ in 0..120 {
            e.update(0.05, &world, &far);
        }
        assert!(e.mobs[0].health > 10.0, "{}", e.mobs[0].health);
        let drops: Vec<_> = (0..50).flat_map(|_| MobKind::Witch.drops(&mut Rng::new(4), 0)).collect();
        assert!(drops.iter().any(|d| d.0 == crate::item::Item::GLASS_BOTTLE || d.0 == crate::item::Item::SUGAR));
    }

    /// Java's `Witch.performRangedAttack` picks the potion from the target's
    /// distance, health and effects.
    /// Java's `FishingHook.onHitEntity`: the hook snags the first mob it
    /// touches, follows it at 80% of its height, and reeling pulls it in
    /// (and costs five uses of the rod).
    #[test]
    fn a_hook_snags_a_mob_and_reeling_pulls_it_toward_the_player() {
        let world = Grid::flat(10);
        let player = DVec3::new(0.5, 10.0, 0.5);
        let c = ctx(player);
        let mut e = Entities::new(3);
        e.spawn(MobKind::Cow, DVec3::new(0.5, 10.0, 6.5));
        e.mobs[0].persistent = true;
        e.update(0.05, &world, &c);
        let uid = e.mobs[0].uid;
        assert_ne!(uid, 0);
        e.cast_bobber(PlayerId::HOST, player + DVec3::Y * 1.62, DVec3::Z, 0, 0);
        let mut hooked = None;
        for _ in 0..60 {
            e.update(0.05, &world, &c);
            e.mobs[0].vel = DVec3::ZERO;
            hooked = e.bobbers.first().and_then(|b| b.hooked_mob());
            if hooked.is_some() {
                break;
            }
        }
        assert_eq!(hooked, Some(uid), "the cast flew into the cow");
        let (min, max) = e.mobs[0].aabb();
        let hook = e.bobbers[0].pos;
        assert!((hook.y - (min.y + (max.y - min.y) * 0.8)).abs() < 1e-9 && (hook.z - e.mobs[0].pos.z).abs() < 1e-9);
        let wear = e.reel(PlayerId::HOST, player, 0, &world, &mut Rng::new(1));
        assert_eq!(wear, Some(5));
        assert!(e.mobs[0].vel.z < -0.5, "pulled toward the owner: {:?}", e.mobs[0].vel);
        assert!(e.bobbers.is_empty());
    }

    #[test]
    fn witches_choose_potions_from_the_target_state() {
        use crate::simulation::effects::{Effect, Effects};
        let world = Grid::flat(10);
        let first_throw = |seed: u64, distance: f64, health: f32, have: &[Effect]| {
            let mut c = ctx(DVec3::new(0.5 + distance, 10.0, 0.5));
            c.daylight = 0.0;
            let mut effects = Effects::default();
            for &e in have {
                effects.add(e, 0, 600);
            }
            c.players[0].targetable = true;
            c.players[0].health = health;
            c.players[0].effects = effects.mask();
            let mut e = Entities::new(seed);
            e.spawn(MobKind::Witch, DVec3::new(0.5, 10.0, 0.5));
            e.mobs[0].effects.add(Effect::Speed, 0, 6000);
            // R12d: `RangedAttackGoal` throws when its `attackTime` (60 on
            // its first tick) runs out.
            for _ in 0..240 {
                e.update(0.05, &world, &c);
                if let Some(thrown) = e.potions.first() {
                    return thrown.potion.info().id;
                }
            }
            panic!("no throw")
        };
        assert_eq!(first_throw(1, 9.5, 20.0, &[]), "slowness");
        assert_eq!(first_throw(1, 9.5, 20.0, &[Effect::Slowness]), "poison");
        assert_eq!(first_throw(1, 9.5, 20.0, &[Effect::Slowness, Effect::Poison]), "harming");
        assert_eq!(first_throw(1, 6.0, 6.0, &[]), "harming", "low health skips poison");
        assert_eq!(first_throw(1, 6.0, 20.0, &[Effect::Poison]), "harming");
        let close: Vec<_> = (0..40).map(|seed| first_throw(seed, 2.0, 6.0, &[])).collect();
        assert!(close.contains(&"weakness") && close.contains(&"harming"), "{close:?}");
        assert!((0..40).all(|seed| first_throw(seed, 2.0, 6.0, &[Effect::Weakness]) == "harming"));
    }

    /// A witch with a far target drinks Swiftness (Java: 50% a tick beyond 11
    /// blocks); a burning one drinks Fire Resistance. R12e: the target
    /// within her 16-block follow range, which her target goal searches.
    #[test]
    fn witches_drink_swiftness_and_fire_resistance() {
        use crate::simulation::effects::Effect;
        let world = Grid::flat(10);
        let mut c = ctx(DVec3::new(14.5, 10.0, 0.5));
        c.daylight = 0.0;
        c.players[0].targetable = true;
        let mut e = Entities::new(5);
        e.spawn(MobKind::Witch, DVec3::new(0.5, 10.0, 0.5));
        for _ in 0..60 {
            e.update(0.05, &world, &c);
        }
        assert!(e.mobs[0].effects.has(Effect::Speed));
        assert_eq!(e.mobs[0].effects.get(Effect::Speed).map(|a| a.amplifier), Some(0));
        let mut e = Entities::new(5);
        e.spawn(MobKind::Witch, DVec3::new(0.5, 10.0, 0.5));
        e.mobs[0].burning = true;
        let far = ctx(DVec3::new(90.5, 10.0, 0.5));
        for _ in 0..120 {
            e.mobs[0].burning = true;
            e.update(0.05, &world, &far);
        }
        assert!(e.mobs[0].effects.has(Effect::FireResistance));
    }

    /// v0.18 Track 6: between ticks a mob is drawn turned and mid-stride as
    /// far as the frame is through the tick, and the simulation keeps its values.
    #[test]
    fn mobs_turn_and_walk_smoothly_between_ticks() {
        let mut e = Entities::new(5);
        e.spawn(MobKind::Pig, DVec3::new(6.5, 10.0, 0.5));
        e.mobs[0].yaw = 3.0;
        e.mobs[0].limb_amp = 0.0;
        e.snapshot_positions();
        // One tick turns it across the -pi/pi seam and starts it walking.
        e.mobs[0].set_pose_values([-3.0, 0.4, -0.2, 2.0, 1.0, 0.0, 0.0]);
        let half =
            e.mesh(&Default::default(), DVec3::new(0.0, 11.0, 0.0), glam::Vec3::X, 64.0, 0.0, 0.5).boxes().to_vec();
        assert_eq!(e.mobs[0].pose_values(), [-3.0, 0.4, -0.2, 2.0, 1.0, 0.0, 0.0], "the simulation keeps its pose");
        let mid = e.mobs[0].render_pose(0.5);
        assert!((mid[0] - std::f32::consts::PI).abs() < 1e-4, "the short way round: {}", mid[0]);
        // v1.0 gap Track 7: the walk position runs back by half the tick's
        // speed (`WalkAnimationState.position(partial)`).
        for (got, want) in mid[1..].iter().zip([0.2, -0.1, 1.5, 0.5, 0.0, 0.0]) {
            assert!((got - want).abs() < 1e-5, "{mid:?}");
        }
        // The same mob posed halfway, drawn at the end of its tick, looks the same.
        let mut f = Entities::new(5);
        f.spawn(MobKind::Pig, DVec3::new(6.5, 10.0, 0.5));
        f.mobs[0].set_pose_values(mid);
        f.snapshot_positions();
        let posed =
            f.mesh(&Default::default(), DVec3::new(0.0, 11.0, 0.0), glam::Vec3::X, 64.0, 0.0, 1.0).boxes().to_vec();
        assert_eq!(half.len(), posed.len());
        for (a, b) in half.iter().zip(&posed) {
            for (ra, rb) in a.rows.iter().zip(&b.rows) {
                assert!(ra.iter().zip(rb).all(|(x, y)| (x - y).abs() < 1e-4), "{ra:?} vs {rb:?}");
            }
        }
    }

    /// v1.14: a game at rest draws nothing between two places, shulker
    /// bullets, armor stands and dragons included.
    #[test]
    fn what_rests_was_where_it_is() {
        let mut e = Entities::new(5);
        let (was, at) = (DVec3::new(6.5, 10.0, 0.5), DVec3::new(7.5, 10.0, 0.5));
        e.shulker_bullets.push(shulker::Bullet::replica(at, was));
        e.decor.push(decor::Decor::deserialize("S,7,10,0,0,-,-,-,-").unwrap());
        (e.decor[0].previous_pos, e.decor[0].pos) = (was, at);
        e.wild_dragons.spawn(at, 0.0);
        e.wild_dragons.dragons[0].dragon.previous_pos = was;
        let before = |e: &Entities| {
            let dragon = e.wild_dragons.dragons[0].dragon.previous_pos;
            [e.shulker_bullets[0].previous_pos, e.decor[0].previous_pos, dragon]
        };
        assert_eq!(before(&e), [was; 3]);
        e.snapshot_positions();
        assert_eq!(before(&e), [at; 3]);
    }

    /// v1.14: `TickRateManager.isEntityFrozen`: in a frozen game a cart that
    /// was hit and a mob don't sway through one tick for ever, and a cart
    /// with a player aboard goes on.
    #[test]
    fn a_frozen_view_moves_only_what_carries_a_player() {
        let maps = crate::world::maps::MapStorage::default();
        let drawn = |ridden: bool, frozen: bool, alpha: f64| {
            let mut e = Entities::new(5);
            let at = DVec3::new(6.5, 10.0, 0.5);
            let mut cart = minecart::Minecart::new(3, minecart::CartKind::Rideable, at);
            (cart.hurt_time, cart.damage) = (8, 30.0);
            if ridden {
                cart.previous_pos = at - DVec3::X * 0.4;
                cart.rider = Some(PlayerId(4242));
            } else {
                e.spawn(MobKind::Blaze, at + DVec3::Z * 3.0);
            }
            e.minecarts.push(cart);
            e.frozen = frozen;
            let mesh = e.mesh(&maps, DVec3::Y * 10.0, Vec3::X, 100.0, 1.0, alpha);
            mesh.expanded().iter().map(|v| v.pos).collect::<Vec<_>>()
        };
        for ridden in [false, true] {
            assert_ne!(drawn(ridden, false, 0.2), drawn(ridden, false, 0.8), "a running game");
        }
        assert_eq!(drawn(false, true, 0.2), drawn(false, true, 0.8));
        assert_eq!(drawn(false, true, 0.2), drawn(false, false, 1.0));
        assert_eq!(drawn(true, true, 0.2), drawn(true, false, 0.2));
    }

    /// v1.0 gap Track 7: a dead mob is drawn at Java's `deathTime` 1 to 19
    /// (toppled over by 13.5) and is gone as that reaches 20; it shows red
    /// throughout, as a hit does for exactly ten ticks, including on skins.
    #[test]
    fn the_dead_topple_for_twenty_ticks_and_the_hurt_flash_ten() {
        let world = Grid::flat(10);
        let c = ctx(DVec3::new(40.5, 10.0, 0.5));
        let red = |e: &mut Entities| {
            let mesh = e.mesh(&Default::default(), DVec3::new(0.0, 11.0, -6.0), glam::Vec3::Z, 64.0, 0.0, 1.0);
            let boxes = mesh.skinned();
            assert!(!boxes.is_empty());
            assert!(boxes.iter().all(|b| b.light[2] == boxes[0].light[2]));
            boxes[0].light[2] == 255
        };
        let mut e = Entities::new(5);
        e.spawn(MobKind::Cow, DVec3::new(0.5, 10.0, 0.5));
        e.update(0.05, &world, &c);
        assert!(!red(&mut e));
        let mut rng = Rng::new(1);
        assert!(!e.mobs[0].damage(1.0, None, &mut rng), "not killed");
        let mut flash = 0;
        for _ in 0..12 {
            flash += usize::from(red(&mut e));
            e.update(0.05, &world, &c);
        }
        assert_eq!(flash, 10, "`hurtTime` 10 down to 1");

        e.mobs[0].health = 0.0;
        e.update(0.05, &world, &c);
        assert_eq!(e.mobs[0].dying, Some(0.0));
        for tick in 1..20 {
            e.update(0.05, &world, &c);
            assert_eq!(e.mobs.len(), 1, "still there at deathTime {tick}");
            assert!((e.mobs[0].death_ticks(0.0) - tick as f32).abs() < 1e-3);
            assert!(red(&mut e));
        }
        assert_eq!(motion::death_fall(e.mobs[0].death_ticks(1.0)), 1.0);
        e.update(0.05, &world, &c);
        assert!(e.mobs.is_empty(), "removed as deathTime reaches 20");
    }

    /// v0.18 Track 6: `--still-mobs` holds landed mobs where they are,
    /// facing the camera, and the update loop still moves on past them.
    #[test]
    fn still_mobs_land_then_hold_their_pose_facing_the_camera() {
        let mut e = Entities::new(5);
        e.spawn(MobKind::Pig, DVec3::new(0.5, 11.0, 0.5));
        e.spawn(MobKind::Zombie, DVec3::new(4.5, 10.0, 0.5));
        let camera = DVec3::new(2.5, 12.0, -8.0);
        e.still = Some(camera);
        let c = ctx(DVec3::new(2.5, 10.0, -8.0));
        for _ in 0..20 {
            e.snapshot_positions();
            e.update(0.05, &Grid::flat(10), &c);
        }
        let landed: Vec<DVec3> = e.mobs.iter().map(|m| m.pos).collect();
        assert!(e.mobs.iter().all(|m| m.on_ground && (m.pos.y - 10.0).abs() < 1e-3), "{landed:?}");
        for _ in 0..100 {
            e.snapshot_positions();
            e.update(0.05, &Grid::flat(10), &c);
        }
        for (m, was) in e.mobs.iter().zip(&landed) {
            assert_eq!(m.pos, *was, "{:?} held still", m.kind);
            let to = (camera - m.pos).normalize();
            let facing = DVec3::new(f64::from(m.yaw.cos()), 0.0, f64::from(m.yaw.sin()));
            assert!(facing.dot(DVec3::new(to.x, 0.0, to.z).normalize()) > 0.999, "{:?} faces the camera", m.kind);
            assert_eq!((m.limb_amp, m.head_yaw, m.burning), (0.0, 0.0, false));
        }
    }

    /// v1.14 Track 12: a still mob with a look holds it from the start:
    /// where it was put, turned as asked, in its state, landed or not.
    #[test]
    fn still_mobs_hold_the_looks_they_were_given() {
        let mut e = Entities::new(5);
        let camera = DVec3::new(2.5, 12.0, -8.0);
        e.still = Some(camera);
        let looks = [
            (MobKind::Panda, 10.0, "brown:sitting:side"),
            (MobKind::Panda, 10.0, "playful:rolling"),
            (MobKind::Armadillo, 10.0, "rolled"),
            (MobKind::Bat, 13.0, "resting"),
            (MobKind::Allay, 12.0, "holding:dancing:side"),
            (MobKind::HappyGhast, 20.0, "harness_red:ridden:ropes"),
        ];
        for (i, (kind, y, look)) in looks.iter().enumerate() {
            e.spawn(*kind, DVec3::new(0.5 + 6.0 * i as f64, *y, 0.5));
            e.ensure_mob_ids();
            let uid = e.mobs[i].uid;
            e.still_looks.push((uid, (*look).to_owned()));
        }
        let was: Vec<DVec3> = e.mobs.iter().map(|m| m.pos).collect();
        let c = ctx(DVec3::new(2.5, 10.0, -8.0));
        for _ in 0..60 {
            e.snapshot_positions();
            e.update(0.05, &Grid::flat(10), &c);
        }
        assert_eq!(e.mobs.iter().map(|m| m.pos).collect::<Vec<_>>(), was);
        let m = &e.mobs;
        assert!(m[0].panda.as_ref().unwrap().sitting && m[0].anim.sit == 1.0, "{:?}", m[0].anim);
        assert!(m[1].panda.as_ref().unwrap().rolling == 12 && m[1].anim.tumble == 1.0);
        assert_eq!(m[2].armadillo.as_ref().unwrap().pose, armadillo::SCARED);
        assert!(m[3].bat.as_ref().unwrap().resting && !m[3].on_ground);
        assert!(m[4].allay.as_ref().unwrap().dancing && m[4].allay.as_ref().unwrap().liked.is_some());
        assert_eq!((m[4].anim.hold, m[4].anim.o_hold), (5.0, 5.0));
        assert!(m[5].happy_ghast.as_ref().unwrap().ropes && m[5].mount.as_ref().unwrap().ridden());
        for (m, side) in m.iter().zip([true, false, false, false, true, false]) {
            let to = (camera - m.pos) * DVec3::new(1.0, 0.0, 1.0);
            let facing = DVec3::new(f64::from(m.yaw.cos()), 0.0, f64::from(m.yaw.sin())).dot(to.normalize());
            assert!((facing - f64::from(u8::from(!side))).abs() < 1e-3, "{:?}: {facing}", m.kind);
        }
    }

    #[test]
    fn wither_skeleton_hits_wither_and_drops_coal_bones_and_rare_skulls() {
        use crate::simulation::effects::Effect;
        let mut e = Entities::new(3);
        e.spawn(MobKind::WitherSkeleton, DVec3::new(0.5, 10.0, 0.5));
        let mut c = ctx(DVec3::new(1.0, 10.0, 0.5));
        c.players[0].targetable = true;
        c.daylight = 0.0;
        let events: Vec<_> = (0..200).flat_map(|_| e.update(0.05, &Grid::flat(10), &c)).collect();
        assert!(
            events.iter().any(|ev| matches!(ev, EntityEvent::PlayerEffect { effect: Effect::Wither, ticks: 200, .. }))
        );
        assert!(events.iter().any(|ev| matches!(ev, EntityEvent::PlayerHit { damage, .. } if *damage == 8.0)));
        assert!(MobKind::WitherSkeleton.fire_immune());
        assert_eq!(MobKind::WitherSkeleton.shape().height, 2.4);
        let mut rng = Rng::new(9);
        let skulls = (0..4000)
            .filter(|_| {
                MobKind::WitherSkeleton.drops(&mut rng, 0).iter().any(|d| d.0 == crate::item::Item::WITHER_SKULL)
            })
            .count();
        assert!((60..140).contains(&skulls), "about 2.5%: {skulls}");
        let looted = (0..4000)
            .filter(|_| {
                MobKind::WitherSkeleton.drops(&mut rng, 3).iter().any(|d| d.0 == crate::item::Item::WITHER_SKULL)
            })
            .count();
        assert!(looted > skulls * 3 / 2, "looting adds 1% per level: {looted}");
        assert!(
            spawning::spawn_list(
                &Fortressed(Grid::flat(41)),
                category::MobCategory::Monster,
                Dimension::Nether,
                IVec3::new(30, 41, 0),
                &[],
                None
            )
            .iter()
            .any(|s| s.mob.kind() == Some(MobKind::WitherSkeleton) && s.weight == 8)
        );
    }

    #[test]
    fn slime_sizes_split_without_loot_and_tiny_slimes_cannot_hurt() {
        let world = Grid::flat(10);
        let mut c = ctx(DVec3::new(1.0, 10.0, 0.5));
        c.players[0].targetable = true;
        c.daylight = 0.0;
        let mut e = Entities::new(7);
        e.spawn(MobKind::Slime, DVec3::new(0.5, 10.0, 0.5));
        e.mobs[0].set_size(1);
        assert_eq!(e.mobs[0].shape().height, 0.51);
        assert!(!e.update(0.05, &world, &c).iter().any(|e| matches!(e, EntityEvent::PlayerHit { .. })));
        e.mobs[0].set_size(4);
        assert_eq!(e.mobs[0].health, 16.0);
        assert_eq!(e.mobs[0].shape().height, 2.04);
        assert!(e.attack(0, DVec3::ZERO, 100.0).is_some());
        e.drop_loot(MobKind::Slime, e.mobs[0].pos);
        assert!(e.items.is_empty(), "large slimes do not drop slimeballs");
        e.mob_loot = false;
        e.mobs[0].dying = Some(mob::DEATH_TIME);
        e.update(0.05, &world, &c);
        assert!((2..=4).contains(&e.mobs.len()));
        assert!(e.mobs.iter().all(|m| m.size == 2 && m.health == 4.0));
    }

    /// v1.1 Track 3: a levitating mob follows `travelInAir` tick by tick:
    /// each tick it moves by the motion the last one left, then the motion
    /// eases toward 0.05 a tick per level (0.2 of the gap, 0.98 drag).
    #[test]
    fn a_levitating_mob_rises_by_java_s_per_tick_motion() {
        use crate::simulation::effects::Effect;
        let world = Grid::flat(10);
        let c = ctx(DVec3::new(40.0, 10.0, 0.5));
        let mut e = Entities::new(3);
        e.mobs.push(Mob::new(MobKind::Cow, DVec3::new(0.5, 10.0, 0.5), 0.0));
        e.update(0.05, &world, &c);
        e.mobs[0].effects.add(Effect::Levitation, 1, 400);
        e.mobs[0].vel = DVec3::ZERO;
        let mut y = e.mobs[0].pos.y;
        let mut motion = 0.0;
        for tick in 0..30 {
            e.mobs[0].ai = mob::Ai::Idle;
            e.update(0.05, &world, &c);
            let m = &e.mobs[0];
            y += motion;
            motion = (motion + (0.1 - motion) * 0.2) * f64::from(0.98_f32);
            assert!((m.pos.y - y).abs() < 1e-9, "tick {tick}: {} against {y}", m.pos.y);
            assert!((m.vel.y / 20.0 - motion).abs() < 1e-12, "tick {tick}");
        }
        assert!(e.mobs[0].pos.y > 11.0, "it rose");
    }

    /// v1.1 Track 3: `AbstractCubeMob.setSize` takes any size from 1 to
    /// 127, so a trial spawner's `Size: 2` slime is size 3 (9 health, a
    /// 1.53 box, 3 damage) and splits into size-1 slimes; slimes and magma
    /// cubes save Java's `Size` and reload at their size (they used to
    /// reload at size 1); a record from before keeps loading at size 1.
    #[test]
    fn a_size_three_slime_lives_splits_and_reloads_at_its_size() {
        let mut m = Mob::new(MobKind::Slime, DVec3::new(0.5, 10.0, 0.5), 0.0);
        m.set_size(3);
        assert_eq!((m.size, m.health, m.max_health()), (3, 9.0, 9.0));
        assert!((m.shape().height - 1.53).abs() < 1e-9);
        m.set_size(200);
        assert_eq!(m.size, 127, "`Mth.clamp(size, 1, 127)`");
        m.set_size(3);
        m.health = 7.0;
        let saved = nether::save_mob(&m);
        assert_eq!(saved["size"], 2, "Java's `Size`, one less");
        let back = nether::load_mob(&saved).unwrap();
        assert_eq!((back.size, back.health, back.max_health()), (3, 7.0, 9.0));
        let mut old = saved.clone();
        old.as_object_mut().unwrap().remove("size");
        assert_eq!(nether::load_mob(&old).unwrap().size, 1, "a record from before v1.1");
        let mut cube = Mob::new(MobKind::MagmaCube, DVec3::ZERO, 0.0);
        cube.set_size(4);
        assert_eq!(nether::load_mob(&nether::save_mob(&cube)).unwrap().size, 4);
        // It splits into two to four size-1 slimes.
        let world = Grid::flat(10);
        let c = ctx(DVec3::new(30.0, 10.0, 0.5));
        let mut e = Entities::new(7);
        e.mob_loot = false;
        e.mobs.push(Mob::new(MobKind::Slime, DVec3::new(0.5, 10.0, 0.5), 0.0));
        e.mobs[0].set_size(3);
        e.mobs[0].dying = Some(mob::DEATH_TIME);
        e.update(0.05, &world, &c);
        assert!((2..=4).contains(&e.mobs.len()), "{}", e.mobs.len());
        assert!(e.mobs.iter().all(|m| m.size == 1 && m.health == 1.0));
    }

    #[test]
    fn magma_cubes_hurt_when_tiny_and_only_larger_cubes_drop_cream() {
        let world = Grid::flat(10);
        let mut c = ctx(DVec3::new(1.0, 10.0, 0.5));
        c.players[0].targetable = true;
        c.daylight = 0.0;
        let mut e = Entities::new(7);
        e.spawn(MobKind::MagmaCube, DVec3::new(0.5, 10.0, 0.5));
        e.mobs[0].set_size(1);
        let events: Vec<_> = (0..200).flat_map(|_| e.update(0.05, &world, &c)).collect();
        assert!(events.iter().any(|e| matches!(e, EntityEvent::PlayerHit { damage: 3.0, .. })));
        e.attack(0, DVec3::ZERO, 100.0);
        e.drop_loot(MobKind::MagmaCube, e.mobs[0].pos);
        assert!(e.items.is_empty());
        assert!(MobKind::MagmaCube.fire_immune());
        assert_eq!(MobKind::MagmaCube.loot(), &[(crate::item::Item::MAGMA_CREAM, -2, 1)]);
        let mut seen = [false; 5];
        for _ in 0..48 {
            e.spawn(MobKind::MagmaCube, DVec3::ZERO);
            let m = e.mobs.last().unwrap();
            seen[m.size as usize] = true;
            assert_eq!(m.health, (m.size as f32).powi(2));
        }
        assert!(seen[1] && seen[2] && seen[4], "sizes 1, 2 and 4: {seen:?}");
    }

    #[test]
    fn ghasts_hover_shoot_and_credit_a_deflected_blast() {
        let world = Grid::flat(0);
        let mut e = Entities::new(4);
        e.spawn(MobKind::Ghast, DVec3::new(0.5, 40.0, 0.5));
        assert_eq!(e.mobs[0].health, 10.0);
        assert!(MobKind::Ghast.fire_immune());
        assert_eq!(
            MobKind::Ghast.loot(),
            &[(crate::item::Item::GUNPOWDER, 0, 2), (crate::item::Item::GHAST_TEAR, 0, 1)]
        );
        let hover =
            Ctx { players: vec![Target::new(PlayerId::HOST, DVec3::new(0.5, 40.0, 0.5), false)], ..night(DVec3::ZERO) };
        // `RandomFloatAroundGoal` floats it to spots up to 16 blocks away on
        // each axis, with no gravity.
        let mut lowest = f64::MAX;
        for _ in 0..600 {
            e.update(1.0 / 60.0, &world, &hover);
            lowest = lowest.min(e.mobs[0].pos.y);
        }
        assert!(lowest > 5.0, "flew without falling: {lowest}");
        assert!(e.mobs[0].pos.distance(DVec3::new(0.5, 40.0, 0.5)) > 1.0, "floats about");

        let mut e = Entities::new(5);
        e.spawn(MobKind::Ghast, DVec3::new(0.5, 40.0, 0.5));
        let hunt = night(DVec3::new(32.5, 40.0, 0.5));
        // Acquire (a one in five roll per selector update), then 20 ticks of charge.
        for _ in 0..240 {
            e.update(1.0 / 60.0, &world, &hunt);
            if !e.fireballs.is_empty() {
                break;
            }
        }
        assert!(e.fireballs.iter().any(|f| f.is_large()), "charged and shot");
        let ball = e.fireballs[0].pos;
        let heading = e.fireballs[0].heading().as_dvec3();
        let eye = ball + heading * 3.0;
        assert!(e.punch_fireball(eye, -heading, 6.0, PlayerId::HOST));
        assert!(e.fireballs[0].heading().dot((-heading).as_vec3()) > 0.9);

        let mut e = Entities::new(6);
        e.spawn(MobKind::Pig, DVec3::new(0.5, 10.0, 0.5));
        e.mobs[0].health = 1.0;
        e.explode(&world, DVec3::new(0.5, 10.9, 0.5), 3.0);
        assert!(!e.items.is_empty(), "a blast nobody is behind drops the loot");
        assert!(e.orbs.is_empty(), "but no experience");
        e.items.clear();
        e.spawn(MobKind::Pig, DVec3::new(4.5, 10.0, 0.5));
        e.mobs.last_mut().unwrap().health = 1.0;
        e.explode_by(&world, DVec3::new(4.5, 10.9, 0.5), 3.0, (true, true), None);
        assert!(!e.items.is_empty(), "a deflected blast drops the victim's loot");
        assert!(!e.orbs.is_empty(), "and its experience");
    }

    /// `FishingHook.retrieve` throws the catch at the player.
    #[test]
    fn a_catch_flies_to_the_angler() {
        let world = Grid::flat(1);
        let (angler, hook) = (DVec3::new(10.5, 1.0, 0.5), DVec3::new(0.5, 1.0, 0.5));
        let mut e = Entities::new(5);
        e.cast_bobber(PlayerId::HOST, hook, DVec3::X, 0, 0);
        e.bobbers[0].pos = hook;
        e.bobbers[0].biting = true;
        assert_eq!(e.reel(PlayerId::HOST, angler, 0, &world, &mut Rng::new(1)), Some(1));
        let mut catch = e.items[0];
        let per_tick = DVec3::new(1.0, 10f64.sqrt() * 0.08, 0.0);
        assert!((catch.vel / 20.0 - per_tick).length() < 1e-6, "{:?}", catch.vel);
        let came = (0..100).any(|_| {
            catch.update(0.05, &world);
            catch.touches_player(angler)
        });
        assert!(came, "it stopped at {:?}", catch.pos);
    }

    /// Runs one mob for `secs` at 60 Hz, forcing it to walk along +X.
    fn walk_east(world: &Grid, mut mob: Mob, secs: f64) -> Mob {
        let mut rng = Rng::new(1);
        let mut events = Vec::new();
        let c = ctx(DVec3::new(0.0, 100.0, 0.0));
        for _ in 0..(secs * 60.0) as usize {
            mob.ai = Ai::Wander;
            mob.ai_timer = 10.0;
            mob.move_yaw = 0.0;
            mob.update(1.0 / 60.0, world, &c, &mut rng, &mut events);
        }
        mob
    }

    #[test]
    fn giant_is_a_monster_without_zombie_traits_or_goals() {
        let kind = MobKind::Giant;
        assert_eq!((MobKind::Frostbite.lan_index(), kind.lan_index(), kind as usize), (88, 89, 89));
        assert_eq!(MobKind::from_lan_index(89), Some(kind));
        assert!(kind.is_hostile() && kind.despawns_in_peaceful());
        assert!(!kind.is_zombie() && !kind.burns_in_sun());
        assert_ne!(kind.creature(), crate::enchant::Creature::Undead);
        assert_eq!((mob::goals::movement_speed(kind), kind.melee().0), (0.5, 50.0));
        assert_eq!(minecart::riding_offset(kind), -3.75);

        let world = Grid::flat(10);
        let at = DVec3::new(0.0, 10.0, 0.0);
        let c = ctx(at + DVec3::X * 2.5);
        let mut e = Entities::new(3);
        e.spawn(kind, at);
        let yaw = e.mobs[0].yaw;
        let zombie = Mob::new(MobKind::Zombie, at, yaw);
        assert_eq!(e.mobs[0].walk_value(&world, &c, at.as_ivec3()), -zombie.walk_value(&world, &c, at.as_ivec3()));
        assert!(e.monsters_prevent_rest(PlayerId::HOST, (at + DVec3::Y * 11.0, at + DVec3::splat(12.0))));
        // In melee range in daylight. Even a player hit only knocks it back.
        for tick in 0..600 {
            if tick == 300 {
                assert_eq!(e.melee(0, -DVec3::X, None, 0.0, false, None), None);
                assert!(e.mobs[0].vel.x < 0.0);
            }
            let events = e.update(0.05, &world, &c);
            assert!(!events.iter().any(|ev| matches!(
                ev,
                EntityEvent::PlayerHit { .. } | EntityEvent::Sound { sound: MobSound::Ambient(_), .. }
            )));
            let m = &e.mobs[0];
            assert!(m.hostile_target().is_none() && !m.burning);
            assert!((m.yaw - yaw).abs() < 1e-5 && m.head_yaw.abs() < 1e-5);
            if tick < 300 {
                assert_eq!(m.pos, at);
            }
        }
        assert!(e.mobs[0].pos.x < 0.0 && e.mobs[0].on_ground);
        assert_eq!(e.mobs[0].health, 99.0);
        assert_eq!(e.melee(0, DVec3::X, None, 100.0, false, None), Some(kind));
        assert!(e.items.is_empty());
        assert_eq!(e.orbs.iter().map(|o| o.value * o.count).sum::<u32>(), 5);
    }

    #[test]
    fn giant_falls_and_collides_all_the_way_to_its_head() {
        let mut world = Grid::flat(10);
        let mut e = Entities::new(4);
        let at = DVec3::new(0.0, 10.0, 0.0);
        let c = ctx(at - DVec3::X * 6.0);
        e.spawn(MobKind::Giant, at + DVec3::Y * 9.0);
        for _ in 0..40 {
            e.update(0.05, &world, &c);
        }
        assert!(e.mobs[0].on_ground && e.mobs[0].health < 100.0);
        assert_eq!(e.mobs[0].pos, at);
        let ray = |h| e.raycast(c.players[0].pos + DVec3::Y * h, DVec3::X, 10.0);
        let (i, distance) = ray(11.99).unwrap();
        assert_eq!(i, 0);
        assert!((distance - 4.2).abs() < 1e-6);
        assert!(ray(12.01).is_none());
        world.set(IVec3::new(2, 21, 0), Block::STONE);
        e.mobs[0].vel.x = 10.0;
        e.update(0.05, &world, &c);
        assert!((e.mobs[0].pos.x - 0.2).abs() < 1e-5);
        assert_eq!(e.mobs[0].vel.x, 0.0);
    }

    #[test]
    fn giant_despawn_counts_bright_ticks_and_respects_persistence() {
        let mut e = Entities::new(5);
        let world = Grid::flat(10);
        let at = DVec3::Y * 10.0;
        e.spawn(MobKind::Giant, at);
        let mut c = ctx(at + DVec3::X * 40.0);
        e.update(0.05, &world, &c);
        assert_eq!(raid::no_action_time(&e.mobs[0]), 3);
        c.spawn_light = crate::simulation::lighting::SpawnLight::NIGHT;
        e.update(0.05, &world, &c);
        assert_eq!(raid::no_action_time(&e.mobs[0]), 4);
        e.mobs[0].flags.set(flags::Flag::NoAi, true);
        e.update(0.05, &world, &c);
        assert_eq!(raid::no_action_time(&e.mobs[0]), 4);
        c.spawn_light = crate::simulation::lighting::SpawnLight::DAY;
        e.update(0.05, &world, &c);
        assert_eq!(raid::no_action_time(&e.mobs[0]), 6);
        e.spawn(MobKind::Giant, at + DVec3::Z * 6.0);
        e.mobs[1].persistent = true;
        e.update(0.05, &world, &ctx(at + DVec3::X * 129.0));
        assert_eq!(e.mobs.len(), 1);
        assert!(e.mobs[0].persistent);
    }

    #[test]
    fn giant_sinks_without_a_float_goal() {
        let mut water = Grid::flat(0);
        for x in -2..=2 {
            for z in -2..=2 {
                for y in 0..20 {
                    water.set(IVec3::new(x, y, z), Block::WATER);
                }
            }
        }
        let mut e = Entities::new(5);
        e.spawn(MobKind::Giant, DVec3::Y * 6.0);
        let c = ctx(DVec3::new(8., 6., 0.));
        for _ in 0..40 {
            e.update(0.05, &water, &c);
        }
        let m = &e.mobs[0];
        assert!(m.in_water && m.pos.y < 6.0 && m.vel.y < 0.0);
        assert_eq!(mob_steps::swim(m.kind, false, false, None), Some(mob_steps::StepCue::HostileSwim));
    }

    #[test]
    fn mob_falls_and_lands() {
        let world = Grid::flat(10);
        let mut e = Entities::new(3);
        e.spawn(MobKind::Pig, DVec3::new(0.5, 20.0, 0.5));
        for _ in 0..120 {
            e.update(1.0 / 60.0, &world, &ctx(DVec3::new(0.0, 12.0, 0.0)));
        }
        let pig = &e.mobs[0];
        assert!(pig.on_ground, "pig should land");
        assert!((pig.pos.y - 10.0).abs() < 1e-3, "feet at {}", pig.pos.y);
    }

    #[test]
    fn mobs_bounce_on_slime_and_walk_slowly_over_it() {
        // `Entity.restituteMovementAfterCollisions` with slime's restitution 1.0.
        let mut world = Grid::flat(10);
        world.set(IVec3::new(0, 9, 0), crate::world::stone_blocks::SLIME_BLOCK);
        // Java's bounces from 5 blocks reach about 3.6, then 2.3 blocks, and die out.
        let mut mob = Mob::new(MobKind::Pig, DVec3::new(0.5, 15.0, 0.5), 0.0);
        let mut peaks = Vec::new();
        let (mut rising, mut top) = (false, f64::MIN);
        for _ in 0..60 * 20 {
            mob.physics_step(1.0 / 60.0, &world, None, 0.0);
            if mob.vel.y > 0.0 {
                rising = true;
            }
            top = top.max(mob.pos.y);
            if rising && mob.vel.y < 0.0 {
                peaks.push(top - 10.0);
                (rising, top) = (false, f64::MIN);
            }
        }
        // The first peak recorded is the drop itself.
        let bounces = &peaks[1..];
        assert!(bounces.len() >= 3 && (3.0..4.2).contains(&bounces[0]), "{peaks:?}");
        assert!(bounces.windows(2).all(|w| w[1] < w[0] * 0.8), "{peaks:?}");
        assert!(mob.on_ground && mob.vel.y.abs() < 1e-9, "settles: {:?} {peaks:?}", mob.vel);
        // A walker on slime keeps about a quarter of its speed.
        let mut world = Grid::flat(10);
        for x in -2..40 {
            for z in -2..=2 {
                world.set(IVec3::new(x, 9, z), crate::world::stone_blocks::SLIME_BLOCK);
            }
        }
        let on_slime = walk_east(&world, Mob::new(MobKind::Zombie, DVec3::new(0.5, 10.0, 0.5), 0.0), 3.0);
        let on_stone = walk_east(&Grid::flat(10), Mob::new(MobKind::Zombie, DVec3::new(0.5, 10.0, 0.5), 0.0), 3.0);
        let ratio = (on_slime.pos.x - 0.5) / (on_stone.pos.x - 0.5);
        assert!((0.2..0.4).contains(&ratio), "{ratio}");
    }

    #[test]
    fn mob_stops_at_walls_and_jumps_ledges() {
        // A 3-high wall at x = 4.
        let mut world = Grid::flat(10);
        for y in 10..13 {
            for z in -2..=2 {
                world.set(IVec3::new(4, y, z), Block::STONE);
            }
        }
        let zombie = walk_east(&world, Mob::new(MobKind::Zombie, DVec3::new(0.5, 10.0, 0.5), 0.0), 4.0);
        assert!(zombie.pos.x <= 4.0 - 0.3 + 1e-3, "walked through wall: x = {}", zombie.pos.x);
        assert!(zombie.pos.x > 3.5, "should reach the wall: x = {}", zombie.pos.x);

        // A 1-block step at x = 4 is jumped onto.
        let mut world = Grid::flat(10);
        for x in 4..12 {
            for z in -2..=2 {
                world.set(IVec3::new(x, 10, z), Block::STONE);
            }
        }
        let pig = walk_east(&world, Mob::new(MobKind::Pig, DVec3::new(0.5, 10.0, 0.5), 0.0), 5.0);
        assert!(pig.pos.x > 5.0, "should climb the ledge: x = {}", pig.pos.x);
        assert!((pig.pos.y - 11.0).abs() < 1e-3, "on top of ledge: y = {}", pig.pos.y);
    }

    #[test]
    fn mob_avoids_cliffs_but_takes_small_drops() {
        // A 10-deep pit starting at x = 4.
        let mut world = Grid::flat(10);
        for x in 4..10 {
            for z in -3..=3 {
                for y in 0..10 {
                    world.set(IVec3::new(x, y, z), Block::AIR);
                }
            }
        }
        let shape = MobKind::Pig.shape();
        assert!(is_cliff(&world, DVec3::new(3.5, 10.0, 0.5), DVec3::X, shape));
        assert!(!is_cliff(&world, DVec3::new(3.5, 10.0, 0.5), DVec3::NEG_X, shape));
        let pig = walk_east(&world, Mob::new(MobKind::Pig, DVec3::new(0.5, 10.0, 0.5), 0.0), 4.0);
        assert!(pig.pos.y > 9.99 && pig.pos.x < 4.45, "fell off the cliff: {:?}", pig.pos);

        // A 2-block drop is fine.
        let mut world = Grid::flat(10);
        for x in 4..10 {
            for z in -3..=3 {
                world.set(IVec3::new(x, 9, z), Block::AIR);
                world.set(IVec3::new(x, 8, z), Block::AIR);
            }
        }
        assert!(!is_cliff(&world, DVec3::new(3.5, 10.0, 0.5), DVec3::X, shape));
        let pig = walk_east(&world, Mob::new(MobKind::Pig, DVec3::new(0.5, 10.0, 0.5), 0.0), 4.0);
        assert!(pig.pos.x > 5.0 && (pig.pos.y - 8.0).abs() < 1e-3, "should step down: {:?}", pig.pos);
    }

    #[test]
    fn mob_floats_in_water() {
        let mut world = Grid::flat(0);
        for y in 0..10 {
            for x in -16..=16 {
                for z in -16..=16 {
                    world.set(IVec3::new(x, y, z), Block::WATER);
                }
            }
        }
        let mut pig = Mob::new(MobKind::Pig, DVec3::new(0.5, 3.0, 0.5), 0.0);
        let (mut rng, mut events) = (Rng::new(2), Vec::new());
        for _ in 0..600 {
            pig.update(1.0 / 60.0, &world, &ctx(DVec3::ZERO), &mut rng, &mut events);
        }
        assert!(pig.pos.y > 9.0 && pig.pos.y < 10.0, "should bob at the surface: y = {}", pig.pos.y);
    }

    fn is_hit(ev: &EntityEvent) -> bool {
        matches!(ev, EntityEvent::PlayerHit { .. })
    }

    #[test]
    fn mobs_cry_when_hurt_and_call_when_idle() {
        let world = Grid::flat(10);
        let mut e = Entities::new(6);
        e.spawn(MobKind::Cow, DVec3::new(0.5, 10.0, 0.5));
        // R11b: the classic sound variant (spawns pick one at random).
        e.mobs[0].animal.as_mut().unwrap().sound_variant = None;
        let c = ctx(DVec3::new(30.0, 10.0, 0.0));
        let sounds = |events: Vec<EntityEvent>| -> Vec<MobSound> {
            events
                .into_iter()
                .filter_map(|ev| if let EntityEvent::Sound { sound, .. } = ev { Some(sound) } else { None })
                .collect()
        };
        let idle = sounds(run(&mut e, &world, &c, 20.0));
        assert!(idle.contains(&MobSound::Ambient(MobKind::Cow)), "{idle:?}");
        e.attack(0, DVec3::X, 1.0);
        assert_eq!(sounds(e.update(1.0 / 60.0, &world, &c)), vec![MobSound::Hurt(MobKind::Cow)]);
        e.mobs[0].hurt = 0.0;
        // v1.0 gap Track 8d: a later hit, past the first one's hurt cooldown
        // (a kill inside it dies silently, as `hurtServer`'s does).
        e.mobs[0].damage_cooldown = 0;
        e.attack(0, DVec3::X, 100.0);
        assert!(sounds(e.update(1.0 / 60.0, &world, &c)).contains(&MobSound::Death(MobKind::Cow)));
    }

    #[test]
    fn undead_rare_loot_uses_one_reference_pool_and_requires_player_credit() {
        use crate::item::Item;
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/undead_loot.json")).unwrap();
        for kind in [MobKind::Zombie, MobKind::Husk, MobKind::ZombieVillager, MobKind::Drowned] {
            let pool = &fixture["rare_pools"][kind.name().replace(' ', "_")];
            let items: Vec<Item> = pool["entries"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| Item::from_name(v.as_str().unwrap()).unwrap())
                .collect();
            assert_eq!(pool["rolls"], 1);
            assert_eq!(pool["requires_player_kill"], true);
            let mut rng = Rng::new(72);
            for looting in [0, 3] {
                let mut counts = vec![0; items.len()];
                let samples = 20000;
                for _ in 0..samples {
                    let rare: Vec<_> =
                        kind.drops(&mut rng, looting).into_iter().filter(|(i, _)| items.contains(i)).collect();
                    assert!(rare.len() <= 1, "{kind:?} produces at most one rare drop");
                    for (item, count) in rare {
                        assert_eq!(count, 1);
                        counts[items.iter().position(|i| *i == item).unwrap()] += 1;
                    }
                }
                let chance =
                    pool["chance"].as_f64().unwrap() + looting as f64 * pool["looting_per_level"].as_f64().unwrap();
                for count in counts {
                    let observed = count as f64 / samples as f64;
                    assert!((observed - chance / items.len() as f64).abs() < 0.01, "{kind:?}: {observed}, {chance}");
                }
            }
            let mut e = Entities::new(13);
            for _ in 0..40 {
                e.drop_loot_with_fire(kind, DVec3::ZERO, 255, true, false);
            }
            assert!(e.items.iter().all(|i| i.stack.item == Item::ROTTEN_FLESH), "environment kills have no rare pool");
            e.items.clear();
            for _ in 0..80 {
                e.drop_loot_with_fire(kind, DVec3::ZERO, 255, true, true);
            }
            if kind != MobKind::Drowned {
                assert!(e.items.iter().any(|i| i.stack.item == Item::BAKED_POTATO));
                assert!(e.items.iter().any(|i| i.stack.item == Item::IRON_INGOT));
                assert!(e.items.iter().all(|i| i.stack.item != Item::POTATO));
            } else {
                assert!(e.items.iter().any(|i| i.stack.item == Item::COPPER_INGOT));
            }
        }
    }

    #[test]
    fn huge_looting_saturates_drop_counts() {
        // Before the clamp, 255 levels overflowed the u8 count.
        let mut rng = Rng::new(3);
        let mut expected_rng = Rng::new(3);
        for _ in 0..200 {
            let extra = (u8::MAX as f32 * expected_rng.next_f32()).round() as u32;
            let base = (expected_rng.next_f32() * 3.0) as u32;
            let drops = MobKind::Zombie.drops(&mut rng, u8::MAX);
            // Looting 255 guarantees one entry from the single rare pool.
            let _ = expected_rng.next_f32();
            let rare = [crate::item::Item::IRON_INGOT, crate::item::Item::CARROT, crate::item::Item::POTATO]
                [expected_rng.next_int(3) as usize];
            assert!(!drops.is_empty(), "maximum looting produces a drop for these rolls");
            assert_eq!(drops, vec![(crate::item::Item::ROTTEN_FLESH, (base + extra).min(255) as u8), (rare, 1),]);
        }
    }

    #[test]
    fn spider_eyes_clamp_negative_base_before_looting() {
        // Java's set_count clamps to zero before enchanted_count_increase.
        // A -1 base followed by a +1 bonus therefore drops one eye.
        let seed = (0..1000)
            .find(|&seed| {
                let mut r = Rng::new(seed);
                r.next_f32(); // string looting
                r.next_f32(); // string base
                let extra = r.next_f32().round() as i32;
                let base = -1 + (r.next_f32() * 3.0) as i32;
                base == -1 && extra == 1
            })
            .unwrap();
        let drops = MobKind::Spider.drops(&mut Rng::new(seed), 1);
        assert!(drops.contains(&(crate::item::Item::SPIDER_EYE, 1)));
    }

    #[test]
    fn fire_aspect_kills_drop_cooked_loot_and_xp_once() {
        use crate::enchant::{Enchantment, Enchants};
        use crate::inventory::Stack;
        use crate::item::{Item, Tier, ToolKind};
        let world = Grid::flat(10);
        let c = ctx(DVec3::new(30.0, 10.0, 0.0));
        let sword = Stack {
            enchants: Enchants::NONE.with(Enchantment::FireAspect, 1).with(Enchantment::Looting, 3),
            ..Stack::new(Item::tool(ToolKind::Sword, Tier::Wood), 1)
        };
        // Immediate kill: ignition must happen before the loot is rolled.
        let mut e = Entities::new(5);
        e.spawn(MobKind::Pig, DVec3::new(0.5, 10.0, 0.5));
        e.mobs[0].health = 1.0;
        assert_eq!(e.melee(0, DVec3::X, Some(sword), 0.0, false, None), Some(MobKind::Pig));
        assert!(!e.items.is_empty());
        assert!(e.items.iter().all(|i| i.stack.item == Item::COOKED_PORKCHOP));

        // Survives the sword, then fire delivers the finishing damage.
        let mut e = Entities::new(5);
        e.spawn(MobKind::Pig, DVec3::new(0.5, 10.0, 0.5));
        e.mobs[0].health = crate::mining::attack_damage(Some(sword.item)) + 0.5;
        assert_eq!(e.melee(0, DVec3::X, Some(sword), 0.0, false, None), None);
        assert!(e.items.is_empty() && e.orbs.is_empty());
        run(&mut e, &world, &c, 1.1);
        let loot = e.items.iter().map(|i| i.stack.count as u32).sum::<u32>();
        let xp = e.orbs.iter().map(|o| o.value * o.count).sum::<u32>();
        assert!(loot > 0 && xp > 0, "the follow-up kill awards loot and XP");
        assert!(loot <= 3, "fire has no attacking entity, so does not add the sword's Looting bonus");
        assert!(e.items.iter().all(|i| i.stack.item == Item::COOKED_PORKCHOP));
        run(&mut e, &world, &c, 1.1);
        assert_eq!(e.items.iter().map(|i| i.stack.count as u32).sum::<u32>(), loot);
        assert_eq!(e.orbs.iter().map(|o| o.value * o.count).sum::<u32>(), xp);
    }

    #[test]
    fn fire_kills_after_player_credit_expires_still_drop_loot() {
        use crate::enchant::{Enchantment, Enchants};
        use crate::inventory::Stack;
        use crate::item::{Item, Tier, ToolKind};
        let world = Grid::flat(10);
        let c = ctx(DVec3::new(30.0, 10.0, 0.0));
        let mut e = Entities::new(5);
        e.spawn(MobKind::Cow, DVec3::new(0.5, 10.0, 0.5));
        let sword = Stack {
            enchants: Enchants::NONE.with(Enchantment::FireAspect, 2),
            ..Stack::new(Item::tool(ToolKind::Sword, Tier::Wood), 1)
        };
        e.mobs[0].health = crate::mining::attack_damage(Some(sword.item)) + 5.5;
        e.melee(0, DVec3::X, Some(sword), 0.0, false, None);
        run(&mut e, &world, &c, 6.5);
        assert!(e.items.iter().any(|i| i.stack.item == Item::STEAK), "loot does not need player credit");
        assert!(e.orbs.is_empty(), "XP requires a player hit within five seconds");
    }

    #[test]
    fn flame_arrows_credit_later_fire_kills() {
        let world = Grid::flat(10);
        let c = ctx(DVec3::new(30.0, 10.0, 0.0));
        let mut e = Entities::new(5);
        e.spawn(MobKind::Cow, DVec3::new(2.5, 10.0, 0.5));
        e.shoot_enchanted(
            DVec3::new(0.5, 11.0, 0.5),
            DVec3::X,
            0.5,
            false,
            crate::enchant::Enchants::NONE.with(crate::enchant::Enchantment::Flame, 1),
        );
        run(&mut e, &world, &c, 0.1);
        assert!(e.mobs[0].alive() && e.mobs[0].burning);
        e.mobs[0].health = 0.5;
        run(&mut e, &world, &c, 1.1);
        assert!(!e.orbs.is_empty());
        assert!(e.items.iter().any(|i| i.stack.item == crate::item::Item::STEAK));
        assert!(e.items.iter().all(|i| i.stack.item != crate::item::Item::RAW_BEEF));
    }

    #[test]
    fn looting_does_not_increase_sheep_wool() {
        for seed in 0..100 {
            assert_eq!(
                MobKind::Sheep
                    .drops(&mut Rng::new(seed), 7)
                    .iter()
                    .find(|(i, _)| *i == crate::item::Item::from(Block::WOOL))
                    .map(|s| s.1),
                Some(1)
            );
        }
    }

    #[test]
    fn sweep_damage_uses_each_targets_enchantments_and_player_reach() {
        use crate::enchant::{Enchantment, Enchants};
        use crate::inventory::Stack;
        use crate::item::{Item, Tier, ToolKind};
        let origin = DVec3::new(0.0, 10.0, 0.0);
        for (enchantment, level, expected) in [(Enchantment::Sharpness, 0, 4.0), (Enchantment::Smite, 3, 6.25)] {
            let mut e = Entities::new(5);
            e.spawn(MobKind::Zombie, origin + DVec3::X * 2.0);
            e.spawn(MobKind::Cow, origin + DVec3::new(2.0, 0.0, 0.8));
            e.spawn(MobKind::Zombie, origin + DVec3::new(2.0, 0.0, -0.8));
            e.spawn(MobKind::Cow, origin + DVec3::X * 3.0);
            let sword = Stack {
                enchants: Enchants::NONE
                    .with(enchantment, 5)
                    .with(Enchantment::SweepingEdge, level)
                    .with(Enchantment::FireAspect, 1),
                ..Stack::new(Item::tool(ToolKind::Sword, Tier::Diamond), 1)
            };
            e.melee(0, DVec3::X, Some(sword), 0.0, false, Some(origin));
            assert_eq!(e.mobs[1].health, MobKind::Cow.max_health() - expected);
            let undead_damage = if enchantment == Enchantment::Smite { expected + 12.5 } else { expected };
            assert_eq!(e.mobs[2].health, MobKind::Zombie.max_health() - undead_damage);
            assert!(e.mobs[1].burning && e.mobs[2].burning);
            assert_eq!(e.mobs[3].health, MobKind::Cow.max_health());
            assert!(!e.mobs[3].burning, "sweeps stop short of three blocks from the player");
        }
    }

    #[test]
    fn fire_aspect_cooks_melee_and_sweep_loot_in_water() {
        use crate::enchant::{Enchantment, Enchants};
        use crate::inventory::Stack;
        use crate::item::{Item, Tier, ToolKind};
        let mut e = Entities::new(5);
        let origin = DVec3::new(0.0, 10.0, 0.0);
        for z in [0.0, 0.8] {
            e.spawn(MobKind::Pig, origin + DVec3::new(1.0, 0.0, z));
            let m = e.mobs.last_mut().unwrap();
            m.health = 0.5;
            m.in_water = true;
        }
        let sword = Stack {
            enchants: Enchants::NONE.with(Enchantment::FireAspect, 1),
            ..Stack::new(Item::tool(ToolKind::Sword, Tier::Wood), 1)
        };
        e.melee(0, DVec3::X, Some(sword), 0.0, false, Some(origin));
        assert!(e.mobs.iter().all(|m| !m.alive() && !m.burning));
        assert!(e.items.len() >= 2);
        assert!(e.items.iter().all(|i| i.stack.item == Item::COOKED_PORKCHOP));
    }

    #[test]
    fn thorns_rolls_fractional_damage_up_to_five() {
        let world = Grid::flat(10);
        let c = Ctx {
            players: vec![Target {
                thorns: [7, 0, 0, 0],
                ..Target::new(PlayerId::HOST, DVec3::new(1.5, 10.0, 0.5), true)
            }],
            // Night, so the zombie doesn't burn while it finds its target.
            daylight: 0.0,
            ..ctx(DVec3::ZERO)
        };
        let mut max_damage = 0.0f32;
        for seed in 0..32 {
            let mut e = Entities::new(seed);
            e.spawn(MobKind::Zombie, DVec3::new(0.5, 10.0, 0.5));
            // Until its first hit draws the Thorns response.
            for _ in 0..200 {
                e.update(0.05, &world, &c);
                if e.mobs[0].health < MobKind::Zombie.max_health() {
                    break;
                }
            }
            let damage = MobKind::Zombie.max_health() - e.mobs[0].health;
            assert!((1.0..5.0).contains(&damage));
            assert_ne!(damage.fract(), 0.0);
            max_damage = max_damage.max(damage);
        }
        assert!(max_damage > 4.0);
    }

    #[test]
    fn thorns_kills_drop_loot_and_experience() {
        let world = Grid::flat(10);
        let mut e = Entities::new(5);
        e.spawn(MobKind::Zombie, DVec3::new(0.5, 10.0, 0.5));
        e.mobs[0].health = 0.5;
        let c = Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::NIGHT,
            // Thorns III on all four pieces: a hit back is near certain.
            players: vec![Target {
                thorns: [3; 4],
                held_enchants: crate::enchant::Enchants::NONE.with(crate::enchant::Enchantment::Looting, 7),
                ..Target::new(PlayerId::HOST, DVec3::new(1.5, 10.0, 0.5), true)
            }],
            daylight: 0.1,
            spawning: false,
            raining: false,
            dimension: Dimension::Overworld,
        };
        for _ in 0..90 {
            e.update(1.0 / 60.0, &world, &c);
        }
        assert!(!e.mobs.first().is_some_and(|m| m.alive()), "thorns killed the zombie");
        assert!(!e.orbs.is_empty(), "the kill drops experience like a melee kill");
        assert!(e.items.iter().map(|i| i.stack.count as u32).sum::<u32>() > 2, "Thorns uses mainhand Looting");
    }

    #[test]
    fn zombie_attacks_with_cooldown() {
        let world = Grid::flat(10);
        let mut e = Entities::new(5);
        e.spawn(MobKind::Zombie, DVec3::new(0.5, 10.0, 0.5));
        let player = DVec3::new(1.5, 10.0, 0.5);
        let c = Ctx::overworld(vec![Target::new(PlayerId::HOST, player, true)], 0.1);
        let mut hits = Vec::new();
        let mut at = Vec::new();
        for tick in 0..200 {
            let new: Vec<_> = e.update(0.05, &world, &c).into_iter().filter(is_hit).collect();
            if !new.is_empty() {
                at.push(tick);
            }
            hits.extend(new);
        }
        // `MeleeAttackGoal`: 20 ticks between hits; against a player standing
        // still the goal ends with its path and restarts at its next 20-tick
        // `canUse` check, hitting at once.
        assert!(at.len() >= 5, "{at:?}");
        assert!(at.windows(2).all(|w| (20..=24).contains(&(w[1] - w[0]))), "{at:?}");
        let EntityEvent::PlayerHit { player: id, damage, knockback, cause, .. } = hits[0] else { panic!("{hits:?}") };
        assert_eq!(id, PlayerId::HOST);
        assert!(damage > 0.0 && knockback.x > 0.0 && knockback.y > 0.0);
        // v1.0 gap Track 8g: with the zombie as the attacker.
        let uid = e.mobs[0].uid;
        assert_eq!(
            cause,
            crate::simulation::damage::Cause::mob("was slain by a zombie")
                .by(Some(crate::entity::trident::Owner::Mob(uid)))
        );

        // Creative players are ignored.
        let c = Ctx { players: vec![Target::new(PlayerId::HOST, player, false)], ..c };
        assert!((0..120).all(|_| !e.update(1.0 / 60.0, &world, &c).iter().any(is_hit)));
    }

    #[test]
    fn zombie_gets_around_a_pillar() {
        let mut world = Grid::flat(10);
        for y in 10..14 {
            world.set(IVec3::new(3, y, 0), Block::STONE);
        }
        let mut e = Entities::new(8);
        e.spawn(MobKind::Zombie, DVec3::new(0.5, 10.0, 0.5));
        let c = Ctx::overworld(vec![Target::new(PlayerId::HOST, DVec3::new(8.5, 10.0, 0.5), true)], 0.1);
        // v1.0 gap Track 2c: 20 seconds, not 10. The zombie first strolls
        // until a 1-in-5 target search sees the player past the pillar, so
        // the first hit's time follows the random stream, which the idle
        // look goals now draw from too (it came at 10.15 s).
        let hit = (0..60 * 20).any(|_| e.update(1.0 / 60.0, &world, &c).iter().any(is_hit));
        assert!(hit, "zombie stuck at {:?}", e.mobs[0].pos);
    }

    #[test]
    fn chickens_lay_eggs_and_hatch_half_size_chicks() {
        let world = Grid::flat(10);
        let mut e = Entities::new(3);
        e.spawn(MobKind::Chicken, DVec3::new(0.5, 10.0, 0.5));
        e.mobs[0].egg_timer = 0.01;
        e.update(0.05, &world, &ctx(DVec3::new(40.0, 10.0, 0.0)));
        assert!(e.items.iter().any(|item| item.stack.item == crate::item::Item::EGG));
        e.spawn_baby(MobKind::Chicken, DVec3::new(2.5, 10.0, 0.5));
        let chick = e.mobs.iter().find(|m| m.age < 0).unwrap();
        // `Chicken.BABY_DIMENSIONS` (0.3 by 0.4, v1.0 gap Track 2e), not
        // half the adult's 0.7.
        assert!((chick.shape().height - 0.4).abs() < 1e-4);
    }

    #[test]
    fn zombies_burn_in_daylight() {
        use crate::simulation::{TICK_SECONDS, damage::Cause};

        let world = Grid::flat(10);
        let mut e = Entities::new(5);
        e.spawn(MobKind::Zombie, DVec3::new(0.5, 10.0, 0.5));
        let c = ctx(DVec3::new(30.0, 10.0, 0.0));
        // Java 26.4.1's `Mob.burnUndead` only ignites. In continuous daylight
        // this zombie loses one point to `on_fire` every 20 simulation ticks.
        let starting_health = 20;
        let ticks_per_hit = 20;
        for tick in 1..=starting_health * ticks_per_hit {
            e.update(TICK_SECONDS, &world, &c);
            let zombie = &e.mobs[0];
            let expected = starting_health - tick / ticks_per_hit;
            assert_eq!(zombie.health, expected as f32, "tick {tick}");
            if expected > 0 {
                assert!(zombie.alive() && zombie.burning, "tick {tick}");
            }
        }
        assert!(!e.mobs[0].alive());
        assert_eq!(e.mobs[0].last_cause, Some(Cause::ON_FIRE));

        // `LivingEntity.tickDeath` removes the body on the twentieth tick.
        for _ in 1..20 {
            e.update(TICK_SECONDS, &world, &c);
        }
        assert_eq!(e.mobs.len(), 1);
        e.update(TICK_SECONDS, &world, &c);
        assert!(e.mobs.is_empty(), "the burned zombie should be removed");
    }

    #[test]
    fn fire_ignites_mobs_persists_after_contact_and_spares_nether_piglins() {
        let mut world = Grid::flat(10);
        let at = DVec3::new(0.5, 10.0, 0.5);
        world.set(at.floor().as_ivec3(), Block::FIRE);
        let mut e = Entities::new(5);
        e.spawn(MobKind::Pig, at);
        let c = Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::NIGHT,
            daylight: 0.0,
            ..ctx(DVec3::new(30.0, 10.0, 0.0))
        };
        e.update(1.0 / 60.0, &world, &c);
        assert!(e.mobs[0].burning);
        assert_eq!(e.mobs[0].health, 9.0, "contact hit does not apply every frame");
        e.update(1.0 / 60.0, &world, &c);
        assert_eq!(e.mobs[0].health, 9.0);
        e.mobs[0].pos = DVec3::new(10.5, 10.0, 10.5);
        e.mobs[0].vel = DVec3::ZERO;
        run(&mut e, &world, &c, 1.1);
        assert!(e.mobs[0].burning && e.mobs[0].health < 9.0, "burns after walking away");
        e.mobs[0].pos = DVec3::new(20.5, 10.0, 20.5);
        world.set(e.mobs[0].pos.floor().as_ivec3(), Block::WATER);
        e.update(1.0 / 60.0, &world, &c);
        assert!(!e.mobs[0].burning, "water extinguishes");

        for b in [Block::FIRE, Block::LAVA] {
            world.set(at.floor().as_ivec3(), b);
            e.spawn(MobKind::ZombifiedPiglin, at);
            e.update(0.05, &world, &c);
            let piglin = e.mobs.last().unwrap();
            assert!(!piglin.burning);
            assert_eq!(piglin.health, MobKind::ZombifiedPiglin.max_health());
        }
    }

    #[test]
    fn raycast_picks_nearest_mob_and_attacks_kill() {
        let mut e = Entities::new(9);
        e.spawn(MobKind::Pig, DVec3::new(5.0, 0.0, 0.0));
        e.spawn(MobKind::Pig, DVec3::new(3.0, 0.0, 0.0));
        e.spawn(MobKind::Zombie, DVec3::new(3.0, 0.0, 3.0));
        let eye = DVec3::new(0.0, 0.5, 0.0);
        let (i, t) = e.raycast(eye, DVec3::X, 6.0).unwrap();
        assert_eq!(i, 1);
        assert!((t - 2.55).abs() < 1e-9, "t = {t}");
        assert!(e.raycast(eye, DVec3::X, 2.0).is_none(), "out of reach");
        assert!(e.raycast(eye, DVec3::NEG_X, 6.0).is_none());

        // Pigs have 10 HP: three hits with a wooden sword (4 each).
        // v1.0 gap Track 8d: hits spaced past the hurt cooldown.
        let killed = (0..3).any(|_| {
            e.mobs[1].hurt = 0.0;
            e.mobs[1].damage_cooldown = 0;
            e.attack(1, DVec3::X, 4.0).is_some()
        });
        assert!(killed && !e.mobs[1].alive());
        assert!(e.mobs[1].vel.x > 0.0, "knocked back along the hit");
        // Dying mobs can't be targeted; the ray now reaches the far pig.
        assert_eq!(e.raycast(eye, DVec3::X, 6.0).unwrap().0, 0);
    }

    #[test]
    fn spawn_rules() {
        // Natural spawning respects caps and the ring.
        let world = Grid::flat(64);
        let mut e = Entities::new(11);
        let player = DVec3::new(0.0, 64.0, 0.0);
        let c = Ctx { spawning: true, ..Ctx::overworld(vec![Target::new(PlayerId::HOST, player, false)], 0.12) };
        for _ in 0..600 {
            e.update(0.05, &world, &c);
        }
        // The grid is stone, so only monsters spawn: Java's monster category
        // fills up to its cap of 70 (one player's 289 counted chunks).
        let monsters = e.mobs.iter().filter(|m| m.kind.category() == category::MobCategory::Monster).count();
        // A pack started under the cap may finish a few over it, as in Java.
        assert!((60..=73).contains(&monsters), "{monsters} monsters");
        for kind in MobKind::ALL {
            // Zombie horses (with their riders) are a rare night spawn whose
            // count depends on the roll sequence.
            if !monster_spawns::cycle_kind(kind) && kind != MobKind::ZombieHorse {
                assert_eq!(e.count(kind), 0, "{kind:?}");
            }
        }
    }

    #[test]
    fn hostile_mobs_chase_the_nearest_targetable_player() {
        let world = Grid::flat(10);
        let mut e = Entities::new(5);
        e.spawn(MobKind::Zombie, DVec3::new(0.5, 10.0, 0.5));
        let (host, agent) = (PlayerId::HOST, PlayerId(7));
        // A creative host right next to the zombie is ignored in favour of
        // the survival agent a few blocks away.
        let c = Ctx {
            players: vec![
                Target::new(host, DVec3::new(1.5, 10.0, 0.5), false),
                Target::new(agent, DVec3::new(-4.5, 10.0, 0.5), true),
            ],
            ..night(DVec3::ZERO)
        };
        let hits: Vec<_> = run(&mut e, &world, &c, 3.0).into_iter().filter(is_hit).collect();
        assert!(!hits.is_empty(), "zombie at {:?}", e.mobs[0].pos);
        assert!(hits.iter().all(|h| matches!(h, EntityEvent::PlayerHit { player, .. } if *player == agent)));
        assert!(e.mobs[0].pos.x < 0.0, "walked toward the agent: {:?}", e.mobs[0].pos);
    }

    #[test]
    fn skeleton_arrows_hit_whichever_player_they_reach() {
        let world = Grid::flat(10);
        let mut e = Entities::new(4);
        e.spawn(MobKind::Skeleton, DVec3::new(0.5, 10.0, 0.5));
        let agent = PlayerId(3);
        let c = Ctx {
            players: vec![
                Target::new(PlayerId::HOST, DVec3::new(60.5, 10.0, 0.5), true),
                Target::new(agent, DVec3::new(9.5, 10.0, 0.5), true),
            ],
            ..night(DVec3::ZERO)
        };
        let events = run(&mut e, &world, &c, 5.0);
        let shots: Vec<_> = events
            .iter()
            .filter_map(|ev| match ev {
                EntityEvent::PlayerHit { player, cause, .. }
                    if cause.text == crate::simulation::damage::Cause::SKELETON_ARROW.text =>
                {
                    Some(*player)
                }
                _ => None,
            })
            .collect();
        assert!(!shots.is_empty() && shots.iter().all(|&p| p == agent), "{events:?}");
    }

    #[test]
    fn mobs_stay_while_any_player_is_near() {
        let world = Grid::flat(10);
        let mut e = Entities::new(5);
        e.spawn(MobKind::Pig, DVec3::new(500.5, 10.0, 0.5));
        let far_host = Target::new(PlayerId::HOST, DVec3::new(0.5, 10.0, 0.5), false);
        let c = Ctx {
            players: vec![far_host, Target::new(PlayerId(1), DVec3::new(510.5, 10.0, 0.5), false)],
            ..ctx(DVec3::ZERO)
        };
        e.update(0.05, &world, &c);
        assert_eq!(e.mobs.len(), 1, "kept by the nearby agent");
        let c = Ctx { players: vec![far_host], ..c };
        e.update(0.05, &world, &c);
        assert_eq!(e.mobs.len(), 1, "Java farm animals persist while inactive");
        let before = e.mobs[0].pos;
        e.update(1.0, &world, &c);
        assert_eq!(e.mobs[0].pos, before, "distant persistent mobs stop ticking");
    }

    #[test]
    fn distant_players_get_their_own_mob_caps() {
        let world = Grid::flat(64);
        let mut e = Entities::new(11);
        let (a, b) = (DVec3::new(0.0, 64.0, 0.0), DVec3::new(1000.0, 64.0, 0.0));
        let c = Ctx {
            spawning: true,
            ..Ctx::overworld(vec![Target::new(PlayerId::HOST, a, false), Target::new(PlayerId(1), b, false)], 0.12)
        };
        for _ in 0..1200 {
            e.ensure_mob_ids();
            let old: std::collections::HashSet<u32> = e.mobs.iter().map(|m| m.uid).collect();
            e.update(0.05, &world, &c);
            e.ensure_mob_ids();
            // New mobs appear outside the spawn radius (and may wander in later).
            for m in e.mobs.iter().filter(|m| !old.contains(&m.uid)) {
                let d = c.nearest_player_dist2(m.pos).unwrap().sqrt();
                assert!(d >= SPAWN_MIN_DIST, "{:?} spawned {d} from a player", m.kind);
            }
        }
        // Each player fills their own local monster cap of 70.
        for center in [a, b] {
            let near = e.mobs.iter().filter(|m| m.pos.distance(center) < 160.0).count();
            // A pack (or a zombie horseman, two mobs) started under the cap
            // may finish a few over it, as in Java.
            assert!((60..=75).contains(&near), "{near} monsters near {center}");
        }
    }

    #[test]
    fn spawning_avoids_every_player() {
        let world = Grid::flat(64);
        // A second player stands in the first one's spawn ring.
        let c = Ctx {
            spawning: true,
            ..Ctx::overworld(
                vec![
                    Target::new(PlayerId::HOST, DVec3::new(0.0, 64.0, 0.0), false),
                    Target::new(PlayerId(1), DVec3::new(40.0, 64.0, 0.0), false),
                ],
                0.12,
            )
        };
        let mut e = Entities::new(21);
        let mut spawned = 0;
        for _ in 0..1200 {
            let before = e.mobs.len();
            e.update(0.05, &world, &c);
            // Removals only shrink the list, so anything past `before` is new.
            for m in e.mobs.iter().skip(before) {
                let d = c.nearest_player_dist2(m.pos).unwrap().sqrt();
                assert!(d >= SPAWN_MIN_DIST - 0.5, "{:?} spawned {d:.1} blocks from a player", m.kind);
                spawned += 1;
            }
        }
        assert!(spawned > 10, "{spawned}");
    }

    fn night(player: DVec3) -> Ctx {
        Ctx::overworld(vec![Target::new(PlayerId::HOST, player, true)], 0.1)
    }

    fn run(e: &mut Entities, world: &Grid, c: &Ctx, secs: f64) -> Vec<EntityEvent> {
        (0..(secs * 60.0) as usize).flat_map(|_| e.update(1.0 / 60.0, world, c)).collect()
    }

    #[test]
    fn creeper_hisses_then_explodes_unless_you_run() {
        let world = Grid::flat(10);
        for (charged, power) in [(false, 3.), (true, 6.)] {
            let mut e = Entities::new(3);
            e.spawn(MobKind::Creeper, DVec3::new(0.5, 10.0, 0.5));
            e.mobs[0].lightning_charged = charged;
            let events = run(&mut e, &world, &night(DVec3::new(2.5, 10.0, 0.5)), 2.0);
            let fuse = events.iter().position(|ev| matches!(ev, EntityEvent::Sound { sound: MobSound::Fuse, .. }));
            let boom = events.iter().position(|ev| matches!(ev, EntityEvent::Explosion { power:p, .. } if *p == power));
            assert!(fuse.unwrap() < boom.unwrap(), "{events:?}");
            assert!(e.mobs.is_empty(), "the creeper is gone");
        }
        let mut e = Entities::new(3);

        // Running out of range puts the fuse out.
        e.spawn(MobKind::Creeper, DVec3::new(0.5, 10.0, 0.5));
        run(&mut e, &world, &night(DVec3::new(2.5, 10.0, 0.5)), 0.5);
        assert!(e.mobs[0].fuse > 0.0);
        let events = run(&mut e, &world, &night(DVec3::new(20.5, 10.0, 0.5)), 1.5);
        assert!(!events.iter().any(|ev| matches!(ev, EntityEvent::Explosion { .. })));
        assert_eq!(e.mobs[0].fuse, 0.0);
    }

    const BOW_SPEED_FOR_TEST: f64 = projectile::BOW_SPEED;

    #[test]
    fn player_arrows_hit_whatever_they_reach_first() {
        let world = Grid::flat(10);
        let end = crate::world::end::EndGen::new(5);
        let mut fight = dragon::Fight::new(&end);
        fight.dragon = None;
        let mut crystals = crystal::Crystals::default();
        fight.spawn_pillar_crystals(&mut crystals);
        let c = crystals.list[0].pos;
        // A cow standing just in front of the crystal: one arrow step ends
        // inside both, but it enters the cow first.
        let mut mobs = [Mob::new(MobKind::Cow, DVec3::new(c.x - 0.6, c.y, c.z), 0.0)];
        let per_step = BOW_SPEED_FOR_TEST / 60.0 / 5.0;
        let eye = DVec3::new(c.x - 0.95 - 10.0 * per_step - 0.3, c.y + 1.0, c.z);
        let mut arrow = Arrow::shot(eye, DVec3::X, 1.0, false);
        let mut events = Vec::new();
        for _ in 0..4 {
            let c = ctx(DVec3::new(0.0, 10.0, 0.0));
            let boxes = dragon::Boxes::default();
            let mut rng = Rng::new(1);
            let mut tick = ProjectileTick {
                dt: 1.0 / 60.0,
                ..ProjectileTick::at(&world, &c, &mut mobs, &boxes, &mut rng, &mut events)
            };
            let keep = arrow.update(
                &mut tick,
                &[],
                Some(&mut dragon::Targets {
                    fight: Some(&mut fight),
                    wild: &mut Default::default(),
                    crystals: &mut crystals,
                }),
            );
            if !keep {
                break;
            }
        }
        assert!(events.iter().any(|e| matches!(e, EntityEvent::MobShot { kind: MobKind::Cow, .. })), "{events:?}");
        assert!(mobs[0].health < MobKind::Cow.max_health());
        let mut events = Vec::new();
        fight.update(0.05, &world, &ctx(DVec3::new(0.0, 10.0, 0.0)), &mut Rng::new(1), &mut crystals, &mut events);
        assert_eq!(crystals.len(), 10, "the crystal behind the cow survives");
    }

    /// `AbstractArrow.onHitEntity`: a piercing arrow passes through `level + 1`
    /// mobs, and the next one discards it without damage.
    #[test]
    fn piercing_arrows_pass_through_level_plus_one_mobs() {
        use crate::enchant::{Enchantment, Enchants};
        let world = Grid::flat(10);
        let c = night(DVec3::new(0.5, 10.0, 0.5));
        for (level, hurt) in [(0u8, 1usize), (1, 2), (2, 3), (4, 4)] {
            let mut e = Entities::new(4);
            for x in [4.5, 6.5, 8.5, 10.5] {
                e.spawn(MobKind::Cow, DVec3::new(x, 10.0, 0.5));
            }
            e.shoot_enchanted_for(
                DVec3::new(0.5, 11.0, 0.5),
                DVec3::X,
                1.0,
                false,
                Enchants::NONE.with(Enchantment::Piercing, level),
                PlayerId::HOST,
            );
            run(&mut e, &world, &c, 0.5);
            let damaged = e.mobs.iter().filter(|m| m.health < MobKind::Cow.max_health()).count();
            assert_eq!(damaged, hurt, "piercing {level}");
        }
    }

    #[test]
    fn skeleton_arrows_hit_the_player() {
        let world = Grid::flat(10);
        let mut e = Entities::new(4);
        e.spawn(MobKind::Skeleton, DVec3::new(0.5, 10.0, 0.5));
        let events = run(&mut e, &world, &night(DVec3::new(9.5, 10.0, 0.5)), 5.0);
        assert!(events.iter().any(|ev| matches!(ev, EntityEvent::Sound { sound: MobSound::Bow, .. })));
        let shot = |ev: &EntityEvent| {
            // v1.0 gap Track 8g: the skeleton is the arrow's attacker.
            matches!(ev, EntityEvent::PlayerHit { cause, .. }
                if cause.text == crate::simulation::damage::Cause::SKELETON_ARROW.text && cause.by.is_some())
        };
        assert!(events.iter().any(shot), "{events:?}");

        // Arrows that miss stick in the ground.
        let mut arrow = Arrow::aimed(
            DVec3::new(0.5, 12.0, 0.5),
            DVec3::new(6.0, 10.0, 0.5),
            "was shot by a skeleton",
            &mut Rng::new(1),
        );
        let c = ctx(DVec3::new(50.0, 10.0, 0.0));
        for _ in 0..120 {
            let boxes = dragon::Boxes::default();
            let mut rng = Rng::new(1);
            let mut events = Vec::new();
            let mut tick = ProjectileTick {
                dt: 1.0 / 60.0,
                ..ProjectileTick::at(&world, &c, &mut [], &boxes, &mut rng, &mut events)
            };
            arrow.update(&mut tick, &[], None);
        }
        assert!(arrow.is_stuck() && (9.5..10.5).contains(&arrow.pos.y), "{:?}", arrow.pos);
    }

    #[test]
    fn arrows_a_player_looses_at_villagers_cost_reputation() {
        let world = Grid::flat(10);
        let mut e = Entities::new(4);
        e.spawn(MobKind::Villager, DVec3::new(10.5, 10.0, 0.5));
        e.spawn(MobKind::Villager, DVec3::new(10.5, 10.0, 6.5));
        let c = night(DVec3::new(0.5, 10.0, 0.5));
        e.shoot_arrow(DVec3::new(0.5, 11.6, 0.5), DVec3::X, 1.0, true);
        run(&mut e, &world, &c, 0.5);
        let rep = |e: &Entities, i: usize| e.mobs[i].villager.as_ref().unwrap().gossip.reputation(PlayerId::HOST);
        assert!(e.mobs[0].health < MobKind::Villager.max_health());
        assert_eq!(rep(&e, 0), -25, "minor negative gossip for the villager that was hurt");
        assert_eq!(rep(&e, 1), 0, "a bystander only learns of kills");
    }

    #[test]
    fn player_arrows_hit_mobs_and_can_be_collected() {
        let world = Grid::flat(10);
        let mut e = Entities::new(4);
        e.spawn(MobKind::Zombie, DVec3::new(10.5, 10.0, 0.5));
        let c = night(DVec3::new(0.5, 10.0, 0.5));
        e.shoot_arrow(DVec3::new(0.5, 11.6, 0.5), DVec3::X, 1.0, true);
        let events = run(&mut e, &world, &c, 0.5);
        let hit = events.iter().any(|ev| matches!(ev, EntityEvent::MobShot { kind: MobKind::Zombie, .. }));
        assert!(hit, "{events:?}");
        assert!(e.mobs[0].health < MobKind::Zombie.max_health(), "zombie hurt");
        assert!(!events.iter().any(is_hit), "the shooter isn't hit");

        // A miss sticks in the ground and is picked up by walking over it.
        let mut e = Entities::new(5);
        e.shoot_arrow(DVec3::new(0.5, 11.6, 0.5), DVec3::new(1.0, -0.6, 0.0), 0.5, true);
        run(&mut e, &world, &c, 2.0);
        assert!(e.arrows[0].is_stuck());
        let spot = e.arrows[0].pos.with_y(10.0);
        assert_eq!(e.collect_arrow_stacks(spot + DVec3::X * 5.0).len(), 0);
        assert_eq!(e.collect_arrow_stacks(spot).len(), 1);
        assert!(e.arrows.is_empty());
    }

    #[test]
    fn spiders_hunt_at_night_or_when_hit_and_climb_walls() {
        let world = Grid::flat(10);
        let day = Ctx {
            spawn_light: crate::simulation::lighting::SpawnLight::DAY,
            daylight: 1.0,
            ..night(DVec3::new(5.5, 10.0, 0.5))
        };
        let mut e = Entities::new(6);
        e.spawn(MobKind::Spider, DVec3::new(0.5, 10.0, 0.5));
        run(&mut e, &world, &day, 1.0);
        assert_ne!(e.mobs[0].ai, Ai::Chase, "calm in daylight");
        // R12c: `HurtByTargetGoal` takes the hit's attacker
        // (`getLastHurtByMob`): a hit with none provokes nothing.
        e.mobs[0].damage(1.0, None, &mut Rng::new(2));
        run(&mut e, &world, &day, 0.2);
        assert_ne!(e.mobs[0].ai, Ai::Chase, "no attacker, no target");
        e.mobs[0].set_last_hurt_by(mob::goals::Foe::Player(PlayerId::HOST));
        run(&mut e, &world, &day, 0.2);
        assert_eq!(e.mobs[0].ai, Ai::Chase, "provoked");
        let mut e = Entities::new(6);
        e.spawn(MobKind::Spider, DVec3::new(0.5, 10.0, 0.5));
        // The target search runs one full update in five (`chase`).
        run(&mut e, &world, &night(DVec3::new(5.5, 10.0, 0.5)), 3.0);
        assert_eq!(e.mobs[0].ai, Ai::Chase, "hunts at night");

        // A 4-high wall stops a pig but not a spider, which climbs onto it
        // (and, wandering, won't jump off the far side).
        let mut world = Grid::flat(10);
        for y in 10..14 {
            for z in -3..=3 {
                world.set(IVec3::new(3, y, z), Block::STONE);
            }
        }
        // R12c: the spider's own goal table drives it now (a forced wander
        // no longer moves it), so its climbing is pushed directly: a spider
        // pressing against the wall climbs onto it.
        let mut spider = Mob::new(MobKind::Spider, DVec3::new(0.5, 10.0, 0.5), 0.0);
        let mut climbed = false;
        for _ in 0..240 {
            spider.physics_step(1.0 / 60.0, &world, Some(DVec3::X), 2.0);
            climbed |= spider.pos.y > 13.9 && spider.pos.x > 2.5;
        }
        assert!(climbed, "spider at {:?}", spider.pos);
        let pig = walk_east(&world, Mob::new(MobKind::Pig, DVec3::new(0.5, 10.0, 0.5), 0.0), 4.0);
        assert!(pig.pos.x < 3.0);
    }

    #[test]
    fn mobs_climb_vines_and_ladders_but_only_while_pushing_against_a_wall() {
        // Java `LivingEntity.onClimbable`: any mob in a CLIMBABLE block climbs at 0.2 blocks per
        // tick while it presses a wall and otherwise slides at no more than 0.15.
        let mut world = Grid::flat(10);
        for y in 10..14 {
            for z in -3..=3 {
                world.set(IVec3::new(3, y, z), Block::STONE);
                world.set(IVec3::new(2, y, z), crate::world::overworld_blocks::VINE);
            }
        }
        // v1.2 Track 3: Java's climb is 0.2 a tick less gravity, times 0.98
        // (0.1176 a tick, 2.35 blocks a second), after the walk to the wall.
        let pig = walk_east(&world, Mob::new(MobKind::Pig, DVec3::new(0.5, 10.0, 0.5), 0.0), 4.5);
        assert!(pig.pos.y > 13.0, "a pig climbs the vines: {:?}", pig.pos);
        let mut bare = Grid::flat(10);
        for y in 10..14 {
            for z in -3..=3 {
                bare.set(IVec3::new(3, y, z), Block::STONE);
            }
        }
        let pig = walk_east(&bare, Mob::new(MobKind::Pig, DVec3::new(0.5, 10.0, 0.5), 0.0), 3.0);
        assert!(pig.pos.y < 11.5, "without vines it only hops at the wall: {:?}", pig.pos);
        // Falling through a vine column is slowed to 3 blocks per second.
        let mut fall = Grid::flat(10);
        for y in 10..30 {
            fall.set(IVec3::new(0, y, 0), crate::world::overworld_blocks::VINE);
        }
        let mut pig = Mob::new(MobKind::Pig, DVec3::new(0.5, 29.0, 0.5), 0.0);
        for _ in 0..40 {
            pig.physics_step(0.05, &fall, None, 0.0);
        }
        assert!(pig.vel.y >= -3.0 - 1e-9, "sliding speed {}", pig.vel.y);
    }

    #[test]
    fn zombified_piglins_ignore_you_until_one_is_hit() {
        let world = Grid::flat(10);
        let mut e = Entities::new(12);
        e.spawn(MobKind::ZombifiedPiglin, DVec3::new(0.5, 10.0, 0.5));
        e.spawn(MobKind::ZombifiedPiglin, DVec3::new(8.5, 10.0, 8.5));
        let c = Ctx { dimension: Dimension::Nether, ..night(DVec3::new(2.5, 10.0, 0.5)) };
        assert!(!run(&mut e, &world, &c, 3.0).iter().any(is_hit), "neutral");
        e.attack(0, DVec3::X, 1.0);
        let events = run(&mut e, &world, &c, 3.0);
        let slain = |ev: &EntityEvent| {
            matches!(
                ev,
                EntityEvent::PlayerHit {
                    cause: crate::simulation::damage::Cause { text: "was slain by a zombified piglin", .. },
                    ..
                }
            )
        };
        assert!(events.iter().any(slain), "{events:?}");
        assert_eq!(e.mobs[1].ai, Ai::Chase, "the whole pack is angry");
        assert_eq!(MobKind::from_name("zombified_piglin"), Some(MobKind::ZombifiedPiglin));
    }

    #[test]
    fn endermen_turn_on_a_stare_freeze_while_watched_and_dodge_arrows() {
        let world = Grid::flat(10);
        let mut e = Entities::new(14);
        e.spawn(MobKind::Enderman, DVec3::new(10.5, 10.0, 0.5));
        let player = DVec3::new(0.5, 10.0, 0.5);
        let away = Target { look: DVec3::NEG_X, ..Target::new(PlayerId::HOST, player, true) };
        let calm = Ctx { players: vec![away], ..night(player) };
        let events = run(&mut e, &world, &calm, 2.0);
        assert!(e.mobs[0].ai != Ai::Chase && !events.iter().any(is_hit), "neutral until looked at");

        // Look it in the eyes: it screams and turns hostile.
        let eye = player + DVec3::Y * crate::player::EYE_HEIGHT;
        let gaze = |m: &Mob| (m.pos + DVec3::Y * 2.55 - eye).normalize();
        let staring = Ctx { players: vec![Target { look: gaze(&e.mobs[0]), ..away }], ..night(player) };
        let events = run(&mut e, &world, &staring, 0.5);
        let scream = |ev: &EntityEvent| matches!(ev, EntityEvent::Sound { sound: MobSound::Scream, .. });
        assert!(events.iter().any(scream), "{events:?}");
        assert_eq!(e.mobs[0].ai, Ai::Chase);
        // Frozen while watched from within 16 blocks.
        let at = e.mobs[0].pos;
        let staring = Ctx { players: vec![Target { look: gaze(&e.mobs[0]), ..away }], ..night(player) };
        run(&mut e, &world, &staring, 1.0);
        assert!(e.mobs[0].pos.distance(at) < 0.05, "froze: {at} -> {}", e.mobs[0].pos);
        // Look away and it closes in to hit hard.
        let events = run(&mut e, &world, &calm, 4.0);
        let slain = |ev: &EntityEvent| matches!(ev, EntityEvent::PlayerHit { damage: 7.0, .. });
        assert!(events.iter().any(slain), "{events:?}");

        // Arrows make it teleport away unhurt.
        let mut e = Entities::new(15);
        e.spawn(MobKind::Enderman, DVec3::new(6.5, 10.0, 0.5));
        e.shoot_arrow(DVec3::new(0.5, 11.5, 0.5), DVec3::X, 1.0, false);
        let events = run(&mut e, &world, &calm, 0.5);
        let m = &e.mobs[0];
        assert_eq!(m.health, MobKind::Enderman.max_health());
        assert!(m.pos.distance(DVec3::new(6.5, 10.0, 0.5)) > 1.0, "teleported: {}", m.pos);
        assert!((m.pos.y - 10.0).abs() < 1e-3, "onto the ground: {}", m.pos);
        let vwoop = |ev: &EntityEvent| matches!(ev, EntityEvent::Sound { sound: MobSound::Teleport, .. });
        assert!(events.iter().any(vwoop));
        // v1.14 Track 8: with the trail of entity event 46 where it left.
        let trail = |r: crate::particles::Request| match r {
            crate::particles::Request::EntityTeleport { old, new, width, height } => Some((old, new, width, height)),
            _ => None,
        };
        let trails: Vec<_> = e.particles.drain().filter_map(trail).collect();
        let shape = MobKind::Enderman.shape();
        assert_eq!(trails.len(), events.iter().filter(|ev| vwoop(ev)).count() / 2, "one for each");
        let (old, new, width, height) = trails[0];
        assert!(old == new && old.distance(DVec3::new(6.5, 10.0, 0.5)) < 0.5, "{old} {new}");
        assert_eq!((width, height), ((shape.half_width * 2.0) as f32, shape.height as f32));
        assert_eq!(MobKind::Enderman.loot(), [(crate::item::Item::ENDER_PEARL, 0, 1)]);
    }

    #[test]
    fn water_hurts_endermen_and_makes_them_teleport_without_anger() {
        let mut world = Grid::flat(10);
        for x in -2..=2 {
            for z in -2..=2 {
                world.set(IVec3::new(x, 10, z), Block::WATER);
                world.set(IVec3::new(x, 11, z), Block::WATER);
            }
        }
        let mut e = Entities::new(16);
        e.spawn(MobKind::Enderman, DVec3::new(0.5, 10.0, 0.5));
        let c = night(DVec3::new(40.5, 10.0, 0.5));
        run(&mut e, &world, &c, 3.0);
        let m = &e.mobs[0];
        assert!(m.health < MobKind::Enderman.max_health(), "water hurts");
        assert!(!m.in_water && m.pos.distance(DVec3::new(0.5, 10.0, 0.5)) > 2.0, "escaped: {}", m.pos);
        assert_ne!(m.ai, Ai::Chase, "water doesn't anger it");
    }

    /// A test world with spawner cages.
    struct Caged(Grid, Vec<(IVec3, MobKind)>);

    impl BlockSource for Caged {
        fn block(&self, p: IVec3) -> Option<Block> {
            self.0.block(p)
        }
    }

    impl MobWorld for Caged {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, x: i32, z: i32) -> Option<i32> {
            self.0.surface(x, z)
        }
        fn exposed(&self, p: IVec3) -> bool {
            self.0.exposed(p)
        }
        fn spawners(&self) -> Vec<(IVec3, MobKind)> {
            self.1.clone()
        }
    }

    #[test]
    fn spawners_ignore_dead_players_and_pause_the_delay() {
        let cell = IVec3::new(0, 11, 0);
        let world = Caged(Grid::flat(10), vec![(cell, MobKind::Blaze)]);
        let mut e = Entities::new(17);
        let mut c = ctx(DVec3::new(10.5, 10.0, 0.5));
        c.players[0].alive = false;
        e.run_spawners(2.0, &world, &c);
        assert!(e.mobs.is_empty() && e.spawner_delays.is_empty());

        c.players[0].alive = true;
        e.run_spawners(0.5, &world, &c);
        assert_eq!(e.spawner_delays[&cell], 0.5);
        c.players[0].alive = false;
        e.run_spawners(20.0, &world, &c);
        assert_eq!(e.spawner_delays[&cell], 0.5, "death pauses an active cage");
        assert!(e.mobs.is_empty());

        c.players[0].alive = true;
        e.run_spawners(0.6, &world, &c);
        assert!((1..=4).contains(&e.count(MobKind::Blaze)), "living creative players activate cages too");
        // What the cage's mob is shown to wait goes with the next tick.
        assert_eq!(e.spawner_waits, [cell]);
        e.run_spawners(0.05, &world, &c);
        assert!(e.spawner_waits.is_empty(), "nobody took it, and it doesn't pile up");
    }

    #[test]
    fn spawner_blocks_work_gates_cages() {
        let cell = IVec3::new(0, 11, 0);
        let world = Caged(Grid::flat(10), vec![(cell, MobKind::Blaze)]);
        let c = ctx(DVec3::new(10.5, 10.0, 0.5));
        for works in [true, false] {
            let mut e = Entities::new(17);
            e.spawner_blocks = works;
            for _ in 0..60 {
                e.update(0.05, &world, &c);
            }
            assert_eq!(e.count(MobKind::Blaze) > 0, works, "spawner_blocks_work = {works}");
            assert_eq!(e.spawner_delays.is_empty(), !works);
        }
    }

    #[test]
    fn spawn_wandering_traders_gates_the_trader_spawner() {
        let world = Grid::flat(10);
        let c = ctx(DVec3::new(0.5, 11.0, 0.5));
        for allowed in [true, false] {
            let mut e = Entities::new(21);
            e.trader_spawning = allowed;
            // A trader event rolls once a day with a chance that grows to 75%.
            for _ in 0..400 {
                e.trader_tick(1200.0, &world, &c);
            }
            assert_eq!(e.count(MobKind::WanderingTrader) > 0, allowed, "spawn_wandering_traders = {allowed}");
        }
    }

    /// v0.16 Track G (M5 audit): the mobs the way to the End depends on
    /// drop what the jar's tables give: blaze rods only to players, ender
    /// pearls and ghast tears (for End crystals) on any death.
    #[test]
    fn progression_mobs_drop_their_java_loot() {
        let fx: serde_json::Value =
            serde_json::from_str(include_str!("../../tests/fixtures/java/26.3/dragon_respawn.json")).unwrap();
        for (kind, name, item, id) in [
            (MobKind::Blaze, "blaze", crate::item::Item::BLAZE_ROD, "minecraft:blaze_rod"),
            (MobKind::Enderman, "enderman", crate::item::Item::ENDER_PEARL, "minecraft:ender_pearl"),
            (MobKind::Ghast, "ghast", crate::item::Item::GHAST_TEAR, "minecraft:ghast_tear"),
        ] {
            let pools = fx["loot_tables"][format!("entities/{name}")]["pools"].as_array().unwrap();
            let pool = pools.iter().find(|p| p["entries"][0]["name"] == id).unwrap();
            let player_only = pool["condition"]["type"] == "minecraft:killed_by_player";
            let count = &pool["entries"][0]["modifier"][0]["count"];
            let (min, max) = (count["min"].as_i64().unwrap() as i8, count["max"].as_u64().unwrap() as u8);
            assert!(kind.loot().contains(&(item, min, max)), "{name}");
            for player_kill in [false, true] {
                let mut e = Entities::new(3);
                for _ in 0..64 {
                    e.drop_loot_with_fire(kind, DVec3::new(0.5, 10.0, 0.5), 0, false, player_kill);
                }
                let dropped = e.items.iter().any(|i| i.stack.item == item);
                assert_eq!(dropped, player_kill || !player_only, "{name}, player kill {player_kill}");
            }
        }
    }

    #[test]
    fn mob_drops_gate_loot_and_experience() {
        for loot in [true, false] {
            let mut e = Entities::new(7);
            e.mob_loot = loot;
            e.drop_loot(MobKind::Pig, DVec3::new(0.5, 10.0, 0.5));
            assert_eq!(!e.items.is_empty() && !e.orbs.is_empty(), loot, "mob_drops = {loot}");
            assert_eq!(e.items.is_empty() && e.orbs.is_empty(), !loot, "mob_drops = {loot}");
        }
    }

    #[test]
    fn peaceful_removes_monsters_and_suppresses_spawners() {
        let cell = IVec3::new(0, 11, 0);
        let world = Caged(Grid::flat(10), vec![(cell, MobKind::Blaze)]);
        let mut e = Entities::new(17);
        e.spawn(MobKind::Zombie, DVec3::new(2.5, 11.0, 0.5));
        e.spawn(MobKind::Giant, DVec3::new(6.5, 11.0, 0.5));
        e.spawn(MobKind::Cow, DVec3::new(3.5, 11.0, 0.5));
        let c = ctx(DVec3::new(10.5, 10.0, 0.5));
        for _ in 0..40 {
            e.update_difficulty(0.05, &world, &c, crate::simulation::difficulty::Difficulty::Peaceful);
        }
        assert_eq!(e.count(MobKind::Cow), 1);
        assert!(e.mobs.iter().all(|mob| !mob.kind.is_hostile()));
        assert!(e.spawner_delays.is_empty());
    }

    #[test]
    fn peaceful_keeps_piglins_but_discards_brutes_hoglins_and_zoglins() {
        // Java 26.3 registers piglin brutes, hoglins and zoglins `notInPeaceful()`
        // and plain piglins without it.
        let world = Grid::flat(10);
        let mut e = Entities::new(5);
        for kind in [MobKind::Piglin, MobKind::PiglinBrute, MobKind::Hoglin, MobKind::Zoglin, MobKind::Zombie] {
            e.spawn(kind, DVec3::new(2.5, 11.0, 0.5));
        }
        let c = ctx(DVec3::new(10.5, 10.0, 0.5));
        e.update_difficulty(0.05, &world, &c, crate::simulation::difficulty::Difficulty::Peaceful);
        assert_eq!(e.count(MobKind::Piglin), 1);
        for kind in [MobKind::PiglinBrute, MobKind::Hoglin, MobKind::Zoglin, MobKind::Zombie] {
            assert_eq!(e.count(kind), 0, "{kind:?}");
        }
    }

    #[test]
    fn peaceful_keeps_shulkers_and_discards_the_wither() {
        // Java 26.3 registers the Wither `notInPeaceful()` and the shulker
        // and the sulfur cube without it, so End city shulkers stay.
        assert!(!MobKind::Shulker.despawns_in_peaceful());
        assert!(!MobKind::SulfurCube.despawns_in_peaceful());
        assert!(MobKind::Wither.despawns_in_peaceful());
    }

    #[test]
    fn spawners_work_near_players_up_to_six_mobs() {
        // A closed room around the cage, so nothing wanders off.
        let mut room = Grid::flat(10);
        for a in -5..=5 {
            for y in 10..=17 {
                for (x, z) in [(a, -5), (a, 5), (-5, a), (5, a)] {
                    room.set(IVec3::new(x, y, z), Block::STONE);
                }
            }
            for b in -5..=5 {
                room.set(IVec3::new(a, 17, b), Block::STONE);
            }
        }
        let world = Caged(room, vec![(IVec3::new(0, 11, 0), MobKind::Blaze)]);
        let mut e = Entities::new(17);
        let far = Ctx {
            players: vec![Target::new(PlayerId::HOST, DVec3::new(30.5, 10.0, 0.5), false)],
            ..night(DVec3::ZERO)
        };
        for _ in 0..1200 {
            e.update(0.05, &world, &far);
        }
        assert_eq!(e.count(MobKind::Blaze), 0, "idle with nobody within 16 blocks");
        let near = Ctx { players: vec![Target::new(PlayerId::HOST, DVec3::new(10.5, 10.0, 0.5), false)], ..far };
        for _ in 0..30 {
            e.update(0.05, &world, &near);
        }
        let first = e.count(MobKind::Blaze);
        assert!((1..=4).contains(&first), "a first batch after a second: {first}");
        assert!(e.mobs.iter().all(|m| (m.pos - DVec3::new(0.5, 11.0, 0.5)).abs().max_element() <= 4.6));
        for _ in 0..20 * 300 {
            e.update(0.05, &world, &near);
        }
        assert_eq!(e.count(MobKind::Blaze), 6, "stops at six nearby");
    }

    /// `GhastShootFireballGoal`: the first shot 20 ticks into the charge,
    /// then one every 60 (back to -40, then up to 20) while the target stays
    /// in sight within 64 blocks.
    #[test]
    fn ghasts_fire_every_sixty_ticks_while_they_see_their_target() {
        let world = Grid::flat(0);
        let mut e = Entities::new(21);
        e.spawn(MobKind::Ghast, DVec3::new(0.5, 6.0, 0.5));
        let c = night(DVec3::new(24.5, 4.0, 0.5));
        let mut shots = Vec::new();
        // It floats about meanwhile, so watch while it is still within 64.
        for tick in 0..200 {
            let events = e.update(0.05, &world, &c);
            if events.iter().any(|ev| {
                matches!(ev, EntityEvent::Sound { sound: MobSound::Event(crate::event_cues::Cue::GhastShoot), .. })
            }) {
                shots.push(tick);
            }
        }
        assert!(shots.len() >= 3, "{shots:?}");
        assert!(shots.windows(2).all(|w| w[1] - w[0] == 60), "{shots:?}");

        // R12d: the ghast's goals run on the shared selector, one Java tick
        // per entity update (the game's fixed 20 Hz step), as every goal
        // table does; the 60 Hz case no longer applies.
    }

    /// `Blaze`'s `HurtByTargetGoal(this).setAlertOthers()`: the attacker
    /// becomes the target of the blaze it hit and of every blaze without a
    /// target within the 48-block follow range, 10 up or down.
    #[test]
    fn hurt_blazes_alert_blazes_within_their_follow_range() {
        // R12d: the blaze's target table (`mob::hostile`): its
        // `HurtByTargetGoal` reads `getLastHurtByMob` on a full update and
        // alerts the others in the same pass. The player stands beyond every
        // blaze's 48-block follow range, so only the hurt-by goal (which has
        // no range) and its alert target them.
        use super::mob::goals::Foe;
        let spots = [DVec3::ZERO, DVec3::new(40.0, 5.0, 0.0), DVec3::new(0.0, 20.0, 0.0), DVec3::new(60.0, 0.0, 0.0)];
        let fresh = || {
            let mut e = Entities::new(8);
            for p in spots {
                e.spawn(MobKind::Blaze, p);
            }
            e.ensure_mob_ids();
            e
        };
        let world = Grid::flat(-100);
        let ctx = |targetable| Ctx {
            players: vec![Target::new(PlayerId(3), DVec3::new(0.0, 1.0, 60.0), targetable)],
            ..ctx(DVec3::ZERO)
        };
        let targets = |e: &Entities| e.mobs.iter().map(|m| m.hostile_target()).collect::<Vec<_>>();
        // A creative attacker changes nothing.
        let mut e = fresh();
        e.mobs[0].set_last_hurt_by(Foe::Player(PlayerId(3)));
        e.update(0.05, &world, &ctx(false));
        assert!(targets(&e).iter().all(Option::is_none));
        // Only the latest attacker counts.
        let mut e = fresh();
        e.mobs[0].set_last_hurt_by(Foe::Player(PlayerId(3)));
        e.mobs[0].set_last_hurt_by(Foe::Player(PlayerId(9)));
        e.update(0.05, &world, &ctx(true));
        assert!(targets(&e).iter().all(Option::is_none));
        let mut e = fresh();
        e.mobs[0].set_last_hurt_by(Foe::Player(PlayerId(9)));
        e.mobs[0].set_last_hurt_by(Foe::Player(PlayerId(3)));
        e.update(0.05, &world, &ctx(true));
        let p = Some(Foe::Player(PlayerId(3)));
        assert_eq!(targets(&e), vec![p, p, None, None]);
    }

    #[test]
    fn blazes_hover_shoot_fireball_bursts_and_shrug_off_fire() {
        let mut world = Grid::flat(10);
        for x in -1..=1 {
            for z in -1..=1 {
                world.set(IVec3::new(x, 9, z), Block::LAVA);
            }
        }
        let mut e = Entities::new(18);
        e.spawn(MobKind::Blaze, DVec3::new(0.5, 14.0, 0.5));
        let c = night(DVec3::new(12.5, 10.0, 0.5));
        // R12d: its goals run on the shared selector, one Java tick per
        // entity update, so this runs the game's 20 Hz step.
        let run = |e: &mut Entities, secs: f64| -> Vec<EntityEvent> {
            (0..(secs * 20.0) as usize).flat_map(|_| e.update(0.05, &world, &c)).collect()
        };
        let events = run(&mut e, 0.5);
        assert!(e.mobs[0].pos.y > 12.5, "sinks slowly: {}", e.mobs[0].pos);
        let events: Vec<_> = events.into_iter().chain(run(&mut e, 6.0)).collect();
        let shots =
            events.iter().filter(|ev| matches!(ev, EntityEvent::Sound { sound: MobSound::Fireball, .. })).count();
        assert_eq!(shots, 3, "one burst of three after charging");
        // R12d: `BlazeAttackGoal`'s spread (`2.297 * sqrt(sqrt(d)) * 0.5`
        // across) scatters the burst about the player; it flew their way.
        let toward = |ev: &&EntityEvent| {
            matches!(ev, EntityEvent::ProjectileBlockHit { pos, burning: true, mob_owned: true, .. } if pos.x > 5.0)
                || matches!(ev, EntityEvent::Ignite { player: PlayerId::HOST, .. })
        };
        assert!(events.iter().filter(toward).count() >= 1, "{events:?}");
        assert_eq!(e.mobs[0].health, MobKind::Blaze.max_health(), "lava below never hurt it");
        assert_eq!(MobKind::Blaze.loot(), [(crate::item::Item::BLAZE_ROD, 0, 1)]);
        assert_eq!(MobKind::Blaze.xp(&mut Rng::new(1)), 10);
    }

    #[test]
    fn nether_spawns_only_nether_mobs_in_caverns() {
        // A cavern: floor at y = 40, roof of stone above y = 60.
        let mut world = Grid::flat(41);
        for x in -80..=80 {
            for z in -80..=80 {
                world.set(IVec3::new(x, 60, z), Block::STONE);
            }
        }
        let mut e = Entities::new(13);
        let c = Ctx { spawning: true, dimension: Dimension::Nether, ..night(DVec3::new(0.0, 41.0, 0.0)) };
        for _ in 0..600 {
            e.update(0.05, &world, &c);
        }
        assert!(e.count(MobKind::ZombifiedPiglin) > 0);
        assert!(e.mobs.iter().all(|m| {
            matches!(
                m.kind,
                MobKind::ZombifiedPiglin | MobKind::Enderman | MobKind::MagmaCube | MobKind::Ghast | MobKind::Piglin
            ) || m.chicken_jockey()
        }));
    }

    /// A Nether cavern in one biome.
    struct Biomed(Grid, crate::world::nether_biome::NetherBiome);

    impl BlockSource for Biomed {
        fn block(&self, p: IVec3) -> Option<Block> {
            self.0.block(p)
        }
    }

    impl MobWorld for Biomed {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, x: i32, z: i32) -> Option<i32> {
            self.0.surface(x, z)
        }
        fn exposed(&self, _: IVec3) -> bool {
            false
        }
        fn nether_biome(&self, _: i32, _: i32) -> Option<crate::world::nether_biome::NetherBiome> {
            Some(self.1)
        }
    }

    struct Counted(Biomed, std::cell::Cell<usize>);

    impl BlockSource for Counted {
        fn block(&self, p: IVec3) -> Option<Block> {
            self.0.block(p)
        }
    }

    impl MobWorld for Counted {
        fn loaded(&self, p: IVec3) -> bool {
            self.0.loaded(p)
        }
        fn surface(&self, x: i32, z: i32) -> Option<i32> {
            self.0.surface(x, z)
        }
        fn exposed(&self, p: IVec3) -> bool {
            self.0.exposed(p)
        }
        fn nether_biome(&self, x: i32, z: i32) -> Option<crate::world::nether_biome::NetherBiome> {
            self.0.nether_biome(x, z)
        }
        fn nether_biome_at(&self, p: IVec3) -> Option<crate::world::nether_biome::NetherBiome> {
            self.1.set(self.1.get() + 1);
            self.0.nether_biome_at(p)
        }
    }

    #[test]
    fn spawn_costs_space_out_soul_sand_valley_and_warped_forest_mobs() {
        // Java `SpawnState.canSpawn`: the new mob's charge times the sum of
        // charge / distance over existing mobs must stay within the energy
        // budget (soul sand valley 0.7 against 0.15, warped forest endermen 1.0
        // against 0.12). The values come from the biome JSON pinned in the
        // Nether biome source.
        use crate::world::nether_biome::{NetherBiome, NetherMob};
        let at = |x: i32| IVec3::new(x, 41, 0);
        let valley = Biomed(Grid::flat(41), NetherBiome::SoulSandValley);
        let mut e = Entities::new(3);
        e.spawn(MobKind::Skeleton, DVec3::new(0.5, 41.0, 0.5));
        // 0.7 * 0.7 / 3 = 0.163 is over budget; at four blocks 0.1225 is within it.
        assert!(!e.nether_cost_allows(&valley, MobKind::Ghast, at(3)));
        assert!(e.nether_cost_allows(&valley, MobKind::Ghast, at(4)));
        // A third charged mob at eight blocks tips a spot four blocks from the first.
        e.spawn(MobKind::Strider, DVec3::new(8.5, 41.0, 0.5));
        e.spawn(MobKind::Enderman, DVec3::new(-8.5, 41.0, 0.5));
        assert!(!e.nether_cost_allows(&valley, MobKind::Skeleton, at(4)));
        // Mobs with no cost in the biome are never refused, nor are persistent ones counted.
        assert!(e.nether_cost_allows(&valley, MobKind::ZombifiedPiglin, at(0)));
        let mut persistent = Entities::new(4);
        persistent.spawn(MobKind::Skeleton, DVec3::new(0.5, 41.0, 0.5));
        persistent.mobs[0].persistent = true;
        assert!(persistent.nether_cost_allows(&valley, MobKind::Ghast, at(1)));
        // The wastes charge nothing.
        let wastes = Biomed(Grid::flat(41), NetherBiome::NetherWastes);
        assert!(e.nether_cost_allows(&wastes, MobKind::Skeleton, at(1)));
        // Warped forests only charge endermen: 1.0 / d <= 0.12 needs nine blocks.
        let warped = Biomed(Grid::flat(41), NetherBiome::WarpedForest);
        let mut w = Entities::new(5);
        w.spawn(MobKind::Enderman, DVec3::new(0.5, 41.0, 0.5));
        assert!(!w.nether_cost_allows(&warped, MobKind::Enderman, at(8)));
        assert!(w.nether_cost_allows(&warped, MobKind::Enderman, at(9)));
        assert!(w.nether_cost_allows(&warped, MobKind::Hoglin, at(1)));
        assert_eq!(NetherBiome::SoulSandValley.spawn_cost(NetherMob::Piglin), None);
    }

    #[test]
    fn nether_potential_extends_as_mobs_spawn() {
        use crate::world::nether_biome::NetherBiome;
        let at = |x: i32| IVec3::new(x, 41, 0);
        let valley = Biomed(Grid::flat(41), NetherBiome::SoulSandValley);
        let mut e = Entities::new(3);
        e.spawn(MobKind::Skeleton, DVec3::new(0.5, 41.0, 0.5));
        let mut potential = NetherPotential::default();
        assert!(e.nether_cost_allows_in(&valley, &mut potential, MobKind::Ghast, at(4)));

        e.spawn(MobKind::Strider, DVec3::new(8.5, 41.0, 0.5));
        e.mobs.last_mut().unwrap().persistent = false;
        e.spawn(MobKind::Enderman, DVec3::new(-8.5, 41.0, 0.5));
        let shared = e.nether_cost_allows_in(&valley, &mut potential, MobKind::Skeleton, at(4));
        assert!(!shared);
        assert_eq!(shared, e.nether_cost_allows(&valley, MobKind::Skeleton, at(4)));
        assert_eq!(potential.seen, 3);
        assert_eq!(potential.charges.len(), 3);

        let mut fresh = NetherPotential::default();
        assert!(e.nether_cost_allows_in(&valley, &mut fresh, MobKind::ZombifiedPiglin, at(0)));
        assert_eq!(fresh.seen, 0);
    }

    #[test]
    fn nether_potential_reads_each_mob_once_per_pass() {
        use crate::world::nether_biome::NetherBiome;
        let world = Counted(Biomed(Grid::flat(41), NetherBiome::SoulSandValley), std::cell::Cell::new(0));
        let mut e = Entities::new(3);
        for i in 0..10 {
            e.spawn(MobKind::Skeleton, DVec3::new(20.5 + 3.0 * f64::from(i), 41.0, 0.5));
            e.mobs.last_mut().unwrap().persistent = false;
        }
        let mut potential = NetherPotential::default();
        for x in -20..=-16 {
            let _ = e.nether_cost_allows_in(&world, &mut potential, MobKind::Ghast, IVec3::new(x, 41, 0));
        }
        // Five candidate lookups plus one per mob; the old scan did 5 × 11 lookups.
        assert_eq!(world.1.get(), 5 + 10);

        world.1.set(0);
        let mut fresh = NetherPotential::default();
        assert!(e.nether_cost_allows_in(&world, &mut fresh, MobKind::ZombifiedPiglin, IVec3::new(0, 41, 0)));
        assert_eq!(world.1.get(), 1);
        assert_eq!(fresh.seen, 0);
    }

    #[test]
    fn nether_potential_rereads_mobs_after_invalidate() {
        use crate::world::nether_biome::NetherBiome;
        let at = |x: i32| IVec3::new(x, 41, 0);
        let valley = Biomed(Grid::flat(41), NetherBiome::SoulSandValley);
        let mut e = Entities::new(3);
        e.spawn(MobKind::Skeleton, DVec3::new(0.5, 41.0, 0.5));
        let mut potential = NetherPotential::default();
        assert!(!e.nether_cost_allows_in(&valley, &mut potential, MobKind::Ghast, at(3)));

        e.mobs[0].pos = DVec3::new(10.5, 41.0, 0.5);
        potential.invalidate();
        let reread = e.nether_cost_allows_in(&valley, &mut potential, MobKind::Ghast, at(3));
        assert!(reread);
        assert_eq!(reread, e.nether_cost_allows(&valley, MobKind::Ghast, at(3)));
    }

    #[test]
    fn nether_biomes_use_their_own_spawn_lists() {
        use crate::world::nether_biome::NetherBiome;
        let cavern = || {
            let mut world = Grid::flat(41);
            for x in -80..=80 {
                for z in -80..=80 {
                    world.set(IVec3::new(x, 60, z), Block::STONE);
                }
            }
            world
        };
        let c = Ctx { spawning: true, dimension: Dimension::Nether, ..night(DVec3::new(0.0, 41.0, 0.0)) };
        let mut valley = Entities::new(31);
        let world = Biomed(cavern(), NetherBiome::SoulSandValley);
        for _ in 0..1500 {
            valley.update(0.05, &world, &c);
        }
        assert!(valley.count(MobKind::Skeleton) > 0, "soul sand valleys spawn skeletons");
        assert_eq!(valley.count(MobKind::ZombifiedPiglin), 0);
        assert_eq!(valley.count(MobKind::MagmaCube), 0);
        let mut deltas = Entities::new(32);
        let world = Biomed(cavern(), NetherBiome::BasaltDeltas);
        for _ in 0..1500 {
            deltas.update(0.05, &world, &c);
        }
        assert!(deltas.count(MobKind::MagmaCube) > 0, "basalt deltas swarm with magma cubes");
        assert!(deltas.mobs.iter().all(|m| matches!(m.kind, MobKind::MagmaCube | MobKind::Ghast)));
        let mut crimson = Entities::new(33);
        let world = Biomed(cavern(), NetherBiome::CrimsonForest);
        for _ in 0..1500 {
            crimson.update(0.05, &world, &c);
        }
        assert!(crimson.count(MobKind::Hoglin) > 0, "crimson forests spawn hoglins");
        assert!(
            crimson.mobs.iter().all(|m| matches!(m.kind, MobKind::Hoglin | MobKind::Piglin | MobKind::ZombifiedPiglin)),
            "crimson forest list only"
        );
        let mut warped = Entities::new(34);
        let world = Biomed(cavern(), NetherBiome::WarpedForest);
        for _ in 0..1500 {
            warped.update(0.05, &world, &c);
        }
        assert!(warped.mobs.iter().all(|m| m.kind == MobKind::Enderman), "warped forests spawn only endermen");
    }

    #[test]
    fn striders_spawn_on_lava_seas_in_every_nether_biome() {
        use crate::world::nether_biome::NetherBiome;
        let sea = crate::world::nether::LAVA_SEA;
        let mut grid = Grid::flat(sea - 4);
        for x in -80..=80 {
            for z in -80..=80 {
                for y in sea - 4..=sea {
                    grid.set(IVec3::new(x, y, z), Block::LAVA);
                }
            }
        }
        let world = Biomed(grid, NetherBiome::WarpedForest);
        let c = Ctx { spawning: true, dimension: Dimension::Nether, ..night(DVec3::new(0.0, sea as f64 + 1.0, 0.0)) };
        let mut e = Entities::new(35);
        for _ in 0..1500 {
            e.update(0.05, &world, &c);
        }
        assert!(e.count(MobKind::Strider) > 0, "no striders on the lava");
    }

    /// A Nether cavern where everything with x > 20 is fortress.
    struct Fortressed(Grid);

    impl BlockSource for Fortressed {
        fn block(&self, p: IVec3) -> Option<Block> {
            self.0.block(p)
        }
    }

    impl MobWorld for Fortressed {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, x: i32, z: i32) -> Option<i32> {
            self.0.surface(x, z)
        }
        fn exposed(&self, _: IVec3) -> bool {
            false
        }
        fn in_fortress(&self, p: IVec3) -> bool {
            p.x > 20
        }
    }

    #[test]
    fn fortresses_spawn_blazes_and_skeletons_only_inside() {
        let mut e = Entities::new(21);
        let world = Fortressed(Grid::flat(61));
        let c = Ctx { spawning: true, dimension: Dimension::Nether, ..night(DVec3::new(0.0, 61.0, 0.0)) };
        // Check each where it first appears: they may wander out later.
        let mut seen = rustc_hash::FxHashSet::default();
        for _ in 0..2000 {
            e.update(0.05, &world, &c);
            for m in e.mobs.iter().filter(|m| matches!(m.kind, MobKind::Blaze | MobKind::Skeleton)) {
                if seen.insert(m.uid) {
                    assert!(m.pos.x > 20.0, "{:?} spawned outside the fortress at {:?}", m.kind, m.pos);
                }
            }
        }
        assert!(e.count(MobKind::Blaze) > 0, "no fortress blazes");
    }

    #[test]
    fn tnt_blows_after_its_fuse() {
        let world = Grid::flat(10);
        let mut e = Entities::new(14);
        e.prime_tnt(IVec3::new(0, 10, 0), false, None);
        let c = ctx(DVec3::new(30.0, 10.0, 0.0));
        let early = run(&mut e, &world, &c, 3.5);
        assert!(!early.iter().any(|ev| matches!(ev, EntityEvent::Explosion { .. })));
        assert!((e.tnt[0].pos.y - 10.0).abs() < 1e-3, "landed: {:?}", e.tnt[0].pos);
        let late = run(&mut e, &world, &c, 1.0);
        let boom = |ev: &EntityEvent| {
            matches!(ev, EntityEvent::Explosion { power: tnt::POWER, cause: crate::simulation::damage::Cause::TNT, .. })
        };
        assert!(late.iter().any(boom), "{late:?}");
        assert!(e.tnt.is_empty());
    }

    #[test]
    fn primed_tnt_fizzles_without_tnt_explodes() {
        let world = Grid::flat(10);
        let c = ctx(DVec3::new(30.0, 10.0, 0.0));
        for explodes in [true, false] {
            let mut e = Entities::new(14);
            e.tnt_explodes = explodes;
            e.prime_tnt(IVec3::new(0, 10, 0), false, None);
            let events = run(&mut e, &world, &c, 5.0);
            let booms = events
                .iter()
                .filter(|ev| matches!(ev, EntityEvent::Explosion { cause: crate::simulation::damage::Cause::TNT, .. }))
                .count();
            assert_eq!(booms, usize::from(explodes), "tnt_explodes = {explodes}");
            assert!(e.tnt.is_empty(), "the entity is discarded either way");
        }
    }

    #[test]
    fn dead_owners_pearls_are_discarded() {
        let mut e = Entities::new(3);
        let mut rng = Rng::new(1);
        for owner in [PlayerId::HOST, PlayerId(4)] {
            e.pearls.push(pearl::Pearl::thrown(owner, DVec3::new(0.0, 10.0, 0.0), DVec3::X, DVec3::ZERO, &mut rng));
        }
        e.discard_pearls_of_dead(|owner| owner == PlayerId(4));
        assert_eq!(e.pearls.iter().map(|p| p.owner).collect::<Vec<_>>(), [Some(PlayerId::HOST)]);
        e.discard_pearls_of_dead(|_| false);
        assert_eq!(e.pearls.len(), 1);
    }

    #[test]
    fn chickens_flutter_down() {
        let world = Grid::flat(10);
        let mut chicken = Mob::new(MobKind::Chicken, DVec3::new(0.5, 30.0, 0.5), 0.0);
        let mut rng = Rng::new(1);
        for _ in 0..60 {
            chicken.update(1.0 / 60.0, &world, &ctx(DVec3::new(50.0, 10.0, 0.0)), &mut rng, &mut Vec::new());
        }
        assert!(chicken.vel.y >= -2.5 && chicken.pos.y > 26.0, "{:?}", chicken.pos);
    }

    #[test]
    fn explosions_destroy_dropped_items_and_orbs_near_them() {
        use crate::world::vibration::GameEvent;
        let world = Grid::flat(10);
        let center = DVec3::new(0.5, 10.5, 0.5);
        let mut e = Entities::new(9);
        let mut rng = Rng::new(2);
        let stack = crate::inventory::Stack::new(crate::item::Item::DIAMOND, 3);
        // Beside the blast, and 7.4 blocks out: power 4 reaches 8 blocks, and
        // there the damage, (impact² + impact) / 2 * 56 + 1 with impact
        // about 0.07, is about 3.2. Java keeps whole health points, so the
        // far item keeps one of its 5 (at 7 blocks, 4.9 would leave none).
        for x in [1.0, 7.9] {
            e.items.push(ItemEntity::new(stack, DVec3::new(x, 10.0, 0.5), DVec3::ZERO, 0.0, &mut rng));
            e.orbs.push(orb::XpOrb::new(3, DVec3::new(x, 10.0, 0.5), &mut rng));
            e.orbs.last_mut().unwrap().vel = DVec3::ZERO;
        }
        let by = PlayerId(6);
        e.explode_by(&world, center, 4.0, (true, true), Some(trident::Owner::Player(by)));
        let source = EventSource::player(by, false);
        // ItemEntity posts even on the fatal hit. ExperienceOrb posts nothing.
        let events = [1.0, 7.9].map(|x| (DVec3::new(x, 10., 0.5), GameEvent::EntityDamage, source, None));
        assert_eq!(e.sculk.events, events);
        assert_eq!(e.items.len(), 1, "the near item is gone");
        assert_eq!(e.items[0].health, 1);
        assert!(e.items[0].vel.x > 0.0, "and the far one pushed away");
        assert_eq!(e.orbs.len(), 1, "so is the near orb");
        assert_eq!(e.orbs[0].health, 1);
        // Their health saves.
        let saved = e.items[0].serialize();
        assert_eq!(saved.split(',').nth(5), Some("1"), "saved item health");
        assert_eq!(ItemEntity::deserialize(&saved, &mut rng).map(|i| i.health), Some(1));
        let saved = e.orbs[0].serialize();
        assert_eq!(orb::XpOrb::deserialize(&saved, &mut rng).map(|o| o.health), Some(1));
        let fresh = ItemEntity::new(stack, DVec3::ZERO, DVec3::ZERO, 0.0, &mut rng);
        // v1.0 R9: every item saves its health and Java's `Rotation` yaw.
        assert_eq!(fresh.serialize().split(',').count(), 7, "fields in a fresh item record");
        // A blast that breaks no blocks (a mob's without mob griefing)
        // spares items but not orbs.
        let mut e = Entities::new(9);
        e.items.push(ItemEntity::new(stack, DVec3::new(1.0, 10.0, 0.5), DVec3::ZERO, 0.0, &mut rng));
        e.orbs.push(orb::XpOrb::new(3, DVec3::new(1.0, 10.0, 0.5), &mut rng));
        e.explode_by(&world, center, 4.0, (false, false), None);
        assert_eq!((e.items.len(), e.items[0].health, e.orbs.len()), (1, 5, 0));
        assert!(e.sculk.events.is_empty());
    }

    /// v1.0 second gap round R15 (ENV-03): a bolt destroys a dropped
    /// bundle or shulker box and it spills what it holds, as an explosion's
    /// does (`ItemEntity.hurtServer`'s `onDestroyed`).
    #[test]
    fn a_container_item_struck_by_lightning_spills_its_contents() {
        use crate::content::bundle;
        use crate::inventory::{Stack, components::Payload};
        let mut e = Entities::new(9);
        let mut rng = Rng::new(2);
        let held = [Stack::new(crate::item::Item::DIAMOND, 3), Stack::new(crate::item::Item::STICK, 5)];
        let at = DVec3::new(1.0, 10.0, 0.5);
        let filled = Stack::new(bundle::BUNDLE, 1).with_payload(Payload::Bundle(held.to_vec()));
        e.items.push(ItemEntity::new(filled, at, DVec3::ZERO, 0.0, &mut rng));
        let shulker = crate::content::shulker_box::item(None);
        let boxed = Stack::new(shulker, 1).with_payload(Payload::Container(vec![None, Some(held[1])]));
        e.items.push(ItemEntity::new(boxed, at, DVec3::ZERO, 0.0, &mut rng));
        e.thunder_hit_objects(at);
        let stacks: Vec<Stack> = e.items.iter().map(|i| i.stack).collect();
        assert_eq!(stacks, [held[0], held[1], held[1]], "the containers are gone, their stacks left");
        assert!(e.items.iter().all(|i| i.pos == at && i.vel.y == 4.0));
    }

    #[test]
    fn a_bundle_blown_up_spills_its_contents_where_it_lay() {
        use crate::content::bundle;
        use crate::inventory::{Stack, components::Payload};
        let world = Grid::flat(10);
        let mut e = Entities::new(9);
        let mut rng = Rng::new(2);
        let held = [Stack::new(crate::item::Item::DIAMOND, 3), Stack::new(crate::item::Item::STICK, 5)];
        let filled = Stack::new(bundle::BUNDLE, 1).with_payload(Payload::Bundle(held.to_vec()));
        let at = DVec3::new(1.0, 10.0, 0.5);
        e.items.push(ItemEntity::new(filled, at, DVec3::ZERO, 0.0, &mut rng));
        e.explode(&world, DVec3::new(0.5, 10.5, 0.5), 4.0);
        // `BundleItem.onDestroyed`: the bundle is gone and its stacks lie
        // where it was, front first, each thrown up at 0.2 a tick.
        let stacks: Vec<Stack> = e.items.iter().map(|i| i.stack).collect();
        assert_eq!(stacks, held);
        for item in &e.items {
            assert_eq!(item.pos, at);
            assert_eq!(item.vel.y, 4.0);
            assert!(item.vel.x.abs() <= 2.0 && item.vel.z.abs() <= 2.0);
            assert_eq!(item.pickup_delay, 0.0);
        }
        // Anything else burns or blows up with nothing to spill.
        let mut e = Entities::new(9);
        e.spill_destroyed(&ItemEntity::new(held[0], at, DVec3::ZERO, 0.0, &mut rng));
        assert!(e.items.is_empty());
        // v1.0 gap track 6b: a shulker box spills its `container` in slot
        // order, empty slots skipped (`BlockItem.onDestroyed`).
        let slots = vec![None, Some(held[1]), None, Some(held[0])];
        let shulker = crate::content::shulker_box::item(None);
        let filled = Stack::new(shulker, 1).with_payload(Payload::Container(slots));
        let mut e = Entities::new(9);
        e.items.push(ItemEntity::new(filled, at, DVec3::ZERO, 0.0, &mut rng));
        e.explode(&world, DVec3::new(0.5, 10.5, 0.5), 4.0);
        let stacks: Vec<Stack> = e.items.iter().map(|i| i.stack).collect();
        assert_eq!(stacks, [held[1], held[0]]);
        assert!(e.items.iter().all(|i| i.pos == at && i.pickup_delay == 0.0));
    }

    #[test]
    fn explosions_fall_off_with_distance_and_kill_nearby_mobs() {
        // `getEntityDamageAmount`, unrounded; one point at the edge of reach.
        assert_eq!(explosion_damage(3.0, 0.0, 1.0), Some((43.0, 1.0)));
        assert_eq!(explosion_damage(3.0, 3.0, 1.0), Some((16.75, 0.5)));
        assert_eq!(explosion_damage(3.0, 3.0, 0.5).unwrap().0, 0.3125 * 21.0 + 1.0);
        assert_eq!(explosion_damage(3.0, 6.0, 1.0), Some((1.0, 0.0)));
        assert_eq!(explosion_damage(3.0, 6.01, 1.0), None);

        let mut e = Entities::new(7);
        e.spawn(MobKind::Pig, DVec3::new(1.0, 10.0, 0.0));
        e.spawn(MobKind::Pig, DVec3::new(20.0, 10.0, 0.0));
        e.explode(&Grid::flat(10), DVec3::new(0.0, 10.5, 0.0), 3.0);
        assert!(!e.mobs[0].alive() && e.mobs[0].vel.x > 0.0);
        assert!(e.mobs[1].alive());
        let large =
            |p: crate::particles::Request| matches!(p, crate::particles::Request::Explosion { large: true, .. });
        assert!(e.particles.drain().any(large));
        // v1.14 Track 8: `ServerExplosion.isSmall`: under two blocks across,
        // or leaving the blocks.
        for (power, breaks) in [(1.0, true), (3.0, false)] {
            e.explode_by(&Grid::flat(10), DVec3::new(0.0, 10.5, 0.0), power, (false, breaks), None);
            let made: Vec<_> = e.particles.drain().collect();
            assert!(!made.is_empty() && !made.into_iter().any(large), "{power} {breaks}");
        }
    }

    #[test]
    fn loot_rolls_stay_in_range() {
        let mut rng = Rng::new(9);
        for kind in MobKind::ALL.into_iter().filter(|k| !k.loot().is_empty()) {
            let mut seen_any = false;
            for _ in 0..200 {
                for (item, n) in kind.drops(&mut rng, 0) {
                    let Some(&(_, lo, hi)) = kind.loot().iter().find(|l| l.0 == item) else {
                        assert_eq!(n, 1, "{kind:?} rare drop {}", item.name());
                        continue;
                    };
                    assert!((lo.max(1) as u8..=hi).contains(&n), "{kind:?} dropped {n} of {}", item.name());
                    seen_any = true;
                }
            }
            assert!(seen_any, "{kind:?} never dropped anything");
        }
    }
}

#[cfg(test)]
mod colored_sheep_tests {
    use super::*;
    use crate::{color::DyeColor, item::Item};
    #[test]
    fn dye_shear_and_death_keep_the_sheeps_color() {
        let mut e = Entities::new(7);
        e.spawn(MobKind::Sheep, DVec3::ZERO);
        for color in DyeColor::ALL {
            e.mobs[0].sheared = false;
            e.mobs[0].wool_color = if color == DyeColor::White { DyeColor::Black } else { DyeColor::White };
            assert_eq!(e.use_on_sheep(0, color.dye()), Some(false));
            assert_eq!(e.use_on_sheep(0, color.dye()), None);
            assert_eq!(e.use_on_sheep(0, Item::SHEARS), Some(true));
            assert_eq!(e.use_on_sheep(0, Item::SHEARS), None);
            assert_eq!(e.items.last().unwrap().stack.item, Item::from(Block::wool(color)));
            assert!((1..=3).contains(&e.items.last().unwrap().stack.count));
        }
        e.items.clear();
        e.mobs[0].dying = Some(0.0);
        e.drop_loot(MobKind::Sheep, DVec3::ZERO);
        assert!(e.items.iter().all(|i| i.stack.item == Item::RAW_MUTTON), "sheared sheep drop mutton, no wool");
        e.items.clear();
        e.mobs[0].sheared = false;
        e.drop_loot(MobKind::Sheep, DVec3::ZERO);
        assert_eq!(e.items[0].stack.item, Item::from(Block::wool(DyeColor::Black)));
        assert_eq!(e.items[0].stack.count, 1);
    }
}
