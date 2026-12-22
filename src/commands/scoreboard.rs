//! v1.5 Track 2: `/scoreboard`, `/team`, `/trigger` and `/execute`'s score
//! parts (`ScoreboardCommand`, `TeamCommand`, `TriggerCommand`,
//! `ExecuteCommand.storeValue` and `checkScore`), on the world's
//! [`Scoreboard`].
//!
//! Score holders are `ScoreHolderArgument`'s: a selector, `*`, or a name
//! (an online player's, or any text). Only players have a scoreboard name:
//! VoxelCraft's other entities have no UUID, so a selector's mobs hold no
//! scores and are left out.

use super::reader::{Parse, Range, Reader};
use super::selector::{ENTITIES, ENTITY, Selector};
use super::{Server, Source, Target};
use crate::scoreboard::{
    CollisionRule, Criterion, DisplaySlot, NumberFormat, RenderType, Scoreboard, TeamColor, Visibility,
};
use crate::text::Text;

/// `ScoreHolderArgument`'s parsed result.
#[derive(Clone, Debug)]
pub enum Holders {
    Selector(Selector),
    /// `*`: every tracked holder where the command allows it.
    All,
    /// A name: an online player's, or a holder of its own (`#fake`).
    Name(String),
}

/// `OperationArgument`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Set,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Min,
    Max,
    Swap,
}

