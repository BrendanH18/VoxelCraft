//! v1.14 Track 4: the parts of going to bed and passing the night that no
//! adapter owns: what Java 26.4.1 asks before a player may lie down
//! (`ServerPlayer.startSleepInBed`, the Overworld's `BedRule`,
//! `Player.BedSleepingProblem`), and how a level counts its sleepers
//! (`SleepStatus`)
//! ([verification record](../../docs/verification/2026-12-22-v1.14-track-4-nights.md)).

use glam::{DVec3, IVec3};

use super::lighting::SpawnLight;
use crate::datapack::game_tags::{BlockTag, block_or};
use crate::physics;
use crate::world::World;
use crate::world::terrain::Dimension;

/// `Player.SLEEP_DURATION`: the ticks in bed after which a player sleeps
/// deeply (`isSleepingLongEnough`).
pub const SLEEP_TICKS: u32 = 100;
/// The screen clears over this many ticks once the player gets up
/// (`Player.WAKE_UP_DURATION`).
pub const WAKE_UP_TICKS: u32 = 10;
/// `CAT_WAKING_UP_GIFT_CHANCE` in the `overworld_day` timeline: cats may
/// bring a gift from this tick of the day...
const GIFTS_FROM: u32 = 23_667;
/// ...until this one.
const GIFTS_UNTIL: u32 = 362;

/// `block.minecraft.set_spawn`, sent to chat (`sendSystemMessage`).
pub const SPAWN_SET: &str = "Respawn point set";
/// `sleep.not_possible`: `players_sleeping_percentage` above 100.
pub const NOT_POSSIBLE: &str = "No amount of rest can pass this night";
/// `sleep.skipping_night`.
pub const SKIPPING_NIGHT: &str = "Sleeping through this night";

/// Why a player can't lie down (`Player.BedSleepingProblem`, the bed rule's
/// own message and an occupied bed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BedProblem {
    TooFarAway,
    Obstructed,
    /// The Overworld's `BedRule.errorMessage`.
    NotDark,
    NotSafe,
    Occupied,
}

impl BedProblem {
    /// The overlay message, as Java's English language file words it.
    pub fn message(self) -> &'static str {
        match self {
            Self::TooFarAway => "You may not rest now; the bed is too far away",
            Self::Obstructed => "This bed is obstructed",
            Self::NotDark => "You can sleep only at night or during thunderstorms",
            Self::NotSafe => "You may not rest now; there are monsters nearby",
            Self::Occupied => "This bed is occupied",
        }
    }
}

/// `BedRule.Rule.WHEN_DARK` in a level: `Level.isDarkOutside`, a sky
/// darkened by 4 or more. `ticks` is the day clock, `rain` and `thunder`
/// the faded weather levels. Night alone, or a thunderstorm at any hour,
/// is dark enough; plain rain only brings the evening forward.
pub fn is_dark(dimension: Dimension, ticks: u32, rain: f32, thunder: f32) -> bool {
    dimension == Dimension::Overworld && SpawnLight::for_dimension(dimension, ticks, rain, thunder).sky_darken >= 4
}

/// `ServerPlayer.isReachableBedBlock`: from the player's feet to the bottom
/// centre of the block.
fn reachable(player: DVec3, block: IVec3) -> bool {
    let away = (player - bottom_centre(block)).abs();
    away.x <= 3.0 && away.y <= 2.0 && away.z <= 3.0
}

/// `Vec3.atBottomCenterOf`.
fn bottom_centre(block: IVec3) -> DVec3 {
    block.as_dvec3() + DVec3::new(0.5, 0.0, 0.5)
}

/// `ServerPlayer.bedInRange`: either half will do.
pub fn bed_in_range(player: DVec3, head: IVec3, foot: IVec3) -> bool {
    reachable(player, head) || reachable(player, foot)
}

/// `ServerPlayer.bedBlocked`: a suffocating block right over either half.
pub fn bed_obstructed(world: &World, head: IVec3, foot: IVec3) -> bool {
    suffocates(world, head + IVec3::Y) || suffocates(world, foot + IVec3::Y)
}

/// The box `startSleepInBed` looks for monsters in: 8 blocks across and 5
/// up and down from the bottom centre of the head.
pub fn monster_box(head: IVec3) -> (DVec3, DVec3) {
    let (at, reach) = (bottom_centre(head), DVec3::new(8.0, 5.0, 8.0));
    (at - reach, at + reach)
}

/// `BlockState.isSuffocating`: a full collision box in
/// `#causes_suffocation`, but for the blocks `Blocks` registers with
/// `isSuffocating(Blocks::never)` or `(Blocks::always)`. An unloaded cell
/// blocks nothing.
fn suffocates(world: &World, p: IVec3) -> bool {
    let Some(b) = world.get_block(p) else { return false };
    let name = b.name();
    if matches!(name, "farmland" | "soul sand" | "dirt path" | "mud") {
        return true;
    }
    let never = b.is_leaves()
        || name == "glass"
        || name.ends_with("stained glass")
        || name.ends_with("copper grate")
        || matches!(name, "tinted glass" | "mangrove roots" | "moving piston");
    !never && block_or(BlockTag::CausesSuffocation, b, || b.is_solid()) && physics::full_collision(world, p)
}

