//! v1.16 Track 0: land that is kept loaded is there when it is asked for.
//!
//! Java's `ServerLevel.setChunkForced` gives a chunk its ticket and, when
//! that is new, loads the chunk before `/forceload` returns. From then on
//! the ticket answers for the chunk (`ServerChunkCache.hasChunk`), and the
//! server thread waits for the land when something reads it before it is in
//! (`getChunk`, `managedBlock`). Here streaming loads what tickets hold a
//! little at a time, and only while the game runs. These functions load it
//! at once.

use std::time::Duration;

use glam::{IVec2, IVec3};
use rustc_hash::FxHashSet;

use super::chunk::{CHUNK_SIZE_I, chunk_of};
use super::tickets::{ENTITY_TICKING, FULL, MAX_TICKETS};
use super::{World, column_of};
use crate::workers::JobResult;

/// How far from a marked chunk its ticket keeps land loaded.
const FORCED_REACH: i32 = FULL - ENTITY_TICKING;

/// What commands may load at once in a level between two of its streaming
/// steps, in storage columns. A function's every line has a budget of its own,
/// and a guest's every message, so without this a few hundred of them would
/// stop the game for minutes. `/forceload` then only marks, and its land
/// streams in; reading marked land goes on for longer before it is refused.
const AT_ONCE_MARKS: usize = 512;
const AT_ONCE: usize = 1024;

/// How many of them may be land that only lies round the marks.
const AT_ONCE_AROUND: usize = 128;

/// What the smallest load counts as. Land by itself costs the generator far
/// more than land beside other land, and the workers can't share it: on Boat
/// a lone column took 90 ms, and 64 together 3 ms each.
const AT_ONCE_LEAST: usize = 8;

/// `TicketType.UNKNOWN`'s timeout.
const BRIEF_TICKS: i32 = 1;

/// How long the workers may take over the next column. Only one that died
/// takes longer, and then this thread makes what is missing.
const WORKER_PATIENCE: Duration = Duration::from_secs(10);

/// The storage columns of the chunks at most `reach` from chunk `c`.
fn columns_around(c: IVec2, reach: i32) -> impl Iterator<Item = IVec2> {
    let (lo, hi): (IVec2, IVec2) = ((c - reach) >> 1i32, (c + reach) >> 1i32);
    (lo.x..=hi.x).flat_map(move |x| (lo.y..=hi.y).map(move |z| IVec2::new(x, z)))
}

impl World {
    /// `TicketStorage.updateChunkForced` for each of `chunks`: marks it and
    /// gives it its ticket, so that nothing unloads its land before the
    /// level's next tick counts its tickets ([`World::set_tickets`]).
    /// Returns those that weren't marked yet.
    pub fn force_chunks(&mut self, chunks: impl IntoIterator<Item = (i32, i32)>) -> Vec<(i32, i32)> {
        let new: Vec<(i32, i32)> = chunks.into_iter().filter(|&c| self.forced.insert(c)).collect();
        if new.is_empty() {
            return new;
        }
        // As many as `Tickets::set_forced` gives one, and the same ones. A
        // function can add and remove marks all tick long, and only the next
        // tick lets the tickets of removed ones go.
        let room = (2 * MAX_TICKETS).saturating_sub(self.ticket_loads.len());
        if room == 0 {
            return new;
        }
        let beyond = self.forced.iter().nth(MAX_TICKETS).copied();
        let holds = new.iter().filter(|&&c| beyond.is_none_or(|b| c < b)).take(room);
        self.add_ticket_loads(holds.map(|&(x, z)| (IVec2::new(x, z), ENTITY_TICKING)));
        new
    }

    /// Loading tickets that last until the level's next tick counts its own
    /// again ([`World::set_tickets`]).
    fn add_ticket_loads(&mut self, more: impl Iterator<Item = (IVec2, i32)>) {
        let mut loads = self.ticket_loads.clone();
        loads.extend(more);
        // Two sorted runs, mostly: what the stable sort is quick at.
        loads.sort_by_key(|&(c, level)| (c.x, c.y, level));
        loads.dedup();
        self.set_ticket_loads(loads);
    }

    /// Holds those of `columns` that nothing else keeps loaded, as Java does
    /// what something only reads: with a ticket that outlives one of the
    /// level's ticks (`TicketType.UNKNOWN`, whose timeout is 1) and is new
    /// again with each read. A command that runs every tick finds its land
    /// still there and doesn't have it made again.
    fn hold_briefly(&mut self, columns: impl Iterator<Item = IVec2>) {
        let mut new = Vec::new();
        for c in columns {
            if let Some(ticks) = self.brief_holds.get_mut(&c) {
                *ticks = BRIEF_TICKS;
            } else if !self.in_keep_range(IVec3::new(c.x, 0, c.y)) {
                self.brief_holds.insert(c, BRIEF_TICKS);
                new.push((c * 2, FULL));
            }
        }
        if !new.is_empty() {
            self.add_ticket_loads(new.into_iter());
        }
    }

