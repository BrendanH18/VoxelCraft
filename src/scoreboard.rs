//! v1.5 Track 2: Java 26.3's scoreboard (`net.minecraft.world.scores`):
//! objectives and their criteria, scores, display slots and teams, saved
//! with the world.
//!
//! Commands change it through [`crate::commands`] (`/scoreboard`, `/team`,
//! `/trigger`, `/execute … score`); the running game drives the criteria
//! ([`Scoreboard::track`]) and reads the teams for friendly fire, collision,
//! name tags and death messages. v1.8 Track 5: display names, prefixes,
//! suffixes and number formats are styled [`Text`], saved as Java's
//! component JSON (a plain name is still a plain string).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde_json::{Map, Value, json};

use crate::session::PlayerSession;
use crate::session::stats::{Custom, Stats, Type};
use crate::text::{Style, Text};

/// `TeamColor` (and `ChatFormatting`'s sixteen colours), in id order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TeamColor {
    Black,
    DarkBlue,
    DarkGreen,
    DarkAqua,
    DarkRed,
    DarkPurple,
    Gold,
    Gray,
    DarkGray,
    Blue,
    Green,
    Aqua,
    Red,
    LightPurple,
    Yellow,
    White,
}

impl TeamColor {
    pub const ALL: [TeamColor; 16] = [
        TeamColor::Black,
        TeamColor::DarkBlue,
        TeamColor::DarkGreen,
        TeamColor::DarkAqua,
        TeamColor::DarkRed,
        TeamColor::DarkPurple,
        TeamColor::Gold,
        TeamColor::Gray,
        TeamColor::DarkGray,
        TeamColor::Blue,
        TeamColor::Green,
        TeamColor::Aqua,
        TeamColor::Red,
        TeamColor::LightPurple,
        TeamColor::Yellow,
        TeamColor::White,
    ];

    pub fn name(self) -> &'static str {
        [
            "black",
            "dark_blue",
            "dark_green",
            "dark_aqua",
            "dark_red",
            "dark_purple",
            "gold",
            "gray",
            "dark_gray",
            "blue",
            "green",
            "aqua",
            "red",
            "light_purple",
            "yellow",
            "white",
        ][self as usize]
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.name() == name)
    }

    /// The colour as a text style.
    pub fn style(self) -> Style {
        Style::color(self.rgb())
    }

    /// `TextColor`'s value (`ChatFormatting`'s colour).
    pub fn rgb(self) -> u32 {
        [
            0x000000, 0x0000AA, 0x00AA00, 0x00AAAA, 0xAA0000, 0xAA00AA, 0xFFAA00, 0xAAAAAA, 0x555555, 0x5555FF,
            0x55FF55, 0x55FFFF, 0xFF5555, 0xFF55FF, 0xFFFF55, 0xFFFFFF,
        ][self as usize]
    }
}

/// An `0xRRGGBB` colour as the UI's floats.
pub fn rgba(rgb: u32, alpha: f32) -> [f32; 4] {
    let c = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    [c(16), c(8), c(0), alpha]
}

/// `Team.Visibility`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visibility {
    Always,
    Never,
    HideForOtherTeams,
    HideForOwnTeam,
}

impl Visibility {
    pub const ALL: [Visibility; 4] =
        [Visibility::Always, Visibility::Never, Visibility::HideForOtherTeams, Visibility::HideForOwnTeam];

    pub fn name(self) -> &'static str {
        ["always", "never", "hideForOtherTeams", "hideForOwnTeam"][self as usize]
    }

    /// `team.visibility.*` in English.
    pub fn label(self) -> &'static str {
        ["Always", "Never", "Hide for other teams", "Hide for own team"][self as usize]
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == name)
    }
}

/// `Team.CollisionRule`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollisionRule {
    Always,
    Never,
    PushOtherTeams,
    PushOwnTeam,
}

impl CollisionRule {
    pub const ALL: [CollisionRule; 4] =
        [CollisionRule::Always, CollisionRule::Never, CollisionRule::PushOtherTeams, CollisionRule::PushOwnTeam];

    pub fn name(self) -> &'static str {
        ["always", "never", "pushOtherTeams", "pushOwnTeam"][self as usize]
    }

    /// `team.collision.*` in English.
    pub fn label(self) -> &'static str {
        ["Always", "Never", "Push other teams", "Push own team"][self as usize]
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.name() == name)
    }
}

/// `ObjectiveCriteria.RenderType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderType {
    Integer,
    Hearts,
}

impl RenderType {
    pub fn name(self) -> &'static str {
        match self {
            RenderType::Integer => "integer",
            RenderType::Hearts => "hearts",
        }
    }

    /// `RenderType.byId`: unknown ids are `integer`.
    pub fn from_name(name: &str) -> Self {
        if name == "hearts" { RenderType::Hearts } else { RenderType::Integer }
    }
}

/// `DisplaySlot`: the list, the sidebar, below names, and a sidebar for each
/// team colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DisplaySlot {
    List,
    Sidebar,
    BelowName,
    Team(TeamColor),
}

impl DisplaySlot {
    pub const COUNT: usize = 19;

    pub fn all() -> impl Iterator<Item = DisplaySlot> {
        [DisplaySlot::List, DisplaySlot::Sidebar, DisplaySlot::BelowName]
            .into_iter()
            .chain(TeamColor::ALL.into_iter().map(DisplaySlot::Team))
    }

    /// `DisplaySlot.id`.
    pub fn index(self) -> usize {
        match self {
            DisplaySlot::List => 0,
            DisplaySlot::Sidebar => 1,
            DisplaySlot::BelowName => 2,
            DisplaySlot::Team(c) => 3 + c as usize,
        }
    }