/// Whether a cat may bring a gift when its owner wakes at this tick of the
/// day (its chance is then 0.7, `mob::feline`).
pub fn cats_bring_gifts(ticks: u32) -> bool {
    let tick = ticks % 24_000;
    !(GIFTS_UNTIL..GIFTS_FROM).contains(&tick)
}

/// One level's sleepers (`SleepStatus`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SleepStatus {
    active: u32,
    sleeping: u32,
}

impl SleepStatus {
    /// Counts the level's players, spectators left out by the caller, each
    /// given as whether it lies in bed. Returns whether to say so: someone
    /// sleeps or just did, and a count changed.
    pub fn update(&mut self, players: impl Iterator<Item = bool>) -> bool {
        let old = *self;
        *self = Self::default();
        for sleeping in players {
            self.active += 1;
            self.sleeping += u32::from(sleeping);
        }
        (old.sleeping > 0 || self.sleeping > 0) && *self != old
    }

    /// The players counted, and those of them in bed.
    pub fn counts(self) -> (u32, u32) {
        (self.active, self.sleeping)
    }

    /// `SleepStatus.sleepersNeeded`: never fewer than one.
    pub fn needed(self, percentage: i32) -> u32 {
        (u64::from(self.active) * percentage.max(0) as u64).div_ceil(100).max(1).min(u64::from(u32::MAX)) as u32
    }

    /// `areEnoughSleeping`.
    pub fn enough_sleeping(self, percentage: i32) -> bool {
        self.sleeping >= self.needed(percentage)
    }

    /// `areEnoughDeepSleeping`, with `deep` players in bed for
    /// [`SLEEP_TICKS`].
    pub fn enough_deep_sleeping(self, percentage: i32, deep: u32) -> bool {
        deep >= self.needed(percentage)
    }

    /// `removeAllSleepers`, as everyone is woken.
    pub fn remove_all_sleepers(&mut self) {
        self.sleeping = 0;
    }

    /// `ServerLevel.announceSleepStatus`'s line. None when no number of
    /// sleepers passes the night (`canSleepThroughNights`).
    pub fn announcement(self, percentage: i32) -> Option<String> {
        (percentage <= 100).then(|| {
            if self.enough_sleeping(percentage) {
                SKIPPING_NIGHT.into()
            } else {
                format!("{}/{} players sleeping", self.sleeping, self.needed(percentage))
            }
        })
    }
}

