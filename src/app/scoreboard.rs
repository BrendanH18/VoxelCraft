//! v1.5 Track 2: the world's [`Scoreboard`] in the running game: the
//! criteria each tick, teams' friendly fire, sweeps and death messages, the
//! sidebar (`Hud.displayScoreboardSidebar`), the Tab list's score column
//! (`PlayerTabOverlay`), name tags with team colours and below-name scores,
//! and LAN guests' copies of the displays.

use serde_json::Value;
use voxelcraft::entity::PlayerId;
use voxelcraft::scoreboard::{
    DisplaySlot, NO_STYLE, NumberFormat, Objective, PLAYER_LIST_DEFAULT, RenderType, SIDEBAR_DEFAULT, Score,
    Scoreboard, Tracked, Visibility,
};

use super::Game;
use super::lan::PlayerRef;
use super::tab_list::{Entry, bars};
use crate::render::ui::{Ui, WHITE};
use crate::world::block::tex;
use voxelcraft::text::Text;

/// A player's name tag as a viewer sees it (`EntityRenderer`'s name and
/// `belowNameDisplay`).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct NameTag {
    pub text: String,
    pub color: [u8; 3],
    /// The below-name objective's line.
    pub below: Option<String>,
    /// v1.14 Track 7: the dark plate's opacity.
    pub background: f32,
    /// How near a viewer reads the name, and the line under it.
    pub distances: [f64; 2],
}

impl NameTag {
    pub(super) fn seen(&self) -> crate::entity::model::PlayerTag<'_> {
        crate::entity::model::PlayerTag {
            name: &self.text,
            color: self.color,
            below: self.below.as_deref(),
            background: self.background,
            distances: self.distances,
        }
    }
}

/// The width of a face in the Tab list with the gap after it.
const FACE: f32 = 9.0;

/// `Font.width`: the advances, as Java lays text out.
fn width(text: &str) -> f32 {
    voxelcraft::font::width(text) as f32
}

/// v1.8 Track 5: `Font.width` of styled text.
fn styled_width(text: &Text) -> f32 {
    voxelcraft::text::width(&text.with_keys(voxelcraft::text::key_name)) as f32
}

/// A score as a format shows it (`Score.formatValue`), with its styles.
fn shown(score: &Score, default: &NumberFormat) -> Text {
    score.format.as_ref().unwrap_or(default).format_text(score.value)
}

fn rgb8(rgb: u32) -> [u8; 3] {
    [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]
}

impl Game {
    /// Every player in play, the host first: id and name.
    pub(super) fn named_players(&self) -> Vec<(PlayerId, String)> {
        // v1.11 Track 0: a dedicated server has no host in play. v1.12
        // Track 1: the players of every level (`PlayerList`).
        self.player_list().into_iter().map(|(id, name, _)| (id, name)).collect()
    }

    /// A player's scoreboard name, in any level (v1.12 Track 1).
    pub(super) fn player_name(&self, id: PlayerId) -> Option<String> {
        if id == PlayerId::HOST {
            return Some(self.lan.profile.clone());
        }
        self.spot_of(id).map(|(_, name)| name.to_owned())
    }

    fn ref_name<'a>(&'a self, who: &'a PlayerRef) -> &'a str {
        match who {
            PlayerRef::Host => &self.lan.profile,
            PlayerRef::Agent(name) => name,
        }
    }

    /// `Player.canHarmPlayer` for a hit on `target` by player `by`.
    pub(super) fn teams_allow_hit(&self, target: &PlayerRef, by: PlayerId) -> bool {
        let Some(attacker) = self.player_name(by) else { return true };
        self.scoreboard.can_harm(self.ref_name(target), &attacker)
    }

    /// `Entity.isAlliedTo` between two players.
    pub(super) fn allied_refs(&self, a: &PlayerRef, b: &PlayerRef) -> bool {
        a != b && self.scoreboard.allied(self.ref_name(a), self.ref_name(b))
    }

    /// A player's name as messages print it (`getDisplayName`): the team's
    /// prefix and suffix around it.
    pub(super) fn display_name(&self, name: &str) -> String {
        self.scoreboard.decorated(name).0
    }