    pub fn name(self) -> String {
        match self {
            DisplaySlot::List => "list".into(),
            DisplaySlot::Sidebar => "sidebar".into(),
            DisplaySlot::BelowName => "below_name".into(),
            DisplaySlot::Team(c) => format!("sidebar.team.{}", c.name()),
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::all().find(|s| s.name() == name)
    }
}

/// A statistic as a criterion: a custom statistic, or a type and the
/// registry entry it counts (`Stat<T>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct StatCriterion {
    /// `None` for `minecraft.custom`, whose index is the [`Custom`]'s.
    pub kind: Option<Type>,
    pub index: u16,
}

impl StatCriterion {
    /// The player's count of it.
    pub fn value(self, stats: &Stats) -> u32 {
        match self.kind {
            None => Custom::ALL.get(usize::from(self.index)).map_or(0, |&c| stats.get(c)),
            Some(kind) => stats.counted(kind, self.index),
        }
    }

    /// `Stat.buildName`: `minecraft.mined:minecraft.stone`.
    pub fn name(self) -> String {
        match self.kind {
            None => format!("minecraft.custom:minecraft.{}", Custom::ALL[usize::from(self.index)].id()),
            Some(kind) => format!("minecraft.{}:minecraft.{}", kind.id(), kind.name(self.index)),
        }
    }

    /// `ObjectiveCriteria.byName`'s statistic half: `type:value`, each an
    /// identifier with `.` for its namespace separator.
    fn parse(name: &str) -> Option<Self> {
        let (kind, value) = name.split_once(':')?;
        let path = |id: &str| -> Option<String> {
            match id.split_once('.') {
                Some(("minecraft" | "", path)) => Some(path.to_string()),
                Some(_) => None,
                None => Some(id.to_string()),
            }
        };
        let (kind, value) = (path(kind)?, path(value)?);
        if kind == "custom" {
            let stat = Custom::ALL.iter().position(|c| c.id() == value)?;
            return Some(Self { kind: None, index: stat as u16 });
        }
        let kind = Type::ALL.into_iter().find(|t| t.id() == kind)?;
        Some(Self { kind: Some(kind), index: kind.find(&value)? })
    }
}

/// `ObjectiveCriteria`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Criterion {
    Dummy,
    Trigger,
    DeathCount,
    PlayerKillCount,
    TotalKillCount,
    Health,
    Food,
    Air,
    Armor,
    Xp,
    Level,
    TeamKill(TeamColor),
    KilledByTeam(TeamColor),
    Stat(StatCriterion),
}

/// The criteria with names of their own, as `getCustomCriteriaNames` lists
/// them for suggestions.
pub fn custom_criteria() -> impl Iterator<Item = String> {
    [
        "dummy",
        "trigger",
        "deathCount",
        "playerKillCount",
        "totalKillCount",
        "health",
        "food",
        "air",
        "armor",
        "xp",
        "level",
    ]
    .into_iter()
    .map(String::from)
    .chain(TeamColor::ALL.into_iter().map(|c| format!("teamkill.{}", c.name())))
    .chain(TeamColor::ALL.into_iter().map(|c| format!("killedByTeam.{}", c.name())))
}

impl Criterion {
    pub fn name(self) -> String {
        match self {
            Criterion::Dummy => "dummy".into(),
            Criterion::Trigger => "trigger".into(),
            Criterion::DeathCount => "deathCount".into(),
            Criterion::PlayerKillCount => "playerKillCount".into(),
            Criterion::TotalKillCount => "totalKillCount".into(),
            Criterion::Health => "health".into(),
            Criterion::Food => "food".into(),
            Criterion::Air => "air".into(),
            Criterion::Armor => "armor".into(),
            Criterion::Xp => "xp".into(),
            Criterion::Level => "level".into(),
            Criterion::TeamKill(c) => format!("teamkill.{}", c.name()),
            Criterion::KilledByTeam(c) => format!("killedByTeam.{}", c.name()),
            Criterion::Stat(s) => s.name(),
        }
    }

    /// `ObjectiveCriteria.byName`.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "dummy" => Criterion::Dummy,
            "trigger" => Criterion::Trigger,
            "deathCount" => Criterion::DeathCount,
            "playerKillCount" => Criterion::PlayerKillCount,
            "totalKillCount" => Criterion::TotalKillCount,
            "health" => Criterion::Health,
            "food" => Criterion::Food,
            "air" => Criterion::Air,
            "armor" => Criterion::Armor,
            "xp" => Criterion::Xp,
            "level" => Criterion::Level,
            _ => {
                if let Some(c) = name.strip_prefix("teamkill.").and_then(TeamColor::from_name) {
                    return Some(Criterion::TeamKill(c));
                }
                if let Some(c) = name.strip_prefix("killedByTeam.").and_then(TeamColor::from_name) {
                    return Some(Criterion::KilledByTeam(c));
                }
                return StatCriterion::parse(name).map(Criterion::Stat);
            }
        })
    }

    /// `isReadOnly`: commands can't change these scores.
    pub fn read_only(self) -> bool {
        matches!(
            self,
            Criterion::Health | Criterion::Food | Criterion::Air | Criterion::Armor | Criterion::Xp | Criterion::Level
        )
    }

    pub fn default_render(self) -> RenderType {
        if self == Criterion::Health { RenderType::Hearts } else { RenderType::Integer }
    }
}

/// `NumberFormat`: how a score's value shows. v1.8 Track 5: a fixed
/// format is styled text and a styled one keeps its whole style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NumberFormat {
    Blank,
    Fixed(Text),
    /// `StyledFormat`.
    Styled(Style),
}

const fn only_color(rgb: Option<u32>) -> Style {
    Style {
        color: rgb,
        shadow_color: None,
        bold: None,
        italic: None,
        underlined: None,
        strikethrough: None,
        obfuscated: None,
        click: None,
        hover: None,
        insertion: None,
        font: None,
    }
}

