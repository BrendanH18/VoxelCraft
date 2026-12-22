//! v1.13 Track 0: the game's side of mods ([`voxelcraft::mods`]): they are
//! read once at launch, started with a world, told what happens at the end
//! of each tick and after network messages, saved with the world and ended
//! with it. Without mods each step is one check.

use super::*;
use serde_json::json;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use voxelcraft::entity::PlayerId;
use voxelcraft::mods::events::{level_name, place_json, player_uuid};
use voxelcraft::mods::manifest::{WORLD_KEY, world_record};
use voxelcraft::mods::ops::people::{Kind, Person};
use voxelcraft::mods::{Access, Change, Event, Installed, Mods, Save, Side, View, WorldInfo, limits};
use voxelcraft::session::menus::What;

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
    /// v1.13 Track 13: who was in the game when it was last lent, so one who
    /// left since still has a name.
    people: Vec<Person>,
    /// The bytes sent to each player in this tick ([`View::sent`]).
    sent: BTreeMap<PlayerId, usize>,
    /// How much of [`limits::INPUTS`] each player has used. It goes down by
    /// one each tick.
    inputs: BTreeMap<PlayerId, u32>,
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
        WorldMods {
            installed,
            server,
            client,
            seen: Vec::new(),
            people: Vec::new(),
            sent: BTreeMap::new(),
            inputs: BTreeMap::new(),
            busy: false,
        }
    }

    /// A tick passed, also one a paused game doesn't run: what players may
    /// send the mods and the mods may send them starts again.
    fn next_tick(&mut self) {
        self.sent.clear();
        self.inputs.retain(|_, used| {
            *used -= 1;
            *used > 0
        });
    }

    /// Whether a player's click or answer still reaches the mods.
    fn hears(&mut self, player: PlayerId, cost: u32) -> bool {
        let used = self.inputs.get(&player).copied().unwrap_or(0) + cost;
        let fits = used <= limits::INPUTS;
        if fits {
            self.inputs.insert(player, used);
        }
        fits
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
        self.mods.next_tick();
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
        self.note_screen_events();
        if !self.mods.server.is_on() {
            return;
        }
        self.mods.busy = false;
        self.see_players();
        self.mods.server.post(Event::Tick, || json!({}));
        self.deliver_mod_events();
        self.report_stopped_mods();
    }

    /// After the network's messages were read. A dialog can pause the game,
    /// so what is answered in it, and what comes of that, is all here.
    pub(super) fn poll_mods(&mut self) {
        self.note_screen_events();
        if self.mods.server.pending() {
            self.deliver_mod_events();
            self.report_stopped_mods();
        }
    }

    /// v1.13 Track 13: ticks that a paused game doesn't run. The mods still
    /// hear what players do in their dialogs, so they get their fuel.
    pub(super) fn idle_mods(&mut self) {
        if self.mods.server.is_on() {
            self.mods.server.refill();
            self.mods.next_tick();
        }
    }

    /// v1.13 Track 13: tells the mods what players did in their menus and
    /// dialogs: each only what belongs to it, subscribed or not. Both lists
    /// are emptied here, with mods or without.
    fn note_screen_events(&mut self) {
        let events = self.mod_menus.take_events();
        let answers = self.take_dialog_answers();
        if !self.mods.server.is_on() || (events.is_empty() && answers.is_empty()) {
            return;
        }
        for e in events {
            let Some(name) = self.person_name(e.player) else { continue };
            let player = player_uuid(&name);
            match e.what {
                What::Clicked { slot, button, click } if self.mods.hears(e.player, 1) => {
                    self.mods.server.post_to(Event::MenuClicked, &e.owner, || {
                        json!({
                            "player": player, "menu": e.menu, "name": &*e.name,
                            "slot": slot, "click": click.name(), "button": button,
                        })
                    });
                }
                What::Clicked { .. } => {}
                What::Closed => self.mods.server.post_to(
                    Event::MenuClosed,
                    &e.owner,
                    || json!({"player": player, "menu": e.menu, "name": &*e.name}),
                ),
            }
        }
        for a in answers {
            let Some((owner, number)) = a.dialog else { continue };
            let Some(name) = self.person_name(a.player) else { continue };
            let bytes = a.payload.as_ref().map_or(0, voxelcraft::mods::ops::people::weight);
            let cost = 1 + (bytes / limits::INPUT_BYTES) as u32;
            if bytes > limits::PAYLOAD_BYTES || !self.mods.hears(a.player, cost) {
                log::info!("An answer of {name} to a dialog of {owner} is too much and isn't delivered");
                continue;
            }
            self.mods.server.post_to(
                Event::DialogAnswered,
                &owner,
                || json!({"player": player_uuid(&name), "dialog": number, "id": a.id, "payload": a.payload}),
            );
        }
    }

    /// The name of a player in the game, or of one who has just left.
    fn person_name(&self, id: PlayerId) -> Option<String> {
        let left = || self.mods.people.iter().find(|p| p.id == id).map(|p| p.name.clone());
        self.player_name(id).or_else(left)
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
        self.apply_mod_changes(view);
        self.mods.busy = false;
    }

    /// The part of the game mods see besides what commands do.
    pub(super) fn mod_view(&mut self) -> View {
        let people = self.mod_people();
        let ids: Vec<PlayerId> = people.iter().map(|p| p.id).collect();
        View {
            spawn: self.world_spawn,
            day_time: self.day_count.saturating_mul(24_000).saturating_add((self.day_time * 24_000.0).round() as i64),
            raining: self.weather.raining,
            thundering: self.weather.thundering,
            rules: self.gamerules.clone(),
            changes: Vec::new(),
            menus: self.mod_menus.clone(),
            people,
            sent: std::mem::take(&mut self.mods.sent),
            dialogs: self.mod_dialogs(&ids),
            uuids: None,
            kicks: Vec::new(),
        }
    }

    /// Every player in the game, in the order they are lent in.
    fn mod_people(&self) -> Vec<Person> {
        let host = self.has_host().then(|| Person {
            id: PlayerId::HOST,
            name: self.lan.profile.clone(),
            kind: Kind::Host,
            permission: self.host_level().number(),
        });
        let mut others: Vec<Person> = self
            .online_bots()
            .map(|(name, bot)| {
                let kind = match () {
                    () if bot.lan_guest => Kind::Guest,
                    () if self.pads.seated(name) => Kind::Seat,
                    () => Kind::Agent,
                };
                // `player_level`, without looking for the player again.
                let level = match &self.server {
                    Some(server) => server.lists.op_level(name).unwrap_or(0),
                    None => {
                        let access = if bot.lan_guest { self.lan.cheats } else { self.agents.cheats };
                        voxelcraft::agent::PermissionLevel::guest(self.allow_commands, access).number()
                    }
                };
                Person { id: bot.id, name: name.clone(), kind, permission: level }
            })
            .collect();
        others.sort_by(|a, b| a.name.cmp(&b.name));
        host.into_iter().chain(others).collect()
    }

    /// What a batch did besides changing the players and levels.
    pub(super) fn apply_mod_changes(&mut self, view: View) {
        self.mods.people = view.people;
        self.mods.sent = view.sent;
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
        self.apply_command_outputs();
        // Last, so a player reads what they were sent before they go.
        for (name, reason) in view.kicks {
            if !self.lan.kicks.iter().any(|(n, _)| *n == name) {
                self.lan.kicks.push((name, reason));
            }
        }
        self.apply_admin_outputs();
    }

    /// Tells the host about mods that were stopped; the log has them
    /// already.
    fn report_stopped_mods(&mut self) {
        let mut stopped = self.mods.server.take_stopped();
        // v1.13 Track 13: nobody is left to answer what is on the screens.
        for s in &stopped {
            self.close_mod_menus(Some(&s.id));
            self.close_mod_dialogs(&s.id);
        }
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
        // v1.13 Track 13: the menus first, so their items are where they
        // belong when the mods hear the rest and when the world is saved.
        self.close_mod_menus(None);
        self.note_screen_events();
        for left in std::mem::take(&mut self.mods.seen) {
            self.mods.server.post(Event::PlayerLeave, || left.fields());
        }
        self.mods.server.post(Event::ServerStop, || json!({}));
        self.deliver_mod_events();
        self.mods.server.close();
        // One that `server.stop` opened.
        self.close_mod_menus(None);
        self.note_screen_events();
    }
}

#[cfg(test)]
mod tests;