impl Op {
    const NAMES: [&'static str; 9] = ["=", "+=", "-=", "*=", "/=", "%=", "<", ">", "><"];
    const ALL: [Op; 9] = [Op::Set, Op::Add, Op::Sub, Op::Mul, Op::Div, Op::Mod, Op::Min, Op::Max, Op::Swap];

    /// `getSimpleOperation`'s arithmetic: Java's `int`s wrap, `/=` floors
    /// (`Mth.floorDiv`) and `%=` takes the divisor's sign (`Math.floorMod`).
    pub fn apply(self, a: i32, b: i32) -> Result<(i32, i32), String> {
        const DIV0: &str = "Cannot divide by zero";
        Ok(match self {
            Op::Set => (b, b),
            Op::Add => (a.wrapping_add(b), b),
            Op::Sub => (a.wrapping_sub(b), b),
            Op::Mul => (a.wrapping_mul(b), b),
            Op::Div => {
                if b == 0 {
                    return Err(DIV0.into());
                }
                let q = a.wrapping_div(b);
                let floor = if a.wrapping_rem(b) != 0 && ((a ^ b) < 0) { q.wrapping_sub(1) } else { q };
                (floor, b)
            }
            Op::Mod => {
                if b == 0 {
                    return Err(DIV0.into());
                }
                let r = a.wrapping_rem(b);
                (if r != 0 && ((r ^ b) < 0) { r + b } else { r }, b)
            }
            Op::Min => (a.min(b), b),
            Op::Max => (a.max(b), b),
            Op::Swap => (b, a),
        })
    }
}

/// `/team modify`'s options.
#[derive(Clone, Debug)]
pub enum TeamOption {
    DisplayName(Text),
    Color(Option<TeamColor>),
    FriendlyFire(bool),
    SeeFriendlyInvisibles(bool),
    NameTags(Visibility),
    DeathMessages(Visibility),
    Collision(CollisionRule),
    Prefix(Text),
    Suffix(Text),
}

/// `execute if score`'s test.
#[derive(Clone, Debug)]
pub enum ScoreTest {
    /// `<`, `<=`, `=`, `>`, `>=` against another score.
    Compare(Holders, String, &'static str, Holders, String),
    Matches(Holders, String, Range),
}

/// `execute store result|success score <targets> <objective>`.
#[derive(Clone, Debug)]
pub struct Store {
    pub result: bool,
    pub holders: Holders,
    pub objective: String,
}

/// Where a chain's result goes (`storeValue`'s callback): the holders,
/// resolved when the chain reached the `store`.
#[derive(Clone, Debug)]
pub struct StoreLink {
    pub result: bool,
    pub holders: Vec<String>,
    pub objective: String,
}

#[derive(Clone, Debug)]
pub enum ScoreCmd {
    ObjectivesList,
    ObjectivesAdd(String, Criterion, Option<Text>),
    ObjectivesRemove(String),
    ModifyDisplayName(String, Text),
    ModifyRender(String, RenderType),
    ModifyAutoUpdate(String, bool),
    ModifyFormat(String, Option<NumberFormat>),
    SetDisplay(DisplaySlot, Option<String>),
    PlayersList(Option<Holders>),
    Set(Holders, String, i32),
    Get(Holders, String),
    Add(Holders, String, i32),
    Remove(Holders, String, i32),
    Reset(Holders, Option<String>),
    Enable(Holders, String),
    DisplayName(Holders, String, Option<Text>),
    DisplayFormat(Holders, String, Option<NumberFormat>),
    Operation(Holders, String, Op, Holders, String),
    TeamList(Option<String>),
    TeamAdd(String, Option<Text>),
    TeamRemove(String),
    TeamEmpty(String),
    TeamJoin(String, Option<Holders>),
    TeamLeave(Holders),
    TeamModify(String, TeamOption),
    /// `/trigger <objective> [add|set <value>]`: `(set, value)`.
    Trigger(String, Option<(bool, i32)>),
}

// ---- Parsing ---------------------------------------------------------------

/// `ScoreHolderArgument.scoreHolder()` / `scoreHolders()`.
pub fn holders(r: &mut Reader, single: bool) -> Parse<Holders> {
    let at = r.at;
    let players = r.players;
    r.suggest(at, players.iter().map(String::as_str).chain(["*", "@a", "@e", "@n", "@p", "@r", "@s"]));
    if r.peek() == Some('@') {
        return Ok(Holders::Selector(Selector::parse(r, if single { ENTITY } else { ENTITIES })?));
    }
    let rest = r.rest();
    let end = rest.find(' ').unwrap_or(rest.len());
    r.at += end;
    match &rest[..end] {
        "" => r.incomplete(),
        "*" => Ok(Holders::All),
        name => Ok(Holders::Name(name.to_string())),
    }
}

/// `readUnquotedString` for an objective's or a team's name.
fn word(r: &mut Reader) -> Parse<String> {
    let w = r.unquoted();
    if w.is_empty() { r.incomplete() } else { Ok(w.to_string()) }
}

/// `ObjectiveCriteriaArgument`.
fn criterion(r: &mut Reader) -> Parse<Criterion> {
    let at = r.at;
    r.suggest(at, crate::scoreboard::custom_criteria());
    let rest = r.rest();
    let end = rest.find(' ').unwrap_or(rest.len());
    let name = &rest[..end];
    if name.is_empty() {
        return r.incomplete();
    }
    match Criterion::from_name(name) {
        Some(c) => {
            r.at += end;
            Ok(c)
        }
        None => r.error_at(at, format!("Unknown criterion '{name}'")),
    }
}

/// `ScoreboardSlotArgument`.
fn slot(r: &mut Reader) -> Parse<DisplaySlot> {
    let at = r.at;
    r.suggest(at, DisplaySlot::all().map(DisplaySlot::name));
    let name = r.unquoted();
    match DisplaySlot::from_name(name) {
        Some(s) => Ok(s),
        None if name.is_empty() => r.incomplete(),
        None => r.error_at(at, format!("Unknown display slot '{name}'")),
    }
}

/// `TeamColorArgument`.
fn color(r: &mut Reader) -> Parse<TeamColor> {
    let at = r.at;
    let name = r.unquoted();
    match TeamColor::from_name(name) {
        Some(c) => Ok(c),
        None if name.is_empty() => r.incomplete(),
        None => r.error_at(at, format!("Unknown color '{name}'")),
    }
}

/// `StyleArgument`: a style's keys as SNBT.
fn style(r: &mut Reader) -> Parse<crate::text::Style> {
    let at = r.at;
    if r.done() {
        return r.incomplete();
    }
    let (value, length) = match crate::agent::item_argument::snbt(r.rest()) {
        Ok(v) => v,
        Err(e) => return r.error_at(at, format!("Invalid style: {e}")),
    };
    let style = match super::text::style_of(&value) {
        Ok(s) => s,
        Err(e) => return r.error_at(at, format!("Invalid style: {e}")),
    };
    r.at += length;
    Ok(style)
}

/// `[blank | fixed <component> | styled <style>]`; nothing clears.
fn number_format(r: &mut Reader) -> Parse<Option<NumberFormat>> {
    if !r.more()? {
        return Ok(None);
    }
    Ok(Some(match r.literal(&["blank", "fixed", "styled"])? {
        "blank" => NumberFormat::Blank,
        "fixed" => {
            r.space()?;
            NumberFormat::Fixed(super::display::component(r)?)
        }
        _ => {
            r.space()?;
            NumberFormat::Styled(style(r)?)
        }
    }))
}

/// `/scoreboard`.
pub fn scoreboard(r: &mut Reader) -> Parse<ScoreCmd> {
    r.space()?;
    if r.literal(&["objectives", "players"])? == "objectives" {
        r.space()?;
        return Ok(match r.literal(&["add", "list", "modify", "remove", "setdisplay"])? {
            "list" => ScoreCmd::ObjectivesList,
            "add" => {
                r.space()?;
                let name = word(r)?;
                r.space()?;
                let criterion = criterion(r)?;
                let display = if r.more()? { Some(super::display::component(r)?) } else { None };
                ScoreCmd::ObjectivesAdd(name, criterion, display)
            }
            "remove" => {
                r.space()?;
                ScoreCmd::ObjectivesRemove(word(r)?)
            }
            "setdisplay" => {
                r.space()?;
                let slot = slot(r)?;
                ScoreCmd::SetDisplay(slot, if r.more()? { Some(word(r)?) } else { None })
            }
            _ => {
                r.space()?;
                let name = word(r)?;
                r.space()?;
                match r.literal(&["displayautoupdate", "displayname", "numberformat", "rendertype"])? {
                    "displayname" => {
                        r.space()?;
                        ScoreCmd::ModifyDisplayName(name, super::display::component(r)?)
                    }
                    "rendertype" => {
                        r.space()?;
                        let hearts = r.literal(&["hearts", "integer"])? == "hearts";
                        ScoreCmd::ModifyRender(name, if hearts { RenderType::Hearts } else { RenderType::Integer })
                    }
                    "displayautoupdate" => {
                        r.space()?;
                        ScoreCmd::ModifyAutoUpdate(name, r.bool()?)
                    }
                    _ => ScoreCmd::ModifyFormat(name, number_format(r)?),
                }
            }
        });
    }
    r.space()?;
    let what = r.literal(&["add", "display", "enable", "get", "list", "operation", "remove", "reset", "set"])?;
    if what == "list" {
        return Ok(ScoreCmd::PlayersList(if r.more()? { Some(holders(r, true)?) } else { None }));
    }
    r.space()?;
    if what == "display" {
        let name = r.literal(&["name", "numberformat"])? == "name";
        r.space()?;
        let targets = holders(r, false)?;
        r.space()?;
        let objective = word(r)?;
        if name {
            let display = if r.more()? { Some(super::display::component(r)?) } else { None };
            return Ok(ScoreCmd::DisplayName(targets, objective, display));
        }
        return Ok(ScoreCmd::DisplayFormat(targets, objective, number_format(r)?));
    }
    let targets = holders(r, what == "get")?;
    if what == "reset" {
        return Ok(ScoreCmd::Reset(targets, if r.more()? { Some(word(r)?) } else { None }));
    }
    r.space()?;
    let objective = word(r)?;
    Ok(match what {
        "get" => ScoreCmd::Get(targets, objective),
        "enable" => ScoreCmd::Enable(targets, objective),
        "set" => {
            r.space()?;
            ScoreCmd::Set(targets, objective, r.int(i32::MIN, i32::MAX)?)
        }
        "add" | "remove" => {
            r.space()?;
            let n = r.int(0, i32::MAX)?;
            if what == "add" { ScoreCmd::Add(targets, objective, n) } else { ScoreCmd::Remove(targets, objective, n) }
        }
        _ => {
            r.space()?;
            let at = r.at;
            r.suggest(at, Op::NAMES);
            let rest = r.rest();
            let end = rest.find(' ').unwrap_or(rest.len());
            let Some(i) = Op::NAMES.iter().position(|n| *n == &rest[..end]) else {
                return if end == 0 { r.incomplete() } else { r.error_at(at, "Invalid operation") };
            };
            r.at += end;
            r.space()?;
            let sources = holders(r, false)?;
            r.space()?;
            ScoreCmd::Operation(targets, objective, Op::ALL[i], sources, word(r)?)
        }
    })
}

/// `/team`.
pub fn team(r: &mut Reader) -> Parse<ScoreCmd> {
    r.space()?;
    let what = r.literal(&["add", "empty", "join", "leave", "list", "modify", "remove"])?;
    if what == "list" {
        return Ok(ScoreCmd::TeamList(if r.more()? { Some(word(r)?) } else { None }));
    }
    r.space()?;
    if what == "leave" {
        return Ok(ScoreCmd::TeamLeave(holders(r, false)?));
    }
    let name = word(r)?;
    Ok(match what {
        "add" => ScoreCmd::TeamAdd(name, if r.more()? { Some(super::display::component(r)?) } else { None }),
        "remove" => ScoreCmd::TeamRemove(name),
        "empty" => ScoreCmd::TeamEmpty(name),
        "join" => ScoreCmd::TeamJoin(name, if r.more()? { Some(holders(r, false)?) } else { None }),
        _ => {
            r.space()?;
            let options = [
                "collisionRule",
                "color",
                "deathMessageVisibility",
                "displayName",
                "friendlyFire",
                "nametagVisibility",
                "prefix",
                "seeFriendlyInvisibles",
                "suffix",
            ];
            let option = r.literal(&options)?;
            r.space()?;
            let visibility = |r: &mut Reader| -> Parse<Visibility> {
                let v = r.literal(&["always", "hideForOtherTeams", "hideForOwnTeam", "never"])?;
                Ok(Visibility::from_name(v).unwrap_or(Visibility::Always))
            };
            ScoreCmd::TeamModify(
                name,
                match option {
                    "displayName" => TeamOption::DisplayName(super::display::component(r)?),
                    "color" => {
                        let at = r.at;
                        r.suggest(at, TeamColor::ALL.into_iter().map(TeamColor::name).chain(["reset"]));
                        if r.rest().split(' ').next() == Some("reset") {
                            r.token();
                            TeamOption::Color(None)
                        } else {
                            TeamOption::Color(Some(color(r)?))
                        }
                    }
                    "friendlyFire" => TeamOption::FriendlyFire(r.bool()?),
                    "seeFriendlyInvisibles" => TeamOption::SeeFriendlyInvisibles(r.bool()?),
                    "nametagVisibility" => TeamOption::NameTags(visibility(r)?),
                    "deathMessageVisibility" => TeamOption::DeathMessages(visibility(r)?),
                    "collisionRule" => {
                        let v = r.literal(&["always", "never", "pushOtherTeams", "pushOwnTeam"])?;
                        TeamOption::Collision(CollisionRule::from_name(v).unwrap_or(CollisionRule::Always))
                    }
                    "prefix" => TeamOption::Prefix(super::display::component(r)?),
                    _ => TeamOption::Suffix(super::display::component(r)?),
                },
            )
        }
    })
}

/// `/trigger`.
pub fn trigger(r: &mut Reader) -> Parse<ScoreCmd> {
    r.space()?;
    let objective = word(r)?;
    if !r.more()? {
        return Ok(ScoreCmd::Trigger(objective, None));
    }
    let set = r.literal(&["add", "set"])? == "set";
    r.space()?;
    Ok(ScoreCmd::Trigger(objective, Some((set, r.int(i32::MIN, i32::MAX)?))))
}

/// `execute store (result|success) score <targets> <objective>`, after `store`.
pub fn store(r: &mut Reader) -> Parse<Store> {
    let result = r.literal(&["result", "success"])? == "result";
    r.space()?;
    // `data::store` hands over only the `score` form.
    r.literal(&["score"])?;
    r.space()?;
    let holders = holders(r, false)?;
    r.space()?;
    Ok(Store { result, holders, objective: word(r)? })
}

/// `execute if score …`, after `score`.
pub fn score_test(r: &mut Reader) -> Parse<ScoreTest> {
    let target = holders(r, true)?;
    r.space()?;
    let objective = word(r)?;
    r.space()?;
    let op = r.literal(&["<", "<=", "=", ">", ">=", "matches"])?;
    r.space()?;
    if op == "matches" {
        return Ok(ScoreTest::Matches(target, objective, Range::parse(r, true)?));
    }
    let source = holders(r, true)?;
    r.space()?;
    Ok(ScoreTest::Compare(target, objective, op, source, word(r)?))
}

// ---- Running ---------------------------------------------------------------

/// `CommandResponseTracker`.
#[derive(Default)]
struct Tracker {
    total: i32,
    count: usize,
    only: Option<String>,
    non_zero: usize,
    only_non_zero: Option<String>,
}

impl Tracker {
    fn track(&mut self, who: &str, value: i32) {
        self.total = self.total.wrapping_add(value);
        self.count += 1;
        self.only = (self.count == 1).then(|| who.to_string());
        if value != 0 {
            self.non_zero += 1;
            self.only_non_zero = (self.non_zero == 1).then(|| who.to_string());
        }
    }

