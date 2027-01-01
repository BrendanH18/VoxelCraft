//! v1.16 Track 0: what tickets keep loaded is there when a world opens.
//!
//! `MinecraftServer.prepareLevels` gives the levels their saved tickets back
//! (`/forceload`'s and portals') and waits until the chunks these hold are
//! in: before the first tick, the first line of a server's console and the
//! mods' first event.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::Game;

/// How many storage columns to load between two looks at the clock.
const BATCH: usize = 64;

/// How long the window may stand still for it. The rest streams in.
pub(super) const WINDOW_WAIT: Duration = Duration::from_secs(5);

/// `LoggingLevelLoadListener`: how often the log says how far it is.
const PROGRESS: Duration = Duration::from_millis(500);

impl Game {
    /// Loads what the tickets of every open level hold. `more` hears how
    /// many storage columns are in, out of how many, before each batch and
    /// at the end, and says whether to go on.
    pub(super) fn load_kept_land(&mut self, mut more: impl FnMut(usize, usize) -> bool) {
        let here = (&mut self.world, &mut self.mobs.entities);
        let others = self.levels.iter_mut().map(|l| (&mut l.world, &mut l.entities));
        let levels: Vec<_> = std::iter::once(here)
            .chain(others)
            .map(|(world, entities)| {
                let columns = world.kept_columns_missing();
                (world, entities, columns)
            })
            .collect();
        let total = levels.iter().map(|(.., columns)| columns.len()).sum();
        let mut done = 0;
        for (world, entities, columns) in levels {
            for batch in columns.chunks(BATCH) {
                if !more(done, total) {
                    return;
                }
                world.load_columns_now(batch);
                // Before the next look at the clock: whoever lives on land
                // that is in is there when the wait ends.
                entities.load_command_entities(world);
                done += batch.len();
            }
        }
        more(done, total);
    }

    /// `activateAllDeactivatedTickets`: the levels' saved tickets hold land
    /// from now on, not from their first tick.
    fn activate_saved_tickets(&mut self) {
        self.tickets.set_forced(&self.world.forced);
        self.world.set_tickets(&self.tickets);
        for level in &mut self.levels {
            level.tickets.set_forced(&level.world.forced);
            level.world.set_tickets(&level.tickets);
        }
    }

    /// A world opened in the window, which waits at most about `wait`
    /// ([`WINDOW_WAIT`]).
    pub(super) fn open_kept_land(&mut self, wait: Duration) {
        self.activate_saved_tickets();
        let started = Instant::now();
        self.load_kept_land(|_, _| started.elapsed() < wait);
    }

    /// A dedicated server's, with the lines `LoggingLevelLoadListener` logs.
    /// A new world's time counts from `started`, when it chose its spawn. A
    /// signal to stop ends the wait.
    pub(super) fn prepare_levels(&mut self, started: Option<Instant>) {
        self.activate_saved_tickets();
        let started = started.unwrap_or_else(Instant::now);
        let levels = std::iter::once(&self.world).chain(self.levels.iter().map(|l| &l.world));
        let chunks: usize = levels.map(|world| world.kept_chunks_missing()).sum();
        log::info!("Loading {chunks} persistent chunks...");
        let mut next = Instant::now();
        self.load_kept_land(|done, total| {
            if total > 0 && Instant::now() >= next {
                next += PROGRESS;
                // `LevelLoadProgressTracker`: what came before counts as ten.
                let ready = chunks * done / total;
                log::info!("Preparing spawn area: {}%", 100 * (10 + ready) / (10 + chunks));
            }
            !super::server::SIGNALLED.load(Ordering::SeqCst)
        });
        log::info!("Time elapsed: {} ms", started.elapsed().as_millis());
    }
}