/// `StyledFormat.SIDEBAR_DEFAULT`: red.
pub static SIDEBAR_DEFAULT: NumberFormat = NumberFormat::Styled(only_color(Some(0xFF5555)));
/// `StyledFormat.PLAYER_LIST_DEFAULT`: yellow.
pub static PLAYER_LIST_DEFAULT: NumberFormat = NumberFormat::Styled(only_color(Some(0xFFFF55)));
/// `StyledFormat.NO_STYLE`.
pub static NO_STYLE: NumberFormat = NumberFormat::Styled(only_color(None));

/// A text colour by `ChatFormatting` name or `#RRGGBB` (`TextColor.parseColor`).
pub fn parse_color(text: &str) -> Option<u32> {
    if let Some(hex) = text.strip_prefix('#') {
        return (hex.len() == 6).then(|| u32::from_str_radix(hex, 16).ok()).flatten();
    }
    TeamColor::from_name(text).map(TeamColor::rgb)
}

impl NumberFormat {
    /// A styled format of one colour (`0xRRGGBB`), none for no style.
    pub fn colored(rgb: Option<u32>) -> Self {
        NumberFormat::Styled(only_color(rgb))
    }

    /// `format(value)`: the plain text and its colour.
    pub fn format(&self, value: i32) -> (String, Option<u32>) {
        match self {
            NumberFormat::Blank => (String::new(), None),
            NumberFormat::Fixed(text) => (text.to_string(), None),
            NumberFormat::Styled(style) => (value.to_string(), style.color),
        }
    }

    /// `format(value)`: nothing, the fixed text, or the number in the style.
    pub fn format_text(&self, value: i32) -> Text {
        match self {
            NumberFormat::Blank => Text::new(),
            NumberFormat::Fixed(text) => text.clone(),
            NumberFormat::Styled(style) => Text::styled(&value.to_string(), style.clone()),
        }
    }

    /// `NumberFormatTypes.CODEC`.
    pub fn to_json(&self) -> Value {
        match self {
            NumberFormat::Blank => json!({"type": "blank"}),
            NumberFormat::Fixed(text) => json!({"type": "fixed", "value": crate::text::to_json(text)}),
            NumberFormat::Styled(style) => {
                let mut o = Map::new();
                style.write_json(&mut o);
                json!({"type": "styled", "style": o})
            }
        }
    }

    pub fn from_json(v: &Value) -> Option<Self> {
        Some(match v["type"].as_str()? {
            "blank" => NumberFormat::Blank,
            "fixed" => NumberFormat::Fixed(text_of(&v["value"])),
            "styled" => {
                // A style is a component's keys without its content.
                let mut o = v["style"].as_object().cloned().unwrap_or_default();
                o.insert("text".into(), json!("x"));
                let style = crate::text::from_json(&Value::Object(o)).map(|t| t.style_at(0).clone());
                NumberFormat::Styled(style.unwrap_or_default())
            }
            _ => return None,
        })
    }
}

/// A saved component as styled text (`ComponentSerialization.CODEC`);
/// empty when it doesn't read.
fn text_of(v: &Value) -> Text {
    crate::text::from_saved(v)
}

/// `Objective`.
#[derive(Clone, Debug, PartialEq)]
pub struct Objective {
    pub name: String,
    pub criterion: Criterion,
    pub display_name: Text,
    pub render: RenderType,
    /// `displayAutoUpdate`: a score set for an entity takes its name.
    pub auto_update: bool,
    pub format: Option<NumberFormat>,
}

impl Objective {
    /// `getFormattedDisplayName`: the display name in square brackets.
    pub fn formatted(&self) -> String {
        format!("[{}]", self.display_name)
    }

    /// `getFormattedDisplayName` with its styles: the brackets carry a
    /// hover text of the objective's name (`createFormattedDisplayName`).
    pub fn formatted_text(&self) -> Text {
        let hover = Style::default().with_hover(crate::text::HoverEvent::ShowText(Text::plain(self.name.as_str())));
        Text::translate("[%s]", std::slice::from_ref(&self.display_name), &hover)
    }

    pub fn format_or<'a>(&'a self, default: &'a NumberFormat) -> &'a NumberFormat {
        self.format.as_ref().unwrap_or(default)
    }
}

/// `Score`.
#[derive(Clone, Debug, PartialEq)]
pub struct Score {
    pub value: i32,
    /// A trigger objective's score accepts `/trigger` only while unlocked.
    pub locked: bool,
    /// `display`: the name shown for its holder instead of theirs.
    pub display: Option<Text>,
    pub format: Option<NumberFormat>,
}

impl Default for Score {
    /// `new Score()`: 0, locked.
    fn default() -> Self {
        Self { value: 0, locked: true, display: None, format: None }
    }
}

/// `PlayerTeam`.
#[derive(Clone, Debug, PartialEq)]
pub struct Team {
    pub name: String,
    pub display_name: Text,
    pub color: Option<TeamColor>,
    pub prefix: Text,
    pub suffix: Text,
    pub friendly_fire: bool,
    pub see_friendly_invisibles: bool,
    pub name_tags: Visibility,
    pub death_messages: Visibility,
    pub collision: CollisionRule,
    /// Members in the order they joined (Java's is a hash set).
    pub members: Vec<String>,
}

