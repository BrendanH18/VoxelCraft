//! The command queue of one run (Java 26.3 `ExecutionContext`, `Frame`,
//! `CallFunction`, `ContinuationTask`, `FallthroughTask`, `IsolatedCall`,
//! `BuildContexts.Continuation`, and `CommandResultCallback`).
//!
//! A run starts with one command (typed, from a command block) or one
//! function (a tag the game runs, a scheduled event). Commands run as
//! [`Server::execute`] runs them; what Java queues instead of running at
//! once (a function's body, `/execute if function`'s tests and the rest of
//! that `/execute`) goes on this queue, which runs, newest first, until it
//! is empty or `maxCommandChainLength` commands have run. Each entry runs
//! in a frame; `/return` hands its frame's caller the value and drops the
//! entries queued for that frame.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;

use super::super::data::Bound;
use super::super::parse::{Cmd, Step};
use super::super::{Server, Source};
use super::{CommandFunction, FunctionRef, Lines};
use crate::nbt::Compound;

/// `ExecutionContext.MAX_QUEUE_DEPTH`.
const MOST_QUEUED: usize = 10_000_000;

/// What a command left for the `/execute` branch that ran it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::commands) enum Outcome {
    /// It took the branch's callback itself (Java's custom executors:
    /// `/function` and `/return`), or will call it later.
    Handled,
}

/// The sources (with their `execute store` targets) that passed an
/// `/execute if|unless function` test.
pub(in crate::commands) type Passed = Rc<RefCell<Vec<(Source, Vec<Bound>)>>>;

/// `CommandResultCallback`: who hears a command's or function's result.
#[derive(Clone, Debug)]
pub(in crate::commands) enum Callback {
    Empty,
    /// The `execute store` targets of an `/execute` branch, and whether a
    /// success counts toward a command block's success count.
    Store(Rc<Vec<Bound>>, bool),
    /// `FunctionCommand.FULL_CONTEXT_CALLBACKS`: "Function x returned n"
    /// for the source that ran `/function`, then the callback.
    Report(Rc<str>, Box<Callback>),
    /// A frame's `returnValueConsumer`.
    Frame(Rc<Frame>),
    Chain(Box<Callback>, Box<Callback>),
    /// `queueFunctionsNoReturn`'s accumulator.
    Sum(Rc<Cell<Option<i32>>>),
    /// `/execute if|unless function`: the source (with its stores) goes on
    /// when the result passes.
    Filter(Passed, Source, Vec<Bound>, bool),
}