    /// The one element and the count, for `ANY` or `NON_ZERO`.
    fn pick(&self, any: bool) -> (Option<&str>, usize) {
        if any { (self.only.as_deref(), self.count) } else { (self.only_non_zero.as_deref(), self.non_zero) }
    }
}

const READ_ONLY: &str = "is read-only";

impl Server<'_> {
    pub fn board(&self) -> &Scoreboard {
        self.scoreboard.as_deref().unwrap_or(&self.own_board)
    }

    pub fn board_mut(&mut self) -> &mut Scoreboard {
        match &mut self.scoreboard {
            Some(b) => b,
            None => &mut self.own_board,
        }
    }

    /// `getScoreboardName`: a player's name, or (v1.6 Track 5) another
    /// entity's UUID once it has one ([`crate::entity::holder`]); none for
    /// an entity without one, which holds no scores and is on no team.
    pub fn holder_name(&self, t: Target) -> Option<String> {
        match t {
            Target::Player(i) => Some(self.players[i].name.clone()),
            Target::Entity(l, k) => {
                self.levels[l].entities.target_uuid(k).filter(|u| u.is_some()).map(|u| u.to_string())
            }
        }
    }

    /// [`Server::holder_name`], giving the entity its UUID first if it has
    /// none (Java's entities always have one).
    pub fn holder_name_given(&mut self, t: Target) -> Option<String> {
        if let Target::Entity(l, k) = t {
            let (high, low) = (self.rng.next_u64(), self.rng.next_u64());
            if let Some(uuid) = self.levels[l].entities.target_uuid_mut(k)
                && !uuid.is_some()
            {
                *uuid = crate::entity::holder::Uuid::random(high, low);
            }
        }
        self.holder_name(t)
    }

