//! What each command does, on a [`Server`].

use glam::{DVec3, IVec3};

use super::blocks::chunk_loaded;
use super::parse::{
    Cmd, Condition, Destination, EffectCmd, Facing, Heightmap, ItemTest, Particle, Step, Wanted, dimension_id,
};
use super::reader::{At, Position, Rotation, jf, resolve_rotation};
use super::selector::Selector;
use super::{Output, PlayedSound, Server, Source, Target, WorldCommand};
use crate::advancement::{self, AdvancementId};
use crate::agent::command::{EffectChange, XpChange, effect_feedback, from_java_rotation, java_look_at};
use crate::crafting::book::RecipeId;
use crate::enchant::{self, Enchantment};
use crate::entity::custom::Summoned;
use crate::entity::equipment::Slot;
use crate::entity::passing::Passing;
use crate::entity::targets::{Key, title_case};
use crate::entity::trident::Owner;
use crate::entity::{Entities, PlayerId};
use crate::inventory::Stack;
use crate::particles::Request;
use crate::rules::GameMode;
use crate::simulation::damage::{Cause, DamageType};
use crate::simulation::effects::Active;
use crate::world::block::Block;
use crate::world::terrain::{Biome, Dimension};

const NOT_LOADED: &str = "That position is not loaded";
/// One command's share of a tick: a test of one entity is 1. A chain past
/// it stops (Java's bound is `max_command_sequence_length` commands of any
/// size).
pub(super) const BUDGET: u64 = 4_000_000;
/// What changing or comparing one block costs of it.
const BLOCK_COST: u64 = 16;
pub(super) const TOO_MUCH: &str = "The command does too much at once and stopped";

/// `Level.isInSpawnableBounds(BlockPos.containing(pos))` includes each
/// negative edge, and excludes the positive one.
pub(super) fn check_spawn_bounds(pos: DVec3) -> Result<(), String> {
    let extent = DVec3::new(30_000_000.0, 20_000_000.0, 30_000_000.0);
    if pos.cmpge(-extent).all() && pos.cmplt(extent).all() { Ok(()) } else { Err("Invalid position for summon".into()) }
}

/// v1.13 Track 7: takes the fuel for `n` of work from what a mod allows.
pub(super) fn pay(allowance: &mut Option<u64>, n: u64) {
    if let Some(left) = allowance {
        *left = left.saturating_sub(n.saturating_mul(crate::mods::limits::COMMAND_WORK_FUEL));
    }
}

/// Every biome id, for arguments.
pub fn biomes() -> impl Iterator<Item = &'static str> {
    Biome::ALL.into_iter().map(Biome::name)
}

fn mode_name(mode: GameMode) -> &'static str {
    match mode {
        GameMode::Survival => "Survival Mode",
        GameMode::Creative => "Creative Mode",
        GameMode::Adventure => "Adventure Mode",
        GameMode::Spectator => "Spectator Mode",
    }
}

pub(super) fn cause(kind: DamageType, by: Option<Owner>) -> Cause {
    let known = Cause::KNOWN.iter().find(|c| c.kind == kind);
    known.copied().unwrap_or(Cause::new(kind, "died")).by(by)
}

/// An item as chat names it: an anvil's name as it was typed.
pub(super) fn item_name(stack: &Stack) -> String {
    match stack.name.as_str() {
        Some(name) => name.to_string(),
        None => title_case(stack.display_name()),
    }
}

/// v1.12 Track 6: `ItemStack.getDisplayName`: the hover name (a custom
/// name in italics, with its own styles) in square brackets, in the
/// rarity's colour (`Rarity.color()`: epic light purple, rare or
/// enchanted aqua, uncommon yellow, else white), showing the item on hover.
pub(super) fn item_display(stack: &Stack) -> crate::text::Text {
    use crate::text::{HoverEvent, Style, Text};
    let name = match stack.name.text() {
        Some(name) => name.under(&Style::italic()),
        None => Text::plain(title_case(stack.display_name())),
    };
    let id = crate::content::advanced_tooltip::java_id(stack);
    let hover = HoverEvent::ShowItem { id, count: i32::from(stack.count.max(1)), components: None };
    let mut out = Text::plain("[");
    out.append(&name);
    out.append(&Text::plain("]"));
    out.under(&Style::color(stack.rarity().color()).with_hover(hover))
}