impl Team {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            display_name: Text::plain(name),
            color: None,
            prefix: Text::new(),
            suffix: Text::new(),
            friendly_fire: true,
            see_friendly_invisibles: true,
            name_tags: Visibility::Always,
            death_messages: Visibility::Always,
            collision: CollisionRule::Always,
            members: Vec::new(),
        }
    }

    /// `getFormattedDisplayName`.
    pub fn formatted(&self) -> String {
        format!("[{}]", self.display_name)
    }

    /// `getFormattedName`: prefix, name and suffix.
    pub fn format_name(&self, name: &str) -> String {
        format!("{}{name}{}", self.prefix, self.suffix)
    }

    /// `applyColor`: the team's colour or format under `text`'s own styles
    /// (none for a team without one, Java's `RESET`).
    fn apply_color(&self, text: &Text) -> Text {
        match self.color {
            Some(c) => text.under(&c.style()),
            None => text.clone(),
        }
    }

    /// `getFormattedName` with its styles: prefix, name and suffix, in the
    /// team's colour where they have none of their own.
    pub fn format_name_text(&self, name: &Text) -> Text {
        let mut out = self.prefix.clone();
        out.append(name);
        out.append(&self.suffix);
        self.apply_color(&out)
    }

    /// `getFormattedDisplayName` with its styles: the display name in
    /// square brackets and the team's colour, with the team's name as its
    /// insertion and hover text (`displayNameStyle`).
    pub fn formatted_text(&self) -> Text {
        let own = Style::default()
            .with_insertion(&self.name)
            .with_hover(crate::text::HoverEvent::ShowText(Text::plain(self.name.as_str())));
        let name = self.display_name.under(&own);
        self.apply_color(&Text::translate("[%s]", &[name], &crate::text::EMPTY))
    }
}

/// What [`Scoreboard::track`] remembers of a player between ticks (not
/// saved: `ServerPlayer`'s `lastRecorded…` fields start over with each
/// player object, and statistics are compared with the last tick's).
#[derive(Clone, Debug, Default)]
struct Watched {
    respawns: u32,
    /// Health (with absorption), food, air, armor, experience and level as
    /// last recorded; `i32::MIN` before the first.
    last: [i32; 6],
    /// Each statistic criterion's count when last compared.
    stats: BTreeMap<StatCriterion, u32>,
    deaths: u32,
    mob_kills: u32,
    player_kills: u32,
    /// v1.6 Track 5: objectives added since the last comparison, which the
    /// counts gained before they existed don't reach.
    added: Vec<String>,
}

/// One player for [`Scoreboard::track`].
pub struct Tracked<'a> {
    pub name: &'a str,
    pub session: &'a PlayerSession,
}

/// `Scoreboard`.
#[derive(Clone, Debug, Default)]
pub struct Scoreboard {
    /// In the order they were added.
    objectives: Vec<Objective>,
    /// Holder, then objective name.
    scores: BTreeMap<String, BTreeMap<String, Score>>,
    display: [Option<String>; DisplaySlot::COUNT],
    /// In the order they were added.
    teams: Vec<Team>,
    /// Holder to team name.
    team_of: BTreeMap<String, String>,
    /// Counts changes, for LAN guests' copies.
    pub revision: u64,
    watched: HashMap<String, Watched>,
    /// v1.6 Track 5: entity holders (UUIDs) last seen kept by a level, not
    /// saved: [`Scoreboard::forget_removed`] drops those that went.
    kept_entities: BTreeSet<String>,
}

impl PartialEq for Scoreboard {
    fn eq(&self, other: &Self) -> bool {
        self.objectives == other.objectives
            && self.scores == other.scores
            && self.display == other.display
            && self.teams == other.teams
            && self.team_of == other.team_of
    }
}

/// The most objectives, teams and score holders a world keeps: bounded
/// work for the HUD and the save.
pub const MOST: usize = 4096;

impl Scoreboard {
    fn changed(&mut self) {
        self.revision = self.revision.wrapping_add(1);
    }

    pub fn is_empty(&self) -> bool {
        self.objectives.is_empty() && self.teams.is_empty() && self.scores.is_empty()
    }

    // ---- Objectives --------------------------------------------------------

    pub fn objectives(&self) -> &[Objective] {
        &self.objectives
    }

    pub fn objective(&self, name: &str) -> Option<&Objective> {
        self.objectives.iter().find(|o| o.name == name)
    }

    pub fn objective_mut(&mut self, name: &str) -> Option<&mut Objective> {
        self.changed();
        self.objectives.iter_mut().find(|o| o.name == name)
    }

    /// `addObjective` with the criterion's default render type.
    pub fn add_objective(&mut self, name: &str, criterion: Criterion, display_name: impl Into<Text>) {
        self.changed();
        self.objectives.push(Objective {
            name: name.to_string(),
            criterion,
            display_name: display_name.into(),
            render: criterion.default_render(),
            auto_update: false,
            format: None,
        });
        // A statistic's count so far isn't a score (`awardStat` adds only
        // what comes after). v1.6 Track 5: what the other objectives with
        // this criterion gained since the last comparison is still theirs.
        if let Criterion::Stat(_) = criterion {
            for w in self.watched.values_mut() {
                w.added.push(name.to_string());
            }
        }
    }

    /// `removeObjective`: out of every display slot and every holder's scores.
    pub fn remove_objective(&mut self, name: &str) {
        self.changed();
        self.objectives.retain(|o| o.name != name);
        for slot in &mut self.display {
            if slot.as_deref() == Some(name) {
                *slot = None;
            }
        }
        for scores in self.scores.values_mut() {
            scores.remove(name);
        }
        // `PlayerScores.remove` leaves an empty holder tracked.
    }

    pub fn display(&self, slot: DisplaySlot) -> Option<&Objective> {
        self.display[slot.index()].as_deref().and_then(|name| self.objective(name))
    }

    pub fn set_display(&mut self, slot: DisplaySlot, objective: Option<&str>) {
        self.changed();
        self.display[slot.index()] = objective.map(str::to_string);
    }

    // ---- Scores ------------------------------------------------------------

    pub fn score(&self, holder: &str, objective: &str) -> Option<&Score> {
        self.scores.get(holder)?.get(objective)
    }

