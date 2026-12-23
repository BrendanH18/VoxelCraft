//! Fixed game time and device-independent gameplay steps shared by clients
//! and headless callers. Input and presentation stay with the caller.

pub mod cooldowns;
pub mod damage;
pub mod death_message;
pub mod difficulty;
pub mod effects;
pub mod experience;
pub mod lighting;
pub mod sleep;
pub mod survival;
pub mod tick_rate;
pub mod weather;

use std::time::Duration;

use glam::DVec3;

use crate::player::{MoveInput, Player};
use crate::world::World;
use survival::{Env, Hurts, Vitals};

pub const TICK_DURATION: Duration = Duration::from_millis(50);
pub const TICK_SECONDS: f64 = 0.05;
/// Bound catch-up after a stall so the desktop client remains responsive.
/// Time beyond this budget is discarded, never passed as a large physics step.
pub const MAX_CATCH_UP_TICKS: u32 = 5;
/// Wall-clock allowance for resolving queued light in each of a tick's two
/// light passes (a tick is 50 ms). A backlog from streaming or a large edit
/// finishes over several ticks; the next call resumes it.
pub const LIGHT_TICK_BUDGET: std::time::Duration = std::time::Duration::from_millis(2);
/// Java's day is 24000 ticks, 20 minutes at 20 ticks a second. The saved
/// `time` is the day fraction, so changing this needs no save migration.
pub const DAY_LENGTH: f64 = 1200.0;

#[derive(Default)]
pub struct FixedClock {
    remainder: Duration,
    ticks: u64,
    discarded: Duration,
    paused: Duration,
    /// v1.7 Track 5: `/tick rate`'s tick length; zero is the default 50 ms.
    tick: Duration,
}

impl FixedClock {
    /// Number of 50 ms steps to run. Offline pause clears fractional time,
    /// so resuming never catches up time spent in a menu or out of focus.
    /// That wall time is counted separately in [`FixedClock::paused`].
    pub fn advance(&mut self, elapsed: Duration, paused: bool) -> u32 {
        if paused {
            self.paused += elapsed + self.remainder;
            self.remainder = Duration::ZERO;
            return 0;
        }
        let tick = self.tick_length();
        let accepted = elapsed.min(tick * MAX_CATCH_UP_TICKS);
        self.discarded += elapsed - accepted;
        self.remainder += accepted;
        let ticks = (self.remainder.as_nanos() / tick.as_nanos()) as u32;
        self.remainder -= tick * ticks;
        self.ticks = self.ticks.saturating_add(ticks as u64);
        ticks
    }

    /// Number of steps returned by `advance` since creation; paused time does not count.
    pub fn ticks(&self) -> u64 {
        self.ticks
    }

    /// Wall time lost to the existing catch-up budget; performance reports must expose it.
    pub fn discarded(&self) -> Duration {
        self.discarded
    }

    /// Wall time (including dropped fractional time) that produced no steps
    /// because the game was paused; performance reports must expose it.
    pub fn paused(&self) -> Duration {
        self.paused
    }

    /// Render between the last two completed simulation snapshots.
    pub fn alpha(&self) -> f64 {
        self.remainder.as_secs_f64() / self.tick_length().as_secs_f64()
    }

    /// v1.7 Track 5: the length of a tick (`/tick rate`).
    pub fn tick_length(&self) -> Duration {
        if self.tick.is_zero() { TICK_DURATION } else { self.tick }
    }

    /// v1.7 Track 5: ticks `tick` long from now on.
    pub fn set_tick_length(&mut self, tick: Duration) {
        self.tick = tick.max(Duration::from_nanos(1));
        self.remainder = self.remainder.min(self.tick);
    }

    /// v1.7 Track 5: a tick run outside [`FixedClock::advance`] (a sprint's).
    pub fn count_tick(&mut self) {
        self.ticks = self.ticks.saturating_add(1);
    }
}

/// Advances the Overworld day clock by `dt` seconds. The `advance_time` rule
/// stops it (Java's `ServerLevel.tick` skips `tickTime`); the day count and
/// with it the moon phase advance when the day wraps.
pub fn advance_day(day_time: f64, day_count: i64, dt: f64, rules: &crate::rules::GameRules) -> (f64, i64) {
    if !rules.bool("advance_time") {
        return (day_time, day_count);
    }
    let day_time = day_time + dt / DAY_LENGTH;
    if day_time >= 1.0 { (day_time.fract(), day_count.saturating_add(1)) } else { (day_time, day_count) }
}

