//! v1.5 Track 4: command blocks and command block minecarts running their
//! commands, on a [`Server`] (Java 26.3's `CommandBlock.tick` and
//! `executeChain`, `BaseCommandBlock.performCommand` and
//! `MinecartCommandBlock.activateMinecart`).
//!
//! The world notes which blocks' scheduled ticks fired
//! ([`World::take_command_block_ticks`](crate::world::World::take_command_block_ticks))
//! and the entities which carts an activator rail set off; this pass runs
//! them once the world's tick is done, so a command can reach every level
//! and every player as one typed in chat does.

use glam::{DVec3, IVec3};

use super::parse::{self, Cmd};
use super::reader::{Reader, error_lines};
use super::{SERVER_CALLER, Server, Source, Target};
use crate::agent::PermissionLevel;
use crate::entity::targets::Key;
use crate::world::command_block::{self as cb, Base, Kind};

/// `BaseCommandBlock`'s easter egg: the command `Searge` (any case).
const SEARGE: &str = "Searge";
const SEARGE_OUTPUT: &str = "#itzlipofutzli";

/// What one command run left: Java's success callback count, the feedback
/// lines and the errors.
struct Ran {
    successes: i32,
    feedback: Vec<String>,
    errors: Vec<String>,
    /// v1.12 Track 6: the lines Java broadcasts to the operators.
    told: Vec<crate::text::Text>,
}

/// `[HH:mm:ss] `, the stamp `LastOutput` starts with. `clock` is the local
/// time in seconds since the Unix epoch.
pub fn stamp(clock: i64) -> String {
    let s = clock.rem_euclid(86_400);
    format!("[{:02}:{:02}:{:02}] ", s / 3600, s / 60 % 60, s % 60)
}