impl Server<'_> {
    /// `EntityArgument.getEntities` and its kin, for an argument that needs
    /// someone.
    pub(super) fn targets(&mut self, selector: &Selector, source: &Source) -> Result<Vec<Target>, String> {
        let found = self.optional(selector, source)?;
        if found.is_empty() {
            return Err(if selector.entities { "No entity was found" } else { "No player was found" }.into());
        }
        Ok(found)
    }

    /// `getOptionalEntities`.
    pub(super) fn optional(&mut self, selector: &Selector, source: &Source) -> Result<Vec<Target>, String> {
        self.spend(0)?;
        Ok(selector.find(self, source))
    }

    pub(super) fn players(&mut self, selector: &Selector, source: &Source) -> Result<Vec<usize>, String> {
        let found = self.targets(selector, source)?;
        let players: Vec<usize> =
            found.into_iter().filter_map(|t| if let Target::Player(i) = t { Some(i) } else { None }).collect();
        // `@s` can be a mob (`/execute as`).
        if players.is_empty() { Err("No player was found".into()) } else { Ok(players) }
    }

    pub(super) fn target(&mut self, selector: &Selector, source: &Source) -> Result<Target, String> {
        Ok(self.targets(selector, source)?[0])
    }

    /// Adds `n` to the command's work, refusing once it is over the budget.
    pub(super) fn spend(&mut self, n: u64) -> Result<(), String> {
        if self.spent > BUDGET || self.allowance == Some(0) {
            return Err(TOO_MUCH.into());
        }
        self.work(n);
        Ok(())
    }

    /// Notes `n` of work that is done. v1.13 Track 7: a mod pays for it.
    pub(super) fn work(&mut self, n: u64) {
        self.spent += n;
        pay(&mut self.allowance, n);
    }

    /// v1.13 Track 7: work only a mod pays for, counted only for one, before
    /// it is done. The error is for a mod that can't.
    pub(super) fn mod_pays(&mut self, work: impl FnOnce() -> u64) -> Result<(), String> {
        if self.allowance.is_some() {
            let owed = self.owed.take();
            pay(&mut self.allowance, owed.saturating_add(work()));
        }
        if self.allowance == Some(0) { Err(TOO_MUCH.into()) } else { Ok(()) }
    }

    /// Work that a mod pays with the next it does, where the server is only
    /// read. [`Self::within`] says how much there may be.
    pub(super) fn owe(&self, work: u64) {
        if self.allowance.is_some() {
            self.owed.set(self.owed.get().saturating_add(work));
        }
    }

    /// The most work a thing that only reads the server may do: for a mod
    /// what it can still pay.
    pub(super) fn within(&self) -> u64 {
        match self.allowance {
            Some(left) => (left / crate::mods::limits::COMMAND_WORK_FUEL).saturating_sub(self.owed.get()).min(BUDGET),
            None => BUDGET,
        }
    }

    /// Whether a mod pays for what runs.
    pub(super) fn for_mod(&self) -> bool {
        self.allowance.is_some()
    }

    pub(super) fn loaded_level(&self, dimension: Dimension) -> Result<usize, String> {
        self.level_of(dimension).ok_or_else(|| NOT_LOADED.into())
    }

    pub(super) fn source_level(&self, source: &Source) -> Result<usize, String> {
        self.loaded_level(source.dimension)
    }

    /// The entities of the level player `i` is in (v1.12 Track 1: each
    /// player's own).
    pub(super) fn home(&mut self, player: usize) -> Option<&mut Entities> {
        let i = self.player_level(player)?;
        Some(&mut *self.levels[i].entities)
    }

    fn id(&self, player: usize) -> PlayerId {
        self.players[player].session.id
    }

    /// The single form's name, or the count (`CommandResponseTracker`).
    fn who(&self, list: &[Target], many: &str) -> String {
        match list {
            [one] => self.name(*one),
            _ => format!("{} {many}", list.len()),
        }
    }

    fn who_players(&self, list: &[usize]) -> String {
        match list {
            [one] => self.players[*one].name.clone(),
            _ => format!("{} players", list.len()),
        }
    }

    /// `SetSpawnCommand` and `SetWorldSpawnCommand` use the source, even
    /// when the targeted player is elsewhere. Neither reads terrain.
    fn spawn_location(
        &self,
        source: &Source,
        pos: Position,
        rotation: Option<Rotation>,
    ) -> Result<(IVec3, [f32; 2]), String> {
        let at = self.at(source);
        let p = pos.block(&at);
        if !crate::session::spawnable(p) {
            return Err("That position is out of this world!".into());
        }
        let [yaw, pitch] = rotation.map_or([0.0; 2], |r| resolve_rotation(r, &at));
        Ok((p, [wrap(yaw) as f32, pitch.clamp(-90.0, 90.0) as f32]))
    }

    /// Runs a parsed command. The number is Java's result value.
    pub fn execute(&mut self, source: &Source, cmd: &Cmd) -> Result<i32, String> {
        // v1.6 Track 2: `maxCommandChainLength` counts each command run
        // (`ExecuteCommand`); `/execute` counts its steps instead, and the
        // custom commands nothing.
        if !matches!(cmd, Cmd::Execute(..) | Cmd::Function(..)) {
            self.exec.cost();
        }
        // v1.13 Track 7: a mod asked for it.
        if self.allowance.is_some() {
            self.toll(cmd)?;
        }
        if source.dimension != self.dimension {
            self.prepare_level(source.dimension);
        }
        match cmd {
            Cmd::Execute(steps, run) => self.chain(source, steps, run.as_deref()),
            Cmd::Function(f) => self.function_command(source, f),
            Cmd::Advancement { grant, targets, wanted } => self.advancement(source, *grant, targets, wanted),
            Cmd::Clear(targets, test, most) => self.clear(source, targets, test, *most),
            Cmd::Clone { .. } => self.clone_blocks(source, cmd),
            Cmd::Damage { target, amount, kind, at: _, by } => {
                let target = self.target(target, source)?;
                let by = match by {
                    Some(by) => self.owner(by, source)?,
                    None => None,
                };
                if !self.hurt(target, *amount, cause(*kind, by)) {
                    return Err("Target is invulnerable to the given damage type".into());
                }
                self.say(format!("Applied {} damage to {}", jf(*amount), self.name(target)));
                Ok(1)
            }
            Cmd::Effect(targets, cmd) => self.effect(source, targets, cmd),
            Cmd::Enchant(targets, e, level) => self.enchant(source, targets, *e, *level),
            Cmd::Fill { .. } => self.fill(source, cmd),
            Cmd::Gamemode(mode, targets) => self.gamemode(source, *mode, targets),
            Cmd::Give(targets, stack, count) => self.give(source, targets, *stack, *count),
            Cmd::Item(cmd) => self.item(source, cmd),
            Cmd::Loot(cmd) => self.loot(source, cmd),
            Cmd::Random(cmd) => self.random(source, cmd),
            // v1.7 Track 6.
            Cmd::Attribute(cmd) => self.attribute(source, cmd),
            Cmd::Chat(cmd) => self.chat(source, cmd),
            Cmd::Ride(cmd) => self.ride(source, cmd),
            Cmd::Stopwatch(cmd) => self.stopwatch(source, cmd),
            // v1.8 Track 6.
            Cmd::Compute(cmd) => self.compute(source, cmd),
            Cmd::Swing(cmd) => self.swing(source, cmd),
            // v1.7 Track 5.
            Cmd::WorldBorder(cmd) => self.world_border(source, cmd),
            Cmd::Tick(cmd) => self.tick(cmd),
            Cmd::Forceload(cmd) => self.forceload(source, cmd),
            Cmd::FillBiome(cmd) => self.fill_biome(source, cmd),
            Cmd::Place(cmd) => self.place(source, cmd),
            Cmd::Spread(cmd) => self.spread_players(source, cmd),
            // v1.8 Track 7.
            Cmd::Waypoint(cmd) => self.waypoint(source, cmd),
            Cmd::Dialog(cmd) => self.dialog(source, cmd),
            // v1.12 Track 2.
            Cmd::Locate(what) => self.locate(source, what),
            Cmd::Kill(targets) => {
                let found = self.targets(targets, source)?;
                found.iter().for_each(|t| self.kill(*t));
                self.say(format!("Killed {}", self.who(&found, "entities")));
                Ok(found.len() as i32)
            }
            Cmd::Particle { .. } => self.particle(source, cmd),
            Cmd::PlaySound { .. } => self.play_sound(source, cmd),
            Cmd::Recipe { give, targets, recipe } => self.recipe(source, *give, targets, *recipe),
            Cmd::Rotate(target, turn) => {
                let target = self.target(target, source)?;
                let rotation = self.turned(source, target, self.placement(target).pos, turn)?;
                self.rotate(target, rotation);
                self.say(format!("Rotated {}", self.name(target)));
                Ok(1)
            }
            Cmd::Say(text) => {
                // `chat.type.announcement`, with the sender's display name.
                let name = self.source_display(source);
                let line = crate::text::Text::translate(
                    "[%s] %s",
                    &[name, crate::text::Text::plain(text.as_str())],
                    &crate::text::EMPTY,
                );
                self.tell_all(line);
                Ok(1)
            }
            Cmd::SetBlock { .. } => self.set_block(source, cmd),
            Cmd::SetWorldSpawn(pos, rotation) => {
                if !self.no_host && !self.caller_is_host(source.caller) {
                    return Err("This command is host-only".into());
                }
                let (p, [yaw, pitch]) = self.spawn_location(source, *pos, *rotation)?;
                self.world_spawn_dimension = source.dimension;
                self.changed_spawn = Some((p, [yaw, pitch]));
                self.say(format!(
                    "Set the world spawn point to {}, {}, {} [{}, {}] in {}",
                    p.x,
                    p.y,
                    p.z,
                    jf(yaw),
                    jf(pitch),
                    dimension_id(source.dimension)
                ));
                Ok(1)
            }
            Cmd::Spawnpoint(targets, pos, rotation) => {
                let players = self.players(targets, source)?;
                let (p, [yaw, pitch]) = self.spawn_location(source, *pos, *rotation)?;
                for &i in &players {
                    self.players[i].session.set_spawn_point(source.dimension, p, [yaw, pitch]);
                }
                let who = self.who_players(&players);
                self.say(format!(
                    "Set spawn point to {}, {}, {} [{}, {}] in {} for {who}",
                    p.x,
                    p.y,
                    p.z,
                    jf(yaw),
                    jf(pitch),
                    dimension_id(source.dimension)
                ));
                Ok(players.len() as i32)
            }
            Cmd::Summon(kind, pos, nbt) => self.summon(source, *kind, *pos, nbt.as_ref()),
            Cmd::SummonCart(kind, pos, nbt) => self.summon_cart(source, *kind, *pos, nbt.as_ref()),
            Cmd::SummonDisplay(kind, pos, nbt) => self.summon_display(source, *kind, *pos, nbt.as_ref()),
            Cmd::SummonObject(kind, pos, nbt) => self.summon_object(source, *kind, *pos, nbt.as_ref()),
            Cmd::Data(cmd) => self.data(source, cmd),
            Cmd::BossBar(cmd) => self.bossbar(source, cmd),
            Cmd::DataPack(cmd) => self.datapack(source, cmd),
            Cmd::TagAdd(targets, word) => {
                let tag = |t: &mut crate::entity::tags::Tags| t.add(word);
                let changed = self.change_tags(source, targets, tag)?;
                if changed.is_empty() {
                    return Err("Target either already has the tag or has too many tags".into());
                }
                self.say(format!("Added tag '{word}' to {}", self.who(&changed, "entities")));
                Ok(changed.len() as i32)
            }
            Cmd::TagRemove(targets, word) => {
                let tag = |t: &mut crate::entity::tags::Tags| t.remove(word);
                let changed = self.change_tags(source, targets, tag)?;
                if changed.is_empty() {
                    return Err("Target does not have this tag".into());
                }
                self.say(format!("Removed tag '{word}' from {}", self.who(&changed, "entities")));
                Ok(changed.len() as i32)
            }
            Cmd::TagList(targets) => {
                let found = self.targets(targets, source)?;
                let mut all: Vec<&str> = found.iter().flat_map(|t| self.tags(*t).iter()).collect();
                all.sort_unstable();
                all.dedup();
                let (n, list) = (all.len(), all.join(", "));
                let who = self.who(&found, "entities");
                self.answer(match (&found[..], n) {
                    ([_], 0) => format!("{who} has no tags"),
                    ([_], _) => format!("{who} has {n} tag(s): {list}"),
                    (_, 0) => format!("There are no tags on the {who}"),
                    _ => format!("The {who} have {n} total tag(s): {list}"),
                });
                Ok(n as i32)
            }
            Cmd::Teleport(targets, to) => self.teleport(source, targets, to),
            Cmd::Title(targets, change, component) => {
                let players = self.players(targets, source)?;
                for &i in &players {
                    // `ComponentUtils.updateForEntity(source, title, player, 0)`.
                    let change = match (component, change) {
                        (Some(c), shown) => {
                            let text = self.resolve_component(c, source, Some(Target::Player(i)))?;
                            match shown {
                                super::TitleChange::Title(_) => super::TitleChange::Title(text),
                                super::TitleChange::Subtitle(_) => super::TitleChange::Subtitle(text),
                                _ => super::TitleChange::ActionBar(text),
                            }
                        }
                        (None, change) => change.clone(),
                    };
                    self.outputs.push(Output::Title(self.id(i), change));
                }
                let who = self.who_players(&players);
                use super::TitleChange as T;
                self.say(match change {
                    T::Clear => format!("Cleared titles for {who}"),
                    T::Reset => format!("Reset title options for {who}"),
                    T::Title(_) => format!("Showing new title for {who}"),
                    T::Subtitle(_) => format!("Showing new subtitle for {who}"),
                    T::ActionBar(_) => format!("Showing new actionbar title for {who}"),
                    T::Times(_) => format!("Changed title display times for {who}"),
                });
                Ok(players.len() as i32)
            }
            Cmd::Xp { targets, amount, set, levels } => self.xp(source, targets, *amount, *set, *levels),
            Cmd::Score(c) => self.score_command(source, c),
            // v1.13 Track 7.
            Cmd::Mod(cmd) => self.mod_command(source, cmd),
            Cmd::XpQuery(target, levels) => {
                let i = self.players(target, source)?[0];
                let xp = &self.players[i].session.vitals.xp;
                let (n, what) = if *levels { (xp.level, "levels") } else { (xp.points, "points") };
                self.answer(format!("{} has {n} experience {what}", self.players[i].name));
                Ok(n as i32)
            }
            Cmd::World(WorldCommand(line)) => {
                if !self.no_host && !self.caller_is_host(source.caller) && WorldCommand::host_only(line) {
                    return Err("This command is host-only".into());
                }
                // v1.11 Track 0: no player's, the server's: the game's
                // own console, as the host's are.
                let caller = self.players.get(source.caller).map_or(PlayerId::HOST, |p| p.session.id);
                super::world_check::run(self, caller, line.clone())
            }
        }
    }

    // ---- /execute ---------------------------------------------------------

    fn chain(&mut self, source: &Source, steps: &[Step], run: Option<&Cmd>) -> Result<i32, String> {
        self.chain_with(source, Vec::new(), steps, run)
    }

    /// v1.13 Track 7: [`Self::chain`], with stores to begin with.
    pub(super) fn chain_with(
        &mut self,
        source: &Source,
        stores: Vec<super::data::Bound>,
        steps: &[Step],
        run: Option<&Cmd>,
    ) -> Result<i32, String> {
        // A mod asking for a result calls this path directly, without
        // passing through execute() first.
        self.prepare_level(source.dimension);
        // v1.5 Track 3: each source's `store` targets, earliest first.
        // v1.6 Track 5: `run` redirects to the dispatcher's root, so `run
        // execute …` goes on with the same chain (`BuildContexts`): its
        // forks and `store` callbacks reach each command at the end, and
        // the stores see each of those results, not the nested total.
        let flat: Vec<Step>;
        let (steps, run) = match run {
            Some(Cmd::Execute(..)) => {
                let mut all = steps.to_vec();
                let mut run = run;
                while let Some(Cmd::Execute(inner, next)) = run {
                    all.extend(inner.iter().cloned());
                    run = next.as_deref();
                }
                flat = all;
                (&flat[..], run)
            }
            _ => (steps, run),
        };
        self.chain_from(vec![*source], vec![stores], false, steps, run)
    }

    /// v1.6 Track 2: the chain from `all` on, for these sources (the rest
    /// of one after `if function`).
    pub(super) fn chain_from(
        &mut self,
        sources: Vec<Source>,
        stores: Vec<Vec<super::data::Bound>>,
        forked: bool,
        all: &[Step],
        run: Option<&Cmd>,
    ) -> Result<i32, String> {
        // The callback of the branch that ran this `/execute`, if nested.
        let outer = self.exec.pending.take();
        let result = self.branches(sources, stores, forked, all, run);
        self.exec.pending = outer;
        result
    }

    fn branches(
        &mut self,
        mut sources: Vec<Source>,
        mut stores: Vec<Vec<super::data::Bound>>,
        mut forked: bool,
        all: &[Step],
        run: Option<&Cmd>,
    ) -> Result<i32, String> {
        // `max_command_forks`.
        let most = self.rules.int("max_command_forks").max(0) as usize;
        let (steps, test) = match (run, all.split_last()) {
            (None, Some((Step::If(want, condition), before))) => (before, Some((*want, condition))),
            _ => (all, None),
        };
        for (i, step) in steps.iter().enumerate() {
            // v1.6 Track 2: the test queues; the rest of the chain follows it.
            if let Step::IfFunction(want, f) = step {
                return self.if_function(sources, stores, *want, f, &all[i + 1..], run);
            }
            self.exec.cost();
            forked |= matches!(
                step,
                Step::As(_)
                    | Step::At(_)
                    | Step::PositionedAs(_)
                    | Step::RotatedAs(_)
                    | Step::FacingEntity(..)
                    | Step::If(..)
                    | Step::On(_)
            );
            let mut next = Vec::new();
            let mut next_stores = Vec::new();
            for (s, bound) in sources.iter().zip(&stores) {
                self.spend(1)?;
                if let Step::Store(store) = step {
                    // A redirect: the same source, with its target found.
                    match self.bind(s, store) {
                        Ok(b) => {
                            next.push(*s);
                            next_stores.push(bound.iter().cloned().chain([b]).collect());
                        }
                        Err(e) if !forked => return Err(e),
                        Err(_) => {}
                    }
                    continue;
                }
                match self.step(s, step) {
                    Ok(new) => {
                        if next.len() + new.len() >= most && forked {
                            return Err(format!("Maximum number of contexts ({most}) reached"));
                        }
                        next_stores.extend(std::iter::repeat_n(bound, new.len()).cloned());
                        next.extend(new);
                    }
                    Err(e) if !forked => return Err(e),
                    Err(_) => {}
                }
            }
            sources = next;
            stores = next_stores;
        }
        // v1.6 Track 2: in a `/return run`, the first source alone.
        if !self.returning_sources(&mut sources, &mut stores) {
            return Ok(0);
        }
        let mut total: i32 = 0;
        for (s, bound) in sources.iter().zip(&stores) {
            // v1.6 Track 2: each branch's command is an entry of Java's
            // queue, which stops at `maxCommandChainLength`.
            if self.exec.stopped() {
                break;
            }
            self.spend(1)?;
            // `execute store`'s callbacks, and a command block counting each
            // branch's success once (a nested `/execute` counts its own).
            let callback = self.branch_callback(bound, run);
            self.exec.pending = Some(callback);
            // A source's entity an earlier run removed is gone from the
            // level, and the rest of the chain still runs for it, as Java's.
            let result = match (test, run) {
                (Some((want, condition)), _) => self.test(s, want, condition),
                (None, Some(run)) => self.execute(s, run),
                (None, None) => Ok(0),
            };
            let callback = self.exec.pending.take();
            // A custom command (`/function`, `/return`) took the callback.
            let handled = self.exec.outcome.take().is_some();
            if !handled && let Some(callback) = callback {
                // A failure stores 0.
                let (success, n) = match &result {
                    Ok(n) => (true, *n),
                    Err(_) => (false, 0),
                };
                self.fire(&callback, success, n);
            }
            let halted = std::mem::take(&mut self.exec.halted);
            match result {
                Ok(n) => total = total.wrapping_add(n),
                Err(e) if !forked => return Err(e),
                Err(_) => {}
            }
            if halted {
                break;
            }
        }
        self.chain_done();
        Ok(total)
    }

    fn step(&mut self, s: &Source, step: &Step) -> Result<Vec<Source>, String> {
        let at = self.at(s);
        let one = |s: Source| Ok(vec![s]);
        match step {
            Step::As(who) => Ok(self.optional(who, s)?.into_iter().map(|t| Source { entity: Some(t), ..*s }).collect()),
            Step::At(who) => {
                let found = self.optional(who, s)?;
                let there = |t: Target| {
                    // A traveller may be on the server's player list
                    // before anyone has visited their destination.
                    let dimension = self.dimension_of(t);
                    self.prepare_level(dimension);
                    let p = self.placement(t);
                    Source { pos: p.pos, rotation: p.rotation, dimension, ..*s }
                };
                Ok(found.into_iter().map(there).collect())
            }
            Step::Positioned(pos) => one(Source { pos: pos.resolve(&at), eyes: false, ..*s }),
            Step::PositionedAs(who) => {
                let found = self.optional(who, s)?;
                Ok(found.into_iter().map(|t| Source { pos: self.placement(t).pos, ..*s }).collect())
            }
            Step::PositionedOver(map) => {
                let level = self.source_level(s)?;
                let world = &*self.levels[level].world;
                let cell = s.pos.floor().as_ivec3();
                if !chunk_loaded(world, cell) {
                    return Err(NOT_LOADED.into());
                }
                let y = column_top(world, *map, cell);
                one(Source { pos: s.pos.with_y(f64::from(y)), ..*s })
            }
            Step::Rotated(r) => one(Source { rotation: resolve_rotation(*r, &at), ..*s }),
            Step::RotatedAs(who) => {
                let found = self.optional(who, s)?;
                Ok(found.into_iter().map(|t| Source { rotation: self.placement(t).rotation, ..*s }).collect())
            }
            Step::Facing(pos) => one(Source { rotation: facing(&at, pos.resolve(&at)), ..*s }),
            Step::FacingEntity(who, eyes) => {
                let found = self.optional(who, s)?;
                Ok(found.into_iter().map(|t| Source { rotation: facing(&at, self.anchor(t, *eyes)), ..*s }).collect())
            }
            Step::Align(axes) => {
                let mut pos = s.pos;
                for (i, align) in axes.iter().enumerate() {
                    if *align {
                        pos[i] = pos[i].floor();
                    }
                }
                one(Source { pos, ..*s })
            }
            Step::Anchored(eyes) => one(Source { eyes: *eyes, ..*s }),
            Step::In(dimension) => {
                self.prepare_level(*dimension);
                // `DimensionType.getTeleportationScale`.
                let k = s.dimension.coordinate_scale() / dimension.coordinate_scale();
                one(Source { pos: s.pos * DVec3::new(k, 1.0, k), dimension: *dimension, ..*s })
            }
            Step::If(want, condition) => {
                let (count, _) = self.condition(s, condition)?;
                Ok(if (count > 0) == *want { vec![*s] } else { Vec::new() })
            }
            // `chain` resolves a store's holders itself.
            Step::Store(_) => one(*s),
            // v1.6 Track 2.
            Step::On(relation) => {
                // It looks for them among the mobs.
                let mobs: usize = self.levels.iter().map(|l| l.entities.mobs.len()).sum();
                self.mod_pays(|| 1 + mobs as u64 / 16)?;
                Ok(self.related(s, *relation))
            }
            Step::Summon(kind) => {
                self.entity_room()?;
                one(self.summon_source(s, *kind)?)
            }
            // `chain_from` queues it.
            Step::IfFunction(..) => one(*s),
        }
    }

    /// How often a condition holds, and whether Java counts it.
    fn condition(&mut self, s: &Source, condition: &Condition) -> Result<(i32, bool), String> {
        let yes = |b: bool| Ok((i32::from(b), false));
        match condition {
            Condition::Entity(who) => Ok((self.optional(who, s)?.len() as i32, true)),
            Condition::Dimension(d) => yes(s.dimension == *d),
            Condition::Score(test) => yes(self.check_score(s, test)?),
            Condition::Data(target, path) => Ok((self.data_count(s, target, path)?, true)),
            Condition::Predicate(arg) => {
                let (condition, name) = match arg {
                    super::items::ArgOf::Inline(c) => (c.clone(), None),
                    super::items::ArgOf::Id(id) => (
                        self.loot
                            .registries
                            .and_then(|r| r.predicates.get(id))
                            .or_else(|| crate::loot_data::builtin::predicate(id))
                            .cloned()
                            .ok_or_else(|| format!("Can't find element '{id}' in registry 'minecraft:predicate'"))?,
                        Some(id.as_str()),
                    ),
                };
                // v1.10 Track 7: `ValidationWrapper` in `command_predicate`.
                use crate::loot_data::validate::{ParamSet, command_element};
                command_element(ParamSet::COMMAND_PREDICATE, self.loot.registries, name, |v, path| {
                    v.condition(path, &condition)
                })?;
                yes(self.command_predicate(s, &condition))
            }
            Condition::Loaded(pos) => {
                let p = pos.block(&self.at(s));
                yes(self.level_of(s.dimension).is_some_and(|l| chunk_loaded(self.levels[l].world, p)))
            }
            Condition::Block(pos, test) => {
                let level = self.source_level(s)?;
                let p = self.loaded_block(s, level, *pos)?;
                yes(test.matches_in(self.levels[level].world, p))
            }
            Condition::Biome(pos, id) => {
                let level = self.source_level(s)?;
                let p = self.loaded_block(s, level, *pos)?;
                let biome = self.biome(level, p);
                yes(match id.strip_prefix('#') {
                    Some(tag) => super::fillbiome::tagged(tag, biome),
                    None => biome == id,
                })
            }
            // v1.7 Track 6: `countItems`, `countSlots`, `checkStopwatch`.
            Condition::Items(items) => {
                let (holder, slots, test) = items.as_ref();
                let found = self.holder_items(s, holder, slots)?;
                let count: i32 =
                    found.iter().flatten().filter(|st| test.matches(st)).map(|st| i32::from(st.count)).sum();
                Ok((count, true))
            }
            Condition::Slots(slots) => {
                let (holder, slots) = slots.as_ref();
                Ok((self.holder_slot_count(s, holder, slots)?, true))
            }
            Condition::Stopwatch(id, range) => yes(range.has(self.stopwatch_seconds(id)?)),
            Condition::Blocks(corners, masked) => {
                let level = self.source_level(s)?;
                let mut cells = [IVec3::ZERO; 3];
                for (cell, pos) in cells.iter_mut().zip(corners) {
                    *cell = self.loaded_block(s, level, *pos)?;
                }
                Ok((self.same_blocks(level, cells, *masked)?.unwrap_or(0), true))
            }
        }
    }

    /// v1.7 Track 5: what `/fillbiome` set, else the generator's biome.
    fn biome(&self, level: usize, p: IVec3) -> &'static str {
        self.levels[level].world.biome_name_at(p)
    }

    /// A condition as a chain's last word.
    fn test(&mut self, s: &Source, want: bool, condition: &Condition) -> Result<i32, String> {
        self.exec.cost();
        let (count, counted) = self.condition(s, condition)?;
        match (want, count) {
            (true, 0) => Err("Test failed".into()),
            (true, n) if counted => {
                self.answer(format!("Test passed. Count: {n}"));
                Ok(n)
            }
            (true, _) | (false, 0) => {
                self.answer("Test passed");
                Ok(1)
            }
            (false, n) if counted => Err(format!("Test failed. Count: {n}")),
            (false, _) => Err("Test failed".into()),
        }
    }

    // ---- Moving and turning -------------------------------------------------

    /// `EntityAnchorArgument.Anchor.apply`.
    fn anchor(&self, t: Target, eyes: bool) -> DVec3 {
        let p = self.placement(t);
        if eyes { p.pos + DVec3::Y * p.eye_height } else { p.pos }
    }

    /// The rotation a turn gives `target`, standing at `pos`.
    fn turned(&mut self, source: &Source, target: Target, pos: DVec3, turn: &Facing) -> Result<[f64; 2], String> {
        let at = self.at(source);
        let from = if source.eyes { pos + DVec3::Y * self.placement(target).eye_height } else { pos };
        let to = match turn {
            Facing::Rotation(r) => {
                let [yaw, pitch] = resolve_rotation(*r, &at);
                return Ok([wrap(yaw), wrap(pitch).clamp(-90.0, 90.0)]);
            }
            Facing::Position(pos) => pos.resolve(&at),
            Facing::Entity(who, eyes) => {
                let t = self.target(who, source)?;
                self.anchor(t, *eyes)
            }
        };
        let (yaw, pitch) = java_look_at(from, to);
        Ok([yaw, pitch])
    }

    pub(super) fn rotate(&mut self, t: Target, rotation: [f64; 2]) {
        match t {
            Target::Player(i) => {
                let p = &mut self.players[i].session.player;
                (p.yaw, p.pitch) = from_java_rotation(rotation[0], rotation[1]);
                self.outputs.push(Output::Moved(self.id(i)));
            }
            Target::Entity(l, k) => self.levels[l].entities.rotate_target(k, rotation),
        }
    }

    fn teleport(&mut self, source: &Source, targets: &Selector, to: &Destination) -> Result<i32, String> {
        let found = self.targets(targets, source)?;
        match to {
            Destination::Position(pos, turn) => {
                let pos = pos.resolve(&self.at(source));
                for &t in &found {
                    let rotation = match turn {
                        Some(turn) => Some(self.turned(source, t, pos, turn)?),
                        None => None,
                    };
                    self.move_to(t, source.dimension, pos, rotation)?;
                }
                let who = self.who(&found, "entities");
                self.say(format!("Teleported {who} to {:.6}, {:.6}, {:.6}", pos.x, pos.y, pos.z));
            }
            Destination::Entity(who) => {
                let there = self.target(who, source)?;
                let (place, dimension) = (self.placement(there), self.dimension_of(there));
                for &t in &found {
                    self.move_to(t, dimension, place.pos, Some(place.rotation))?;
                }
                self.say(format!("Teleported {} to {}", self.who(&found, "entities"), self.name(there)));
            }
        }
        Ok(found.len() as i32)
    }

    /// `TeleportCommand.performTeleport`.
    pub(super) fn move_to(
        &mut self,
        t: Target,
        to: Dimension,
        pos: DVec3,
        rotation: Option<[f64; 2]>,
    ) -> Result<(), String> {
        // `Level.isInSpawnableBounds`.
        if !pos.is_finite() || pos.x.abs().max(pos.z.abs()) >= 30_000_000.0 || pos.y.abs() >= 20_000_000.0 {
            return Err("Invalid position for teleport".into());
        }
        let from = self.dimension_of(t);
        // `ServerPlayer.teleportTo`'s `resetCamera`.
        if let Target::Player(i) = t {
            self.players[i].session.reset_camera();
        }
        match t {
            Target::Entity(..) if from != to => {
                return Err("Entities can't be moved to another dimension by command yet".into());
            }
            Target::Entity(l, Key::Passing(Passing::Falling(i))) => {
                if let Some(f) = self.levels[l].world.falling_mut(i) {
                    f.set_position(pos);
                }
            }
            Target::Entity(l, k) => self.levels[l].entities.move_target(k, pos, rotation),
            // v1.5 Track 5: any player, the host or another, to another
            // level: the game sends it there (`Game::command_travel`).
            // v1.12 Track 1: a player between levels is in none, so even
            // a move within the level it is bound for goes to the game.
            Target::Player(i) if from != to || self.player_levels.get(i).is_some_and(|p| !p.1) => {
                if let Some(r) = rotation {
                    self.rotate(t, r);
                }
                self.outputs.push(Output::Travel(self.id(i), to, pos));
            }
            Target::Player(i) => {
                let id = self.id(i);
                if let Some(l) = self.player_level(i) {
                    self.players[i].session.stop_riding(self.levels[l].entities);
                }
                let s = &mut *self.players[i].session;
                s.teleport_by_command(pos);
                if let Some([yaw, pitch]) = rotation {
                    (s.player.yaw, s.player.pitch) = from_java_rotation(yaw, pitch);
                }
                self.outputs.push(Output::Moved(id));
            }
        }
        Ok(())
    }

    // ---- Living things ------------------------------------------------------

    /// The living entity a `by` argument blames.
    fn owner(&mut self, who: &Selector, source: &Source) -> Result<Option<Owner>, String> {
        Ok(match self.target(who, source)? {
            Target::Player(i) => Some(Owner::Player(self.id(i))),
            Target::Entity(l, k) => self.levels[l].entities.target_mob(k).map(|m| Owner::Mob(m.uid)),
        })
    }

    fn kill(&mut self, t: Target) {
        match t {
            Target::Player(i) => {
                let vitals = &mut self.players[i].session.vitals;
                if !vitals.is_dead() {
                    vitals.damage(f32::MAX, Cause::GENERIC_KILL, false);
                    self.after_hit(i);
                }
            }
            Target::Entity(l, k) => {
                if self.exists(t) && !self.levels[l].entities.kill_target(k) {
                    self.removed.insert((l, k));
                }
            }
        }
    }

    /// `hurtServer`: whether the target took the hit.
    pub(super) fn hurt(&mut self, t: Target, amount: f32, cause: Cause) -> bool {
        let i = match t {
            Target::Entity(l, k) => {
                use crate::entity::objects::Damage;
                if !self.exists(t) {
                    return false;
                }
                let creative = matches!(cause.by, Some(Owner::Player(id))
                    if self.players.iter().any(|p| p.session.id == id && p.session.mode.is_creative()));
                let cause = Cause { creative_player: creative || cause.creative_player, ..cause };
                if matches!(k, Key::Mob(_)) {
                    return self.levels[l].entities.hurt_target(k, amount, cause);
                }
                let result = self.levels[l].entities.damage_object(k, amount, cause);
                if matches!(result, Damage::Remove | Damage::Killed) {
                    self.removed.insert((l, k));
                }
                return matches!(result, Damage::Applied | Damage::Remove);
            }
            Target::Player(i) => i,
        };
        if self.rules.damage_immunity().blocks(cause) {
            return false;
        }
        let s = &mut *self.players[i].session;
        s.expect_hit(cause);
        let (points, toughness) = s.armor();
        let inv = &s.inventory;
        let (landed, taken) = s.vitals.hurt(amount, cause, s.mode.invulnerable(), |a| {
            let (a, _) = crate::simulation::damage::after_armor(a, cause, points, toughness);
            enchant::protect(a, &inv.armor, cause)
        });
        if landed <= 0.0 {
            return false;
        }
        if taken > 0.0 {
            s.sleeping = None;
            self.after_hit(i);
        }
        true
    }

    /// A totem, the hit's effect hooks, and word to the adapter.
    fn after_hit(&mut self, i: usize) {
        let selected = self.players[i].selected;
        self.players[i].session.totem_saves(selected);
        if let Some(l) = self.player_level(i) {
            self.players[i].session.settle_effect_hooks(self.levels[l].entities);
        }
        let dead = self.players[i].session.vitals.is_dead();
        self.outputs.push(Output::Hurt(self.id(i), dead));
    }

    /// One effect change on one target: whether it took.
    pub(super) fn effect_one(&mut self, t: Target, change: EffectChange) -> bool {
        match t {
            Target::Player(i) => {
                let p = &mut self.players[i];
                match change.apply(&mut p.session.vitals, &p.name) {
                    Ok((damage, _)) => {
                        if damage > 0.0 {
                            self.hurt(t, damage, Cause::MAGIC);
                        }
                        true
                    }
                    Err(_) => false,
                }
            }
            Target::Entity(l, k) => {
                let Some(m) = self.levels[l].entities.target_mob(k) else { return false };
                match change {
                    EffectChange::Give(e, ticks, amplifier, particles) => {
                        let new = Active::new(e, amplifier, ticks.max(1)).with_flags(false, particles, particles);
                        m.alive()
                            && m.kind.accepts_potion_effect(e)
                            && if e.is_instant() { m.effects.add_lasting(new) } else { m.effects.add_instance(new).1 }
                    }
                    EffectChange::Clear(Some(e)) => m.effects.remove(e),
                    EffectChange::Clear(None) => {
                        let had = !m.effects.is_empty();
                        m.effects.clear();
                        had
                    }
                }
            }
        }
    }

    /// `EffectCommands` as Java 26.4 has it (v1.9 Track 7): every effect
    /// of the argument on every target, counted per target
    /// (`CommandResponseTracker`), the result the effects that took.
    fn effect(&mut self, source: &Source, targets: &Selector, cmd: &EffectCmd) -> Result<i32, String> {
        let found = self.targets(targets, source)?;
        let effects = match cmd {
            EffectCmd::Give { effects, .. } | EffectCmd::Clear(Some(effects)) => Some(effects),
            EffectCmd::Clear(None) => None,
        };
        let Some(effects) = effects else {
            // `clearEffects`: unchanged from 26.3.
            let changed: Vec<Target> =
                found.iter().copied().filter(|&t| self.effect_one(t, EffectChange::Clear(None))).collect();
            if changed.is_empty() {
                return Err(effect_feedback::CLEAR_EVERYTHING_FAILED.into());
            }
            let who = self.who(&changed, "targets");
            self.say(format!("Removed every effect from {who}"));
            return Ok(changed.len() as i32);
        };
        if effects.is_empty() {
            return Err("No effects were provided".into());
        }
        let mut total = 0;
        let mut took = Vec::new();
        for &t in &found {
            let n = effects.iter().filter(|&&e| self.effect_one(t, cmd.change(e))).count();
            if n > 0 {
                total += n;
                took.push(t);
            }
        }
        let give = matches!(cmd, EffectCmd::Give { .. });
        if total == 0 {
            // `dispatch(ANY, ...)`: the one target, or how many there were.
            let count = effects.len();
            return Err(match (give, found.as_slice()) {
                (true, [one]) => format!(
                    "Unable to apply {count} effect(s) ({} is either immune to effects, or has something stronger)",
                    self.name(*one)
                ),
                (true, _) => format!(
                    "Unable to apply {count} effect(s) ({} targets are either immune to effects, or have something stronger)",
                    found.len()
                ),
                (false, [one]) => format!("{} doesn't have the requested effect(s)", self.name(*one)),
                (false, _) => format!("{} targets don't have the requested effect(s)", found.len()),
            });
        }
        // `commands.effect.*.success.*` with the count where 26.3 had the
        // effect's name: 26.4 passes the number to the same English text.
        let who = self.who(&took, "targets");
        self.say(if give {
            format!("Applied effect {total} to {who}")
        } else {
            format!("Removed effect {total} from {who}")
        });
        Ok(total as i32)
    }

    fn enchant(&mut self, source: &Source, targets: &Selector, e: Enchantment, level: u8) -> Result<i32, String> {
        let most = e.def().max_level;
        if level > most {
            return Err(format!("{level} is higher than the maximum level of {most} supported by that enchantment"));
        }
        let found = self.targets(targets, source)?;
        let mut changed = Vec::new();
        for &t in &found {
            let name = self.name(t);
            let held = match t {
                Target::Player(i) => Some(self.players[i].session.inventory.slots[self.players[i].selected]),
                Target::Entity(l, k) => {
                    self.levels[l].entities.target_mob(k).map(|m| m.equipment.get(Slot::MainHand).copied())
                }
            };
            let error = match held {
                None => format!("{name} is not a valid entity for this command"),
                Some(None) => format!("{name} is not holding any item"),
                Some(Some(stack)) => match enchant::command(Some(stack), e, level) {
                    Ok(stack) => {
                        match t {
                            Target::Player(i) => {
                                let slot = self.players[i].selected;
                                self.players[i].session.inventory.slots[slot] = Some(stack);
                            }
                            Target::Entity(l, k) => {
                                if let Some(m) = self.levels[l].entities.target_mob(k) {
                                    m.equipment.set(Slot::MainHand, Some(stack));
                                }
                            }
                        }
                        changed.push(t);
                        continue;
                    }
                    Err(_) => format!("{} cannot support that enchantment", item_name(&stack)),
                },
            };
            if found.len() == 1 {
                return Err(error);
            }
        }
        if changed.is_empty() {
            return Err("Nothing changed. Targets either have no item in their hands or the enchantment could not \
                        be applied"
                .into());
        }
        let name = e.describe(level);
        self.say(match &changed[..] {
            [one] => format!("Applied enchantment {name} to {}'s item", self.name(*one)),
            all => format!("Applied enchantment {name} to {} entities", all.len()),
        });
        Ok(changed.len() as i32)
    }

    fn change_tags(
        &mut self,
        source: &Source,
        targets: &Selector,
        change: impl Fn(&mut crate::entity::tags::Tags) -> bool,
    ) -> Result<Vec<Target>, String> {
        let mut changed = Vec::new();
        for t in self.targets(targets, source)? {
            if self.tags_mut(t).is_some_and(&change) {
                changed.push(t);
            }
        }
        Ok(changed)
    }

    pub(super) fn tags_mut(&mut self, t: Target) -> Option<&mut crate::entity::tags::Tags> {
        match t {
            Target::Player(i) => Some(&mut self.players[i].session.tags),
            Target::Entity(l, Key::Passing(Passing::Falling(i))) => {
                Some(&mut self.levels[l].world.falling_mut(i)?.identity.tags)
            }
            Target::Entity(l, k) => self.levels[l].entities.target_tags_mut(k),
        }
    }

    fn summon(
        &mut self,
        source: &Source,
        mob: Option<Summoned>,
        pos: Position,
        nbt: Option<&crate::nbt::Compound>,
    ) -> Result<i32, String> {
        let level = self.source_level(source)?;
        let (name, _) = self.summon_at(level, pos.resolve(&self.at(source)), mob, nbt)?;
        self.say(format!("Summoned new {name}"));
        Ok(1)
    }

    /// SummonCommand checks spawn bounds, including in an unvisited
    /// dimension. Install just the destination storage chunk, charging
    /// generation against the command chain's work limit.
    pub(super) fn summonable_at(&mut self, level: usize, pos: DVec3) -> Result<(), String> {
        check_spawn_bounds(pos)?;
        let chunk = self.levels[level].world.entity_chunk(pos);
        if !self.levels[level].world.chunk_loaded(chunk) {
            const LOAD: u64 = crate::world::chunk::CHUNK_VOLUME as u64;
            if self.within().min(BUDGET.saturating_sub(self.spent)) < LOAD {
                return Err(TOO_MUCH.into());
            }
            self.spend(LOAD)?;
            if !self.levels[level].world.load_chunk_now(chunk) {
                return Err("Unable to summon entity".into());
            }
        }
        let level = &mut self.levels[level];
        level.entities.load_command_entities(level.world);
        Ok(())
    }

    /// v1.13 Track 6: `/summon` at a place: the new entity's name, and
    /// which it is unless it is lightning (`mob` is `None`).
    pub(super) fn summon_at(
        &mut self,
        level: usize,
        pos: DVec3,
        mob: Option<Summoned>,
        nbt: Option<&crate::nbt::Compound>,
    ) -> Result<(String, Option<Target>), String> {
        self.summonable_at(level, pos)?;
        let uuid = self.summon_uuid(level, nbt)?;
        let l = &mut self.levels[level];
        Ok(match mob {
            Some(mob) if self.peaceful && mob.kind.despawns_in_peaceful() => {
                return Err("Monsters cannot be summoned in Peaceful difficulty".into());
            }
            Some(Summoned { kind, custom }) => {
                l.entities.spawn(kind, pos);
                // `SummonCommand.createEntity`: `finalizeSpawn` (gear, a
                // rolled coat, the biome's for a wolf or rabbit) only when no
                // NBT is given.
                if let Some(m) = l.entities.mobs.last_mut().filter(|_| nbt.is_some()) {
                    m.unfinalize();
                }
                if let Some(def) = custom {
                    l.entities.dress_last(def);
                }
                let key = Key::Mob(l.entities.mobs.len() - 1);
                if let Some(id) = uuid {
                    *l.target_uuid_mut(key).expect("the new mob") = id;
                }
                if nbt.is_none() {
                    let idx = l.entities.mobs.len() - 1;
                    l.entities.finalize_biome_variant(&*l.world, idx, pos.floor().as_ivec3());
                }
                // v1.5 Track 3: the NBT loads over the new mob, which stays
                // where it was summoned (`snapTo`).
                if let Some(nbt) = nbt {
                    let mut nbt = nbt.clone();
                    nbt.remove("Pos");
                    let t = Target::Entity(level, key);
                    let old = self.entity_data(t);
                    let mut new = old.clone();
                    new.merge(&nbt);
                    // A new cube defaults to full health at its requested
                    // size. A /data edit instead retains its old health.
                    if kind.is_cube() && nbt.contains("Size") && !nbt.contains("Health") {
                        new.remove("Health");
                    }
                    self.set_entity_data(t, &old, &new)?;
                }
                (self.levels[level].entities.target_name(key), Some(Target::Entity(level, key)))
            }
            None => {
                l.entities.summon_lightning(pos, false);
                // v1.6 Track 5: `LightningBolt` keeps only `Entity.load`'s
                // keys. Of those, its name (the message's
                // `getDisplayName`) and `Silent` (no thunder) show.
                let name = nbt.and_then(|n| n.text("CustomName"));
                if let Some(bolt) = l.entities.lightning.last_mut() {
                    if let Some(id) = uuid {
                        bolt.identity.uuid = id;
                    }
                    bolt.silent = nbt.and_then(|n| n.boolean("Silent")).unwrap_or(false);
                    if let Some(tags) = nbt.and_then(|n| n.list("Tags")) {
                        bolt.identity.tags = crate::entity::tags::Tags::of(tags.iter().filter_map(|tag| match tag {
                            crate::nbt::Tag::String(s) => Some(s.as_str()),
                            _ => None,
                        }));
                    }
                }
                (name.unwrap_or_else(|| "Lightning Bolt".into()), None)
            }
        })
    }

    // ---- Players --------------------------------------------------------------

    fn advancement(&mut self, source: &Source, grant: bool, who: &Selector, wanted: &Wanted) -> Result<i32, String> {
        let players = self.players(who, source)?;
        let to = self.who_players(&players);
        let title = |id: AdvancementId| format!("[{}]", advancement::get(id).title);
        let (verb, prep, they) =
            if grant { ("Granted", "to", "already have") } else { ("Revoked", "from", "don't have") };
        let cannot = if grant { "Couldn't grant" } else { "Couldn't revoke" };
        if let Wanted::Only(id, Some(criterion)) = wanted {
            let name = title(*id);
            if !advancement::get(*id).criteria.iter().any(|c| c.name == *criterion) {
                return Err(format!("The advancement {name} does not contain the criterion '{criterion}'"));
            }
            let mut count = 0;
            for &i in &players {
                count += i32::from(self.change_advancement(i, grant, *id, Some(criterion)));
                self.players[i].session.reward_advancements();
            }
            if count == 0 {
                return Err(format!(
                    "{cannot} criterion '{criterion}' of advancement {name} {prep} {to} as they {they} it"
                ));
            }
            self.say(format!("{verb} criterion '{criterion}' of advancement {name} {prep} {to}"));
            return Ok(count);
        }
        let chosen = chosen(wanted);
        let mut count = 0;
        for &i in &players {
            for &id in &chosen {
                count += i32::from(self.change_advancement(i, grant, id, None));
            }
            self.players[i].session.reward_advancements();
        }
        let one = match &chosen[..] {
            [one] => Some(title(*one)),
            _ => None,
        };
        let n = chosen.len();
        if count == 0 {
            return Err(match one {
                Some(name) => format!("{cannot} advancement {name} {prep} {to} as they {they} it"),
                None => format!("{cannot} {n} advancements {prep} {to} as they {they} them"),
            });
        }
        self.say(match one {
            Some(name) => format!("{verb} the advancement {name} {prep} {to}"),
            None => format!("{verb} {n} advancements {prep} {to}"),
        });
        Ok(count)
    }

    fn clear(
        &mut self,
        source: &Source,
        targets: &Selector,
        test: &ItemTest,
        most: Option<i32>,
    ) -> Result<i32, String> {
        let players = self.players(targets, source)?;
        let mut total = 0;
        for &i in &players {
            // `-1` takes everything, 0 counts.
            total += self.take_items(i, |s| test.matches(s), most);
        }
        let who = match &players[..] {
            [one] => format!("player {}", self.players[*one].name),
            all => format!("{} players", all.len()),
        };
        if total == 0 {
            return Err(format!("No items were found on {who}"));
        }
        self.say(if most == Some(0) {
            format!("Found {total} matching item(s) on {who}")
        } else {
            format!("Removed {total} item(s) from {who}")
        });
        Ok(total)
    }

    fn give(&mut self, source: &Source, targets: &Selector, stack: Stack, count: i32) -> Result<i32, String> {
        let size = i32::from(stack.max());
        let name = format!("[{}]", item_name(&stack));
        if count > size * 100 {
            return Err(format!("Can't give more than {} of {name}", size * 100));
        }
        let players = self.players(targets, source)?;
        self.spend(players.len() as u64 * block_cost(i64::from(count / size)))?;
        self.mod_pays(|| players.len() as u64 * (count / size + 1).max(1) as u64 * stack_work(&stack))?;
        for &i in &players {
            let over = self.add_items(i, stack, count);
            self.scatter_at(i, over);
        }
        // v1.12 Track 6: `commands.give.success.single|multiple`, with the
        // item's display name and the player's.
        let who = match &players[..] {
            [one] => self.display_text(Target::Player(*one)),
            _ => crate::text::Text::plain(self.who_players(&players)),
        };
        let line = crate::text::Text::translate(
            "Gave %s %s to %s",
            &[crate::text::Text::plain(count.to_string()), item_display(&stack), who],
            &crate::text::Style::default(),
        );
        self.say_text(line, true);
        Ok(players.len() as i32)
    }

    fn gamemode(&mut self, source: &Source, mode: GameMode, targets: &Selector) -> Result<i32, String> {
        let name = mode_name(mode);
        let mut changed = 0;
        for i in self.players(targets, source)? {
            if !self.change_mode(i, mode) {
                continue;
            }
            changed += 1;
            if source.entity == Some(Target::Player(i)) {
                self.say(format!("Set own game mode to {name}"));
            } else {
                if self.tells() {
                    self.outputs.push(Output::Chat(self.id(i), format!("Your game mode has been updated to {name}")));
                }
                self.say(format!("Set {}'s game mode to {name}", self.players[i].name));
            }
        }
        Ok(changed)
    }

    fn xp(&mut self, source: &Source, who: &Selector, amount: i32, set: bool, levels: bool) -> Result<i32, String> {
        let players = self.players(who, source)?;
        let what = if levels { "levels" } else { "points" };
        let mut changed = 0;
        for &i in &players {
            changed += i32::from(self.change_xp(i, XpChange { set, amount: i64::from(amount), levels }));
        }
        if changed == 0 {
            return Err("Cannot set experience points above the maximum points for the player's current level".into());
        }
        let who = self.who_players(&players);
        self.say(if set {
            format!("Set {amount} experience {what} on {who}")
        } else {
            format!("Gave {amount} experience {what} to {who}")
        });
        Ok(players.len() as i32)
    }

    fn recipe(&mut self, source: &Source, give: bool, who: &Selector, one: Option<RecipeId>) -> Result<i32, String> {
        let players = self.players(who, source)?;
        let mut count = 0;
        for &i in &players {
            let book = &mut self.players[i].session.recipe_book;
            let mut change = |id| i32::from(if give { book.unlock(id) } else { book.forget(id) });
            count += match one {
                Some(id) => change(id),
                None => RecipeId::all().map(change).sum(),
            };
        }
        if count == 0 {
            return Err(if give { "No new recipes were learned" } else { "No recipes could be forgotten" }.into());
        }
        let who = self.who_players(&players);
        self.say(if give {
            format!("Unlocked {count} recipe(s) for {who}")
        } else {
            format!("Took {count} recipe(s) from {who}")
        });
        Ok(count)
    }

    // ---- Seen and heard ---------------------------------------------------------

    fn particle(&mut self, source: &Source, cmd: &Cmd) -> Result<i32, String> {
        let Cmd::Particle { id, particle, pos, delta, speed, count, force, viewers } = cmd else {
            unreachable!("a particle")
        };
        let pos = pos.resolve(&self.at(source));
        let viewers = match viewers {
            Some(v) => self.players(v, source)?,
            None => (0..self.players.len()).collect(),
        };
        let shown = Shown {
            particle: particle.clone(),
            dimension: source.dimension,
            pos,
            delta: *delta,
            speed: *speed,
            count: *count,
            force: *force,
        };
        let seen = self.show_particle(&shown, &viewers);
        if seen == 0 {
            return Err("The particle was not visible for anybody".into());
        }
        self.say(format!("Displaying particle minecraft:{}", id.trim_start_matches("minecraft:")));
        Ok(seen as i32)
    }

    /// v1.13 Track 7: shows a particle as `/particle` does, unless none of
    /// `viewers` is near enough, and returns how many of them are. Anyone
    /// else near sees it too: a level's particles are everyone's.
    pub(crate) fn show_particle(&mut self, shown: &Shown, viewers: &[usize]) -> usize {
        let Shown { particle, dimension, pos, delta, speed, count, force } = shown;
        let pos = *pos;
        // `ServerLevel.sendParticles`: 32 blocks, 512 forced.
        let reach = if *force { 512.0 } else { 32.0 };
        // v1.12 Track 1: a viewer in the source's level (`sendParticles`
        // skips a player whose `level()` isn't this one).
        let seen = viewers
            .iter()
            .filter(|&&i| {
                self.in_level(Target::Player(i), *dimension)
                    && self.players[i].session.player.pos.floor().distance_squared(pos) < reach * reach
            })
            .count();
        let Some(level) = self.level_of(*dimension).filter(|_| seen > 0) else { return 0 };
        // Count 0 is one particle moving by `delta`.
        let speed = f64::from(*speed);
        let still = *count == 0;
        let n = (*count).clamp(1, 16_384) as u16;
        let mut made = Vec::new();
        match particle.request(pos, *delta * speed) {
            Some(Request::Burst(mut burst)) => {
                burst.count = n;
                burst.forced = *force;
                if !still {
                    // v1.14 Track 8: a standard deviation, as Java's is.
                    burst.velocity = DVec3::ZERO;
                    burst.gaussian = true;
                    burst.spread = *delta;
                    burst.velocity_spread = DVec3::splat(speed);
                }
                made.push(Request::Burst(burst));
            }
            Some(one) if still => made.push(one),
            Some(_) => {
                // The level's particle mailbox holds 1,024 requests.
                for _ in 0..n.min(256) {
                    let offset = self.gaussian() * *delta;
                    made.extend(particle.request(pos + offset, self.gaussian() * speed));
                }
            }
            None => {}
        }
        let particles = &mut self.levels[level].entities.particles;
        made.into_iter().for_each(|request| particles.push(request));
        seen
    }

    fn gaussian(&mut self) -> DVec3 {
        // Box and Muller.
        let mut one = || {
            let r = f64::from(self.rng.range(f32::MIN_POSITIVE, 1.0));
            (-2.0 * r.ln()).sqrt() * f64::from(self.rng.range(0.0, std::f32::consts::TAU)).cos()
        };
        DVec3::new(one(), one(), one())
    }

    fn play_sound(&mut self, source: &Source, cmd: &Cmd) -> Result<i32, String> {
        let Cmd::PlaySound { sound, source: kind, targets, pos, volume, pitch, min } = cmd else {
            unreachable!("a sound")
        };
        let players = self.players(targets, source)?;
        let pos = pos.resolve(&self.at(source));
        let mut heard = Vec::new();
        for i in players {
            // `player.level() == level`, the source's (v1.12 Track 1: each
            // player's own).
            if self.dimension_of(Target::Player(i)) != source.dimension {
                continue;
            }
            let player = self.players[i].session.player.pos;
            let Some((at, volume)) = super::sound::heard(player, pos, *volume, *min) else { continue };
            let sound = sound.trim_start_matches("minecraft:").to_string();
            let played = PlayedSound { sound, source: *kind, pos: at, volume, pitch: *pitch };
            self.outputs.push(Output::Sound(self.id(i), played));
            heard.push(i);
        }
        if heard.is_empty() {
            return Err("The sound is too far away to be heard".into());
        }
        let name = if sound.contains(':') { sound.clone() } else { format!("minecraft:{sound}") };
        self.say(format!("Played sound {name} to {}", self.who_players(&heard)));
        Ok(heard.len() as i32)
    }
}