    /// `getFeedbackDisplayName`: an online player's team-decorated name, a
    /// loaded entity's (v1.6 Track 5) for its UUID, or the holder's own text.
    fn shown(&self, holder: &str) -> String {
        if self.players.iter().any(|p| p.name == holder) {
            return self.board().decorated(holder).0;
        }
        if let Some(uuid) = crate::entity::holder::Uuid::parse(holder) {
            for (l, level) in self.levels.iter().enumerate() {
                if let Some(k) = level.entities.find_uuid(uuid) {
                    let name = self.name(Target::Entity(l, k));
                    return self.board().team_of(holder).map_or_else(|| name.clone(), |t| t.format_name(&name));
                }
            }
        }
        holder.to_string()
    }

    /// `ScoreHolderArgument.getNames`, `*` meaning the tracked holders
    /// where `wildcard` (`getNamesWithDefaultWildcard`).
    fn resolve(&mut self, holders: &Holders, source: &Source, wildcard: bool) -> Result<Vec<String>, String> {
        let found: Vec<String> = match holders {
            Holders::All => {
                let all = if wildcard { self.board().holders() } else { Vec::new() };
                if all.is_empty() {
                    return Err("No relevant score holders could be found".into());
                }
                all
            }
            Holders::Name(name) if name.starts_with('#') => vec![name.clone()],
            Holders::Name(name) => {
                let player = self.players.iter().find(|p| p.name.eq_ignore_ascii_case(name));
                vec![player.map_or_else(|| name.clone(), |p| p.name.clone())]
            }
            Holders::Selector(selector) => {
                self.spend(0)?;
                let targets = selector.find(self, source);
                targets.into_iter().filter_map(|t| self.holder_name_given(t)).collect()
            }
        };
        if found.is_empty() {
            return Err("No entity was found".into());
        }
        // v1.13 Track 7: a mod pays for what is done with each.
        self.mod_pays(|| 3 * found.len() as u64)?;
        Ok(found)
    }

    /// `ScoreHolderArgument.getName`.
    fn resolve_one(&mut self, holders: &Holders, source: &Source) -> Result<String, String> {
        Ok(self.resolve(holders, source, false)?.swap_remove(0))
    }

    /// `ObjectiveArgument.getObjective`, or `getWritableObjective`.
    fn objective(&self, name: &str, writable: bool) -> Result<crate::scoreboard::Objective, String> {
        let Some(o) = self.board().objective(name) else {
            return Err(format!("Unknown scoreboard objective '{name}'"));
        };
        if writable && o.criterion.read_only() {
            return Err(format!("Scoreboard objective '{name}' {READ_ONLY}"));
        }
        Ok(o.clone())
    }

    fn team_named(&self, name: &str) -> Result<crate::scoreboard::Team, String> {
        self.board().team(name).cloned().ok_or_else(|| format!("Unknown team '{name}'"))
    }