    /// `getOrCreatePlayerScore`: a new score is 0 and locked.
    pub fn entry(&mut self, holder: &str, objective: &str) -> &mut Score {
        self.changed();
        if !self.scores.contains_key(holder) {
            self.scores.insert(holder.to_string(), BTreeMap::new());
        }
        let scores = self.scores.get_mut(holder).expect("just added");
        scores.entry(objective.to_string()).or_default()
    }

    /// `ScoreAccess.set`, with `displayAutoUpdate`'s name for a holder that
    /// has one (an entity's display name).
    pub fn set(&mut self, holder: &str, objective: &str, value: i32, display: Option<&Text>) {
        let auto = self.objective(objective).is_some_and(|o| o.auto_update);
        let score = self.entry(holder, objective);
        score.value = value;
        if auto && let Some(name) = display {
            score.display = Some(name.clone());
        }
    }

    /// v1.13 Track 7: how many holders are tracked, and how many scores
    /// they have together.
    pub fn counts(&self) -> (usize, usize) {
        (self.scores.len(), self.scores.values().map(BTreeMap::len).sum())
    }

    /// How many holders have a score, without counting the scores.
    pub fn holder_count(&self) -> usize {
        self.scores.len()
    }

    /// `getTrackedPlayers`: every holder with a score entry, sorted (Java's
    /// order is a hash map's).
    pub fn holders(&self) -> Vec<String> {
        self.scores.keys().cloned().collect()
    }

    /// `listPlayerScores(holder)`, in objective order.
    pub fn scores_of(&self, holder: &str) -> Vec<(&Objective, &Score)> {
        let Some(scores) = self.scores.get(holder) else { return Vec::new() };
        self.objectives.iter().filter_map(|o| Some((o, scores.get(&o.name)?))).collect()
    }

    /// `listPlayerScores(objective)`: each holder's score in it.
    pub fn entries(&self, objective: &str) -> Vec<(&str, &Score)> {
        self.scores.iter().filter_map(|(holder, s)| Some((holder.as_str(), s.get(objective)?))).collect()
    }

    /// v1.6 Track 5: the holders that name an entity by its UUID, among the
    /// scores and the teams' members.
    pub fn entity_holders(&self) -> Vec<String> {
        let mut names: Vec<String> = self.scores.keys().chain(self.team_of.keys()).cloned().collect();
        names.retain(|h| crate::entity::holder::Uuid::parse(h).is_some());
        names.sort_unstable();
        names.dedup();
        names
    }

    /// `Scoreboard.entityRemoved`: a destroyed entity (not a player)
    /// loses its scores and its team.
    pub fn entity_removed(&mut self, holder: &str) {
        if self.scores.contains_key(holder) {
            self.reset_all(holder);
        }
        self.leave(holder);
    }

    /// v1.6 Track 5: [`Scoreboard::entity_removed`] for every entity holder
    /// a level kept last time and keeps no longer (`onDestroyed`: killed or
    /// discarded). `kept` says whether some level still keeps an entity,
    /// loaded or stored; a holder no level has shown yet (its entity is in
    /// a dimension not loaded) is left alone.
    pub fn forget_removed(&mut self, kept: impl Fn(crate::entity::holder::Uuid) -> bool) {
        let holders = self.entity_holders();
        let mut gone = Vec::new();
        let mut seen = BTreeSet::new();
        for h in holders {
            let Some(uuid) = crate::entity::holder::Uuid::parse(&h) else { continue };
            if kept(uuid) {
                seen.insert(h);
            } else if self.kept_entities.contains(&h) {
                gone.push(h);
            }
        }
        self.kept_entities = seen;
        for h in gone {
            self.entity_removed(&h);
        }
    }

    /// `Entity.getTeamColor`: the holder's team colour, white on no team or
    /// a team without one.
    pub fn outline_rgb(&self, holder: &str) -> [u8; 3] {
        let rgb = self.team_of(holder).and_then(|t| t.color).map_or(0xFF_FFFF, TeamColor::rgb);
        [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]
    }

    /// v1.6 Track 5: [`Scoreboard::outline_rgb`] for every entity (by UUID)
    /// on a team with a colour.
    pub fn entity_outline_colors(&self) -> Vec<(crate::entity::holder::Uuid, [u8; 3])> {
        let on_coloured = self.team_of.iter().filter(|(_, team)| self.team(team).is_some_and(|t| t.color.is_some()));
        on_coloured
            .filter_map(|(holder, _)| Some((crate::entity::holder::Uuid::parse(holder)?, self.outline_rgb(holder))))
            .collect()
    }

    /// `resetAllPlayerScores`.
    pub fn reset_all(&mut self, holder: &str) {
        self.changed();
        self.scores.remove(holder);
    }

    /// `resetSinglePlayerScore`: a holder left with no scores stops being
    /// tracked.
    pub fn reset(&mut self, holder: &str, objective: &str) {
        self.changed();
        if let Some(scores) = self.scores.get_mut(holder) {
            scores.remove(objective);
            if scores.is_empty() {
                self.scores.remove(holder);
            }
        }
    }

    /// `forAllObjectives`: `f` on `holder`'s score in each objective with
    /// `criterion`, made writable.
    pub fn for_all(&mut self, criterion: Criterion, holder: &str, mut f: impl FnMut(&mut Score)) {
        let names: Vec<String> =
            self.objectives.iter().filter(|o| o.criterion == criterion).map(|o| o.name.clone()).collect();
        for name in names {
            f(self.entry(holder, &name));
        }
    }

    fn reset_for_all(&mut self, criterion: Criterion, holder: &str) {
        let names: Vec<String> =
            self.objectives.iter().filter(|o| o.criterion == criterion).map(|o| o.name.clone()).collect();
        for name in names {
            self.reset(holder, &name);
        }
    }

