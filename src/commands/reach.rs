//! v1.16 Track 0: land a command names that isn't in yet.
//!
//! Java's `BlockPosArgument.getLoadedBlockPos` and `Level.hasChunkAt` go by
//! the chunk's ticket (`ServerChunkCache.hasChunk`), and the read that
//! follows waits for the chunk (`getChunk`). So "That position is not
//! loaded" means that nothing keeps the land loaded, never that the server
//! hasn't come round to it: not on its first tick, and not while it is
//! paused or sprinting. Here streaming may still be on its way, and a
//! command loads what it needs itself.

use glam::{IVec2, IVec3};

use super::Server;
use super::blocks::{NOT_LOADED, area_loaded};
use super::run::{BUDGET, TOO_MUCH};
use crate::world::World;
use crate::world::chunk::CHUNK_VOLUME;

/// What loading one storage column costs a command, as `/summon` pays for
/// the chunk it needs.
const LOAD: u64 = CHUNK_VOLUME as u64;

/// What `/forceload add` leaves of its budget to the rest of its chain when
/// it loads the chunks it marks.
const SPARE: u64 = BUDGET / 4;

/// And when it loads what else their tickets hold: the other marks of the
/// chain come first.
const SPARE_AROUND: u64 = BUDGET / 2;

/// Which land a command has loaded for it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Land {
    /// What a ticket keeps loaded.
    Kept,
    /// What lies between corners that are loaded. `/fill` and `/execute if
    /// blocks` check those alone, and the blocks they then read load the
    /// rest (`Level.getBlockState`).
    Between,
}

impl Land {
    /// Each read starts the one-tick ticket of its land anew
    /// (`TicketStorage.addTicket`). Only what may load land that nothing
    /// keeps gives it a first one.
    fn hold(self, world: &mut World, min: IVec3, max: IVec3) {
        match self {
            Land::Kept => world.renew_brief_holds(min, max),
            Land::Between => world.hold_box_briefly(min, max),
        }
    }
}