/// Run the world systems once, with no entity pass: the entry point for
/// world-only callers. Callers that run `World::tick_automation_entities`
/// use [`tick_world_rules`] instead, so hoppers tick once, after the entity
/// pass. Streaming is independent and may be polled between ticks.
pub fn tick_world(world: &mut World, player: DVec3) {
    tick_world_rules(world, player, true, 3);
    // Callers without entities still move items between block containers;
    // a later `tick_automation_entities` in the same tick finishes the rest.
    world.tick_hoppers();
}

/// [`tick_world`] with the gamerules that govern world block ticks.
pub fn tick_world_rules(world: &mut World, player: DVec3, fire_tick: bool, random_tick_speed: u32) {
    tick_world_rules_marked(world, player, fire_tick, random_tick_speed, |_| {});
}

/// The steps of [`tick_world_rules`], for [`tick_world_rules_marked`]'s marks.
pub const WORLD_RULE_STEPS: [&str; 8] =
    ["block_ticks", "fluids", "block_entities", "light", "random_ticks", "block_events", "pistons", "light_after"];

/// [`tick_world_rules`], calling `mark(i)` as step `i` of
/// [`WORLD_RULE_STEPS`] ends (the headless tick benchmark times them;
/// v0.18 Track 10).
pub fn tick_world_rules_marked(
    world: &mut World,
    player: DVec3,
    fire_tick: bool,
    random_tick_speed: u32,
    mark: impl FnMut(usize),
) {
    world_rules(world, player, fire_tick, random_tick_speed, mark, true);
}

/// R15c (AUT-02): [`tick_world_rules`] without the moving-piston block
/// entities, for a caller that moves its entities first and then calls
/// [`World::tick_moving_pistons`] and applies the pushes, as
/// `ServerLevel.tick` does (entities, then `tickBlockEntities`, where each
/// `PistonMovingBlockEntity.tick` advances and pushes what it meets).
pub fn tick_world_rules_before_entities(world: &mut World, player: DVec3, fire_tick: bool, random_tick_speed: u32) {
    world_rules(world, player, fire_tick, random_tick_speed, |_| {}, false);
}

/// v1.12 Track 1: the first step of `ServerLevel.tick`, the world border's
/// move, for a caller that then runs `tickTime` itself in the level that
/// counts the game time (the game time goes forward and `/schedule`'s due
/// functions run) before [`tick_world_rules_after_time`] or
/// [`tick_unattended_world_rules_after_time`].
pub fn tick_world_border(world: &mut World) {
    world.border.tick();
}

/// v1.12 Track 1: [`tick_world_rules_before_entities`] after its caller
/// moved the border and the game time ([`tick_world_border`]).
pub fn tick_world_rules_after_time(world: &mut World, player: DVec3, fire_tick: bool, random_tick_speed: u32) {
    world_rules_after_time(world, player, fire_tick, random_tick_speed, |_| {}, false);
}

fn world_rules(
    world: &mut World,
    player: DVec3,
    fire_tick: bool,
    random_tick_speed: u32,
    mark: impl FnMut(usize),
    pistons: bool,
) {
    world.maps.game_ticks = world.maps.game_ticks.wrapping_add(1);
    // v1.7 Track 5: `ServerLevel.tick` moves the world border first.
    world.border.tick();
    world_rules_after_time(world, player, fire_tick, random_tick_speed, mark, pistons);
}