    /// A holder's display name, for `displayAutoUpdate`: an online player's.
    fn auto_name(&self, holder: &str) -> Option<Text> {
        self.players.iter().any(|p| p.name == holder).then(|| self.board().decorated_text(holder))
    }

    pub(crate) fn score_command(&mut self, source: &Source, cmd: &ScoreCmd) -> Result<i32, String> {
        self.score_room(cmd)?;
        match cmd {
            ScoreCmd::ObjectivesList => {
                let list: Vec<String> = self.board().objectives().iter().map(|o| o.formatted()).collect();
                if list.is_empty() {
                    self.answer("There are no objectives");
                } else {
                    self.answer(format!("There are {} objective(s): {}", list.len(), list.join(", ")));
                }
                Ok(list.len() as i32)
            }
            ScoreCmd::ObjectivesAdd(name, criterion, display) => {
                if self.board().objective(name).is_some() {
                    return Err("An objective already exists by that name".into());
                }
                if self.board().objectives().len() >= crate::scoreboard::MOST {
                    return Err("There are too many objectives".into());
                }
                let display = display.clone().unwrap_or_else(|| Text::plain(name.as_str()));
                self.board_mut().add_objective(name, *criterion, &display);
                self.say(format!("Created new objective [{display}]"));
                Ok(self.board().objectives().len() as i32)
            }
            ScoreCmd::ObjectivesRemove(name) => {
                let o = self.objective(name, false)?;
                self.board_mut().remove_objective(name);
                self.say(format!("Removed objective {}", o.formatted()));
                Ok(self.board().objectives().len() as i32)
            }
            ScoreCmd::ModifyDisplayName(name, display) => {
                let o = self.objective(name, false)?;
                if o.display_name != *display {
                    self.board_mut().objective_mut(name).expect("checked").display_name = display.clone();
                    self.say(format!("Changed the display name of {name} to [{display}]"));
                }
                Ok(0)
            }
            ScoreCmd::ModifyRender(name, render) => {
                let o = self.objective(name, false)?;
                if o.render != *render {
                    self.board_mut().objective_mut(name).expect("checked").render = *render;
                    self.say(format!("Changed the render type of objective {}", o.formatted()));
                }
                Ok(0)
            }
            ScoreCmd::ModifyAutoUpdate(name, on) => {
                let o = self.objective(name, false)?;
                if o.auto_update != *on {
                    self.board_mut().objective_mut(name).expect("checked").auto_update = *on;
                    let what = if *on { "Enabled" } else { "Disabled" };
                    self.say(format!("{what} display auto-update for objective {name}"));
                }
                Ok(0)
            }
            ScoreCmd::ModifyFormat(name, format) => {
                self.objective(name, false)?;
                self.board_mut().objective_mut(name).expect("checked").format = format.clone();
                self.say(match format {
                    Some(_) => format!("Changed default number format of objective {name}"),
                    None => format!("Cleared default number format of objective {name}"),
                });
                Ok(0)
            }
            ScoreCmd::SetDisplay(slot, None) => {
                if self.board().display(*slot).is_none() {
                    return Err("Nothing changed. That display slot is already empty".into());
                }
                self.board_mut().set_display(*slot, None);
                self.say(format!("Cleared any objectives in display slot {}", slot.name()));
                Ok(0)
            }
            ScoreCmd::SetDisplay(slot, Some(name)) => {
                let o = self.objective(name, false)?;
                if self.board().display(*slot).is_some_and(|d| d.name == *name) {
                    return Err("Nothing changed. That display slot is already showing that objective".into());
                }
                self.board_mut().set_display(*slot, Some(name));
                self.say(format!("Set display slot {} to show objective {}", slot.name(), o.display_name));
                Ok(0)
            }
            ScoreCmd::PlayersList(None) => {
                let all = self.board().holders();
                if all.is_empty() {
                    self.answer("There are no tracked entities");
                } else {
                    self.answer(format!("There are {} tracked entity/entities: {}", all.len(), all.join(", ")));
                }
                Ok(all.len() as i32)
            }
            ScoreCmd::PlayersList(Some(who)) => {
                let holder = self.resolve_one(who, source)?;
                let shown = self.shown(&holder);
                let lines: Vec<String> = self
                    .board()
                    .scores_of(&holder)
                    .iter()
                    .map(|(o, s)| format!("{}: {}", o.formatted(), s.value))
                    .collect();
                if lines.is_empty() {
                    self.answer(format!("{shown} has no scores to show"));
                } else {
                    self.answer(format!("{shown} has {} score(s):", lines.len()));
                    for line in &lines {
                        self.answer(line.clone());
                    }
                }
                Ok(lines.len() as i32)
            }
            ScoreCmd::Get(who, name) => {
                let holder = self.resolve_one(who, source)?;
                let o = self.objective(name, false)?;
                let shown = self.shown(&holder);
                let Some(score) = self.board().score(&holder, name) else {
                    return Err(format!("Can't get value of {name} for {shown}; none is set"));
                };
                let value = score.value;
                self.answer(format!("{shown} has {value} {}", o.formatted()));
                Ok(value)
            }
            ScoreCmd::Set(who, name, value) => {
                let holders = self.resolve(who, source, true)?;
                let o = self.objective(name, true)?;
                let mut tracker = Tracker::default();
                for h in &holders {
                    let auto = self.auto_name(h);
                    self.board_mut().set(h, name, *value, auto.as_ref());
                    tracker.track(h, *value);
                }
                let line = match tracker.pick(false) {
                    (Some(one), _) => format!("Set {} for {} to {value}", o.formatted(), self.shown(one)),
                    (None, n) => format!("Set {} for {n} entities to {value}", o.formatted()),
                };
                self.say(line);
                Ok(tracker.total)
            }
            ScoreCmd::Add(who, name, n) | ScoreCmd::Remove(who, name, n) => {
                let add = matches!(cmd, ScoreCmd::Add(..));
                let holders = self.resolve(who, source, true)?;
                let o = self.objective(name, true)?;
                let mut tracker = Tracker::default();
                for h in &holders {
                    let before = self.board().score(h, name).map_or(0, |s| s.value);
                    let now = if add { before.wrapping_add(*n) } else { before.wrapping_sub(*n) };
                    let auto = self.auto_name(h);
                    self.board_mut().set(h, name, now, auto.as_ref());
                    tracker.track(h, now);
                }
                let (verb, to) = if add { ("Added", "to") } else { ("Removed", "from") };
                let line = match tracker.pick(true) {
                    (Some(one), _) => {
                        format!("{verb} {n} {to} {} for {} (now {})", o.formatted(), self.shown(one), tracker.total)
                    }
                    (None, count) => format!("{verb} {n} {to} {} for {count} entities", o.formatted()),
                };
                self.say(line);
                Ok(tracker.total)
            }
            ScoreCmd::Reset(who, objective) => {
                let holders = self.resolve(who, source, true)?;
                let o = match objective {
                    Some(name) => Some(self.objective(name, false)?),
                    None => None,
                };
                let mut tracker = Tracker::default();
                for h in &holders {
                    match &o {
                        Some(o) => self.board_mut().reset(h, &o.name),
                        None => self.board_mut().reset_all(h),
                    }
                    tracker.track(h, 1);
                }
                let line = match (&o, tracker.pick(false)) {
                    (None, (Some(one), _)) => format!("Reset all scores for {}", self.shown(one)),
                    (None, (None, n)) => format!("Reset all scores for {n} entities"),
                    (Some(o), (Some(one), _)) => format!("Reset {} for {}", o.formatted(), self.shown(one)),
                    (Some(o), (None, n)) => format!("Reset {} for {n} entities", o.formatted()),
                };
                self.say(line);
                Ok(tracker.total)
            }
            ScoreCmd::Enable(who, name) => {
                let holders = self.resolve(who, source, true)?;
                let o = self.objective(name, false)?;
                if o.criterion != Criterion::Trigger {
                    return Err("Enable only works on trigger-objectives".into());
                }
                let mut tracker = Tracker::default();
                for h in &holders {
                    let score = self.board_mut().entry(h, name);
                    if score.locked {
                        score.locked = false;
                        tracker.track(h, 1);
                    }
                }
                let line = match tracker.pick(false) {
                    (_, 0) => return Err("Nothing changed. That trigger is already enabled".into()),
                    (Some(one), _) => format!("Enabled trigger {} for {}", o.formatted(), self.shown(one)),
                    (None, n) => format!("Enabled trigger {} for {n} entities", o.formatted()),
                };
                self.say(line);
                Ok(tracker.total)
            }
            ScoreCmd::DisplayName(who, name, display) => {
                let holders = self.resolve(who, source, true)?;
                let o = self.objective(name, false)?;
                let mut tracker = Tracker::default();
                for h in &holders {
                    self.board_mut().entry(h, name).display = display.clone();
                    tracker.track(h, 1);
                }
                let f = o.formatted();
                let line = match (display, tracker.pick(false)) {
                    (None, (Some(one), _)) => format!("Cleared display name for {} in {f}", self.shown(one)),
                    (None, (None, n)) => format!("Cleared display name for {n} entities in {f}"),
                    (Some(d), (Some(one), _)) => format!("Changed display name to {d} for {} in {f}", self.shown(one)),
                    (Some(d), (None, n)) => format!("Changed display name to {d} for {n} entities in {f}"),
                };
                self.say(line);
                Ok(tracker.total)
            }
            ScoreCmd::DisplayFormat(who, name, format) => {
                let holders = self.resolve(who, source, true)?;
                let o = self.objective(name, false)?;
                let mut tracker = Tracker::default();
                for h in &holders {
                    self.board_mut().entry(h, name).format = format.clone();
                    tracker.track(h, 1);
                }
                let (f, verb) = (o.formatted(), if format.is_some() { "Changed" } else { "Cleared" });
                let line = match tracker.pick(false) {
                    (Some(one), _) => format!("{verb} number format for {} in {f}", self.shown(one)),
                    (None, n) => format!("{verb} number format for {n} entities in {f}"),
                };
                self.say(line);
                Ok(tracker.total)
            }
            ScoreCmd::Operation(targets, target_objective, op, sources, source_objective) => {
                let targets = self.resolve(targets, source, true)?;
                let o = self.objective(target_objective, true)?;
                let sources = self.resolve(sources, source, true)?;
                let read_only_source = self.objective(source_objective, false)?.criterion.read_only();
                let mut tracker = Tracker::default();
                for t in &targets {
                    self.spend(sources.len() as u64)?;
                    self.mod_pays(|| 3 * sources.len() as u64)?;
                    for s in &sources {
                        let a = self.board_mut().entry(t, target_objective).value;
                        let b = self.board_mut().entry(s, source_objective).value;
                        let (a2, b2) = op.apply(a, b)?;
                        let auto = self.auto_name(t);
                        self.board_mut().set(t, target_objective, a2, auto.as_ref());
                        if *op == Op::Swap {
                            // Java's `ScoreAccess.set` throws on a read-only
                            // score after the target took its value, which
                            // the dispatcher reports as an unexpected error.
                            if read_only_source {
                                return Err("An unexpected error occurred trying to execute that command".into());
                            }
                            let auto = self.auto_name(s);
                            self.board_mut().set(s, source_objective, b2, auto.as_ref());
                        }
                    }
                    let value = self.board().score(t, target_objective).map_or(0, |s| s.value);
                    tracker.track(t, value);
                }
                let line = match tracker.pick(true) {
                    (Some(one), _) => format!("Set {} for {} to {}", o.formatted(), self.shown(one), tracker.total),
                    (None, n) => format!("Updated {} for {n} entities", o.formatted()),
                };
                self.say(line);
                Ok(tracker.total)
            }
            ScoreCmd::Trigger(name, change) => {
                let Some(Target::Player(i)) = source.entity else {
                    return Err("A player is required to run this command here".into());
                };
                let holder = self.players[i].name.clone();
                let o = self.objective(name, false)?;
                if o.criterion != Criterion::Trigger {
                    return Err("You can only trigger objectives that are 'trigger' type".into());
                }
                if self.board().score(&holder, name).is_none_or(|s| s.locked) {
                    return Err("You cannot trigger this objective yet".into());
                }
                let before = self.board().score(&holder, name).map_or(0, |s| s.value);
                let (value, line) = match change {
                    None => (before.wrapping_add(1), format!("Triggered {}", o.formatted())),
                    Some((false, n)) => {
                        (before.wrapping_add(*n), format!("Triggered {} (added {n} to value)", o.formatted()))
                    }
                    Some((true, n)) => (*n, format!("Triggered {} (set value to {n})", o.formatted())),
                };
                let auto = self.auto_name(&holder);
                let board = self.board_mut();
                board.set(&holder, name, value, auto.as_ref());
                board.entry(&holder, name).locked = true;
                self.say(line);
                Ok(value)
            }
            ScoreCmd::TeamList(None) => {
                let list: Vec<String> = self.board().teams().iter().map(|t| t.formatted()).collect();
                if list.is_empty() {
                    self.answer("There are no teams");
                } else {
                    self.answer(format!("There are {} team(s): {}", list.len(), list.join(", ")));
                }
                Ok(list.len() as i32)
            }
            ScoreCmd::TeamList(Some(name)) => {
                let team = self.team_named(name)?;
                if team.members.is_empty() {
                    self.answer(format!("There are no members on team {}", team.formatted()));
                } else {
                    let (n, list) = (team.members.len(), team.members.join(", "));
                    self.answer(format!("Team {} has {n} member(s): {list}", team.formatted()));
                }
                Ok(team.members.len() as i32)
            }
            ScoreCmd::TeamAdd(name, display) => {
                if self.board().team(name).is_some() {
                    return Err("A team already exists by that name".into());
                }
                if self.board().teams().len() >= crate::scoreboard::MOST {
                    return Err("There are too many teams".into());
                }
                let team = self.board_mut().add_team(name);
                if let Some(d) = display {
                    team.display_name = d.clone();
                }
                let line = format!("Created team {}", team.formatted());
                self.say(line);
                Ok(self.board().teams().len() as i32)
            }
            ScoreCmd::TeamRemove(name) => {
                let team = self.team_named(name)?;
                self.board_mut().remove_team(name);
                self.say(format!("Removed team {}", team.formatted()));
                Ok(self.board().teams().len() as i32)
            }
            ScoreCmd::TeamEmpty(name) => {
                let team = self.team_named(name)?;
                if team.members.is_empty() {
                    return Err("Nothing changed. That team is already empty".into());
                }
                for m in &team.members {
                    self.board_mut().leave(m);
                }
                self.say(format!("Removed {} member(s) from team {}", team.members.len(), team.formatted()));
                Ok(team.members.len() as i32)
            }
            ScoreCmd::TeamJoin(name, who) => {
                let team = self.team_named(name)?;
                let members = match who {
                    Some(who) => self.resolve(who, source, true)?,
                    None => match source.entity {
                        Some(t) => self.holder_name_given(t).into_iter().collect(),
                        None => return Err("An entity is required to run this command here".into()),
                    },
                };
                self.team_work(members.len())?;
                let mut tracker = Tracker::default();
                for m in &members {
                    let joined = self.board_mut().join(m, name);
                    tracker.track(m, i32::from(joined));
                }
                let line = match tracker.pick(false) {
                    (Some(one), _) => format!("Added {} to team {}", self.shown(one), team.formatted()),
                    (None, n) => format!("Added {n} members to team {}", team.formatted()),
                };
                self.say(line);
                Ok(tracker.total)
            }
            ScoreCmd::TeamLeave(who) => {
                let members = self.resolve(who, source, true)?;
                self.team_work(members.len())?;
                let mut tracker = Tracker::default();
                for m in &members {
                    let left = self.board_mut().leave(m);
                    tracker.track(m, i32::from(left));
                }
                let line = match tracker.pick(false) {
                    (Some(one), _) => format!("Removed {} from any team", self.shown(one)),
                    (None, n) => format!("Removed {n} members from any team"),
                };
                self.say(line);
                Ok(tracker.total)
            }
            ScoreCmd::TeamModify(name, option) => self.modify_team(name, option),
        }
    }