/// v1.13 Track 7: what [`Server::show_particle`] shows.
pub(crate) struct Shown {
    pub particle: Particle,
    pub dimension: Dimension,
    pub pos: DVec3,
    pub delta: DVec3,
    pub speed: f32,
    /// 0 is one particle that moves by `delta`.
    pub count: i32,
    pub force: bool,
}

fn wrap(angle: f64) -> f64 {
    (angle + 180.0).rem_euclid(360.0) - 180.0
}

/// `CommandSourceStack.facing`.
fn facing(at: &At, to: DVec3) -> [f64; 2] {
    let (yaw, pitch) = java_look_at(at.pos + DVec3::Y * at.anchor, to);
    [yaw, pitch]
}

/// `Level.getHeight`: over the highest block of `cell`'s column that `map`
/// counts, or the world's lowest cell in an empty one.
pub(super) fn column_top(world: &crate::world::World, map: Heightmap, cell: IVec3) -> i32 {
    let top = (world.min_y()..world.max_y())
        .rev()
        .find(|&y| world.get_block(cell.with_y(y)).is_some_and(|b| blocks_map(map, b)));
    top.map_or(world.min_y(), |y| y + 1)
}

/// `Heightmap.Types.isOpaque`.
fn blocks_map(map: Heightmap, b: Block) -> bool {
    let solid = b.is_solid();
    match map {
        Heightmap::WorldSurface => b != Block::AIR,
        Heightmap::OceanFloor => solid,
        Heightmap::MotionBlocking => solid || b.is_fluid() || b.is_waterlogged(),
        Heightmap::MotionBlockingNoLeaves => (solid || b.is_fluid() || b.is_waterlogged()) && !b.is_leaves(),
    }
}