fn world_rules_after_time(
    world: &mut World,
    player: DVec3,
    fire_tick: bool,
    random_tick_speed: u32,
    mut mark: impl FnMut(usize),
    pistons: bool,
) {
    world.simulation_player(player);
    world.clear_removed_banners();
    world.clear_removed_shulker_boxes();
    world.clear_removed_kept();
    world.clear_removed_pots();
    world.tick_shulker_boxes();
    world.tick_lids();
    world.tick_bells();
    world.tick_pot_wobbles();
    // `ServerLevel.tick`: scheduled block ticks, fluid ticks, then the
    // chunk tick (random ticks), then block events; entities and block
    // entities follow in the caller (docs/redstone.md "Tick phases").
    // R15c: after each step, the container and signal changes it made
    // reach comparators and neighbours inside this tick, as Java's
    // `setChanged` and update calls do (`World::flush_redstone_changes`).
    world.tick_block_ticks();
    world.flush_redstone_changes();
    mark(0);
    world.tick_fluids(TICK_SECONDS);
    world.tick_falling(TICK_SECONDS);
    world.flush_redstone_changes();
    mark(1);
    world.tick_furnaces(TICK_SECONDS);
    world.flush_redstone_changes();
    world.tick_brewing(TICK_SECONDS);
    world.flush_redstone_changes();
    world.tick_utilities();
    world.tick_jukeboxes();
    if fire_tick {
        world.tick_fire(TICK_SECONDS, player);
    }
    world.flush_redstone_changes();
    mark(2);
    world.update_block_light_within(LIGHT_TICK_BUDGET);
    mark(3);
    // R18: `tickSpawningChunk`'s inhabited time, before the chunks' ticks.
    world.tick_inhabited_time();
    world.tick_precipitation(random_tick_speed);
    world.tick_random_rules(TICK_SECONDS, player, random_tick_speed, fire_tick);
    world.tick_leaves();
    world.flush_redstone_changes();
    mark(4);
    world.run_block_events();
    mark(5);
    // v0.17 Track B: `tickBlockEntities` for moving pistons (Java runs the
    // entities between; the caller applies their pushes after this, or,
    // R15c, ticks them itself after its entities). R15d (AUT-01b): the
    // vibration listeners are block entities too (`VibrationSystem.Ticker`
    // in their ticker), so they select what this tick posted, block
    // events included, here or after the caller's entities.
    if pistons {
        world.tick_sculk();
        world.tick_daylight_detectors();
        world.tick_moving_pistons();
    } else {
        world.end_block_event_phase();
    }
    mark(6);
    // Entities and block entities (hoppers, in `tick_automation_entities`)
    // follow in the caller.
    world.update_block_light_within(LIGHT_TICK_BUDGET);
    mark(7);
}

/// v1.0 final F11: the world part of one `ServerLevel.tick` of a level
/// nobody is in, its activity set by its tickets
/// ([`World::set_tickets`]) with no players registered
/// ([`World::set_simulation_players_with_host`] with no host). Scheduled
/// block and fluid ticks, random ticks and block events run every tick
/// where the tickets reach; with `entities` false (`emptyTime` has reached
/// 300) block entities, moving pistons and falling blocks wait. The game
/// clock (`maps.game_ticks`) is the current level's to count.
pub fn tick_unattended_world_rules(world: &mut World, fire_tick: bool, random_tick_speed: u32, entities: bool) {
    unattended_world_rules(world, fire_tick, random_tick_speed, entities, true);
}

/// R15c (AUT-02): [`tick_unattended_world_rules`] leaving the moving pistons
/// for the caller to tick after its entities.
pub fn tick_unattended_world_rules_before_entities(
    world: &mut World,
    fire_tick: bool,
    random_tick_speed: u32,
    entities: bool,
) {
    unattended_world_rules(world, fire_tick, random_tick_speed, entities, false);
}

/// v1.12 Track 1: [`tick_unattended_world_rules_before_entities`] after
/// its caller moved the border and, in the level that counts it, the game
/// time ([`tick_world_border`]).
pub fn tick_unattended_world_rules_after_time(
    world: &mut World,
    fire_tick: bool,
    random_tick_speed: u32,
    entities: bool,
) {
    unattended_world_rules_after_time(world, fire_tick, random_tick_speed, entities, false);
}

fn unattended_world_rules(world: &mut World, fire_tick: bool, random_tick_speed: u32, entities: bool, pistons: bool) {
    // v1.7 Track 5: every level's border moves, players or not.
    world.border.tick();
    unattended_world_rules_after_time(world, fire_tick, random_tick_speed, entities, pistons);
}