    fn modify_team(&mut self, name: &str, option: &TeamOption) -> Result<i32, String> {
        let team = self.team_named(name)?;
        let f = team.formatted();
        let board = self.board_mut();
        let t = board.team_mut(name).expect("checked");
        let line = match option {
            TeamOption::DisplayName(d) => {
                if t.display_name == *d {
                    return Err("Nothing changed. That team already has that name".into());
                }
                t.display_name = d.clone();
                format!("Updated the name of team {}", t.formatted())
            }
            TeamOption::Color(c) => {
                if t.color == *c {
                    return Err("Nothing changed. That team already has that color".into());
                }
                t.color = *c;
                match c {
                    Some(c) => format!("Updated the color for team {f} to {}", c.name()),
                    None => format!("Cleared the color for team {f}"),
                }
            }
            TeamOption::FriendlyFire(on) => {
                if t.friendly_fire == *on {
                    let state = if *on { "enabled" } else { "disabled" };
                    return Err(format!("Nothing changed. Friendly fire is already {state} for that team"));
                }
                t.friendly_fire = *on;
                format!("{} friendly fire for team {f}", if *on { "Enabled" } else { "Disabled" })
            }
            TeamOption::SeeFriendlyInvisibles(on) => {
                if t.see_friendly_invisibles == *on {
                    return Err(if *on {
                        "Nothing changed. That team can already see invisible teammates"
                    } else {
                        "Nothing changed. That team already can't see invisible teammates"
                    }
                    .into());
                }
                t.see_friendly_invisibles = *on;
                if *on {
                    format!("Team {f} can now see invisible teammates")
                } else {
                    format!("Team {f} can no longer see invisible teammates")
                }
            }
            TeamOption::NameTags(v) => {
                if t.name_tags == *v {
                    return Err("Nothing changed. Nametag visibility is already that value".into());
                }
                t.name_tags = *v;
                format!("Nametag visibility for team {f} is now \"{}\"", v.label())
            }
            TeamOption::DeathMessages(v) => {
                if t.death_messages == *v {
                    return Err("Nothing changed. Death message visibility is already that value".into());
                }
                t.death_messages = *v;
                format!("Death message visibility for team {f} is now \"{}\"", v.label())
            }
            TeamOption::Collision(c) => {
                if t.collision == *c {
                    return Err("Nothing changed. Collision rule is already that value".into());
                }
                t.collision = *c;
                format!("Collision rule for team {f} is now \"{}\"", c.label())
            }
            TeamOption::Prefix(p) => {
                t.prefix = p.clone();
                self.answer(format!("Team prefix set to {p}"));
                return Ok(1);
            }
            TeamOption::Suffix(s) => {
                t.suffix = s.clone();
                self.answer(format!("Team suffix set to {s}"));
                return Ok(1);
            }
        };
        self.say(line);
        Ok(0)
    }