    /// `ServerPlayer.die`'s death message, as the team's death message
    /// visibility sends it: to everyone, the team alone, everyone else, or
    /// no one.
    pub(super) fn announce_death(&mut self, victim: &str, line: &str) {
        // v1.8 Track 5: the victim's display name with its styles (the
        // team's colour, prefix and suffix, the player's hover and click),
        // where the line names them first, as every Java death message does.
        let shown = self.display_name(victim);
        let line = &death_text(&self.scoreboard, victim, &shown, line);
        let Some(team) = self.scoreboard.team_of(victim).cloned() else {
            self.broadcast_chat(line);
            return;
        };
        match team.death_messages {
            Visibility::Always => self.broadcast_chat(line),
            Visibility::Never => {}
            visibility => {
                let own = visibility == Visibility::HideForOtherTeams;
                for (id, name) in self.named_players() {
                    // PlayerList.broadcastSystemToTeam skips the victim,
                    // who still receives the death screen separately.
                    if name != victim && team.members.contains(&name) == own {
                        self.send_chat_to(id, line);
                    }
                }
            }
        }
    }

    /// Mob replacements and captures may happen between ticks. Process
    /// them even when the general removal sweep is waiting for travellers.
    pub(super) fn settle_conversion_scores(&mut self) {
        self.mobs.entities.apply_conversion_scores(&mut self.scoreboard);
        // with_level keeps the original level in held. A command issued
        // in the other level can already select its replacement mobs.
        for level in self.levels.iter_mut().chain(&mut self.across.held) {
            level.entities.apply_conversion_scores(&mut self.scoreboard);
        }
    }

    /// The criteria's scores for this tick ([`Scoreboard::track`]). A LAN
    /// guest's copy comes from the host.
    pub(super) fn track_scores(&mut self) {
        if self.lan.client.is_some() {
            return;
        }
        self.settle_conversion_scores();
        self.forget_removed_entities();
        if self.scoreboard.objectives().is_empty() {
            return;
        }
        let mut players = Vec::new();
        // v1.11 Track 0: a dedicated server has no host to score.
        if self.has_host() {
            players.push(Tracked { name: &self.lan.profile, session: &self.session });
        }
        // v1.12 Track 1: each player's own tick scores it, whatever its
        // level (`ServerPlayer.tick`'s `updateScoreForCriteria`).
        let bots = self
            .agents
            .players
            .iter()
            .chain(self.levels.iter().flat_map(|l| l.players.iter()))
            .chain(self.player_trips.iter().map(|t| (&t.name, &t.bot)));
        for (name, b) in bots.filter(|(_, b)| b.active) {
            players.push(Tracked { name, session: &b.agent.session });
        }
        self.scoreboard.track(&players);
    }

    /// v1.6 Track 5: `Scoreboard.entityRemoved` for entity holders no level
    /// keeps any more. Skipped while a traveller is between dimensions,
    /// which no level keeps then.
    fn forget_removed_entities(&mut self) {
        if !self.portal_arrivals.is_empty() || self.scoreboard.entity_holders().is_empty() {
            return;
        }
        let mut kept = rustc_hash::FxHashSet::default();
        self.mobs.entities.holder_uuids(&mut kept);
        kept.extend(self.world.falling_uuids());
        for level in self.levels.iter().chain(&self.across.held) {
            level.entities.holder_uuids(&mut kept);
            kept.extend(level.world.falling_uuids());
        }
        self.scoreboard.forget_removed(|u| kept.contains(&u));
    }

    /// v1.6 Track 5: the criteria for player `name` as it leaves play
    /// ([`Scoreboard::track_leaving`]), so the change it left with (its
    /// `leave_game` count among it) scores as Java's `awardStat` does at
    /// once. `taken` is its session when it is out of the agents' map.
    pub(super) fn track_leaving(&mut self, name: &str, taken: Option<&voxelcraft::session::PlayerSession>) {
        if self.lan.client.is_some() || self.scoreboard.objectives().is_empty() {
            return;
        }
        let mut players = Vec::new();
        if self.has_host() {
            players.push(Tracked { name: &self.lan.profile, session: &self.session });
        }
        for (n, b) in self.agents.players.iter().filter(|(n, b)| b.active || n.as_str() == name) {
            players.push(Tracked { name: n, session: &b.agent.session });
        }
        if let Some(session) = taken {
            players.push(Tracked { name, session });
        }
        self.scoreboard.track_leaving(name, &players);
    }