impl Server<'_> {
    /// Runs the command blocks whose scheduled tick fired and the command
    /// block minecarts an activator rail set off, in every level. `clock`
    /// is the local time (seconds since the epoch, shifted into the
    /// computer's time zone) for `LastOutput`'s stamp.
    pub fn run_command_blocks(&mut self, clock: i64) {
        for l in 0..self.levels.len() {
            self.run_structure_edges(l);
            let fired = self.levels[l].world.take_command_block_ticks();
            for p in fired {
                self.tick_command_block(l, p, clock);
            }
            for i in self.levels[l].entities.take_command_carts() {
                self.activate_command_cart(l, i, clock);
            }
        }
        self.finish();
    }

    /// `CommandBlock.tick`.
    fn tick_command_block(&mut self, l: usize, p: IVec3, clock: i64) {
        let world = &mut *self.levels[l].world;
        let Some(s) = world.get_block(p).and_then(cb::decode) else { return };
        let Some(e) = world.command_block(p) else { return };
        let command_set = !e.base.command.is_empty();
        let was_met = e.condition_met;
        match s.kind {
            Kind::Repeating => {
                world.command_block_mark_condition_met(p);
                if was_met {
                    self.execute_block(l, p, s.facing, command_set, clock);
                } else if s.conditional {
                    self.set_block_successes(l, p, 0);
                }
                self.levels[l].world.command_block_reschedule(p);
            }
            Kind::Impulse => {
                if was_met {
                    self.execute_block(l, p, s.facing, command_set, clock);
                } else if s.conditional {
                    self.set_block_successes(l, p, 0);
                }
            }
            Kind::Chain => {}
        }
        self.levels[l].world.command_block_output_changed(p);
    }

    /// `CommandBlock.execute`: the command, then the chain in front.
    fn execute_block(&mut self, l: usize, p: IVec3, facing: u8, command_set: bool, clock: i64) {
        if command_set {
            self.perform_block(l, p, clock);
        } else {
            self.set_block_successes(l, p, 0);
        }
        self.execute_chain(l, p, facing, clock);
    }

    /// `CommandBlock.executeChain`: each chain command block in front, in
    /// turn, following each one's facing, for at most
    /// `max_command_sequence_length` blocks.
    fn execute_chain(&mut self, l: usize, from: IVec3, facing: u8, clock: i64) {
        let mut most = self.rules.int("max_command_sequence_length");
        let (mut p, mut d) = (from, cb::DIRECTIONS[usize::from(facing) % 6]);
        while most > 0 {
            most -= 1;
            p += d;
            let world = &mut *self.levels[l].world;
            let Some(s) = world.get_block(p).and_then(cb::decode).filter(|s| s.kind == Kind::Chain) else { break };
            let Some(e) = world.command_block(p) else { break };
            if e.powered || e.auto {
                if world.command_block_mark_condition_met(p) {
                    if !self.perform_block(l, p, clock) {
                        break;
                    }
                    self.levels[l].world.command_block_output_changed(p);
                } else if s.conditional {
                    self.set_block_successes(l, p, 0);
                }
            }
            d = s.front();
        }
    }

    fn set_block_successes(&mut self, l: usize, p: IVec3, n: i32) {
        if let Some(e) = self.levels[l].world.command_block_mut(p) {
            e.base.success_count = n;
        }
    }

    /// `performCommand` for the block at `p`: at its centre, facing its
    /// way, as `@` (or its name), at permission level 2.
    fn perform_block(&mut self, l: usize, p: IVec3, clock: i64) -> bool {
        let world = &*self.levels[l].world;
        let (Some(s), Some(e)) = (world.get_block(p).and_then(cb::decode), world.command_block(p)) else {
            return false;
        };
        let mut base = e.base.clone();
        let serial = e.serial;
        let source = Source {
            entity: None,
            pos: p.as_dvec3() + DVec3::splat(0.5),
            rotation: [cb::y_rot(s.facing), 0.0],
            eyes: false,
            dimension: self.levels[l].dimension,
            caller: SERVER_CALLER,
            level: PermissionLevel::Gamemasters,
        };
        let now = world.command_game_time();
        let name = base.name().to_string();
        let timed = !base.command.eq_ignore_ascii_case(SEARGE);
        let ran = self.perform(&mut base, &source, &name, now, clock);
        // Only the run's bookkeeping goes back: a command that changed this
        // block's own `Command` or settings (`/data`) keeps its change, as
        // Java's shared `BaseCommandBlock` does. v1.6 Track 5: and only to
        // this block entity: one that replaced it during the run (`/clone`
        // or `/setblock` over itself) is another object, which Java's
        // `performCommand` never touches.
        if let Some(e) = self.levels[l].world.command_block_mut(p)
            && e.serial.is(serial)
        {
            record_run(&mut e.base, base, (ran && timed).then_some(now));
        }
        ran
    }

    /// `MinecartCommandBlock.activateMinecart`, once its four-tick wait is
    /// over: the command at the cart, as the cart.
    fn activate_command_cart(&mut self, l: usize, i: usize, clock: i64) {
        let key = Key::Cart(i);
        if self.removed.contains(&(l, key)) {
            return;
        }
        let Some(cart) = self.levels[l].entities.minecarts.get(i) else { return };
        let mut base = cart.command_block.clone();
        let target = Target::Entity(l, key);
        let at = self.placement(target);
        let source = Source {
            entity: Some(target),
            pos: at.pos,
            rotation: at.rotation,
            eyes: false,
            dimension: self.levels[l].dimension,
            caller: SERVER_CALLER,
            level: PermissionLevel::Gamemasters,
        };
        let now = self.levels[l].world.command_game_time();
        let name = self.name(target);
        let timed = !base.command.eq_ignore_ascii_case(SEARGE);
        let ran = self.perform(&mut base, &source, &name, now, clock);
        if let Some(cart) = self.levels[l].entities.minecarts.get_mut(i) {
            record_run(&mut cart.command_block, base, (ran && timed).then_some(now));
        }
    }

    /// `BaseCommandBlock.performCommand`. `false` when it already ran at
    /// this game time (which ends a chain).
    fn perform(&mut self, base: &mut Base, source: &Source, name: &str, now: i64, clock: i64) -> bool {
        if now == base.last_execution {
            return false;
        }
        if base.command.eq_ignore_ascii_case(SEARGE) {
            base.last_output = Some(SEARGE_OUTPUT.into());
            base.success_count = 1;
            return true;
        }
        base.success_count = 0;
        // Commands go to the players; with none (a test's bare level) there
        // is nobody to run them for. v1.11: a dedicated server with nobody
        // online still runs them (`BaseCommandBlock.performCommand` has no
        // player check).
        let runs = !self.players.is_empty() || self.no_host;
        if self.rules.bool("command_blocks_work") && !base.command.is_empty() && runs {
            base.last_output = None;
            let ran = self.command(source, name, &base.command);
            base.success_count = ran.successes;
            // `CloseableCommandBlockSource` exists only with Track Output.
            if base.track_output {
                let tells = self.tells();
                let last = ran.errors.last().or(ran.feedback.last().filter(|_| tells));
                if let Some(line) = last {
                    base.last_output = Some(format!("{}{line}", stamp(clock)));
                }
                // `shouldInformAdmins` and `broadcastToAdmins`. v1.12 Track 6:
                // only the lines Java broadcasts, to every operator while
                // `send_command_feedback` is on and to the log while
                // `log_admin_commands` is.
                if self.rules.bool("command_block_output") {
                    for line in &ran.told {
                        self.inform_admins(None, &crate::text::Text::plain(name), line, true);
                    }
                }
            }
        }
        base.last_execution = if base.update_last_execution { now } else { -1 };
        true
    }

    /// A sign uses the same permission-checked dispatcher as a command
    /// block. CommandSource.NULL discards success, error and admin output.
    pub(super) fn sign_command(&mut self, source: &Source, name: &str, input: &str) {
        let start = self.outputs.len();
        self.command(source, name, input);
        self.finish();
        for output in &mut self.outputs[start..] {
            if let super::Output::World(id, line) = output {
                *output = super::Output::SilentWorld(*id, line.clone());
            }
        }
    }

    /// `Commands.performPrefixedCommand` for a command block's line.
    fn command(&mut self, source: &Source, name: &str, input: &str) -> Ran {
        let line = input.strip_prefix('/').unwrap_or(input);
        let refused = || Ran {
            successes: 0,
            feedback: Vec::new(),
            errors: crate::agent::unknown_command(line).into(),
            told: Vec::new(),
        };
        if !source.level.allows(line) {
            return refused();
        }
        let names: Vec<String> = self.players.iter().map(|p| p.name.clone()).collect();
        let cmd = match parse::parse(&mut Reader::new(line, &names)) {
            Ok(c) if c.allowed(source.level) => c,
            Ok(_) => return refused(),
            Err(e) => {
                return Ran { successes: 0, feedback: Vec::new(), errors: error_lines(line, &e), told: Vec::new() };
            }
        };
        self.spent = 0;
        self.successes = 0;
        let before = self.source_name.replace(name.to_string());
        // v1.6 Track 2: through the function queue, so `/function` runs.
        let result = self.run_in_context(source, &cmd);
        self.source_name = before;
        // The success callback runs once for each `/execute` branch that
        // ends well, else once for the command.
        let successes = match (&cmd, &result) {
            (Cmd::Execute(..) | Cmd::Function(..), _) => self.successes,
            (_, Ok(_)) => 1,
            (_, Err(_)) => 0,
        };
        let mut errors = std::mem::take(&mut self.failures);
        errors.extend(result.err());
        let feedback = std::mem::take(&mut self.feedback);
        let told = std::mem::take(&mut self.said)
            .into_iter()
            .zip(&feedback)
            .filter(|((broadcast, _), _)| *broadcast)
            .map(|((_, styled), line)| styled.unwrap_or_else(|| crate::text::Text::from(line.as_str())))
            .collect();
        Ran { successes, feedback, errors, told }
    }
}

/// What `performCommand` writes on its `BaseCommandBlock`: the success
/// count, the last output and, for a run that completed at game time
/// `ran_at`, the last execution time by the block's live
/// `UpdateLastExecution` (which the command itself may have changed).
fn record_run(dst: &mut Base, ran: Base, ran_at: Option<i64>) {
    dst.success_count = ran.success_count;
    dst.last_output = ran.last_output;
    if let Some(now) = ran_at {
        dst.last_execution = if dst.update_last_execution { now } else { -1 };
    }
}

#[cfg(test)]
mod tests {
    use super::stamp;

    #[test]
    fn the_stamp_is_the_time_of_day() {
        assert_eq!(stamp(0), "[00:00:00] ");
        assert_eq!(stamp(86_400 * 3 + 13 * 3600 + 5 * 60 + 9), "[13:05:09] ");
        assert_eq!(stamp(-1), "[23:59:59] ");
    }
}