    /// `checkScore`: a missing score fails the test.
    pub(super) fn check_score(&mut self, s: &Source, test: &ScoreTest) -> Result<bool, String> {
        match test {
            ScoreTest::Matches(target, objective, range) => {
                let holder = self.resolve_one(target, s)?;
                self.objective(objective, false)?;
                Ok(self.board().score(&holder, objective).is_some_and(|v| range.has(f64::from(v.value))))
            }
            ScoreTest::Compare(target, target_objective, op, source, source_objective) => {
                let a = self.resolve_one(target, s)?;
                self.objective(target_objective, false)?;
                let b = self.resolve_one(source, s)?;
                self.objective(source_objective, false)?;
                let (Some(a), Some(b)) =
                    (self.board().score(&a, target_objective), self.board().score(&b, source_objective))
                else {
                    return Ok(false);
                };
                let (a, b) = (a.value, b.value);
                Ok(match *op {
                    "<" => a < b,
                    "<=" => a <= b,
                    "=" => a == b,
                    ">" => a > b,
                    _ => a >= b,
                })
            }
        }
    }

    /// `storeValue`'s modifier: the holders, found at this step.
    pub(super) fn store_link(&mut self, s: &Source, store: &Store) -> Result<StoreLink, String> {
        self.may_score(&store.holders, &store.objective)?;
        let holders = self.resolve(&store.holders, s, true)?;
        self.objective(&store.objective, false)?;
        Ok(StoreLink { result: store.result, holders, objective: store.objective.clone() })
    }

