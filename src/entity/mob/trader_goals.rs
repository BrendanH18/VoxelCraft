//! v1.2 Track 1 (MOB-02d): the wandering trader's whole 26.3 goal table on
//! the shared [`selector`](super::selector) (`WanderingTrader.registerGoals`),
//! replacing the avoid goals of the older split selector, the walk to its
//! wander target through the villager walk and the drinking timer that
//! chose its own potion:
//!
//! | Priority | Goal | Flags |
//! | --- | --- | --- |
//! | 0 | `FloatGoal` (every tick) | `JUMP` |
//! | 0 | `UseItemGoal` (Invisibility potion; dark outside and visible) | – |
//! | 0 | `UseItemGoal` (milk; bright outside and invisible) | – |
//! | 1 | `TradeWithPlayerGoal` | `JUMP`, `MOVE` |
//! | 1 | `AvoidEntityGoal` ×7 (zombies 8, evokers 12, vindicators 8, vexes 8, pillagers 15, illusioners 12, zoglins 10; 0.5, 0.5) | `MOVE` |
//! | 1 | `PanicGoal(0.5)` | `MOVE` |
//! | 1 | `LookAtTradingPlayerGoal` | `LOOK` |
//! | 2 | `WanderToPositionGoal(2.0, 0.35)` | `MOVE` |
//! | 4 | `MoveTowardsRestrictionGoal(0.35)` | `MOVE` |
//! | 8 | `WaterAvoidingRandomStrollGoal(0.35)` | `MOVE` |
//! | 9 | `InteractGoal(Player, 3, 1)` | `LOOK`, `MOVE` |
//! | 10 | `LookAtPlayerGoal(Mob, 8)` | `LOOK` |
//!
//! The avoid, panic and stroll goals are `goals::table`'s entries, the
//! looks [`super::head`]'s; the rest are here. The drink itself (the item's
//! 32 use ticks, its effect and sounds) runs in
//! [`Mob::update_trader`](crate::entity::wandering_trader), as
//! `LivingEntity`'s item use does in Java.
use glam::DVec3;

use super::registered::{Reg, Slot as S, r};
use super::selector::{JUMP, LOOK, MOVE, every_tick, spec};
use super::{Mob, MobWorld};
use crate::entity::{Ctx, Rng};

/// The trader's own goals ([`S::Own`]).
const DRINK_POTION: u8 = 0;
const DRINK_MILK: u8 = 1;
const TRADE: u8 = 2;
const WANDER: u8 = 3;
const HOME: u8 = 4;

pub(super) const WANDERING_TRADER: &[Reg] = &[
    r(every_tick(0, JUMP), S::Float),
    r(spec(0, 0), S::Own(DRINK_POTION)),
    r(spec(0, 0), S::Own(DRINK_MILK)),
    r(spec(1, JUMP | MOVE), S::Own(TRADE)),
    r(spec(1, MOVE), S::Table(0)),
    r(spec(1, MOVE), S::Table(1)),
    r(spec(1, MOVE), S::Table(2)),
    r(spec(1, MOVE), S::Table(3)),
    r(spec(1, MOVE), S::Table(4)),
    r(spec(1, MOVE), S::Table(5)),
    r(spec(1, MOVE), S::Table(6)),
    r(spec(1, MOVE), S::Table(7)),
    r(spec(1, LOOK), S::Look(0)),
    r(spec(2, MOVE), S::Own(WANDER)),
    r(spec(4, MOVE), S::Own(HOME)),
    r(spec(8, MOVE), S::Table(8)),
    r(spec(9, LOOK | MOVE), S::Look(1)),
    r(spec(10, LOOK), S::Look(2)),
];

/// `WanderToPositionGoal`'s `stopDistance` and `speedModifier`, and the
/// 10-block steps it takes toward a farther target.
const STOP_DISTANCE: f64 = 2.0;
const SPEED: f64 = 0.35;
const STEP: f64 = 10.0;

impl Mob {
    /// The wander target's block centre (`closerToCenterThan`), as
    /// [`crate::entity::wandering_trader::Trader::destination`] keeps the
    /// block's x and z centre.
    fn wander_centre(&self) -> Option<DVec3> {
        self.trader.as_ref()?.destination.map(|d| d + DVec3::Y * 0.5)
    }

    fn wander_too_far(&self, distance: f64) -> Option<bool> {
        self.wander_centre().map(|c| c.distance_squared(self.pos) >= distance * distance)
    }