fn unattended_world_rules_after_time(
    world: &mut World,
    fire_tick: bool,
    random_tick_speed: u32,
    entities: bool,
    pistons: bool,
) {
    // Nobody is here: the host refreshes these calls make are ignored.
    let nowhere = DVec3::ZERO;
    world.clear_removed_banners();
    world.clear_removed_shulker_boxes();
    world.clear_removed_kept();
    world.clear_removed_pots();
    if entities {
        world.tick_shulker_boxes();
        world.tick_lids();
        world.tick_bells();
        world.tick_pot_wobbles();
    }
    world.tick_block_ticks();
    world.tick_fluids(TICK_SECONDS);
    if entities {
        world.tick_falling(TICK_SECONDS);
        world.tick_furnaces(TICK_SECONDS);
        world.flush_redstone_changes();
        world.tick_brewing(TICK_SECONDS);
        world.flush_redstone_changes();
        world.tick_utilities();
        world.tick_jukeboxes();
    }
    if fire_tick {
        world.tick_fire(TICK_SECONDS, nowhere);
    }
    world.flush_redstone_changes();
    world.update_block_light_within(LIGHT_TICK_BUDGET);
    world.tick_precipitation(random_tick_speed);
    world.tick_random_rules(TICK_SECONDS, nowhere, random_tick_speed, fire_tick);
    world.tick_leaves();
    world.flush_redstone_changes();
    world.run_block_events();
    if entities && pistons {
        // R15d: the listeners' and detectors' block-entity ticks (see `world_rules`).
        world.tick_sculk();
        world.tick_daylight_detectors();
        world.tick_moving_pistons();
    } else {
        world.end_block_event_phase();
    }
    world.update_block_light_within(LIGHT_TICK_BUDGET);
}

pub struct PlayerStep {
    pub moved: f64,
    pub hurts: Hurts,
}

/// One Java movement tick ([`Player::tick`]). Damage is returned to the
/// caller's damage/armor/death entry point.
pub fn tick_player(
    player: &mut Player,
    world: &mut World,
    vitals: &mut Vitals,
    armor: &[Option<crate::inventory::Stack>; 4],
    input: MoveInput,
    creative: bool,
) -> PlayerStep {
    let before = player.pos;
    player.apply_effects(&vitals.effects);
    player.powder_snow_equipment(armor, vitals.ticks_frozen);
    player.wear_boots(crate::enchant::armor_level(armor, crate::enchant::Enchantment::DepthStrider));
    // Hunger or blindness forbid sprinting, double tap included.
    let input = MoveInput { sprint_blocked: input.sprint_blocked || !vitals.may_sprint(creative), ..input };
    player.tick(input, world);
    world.dripleaf_step(player.pos, player.on_ground);
    world.powder_snow_fire(player, vitals.burning());
    let moved = (player.pos - before).with_y(0.0).length();
    let env = Env {
        respiration: crate::enchant::armor_level(armor, crate::enchant::Enchantment::Respiration),
        fire_protection: crate::enchant::armor_levels(armor, crate::enchant::Enchantment::FireProtection),
        turtle_helmet: armor[0].is_some_and(|s| s.item == crate::item::Item::TURTLE_HELMET),
        frost_walker: crate::enchant::armor_level(armor, crate::enchant::Enchantment::FrostWalker) > 0,
        ..player_environment(player, world, moved)
    };
    PlayerStep { moved, hurts: vitals.tick(TICK_SECONDS as f32, &env, creative) }
}

/// v1.14 Track 3: `LivingEntity.isInWall` for a player: the eyes are in a
/// suffocating block. A sleeper or a spectator smothers in none.
pub fn player_in_wall(player: &Player, world: &World) -> bool {
    !player.noclip
        && !player.sleeping
        && crate::world::hazards::in_wall(world, player.eye(), player.collision_shape().half_width * 2.0)
}