    /// `storeValue`'s callback. Java can't store into a read-only
    /// objective (it throws); nothing is stored there.
    pub(super) fn store(&mut self, link: &StoreLink, success: bool, result: i32) {
        let value = if link.result { result } else { i32::from(success) };
        if self.board().objective(&link.objective).is_none_or(|o| o.criterion.read_only()) {
            return;
        }
        for h in &link.holders {
            let auto = self.auto_name(h);
            self.board_mut().set(h, &link.objective, value, auto.as_ref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Op;

    #[test]
    fn operations_follow_java_int_arithmetic() {
        assert_eq!(Op::Mod.apply(-7, 3), Ok((2, 3)));
        assert_eq!(Op::Mod.apply(7, -3), Ok((-2, -3)));
        assert_eq!(Op::Mod.apply(i32::MIN, -1), Ok((0, -1)));
        assert_eq!(Op::Div.apply(-7, 2), Ok((-4, 2)));
        assert_eq!(Op::Div.apply(7, -2), Ok((-4, -2)));
        assert_eq!(Op::Div.apply(i32::MIN, -1), Ok((i32::MIN, -1)));
        assert_eq!(Op::Add.apply(i32::MAX, 1), Ok((i32::MIN, 1)));
        assert_eq!(Op::Mul.apply(65536, 65536), Ok((0, 65536)));
        assert_eq!(Op::Swap.apply(1, 2), Ok((2, 1)));
        assert_eq!(Op::Div.apply(1, 0), Err("Cannot divide by zero".into()));
        assert_eq!(Op::Mod.apply(1, 0), Err("Cannot divide by zero".into()));
    }
}