    /// [`World::hold_briefly`] for the box between the blocks `min` and `max`.
    pub(crate) fn hold_box_briefly(&mut self, min: IVec3, max: IVec3) {
        if !self.remote {
            let (lo, hi) = (column_of(chunk_of(min)), column_of(chunk_of(max)));
            self.hold_briefly((lo.y..=hi.y).flat_map(|z| (lo.x..=hi.x).map(move |x| IVec2::new(x, z))));
        }
    }

    /// Starts the brief holds in the box between the blocks `min` and `max`
    /// anew, for a read that needs its land held already. Makes no new ones.
    pub(crate) fn renew_brief_holds(&mut self, min: IVec3, max: IVec3) {
        let (lo, hi) = (column_of(chunk_of(min)), column_of(chunk_of(max)));
        for (c, ticks) in &mut self.brief_holds {
            if c.cmpge(lo).all() && c.cmple(hi).all() {
                *ticks = BRIEF_TICKS;
            }
        }
    }

    /// `purgeStaleTickets` for the brief holds, once a tick of the level:
    /// those that last join its own `loads`.
    pub(super) fn with_brief_holds(&mut self, mut loads: Vec<(IVec2, i32)>) -> Vec<(IVec2, i32)> {
        if self.brief_holds.is_empty() {
            return loads;
        }
        self.brief_holds.retain(|_, ticks| {
            *ticks -= 1;
            *ticks >= 0
        });
        loads.extend(self.brief_holds.keys().map(|&c| (c * 2, FULL)));
        loads.sort_unstable_by_key(|&(c, level)| (c.x, c.y, level));
        loads.dedup();
        loads
    }

    /// How many storage columns commands may still load at once: all in all,
    /// of marks, and round marks.
    pub(crate) fn at_once_left(&self) -> [usize; 3] {
        [AT_ONCE, AT_ONCE_MARKS, AT_ONCE_AROUND].map(|most| most.saturating_sub(self.at_once))
    }

    /// [`World::load_columns_now`] for a command, which
    /// [`World::at_once_left`] bounds.
    pub(crate) fn load_columns_for_command(&mut self, columns: &[IVec2]) {
        self.at_once += columns.len().max(AT_ONCE_LEAST);
        self.load_columns_now(columns);
    }

    /// Lets commands load land at once again: a streaming step has passed,
    /// or one of a paused server, which streams nothing.
    pub fn renew_at_once(&mut self) {
        self.at_once = 0;
    }