/// `AdvancementCommands.getAdvancements`.
fn chosen(wanted: &Wanted) -> Vec<AdvancementId> {
    let all = || (0..advancement::all().len()).map(|i| AdvancementId(i as u16));
    let parents =
        |id: AdvancementId| std::iter::successors(advancement::get(id).parent, |p| advancement::get(*p).parent);
    let children = |id: AdvancementId| all().filter(move |c| parents(*c).any(|p| p == id));
    match wanted {
        Wanted::Only(id, _) => vec![*id],
        Wanted::From(id) => std::iter::once(*id).chain(children(*id)).collect(),
        Wanted::Until(id) => parents(*id).chain([*id]).collect(),
        Wanted::Through(id) => parents(*id).chain([*id]).chain(children(*id)).collect(),
        Wanted::Everything => all().collect(),
    }
}

/// v1.13: what a mod pays for each copy of something that takes `bytes` in
/// the save, which is what `/data` costs it to write as many.
pub(crate) fn copy_work(bytes: usize) -> u64 {
    3 * bytes as u64 / 16
}

/// v1.13: [`copy_work`] of a stack.
pub(crate) fn stack_work(stack: &Stack) -> u64 {
    copy_work(crate::inventory::stack_to_string(Some(*stack)).len())
}

/// What each cell of an area costs a command.
pub(super) fn block_cost(cells: i64) -> u64 {
    cells.max(0) as u64 * BLOCK_COST
}
