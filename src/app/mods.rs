//! v1.13 Track 0: the game's side of mods ([`voxelcraft::mods`]): they are
//! read once at launch, started with a world, told what happens at the end
//! of each tick and after network messages, saved with the world and ended
//! with it. Without mods each step is one check.

use super::*;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use voxelcraft::commands::modded;
use voxelcraft::entity::PlayerId;
use voxelcraft::lan::mods::ModList;
use voxelcraft::mods::events::{level_name, place_json, player_uuid, pos_json};
use voxelcraft::mods::manifest::{WORLD_KEY, WorldMod, read_world_record};
use voxelcraft::mods::ops::net;
use voxelcraft::mods::ops::people::{Kind, Person};
use voxelcraft::mods::world::{Why, absent, record};
use voxelcraft::mods::{Access, Change, Event, Installed, Mods, Save, Side, Stopped, View, WorldInfo, limits, listing};
use voxelcraft::session::menus::What;
use voxelcraft::simulation::damage::Cause;
use voxelcraft::text::{RED, Style, Text};

mod hud;
pub(super) mod keys;
pub(super) mod missing;
mod scene;
pub(super) mod screen;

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

/// v1.13 Track 9: whether a dedicated server may open `world`, which was
/// last saved with the mods in `level`. There is nobody to ask, so without
/// `--allow-missing-mods` a mod that isn't there as the world knows it keeps
/// the server from starting. The log says which, and what to do.
pub(super) fn server_may_open(args: &Args, mods: &Installed, world: &str, level: Option<&LevelInfo>) -> bool {
    let saved = level.and_then(|l| l.props.get(WORLD_KEY)).map(|m| read_world_record(m)).unwrap_or_default();
    let away = absent(mods, &saved);
    if away.is_empty() {
        return true;
    }
    for a in &away {
        let reason = match &a.why {
            Why::Refused(reason) => format!(": {}", listing::plain(reason, limits::REASON_CHARS)),
            _ => String::new(),
        };
        log::warn!("mod {}: {}{reason}", a.saved.id, a.line());
    }
    if args.allow_missing_mods {
        log::warn!(
            "Opening the world \"{world}\" anyway (--allow-missing-mods). The blocks and items of a missing mod are placeholders until it is back."
        );
        return true;
    }
    let folder = mods.dir().map_or_else(|| "the mods folder".to_owned(), |d| d.display().to_string());
    log::error!(
        "The world \"{world}\" was last saved with the mods above, so the server didn't start, and nothing was changed. Put them in {folder} and turn them on, or start with --allow-missing-mods to open the world without them."
    );
    false
}

/// What the player reads about a stopped mod.
fn stopped_line(s: &Stopped) -> String {
    let (name, reason) = (listing::plain(&s.name, limits::NAME_CHARS), listing::plain(&s.reason, limits::REASON_CHARS));
    format!("The mod {name} was stopped: {reason}")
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
    /// The mods with client code in this game.
    pub local: Arc<BTreeSet<String>>,
    /// Every player's game, for `net` (`Game::see_mod_clients`).
    pub clients: Arc<Vec<net::Client>>,
    /// On a LAN guest, the messages from the host's mods.
    pub inbox: net::Inbox,
    /// What the client code shows, and its keys.
    hud: hud::ModHud,
    pub keys: keys::Keys,
    /// The mods the world was last saved with, those it was already
    /// without included.
    pub saved: Vec<WorldMod>,
    /// Stopped mods the player gets a notice about once the world has
    /// loaded and no other notice is in the corner.
    untold: Vec<Stopped>,
    /// Who was in the game when the last tick ended.
    seen: Vec<Seen>,
    /// v1.13 Track 13: who was in the game when it was last lent, so one who
    /// left since still has a name.
    people: Vec<Person>,
    /// The bytes sent to each player in this tick ([`View::sent`]).
    pub(super) sent: BTreeMap<PlayerId, usize>,
    /// How much of [`limits::INPUTS`] each player has used. It goes down by
    /// one each tick.
    inputs: BTreeMap<PlayerId, u32>,
    /// A tick or a delivery is under way, so the game isn't whole.
    busy: bool,
    /// v1.13 Track 7: the mods' commands the world's functions were parsed
    /// with ([`modded::changes`]), and the ticks until they may be parsed
    /// again.
    parsed: u64,
    parse_in: u32,
}