/// Collect survival inputs after movement; `moved` is horizontal distance for this step.
pub fn player_environment(player: &Player, world: &World, moved: f64) -> Env {
    use crate::world::hazards;
    use crate::world::utilities::Contents;
    let (min, max) = player.collision_shape().aabb(player.pos);
    let cauldron = world.cauldron_contents_around(player.pos, max.y);
    // v1.14 Track 3: `Entity.isAffectedByBlocks`: a spectator passes
    // through them all.
    let contact = if player.noclip {
        hazards::Contact::default()
    } else {
        hazards::touching_or_met(world, min, max, &player.swept_blocks)
    };
    Env {
        y: player.pos.y,
        on_ground: player.on_ground,
        flying: player.flying,
        in_water: player.in_water,
        climbing: player.climbing || player.in_web || player.honey_sliding,
        riding: player.vehicle.is_some(),
        head_in_water: player.head_in_water(world) && !player.eye_in_bubble_column(world),
        // `LavaCauldronBlock.entityInside`: lava contents hurt like lava.
        in_lava: player.in_lava(world) || matches!(cauldron, Some(Contents::Lava)),
        lava_before_move: player.lava_before_move(),
        in_fire: player.in_fire(world),
        in_soul_fire: player.in_soul_fire(world),
        on_magma: player.on_ground
            && !player.sneaking
            && player.vehicle.is_none()
            && hazards::hot_floor(world, player.on_pos_legacy(world)),
        on_honey: player.on_honey(world),
        on_slime: player.on_slime(world),
        campfire: contact.campfire,
        below_world: crate::physics::below_world(world, player.pos),
        in_wall: player_in_wall(player, world),
        cactus: contact.cactus,
        berries: contact.berries && hazards::pricks(moved),
        stalactite: {
            let (min, max) = player.collision_shape().aabb(player.pos);
            world.stalactite_damage(min, max)
        },
        fall_reduction: if player.on_ground
            && world
                .get_block((player.pos - DVec3::Y * 0.01).floor().as_ivec3())
                .is_some_and(|b| crate::world::gen5_blocks::shelf_of(b).is_some())
        {
            0.5
        } else {
            0.0
        },
        // `Entity.checkFallDamage` hands `fallOn` the block at `getOnPosLegacy`.
        on_stalagmite: player.on_ground
            && world
                .get_block((player.pos - DVec3::Y * 0.2).floor().as_ivec3())
                .is_some_and(crate::world::speleothem::stalagmite_tip),
        on_hay: player.on_ground
            && world.get_block((player.pos - DVec3::Y * 0.01).floor().as_ivec3()).map(|b| b.base())
                == Some(crate::world::block::Block::HAY_BALE),
        frost_walker: false,
        // `LayeredCauldronBlock.entityInside`: water and powder snow put out a fire.
        wet: world.rains_on(player.eye().floor().as_ivec3())
            || matches!(cauldron, Some(Contents::Water(_) | Contents::PowderSnow(_))),
        moved: if player.flying { 0.0 } else { moved },
        sprinting: player.sprinting && moved > 0.0,
        jumped: player.jumped,
        respiration: 0,
        fire_protection: 0,
        turtle_helmet: false,
        in_powder_snow: player.in_powder_snow,
        on_powder_snow: player.on_ground
            && world.get_block((player.pos - DVec3::Y * 0.2).floor().as_ivec3())
                == Some(crate::world::scaffolding::POWDER_SNOW),
        // v1.8 Track 2: `Entity.canFreeze`, for a pack that puts players
        // in `#immune_to_freezing` (26.3's `#freeze_immune_entity_types`).
        freeze_immune: player.freeze_immune
            || player.noclip
            || crate::datapack::game_tags::player(crate::datapack::game_tags::EntityTag::ImmuneToFreezing)
                == Some(true),
        fall_flying: player.fall_flying,
        fall_speed: player.vel.y / 20.0,
        kinetic: player.kinetic_damage,
        // v1.0 final F8: `FallLocation.getCurrentFallLocation`, the block in
        // the last climbable cell as it is now.
        fall_location: match player.last_climbable {
            Some(cell) => Some(death_message::FallLocation::of_block(world.get_block(cell))),
            None => player.in_water.then_some(death_message::FallLocation::Water),
        },
    }
}

