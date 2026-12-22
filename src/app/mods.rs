//! v1.13 Track 0: the game's side of mods ([`voxelcraft::mods`]): they are
//! read once at launch, started with a world, told what happens at the end
//! of each tick and after network messages, saved with the world and ended
//! with it. Without mods each step is one check.

use super::*;
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use voxelcraft::mods::events::{level_name, place_json, player_uuid, pos_json};
use voxelcraft::mods::manifest::{WORLD_KEY, world_record};
use voxelcraft::mods::{Access, Change, Event, Installed, Mods, Save, Side, View, WorldInfo};
use voxelcraft::simulation::damage::Cause;

/// The most blocks an `explosion` event names. TNT breaks about 150.
const BLAST_BLOCKS: usize = 4096;

/// The mods of this launch. Unset in tests, which read a folder each time.
static LAUNCHED: OnceLock<Arc<Installed>> = OnceLock::new();

/// Reads the mods and registers their blocks, items and mobs: first thing in
/// `main`, before the options are read, since those may name an item. Only
/// the options that say which mods to read are looked at here, and a mistake
/// in them is left for the whole reading to report.
pub(crate) fn launch(arguments: impl Iterator<Item = String>) -> Result<(), String> {
    let mut installed = match launch_folder(arguments) {
        Some(dir) => Installed::load(&dir),
        None => Installed::none(),
    };
    voxelcraft::mods::launch::register(&mut installed).map_err(|e| e.to_string())?;
    let _ = LAUNCHED.set(Arc::new(installed));
    Ok(())
}

/// The mods folder the program's arguments ask for.
fn launch_folder(arguments: impl Iterator<Item = String>) -> Option<PathBuf> {
    let mut arguments = arguments.peekable();
    let mut ours = Vec::new();
    while let Some(a) = arguments.next() {
        let value = match a.as_str() {
            "--mods-dir" | "--data-dir" | "--screenshot" | "--benchmark-scene" | "--bench-tick" => arguments.next(),
            "--server" => arguments.next_if(|v| !v.starts_with("--")),
            "--no-mods" | "--bench" | "--bench-render" | "--export-music" | "--export-sounds" => None,
            _ => continue,
        };
        ours.push(a);
        ours.extend(value);
    }
    let args = crate::parse_args_from(ours).ok()?;
    let scripted = args.screenshot.is_some() || args.bench_render || args.benchmark_scene.is_some();
    let no_world = args.bench || args.bench_tick.is_some() || args.export_music || args.export_sounds;
    let root = match &args.server {
        Some(dir) => Some(dir.clone()),
        None if scripted || no_world => None,
        None => crate::data::root(args.data_dir.as_deref()).ok(),
    };
    folder(&args, root.map(|r| r.join("mods")).as_deref()).map(Path::to_owned)
}

/// The mods of this launch, with a line in the log for each: `<data
/// folder>/mods` on the desktop and `DIR/mods` for `--server DIR`
/// (`default`), unless the options say otherwise.
pub(super) fn load(args: &Args, default: Option<&Path>) -> Arc<Installed> {
    let Some(dir) = folder(args, default) else { return Default::default() };
    if args.mods_dir.is_some() && !dir.is_dir() {
        log::error!("there is no mods folder {}", dir.display());
    }
    let installed = LAUNCHED.get().cloned().unwrap_or_else(|| {
        let mut installed = Installed::load(dir);
        // Refuses the mods with blocks or items when another test's came
        // first; the rest load.
        let _ = voxelcraft::mods::launch::register(&mut installed);
        Arc::new(installed)
    });
    installed.log();
    installed
}

