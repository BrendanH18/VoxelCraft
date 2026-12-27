//! Java 26.3 wandering trader attempts (`WanderingTraderSpawner`), stock,
//! potions and linked llama lifetime.
use super::villager::Villager;
use super::{Ctx, Entities, Mob, MobKind, MobWorld};
use crate::{
    physics,
    world::{block::Block, heightmap::Heightmap, terrain::Dimension},
};
use glam::{DVec3, IVec3};

/// Java's Invisibility potion: 3600 ticks.
const HIDE_TIME: f32 = 180.0;
/// A potion's or milk bucket's use duration: 32 ticks.
pub(crate) const DRINK_TIME: f32 = 1.6;
#[derive(Clone, Copy)]
pub struct Trader {
    pub despawn: f32,
    pub invisible: bool,
    /// Seconds of the potion's Invisibility left (Java: 3600 ticks); expiry makes it drink again.
    pub hide_left: f32,
    pub drink: f32,
    /// v1.2 Track 1: whether the drink is the Invisibility potion (else
    /// milk); which `UseItemGoal` started it (not saved: a saved drink is
    /// the potion while the trader is visible).
    pub potion: bool,
    /// v1.3 Track 2 (MOB-05c): `UseItemGoal.stop` finishing sound
    /// (`Some(true)` = disappeared, `Some(false)` = reappeared), drained on
    /// the tick the goal stops. Not saved.
    pub finish_sound: Option<bool>,
    pub leader: u64,
    /// The trader's `wanderTarget` (`WanderToPositionGoal` walks to it and
    /// clears it within 2 blocks, R13), or a llama's merchant.
    pub destination: Option<DVec3>,
    /// v1.0 second gap round R13: `setHomeTo(referencePos, 16)`, mirrored
    /// in the mob's `restrict` (`home_pos`, saved here).
    pub home: Option<IVec3>,
}
impl Trader {
    pub(super) fn save(&self) -> serde_json::Value {
        serde_json::json!([
            self.despawn,
            self.invisible,
            self.drink,
            self.leader,
            self.destination.map(|d| d.to_array()),
            self.hide_left,
            self.home.map(|h| h.to_array())
        ])
    }
    pub(super) fn load(v: &serde_json::Value, pos: DVec3) -> Option<Self> {
        let mut t = Self::new(pos);
        t.despawn = (v[0].as_f64()? as f32).clamp(0.0, 2400.0);
        t.invisible = v[1].as_bool()?;
        t.drink = (v[2].as_f64()? as f32).clamp(0.0, DRINK_TIME);
        t.leader = v[3].as_u64()?;
        // R13: a reached wander target is saved as null.
        t.destination = match v[4].as_array() {
            None if v[4].is_null() => None,
            None => return None,
            Some(p) if p.len() == 3 => Some(DVec3::new(p[0].as_f64()?, p[1].as_f64()?, p[2].as_f64()?)),
            Some(_) => return None,
        };
        t.home = v[6].as_array().filter(|a| a.len() == 3).and_then(|a| {
            Some(IVec3::new(
                i32::try_from(a[0].as_i64()?).ok()?,
                i32::try_from(a[1].as_i64()?).ok()?,
                i32::try_from(a[2].as_i64()?).ok()?,
            ))
        });
        // Older saves hold no timer: an invisible trader gets a fresh potion's worth.
        t.hide_left =
            if t.invisible { v[5].as_f64().map_or(HIDE_TIME, |s| (s as f32).clamp(0.0, HIDE_TIME)) } else { 0.0 };
        t.potion = !t.invisible;
        t.destination.is_none_or(|d| d.is_finite()).then_some(t)
    }
    pub fn new(pos: DVec3) -> Self {
        Self {
            despawn: 2400.0,
            invisible: false,
            hide_left: 0.0,
            drink: 0.0,
            potion: false,
            finish_sound: None,
            leader: 0,
            destination: Some(pos),
            home: None,
        }
    }
}
/// `WanderingTraderSpawner`: every `DEFAULT_TICK_DELAY` (1200) ticks it
/// takes 1200 from the saved `DEFAULT_SPAWN_DELAY` (24000) wait and, once
/// that reaches 0, rolls; the chance starts at 25, rises by 25 to 75 per
/// failed day and resets on a spawn; a spawn also needs one in ten, and
/// takes ten tries for a spot.
pub(super) const SPAWN_DELAY: u32 = 24000;
pub(super) const MIN_CHANCE: u8 = 25;
pub(super) const MAX_CHANCE: u8 = 75;
pub(super) const CHANCE_STEP: u8 = 25;
pub(super) const ONE_IN: u32 = 10;
pub(super) const SPAWN_ATTEMPTS: u32 = 10;
/// The spawner's search radius around the player or bell.
const RADIUS: i32 = 48;
/// `setHomeTo(referencePos, 16)`.
pub(super) const HOME_RADIUS: i32 = 16;