/// Teleports should snap instead of drawing a flight through unloaded space.
pub fn interpolated_eye(previous: DVec3, current: DVec3, alpha: f64) -> DVec3 {
    if previous.distance_squared(current) > 16.0 { current } else { previous.lerp(current, alpha.clamp(0.0, 1.0)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_hay_axis_cushions_only_grounded_players() {
        use crate::world::{block::Block, chunk::ChunkData, terrain::Generator};
        use glam::IVec3;
        let mut world = World::new_remote(std::sync::Arc::new(Generator::new(7)), 2);
        world.receive_chunk(IVec3::new(0, 4, 0), std::sync::Arc::new(ChunkData::Uniform(Block::AIR)));
        let cell = IVec3::new(4, 145, 4);
        let mut player = Player::new(cell.as_dvec3() + DVec3::new(0.5, 1.0, 0.5));
        for id in 901..=903 {
            world.set_block(cell, Block(id));
            player.on_ground = true;
            assert!(player_environment(&player, &world, 0.0).on_hay);
            player.on_ground = false;
            assert!(!player_environment(&player, &world, 0.0).on_hay);
        }
        world.set_block(cell, Block::STONE);
        player.on_ground = true;
        assert!(!player_environment(&player, &world, 0.0).on_hay);
    }

    #[test]
    fn clock_is_independent_of_frame_rate() {
        for frame_ms in [1, 5, 10, 20, 25, 50, 100, 200] {
            let mut clock = FixedClock::default();
            let steps: u32 = (0..1000 / frame_ms).map(|_| clock.advance(Duration::from_millis(frame_ms), false)).sum();
            assert_eq!(steps, 20);
            assert_eq!(clock.ticks(), 20);
            assert_eq!(clock.alpha(), 0.0);
        }
    }

    #[test]
    fn fractional_time_pause_and_stalls() {
        let mut clock = FixedClock::default();
        assert_eq!(clock.advance(Duration::from_millis(30), false), 0);
        assert!((clock.alpha() - 0.6).abs() < 1e-9);
        assert_eq!(clock.advance(Duration::from_secs(120), true), 0);
        assert_eq!(clock.alpha(), 0.0);
        assert_eq!(clock.advance(Duration::from_millis(20), false), 0);
        assert_eq!(clock.advance(Duration::from_millis(30), false), 1);
        assert_eq!(clock.advance(Duration::from_secs(120), false), MAX_CATCH_UP_TICKS);
        assert_eq!(clock.advance(Duration::ZERO, false), 0);
        assert_eq!(clock.ticks(), 6);
    }

    #[test]
    fn paused_and_discarded_time_are_accounted_separately() {
        let mut clock = FixedClock::default();
        assert_eq!(clock.advance(Duration::from_millis(30), false), 0);
        // The fractional 30 ms is dropped by the pause and counted with it.
        assert_eq!(clock.advance(Duration::from_secs(2), true), 0);
        assert_eq!(clock.paused(), Duration::from_millis(2030));
        assert_eq!(clock.discarded(), Duration::ZERO);
        assert_eq!(clock.advance(Duration::from_millis(1000), false), MAX_CATCH_UP_TICKS);
        assert_eq!(clock.discarded(), Duration::from_millis(750));
        assert_eq!(clock.paused(), Duration::from_millis(2030));
        // Every non-paused, non-discarded millisecond became a step.
        let mut clock = FixedClock::default();
        for _ in 0..600 {
            clock.advance(Duration::from_millis(5), false);
        }
        clock.advance(Duration::from_millis(5), true);
        assert_eq!((clock.ticks(), clock.paused(), clock.discarded()), (60, Duration::from_millis(5), Duration::ZERO));
    }

    #[test]
    fn advance_time_stops_the_clock_and_the_day_count() {
        use crate::rules::GameRules;
        let mut rules = GameRules::default();
        let (t, d) = advance_day(0.5, 7, DAY_LENGTH / 4.0, &rules);
        assert_eq!((t, d), (0.75, 7));
        let (t, d) = advance_day(0.9, 7, DAY_LENGTH / 5.0, &rules);
        assert!((t - 0.1).abs() < 1e-9 && d == 8, "the day wraps and the moon phase moves on: {t} {d}");
        rules.set("advance_time", "false").unwrap();
        assert_eq!(advance_day(0.9, 7, DAY_LENGTH, &rules), (0.9, 7));
    }

    #[test]
    fn camera_interpolates_motion_and_snaps_teleports() {
        assert_eq!(interpolated_eye(DVec3::ZERO, DVec3::X, 0.5), DVec3::X * 0.5);
        assert_eq!(interpolated_eye(DVec3::ZERO, DVec3::X * 100.0, 0.5), DVec3::X * 100.0);
    }
}