/// `Hud.extractSleepOverlay`: the dark blue over a sleeper's view, `ticks`
/// after lying down, or `waking` ticks before it has cleared again.
pub fn overlay_colour(ticks: u32, waking: u32) -> Option<[f32; 4]> {
    let amount = if ticks > 0 {
        ticks.min(SLEEP_TICKS) as f32 / SLEEP_TICKS as f32
    } else {
        waking.min(WAKE_UP_TICKS) as f32 / WAKE_UP_TICKS as f32
    };
    (amount > 0.0).then_some([16.0 / 255.0, 16.0 / 255.0, 32.0 / 255.0, 220.0 / 255.0 * amount])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::block::Block;
    use crate::world::colour_blocks::straw_bed;
    use crate::world::lighting::flat_test_world;

    /// `Level.isDarkOutside` over the `overworld_day` timeline's
    /// `gameplay/sky_light_level` and `WeatherAttributes`.
    #[test]
    fn it_is_dark_at_night_and_in_thunder_but_not_at_sunset_or_in_rain() {
        let dark = |ticks, rain, thunder| is_dark(Dimension::Overworld, ticks, rain, thunder);
        for (ticks, expected) in [(0, false), (6000, false), (12_000, false), (13_000, true), (18_000, true)] {
            assert_eq!(dark(ticks, 0.0, 0.0), expected, "tick {ticks}");
        }
        // The first and last dark ticks of a clear night.
        let first = (12_000..13_000).find(|&t| dark(t, 0.0, 0.0)).unwrap();
        let last = (23_000..24_000).rev().find(|&t| dark(t, 0.0, 0.0)).unwrap();
        assert_eq!((first, last), (12_523, 23_477));
        assert!(!dark(6000, 1.0, 0.0), "plain rain at noon");
        assert!(dark(6000, 1.0, 1.0), "a thunderstorm at noon");
        let rainy = (11_000..13_000).find(|&t| dark(t, 1.0, 0.0)).unwrap();
        assert!(rainy < first, "rain brings the evening forward: {rainy}");
        assert!(!is_dark(Dimension::Nether, 18_000, 0.0, 0.0) && !is_dark(Dimension::End, 18_000, 1.0, 1.0));
    }

    #[test]
    fn a_bed_is_in_reach_three_blocks_away_and_two_up_or_down_from_either_half() {
        let (foot, head) = (IVec3::new(0, 64, 0), IVec3::new(1, 64, 0));
        let at = |x: f64, y: f64, z: f64| bed_in_range(DVec3::new(x, y, z), head, foot);
        assert!(at(-2.5, 64.0, 0.5) && !at(-2.51, 64.0, 0.5), "three from the foot");
        assert!(at(4.5, 64.0, 3.5) && !at(4.51, 64.0, 3.5), "three from the head, each way");
        assert!(at(0.5, 66.0, 0.5) && !at(0.5, 66.01, 0.5) && at(0.5, 62.0, 0.5) && !at(0.5, 61.9, 0.5));
    }

    #[test]
    fn only_a_suffocating_block_over_either_half_obstructs_a_bed() {
        use crate::world::overworld_blocks;
        let mut w = flat_test_world([glam::IVec2::ZERO], 99);
        let (foot, head) = (IVec3::new(4, 100, 4), IVec3::new(5, 100, 4));
        w.set_block(foot, straw_bed::half(crate::world::block::Facing::East, false));
        w.set_block(head, straw_bed::half(crate::world::block::Facing::East, true));
        assert!(!bed_obstructed(&w, head, foot), "open sky");
        for over in [foot, head] {
            for (b, blocks) in [
                (Block::STONE, true),
                (Block::ICE, true),
                (Block::FARMLAND, true),
                (Block::SOUL_SAND, true),
                (overworld_blocks::MUD, true),
                (Block::GLASS, false),
                (Block::LEAVES, false),
                (Block::TORCH, false),
                (Block::WATER, false),
            ] {
                w.set_block(over + IVec3::Y, b);
                assert_eq!(bed_obstructed(&w, head, foot), blocks, "{} over {over}", b.name());
                w.set_block(over + IVec3::Y, Block::AIR);
            }
        }
    }

    #[test]
    fn the_messages_are_javas() {
        // `en_us.json`: `block.minecraft.bed.*`.
        assert_eq!(BedProblem::NotDark.message(), "You can sleep only at night or during thunderstorms");
        assert_eq!(BedProblem::NotSafe.message(), "You may not rest now; there are monsters nearby");
        assert_eq!(BedProblem::Obstructed.message(), "This bed is obstructed");
        assert_eq!(BedProblem::Occupied.message(), "This bed is occupied");
        assert_eq!(BedProblem::TooFarAway.message(), "You may not rest now; the bed is too far away");
    }

    /// `SleepStatusTest` in Java's own suite covers the same roundings.
    #[test]
    fn a_level_needs_its_percentage_rounded_up_and_never_fewer_than_one() {
        let status = |sleeping: usize, awake: usize| {
            let mut s = SleepStatus::default();
            s.update(std::iter::repeat_n(true, sleeping).chain(std::iter::repeat_n(false, awake)));
            s
        };
        assert_eq!(status(0, 3).needed(100), 3);
        assert_eq!(status(0, 3).needed(50), 2);
        assert_eq!(status(0, 10).needed(1), 1);
        assert_eq!(status(0, 10).needed(0), 1, "zero still needs one sleeper");
        assert_eq!(status(0, 3).needed(101), 4, "more than there are");
        assert_eq!(status(0, 0).needed(100), 1, "an empty level never passes the night");
        assert!(status(2, 1).enough_sleeping(50) && !status(1, 2).enough_sleeping(50));
        assert!(status(2, 0).enough_sleeping(100) && !status(2, 0).enough_deep_sleeping(100, 1));
        assert_eq!(status(1, 2).announcement(100).as_deref(), Some("1/3 players sleeping"));
        assert_eq!(status(1, 2).announcement(50).as_deref(), Some("1/2 players sleeping"));
        assert_eq!(status(2, 1).announcement(50).as_deref(), Some("Sleeping through this night"));
        assert_eq!(status(1, 0).announcement(101), None);
    }

    #[test]
    fn a_change_is_announced_only_while_someone_sleeps_or_just_did() {
        let mut s = SleepStatus::default();
        assert!(!s.update([false, false].into_iter()), "players joined, none in bed");
        assert!(s.update([true, false].into_iter()), "one lay down");
        assert!(!s.update([true, false].into_iter()), "nothing changed");
        assert!(s.update([true].into_iter()), "the other left");
        assert!(s.update([false].into_iter()), "the last sleeper got up");
        assert!(!s.update([false, false].into_iter()));
        s.update([true].into_iter());
        s.remove_all_sleepers();
        assert!(!s.update([false].into_iter()), "woken together: nobody is told");
    }

    #[test]
    fn cats_bring_gifts_around_dawn_only() {
        assert!(cats_bring_gifts(0) && cats_bring_gifts(361) && cats_bring_gifts(23_667));
        assert!(!cats_bring_gifts(362) && !cats_bring_gifts(18_000) && !cats_bring_gifts(23_666));
    }

    #[test]
    fn the_view_darkens_over_a_hundred_ticks_and_clears_over_ten() {
        assert_eq!(overlay_colour(0, 0), None);
        let alpha = |ticks, waking| overlay_colour(ticks, waking).unwrap()[3] * 255.0;
        assert!((alpha(50, 0) - 110.0).abs() < 1e-3 && (alpha(100, 0) - 220.0).abs() < 1e-3);
        assert!((alpha(0, 10) - 220.0).abs() < 1e-3 && (alpha(0, 5) - 110.0).abs() < 1e-3);
    }
}