    /// `LivingEntityRenderer.shouldShowName` and the text for player
    /// `name` seen by player `viewer`.
    pub(super) fn name_tag(&self, viewer: &str, name: &str) -> Option<NameTag> {
        let board = &self.scoreboard;
        if let Some(team) = board.team_of(name) {
            let mine = board.team_of(viewer);
            let allied = mine.is_some_and(|m| m.name == team.name);
            let shows = match team.name_tags {
                Visibility::Always => true,
                Visibility::Never => false,
                Visibility::HideForOtherTeams => mine.is_none() || allied,
                Visibility::HideForOwnTeam => mine.is_none() || !allied,
            };
            if !shows {
                return None;
            }
        } else if !self.show_hud {
            // F1 hides the names a team doesn't decide.
            return None;
        }
        let (text, color) = board.decorated(name);
        let below = board.display(DisplaySlot::BelowName).map(|o| {
            let format = o.format_or(&NO_STYLE);
            let value =
                board.score(name, &o.name).map_or_else(|| format.format(0).0, |s| shown(s, format).into_string());
            format!("{value} {}", o.display_name)
        });
        let background = self.settings.background_opacity(0.25);
        let theirs = match self.agents.players.get(name) {
            Some(bot) => &bot.agent.session,
            None => &self.session,
        };
        let changed = theirs.vitals.attributes.name_distances();
        let distances = [0, 1].map(|i| changed[i].unwrap_or(voxelcraft::entity::attributes::NAME_DISTANCES[i]));
        Some(NameTag { text, color: rgb8(color.unwrap_or(0xFFFFFF)), below, background, distances })
    }

    /// `Hud.extractScoreboardSidebar` on `viewer`'s screen: the sidebar of
    /// their team's colour, or the sidebar.
    pub(super) fn draw_sidebar(&self, ui: &mut Ui, viewer: &str) {
        let board = &self.scoreboard;
        let team = board.team_of(viewer).and_then(|t| t.color);
        let objective = team.and_then(|c| board.display(DisplaySlot::Team(c))).or(board.display(DisplaySlot::Sidebar));
        if let Some(o) = objective {
            sidebar(ui, board, o);
        }
    }

    /// `PlayerTabOverlay`, while Tab is held: on a LAN, with other players,
    /// or with an objective in the list slot.
    pub(super) fn draw_tab_list(&self, ui: &mut Ui) {
        // v1.12 Track 1: every player in the game, whatever its level.
        let entries = self.tab_entries();
        let lan = self.lan.host.is_some() || self.lan.client.is_some();
        let list = self.scoreboard.display(DisplaySlot::List);
        if !lan && entries.len() <= 1 && list.is_none() {
            return;
        }
        self.tab_list(ui, list, entries);
    }

    /// What a LAN guest's snapshot carries of the scoreboard.
    pub(super) fn scoreboard_json(&self) -> Value {
        self.scoreboard.display_view().to_json()
    }

    /// A LAN guest takes the host's displays and teams.
    pub(super) fn apply_scoreboard_json(&mut self, v: &Value) {
        if v.is_object() {
            self.scoreboard = Scoreboard::from_json(v);
        }
    }
}

/// v1.8 Track 5: a player's death line, which starts with `shown` (their
/// name with the team's prefix and suffix), with that name as
/// [`voxelcraft::commands::player_display`] styles it.
fn death_text(board: &Scoreboard, victim: &str, shown: &str, line: &str) -> Text {
    match line.strip_prefix(shown) {
        Some(rest) if !shown.is_empty() => {
            let mut text = voxelcraft::commands::player_display(board, victim);
            text.append(&Text::plain(rest));
            text
        }
        _ => Text::plain(line),
    }
}

