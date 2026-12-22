//! v1.13 Track 0: the game's side of mods ([`voxelcraft::mods`]): they are
//! read once at launch, started with a world, told what happens at the end
//! of each tick and after network messages, saved with the world and ended
//! with it. Without mods each step is one check.

use super::*;
use serde_json::json;
use std::path::Path;
use voxelcraft::mods::events::{level_name, place_json, player_uuid};
use voxelcraft::mods::manifest::{WORLD_KEY, world_record};
use voxelcraft::mods::{Access, Change, Event, Installed, Mods, Save, Side, View, WorldInfo};

/// The mods of this launch: `<data folder>/mods` on the desktop and
/// `DIR/mods` for `--server DIR` (`default`), unless the options say
/// otherwise. Runs before the renderer and before anything reads the block
/// and item tables.
pub(super) fn load(args: &Args, default: Option<&Path>) -> Arc<Installed> {
    let Some(dir) = folder(args, default) else { return Default::default() };
    if args.mods_dir.is_some() && !dir.is_dir() {
        log::error!("there is no mods folder {}", dir.display());
    }
    let mut installed = Installed::load(dir);
    register_content(&mut installed);
    installed.log();
    Arc::new(installed)
}

/// The mods folder of this launch, if it has one.
fn folder<'a>(args: &'a Args, default: Option<&'a Path>) -> Option<&'a Path> {
    args.mods_dir.as_deref().or(default).filter(|_| !args.no_mods)
}

/// **v1.13 Track 1 registers the mods' blocks, items and mobs here**, in
/// load order: `installed.mods()` has each package
/// (`m.package.files("content/blocks/")`, `m.package.json(...)`), and
/// `installed.refuse(id, reason)` takes out a mod whose content is broken,
/// with the mods that need it.
fn register_content(_installed: &mut Installed) {}

/// Whether the world in `world` would be inside this launch's mods folder
/// (`level-name=mods` on a server), where each would read and write the
/// other's files.
pub(super) fn world_in_mods(args: &Args, default: &Path, world: &Path) -> bool {
    // Case is ignored, as macOS and Windows do.
    let parts = |p: &Path| -> Vec<String> {
        let p = std::path::absolute(p).unwrap_or_else(|_| p.to_owned());
        p.components().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).collect()
    };
    folder(args, Some(default)).is_some_and(|mods| parts(world).starts_with(&parts(mods)))
}

/// A player the mods were told about.
struct Seen {
    name: String,
    level: Dimension,
    pos: DVec3,
}

impl Seen {
    fn fields(&self) -> serde_json::Value {
        json!({
            "player": player_uuid(&self.name),
            "name": self.name,
            "level": level_name(self.level),
            "pos": place_json(self.pos),
        })
    }
}

/// The open world's mods.
pub(super) struct WorldMods {
    /// Every mod of this launch, with or without code.
    pub installed: Arc<Installed>,
    /// Their server code. Only where the world is simulated: a LAN guest's
    /// game has none.
    pub server: Mods,
    /// Their client code, in a game with a window.
    pub client: Mods,
    /// Who was in the game when the last tick ended.
    seen: Vec<Seen>,
    /// A tick or a delivery is under way, so the game isn't whole.
    busy: bool,
}

impl WorldMods {
    /// Starts the code of the installed mods for the world `world`, which
    /// is `None` on a LAN guest. `run` is false in Safe Mode.
    pub fn start(installed: Arc<Installed>, world: Option<WorldInfo>, run: bool) -> WorldMods {
        let window = world.as_ref().is_none_or(|w| !w.dedicated);
        let server = world.filter(|_| run).map(|w| Mods::start(&installed, Side::Server, w)).unwrap_or_default();
        let client =
            if run && window { Mods::start(&installed, Side::Client, WorldInfo::default()) } else { Mods::none() };
        WorldMods { installed, server, client, seen: Vec::new(), busy: false }
    }
}

impl Game {
    /// The world is open: `server.start`, the first event that can use the
    /// whole game.
    pub(super) fn open_mods(&mut self) {
        self.share_mods();
        self.mods.server.post(Event::ServerStart, || json!({}));
        self.deliver_mod_events();
        self.report_stopped_mods();
    }

    /// Hands the mods to everything that reports events but can't reach the
    /// game. Levels and players come and go, so each tick does it again.
    pub(super) fn share_mods(&mut self) {
        if !self.mods.server.is_on() {
            return;
        }
        let mods = &self.mods.server;
        let bots = self
            .agents
            .players
            .values_mut()
            .chain(self.levels.iter_mut().flat_map(|l| l.players.values_mut()))
            .chain(self.player_trips.iter_mut().map(|t| &mut t.bot));
        for session in std::iter::once(&mut self.session).chain(bots.map(|b| &mut b.agent.session)) {
            session.mods = mods.clone();
        }
        for level in &mut self.levels {
            level.world.mods = mods.clone();
            level.entities.mods = mods.clone();
        }
        self.world.mods = mods.clone();
        self.mobs.entities.mods = mods.clone();
    }

    /// The start of a server tick.
    pub(super) fn begin_mod_tick(&mut self) {
        if !self.mods.server.is_on() {
            return;
        }
        self.mods.server.begin_tick();
        self.mods.busy = true;
        self.share_mods();
    }

    /// The end of a level's tick, for the level swapped in.
    pub(super) fn mod_level_tick(&mut self) {
        if self.tick_rate.runs_normally() {
            let level = self.dimension;
            self.mods.server.post(Event::LevelTick, || json!({"level": level_name(level)}));
        }
    }

