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
        }
    }
}

/// Java's sound category for one of these events, as the audio side maps
/// it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Category {
    Blocks,
    Neutral,
    Hostile,
    Players,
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

use Pitch::{Fixed, Shot, Throw, Triangle, Uniform};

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
    SkeletonShoot => "entity.skeleton.shoot", 1.0, Shot, Hostile;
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

    /// Dense index in [`Cue::ALL`].
    pub fn index(self) -> usize {
        Cue::ALL.iter().position(|&c| c == self).unwrap_or(0)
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
    }
}