/// `PlayerScoreEntry.isHidden` and `SCORE_DISPLAY_ORDER`: the highest first,
/// then by holder ignoring case, `#` holders left out.
fn ranked<'a>(board: &'a Scoreboard, objective: &Objective) -> Vec<(&'a str, &'a Score)> {
    let mut entries: Vec<(&str, &Score)> =
        board.entries(&objective.name).into_iter().filter(|(h, _)| !h.starts_with('#')).collect();
    entries.sort_by(|a, b| b.1.value.cmp(&a.1.value).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    entries
}

/// `Hud.displayScoreboardSidebar`.
fn sidebar(ui: &mut Ui, board: &Scoreboard, objective: &Objective) {
    let default = objective.format_or(&SIDEBAR_DEFAULT);
    let mut entries = ranked(board, objective);
    entries.truncate(15);
    // v1.8 Track 5: names, scores and the title keep their styles
    // (`formatNameForTeam`, `formatValue`, `getDisplayName`).
    let rows: Vec<(Text, Text)> = entries
        .iter()
        .map(|(holder, score)| {
            let owner = score.display.clone().unwrap_or_else(|| Text::plain(*holder));
            let name = match board.team_of(holder) {
                Some(t) => t.format_name_text(&owner),
                None => owner,
            };
            (name, shown(score, default))
        })
        .collect();
    let (gw, gh) = ui.size();
    let title = &objective.display_name;
    let title_width = styled_width(title).floor();
    let spacer = width(": ");
    let biggest = rows.iter().fold(title_width, |w, (name, score)| {
        let score_width = styled_width(score);
        w.max(styled_width(name) + if score_width > 0.0 { spacer + score_width } else { 0.0 })
    });
    let count = rows.len() as f32;
    let height = count * 9.0;
    let bottom = (gh / 2.0).floor() + (height / 3.0).floor();
    let left = gw - biggest - 3.0;
    let right = gw - 3.0 + 2.0;
    let header_y = bottom - count * 9.0;
    ui.rect(left - 2.0, header_y - 10.0, right - left + 2.0, 9.0, [0.0, 0.0, 0.0, 0.4]);
    ui.rect(left - 2.0, header_y - 1.0, right - left + 2.0, bottom - header_y + 1.0, [0.0, 0.0, 0.0, 0.3]);
    let title_x = left + (biggest / 2.0).floor() - (title_width / 2.0).floor();
    ui.styled_with(title_x, header_y - 9.0, title, WHITE, false, 1.0);
    for (i, (name, score)) in rows.iter().enumerate() {
        let y = bottom - (count - i as f32) * 9.0;
        ui.styled_with(left, y, name, WHITE, false, 1.0);
        ui.styled_with(right - styled_width(score), y, score, WHITE, false, 1.0);
    }
}

impl Game {
    /// `PlayerTabOverlay.extractRenderState`: the players by team, then name,
    /// spectators last, each with its face and its latency's bars, and with
    /// the list objective's scores. (Java shows faces where the server checks
    /// accounts; here every player has one.)
    fn tab_list(&self, ui: &mut Ui, objective: Option<&Objective>, mut players: Vec<Entry>) {
        let board = &self.scoreboard;
        let team_name = |p: &str| board.team_of(p).map_or(String::new(), |t| t.name.clone());
        players.sort_by(|a, b| {
            a.spectator
                .cmp(&b.spectator)
                .then_with(|| team_name(&a.name).cmp(&team_name(&b.name)))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        players.truncate(80);
        let (sw, _) = ui.size();
        let spacer = width(" ");
        let hearts = objective.is_some_and(|o| o.render == RenderType::Hearts);
        let mut max_name: f32 = 0.0;
        let mut max_score: f32 = 0.0;
        let mut rows = Vec::new();
        for Entry { name, spectator, .. } in &players {
            // v1.8 Track 5: `getNameForDisplay` with its styles; a spectator's
            // italic (`decorateName`).
            let mut text = board.decorated_text(name);
            if *spectator {
                text = text.under(&voxelcraft::text::Style::italic());
            }
            max_name = max_name.max(styled_width(&text));
            let score = objective.and_then(|o| board.score(name, &o.name));
            let formatted = match (objective, score) {
                (Some(o), Some(s)) if !hearts => Some(shown(s, o.format_or(&PLAYER_LIST_DEFAULT))),
                _ => None,
            };
            if objective.is_some() && !hearts {
                let w = formatted.as_ref().map_or(0.0, styled_width);
                max_score = max_score.max(if w > 0.0 { spacer + w } else { 0.0 });
            }
            let mut color = WHITE;
            if *spectator {
                color[3] = 0x90 as f32 / 255.0;
            }
            rows.push((text, color, *spectator, score.map_or(0, |s| s.value), formatted));
        }
        let slots = rows.len();
        let (mut cols, mut per_col) = (1, slots);
        while per_col > 20 {
            cols += 1;
            per_col = slots.div_ceil(cols);
        }
        let cols_f = cols as f32;
        let for_score = match objective {
            Some(_) if hearts => 90.0,
            Some(_) => max_score,
            None => 0.0,
        };
        let slot_width = ((cols_f * (FACE + max_name + for_score + 13.0)).min(sw - 50.0) / cols_f).floor();
        let line = slot_width * cols_f + (cols_f - 1.0) * 5.0;
        let x0 = (sw / 2.0).floor() - (line / 2.0).floor();
        let y0 = 10.0;
        let half = (line / 2.0).floor();
        ui.rect(
            (sw / 2.0).floor() - half - 1.0,
            y0 - 1.0,
            half * 2.0 + 2.0,
            per_col as f32 * 9.0 + 1.0,
            [0.0, 0.0, 0.0, 0.5],
        );
        for (i, (text, color, spectator, value, formatted)) in rows.iter().enumerate() {
            let (col, row) = ((i / per_col) as f32, (i % per_col) as f32);
            let xo = x0 + col * slot_width + col * 5.0;
            let yo = y0 + row * 9.0;
            ui.rect(xo, yo, slot_width, 8.0, [1.0, 1.0, 1.0, 0x20 as f32 / 255.0]);
            self.draw_tab_face(ui, xo, yo, &players[i].name);
            super::title::draw_ping(ui, xo + slot_width - 11.0, yo, bars(players[i].latency));
            let xo = xo + FACE;
            ui.styled(xo, yo, text, *color);
            if objective.is_none() || *spectator {
                continue;
            }
            let left = xo + max_name + 1.0;
            let right = left + for_score;
            if right - left <= 5.0 {
                continue;
            }
            if hearts {
                tab_hearts(ui, *value, left, right, yo);
            } else if let Some(t) = formatted {
                ui.styled(right - styled_width(t), yo, t, WHITE);
            }
        }
    }
}

/// `extractTablistHearts` without the blinking: hearts while they fit,
/// else "N.Nhp" coloured from red to green.
fn tab_hearts(ui: &mut Ui, score: i32, left: f32, right: f32, y: f32) {
    let full = if score > 0 { score / 2 + score % 2 } else { 0 };
    if full <= 0 {
        return;
    }
    let to_render = score.max(20) / 2;
    let per_heart = ((right - left - 4.0) / to_render as f32).min(9.0).floor();
    if per_heart <= 3.0 {
        let pct = (score as f32 / 20.0).clamp(0.0, 1.0);
        let color = [1.0 - pct, pct, 0.0, 1.0];
        let hearts = score as f32 / 2.0;
        let mut text = format!("{hearts:?}hp");
        if right - width(&text) < left {
            text = format!("{hearts:?}");
        }
        ui.text(((right + left - width(&text)) / 2.0).floor(), y, &text, color);
        return;
    }
    for heart in 0..to_render.max(full) {
        let x = left + heart as f32 * per_heart;
        ui.icon(x, y, 9.0, tex::HEART_EMPTY, WHITE);
        if heart < full {
            if heart * 2 + 1 < score {
                ui.icon(x, y, 9.0, tex::HEART_FULL, WHITE);
            } else if heart * 2 + 1 == score {
                ui.icon(x, y, 9.0, tex::HEART_HALF, WHITE);
            }
        }
    }
}