    // ---- Teams -------------------------------------------------------------

    pub fn teams(&self) -> &[Team] {
        &self.teams
    }

    pub fn team(&self, name: &str) -> Option<&Team> {
        self.teams.iter().find(|t| t.name == name)
    }

    pub fn team_mut(&mut self, name: &str) -> Option<&mut Team> {
        self.changed();
        self.teams.iter_mut().find(|t| t.name == name)
    }

    /// `addPlayerTeam`.
    pub fn add_team(&mut self, name: &str) -> &mut Team {
        self.changed();
        if let Some(i) = self.teams.iter().position(|t| t.name == name) {
            return &mut self.teams[i];
        }
        self.teams.push(Team::new(name));
        self.teams.last_mut().expect("just added")
    }

    /// `removePlayerTeam`.
    pub fn remove_team(&mut self, name: &str) {
        self.changed();
        self.teams.retain(|t| t.name != name);
        self.team_of.retain(|_, t| t != name);
    }

    /// `addPlayerToTeam`: leaves any team first; whether the team took them
    /// (always, as Java's set takes a member it has just lost).
    pub fn join(&mut self, holder: &str, team: &str) -> bool {
        self.leave(holder);
        let Some(t) = self.teams.iter_mut().find(|t| t.name == team) else { return false };
        t.members.push(holder.to_string());
        self.team_of.insert(holder.to_string(), team.to_string());
        self.changed();
        true
    }

    /// `removePlayerFromTeam`: whether they were on one.
    pub fn leave(&mut self, holder: &str) -> bool {
        let Some(team) = self.team_of.remove(holder) else { return false };
        if let Some(t) = self.teams.iter_mut().find(|t| t.name == team) {
            t.members.retain(|m| m != holder);
        }
        self.changed();
        true
    }

    /// `getPlayersTeam`.
    pub fn team_of(&self, holder: &str) -> Option<&Team> {
        self.team_of.get(holder).and_then(|t| self.team(t))
    }

    /// `Entity.doTeamsAllowDamage` from `target`'s side: whether `attacker`
    /// may hurt it (`Player.canHarmPlayer`).
    pub fn can_harm(&self, target: &str, attacker: &str) -> bool {
        match (self.team_of.get(target), self.team_of.get(attacker)) {
            (Some(a), Some(b)) if a == b => self.team(a).is_none_or(|t| t.friendly_fire),
            _ => true,
        }
    }

    /// The holder's team as its place among the teams, and whether it
    /// allows friendly fire ([`crate::entity::Target::team`]).
    pub fn team_key(&self, holder: &str) -> Option<(u16, bool)> {
        let name = self.team_of.get(holder)?;
        let i = self.teams.iter().position(|t| &t.name == name)?;
        Some((i as u16, self.teams[i].friendly_fire))
    }

    /// v1.10 Track 3: the team members that are entities (their holder is
    /// a UUID, [`crate::entity::holder`]), with their team's place among
    /// the teams, for the mobs' `getTeam`.
    pub fn entity_teams(&self) -> Vec<(crate::entity::holder::Uuid, u16)> {
        self.team_of
            .iter()
            .filter_map(|(holder, name)| {
                let uuid = crate::entity::holder::Uuid::parse(holder)?;
                let i = self.teams.iter().position(|t| &t.name == name)?;
                Some((uuid, i as u16))
            })
            .collect()
    }

    /// `Entity.isAlliedTo` between two holders: on the same team.
    pub fn allied(&self, a: &str, b: &str) -> bool {
        a == b || self.team_of.get(a).is_some_and(|t| self.team_of.get(b) == Some(t))
    }

    /// `PlayerTeam.formatNameForTeam`: a holder's name with its team's
    /// prefix and suffix, and the team's colour.
    pub fn decorated(&self, holder: &str) -> (String, Option<u32>) {
        match self.team_of(holder) {
            Some(t) => (t.format_name(holder), t.color.map(TeamColor::rgb)),
            None => (holder.to_string(), None),
        }
    }

    /// `PlayerTeam.formatNameForTeam` with its styles.
    pub fn decorated_text(&self, holder: &str) -> Text {
        match self.team_of(holder) {
            Some(t) => t.format_name_text(&Text::plain(holder)),
            None => Text::plain(holder),
        }
    }

    /// `EntitySelector.pushableBy` between two holders, either without a
    /// team (`None`): whether `pusher` pushes `pushed`.
    pub fn pushes(&self, pusher: Option<&str>, pushed: Option<&str>) -> bool {
        let team = |h: Option<&str>| h.and_then(|h| self.team_of.get(h));
        let rule = |h: Option<&str>| team(h).and_then(|t| self.team(t)).map_or(CollisionRule::Always, |t| t.collision);
        let (own, theirs) = (rule(pusher), rule(pushed));
        if own == CollisionRule::Never || theirs == CollisionRule::Never {
            return false;
        }
        let same = team(pusher).is_some() && team(pusher) == team(pushed);
        if (own == CollisionRule::PushOwnTeam || theirs == CollisionRule::PushOwnTeam) && same {
            return false;
        }
        own != CollisionRule::PushOtherTeams && theirs != CollisionRule::PushOtherTeams || same
    }

    // ---- Criteria ----------------------------------------------------------

    /// What `ServerPlayer.doTick`, `die`, `awardKillScore` and `awardStat`
    /// do to scores, for the players in play, once a game tick. Statistics
    /// are compared with the last tick's counts, so whatever counted them
    /// moves the criteria with them; a statistic set back (`resetStat`)
    /// resets its scores.
    pub fn track(&mut self, players: &[Tracked]) {
        self.watched.retain(|name, _| players.iter().any(|p| p.name == name));
        for p in players {
            self.track_player(p, players);
        }
    }