/// Dropped with a list rather than by recursion, like [`Server::fire`]: a
/// frame's callback holds its parent frame, so `return run function`
/// chains nest as deep as the command quota lets them.
impl Drop for Callback {
    fn drop(&mut self) {
        fn children(callback: &mut Callback, out: &mut Vec<Callback>) {
            match callback {
                Callback::Report(_, then) => out.push(std::mem::replace(&mut **then, Callback::Empty)),
                Callback::Chain(a, b) => {
                    out.push(std::mem::replace(&mut **a, Callback::Empty));
                    out.push(std::mem::replace(&mut **b, Callback::Empty));
                }
                // Only the last holder of a frame takes its callback apart.
                Callback::Frame(f) => {
                    if let Some(frame) = Rc::get_mut(f) {
                        out.push(std::mem::replace(&mut frame.callback, Callback::Empty));
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        children(self, &mut out);
        while let Some(mut callback) = out.pop() {
            children(&mut callback, &mut out);
        }
    }
}

/// `Frame`: a depth, the callback its `/return` calls, and the depth from
/// which its discard drops queued entries.
#[derive(Debug)]
pub(in crate::commands) struct Frame {
    pub depth: u32,
    pub callback: Callback,
    pub control: u32,
}

impl Frame {
    fn top() -> Rc<Self> {
        Rc::new(Frame { depth: 0, callback: Callback::Empty, control: 0 })
    }
}

/// `BuildContexts.Continuation` after `/execute if function`.
#[derive(Debug)]
struct Resume {
    list: Passed,
    steps: Vec<Step>,
    run: Option<Cmd>,
    return_to: Option<Callback>,
}

#[derive(Debug)]
enum Task {
    /// `CallFunction`.
    Call {
        lines: Lines,
        source: Source,
        callback: Callback,
        return_parent: bool,
    },
    /// `ContinuationTask` over a function's lines: line `next`, then the rest.
    Lines {
        lines: Lines,
        next: usize,
        source: Source,
    },
    Fallthrough,
    /// `IsolatedCall` of `/execute if function`.
    Isolated {
        calls: Vec<Lines>,
        source: Source,
        callback: Callback,
    },
    /// The end of `queueFunctionsNoReturn` with several functions.
    Sum {
        acc: Rc<Cell<Option<i32>>>,
        callback: Callback,
    },
    Resume(Box<Resume>),
}

#[derive(Debug)]
struct Entry {
    frame: Rc<Frame>,
    /// The entry's source is silent (a function's).
    silent: bool,
    task: Task,
}

/// One run's queue and the state its commands share.
#[derive(Debug, Default)]
pub struct Exec {
    active: bool,
    /// `commandQuota`.
    quota: i64,
    overflow: bool,
    queue: VecDeque<Entry>,
    /// `newTopCommands`: queued by the entry running now, in order.
    fresh: Vec<Entry>,
    frame: Option<Rc<Frame>>,
    /// The command running now has a silent source (inside a function):
    /// it gives no feedback.
    pub(in crate::commands) silent: bool,
    /// The callback of the source about to run a command (its branch's
    /// `execute store` targets), for a custom command to take.
    pub(in crate::commands) pending: Option<Callback>,
    pub(in crate::commands) outcome: Option<Outcome>,
    /// `ChainModifiers.isReturn`, with the source callback `/return run`
    /// took.
    pub(in crate::commands) return_to: Option<Callback>,
    /// `/return run` took the rest of its `/execute`'s sources.
    pub(in crate::commands) halted: bool,
}

impl Exec {
    /// `ExecutionContext.incrementCost`.
    pub(in crate::commands) fn cost(&mut self) {
        self.quota -= 1;
    }

    /// The run stopped: `maxCommandChainLength` commands ran, or the
    /// queue overflowed.
    pub(in crate::commands) fn stopped(&self) -> bool {
        self.active && (self.quota <= 0 || self.overflow)
    }

    pub(in crate::commands) fn take_pending(&mut self) -> Callback {
        self.pending.take().unwrap_or(Callback::Empty)
    }

    pub(in crate::commands) fn frame(&self) -> Rc<Frame> {
        self.frame.clone().unwrap_or_else(Frame::top)
    }
}

/// Whether a command is one of Java's custom executors, which take their
/// source's callback and cost nothing themselves.
pub(in crate::commands) fn custom(cmd: &Cmd) -> bool {
    matches!(cmd, Cmd::Function(f) if f.custom())
}

impl Server<'_> {
    /// `CommandResultCallback.onResult`. Walked with a list rather than by
    /// recursion, so a long `return run function` chain of frames can't
    /// exhaust the stack.
    pub(in crate::commands) fn fire(&mut self, callback: &Callback, success: bool, value: i32) {
        let mut pending = vec![callback];
        while let Some(callback) = pending.pop() {
            match callback {
                Callback::Empty => {}
                Callback::Store(bound, count) => {
                    for b in bound.iter() {
                        self.stored(b, success, value);
                    }
                    if success && *count {
                        self.successes += 1;
                    }
                }
                Callback::Report(id, then) => {
                    // The source that ran `/function` isn't silent, whatever runs now.
                    let line = format!("Function {id} returned {value}");
                    if self.feedback.len() < super::super::MOST_LINES {
                        self.feedback.push(line);
                    }
                    pending.push(then);
                }
                Callback::Frame(f) => pending.push(&f.callback),
                Callback::Chain(a, b) => {
                    pending.push(b);
                    pending.push(a);
                }
                Callback::Sum(acc) => acc.set(Some(acc.get().unwrap_or(0).wrapping_add(value))),
                Callback::Filter(list, source, bound, want) => {
                    if (value != 0) == *want {
                        list.borrow_mut().push((*source, bound.clone()));
                    }
                }
            }
        }
    }

    /// `ExecutionContext.discardAtDepthOrHigher`.
    pub(in crate::commands) fn discard(&mut self, depth: u32) {
        while self.exec.queue.front().is_some_and(|e| e.frame.depth >= depth) {
            self.exec.queue.pop_front();
        }
    }

    /// `frame.returnSuccess|returnFailure` and `frame.discard`.
    pub(in crate::commands) fn frame_return(&mut self, success: bool, value: i32) {
        let frame = self.exec.frame();
        self.fire(&frame.callback, success, value);
        self.discard(frame.control);
    }

    fn queue_in(&mut self, frame: Rc<Frame>, silent: bool, task: Task) {
        if self.exec.fresh.len() + self.exec.queue.len() > MOST_QUEUED {
            self.exec.overflow = true;
            self.exec.fresh.clear();
            self.exec.queue.clear();
        }
        if !self.exec.overflow {
            self.exec.fresh.push(Entry { frame, silent, task });
        }
    }

    /// `ExecutionControl.queueNext`, in the frame running now.
    fn queue_next(&mut self, task: Task) {
        let frame = self.exec.frame();
        let silent = self.exec.silent;
        self.queue_in(frame, silent, task);
    }

    fn push_fresh(&mut self) {
        for e in std::mem::take(&mut self.exec.fresh).into_iter().rev() {
            self.exec.queue.push_front(e);
        }
    }

    fn begin(&mut self) -> bool {
        if self.exec.active {
            return false;
        }
        let limit = self.rules.int("max_command_sequence_length").max(1);
        self.exec = Exec { active: true, quota: i64::from(limit), frame: Some(Frame::top()), ..Default::default() };
        true
    }

    /// `ExecutionContext.runCommandQueue`, then the run is over.
    fn drain(&mut self) {
        self.push_fresh();
        // v1.13 Track 7: or until a mod's fuel for it is gone.
        while !self.exec.stopped() && self.allowance != Some(0) {
            let Some(entry) = self.exec.queue.pop_front() else { break };
            self.run_entry(entry);
            self.push_fresh();
        }
        self.exec = Exec::default();
    }

    /// Clears what one command left behind.
    pub(in crate::commands) fn after_command(&mut self) {
        self.exec.pending = None;
        self.exec.outcome = None;
        self.exec.halted = false;
    }

    /// `Commands.executeCommandInContext` for a command typed or run by a
    /// command block: the command, then all it queued.
    pub(in crate::commands) fn run_in_context(&mut self, source: &Source, cmd: &Cmd) -> Result<i32, String> {
        if !self.begin() {
            return self.execute(source, cmd);
        }
        // The source's own callback: a command block counts its successes.
        self.exec.pending = Some(Callback::Store(Rc::default(), true));
        let result = self.execute(source, cmd);
        self.after_command();
        self.drain();
        result
    }

    /// v1.13 Track 7: [`Self::run_in_context`] for the number `/execute
    /// store result` would store of the command: the last one a branch or a
    /// function of it gave, 0 without any.
    pub(in crate::commands) fn run_for_number(&mut self, source: &Source, cmd: &Cmd) -> Result<i32, String> {
        let number = Rc::new(Cell::new(0));
        let stores = vec![Bound::Mod(number.clone())];
        let first = self.begin();
        let result = match cmd {
            Cmd::Execute(steps, run) => self.chain_with(source, stores, steps, run.as_deref()),
            cmd => self.chain_with(source, stores, &[], Some(cmd)),
        };
        if first {
            self.after_command();
            self.drain();
        }
        result.map(|_| number.get())
    }

    /// `ExecutionContext.queueInitialFunctionCall` and its run.
    pub(in crate::commands) fn run_function_lines(&mut self, lines: Lines, source: &Source) {
        if !self.begin() {
            return;
        }
        self.spent = 0;
        self.exec.silent = true;
        self.queue_next(Task::Call { lines, source: *source, callback: Callback::Empty, return_parent: false });
        self.drain();
    }

    fn run_entry(&mut self, entry: Entry) {
        self.exec.frame = Some(entry.frame.clone());
        self.exec.silent = entry.silent;
        match entry.task {
            Task::Call { lines, source, callback, return_parent } => {
                self.exec.cost();
                let depth = entry.frame.depth + 1;
                let control = if return_parent { entry.frame.control } else { depth };
                let frame = Rc::new(Frame { depth, callback, control });
                if !lines.is_empty() {
                    self.queue_in(frame, true, Task::Lines { lines, next: 0, source });
                }
            }
            Task::Lines { lines, next, source } => {
                // The rest waits behind this line, where a `/return` drops it.
                if next + 1 < lines.len() {
                    let rest = Task::Lines { lines: lines.clone(), next: next + 1, source };
                    self.exec.queue.push_front(Entry { frame: entry.frame.clone(), silent: entry.silent, task: rest });
                }
                self.spent = 0;
                self.exec.pending = None;
                // Errors go nowhere: the source is silent.
                let _ = self.execute(&source, &lines[next]);
                self.after_command();
            }
            Task::Fallthrough => {
                self.fire(&entry.frame.callback, false, 0);
                self.discard(entry.frame.control);
            }
            Task::Isolated { calls, source, callback } => {
                let depth = entry.frame.depth + 1;
                let frame = Rc::new(Frame { depth, callback: callback.clone(), control: depth });
                for lines in calls {
                    let call = Task::Call { lines, source, callback: callback.clone(), return_parent: true };
                    self.queue_in(frame.clone(), true, call);
                }
                self.queue_in(frame, true, Task::Fallthrough);
            }
            Task::Sum { acc, callback } => {
                if let Some(sum) = acc.get() {
                    self.fire(&callback, true, sum);
                }
            }
            Task::Resume(r) => {
                let before = std::mem::replace(&mut self.exec.return_to, r.return_to);
                let (sources, stores): (Vec<Source>, Vec<Vec<Bound>>) = r.list.take().into_iter().unzip();
                self.spent = 0;
                let _ = self.chain_from(sources, stores, true, &r.steps, r.run.as_ref());
                self.after_command();
                self.exec.return_to = before;
            }
        }
    }

    /// `FunctionCommand.queueFunctions`: each function's call queued for
    /// `runner`, its result reported and passed to the source's callback.
    pub(in crate::commands) fn queue_functions(
        &mut self,
        functions: &[Arc<CommandFunction>],
        arguments: Option<&Compound>,
        runner: Source,
    ) -> Result<i32, String> {
        let original = self.exec.take_pending();
        let silent = self.exec.silent;
        let report = |id: &str, cb: Callback| if silent { cb } else { Callback::Report(Rc::from(id), Box::new(cb)) };
        let returning = self.exec.return_to.is_some();
        let several = functions.len() > 1;
        let acc = Rc::new(Cell::new(None));
        let collector = if returning {
            Callback::Chain(Box::new(original.clone()), Box::new(Callback::Frame(self.exec.frame())))
        } else if several && !matches!(original, Callback::Empty) {
            Callback::Sum(acc.clone())
        } else {
            original.clone()
        };
        for f in functions {
            // v1.13 Track 7: a mod pays for reading the lines made here.
            self.mod_pays(|| f.reading(arguments))?;
            let lines = match f.instantiate(arguments) {
                Ok(lines) => lines,
                Err(e) => {
                    // `WithErrorHandling`: the source's callback hears a failure.
                    self.fire(&original, false, 0);
                    self.exec.outcome = Some(Outcome::Handled);
                    return Err(format!("Failed to instantiate function {}: {e}", f.id));
                }
            };
            let callback = report(&f.id, collector.clone());
            self.queue_next(Task::Call { lines, source: runner, callback, return_parent: returning });
        }
        if returning {
            self.queue_next(Task::Fallthrough);
        } else if matches!(collector, Callback::Sum(_)) {
            self.queue_next(Task::Sum { acc, callback: original });
        }
        self.exec.outcome = Some(Outcome::Handled);
        Ok(0)
    }

    /// An `/execute` branch's callback: its stores, and in a `/return run`
    /// the source callback `/return` took and, for a command that isn't a
    /// custom one, the frame's return.
    pub(in crate::commands) fn branch_callback(&self, bound: &[Bound], run: Option<&Cmd>) -> Callback {
        let nested = matches!(run, Some(Cmd::Execute(..)));
        // A command block counts its own command's branches, not those of
        // the functions it calls; under `/return run` the callback it hands
        // on counts them, so the branch doesn't count them again.
        let count = !nested && self.exec.return_to.is_none() && self.exec.frame.as_ref().is_none_or(|f| f.depth == 0);
        let mut cb = Callback::Store(Rc::new(bound.to_vec()), count);
        if let Some(outer) = &self.exec.return_to {
            cb = Callback::Chain(Box::new(outer.clone()), Box::new(cb));
            if !nested && !run.is_some_and(custom) {
                cb = Callback::Chain(Box::new(cb), Box::new(Callback::Frame(self.exec.frame())));
            }
        }
        cb
    }

    /// `BuildContexts` with `isReturn`: only the first source goes on, and
    /// with none the frame returns a failure (`FallthroughTask`). `false`
    /// when the chain ends here.
    pub(in crate::commands) fn returning_sources(
        &mut self,
        sources: &mut Vec<Source>,
        stores: &mut Vec<Vec<Bound>>,
    ) -> bool {
        if self.exec.return_to.is_none() {
            return true;
        }
        if sources.is_empty() {
            self.frame_return(false, 0);
            self.exec.outcome = Some(Outcome::Handled);
            return false;
        }
        sources.truncate(1);
        stores.truncate(1);
        true
    }

    /// The end of an `/execute` chain: in a `/return run`, its branch
    /// already answered the frame.
    pub(in crate::commands) fn chain_done(&mut self) {
        if self.exec.return_to.is_some() {
            self.exec.outcome = Some(Outcome::Handled);
        }
    }

    /// `ExecuteCommand.scheduleFunctionConditionsAndTest`: each source's
    /// test queued as an isolated call, then the rest of the chain for the
    /// sources that passed. Errors here are never shown: the step forks.
    pub(in crate::commands) fn if_function(
        &mut self,
        sources: Vec<Source>,
        stores: Vec<Vec<Bound>>,
        want: bool,
        f: &FunctionRef,
        rest: &[Step],
        run: Option<&Cmd>,
    ) -> Result<i32, String> {
        self.exec.outcome = Some(Outcome::Handled);
        let Ok(functions) = self.functions_for(f) else { return Ok(0) };
        if functions.is_empty() {
            return Ok(0);
        }
        let mut calls = Vec::with_capacity(functions.len());
        for f in &functions {
            match f.instantiate(None) {
                Ok(lines) => calls.push(lines),
                Err(_) => break,
            }
        }
        let list = Rc::new(RefCell::new(Vec::new()));
        for (s, bound) in sources.into_iter().zip(stores) {
            let runner = Source { level: s.level.max(self.function_level), ..s };
            let callback = Callback::Filter(list.clone(), s, bound, want);
            self.queue_next(Task::Isolated { calls: calls.clone(), source: runner, callback });
        }
        let resume = Resume { list, steps: rest.to_vec(), run: run.cloned(), return_to: self.exec.return_to.clone() };
        self.queue_next(Task::Resume(Box::new(resume)));
        self.exec.outcome = Some(Outcome::Handled);
        Ok(0)
    }
}