/// v1.0 second gap round R13: `PoiManager.find(MEETING, any, player, 48,
/// ANY)`: the first bell `getInRange`'s stream reaches within 48 blocks
/// (`BlockPos.distSqr`) of the player's block, in Java's stream order
/// ([`super::villager::poi_stream_order`]), not the nearest.
pub(super) fn first_meeting_point<W: MobWorld + ?Sized>(world: &W, center: IVec3, radius: i32) -> Option<IVec3> {
    let mut bells = Vec::new();
    world.village_pois(&mut |p, b| {
        if b.base() == Block::BELL {
            bells.push(p);
        }
    });
    let per_section = |p: IVec3| {
        bells.iter().filter(|q| (**q).div_euclid(IVec3::splat(16)) == p.div_euclid(IVec3::splat(16))).count()
    };
    bells
        .iter()
        .copied()
        .filter(|&p| {
            (p.x - center.x).abs() <= radius
                && (p.z - center.z).abs() <= radius
                && super::villager::block_dist_sqr(p, center) <= i64::from(radius * radius)
        })
        .min_by_key(|&p| super::villager::poi_stream_order(center, radius, p, per_section(p)))
}
#[derive(Clone, Copy)]
pub(super) struct Spawner {
    /// The saved `spawnDelay`, in seconds (ticks / 20).
    pub delay: f32,
    pub chance: u8,
    /// v1.0 second gap round R13: the spawner's own `tickDelay` (ticks;
    /// 1200 when the world starts, never saved, as Java's).
    tick_delay: i32,
}
impl Default for Spawner {
    fn default() -> Self {
        Self { delay: SPAWN_DELAY as f32 / 20.0, chance: MIN_CHANCE, tick_delay: TICK_DELAY }
    }
}
/// `DEFAULT_TICK_DELAY`.
const TICK_DELAY: i32 = 1200;
impl Spawner {
    /// One spawner tick per 0.05 s of `dt`: `--tickDelay <= 0` resets it to
    /// 1200 and takes 1200 ticks from the spawn delay, which at 0 or below
    /// goes back to 24000 and yields the chance to roll.
    fn attempt(&mut self, dt: f32) -> Option<u8> {
        let ticks = (dt * 20.0).round().max(1.0) as i32;
        let mut roll = None;
        for _ in 0..ticks {
            self.tick_delay -= 1;
            if self.tick_delay > 0 {
                continue;
            }
            self.tick_delay = TICK_DELAY;
            let left = (self.delay * 20.0).round() as i32 - TICK_DELAY;
            self.delay = left as f32 / 20.0;
            if left > 0 {
                continue;
            }
            self.delay = SPAWN_DELAY as f32 / 20.0;
            let chance = self.chance;
            self.chance = (self.chance + CHANCE_STEP).clamp(MIN_CHANCE, MAX_CHANCE);
            roll = Some(chance);
        }
        roll
    }
}
impl Villager {
    /// Java 26.3 `WanderingTrader.updateTrades`: two `buying`, two
    /// `uncommon` and five `common` offers, each set drawn without
    /// duplicates. v1.0 second gap round R13: the sets come from their
    /// world random sequences, so the draw waits for
    /// [`super::Entities::fill_trades`] (Java's offers are `null` until
    /// first asked for).
    pub(super) fn trader_stock(&mut self, _rng: &mut super::Rng) {
        self.wandering = true;
        self.offers = [None; 10];
        self.trades_due = 1;
    }
}
fn spot<W: MobWorld + ?Sized>(
    world: &W,
    center: DVec3,
    range: i32,
    kind: MobKind,
    rng: &mut super::Rng,
) -> Option<DVec3> {
    for _ in 0..SPAWN_ATTEMPTS {
        let x = center.x.floor() as i32 + rng.next_int((range * 2) as u32) as i32 - range;
        let z = center.z.floor() as i32 + rng.next_int((range * 2) as u32) as i32 - range;
        // WanderingTraderSpawner.findSpawnPositionNear uses the trader's
        // SpawnPlacements heightmap for both the merchant and its llamas.
        let Some(y) = world.loaded_heightmap(Heightmap::MotionBlockingNoLeaves, x, z) else {
            continue;
        };
        let pos = DVec3::new(x as f64 + 0.5, y as f64, z as f64 + 0.5);
        if world.loaded(pos.floor().as_ivec3())
            && world.block(IVec3::new(x, y - 1, z)).is_some_and(Block::is_opaque)
            && !physics::overlaps_solid(world, pos, kind.shape())
            && !physics::is_fluid_at(world, pos)
        {
            return Some(pos);
        }
    }
    None
}
impl Entities {
    pub(super) fn trader_tick<W: MobWorld + ?Sized>(&mut self, dt: f32, world: &W, ctx: &Ctx) {
        if !self.trader_spawning || ctx.dimension != Dimension::Overworld {
            return;
        }
        let Some(chance) = self.trader_spawner.attempt(dt) else {
            return;
        };
        // `random.nextInt(100) <= chance`: 26, 51 or 76 percent.
        if self.rng.next_int(100) > chance as u32 {
            return;
        }
        // `getRandomPlayer` picks among living players; with none, Java's
        // `spawn` reports success, so the chance resets.
        let alive = ctx.players.iter().filter(|p| p.alive).count();
        if alive == 0 {
            self.trader_spawner.chance = MIN_CHANCE;
            return;
        }
        let pick = self.rng.next_int(alive as u32) as usize;
        let player = ctx.players.iter().filter(|p| p.alive).nth(pick).unwrap();
        if self.rng.next_int(ONE_IN) != 0 {
            return;
        }
        let player_cell = player.pos.floor().as_ivec3();
        let reference = first_meeting_point(world, player_cell, RADIUS).unwrap_or(player_cell);
        self.spawn_trader(world, reference);
    }
    /// `WanderingTraderSpawner.spawn` from `reference` (the bell, or the
    /// player's block): a spot within 48 (`findSpawnPositionNear`) with a
    /// 2×3×2 box of empty collision shapes (`hasEnoughSpace`), the trader
    /// with its 48000-tick despawn delay, `setWanderTarget(reference)` and
    /// `setHomeTo(reference, 16)`, and two llamas within 4.
    pub(super) fn spawn_trader<W: MobWorld + ?Sized>(&mut self, world: &W, reference: IVec3) -> bool {
        let center = reference.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
        let Some(pos) = spot(world, center, RADIUS, MobKind::WanderingTrader, &mut self.rng) else {
            return false;
        };
        let cell = pos.floor().as_ivec3();
        for y in 0..3 {
            for z in 0..2 {
                for x in 0..2 {
                    let open = world.block(cell + IVec3::new(x, y, z)).is_some_and(|b| {
                        crate::world::shape::collision_or_cube(
                            b,
                            |_| Block::AIR,
                            Block::AIR,
                            crate::world::shape::Above::NONE,
                        )
                        .is_empty()
                    });
                    if !open {
                        return false;
                    }
                }
            }
        }
        // The biome tag `without_wandering_trader_spawns` holds The Void alone.
        if world.biome(cell.x, cell.z) == crate::world::terrain::Biome::TheVoid {
            return false;
        }
        self.spawn(MobKind::WanderingTrader, pos);
        let trader = self.mobs.last_mut().unwrap();
        trader.restrict = Some((reference, HOME_RADIUS));
        trader.trader.as_mut().unwrap().home = Some(reference);
        trader.trader.as_mut().unwrap().destination = Some(center);
        let id = trader.villager.as_ref().unwrap().id;
        for _ in 0..2 {
            if let Some(at) = spot(world, pos, 4, MobKind::TraderLlama, &mut self.rng) {
                self.spawn(MobKind::TraderLlama, at);
                self.mobs.last_mut().unwrap().trader.as_mut().unwrap().leader = id;
            }
        }
        self.trader_spawner.chance = MIN_CHANCE;
        true
    }
    pub(super) fn trader_upkeep(&mut self) {
        // Reused ID lookup: no llama-by-trader scan across the mob vector.
        self.trader_leaders.clear();
        // v1.14 Track 5: `Leashable.tickLeash`: a dead merchant's leads
        // fall, and a dead llama's. (No allocation while none is dying.)
        let (mut dead, mut dead_llamas) = (Vec::new(), Vec::new());
        for (i, m) in self.mobs.iter().enumerate() {
            if m.led_by_trader() && !m.alive() {
                dead_llamas.push(i);
            }
            if m.kind == MobKind::WanderingTrader
                && let Some(v) = &m.villager
            {
                if m.alive() {
                    self.trader_leaders.insert(v.id, (m.pos, m.trader.as_ref().unwrap().despawn, m.villager_hand()));
                } else {
                    dead.push(v.id);
                }
            }
        }
        for id in dead {
            for i in self.led_by_merchant(id) {
                self.take_from_trader(i);
            }
        }
        for i in dead_llamas {
            self.take_from_trader(i);
        }
        for m in &mut self.mobs {
            if !m.simulation_active || m.kind != MobKind::TraderLlama {
                continue;
            }
            let stays = m.trader_llama_stays();
            let Some(t) = &mut m.trader else { continue };
            // v1.14 Track 5: somebody else's lead takes it off the
            // merchant's for good.
            if m.leash.is_some() {
                t.leader = 0;
            }
            if let Some(&(pos, despawn, rope)) = self.trader_leaders.get(&t.leader) {
                if !stays {
                    t.despawn = despawn;
                }
                t.destination = Some(pos);
                m.hunt = (m.pos.distance_squared(pos) > 4.0).then_some(pos);
                // Use the existing lead renderer and replica projection. An
                // explicit player/fence lead takes precedence over the merchant.
                if m.leash.is_none() {
                    m.rope.moved(m.leash_pos, rope);
                    m.leash_pos = Some(rope);
                }
            } else if m.leash.is_none() {
                m.leash_pos = None;
            }
        }
    }
}
impl Mob {
    /// v1.2 Track 1 + v1.3 Track 2: the trader's `UseItemGoal`s
    /// ([`super::mob`]'s `trader_goals`) start a drink (holding the potion or
    /// milk bucket in hand) and play `UseItemGoal.stop`'s finishing sound when
    /// the goal stops; this is the item's 32-tick use, which goes on while it
    /// trades too.
    pub(super) fn update_trader(&mut self, dt: f32, _night: bool) {
        let stays = self.kind == MobKind::TraderLlama && self.trader_llama_stays();
        let Some(t) = self.trader.as_mut() else { return };
        let trading = self.villager.as_ref().is_some_and(|v| v.trading);
        if !trading && !stays {
            t.despawn = (t.despawn - dt).max(0.0);
        }
        if self.kind != MobKind::WanderingTrader {
            return;
        }
        // The potion's effect runs out on its own; milk clears it early.
        if t.invisible {
            t.hide_left -= dt;
        }
        if t.invisible && t.hide_left <= 0.0 {
            t.invisible = false;
            t.hide_left = 0.0;
        }
        let mut drink_sound = None;
        let night = t.potion;
        if t.drink > 0.0 {
            let before = (t.drink * 20.0).round() as i32;
            t.drink = (t.drink - dt).max(0.0);
            // R16c: `Consumable.emitParticlesAndSounds` while it drinks
            // (`getConsumeSound`: milk by day, the potion by night; 0.5,
            // 0.9–1.0): every fourth tick once 7 of its 32 have passed
            // (`shouldEmitParticlesAndSounds`), and as it finishes.
            let after = (t.drink * 20.0).round() as i32;
            if (after..before).any(|r| (r + 1) % 4 == 0 && 32 - (r + 1) > 7) || t.drink == 0.0 {
                let cue = if night {
                    crate::event_cues::Cue::WanderingTraderDrinkPotion
                } else {
                    crate::event_cues::Cue::WanderingTraderDrinkMilk
                };
                drink_sound = Some(cue);
            }
            if t.drink == 0.0 {
                t.invisible = night;
                t.hide_left = if night { HIDE_TIME } else { 0.0 };
                // v1.3 (MOB-05c): a save loaded mid-drink restores `drink` and
                // `MainHand` without restoring the running `UseItemGoal`, so
                // finish the same cleanup here when the goal isn't running.
                if !self.trader_drinking_goal_running() {
                    if let Some(t) = self.trader.as_mut() {
                        t.finish_sound = Some(night);
                    }
                    self.equipment.set(crate::entity::equipment::Slot::MainHand, None);
                }
            }
        }
        // v1.2 Track 1: `WanderToPositionGoal` walks to the wander target
        // (`mob::trader_goals`), not the villager walk.
        if let Some(v) = &mut self.villager {
            v.goal = None;
        }
        if let Some(cue) = drink_sound {
            self.cry_after = Some(super::MobSound::Event(cue));
        }
    }
}
/// Every Java item name the wandering trader's trades use.
pub fn trade_item_names() -> impl Iterator<Item = &'static str> {
    super::villager::trades::WANDERING
        .into_iter()
        .flat_map(|(_, _, set)| set)
        .flat_map(|t| [Some(t.wants.0), t.also.map(|a| a.0), Some(t.gives.0)].into_iter().flatten())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::Item;
    use crate::physics::test_util::Grid;

    /// Bells on stone at y < 0.
    struct Bells(Vec<IVec3>);
    impl crate::physics::BlockSource for Bells {
        fn block(&self, p: IVec3) -> Option<Block> {
            Some(if self.0.contains(&p) {
                Block::BELL
            } else if p.y < 0 {
                Block::STONE
            } else {
                Block::AIR
            })
        }
    }
    impl MobWorld for Bells {
        fn loaded(&self, _: IVec3) -> bool {
            true
        }
        fn surface(&self, _: i32, _: i32) -> Option<i32> {
            Some(-1)
        }
        fn exposed(&self, _: IVec3) -> bool {
            true
        }
        fn village_pois(&self, visit: &mut dyn FnMut(IVec3, Block)) {
            for &b in &self.0 {
                visit(b, Block::BELL);
            }
        }
    }

    #[test]
    fn trader_and_llama_spots_use_the_no_leaves_heightmap() {
        let mut w = Grid::flat(1);
        for (roof, y) in [
            (Block::STONE, Some(7.0)),
            (Block::GLASS, None),
            (Block::LEAVES, Some(1.0)),
            (Block::LEAVES.with_water(true), None),
            (Block::TORCH, Some(1.0)),
        ] {
            // With range 1 these four columns cover every possible draw.
            for x in -1..=0 {
                for z in -1..=0 {
                    w.set(IVec3::new(x, 6, z), roof);
                }
            }
            for kind in [MobKind::WanderingTrader, MobKind::TraderLlama] {
                let pos = spot(&w, DVec3::ZERO, 1, kind, &mut crate::entity::Rng::new(3));
                assert_eq!(pos.map(|p| p.y), y, "{kind:?}, {roof:?}");
            }
        }
    }

    /// R13: `PoiManager.find` returns the first bell of `getInRange`'s
    /// stream, not the nearest: chunks from the low corner, x fastest.
    #[test]
    fn the_spawner_meets_at_the_first_bell_javas_poi_stream_reaches() {
        let near = IVec3::new(3, 0, 3);
        let far = IVec3::new(5, 0, -20);
        assert_eq!(first_meeting_point(&Bells(vec![near, far]), IVec3::ZERO, 48), Some(far));
        let west = IVec3::new(-20, 0, 5);
        assert_eq!(first_meeting_point(&Bells(vec![near, west]), IVec3::ZERO, 48), Some(west), "x before x");
        // Outside the 48-block sphere (`distSqr`) there is none.
        assert_eq!(first_meeting_point(&Bells(vec![IVec3::new(40, 0, 40)]), IVec3::ZERO, 48), None);
        // One chunk column: the lower section first.
        let (high, low) = (IVec3::new(1, 20, 1), IVec3::new(2, 3, 2));
        assert_eq!(first_meeting_point(&Bells(vec![high, low]), IVec3::ZERO, 48), Some(low));
    }

    /// R13: `setHomeTo(referencePos, 16)` and `WanderToPositionGoal`
    /// clearing a reached wander target, both kept by a save.
    #[test]
    fn the_trader_keeps_its_home_and_forgets_a_reached_wander_target_through_a_save() {
        let mut e = Entities::new(6);
        let w = Grid::flat(0);
        let home = IVec3::new(2, 0, 3);
        assert!(e.spawn_trader(&w, home));
        assert_eq!(e.mobs[0].restrict, Some((home, HOME_RADIUS)));
        assert_eq!(e.mobs[0].trader.as_ref().unwrap().destination, Some(DVec3::new(2.5, 0.0, 3.5)));
        let saved = e.villagers_to_string();
        let mut copy = Entities::new(9);
        copy.load_villagers(&saved);
        assert_eq!(copy.mobs[0].restrict, Some((home, HOME_RADIUS)));
        assert_eq!(copy.mobs[0].trader.as_ref().unwrap().destination, Some(DVec3::new(2.5, 0.0, 3.5)));
        // v1.2 Track 1: `WanderToPositionGoal.stop` clears it
        // (`mob::trader_goals`); the home stays.
        e.mobs[0].trader.as_mut().unwrap().destination = None;
        let mut copy = Entities::new(9);
        copy.load_villagers(&e.villagers_to_string());
        assert_eq!(copy.mobs[0].restrict, Some((home, HOME_RADIUS)));
        assert_eq!(copy.mobs[0].trader.as_ref().unwrap().destination, None);
    }
    #[test]
    fn merchant_leads_render_after_reload_and_clear_when_the_merchant_is_gone() {
        let mut e = Entities::new(6);
        let w = Grid::flat(0);
        assert!(e.spawn_trader(&w, IVec3::ZERO));
        // R13: the stock draws from the world's trade-set sequences.
        e.mobs[0].villager.as_mut().unwrap().fill_trades(&mut crate::world::loot::RandomSequences::default(), 0);
        let saved = e.villagers_to_string();
        let mut loaded = Entities::new(7);
        loaded.load_villagers(&saved);
        loaded.trader_upkeep();
        let trader = loaded.mobs.iter().find(|m| m.kind == MobKind::WanderingTrader).unwrap();
        // v1.14 Track 19: `AbstractVillager.getRopeHoldPosition`, 0.2 ahead.
        let (sin, cos) = f64::from(trader.body_yaw).sin_cos();
        let anchor = trader.pos + DVec3::new(cos * 0.2, 0.95, sin * 0.2);
        for llama in loaded.mobs.iter().filter(|m| m.kind == MobKind::TraderLlama) {
            assert!(llama.leash_pos.is_some_and(|p| p.distance(anchor) < 1e-6));
            assert_eq!(llama.look()["leash"], serde_json::json!(llama.leash_pos.unwrap().to_array()));
        }
        loaded.mobs.retain(|m| m.kind != MobKind::WanderingTrader);
        loaded.trader_upkeep();
        assert!(loaded.mobs.iter().all(|m| m.leash_pos.is_none()));
    }

    /// v1.2 Track 1: a drink the trader's `UseItemGoal` started (its goals
    /// are tested in `mob::trader_goals`) lasts 32 ticks and is announced
    /// once; Invisibility lasts 3600 ticks; milk clears it; the time left
    /// survives a save.
    #[test]
    fn invisibility_lasts_three_minutes_and_milk_clears_it() {
        let mut e = Entities::new(6);
        e.spawn(MobKind::WanderingTrader, DVec3::ZERO);
        let m = &mut e.mobs[0];
        let drink = |m: &mut Mob, potion: bool| {
            let t = m.trader.as_mut().unwrap();
            t.drink = DRINK_TIME;
            t.potion = potion;
        };
        m.update_trader(0.05, true);
        assert!(!m.trader.as_ref().unwrap().invisible, "nothing drinks on its own");
        drink(m, true);
        for _ in 0..33 {
            m.update_trader(0.05, true);
        }
        assert!(m.trader.as_ref().unwrap().invisible);
        // 3600 ticks later the effect lapses.
        m.update_trader(179.0, true);
        assert!(m.trader.as_ref().unwrap().invisible);
        m.update_trader(1.0, true);
        assert!(!m.trader.as_ref().unwrap().invisible);
        drink(m, true);
        for _ in 0..33 {
            m.update_trader(0.05, true);
        }
        assert!(m.trader.as_ref().unwrap().invisible);
        // Milk clears it early.
        drink(m, false);
        for _ in 0..33 {
            m.update_trader(0.05, false);
        }
        assert!(!m.trader.as_ref().unwrap().invisible);
        // The remaining time survives a save.
        drink(m, true);
        for _ in 0..33 {
            m.update_trader(0.05, true);
        }
        m.update_trader(60.0, true);
        let t = Trader::load(&m.trader.as_ref().unwrap().save(), DVec3::ZERO).unwrap();
        assert!(t.invisible && (t.hide_left - 120.0).abs() < 0.2, "{}", t.hide_left);
    }
    #[test]
    fn chance_progresses_daily_and_caps() {
        // R13: the wait is counted down 1200 ticks at a time.
        let mut s = Spawner::default();
        let mut rolls = Vec::new();
        for tick in 1..=24000 * 4 {
            if let Some(c) = s.attempt(0.05) {
                rolls.push((tick, c));
            }
        }
        assert_eq!(rolls, [(24000, 25), (48000, 50), (72000, 75), (96000, 75)]);
        // A saved wait that isn't a whole number of steps rolls at the step
        // that takes it to 0 or below.
        let mut s = Spawner { delay: 2470.0 / 20.0, ..Spawner::default() };
        let first = (1..=24000).find(|_| s.attempt(0.05).is_some());
        assert_eq!(first, Some(3600));
        assert_eq!(s.delay, 1200.0);
    }
    #[test]
    fn caravan_stock_lifetime_and_potions() {
        let mut e = Entities::new(6);
        let w = Grid::flat(0);
        assert!(e.spawn_trader(&w, IVec3::ZERO));
        // R13: the stock draws from the world's trade-set sequences.
        e.mobs[0].villager.as_mut().unwrap().fill_trades(&mut crate::world::loot::RandomSequences::default(), 0);
        assert_eq!(e.count(MobKind::WanderingTrader), 1);
        assert_eq!(e.count(MobKind::TraderLlama), 2);
        let v = e.mobs[0].villager.as_ref().unwrap();
        // Java 26.3: two `buying` offers (paid in emeralds), then two
        // `uncommon` and five `common` (sold for emeralds), all distinct.
        assert_eq!(v.offers.iter().flatten().count(), 9);
        for (i, o) in v.offers.iter().flatten().enumerate() {
            assert_eq!(o.output.item == Item::EMERALD, i < 2, "{o:?}");
            assert_eq!(o.cost.item == Item::EMERALD, i >= 2, "{o:?}");
            assert!(v.offers[..i].iter().flatten().all(|p| p != o));
        }
        // v1.2 Track 1: its `UseItemGoal`s start the drinks
        // (`mob::trader_goals`).
        let drink = |e: &mut Entities, potion: bool| {
            let t = e.mobs[0].trader.as_mut().unwrap();
            t.drink = DRINK_TIME;
            t.potion = potion;
        };
        drink(&mut e, true);
        for _ in 0..33 {
            e.mobs[0].update_trader(0.05, true);
        }
        assert!(e.mobs[0].trader.as_ref().unwrap().invisible);
        drink(&mut e, false);
        for _ in 0..33 {
            e.mobs[0].update_trader(0.05, false);
        }
        assert!(!e.mobs[0].trader.as_ref().unwrap().invisible);
        let before = e.mobs[0].trader.as_ref().unwrap().despawn;
        e.mobs[0].villager.as_mut().unwrap().trading = true;
        e.mobs[0].update_trader(10.0, false);
        assert_eq!(e.mobs[0].trader.as_ref().unwrap().despawn, before);
    }
    #[test]
    fn caravan_save_preserves_stock_leaders_timers_and_spawn_progress() {
        let mut e = Entities::new(6);
        let w = Grid::flat(0);
        assert!(e.spawn_trader(&w, IVec3::ZERO));
        // R13: the stock draws from the world's trade-set sequences.
        e.mobs[0].villager.as_mut().unwrap().fill_trades(&mut crate::world::loot::RandomSequences::default(), 0);
        e.trader_spawner.delay = 123.5;
        e.trader_spawner.chance = 75;
        e.mobs[0].villager.as_mut().unwrap().offers[0].as_mut().unwrap().uses = 1;
        e.mobs[0].trader.as_mut().unwrap().despawn = 900.25;
        e.mobs[0].trader.as_mut().unwrap().invisible = true;
        e.trader_upkeep();
        let mut copy = Entities::new(9);
        copy.load_villagers(&e.villagers_to_string());
        assert_eq!(copy.mobs.len(), 3);
        assert_eq!(copy.trader_spawner.delay, 123.5);
        assert_eq!(copy.trader_spawner.chance, 75);
        assert!(copy.mobs[0].trader.as_ref().unwrap().invisible);
        assert_eq!(copy.mobs[0].trader.as_ref().unwrap().despawn, 900.25);
        assert_eq!(copy.mobs[0].villager.as_ref().unwrap().offers, e.mobs[0].villager.as_ref().unwrap().offers);
        assert_eq!(copy.mobs[1].trader.as_ref().unwrap().leader, copy.mobs[0].villager.as_ref().unwrap().id);
        let ctx =
            Ctx::overworld(vec![super::super::Target::new(super::super::PlayerId::HOST, DVec3::ZERO, false)], 1.0);
        copy.mobs[0].trader.as_mut().unwrap().despawn = 0.0;
        copy.update(0.05, &w, &ctx);
        assert_eq!(copy.count(MobKind::WanderingTrader), 0);
        assert_eq!(copy.count(MobKind::TraderLlama), 0);
    }
}