    /// v1.6 Track 5: [`Scoreboard::track`] for one player who is leaving
    /// play (`players` names everyone, for kill credit): what changed since
    /// the last tick (the `leave_game` count among it) still scores, as
    /// Java's `awardStat` scores at once, and the player is no longer
    /// watched.
    pub fn track_leaving(&mut self, name: &str, players: &[Tracked]) {
        if let Some(p) = players.iter().find(|p| p.name == name) {
            self.track_player(p, players);
        }
        self.watched.remove(name);
    }

    fn track_player(&mut self, p: &Tracked, players: &[Tracked]) {
        let stats: Vec<StatCriterion> = {
            let mut list: Vec<StatCriterion> = self
                .objectives
                .iter()
                .filter_map(|o| if let Criterion::Stat(s) = o.criterion { Some(s) } else { None })
                .collect();
            list.sort();
            list.dedup();
            list
        };
        let names: HashMap<crate::entity::PlayerId, &str> = players.iter().map(|p| (p.session.id, p.name)).collect();
        {
            let s = p.session;
            let counts = |stat: Custom| s.stats.get(stat);
            let mut w = self.watched.remove(p.name).unwrap_or_else(|| Watched {
                respawns: s.respawns,
                last: [i32::MIN; 6],
                stats: BTreeMap::new(),
                deaths: counts(Custom::Deaths),
                mob_kills: counts(Custom::MobKills),
                player_kills: counts(Custom::PlayerKills),
                added: Vec::new(),
            });
            // A respawn is a new `ServerPlayer`, which records afresh.
            // v1.6 Track 5: a death the respawn came before this tick still
            // has its killer (`die` credits it at once in Java).
            let mut credit = s.vitals.kill_credit();
            if w.respawns != s.respawns {
                w.respawns = s.respawns;
                w.last = [i32::MIN; 6];
                credit = s.death_credit;
            }
            let v = &s.vitals;
            let now = [
                (v.health + v.effects.absorption()).ceil() as i32,
                v.hunger.food.ceil() as i32,
                (v.air * 20.0).round() as i32,
                s.armor().0 as i32,
                v.xp.total.min(i32::MAX as u32) as i32,
                v.xp.level.min(i32::MAX as u32) as i32,
            ];
            let criteria =
                [Criterion::Health, Criterion::Food, Criterion::Air, Criterion::Armor, Criterion::Xp, Criterion::Level];
            for i in 0..6 {
                if now[i] != w.last[i] {
                    w.last[i] = now[i];
                    self.for_all(criteria[i], p.name, |score| score.value = now[i]);
                }
            }
            for &stat in &stats {
                let count = stat.value(&s.stats);
                let before = *w.stats.entry(stat).or_insert(count);
                if count < before {
                    self.reset_for_all(Criterion::Stat(stat), p.name);
                }
                let added = if count < before { count } else { count - before };
                if added > 0 {
                    let added = added.min(i32::MAX as u32) as i32;
                    let names: Vec<String> = self
                        .objectives
                        .iter()
                        .filter(|o| o.criterion == Criterion::Stat(stat) && !w.added.contains(&o.name))
                        .map(|o| o.name.clone())
                        .collect();
                    for name in names {
                        let score = self.entry(p.name, &name);
                        score.value = score.value.wrapping_add(added);
                    }
                }
                w.stats.insert(stat, count);
            }
            w.stats.retain(|k, _| stats.contains(k));
            w.added.clear();
            let deaths = counts(Custom::Deaths).saturating_sub(w.deaths);
            let mob_kills = counts(Custom::MobKills).saturating_sub(w.mob_kills);
            let player_kills = counts(Custom::PlayerKills).saturating_sub(w.player_kills);
            (w.deaths, w.mob_kills, w.player_kills) =
                (counts(Custom::Deaths), counts(Custom::MobKills), counts(Custom::PlayerKills));
            let add = |board: &mut Self, c: Criterion, holder: &str, n: u32| {
                if n > 0 {
                    board.for_all(c, holder, |score| score.value = score.value.wrapping_add(n as i32));
                }
            };
            add(self, Criterion::DeathCount, p.name, deaths);
            add(self, Criterion::PlayerKillCount, p.name, player_kills);
            add(self, Criterion::TotalKillCount, p.name, player_kills + mob_kills);
            // `handleTeamKill` both ways, for a death a player is credited with.
            if deaths > 0
                && let Some(crate::entity::trident::Owner::Player(id)) = credit
                && id != s.id
                && let Some(&killer) = names.get(&id)
            {
                if let Some(c) = self.team_of(p.name).and_then(|t| t.color) {
                    add(self, Criterion::TeamKill(c), killer, 1);
                }
                if let Some(c) = self.team_of(killer).and_then(|t| t.color) {
                    add(self, Criterion::KilledByTeam(c), p.name, 1);
                }
            }
            self.watched.insert(p.name.to_string(), w);
        }
    }

    // ---- Saving ------------------------------------------------------------