/// The mods folder of this launch, if it has one.
fn folder<'a>(args: &'a Args, default: Option<&'a Path>) -> Option<&'a Path> {
    args.mods_dir.as_deref().or(default).filter(|_| !args.no_mods)
}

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
    /// How often they have respawned.
    respawns: u32,
    /// On the way to another place: their level and respawn are told of
    /// once they are there.
    travelling: bool,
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
        self.name_players();
    }

    /// Tells the mods' code who is who, for events about a player from
    /// where only their number is known.
    fn name_players(&self) {
        let host = self.has_host().then(|| (self.session.id, self.lan.profile.as_str(), self.host_dimension_now()));
        let here = self.agents.players.iter().map(|(n, b)| (b.id, n.as_str(), self.dimension));
        let away = self.levels.iter().flat_map(|l| l.players.iter().map(|(n, b)| (b.id, n.as_str(), l.dimension)));
        let between = self.player_trips.iter().map(|t| (t.bot.id, t.name.as_str(), t.to));
        self.mods.server.set_players(host.into_iter().chain(here).chain(away).chain(between));
    }

    /// Tells the mods of an attack by `attacker` on another player, unless
    /// one of them refuses it.
    pub(super) fn mods_refuse_attack(
        &self,
        attacker: voxelcraft::entity::PlayerId,
        target: &lan::PlayerRef,
        slot: usize,
    ) -> bool {
        if !self.mods.server.is_on() {
            return false;
        }
        let bots = self.agents.players.values().map(|b| &b.agent.session);
        let by = std::iter::once(&self.session).chain(bots).find(|s| s.id == attacker);
        let Some((by, target)) = by.zip(self.player(target)) else { return false };
        by.attack_on_player_refused(target.id, target.player.pos, slot)
    }

    /// A blast about to go off: tells the mods, unless one of them refuses
    /// it. `find` finds the blocks it breaks.
    pub(super) fn mods_refuse_blast(
        &mut self,
        center: DVec3,
        power: f32,
        source: voxelcraft::rules::ExplosionSource,
        cause: Cause,
        find: impl FnOnce(&mut World) -> Vec<IVec3>,
    ) -> bool {
        let mods = &self.mods.server;
        if !mods.wants(Event::Explosion) && !mods.wants_before(Event::Explosion) {
            return false;
        }
        let mut cells = self.world.foresee(find);
        cells.retain(|&c| self.world.get_block(c).is_some_and(|b| b != Block::AIR));
        cells.sort_by(|a, b| {
            let away = |c: &IVec3| (c.as_dvec3() + DVec3::splat(0.5)).distance_squared(center);
            away(a).total_cmp(&away(b)).then_with(|| a.to_array().cmp(&b.to_array()))
        });
        let fields = json!({
            "level": level_name(self.dimension),
            "pos": place_json(center),
            "power": power,
            "kind": match source {
                voxelcraft::rules::ExplosionSource::Mob => "mob",
                voxelcraft::rules::ExplosionSource::Tnt => "tnt",
                voxelcraft::rules::ExplosionSource::Block => "block",
            },
            "cause": format!("minecraft:{}", cause.kind.id()),
            "source": mods.owner_json(self.dimension, voxelcraft::simulation::death_message::attacker(cause)),
            "blocks": cells.iter().take(BLAST_BLOCKS).map(|&c| pos_json(c)).collect::<Vec<_>>(),
            "block_count": cells.len(),
        });
        if mods.ask(Event::Explosion, || fields.clone()) {
            return true;
        }
        mods.post(Event::Explosion, || fields);
        false
    }

    /// The entities that came and went in every level.
    fn tell_entities(&mut self) {
        self.mobs.entities.tell_mods(false);
        for level in &mut self.levels {
            level.entities.tell_mods(false);
        }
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
        self.share_mods();
        self.tell_entities();
        self.see_players();
        self.mods.server.post(Event::Tick, || json!({}));
        self.deliver_mod_events();
        self.report_stopped_mods();
    }

    /// After the network's messages were read.
    pub(super) fn poll_mods(&mut self) {
        self.share_mods();
        self.deliver_mod_events();
    }

    /// Everyone in the game, wherever they are.
    fn players_now(&self) -> Vec<Seen> {
        let mut now = Vec::new();
        if self.has_host() {
            now.push(Seen {
                name: self.lan.profile.clone(),
                level: self.host_dimension_now(),
                pos: self.session.player.pos,
                respawns: self.session.respawns,
                travelling: self.arrival.is_some(),
            });
        }
        let here = self.agents.players.iter().map(|(n, b)| (self.dimension, n, b));
        let away = self.levels.iter().flat_map(|l| l.players.iter().map(|(n, b)| (l.dimension, n, b)));
        let there = here.chain(away).map(|(level, name, bot)| (level, name, bot, false));
        let between = self.player_trips.iter().map(|t| (t.to, &t.name, &t.bot, true));
        for (level, name, bot, travelling) in there.chain(between).filter(|(_, _, b, _)| b.active) {
            let s = &bot.agent.session;
            now.push(Seen { name: name.clone(), level, pos: s.player.pos, respawns: s.respawns, travelling });
        }
        now
    }

    /// A line a player says to the others: tells the mods, unless one of
    /// them refuses it.
    pub(super) fn mods_refuse_chat(&self, name: &str, text: &str) -> bool {
        let mods = &self.mods.server;
        if !mods.wants(Event::Chat) && !mods.wants_before(Event::Chat) {
            return false;
        }
        let Some(who) = self.players_now().into_iter().find(|s| s.name == name) else { return false };
        let mut fields = who.fields();
        fields["text"] = text.into();
        if mods.ask(Event::Chat, || fields.clone()) {
            return true;
        }
        mods.post(Event::Chat, || fields);
        false
    }

    /// Who joined, left, respawned and changed level since the last tick.
    fn see_players(&mut self) {
        let mut now = self.players_now();
        let before = std::mem::take(&mut self.mods.seen);
        let mods = &self.mods.server;
        for s in &mut now {
            let Some(was) = before.iter().find(|o| o.name == s.name) else { continue };
            if s.travelling {
                (s.level, s.respawns) = (was.level, was.respawns);
                continue;
            }
            if s.respawns != was.respawns {
                mods.post(Event::PlayerRespawn, || s.fields());
            }
            if s.level != was.level {
                mods.post(Event::PlayerChangedLevel, || {
                    let mut fields = s.fields();
                    fields["from"] = level_name(was.level).into();
                    fields["to"] = level_name(s.level).into();
                    fields
                });
            }
        }
        self.mods.seen = now;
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
        // The mods aren't running any more, but this is still their doing.
        mods.set_applying(true);
        self.apply_mod_changes(view);
        self.apply_command_outputs();
        mods.set_applying(false);
        self.mods.busy = false;
    }

    /// The part of the game mods see besides what commands do.
    pub(super) fn mod_view(&self) -> View {
        View {
            spawn: self.world_spawn,
            day_time: self.day_count.saturating_mul(24_000).saturating_add((self.day_time * 24_000.0).round() as i64),
            raining: self.weather.raining,
            thundering: self.weather.thundering,
            rules: self.gamerules.clone(),
            changes: Vec::new(),
        }
    }

    pub(super) fn apply_mod_changes(&mut self, view: View) {
        for change in view.changes {
            match change {
                Change::DayTime(ticks) => {
                    self.day_count = ticks.div_euclid(24_000);
                    self.day_time = ticks.rem_euclid(24_000) as f64 / 24_000.0;
                }
                Change::Weather(rain, thunder, ticks) => self.weather.command(rain, thunder, ticks),
                Change::Rules => {
                    self.gamerules = view.rules.clone();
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
pub(super) mod tests;