impl Server<'_> {
    /// How many columns the command can pay for and still have `spare` of
    /// its budget. A mod that runs out of fuel is stopped, so its commands
    /// spend at most half of what it has left.
    fn columns_within(&self, spare: u64) -> usize {
        let left = BUDGET.saturating_sub(self.spent).saturating_sub(spare);
        let left = if self.for_mod() { left.min(self.within() / 2) } else { left };
        (left / LOAD) as usize
    }

    /// Loads `columns`, with the entities there.
    fn load_columns(&mut self, level: usize, columns: &[IVec2]) {
        self.work(columns.len() as u64 * LOAD);
        let level = &mut self.levels[level];
        level.world.load_columns_for_command(columns);
        level.entities.load_command_entities(level.world);
    }

    /// Makes sure the box between `a` and `b` is in, and refuses what may
    /// not be loaded for it.
    pub(super) fn reach(&mut self, level: usize, a: IVec3, b: IVec3, land: Land) -> Result<(), String> {
        let (min, max) = (a.min(b), a.max(b));
        let world = &mut *self.levels[level].world;
        if area_loaded(world, min, max) {
            land.hold(world, min, max);
            return Ok(());
        }
        let world = &*self.levels[level].world;
        let most = self.columns_within(0).min(world.at_once_left()[0]);
        let missing: Vec<IVec2> = world.missing_columns(min, max).take(most + 1).collect();
        if land == Land::Kept && !missing.iter().all(|&c| world.keeps_loaded(c)) {
            return Err(NOT_LOADED.into());
        }
        if missing.len() > most {
            // A mod can try again: the land comes in by itself.
            return Err(if self.for_mod() { NOT_LOADED } else { TOO_MUCH }.into());
        }
        self.load_columns(level, &missing);
        let world = &mut *self.levels[level].world;
        // A LAN guest's copy of the world loads nothing.
        if !area_loaded(world, min, max) {
            return Err(NOT_LOADED.into());
        }
        land.hold(world, min, max);
        Ok(())
    }

    /// `ServerLevel.setChunkForced` for each of `chunks`: marks them and
    /// loads them, and then the two chunks round them that their tickets
    /// hold, which Java's server loads next. Returns those that weren't
    /// marked yet. What the command can't pay for streams in, or loads when
    /// another command needs it.
    pub(super) fn force_chunks(
        &mut self,
        level: usize,
        chunks: impl IntoIterator<Item = (i32, i32)>,
    ) -> Vec<(i32, i32)> {
        let [_, left, left_around] = self.levels[level].world.at_once_left();
        let most = self.columns_within(SPARE).min(left);
        let most_around = self.columns_within(SPARE_AROUND).min(left_around);
        let world = &mut *self.levels[level].world;
        let new = world.force_chunks(chunks);
        if most == 0 {
            return new;
        }
        let mut columns = world.marked_columns_missing(&new, false);
        columns.truncate(most);
        let mut around = world.marked_columns_missing(&new, true);
        around.retain(|c| !columns.contains(c));
        around.truncate(most_around.saturating_sub(columns.len()));
        columns.append(&mut around);
        if !columns.is_empty() {
            self.load_columns(level, &columns);
        }
        new
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::commands::LevelRef;
    use crate::entity::Entities;
    use crate::mods::limits::COMMAND_WORK_FUEL;
    use crate::rules::GameRules;
    use crate::world::terrain::{Dimension, Generator};

    fn on(mut world: World, test: impl FnOnce(&mut Server<'_>)) {
        let mut entities = Entities::new(1);
        let rules = GameRules::default();
        let level = LevelRef { dimension: Dimension::Overworld, world: &mut world, entities: &mut entities };
        test(&mut Server::new(Vec::new(), Dimension::Overworld, vec![level], &rules, 7));
    }

    fn land() -> World {
        World::new_headless(Arc::new(Generator::new(1)), Default::default(), 2)
    }

    fn columns(s: &Server) -> usize {
        s.levels[0].world.loaded_chunks() / Dimension::Overworld.chunk_rows().len()
    }

    const AT: IVec3 = IVec3::new(8, 200, 8);

    /// Land costs what `/summon` pays for it, and a command that can't pay
    /// says so and loads nothing.
    #[test]
    fn land_is_paid_for_from_the_commands_budget() {
        on(land(), |s| {
            s.levels[0].world.force_chunks([(0, 0)]);
            s.spent = BUDGET - LOAD + 1;
            assert_eq!(s.reach(0, AT, AT, Land::Kept), Err(TOO_MUCH.into()));
            assert_eq!(columns(s), 0);
            s.spent = BUDGET - LOAD;
            assert_eq!(s.reach(0, AT, AT, Land::Kept), Ok(()));
            assert_eq!((columns(s), s.spent), (1, BUDGET));
            assert_eq!(s.reach(0, AT, AT, Land::Kept), Ok(()), "it is there now, and free");
            s.spent = 0;
            let far = AT + 200 * IVec3::X;
            assert_eq!(s.reach(0, AT, far, Land::Kept), Err(NOT_LOADED.into()), "nothing holds it");
            assert_eq!((columns(s), s.spent), (1, 0));
            // However long a box is, no more is counted than can be paid.
            let end = IVec3::new(29_999_999, 200, 29_999_999);
            assert_eq!(s.reach(0, AT, end, Land::Between), Err(TOO_MUCH.into()));
            assert_eq!(columns(s), 1);
        });
    }

    /// `/execute as @e at @s run forceload add ~ ~` marks as many chunks as
    /// before: loading them never uses up the chain's budget, and what lies
    /// round one mark doesn't take the next one's place.
    #[test]
    fn marking_land_leaves_the_chain_its_budget() {
        on(land(), |s| {
            // Chunks 98 to 102 each way: three storage columns by three.
            assert_eq!(s.force_chunks(0, [(100, 100)]), [(100, 100)]);
            assert_eq!((columns(s), s.spent), (9, 9 * LOAD));
            assert!(s.levels[0].world.kept_columns_missing().is_empty());
            // Its own column and one round it, and then its own alone.
            s.spent = BUDGET - SPARE_AROUND - 2 * LOAD;
            s.force_chunks(0, [(200, 100)]);
            assert_eq!((columns(s), s.spent), (11, BUDGET - SPARE_AROUND));
            s.force_chunks(0, [(300, 100)]);
            assert_eq!((columns(s), s.spent), (12, BUDGET - SPARE_AROUND + LOAD));
            assert!(s.levels[0].world.column_loaded(4800, 1600));
            // Three chunks in two columns, of which it can pay for one.
            s.spent = BUDGET - SPARE - LOAD;
            assert_eq!(s.force_chunks(0, [(0, 0), (1, 1), (2, 0)]), [(0, 0), (1, 1), (2, 0)]);
            assert_eq!((columns(s), s.spent), (13, BUDGET - SPARE));
            assert_eq!(s.force_chunks(0, [(4, 0), (0, 0)]), [(4, 0)]);
            assert_eq!((columns(s), s.spent), (13, BUDGET - SPARE));
            assert_eq!(s.levels[0].world.forced.len(), 7);
        });
    }

    /// Each line of a function and each message of a guest has a budget of
    /// its own. Together they load so much between two streaming steps. Then
    /// `/forceload` only marks, and later what reads its land is refused.
    #[test]
    fn many_lines_load_only_so_much_land_at_once() {
        on(land(), |s| {
            let count = |s: &mut Server, n: usize| {
                // One column over and over: it is made only once.
                s.levels[0].world.load_columns_for_command(&vec![IVec2::ZERO; n]);
                s.spent = 0;
            };
            count(s, 127);
            s.force_chunks(0, [(100, 100)]);
            assert_eq!(columns(s), 2, "its own column, and none round it");
            count(s, 384);
            assert_eq!(s.force_chunks(0, [(200, 100), (400, 100)]).len(), 2, "marked all the same");
            assert_eq!((columns(s), s.spent), (2, 0));
            let [there, other] = [200, 400].map(|x| IVec3::new(x * 16, 200, 100 * 16));
            assert_eq!(s.reach(0, there, there, Land::Kept), Ok(()));
            assert_eq!(columns(s), 3);
            count(s, 600);
            assert_eq!(s.reach(0, other, other, Land::Kept), Err(TOO_MUCH.into()));
            assert_eq!(s.reach(0, AT, AT, Land::Between), Ok(()), "what is there costs nothing");
            s.levels[0].world.renew_at_once();
            assert_eq!(s.reach(0, other, other, Land::Kept), Ok(()));
            assert_eq!(columns(s), 4);
        });
    }

    /// A mod that uses up its fuel is stopped. Its commands load land only
    /// while that leaves it as much again, and say "not loaded" otherwise:
    /// the land streams in and the mod can ask again.
    #[test]
    fn a_mods_command_keeps_half_its_fuel() {
        let price = LOAD * COMMAND_WORK_FUEL;
        on(land(), |s| {
            let source = s.mod_source(None, AT);
            let ran = s.run_for_mod(&source, "forceload add 0 0 255 255", 3 * price);
            assert_eq!((ran.errors, ran.result), (Vec::new(), 256));
            assert!(ran.left > price, "{}", ran.left);
            assert_eq!(columns(s), 1);
            let line = "setblock 40 200 8 stone";
            let ran = s.run_for_mod(&source, line, 2 * price);
            assert_eq!(ran.errors, [NOT_LOADED]);
            assert!(ran.left > price, "{}", ran.left);
            let ran = s.run_for_mod(&source, line, 3 * price);
            assert_eq!(ran.errors, Vec::<String>::new());
            assert!((price..=2 * price).contains(&ran.left), "{}", ran.left);
            assert_eq!(columns(s), 2);
        });
    }

    #[test]
    fn a_guests_own_copy_of_the_world_is_not_loaded_for_a_command() {
        on(World::new_remote(Arc::new(Generator::new(1)), 4), |s| {
            s.levels[0].world.force_chunks([(0, 0)]);
            assert_eq!(s.reach(0, AT, AT, Land::Kept), Err(NOT_LOADED.into()));
            assert_eq!(columns(s), 0);
        });
    }
}