    /// `ScoreboardSaveData.Packed` as JSON, in Java's field names.
    pub fn to_json(&self) -> Value {
        let objectives: Vec<Value> = self
            .objectives
            .iter()
            .map(|o| {
                let mut v = json!({
                    "Name": o.name,
                    "CriteriaName": o.criterion.name(),
                    "DisplayName": crate::text::to_json(&o.display_name),
                    "RenderType": o.render.name(),
                    "display_auto_update": o.auto_update,
                });
                if let Some(f) = &o.format {
                    v["format"] = f.to_json();
                }
                v
            })
            .collect();
        let mut scores = Vec::new();
        for (holder, list) in &self.scores {
            for (objective, s) in list {
                let mut v = json!({"Name": holder, "Objective": objective, "Score": s.value});
                if s.locked {
                    v["Locked"] = json!(true);
                }
                if let Some(d) = &s.display {
                    v["display"] = crate::text::to_json(d);
                }
                if let Some(f) = &s.format {
                    v["format"] = f.to_json();
                }
                scores.push(v);
            }
        }
        let mut slots = Map::new();
        for slot in DisplaySlot::all() {
            if let Some(name) = &self.display[slot.index()] {
                slots.insert(slot.name(), json!(name));
            }
        }
        let teams: Vec<Value> = self
            .teams
            .iter()
            .map(|t| {
                let mut v = json!({
                    "Name": t.name,
                    "DisplayName": crate::text::to_json(&t.display_name),
                    "AllowFriendlyFire": t.friendly_fire,
                    "SeeFriendlyInvisibles": t.see_friendly_invisibles,
                    "MemberNamePrefix": crate::text::to_json(&t.prefix),
                    "MemberNameSuffix": crate::text::to_json(&t.suffix),
                    "NameTagVisibility": t.name_tags.name(),
                    "DeathMessageVisibility": t.death_messages.name(),
                    "CollisionRule": t.collision.name(),
                    "Players": t.members,
                });
                if let Some(c) = t.color {
                    v["TeamColor"] = json!(c.name());
                }
                v
            })
            .collect();
        json!({"Objectives": objectives, "PlayerScores": scores, "DisplaySlots": slots, "Teams": teams})
    }

    /// Reads [`Scoreboard::to_json`]; what doesn't parse is left out, as
    /// Java ignores a score of an unknown objective.
    pub fn from_json(v: &Value) -> Self {
        let mut board = Self::default();
        let list = |key: &str| v[key].as_array().into_iter().flatten().take(MOST * 16);
        for o in list("Objectives").take(MOST) {
            let Some(name) = o["Name"].as_str().filter(|n| !n.is_empty()) else { continue };
            let criterion = match o["CriteriaName"].as_str() {
                None => Criterion::Dummy,
                Some(c) => match Criterion::from_name(c) {
                    Some(c) => c,
                    None => continue,
                },
            };
            if board.objective(name).is_some() {
                continue;
            }
            board.objectives.push(Objective {
                name: name.to_string(),
                criterion,
                display_name: text_of(&o["DisplayName"]),
                render: o["RenderType"].as_str().map_or(RenderType::Integer, RenderType::from_name),
                auto_update: o["display_auto_update"].as_bool().unwrap_or(false),
                format: NumberFormat::from_json(&o["format"]),
            });
        }
        // Every score the save kept: the commands don't bound holders, so
        // neither does this.
        for s in v["PlayerScores"].as_array().into_iter().flatten() {
            let (Some(holder), Some(objective)) = (s["Name"].as_str(), s["Objective"].as_str()) else { continue };
            if board.objective(objective).is_none() {
                continue;
            }
            let score = Score {
                value: s["Score"].as_i64().and_then(|n| i32::try_from(n).ok()).unwrap_or(0),
                locked: s["Locked"].as_bool().unwrap_or(false),
                display: crate::text::from_json(&s["display"]),
                format: NumberFormat::from_json(&s["format"]),
            };
            board.scores.entry(holder.to_string()).or_default().insert(objective.to_string(), score);
        }
        if let Some(slots) = v["DisplaySlots"].as_object() {
            for (slot, name) in slots {
                if let (Some(slot), Some(name)) = (DisplaySlot::from_name(slot), name.as_str()) {
                    board.display[slot.index()] = Some(name.to_string());
                }
            }
        }
        for t in list("Teams").take(MOST) {
            let Some(name) = t["Name"].as_str().filter(|n| !n.is_empty()) else { continue };
            let team = board.add_team(name);
            if t["DisplayName"].is_string() || t["DisplayName"].is_object() {
                team.display_name = text_of(&t["DisplayName"]);
            }
            team.color = t["TeamColor"].as_str().and_then(TeamColor::from_name);
            team.friendly_fire = t["AllowFriendlyFire"].as_bool().unwrap_or(true);
            team.see_friendly_invisibles = t["SeeFriendlyInvisibles"].as_bool().unwrap_or(true);
            team.prefix = text_of(&t["MemberNamePrefix"]);
            team.suffix = text_of(&t["MemberNameSuffix"]);
            team.name_tags =
                t["NameTagVisibility"].as_str().and_then(Visibility::from_name).unwrap_or(Visibility::Always);
            team.death_messages =
                t["DeathMessageVisibility"].as_str().and_then(Visibility::from_name).unwrap_or(Visibility::Always);
            team.collision =
                t["CollisionRule"].as_str().and_then(CollisionRule::from_name).unwrap_or(CollisionRule::Always);
            let members: Vec<String> =
                t["Players"].as_array().into_iter().flatten().filter_map(|p| p.as_str().map(str::to_string)).collect();
            for m in members {
                board.join(&m, name);
            }
        }
        board.revision = 0;
        board
    }

    /// What a LAN guest needs to draw the displays: every team, and the
    /// displayed objectives with their scores.
    pub fn display_view(&self) -> Self {
        let shown: Vec<&str> = self.display.iter().flatten().map(String::as_str).collect();
        let mut view = Self {
            objectives: self.objectives.iter().filter(|o| shown.contains(&o.name.as_str())).cloned().collect(),
            display: self.display.clone(),
            teams: self.teams.clone(),
            team_of: self.team_of.clone(),
            ..Self::default()
        };
        for (holder, scores) in &self.scores {
            let kept: BTreeMap<String, Score> = scores
                .iter()
                .filter(|(o, _)| shown.contains(&o.as_str()))
                .map(|(o, s)| (o.clone(), s.clone()))
                .collect();
            if !kept.is_empty() {
                view.scores.insert(holder.clone(), kept);
            }
        }
        view
    }
}

#[cfg(test)]
mod tests;