    /// The storage columns the level's loading tickets reach, some of them
    /// more than once.
    pub(super) fn ticket_columns(&self) -> impl Iterator<Item = IVec2> + '_ {
        let loads = self.ticket_loads.iter().filter(|&&(_, level)| level <= FULL);
        loads.flat_map(|&(c, level)| columns_around(c, FULL - level))
    }

    /// `ServerChunkCache.hasChunk`: whether a ticket keeps storage column
    /// `c` loaded, whether it is in yet or not.
    pub(crate) fn keeps_loaded(&self, c: IVec2) -> bool {
        let marks = |c: i32| c * 2 - FORCED_REACH..=c * 2 + 1 + FORCED_REACH;
        self.ticket_loaded(IVec3::new(c.x, 0, c.y))
            // A level counts only so many tickets, but each mark holds its
            // land all the same.
            || marks(c.x).any(|x| marks(c.y).any(|z| self.forced.contains(&(x, z))))
    }

    /// The storage columns of the box between the blocks `min` and `max`
    /// that aren't in at its heights.
    pub(crate) fn missing_columns(&self, min: IVec3, max: IVec3) -> impl Iterator<Item = IVec2> + '_ {
        let chunk = |p: IVec3| chunk_of(p.with_y(p.y.clamp(self.min_y(), self.max_y() - 1)));
        let (lo, hi) = (chunk(min), chunk(max));
        (lo.z..=hi.z)
            .flat_map(move |z| (lo.x..=hi.x).map(move |x| IVec2::new(x, z)))
            .filter(move |c| (lo.y..=hi.y).any(|y| !self.chunks.contains_key(&IVec3::new(c.x, y, c.y))))
    }

    /// The storage columns that aren't in yet of the marked `chunks`; with
    /// `around`, of all the land their marks hold. Those no ticket keeps
    /// loaded, as of marks past the most tickets, are left out.
    pub(crate) fn marked_columns_missing(&self, chunks: &[(i32, i32)], around: bool) -> Vec<IVec2> {
        let reach = if around { FORCED_REACH } else { 0 };
        let mut columns: Vec<IVec2> =
            chunks.iter().flat_map(|&(x, z)| columns_around(IVec2::new(x, z), reach)).collect();
        columns.sort_unstable_by_key(|c| (c.x, c.y));
        columns.dedup();
        columns.retain(|&c| !self.column_whole(c) && self.ticket_loaded(IVec3::new(c.x, 0, c.y)));
        columns
    }

    fn column_whole(&self, c: IVec2) -> bool {
        self.columns.get(&c).is_some_and(|column| column.loaded == self.column_chunks())
    }

    /// Loads storage columns before it returns: what their records hold,
    /// else what the generator makes. Land that nothing keeps loaded goes
    /// again with the level's second tick from now, as Java's goes with its
    /// one-tick ticket ([`World::hold_briefly`]). A LAN replica loads nothing: its host
    /// sends its land.
    pub fn load_columns_now(&mut self, columns: &[IVec2]) {
        if self.remote {
            return;
        }
        self.hold_briefly(columns.iter().copied());
        // One column isn't worth a wait behind all the workers have to do.
        if columns.len() > 1 {
            self.load_columns_shared(columns);
        }
        for &c in columns {
            if !self.column_whole(c) {
                self.load_column_now(IVec3::new(c.x, 0, c.y) * CHUNK_SIZE_I);
            }
        }
    }

    /// [`World::load_columns_now`] on the workers. What else they finish
    /// meanwhile waits for the next [`World::stream`], so a command sees
    /// nothing else change.
    fn load_columns_shared(&mut self, columns: &[IVec2]) {
        let mut wanted = FxHashSet::default();
        for &c in columns {
            if !self.column_whole(c) {
                let rows = self.generator.dimension.chunk_rows();
                self.request_chunks(rows.map(|y| IVec3::new(c.x, y, c.y)));
                wanted.insert(c);
            }
        }
        wanted.retain(|&c| !self.column_whole(c));
        let mut waiting = std::mem::take(&mut self.set_aside).into_iter();
        while !wanted.is_empty() {
            let next = waiting.next().or_else(|| self.workers.next_within(WORKER_PATIENCE));
            match next {
                Some(JobResult::Column(chunks, light))
                    if chunks.first().is_some_and(|chunk| wanted.contains(&column_of(chunk.pos))) =>
                {
                    let c = column_of(chunks[0].pos);
                    self.install_column(chunks, light);
                    if self.column_whole(c) {
                        wanted.remove(&c);
                    }
                }
                Some(other) => self.set_aside.push(other),
                None => break,
            }
        }
        self.set_aside.extend(waiting);
    }

    /// The storage columns the level's tickets hold that aren't in yet.
    pub fn kept_columns_missing(&self) -> Vec<IVec2> {
        let mut seen = FxHashSet::default();
        self.ticket_columns().filter(|&c| seen.insert(c) && !self.column_whole(c)).collect()
    }

    /// How many of Java's 16-block chunks they are.
    pub fn kept_chunks_missing(&self) -> usize {
        let mut chunks = FxHashSet::default();
        for &(c, level) in &self.ticket_loads {
            let reach = FULL - level;
            for x in -reach..=reach {
                chunks.extend((-reach..=reach).map(|z| c + IVec2::new(x, z)));
            }
        }
        chunks.retain(|&c| !self.column_whole(c >> 1i32));
        chunks.len()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Instant;

    use glam::DVec3;

    use super::*;
    use crate::world::chunk::ChunkData;
    use crate::world::terrain::Generator;
    use crate::world::tickets::Tickets;

    fn level() -> World {
        let mut world = World::new_headless(Arc::new(Generator::new(1)), Default::default(), 2);
        world.set_background(true);
        world
    }

    /// What the level's next tick counts.
    fn tickets(world: &World) -> Tickets {
        let mut tickets = Tickets::default();
        tickets.set_forced(&world.forced);
        tickets
    }

    fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(120);
        while !done() {
            assert!(Instant::now() < deadline, "{what}");
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Streaming, the workers together and this thread alone bring the same
    /// blocks, surface and light.
    #[test]
    fn land_loaded_at_once_is_the_land_streaming_brings() {
        let marks = [(40, 40), (45, 41)];
        let [mut streamed, mut together, mut alone] = [level(), level(), level()];
        for world in [&mut streamed, &mut together, &mut alone] {
            assert_eq!(world.force_chunks(marks), marks);
            assert!(world.force_chunks(marks).is_empty(), "marked already");
            assert_eq!(world.ticket_loads, tickets(world).loading());
            // Chunks 38 to 47 and 38 to 43: five columns by three.
            assert_eq!((world.kept_columns_missing().len(), world.kept_chunks_missing()), (15, 50));
        }
        wait_until("kept land streams in", || {
            streamed.update_background();
            streamed.kept_columns_missing().is_empty()
        });
        together.load_columns_now(&together.kept_columns_missing());
        for column in alone.kept_columns_missing() {
            alone.load_columns_now(&[column]);
        }
        for world in [&mut streamed, &mut together, &mut alone] {
            assert_eq!((world.kept_columns_missing().len(), world.kept_chunks_missing()), (0, 0));
            world.update_block_light();
        }
        assert_eq!(streamed.chunks.len(), 15 * streamed.column_chunks() as usize);
        for (how, world) in [("together", &together), ("alone", &alone)] {
            assert_eq!(world.chunks.len(), streamed.chunks.len(), "{how}");
            let mut lit = 0;
            for (&pos, slot) in &streamed.chunks {
                let differ = ChunkData::diff(&slot.data, &world.chunks[&pos].data, 8);
                assert_eq!(differ, Some(Vec::new()), "{how}: the blocks of {pos}");
                for i in (0..CHUNK_SIZE_I).step_by(3) {
                    for (x, z) in [(0, i), (31, i), (i, 0), (i, 31), (i, 31 - i)] {
                        let p = pos * CHUNK_SIZE_I + IVec3::new(x, i, z);
                        let light = |w: &World| (w.block_light(p), w.sky_light(p));
                        assert_eq!(light(world), light(&streamed), "{how}: the light at {p}");
                        lit += usize::from(light(world).1.is_some_and(|sky| (1..15).contains(&sky)));
                        assert_eq!(world.surface_height(p.x, p.z), streamed.surface_height(p.x, p.z));
                    }
                }
            }
            assert!(lit > 0, "the samples include partly lit cells");
        }
    }

    /// Land that was marked and loaded before the level's first tick stays
    /// through it. What was only loaded goes with the tick after it.
    #[test]
    fn a_levels_ticks_keep_marked_land_and_drop_the_rest() {
        let mut world = level();
        world.update_background();
        world.force_chunks([(0, 0)]);
        world.load_columns_now(&[IVec2::ZERO]);
        world.update_background();
        world.set_tickets(&tickets(&world));
        assert!(world.center.is_some(), "the same tickets: nothing to plan again");
        let others = [(9, 9), (-30, 9), (-31, 9), (50, 50)].map(|(x, z)| IVec2::new(x, z));
        world.load_columns_now(&others[..3]);
        world.load_columns_now(&others[3..]);
        // `TicketType.UNKNOWN` goes with the second purge.
        for stays in [true, true, false] {
            world.update_background();
            for c in others {
                assert_eq!(world.column_loaded(c.x * CHUNK_SIZE_I, c.y * CHUNK_SIZE_I), stays, "{c}");
            }
            world.set_tickets(&tickets(&world));
        }
        assert!(world.column_loaded(0, 0));
        world.forced.clear();
        world.set_tickets(&tickets(&world));
        world.update_background();
        assert!(!world.column_loaded(0, 0));
    }

    /// `TicketStorage.addTicket` starts the one-tick ticket of land that is
    /// read again anew, so what a command reads each tick is made once.
    #[test]
    fn land_read_every_tick_stays_and_is_made_once() {
        let mut world = level();
        let cell = IVec3::new(9 * CHUNK_SIZE_I, 100, 0);
        world.load_columns_now(&[IVec2::new(9, 0)]);
        let made = world.spawn_columns_revision();
        for _ in 0..5 {
            // In the order of a level nobody is in, which streams last.
            world.set_tickets(&tickets(&world));
            world.update_background();
            assert!(world.column_loaded(cell.x, cell.z));
            world.hold_box_briefly(cell, cell);
        }
        // A read of land that must be held already does the same.
        for _ in 0..5 {
            world.set_tickets(&tickets(&world));
            world.update_background();
            assert!(world.column_loaded(cell.x, cell.z));
            world.renew_brief_holds(cell, cell);
        }
        assert_eq!((world.spawn_columns_revision(), world.ticket_loads.len()), (made, 1));
        for stays in [true, false] {
            world.set_tickets(&tickets(&world));
            world.update_background();
            assert_eq!(world.column_loaded(cell.x, cell.z), stays);
        }
        world.renew_brief_holds(cell, cell);
        assert!(world.brief_holds.is_empty() && world.ticket_loads.is_empty());
    }

    /// A function that marks land and unmarks it again, line after line.
    #[test]
    fn marks_that_come_and_go_in_one_tick_dont_pile_up_tickets() {
        let mut world = level();
        for i in 0..100 {
            let marks = (0..256).map(|n| (i * 16 + n % 16, n / 16));
            assert_eq!(world.force_chunks(marks).len(), 256);
            world.forced.clear();
        }
        assert_eq!(world.ticket_loads.len(), 2 * MAX_TICKETS);
        world.force_chunks([(9, 9)]);
        world.set_tickets(&tickets(&world));
        assert_eq!(world.ticket_loads, [(IVec2::new(9, 9), ENTITY_TICKING)]);
    }

    /// A command that waits for its land sees no other land come in, and
    /// the view that was on its way is all there afterwards.
    #[test]
    fn what_finishes_while_a_command_waits_is_streamed_later() {
        let mut world = World::new_headless(Arc::new(Generator::new(1)), Default::default(), 4);
        let eye = DVec3::new(0.5, 80.0, 0.5);
        world.update(eye);
        assert!(!world.gen_in_flight.is_empty());
        world.force_chunks([(100, 100), (104, 100)]);
        let columns = [IVec2::new(50, 50), IVec2::new(52, 50)];
        world.load_columns_now(&columns);
        assert_eq!(world.chunks.len(), 2 * world.column_chunks() as usize);
        assert!(columns.iter().all(|c| world.column_loaded(c.x * 32, c.y * 32)));
        wait_until("the view and the kept land stream in", || {
            world.update(eye);
            world.view_streamed()
        });
        assert!(world.set_aside.is_empty() && world.kept_columns_missing().is_empty());
        assert!((-4..=4).all(|i| world.column_loaded(i * 32, 0) && world.column_loaded(0, i * 32)));
    }

    /// A level counts [`MAX_TICKETS`] tickets. Commands reach the land of
    /// the marks after them too, though it doesn't stay.
    #[test]
    fn land_marked_past_the_most_tickets_is_still_reached() {
        let mut world = level();
        let marks = (0..MAX_TICKETS as i32 + 10).map(|x| (x, 0));
        assert_eq!(world.force_chunks(marks).len(), MAX_TICKETS + 10);
        assert_eq!(world.ticket_loads.len(), MAX_TICKETS);
        assert_eq!(world.ticket_loads, tickets(&world).loading());
        let last = MAX_TICKETS as i32 + 9;
        assert!(!world.ticket_loaded(IVec3::new(last >> 1, 0, 0)));
        // The last ticket, of chunk 4095, reaches column 2048.
        let marks: Vec<(i32, i32)> = world.forced.iter().copied().collect();
        assert_eq!(world.marked_columns_missing(&marks, false).len(), 2049);
        assert!(world.keeps_loaded(IVec2::new(last >> 1, 0)));
        // Chunk 4107 is the last it holds, in the column of 4106 and 4107.
        assert!(world.keeps_loaded(IVec2::new((last + 2) >> 1, 1)));
        assert!(!world.keeps_loaded(IVec2::new((last + 3) >> 1, 0)));
    }

    /// Coordinates no position reaches could overflow, and a ticket wider
    /// than any the game writes would hold up the start.
    #[test]
    fn a_damaged_save_marks_only_land_in_the_world() {
        let mut world = level();
        let marks = "[[3,-4],[2147483647,0],[0,-2147483648],[1875000,0],[-1875000,1874999]]";
        world.load_level_extras(&[("forced_chunks".to_string(), marks.to_string())].into());
        assert_eq!(world.forced, [(3, -4), (-1_875_000, 1_874_999)].into());
        let saved = r#"[{"type":"portal","chunk":[2147483647,0],"level":30,"ticks_left":9},
            {"type":"portal","chunk":[5,6],"level":-100,"ticks_left":9}]"#;
        let tickets = Tickets::load(saved);
        assert_eq!(tickets.loading(), [(IVec2::new(5, 6), 30)]);
    }

    /// A LAN guest's world has its land from the host alone.
    #[test]
    fn a_replica_loads_nothing_itself() {
        let mut world = World::new_remote(Arc::new(Generator::new(0)), 4);
        world.force_chunks([(0, 0), (9, 9)]);
        world.load_columns_now(&[IVec2::ZERO, IVec2::new(4, 4)]);
        assert_eq!((world.loaded_chunks(), world.pending_jobs()), (0, 0));
    }
}