impl WorldMods {
    /// Starts the code of the installed mods for the world `world`, which
    /// is `None` on a LAN guest. `run` is false in Safe Mode. `saved` is
    /// the level file's record of its mods.
    pub fn start(installed: Arc<Installed>, world: Option<WorldInfo>, run: bool, saved: Option<&String>) -> WorldMods {
        installed.forget_stopped();
        let window = world.as_ref().is_none_or(|w| !w.dedicated);
        let server = world.filter(|_| run).map(|w| Mods::start(&installed, Side::Server, w)).unwrap_or_default();
        let client =
            if run && window { Mods::start(&installed, Side::Client, WorldInfo::default()) } else { Mods::none() };
        let local = Arc::new(ModList::of(&installed, Side::Client, client.is_on()).halves());
        let keys = if client.is_on() { keys::Keys::of(&installed) } else { keys::Keys::none() };
        let saved = saved.map(|m| read_world_record(m)).unwrap_or_default();
        WorldMods {
            installed,
            server,
            client,
            local,
            clients: Default::default(),
            inbox: Default::default(),
            hud: Default::default(),
            keys,
            saved,
            untold: Vec::new(),
            seen: Vec::new(),
            people: Vec::new(),
            sent: BTreeMap::new(),
            inputs: BTreeMap::new(),
            busy: false,
            // The functions are parsed after this, with what vc_init
            // registered.
            parsed: modded::changes(),
            parse_in: 0,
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
        self.parse_functions_again();
        // The first command a mod adds later doesn't wait for this one.
        self.mods.parse_in = 0;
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
        let guests = self.online_bots().filter(|(_, b)| b.lan_guest);
        self.mods.server.set_guests(guests.map(|(_, b)| b.id));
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
        let _by = mods.acting_owner(voxelcraft::simulation::death_message::attacker(cause));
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
        self.mods.next_tick();
        self.mods.busy = true;
        self.share_mods();
        self.see_mod_clients();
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
        self.share_mods();
        self.tell_entities();
        self.see_players();
        self.mods.server.post(Event::Tick, || json!({}));
        self.deliver_mod_events();
        self.parse_functions_again();
        self.send_mod_messages();
        self.report_stopped_mods();
    }

    /// After the network's messages were read. A dialog can pause the game,
    /// so what is answered in it, and what comes of that, is all here.
    pub(super) fn poll_mods(&mut self) {
        self.share_mods();
        self.note_screen_events();
        if self.mods.server.pending() {
            self.deliver_mod_events();
            self.report_stopped_mods();
        }
        self.send_mod_messages();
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
            let _by = self.mods.server.acting_player(e.player);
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
            let _by = self.mods.server.acting_player(a.player);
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

    /// v1.13 Track 7: parses the world's functions again when a mod added a
    /// command since, which a function may have been left out for. A mod can
    /// do that in every tick, so there is a while between two times, longer
    /// for functions that take longer ([`limits::PARSE_TICKS`]).
    fn parse_functions_again(&mut self) {
        self.mods.parse_in = self.mods.parse_in.saturating_sub(1);
        if self.mods.parse_in > 0 {
            return;
        }
        let changes = modded::changes();
        if std::mem::replace(&mut self.mods.parsed, changes) != changes {
            let bytes = self.functions.parse_again(self.data_packs.packs());
            self.mods.parse_in = limits::PARSE_TICKS + (bytes / limits::PARSE_BYTES_PER_TICK) as u32;
        }
    }

    /// v1.13 Track 7: a player (`None`: the dedicated server's console) typed
    /// a command. Asks the mods, and tells them of it when none refused.
    /// False: do nothing, and say nothing.
    pub(super) fn command_typed(&self, player: Option<&str>, line: &str) -> bool {
        let mods = &self.mods.server;
        if !mods.wants_before(Event::Command) && !mods.wants(Event::Command) {
            return true;
        }
        let line = line.trim();
        let line = line.strip_prefix('/').unwrap_or(line);
        let fields = || {
            let here = |name| Some((self.dimension, self.agents.players.get(name)?));
            let away = |name| self.levels.iter().find_map(|l| Some((l.dimension, l.players.get(name)?)));
            let (level, pos) = match player.map(|name| here(name).or_else(|| away(name))) {
                None => (self.world_spawn_dimension, self.world_spawn.as_dvec3()),
                Some(Some((level, bot))) => (level, bot.agent.session.player.pos),
                Some(None) => (self.host_dimension_now(), self.session.player.pos),
            };
            json!({
                "player": player.map(player_uuid),
                "text": line,
                "level": level_name(level),
                "pos": place_json(pos),
            })
        };
        if mods.ask(Event::Command, fields) {
            return false;
        }
        mods.post(Event::Command, fields);
        true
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
        // An operator who wasn't here when a mod was stopped.
        if let Some(server) = &self.server {
            let ops = self.mods.seen.iter().filter(|s| missing(&before, s) && server.lists.is_op(&s.name));
            for op in ops {
                let lines = self.mods.installed.stopped();
                self.lan.notices.extend(lines.iter().map(|s| (op.name.clone(), red(&stopped_line(s)))));
            }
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
        self.see_mod_clients();
        let mods = self.mods.server.clone();
        let mut view = self.mod_view();
        self.with_command_server(None, |server, _| mods.deliver(Some(Access { server, view: &mut view })));
        // The mods aren't running any more, but this is still their doing.
        mods.set_applying(true);
        self.apply_mod_changes(view);
        mods.set_applying(false);
        self.mods.busy = false;
    }

    /// The time in ticks with the whole days before it.
    fn day_ticks(&self) -> i64 {
        self.day_count.saturating_mul(24_000).saturating_add((self.day_time * 24_000.0).round() as i64)
    }

    /// The part of the game mods see besides what commands do.
    pub(super) fn mod_view(&mut self) -> View {
        let people = self.mod_people();
        let ids: Vec<PlayerId> = people.iter().map(|p| p.id).collect();
        View {
            spawn: self.world_spawn,
            day_time: self.day_ticks(),
            raining: self.weather.raining,
            thundering: self.weather.thundering,
            rules: self.gamerules.clone(),
            clients: self.mods.clients.clone(),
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
        self.take_mod_view(view);
        self.apply_command_outputs();
        // Last, so a player reads what they were sent before they go.
        self.apply_admin_outputs();
    }

    /// The part of that which a command does whose mod changed something:
    /// whoever ran the command applies the outputs, and the next poll of the
    /// network sees to the kicks.
    pub(super) fn take_mod_view(&mut self, view: View) {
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
        for (name, reason) in view.kicks {
            if !self.lan.kicks.iter().any(|(n, _)| *n == name) {
                self.lan.kicks.push((name, reason));
            }
        }
    }

    /// v1.13 Track 6: sets off a mod's blast in its level, as an entity's
    /// goes off. Nothing where the level has gone since, or when the mod
    /// can't pay for everyone who came near after it asked.
    pub(super) fn mod_blast(&mut self, blast: &voxelcraft::commands::Blast) {
        use voxelcraft::entity::trident::Owner;
        let power = f64::from(blast.power);
        let now = self.with_command_server(None, |server, _| server.blast_fuel(blast.level, blast.pos, power));
        let more = now.unwrap_or(0).saturating_sub(blast.paid);
        if more > 0 && !self.mods.server.pay(&blast.asked_by, more, "an explosion") {
            return;
        }
        let by_player = matches!(blast.by, Some(Owner::Player(_)));
        let cause = if by_player { Cause::PLAYER_EXPLOSION } else { Cause::EXPLOSION }.by(blast.by);
        // Also when the mod's command set it off, whose outputs are applied
        // by whoever ran it.
        let mods = self.mods.server.clone();
        let applying = mods.set_applying(true);
        if blast.level == self.dimension {
            self.explode_for_mod(blast, cause, by_player);
        } else if let Some(i) = self.level_index(blast.level) {
            self.with_level(i, |g| g.explode_for_mod(blast, cause, by_player));
        }
        mods.set_applying(applying);
    }

    /// Tells the player about mods that were stopped, once each: a notice
    /// in the corner, over any screen, and a line in the chat. The Mods
    /// screen has them until another world opens. On a dedicated server the
    /// operators read it in the chat; the log has it already.
    fn report_stopped_mods(&mut self) {
        let mut stopped = self.mods.server.take_stopped();
        // v1.13 Track 13: nobody is left to answer what is on the screens.
        for s in &stopped {
            self.close_mod_menus(Some(&s.id));
            self.close_mod_dialogs(&s.id);
        }
        stopped.extend(self.mods.client.take_stopped());
        stopped.retain(|s| self.mods.installed.note_stopped(s));
        let lines: Vec<String> = stopped.iter().map(stopped_line).collect();
        if let Some(server) = &self.server {
            for op in self.online_guests().into_iter().filter(|n| server.lists.is_op(n)) {
                self.lan.notices.extend(lines.iter().map(|l| (op.clone(), red(l))));
            }
            return;
        }
        for line in &lines {
            self.console.push(red(line));
        }
        self.mods.untold.append(&mut stopped);
        // The notice stays for five seconds, which can pass while the world
        // still streams in. A new one would cut the last one short.
        let now = Instant::now();
        let reading = self.system_toast.as_ref().is_some_and(|t| !t.finished(now));
        if self.mods.untold.is_empty() || !self.placed || reading {
            return;
        }
        let stopped = std::mem::take(&mut self.mods.untold);
        let (title, message) = match stopped.as_slice() {
            [one] => (
                format!("{} was stopped", listing::plain(&one.name, 30)),
                listing::capital(&listing::plain(&one.reason, 120)),
            ),
            all => {
                let names: Vec<String> = all.iter().take(4).map(|s| listing::plain(&s.name, 20)).collect();
                let more = if all.len() > names.len() { ", ..." } else { "" };
                (format!("{} mods were stopped", all.len()), format!("{}{more}", names.join(", ")))
            }
        };
        let message = format!("{message}. See Mods in Options.");
        self.system_toast = Some(gui::SystemToast::new(&title, &message, now));
    }

    /// One client tick of the mods' client code.
    pub(super) fn tick_client_mods(&mut self) {
        if !self.mods.client.is_on() {
            return;
        }
        self.release_mod_keys();
        self.link_client_mods();
        let mods = self.mods.client.clone();
        mods.begin_tick();
        mods.post(Event::Tick, || json!({}));
        if mods.pending() {
            mods.show(self.mod_scene());
            mods.deliver(None);
        }
        self.send_client_mod_messages();
        let mut hud = std::mem::take(&mut self.mods.hud);
        hud.sync(&mods, |name| self.sits_here(name));
        hud.load_pictures(&self.packs, self.renderer.get_mut());
        self.mods.hud = hud;
        self.report_stopped_mods();
    }

    /// Records the mods in a world's level file, and returns the data of
    /// theirs that has to be written with it.
    pub(super) fn save_mods(&mut self, props: &mut std::collections::BTreeMap<String, String>) -> Save {
        if let Some(record) = record(&self.mods.installed, &self.mods.saved) {
            props.insert(WORLD_KEY.into(), record);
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
        self.mods.hud.clear();
        self.mods.keys.clear();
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
        self.send_mod_messages();
        self.mods.server.close();
        // One that `server.stop` opened.
        self.close_mod_menus(None);
        self.note_screen_events();
    }
}

/// A line of the chat in red.
pub(super) fn red(line: &str) -> Text {
    Text::styled(line, Style::color(RED))
}

#[cfg(test)]
pub(super) mod tests;