    /// The end of a server tick, with every level back in place.
    pub(super) fn end_mod_tick(&mut self) {
        if !self.mods.server.is_on() {
            return;
        }
        self.mods.busy = false;
        self.see_players();
        self.mods.server.post(Event::Tick, || json!({}));
        self.deliver_mod_events();
        self.report_stopped_mods();
    }

    /// After the network's messages were read.
    pub(super) fn poll_mods(&mut self) {
        self.deliver_mod_events();
    }

    /// Who joined and left since the last tick.
    fn see_players(&mut self) {
        let mut now = Vec::new();
        if self.has_host() {
            let (level, pos) = (self.host_dimension_now(), self.session.player.pos);
            now.push(Seen { name: self.lan.profile.clone(), level, pos });
        }
        let here = self.agents.players.iter().map(|(n, b)| (self.dimension, n, b));
        let away = self.levels.iter().flat_map(|l| l.players.iter().map(|(n, b)| (l.dimension, n, b)));
        let between = self.player_trips.iter().map(|t| (t.to, &t.name, &t.bot));
        for (level, name, bot) in here.chain(away).chain(between).filter(|(.., b)| b.active) {
            now.push(Seen { name: name.clone(), level, pos: bot.agent.session.player.pos });
        }
        let before = std::mem::replace(&mut self.mods.seen, now);
        let missing = |from: &'_ [Seen], s: &Seen| !from.iter().any(|o| o.name == s.name);
        for left in before.iter().filter(|s| missing(&self.mods.seen, s)) {
            self.mods.server.post(Event::PlayerLeave, || left.fields());
        }
        for joined in self.mods.seen.iter().filter(|s| missing(&before, s)) {
            self.mods.server.post(Event::PlayerJoin, || joined.fields());
        }
    }

    /// Lends the mods the whole game for everything that is waiting, then
    /// applies what they did.
    fn deliver_mod_events(&mut self) {
        // A level swapped in or a tick half done isn't the whole game.
        if !self.mods.server.pending() || self.mods.busy || self.unattended {
            return;
        }
        self.mods.busy = true;
        let mods = self.mods.server.clone();
        let mut view = self.mod_view();
        self.with_command_server(None, |server, _| mods.deliver(Some(Access { server, view: &mut view })));
        self.apply_mod_changes(view.changes);
        self.apply_command_outputs();
        self.mods.busy = false;
    }

    /// The part of the game mods see besides what commands do.
    pub(super) fn mod_view(&self) -> View {
        View {
            spawn: self.world_spawn,
            day_time: self.day_count.saturating_mul(24_000).saturating_add((self.day_time * 24_000.0).round() as i64),
            raining: self.weather.raining,
            thundering: self.weather.thundering,
            changes: Vec::new(),
        }
    }

    pub(super) fn apply_mod_changes(&mut self, changes: Vec<Change>) {
        for change in changes {
            match change {
                Change::DayTime(ticks) => {
                    self.day_count = ticks.div_euclid(24_000);
                    self.day_time = ticks.rem_euclid(24_000) as f64 / 24_000.0;
                }
                Change::Weather(rain, thunder, ticks) => self.weather.command(rain, thunder, ticks),
                Change::Rule(name, value) => {
                    if let Err(e) = self.gamerules.set(&name, &value) {
                        log::warn!("a mod's game rule {name}={value}: {e}");
                    }
                    self.world.set_tile_drops(self.gamerules.bool("block_drops"));
                }
            }
        }
    }

    /// Tells the host about mods that were stopped; the log has them
    /// already.
    fn report_stopped_mods(&mut self) {
        let mut stopped = self.mods.server.take_stopped();
        stopped.extend(self.mods.client.take_stopped());
        if self.server.is_some() {
            return;
        }
        for s in stopped {
            let line = format!("The mod {} was stopped: {}", s.name, s.reason);
            let style = voxelcraft::text::Style::color(voxelcraft::text::RED);
            self.console.push(voxelcraft::text::Text::styled(&line, style));
        }
    }

    /// One client tick of the mods' client code.
    pub(super) fn tick_client_mods(&mut self) {
        if !self.mods.client.is_on() {
            return;
        }
        let mods = &self.mods.client;
        mods.begin_tick();
        mods.post(Event::Tick, || json!({}));
        mods.deliver(None);
        self.report_stopped_mods();
    }

    /// Records the mods in a world's level file, and returns the data of
    /// theirs that has to be written with it.
    pub(super) fn save_mods(&mut self, props: &mut std::collections::BTreeMap<String, String>) -> Save {
        if !self.mods.installed.is_empty() {
            let mods = self.mods.installed.mods().iter().map(|m| m.manifest());
            props.insert(WORLD_KEY.into(), world_record(mods));
        }
        self.mods.server.save()
    }

    /// Before a save: what the mods change now is saved with it. A save in
    /// the middle of a tick (the host travelling) has no event.
    pub(super) fn before_mod_save(&mut self) {
        if !self.mods.busy && !self.unattended {
            self.mods.server.post(Event::WorldSave, || json!({}));
            self.deliver_mod_events();
        }
    }

    /// The world is about to close: everyone leaves, `server.stop`, and the
    /// code ends. The world is saved after this, with the mods' data.
    pub(super) fn close_mods(&mut self) {
        self.mods.client.close();
        if !self.mods.server.is_on() {
            return;
        }
        self.mods.busy = false;
        self.mods.server.refill();
        for left in std::mem::take(&mut self.mods.seen) {
            self.mods.server.post(Event::PlayerLeave, || left.fields());
        }
        self.mods.server.post(Event::ServerStop, || json!({}));
        self.deliver_mod_events();
        self.mods.server.close();
    }
}

#[cfg(test)]
mod tests;