    pub(super) fn trader_can_use<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng, i: u8) -> bool {
        let Some(t) = self.trader.as_ref() else { return false };
        let (dark, bright) = match ctx.dimension {
            crate::world::terrain::Dimension::Custom(_) => (
                ctx.dimension.is_dark_outside(ctx.spawn_light.sky_darken),
                ctx.dimension.is_bright_outside(ctx.spawn_light.sky_darken),
            ),
            _ => (self.trader_night, !self.trader_night),
        };
        match i {
            // `UseItemGoal`'s predicates: `isDarkOutside() && !isInvisible()`,
            // `isBrightOutside() && isInvisible()`.
            DRINK_POTION => dark && !t.invisible && t.drink <= 0.0,
            DRINK_MILK => bright && t.invisible && t.drink <= 0.0,
            // `TradeWithPlayerGoal.canUse`: alive, not in water, on the
            // ground, not hurt recently (`hurtTime > 0`), a trading player
            // within 4 blocks.
            TRADE => {
                let customer = self.villager.as_ref().filter(|v| v.trading).and_then(|v| v.customer);
                self.alive()
                    && !self.in_water
                    && self.on_ground
                    && self.hurt <= 0.0
                    && customer
                        .and_then(|id| ctx.players.iter().find(|p| p.id == id))
                        .is_some_and(|p| p.pos.distance_squared(self.pos) <= 16.0)
            }
            // `WanderToPositionGoal.canUse`: a wander target at least 2 blocks
            // from the block's centre.
            WANDER => self.wander_too_far(STOP_DISTANCE) == Some(true),
            // `MoveTowardsRestrictionGoal.canUse`: outside its home, a spot
            // `DefaultRandomPos.getPosTowards(16, 7, home's bottom centre,
            // PI/2)`, which `start` walks to.
            HOME => {
                let Some((home, _)) = self.restrict else { return false };
                if self.within_home(self.pos.floor().as_ivec3()) {
                    return false;
                }
                let toward = home.as_dvec3() + DVec3::new(0.5, 0.0, 0.5);
                let Some(goal) = self.pos_towards(w, ctx, rng, 16, 7, toward, std::f64::consts::FRAC_PI_2) else {
                    return false;
                };
                let speed = self.goal_speed(SPEED);
                self.walk_to(w, goal, 1, speed, false)
            }
            _ => false,
        }
    }

    pub(super) fn trader_can_continue<W: MobWorld + ?Sized>(&mut self, w: &W, ctx: &Ctx, rng: &mut Rng, i: u8) -> bool {
        match i {
            // `UseItemGoal.canContinueToUse`: `isUsingItem`.
            DRINK_POTION | DRINK_MILK => self.trader.as_ref().is_some_and(|t| t.drink > 0.0),
            // `MoveTowardsRestrictionGoal.canContinueToUse`: the path runs.
            HOME => !self.nav.is_done(),
            _ => self.trader_can_use(w, ctx, rng, i),
        }
    }

    /// Whether either `UseItemGoal` (`DRINK_POTION` or `DRINK_MILK`, indices 1
    /// and 2 in `WANDERING_TRADER`) is currently running in the goal selector.
    pub(crate) fn trader_drinking_goal_running(&self) -> bool {
        self.goals.sel.running(1) || self.goals.sel.running(2)
    }

    pub(super) fn trader_start(&mut self, i: u8) {
        match i {
            // `UseItemGoal.start`: `setItemSlot(MAINHAND, item.copy())` and
            // `startUsingItem` (a potion's or a milk bucket's 32 ticks).
            DRINK_POTION | DRINK_MILK => {
                let potion = i == DRINK_POTION;
                if let Some(t) = self.trader.as_mut() {
                    t.drink = crate::entity::wandering_trader::DRINK_TIME;
                    t.potion = potion;
                }
                let item = if potion {
                    crate::item::Item::potion(
                        crate::potion::Potion::from_id("invisibility").unwrap_or(crate::potion::Potion::WATER),
                    )
                } else {
                    crate::item::Item::MILK_BUCKET
                };
                self.equipment
                    .set(crate::entity::equipment::Slot::MainHand, Some(crate::inventory::Stack::new(item, 1)));
            }
            // `TradeWithPlayerGoal.start`: the navigation stops.
            TRADE => self.stop_navigation(),
            _ => {}
        }
    }

    pub(super) fn trader_stop(&mut self, i: u8) {
        match i {
            // `UseItemGoal.stop`: clear main hand and play `finishUsingSound`.
            DRINK_POTION | DRINK_MILK => {
                self.equipment.set(crate::entity::equipment::Slot::MainHand, None);
                if let Some(t) = self.trader.as_mut() {
                    t.finish_sound = Some(i == DRINK_POTION);
                }
            }
            // `TradeWithPlayerGoal.stop`: `setTradingPlayer(null)`.
            TRADE => {
                if let Some(v) = self.villager.as_mut() {
                    v.set_customer(None);
                    v.trading = false;
                }
            }
            // `WanderToPositionGoal.stop`: `setWanderTarget(null)`, the
            // navigation stops.
            WANDER => {
                if let Some(t) = self.trader.as_mut() {
                    t.destination = None;
                }
                self.stop_navigation();
            }
            _ => {}
        }
    }

    /// `WanderToPositionGoal.tick`: once the last walk is done, walk at
    /// 0.35 to the target, or 10 blocks toward it while it is 10 or more
    /// away.
    pub(super) fn trader_tick<W: MobWorld + ?Sized>(&mut self, w: &W, i: u8) {
        if i != WANDER || !self.nav.is_done() {
            return;
        }
        let Some(dest) = self.trader.as_ref().and_then(|t| t.destination) else { return };
        let cell = dest.floor().as_ivec3();
        let goal = if self.wander_too_far(STEP) == Some(true) {
            let to = (cell.as_dvec3() - self.pos).normalize_or_zero();
            (self.pos + to * STEP).floor().as_ivec3()
        } else {
            cell
        };
        let speed = self.goal_speed(SPEED);
        self.walk_to(w, goal, 0, speed, false);
    }

    /// The walk of a running wander or home goal.
    pub(super) fn trader_wish<W: MobWorld + ?Sized>(&mut self, w: &W) -> Option<(Option<DVec3>, f64)> {
        let table = super::registered::table(self.kind)?;
        let g = self.goals.sel.holder(MOVE)?;
        if !matches!(table[g].slot, S::Own(WANDER) | S::Own(HOME)) {
            return None;
        }
        if self.nav.is_done() {
            return Some((None, 0.0));
        }
        let speed = self.goal_speed(SPEED);
        Some((self.follow_path(w, speed, false), speed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entity::mob::selector::Spec;
    use crate::entity::{Entities, EntityEvent, MobKind, MobSound, PlayerId, Target};
    use crate::physics::test_util::Grid;
    use crate::simulation::lighting::SpawnLight;
    use crate::world::terrain::Dimension;

    fn ctx(players: Vec<Target>) -> Ctx {
        Ctx {
            players,
            daylight: 1.0,
            spawn_light: SpawnLight::DAY,
            spawning: false,
            raining: false,
            dimension: Dimension::Overworld,
        }
    }

    fn trader(e: &mut Entities, pos: DVec3) -> usize {
        e.spawn(MobKind::WanderingTrader, pos);
        e.ensure_mob_ids();
        let i = e.mobs.len() - 1;
        e.mobs[i].on_ground = true;
        let t = e.mobs[i].trader.as_mut().unwrap();
        t.destination = None;
        i
    }

    fn running(m: &Mob, slot: S) -> bool {
        super::super::registered::index_of(m.kind, slot).is_some_and(|i| m.goals.sel.running(i))
    }

    /// `WanderingTrader.registerGoals` in registration order with Java's
    /// priorities and flags; the avoid, panic and stroll entries are its
    /// `goals::table` (Java's ranges and speeds), the looks its head table.
    #[test]
    fn the_traders_table_follows_javas_register_goals() {
        let table = super::super::registered::table(MobKind::WanderingTrader).unwrap();
        let got: Vec<(u8, u8, bool, S)> =
            table.iter().map(|g| (g.spec.priority, g.spec.flags, g.spec.every_tick, g.slot)).collect();
        let mut want = vec![
            (0, JUMP, true, S::Float),
            (0, 0, false, S::Own(DRINK_POTION)),
            (0, 0, false, S::Own(DRINK_MILK)),
            (1, JUMP | MOVE, false, S::Own(TRADE)),
        ];
        want.extend((0..8).map(|t| (1, MOVE, false, S::Table(t))));
        want.extend([
            (1, LOOK, false, S::Look(0)),
            (2, MOVE, false, S::Own(WANDER)),
            (4, MOVE, false, S::Own(HOME)),
            (8, MOVE, false, S::Table(8)),
            (9, LOOK | MOVE, false, S::Look(1)),
            (10, LOOK, false, S::Look(2)),
        ]);
        assert_eq!(got, want);
        assert!(table.iter().all(|g| g.spec == Spec { interruptable: true, ..g.spec }));
        use super::super::goals::{self, Avoided, Goal as G};
        let entries = goals::table(MobKind::WanderingTrader);
        let avoided: Vec<(Avoided, f64)> = entries[..7]
            .iter()
            .map(|e| match e.goal {
                G::Avoid(a) => (a.what, a.dist),
                _ => panic!("{e:?}"),
            })
            .collect();
        assert_eq!(
            avoided,
            [
                (Avoided::Zombie, 8.0),
                (Avoided::Evoker, 12.0),
                (Avoided::Vindicator, 8.0),
                (Avoided::Vex, 8.0),
                (Avoided::Pillager, 15.0),
                (Avoided::Illusioner, 12.0),
                (Avoided::Zoglin, 10.0)
            ]
        );
        assert_eq!((entries[7].goal, entries[7].speed), (G::Panic, 0.5));
        assert_eq!((entries[8].goal, entries[8].speed), (G::Stroll, 0.35));
    }

    #[test]
    fn custom_trader_drinks_only_when_the_level_is_bright_or_dark_outside() {
        use crate::world::{custom_dimension::Registry, world_type::WorldKind};
        use serde_json::json;

        let dimension = |name: &str, terrain: serde_json::Value| {
            let stem = json!({"test:trader":{"type":name,"generator":terrain}});
            Registry::from_text(&stem.to_string()).unwrap().custom()[0]
        };
        let mut c = ctx(vec![]);
        let mut e = Entities::new(3);
        let i = trader(&mut e, DVec3::new(0.5, 1.0, 0.5));
        let m = &mut e.mobs[i];
        let w = Grid::flat(1);
        let mut rng = Rng::new(3);
        c.dimension = dimension("overworld", WorldKind::Default.to_json());
        c.spawn_light = SpawnLight::NIGHT;
        assert!(!c.bright_for_goals());
        assert!(m.trader_can_use(&w, &c, &mut rng, DRINK_POTION));
        m.trader.as_mut().unwrap().invisible = true;
        assert!(!m.trader_can_use(&w, &c, &mut rng, DRINK_MILK));
        c.spawn_light = SpawnLight::DAY;
        assert!(m.trader_can_use(&w, &c, &mut rng, DRINK_MILK));

        c.dimension = dimension("the_end", json!({"type":"noise","settings":"end","biome_source":{"type":"the_end"}}));
        assert!(!c.bright_for_goals());
        assert!(!m.trader_can_use(&w, &c, &mut rng, DRINK_MILK));
        m.trader.as_mut().unwrap().invisible = false;
        m.trader_night = true;
        c.spawn_light = SpawnLight::NIGHT;
        assert!(!m.trader_can_use(&w, &c, &mut rng, DRINK_POTION));
    }

    /// The `UseItemGoal`s: after dark a visible trader drinks Invisibility
    /// (32 ticks, then the potion's sound); by day an invisible one drinks
    /// milk. Both go on while it trades.
    #[test]
    fn the_trader_drinks_invisibility_after_dark_and_milk_by_day() {
        let world = Grid::flat(1);
        let mut e = Entities::new(3);
        let t = trader(&mut e, DVec3::new(0.5, 1.0, 0.5));
        e.village_time = 0.6;
        let c = ctx(vec![]);
        let mut sound = None;
        for _ in 0..40 {
            for x in e.update(0.05, &world, &c) {
                if let EntityEvent::Sound { sound: MobSound::TraderDrink(v), .. } = x {
                    sound = Some(v);
                }
            }
            if sound.is_some() {
                break;
            }
        }
        assert_eq!(sound, Some(true), "the Invisibility potion");
        assert!(e.mobs[t].trader.as_ref().unwrap().invisible);
        e.village_time = 0.25;
        e.mobs[t].villager.as_mut().unwrap().trading = true;
        let mut sound = None;
        for _ in 0..40 {
            for x in e.update(0.05, &world, &c) {
                if let EntityEvent::Sound { sound: MobSound::TraderDrink(v), .. } = x {
                    sound = Some(v);
                }
            }
            if sound.is_some() {
                break;
            }
        }
        assert_eq!(sound, Some(false), "milk, mid-trade too");
        assert!(!e.mobs[t].trader.as_ref().unwrap().invisible);
    }

    /// `WanderToPositionGoal(2.0, 0.35)`: the trader walks to its wander
    /// target and, within 2 blocks of its centre, the goal stops and
    /// forgets it (`setWanderTarget(null)`).
    #[test]
    fn the_trader_walks_to_its_wander_target_and_forgets_it() {
        let world = Grid::flat(1);
        let mut e = Entities::new(4);
        let t = trader(&mut e, DVec3::new(0.5, 1.0, 0.5));
        e.mobs[t].trader.as_mut().unwrap().destination = Some(DVec3::new(8.5, 1.0, 0.5));
        let c = ctx(vec![]);
        let mut walked = false;
        for _ in 0..400 {
            e.update(0.05, &world, &c);
            walked |= running(&e.mobs[t], S::Own(WANDER));
            if e.mobs[t].trader.as_ref().unwrap().destination.is_none() {
                break;
            }
        }
        assert!(walked, "the wander goal ran");
        let m = &e.mobs[t];
        assert_eq!(m.trader.as_ref().unwrap().destination, None);
        assert!(m.pos.distance(DVec3::new(8.5, 1.5, 0.5)) < 2.5, "it got there: {:?}", m.pos);
        assert!(!running(m, S::Own(WANDER)));
    }

    /// `TradeWithPlayerGoal`: a trading player within 4 blocks holds the
    /// trader's `MOVE` and `JUMP`; past 4 blocks the goal stops.
    #[test]
    fn trading_holds_the_trader_while_the_player_is_near() {
        let world = Grid::flat(1);
        let mut e = Entities::new(5);
        let t = trader(&mut e, DVec3::new(0.5, 1.0, 0.5));
        // Settle onto the ground (resting gravity) before opening the trade.
        e.update(0.05, &world, &ctx(Vec::new()));
        e.mobs[t].trader.as_mut().unwrap().destination = Some(DVec3::new(12.5, 1.0, 0.5));
        let v = e.mobs[t].villager.as_mut().unwrap();
        v.trading = true;
        v.customer = Some(PlayerId::HOST);
        let near = ctx(vec![Target::new(PlayerId::HOST, DVec3::new(2.5, 1.0, 0.5), true)]);
        for _ in 0..10 {
            e.update(0.05, &world, &near);
        }
        let m = &e.mobs[t];
        assert!(running(m, S::Own(TRADE)) && !running(m, S::Own(WANDER)));
        assert!(m.pos.x < 1.0, "it stands to trade: {:?}", m.pos);
        let far = ctx(vec![Target::new(PlayerId::HOST, DVec3::new(6.5, 1.0, 0.5), true)]);
        for _ in 0..4 {
            e.update(0.05, &world, &far);
        }
        assert!(!running(&e.mobs[t], S::Own(TRADE)));
    }

    /// v1.3 (MOB-05c): a wandering trader saved mid-drink restores its timer
    /// and equipped potion without the running `UseItemGoal`; finishing the
    /// drink still clears `MainHand` and emits `TraderDrink`.
    #[test]
    fn reloaded_mid_drink_trader_clears_hand_and_plays_finish_sound() {
        let world = Grid::flat(1);
        let mut e = Entities::new(9);
        let t = trader(&mut e, DVec3::new(0.5, 1.0, 0.5));
        {
            let m = &mut e.mobs[t];
            let tr = m.trader.as_mut().unwrap();
            tr.drink = 0.10;
            tr.potion = true;
            m.equipment.set(
                crate::entity::equipment::Slot::MainHand,
                Some(crate::inventory::Stack::new(
                    crate::item::Item::potion(
                        crate::potion::Potion::from_id("invisibility").unwrap_or(crate::potion::Potion::WATER),
                    ),
                    1,
                )),
            );
        }
        // Save/reload `Trader` state while `UseItemGoal` is NOT running.
        let saved = e.mobs[t].trader.as_ref().unwrap().save();
        let reloaded = crate::entity::wandering_trader::Trader::load(&saved, DVec3::new(0.5, 1.0, 0.5)).unwrap();
        assert!(reloaded.drink > 0.0, "drink timer persisted");
        e.mobs[t].trader = Some(Box::new(reloaded));
        assert!(!e.mobs[t].trader_drinking_goal_running());
        e.village_time = 0.7;
        let mut sounded = false;
        for _ in 0..5 {
            let events = e.update(0.05, &world, &ctx(Vec::new()));
            sounded |=
                events.iter().any(|ev| matches!(ev, EntityEvent::Sound { sound: MobSound::TraderDrink(true), .. }));
        }
        assert!(e.mobs[t].trader.as_ref().unwrap().invisible);
        assert!(e.mobs[t].equipment.get(crate::entity::equipment::Slot::MainHand).is_none(), "hand cleared");
        assert!(sounded, "finish sound played");
    }
}
