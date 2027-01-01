//! v1.4 Track 5: Java 26.3 commands that take target selectors, `/execute`
//! and the commands built on them (`net.minecraft.server.commands`).
//!
//! The syntax is [`parse`]'s, the selectors [`selector`]'s and the effects
//! [`run`]'s. Everything works on a [`Server`], a borrowed view of the
//! players, the loaded levels and the game rules, so the host, LAN guests
//! and CLI agents run the same code and tests run it without a window. What
//! a command needs from the running game (a title on one player's screen, a
//! sound, the death screen) goes out as [`Output`]s the caller applies.
//!
//! The forms older than this module (`give dirt 64`, agents' own actions)
//! stay with [`crate::agent::Command`]: [`handles`] says which lines are
//! Java's.

mod attribute;
pub mod block_nbt;
pub mod blocks;
mod books;
pub mod bossbar;
mod carts;
pub(crate) use carts::{state_from_tag, state_tag};
mod chat;
mod displays;
pub(crate) use chat::entity_display;
pub use chat::{offline_uuid, player_display};
pub mod command_block;
pub mod data;
pub mod datapack;
pub mod display;
pub(crate) mod entity_nbt;
mod fillbiome;
mod forceload;
pub mod function;
mod items;
mod loot;
mod loot_env;
// v1.13 Track 6.
pub(crate) mod mod_api;
pub mod nbt_path;
mod objects;
pub mod parse;
mod place;
// v1.13 Track 13.
pub mod players;
mod random;
// v1.16 Track 0.
mod reach;
pub mod reader;
pub mod riding;
pub mod run;
pub mod scoreboard;
pub mod selector;
mod sign;
pub mod sound;
mod spawner_nbt;
mod spectating;
mod spread;
pub(crate) mod stack_nbt;
pub mod stopwatch;
pub mod swing;
pub mod tags;
pub mod text;
mod tick;
mod world_border;
mod world_check;
// v1.8 Track 6.
mod compute;
pub(crate) mod item_predicate;
pub mod template;
// v1.8 Track 7.
pub mod dialog;
pub mod waypoint;
// v1.12 Track 2.
pub mod locate;
// v1.13 Track 7.
pub mod modded;

use glam::{DVec3, IVec3};

use crate::agent::{Command, PermissionLevel};
use crate::entity::passing::Passing;
use crate::entity::tags::Tags;
use crate::entity::targets::{Key, Placement};
use crate::entity::{Entities, PlayerId, Rng};
use crate::rules::{GameMode, GameRules};
use crate::session::PlayerSession;
use crate::simulation::difficulty::Difficulty;
use crate::world::World;
use crate::world::terrain::Dimension;
use reader::{At, Reader, error_lines};

/// Root words only this module has.
const NEW: [&str; 44] = [
    "advancement",
    // v1.7 Track 6.
    "attribute",
    "list",
    "me",
    "msg",
    "ride",
    "spectate",
    "stopsound",
    "stopwatch",
    "teammsg",
    "tell",
    "tellraw",
    "tm",
    "w",
    "bossbar",
    "clone",
    "damage",
    "data",
    "datapack",
    "execute",
    "fill",
    "fillbiome",
    "forceload",
    "function",
    "item",
    "loot",
    "particle",
    "playsound",
    "random",
    "reload",
    "return",
    "schedule",
    "scoreboard",
    "spreadplayers",
    "tag",
    "team",
    "tick",
    "title",
    "trigger",
    "worldborder",
    // v1.8 Track 6.
    "compute",
    "swing",
    // v1.8 Track 7.
    "waypoint",
    "dialog",
];
/// Root words older forms share: Java's syntax is tried when those don't fit.
const SHARED: [&str; 15] = [
    "give",
    "clear",
    "kill",
    "effect",
    "xp",
    "experience",
    "enchant",
    "gamemode",
    "tp",
    "teleport",
    "rotate",
    "spawnpoint",
    "setworldspawn",
    "setblock",
    "summon",
];

fn root(input: &str) -> (&str, &str) {
    let line = input.trim().trim_start_matches('/');
    line.split_once(char::is_whitespace).map_or((line, ""), |(root, rest)| (root, rest.trim_start()))
}

/// Whether `/recipe` is Java's (`give` and `take`) rather than the recipe
/// book's click (`recipe <id> [max]`).
pub fn java_recipe(rest: &str) -> bool {
    matches!(rest.split_whitespace().next(), Some("give" | "take"))
}

/// v1.7 Track 5: whether `/place` is Java's (`feature`, `jigsaw`,
/// `structure`, `template`) rather than an agent's bare `place` action.
pub fn java_place(rest: &str) -> bool {
    !rest.trim().is_empty()
}

/// v1.12 Track 2: whether `/locate` is Java's (`structure`, `biome` or
/// `poi`, and what follows) rather than the desktop console's older bare
/// forms (`locate village`).
pub fn java_locate(rest: &str) -> bool {
    matches!(rest.split_whitespace().next(), Some("structure" | "biome" | "poi"))
}

/// v1.12 Track 2: every root word Java's syntax has here, the world
/// commands' included, for completing the first word.
pub fn roots() -> &'static [&'static str] {
    &parse::ROOTS
}

/// Whether this module runs `input`: one of its own commands, or a shared
/// one in a form the older parser doesn't know (a selector other than `@s`,
/// another player's name, `~` in `/setblock`).
pub fn handles(input: &str, players: &[String]) -> bool {
    let (word, rest) = root(input);
    if NEW.contains(&word)
        || (word == "recipe" && java_recipe(rest))
        || (word == "place" && java_place(rest))
        || (word == "locate" && java_locate(rest))
    {
        return true;
    }
    if !SHARED.contains(&word) {
        // v1.13 Track 7.
        return modded::find(word).is_some();
    }
    if rest.split_whitespace().any(|w| w.starts_with('@') && !matches!(w, "@s" | "@p"))
        || rest.contains("@p") && players.len() > 1
    {
        return true;
    }
    if Command::parse(input).is_ok() {
        return false;
    }
    if word == "summon" {
        return true;
    }
    let target = rest.split_whitespace().find(|w| players.iter().any(|p| p.eq_ignore_ascii_case(w)));
    target.is_some() || parse::parse(&mut Reader::new(&format!("{word} {rest}"), players)).is_ok()
}

/// Whether `input` may turn its own player in Java's syntax. The older
/// parser runs these too, but a LAN guest's camera only follows this
/// module's [`Output::Moved`].
pub fn turns(input: &str, players: &[String]) -> bool {
    let (word, rest) = root(input);
    matches!(word, "rotate" | "tp" | "teleport")
        && parse::parse(&mut Reader::new(&format!("{word} {rest}"), players)).is_ok()
}

/// `CommandDispatcher.getCompletionSuggestions` for a line this module
/// knows: the line with its last argument completed as far as every
/// suggestion agrees.
pub fn complete(input: &str, players: &[String]) -> Option<String> {
    complete_with(input, players, &Known::default())
}

/// v1.7 Track 6: what the world has loaded that completion suggests (the
/// ids `/function` and `/stopwatch` take).
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub functions: Vec<String>,
    pub function_tags: Vec<String>,
    pub stopwatches: Vec<String>,
    /// v1.8 Track 7: the dialog registry's ids, for `/dialog show`.
    pub dialogs: Vec<String>,
    /// The world's generated templates. Pack templates come from the
    /// active data resources as before.
    pub generated_templates: std::sync::Arc<[String]>,
}

/// v1.8 Tracks 5 and 7: whether the game reads `input` whole as a command,
/// in whichever command system runs it (`ClientPacketListener.verifyCommand`'s
/// parse, for a chat click's `run_command` and a dialog's command).
pub fn parses(input: &str, players: &[String]) -> bool {
    let line = input.trim().trim_start_matches('/');
    if handles(line, players) {
        let mut r = Reader::new(line, players);
        return parse::parse(&mut r).is_ok();
    }
    crate::agent::command::Command::parse(line).is_ok()
}

/// All matches for the argument under the end caret, with the byte offset
/// in `input` where replacement starts. Keep any namespace the player typed.
/// `lan_guest` means a guest in a desktop world opened to LAN.
pub fn suggestions_with(
    input: &str,
    players: &[String],
    known: &Known,
    level: PermissionLevel,
    lan_guest: bool,
) -> Option<(usize, Vec<String>)> {
    let line = input.strip_prefix('/')?;
    let (word, _) = root(line);
    let ours = NEW.contains(&word)
        || SHARED.contains(&word)
        || matches!(word, "recipe" | "place" | "locate")
        || modded::find(word).is_some();
    if !line.contains(' ') || !ours || !level.allows(line) {
        return None;
    }
    let mut r = Reader::new(line, players);
    r.known = Some(known);
    let _ = parse::parse(&mut r);
    let (at, mut words) = r.suggestions?;
    // A root can be visible while a branch of it isn't, e.g. `datapack
    // create` or `random reset`. Check the actual proposed command.
    let prefix = line.get(r.command_start..at)?;
    let mut proposed = prefix.to_owned();
    words.retain(|word| {
        proposed.truncate(prefix.len());
        proposed.push_str(word);
        level.allows(&proposed) && !(lan_guest && WorldCommand::host_only(&proposed))
    });
    (!words.is_empty()).then_some((1 + at, words))
}

/// [`complete`], suggesting the world's loaded ids too.
pub fn complete_with(input: &str, players: &[String], known: &Known) -> Option<String> {
    let (at, words) = suggestions_with(input, players, known, PermissionLevel::Owners, false)?;
    let typed = &input[at..];
    let mut words = words.iter();
    let first = words.next()?.clone();
    let mut common = first.clone();
    let mut several = false;
    for w in words.filter(|w| **w != first) {
        several = true;
        let same = common.char_indices().zip(w.chars()).take_while(|((_, a), b)| a == b).last();
        let end = same.map_or(0, |((i, c), _)| i + c.len_utf8());
        common.truncate(end);
    }
    if common == typed {
        // A whole word: step on to the next argument.
        let open = several || common.is_empty() || common.ends_with(['=', '[', '~', '^']) || common.starts_with('@');
        return (!open).then(|| format!("{input} "));
    }
    Some(format!("{}{common}", &input[..at]))
}

/// One player, as commands see and change them.
pub struct PlayerRef<'a> {
    pub name: String,
    /// The selected hotbar slot.
    pub selected: usize,
    pub session: &'a mut PlayerSession,
}

/// One loaded level.
pub struct LevelRef<'a> {
    pub dimension: Dimension,
    pub world: &'a mut World,
    pub entities: &'a mut Entities,
}

/// Lend a previously unopened level for the rest of this command batch.
/// The game keeps ownership and installs it alongside the other levels
/// once the batch releases its player and world borrows.
pub type OpenLevel<'a> = dyn FnMut(Dimension) -> Option<LevelRef<'a>> + 'a;

impl LevelRef<'_> {
    /// Command metadata for both the entity lists and the world's falls.
    fn target_map_data(&self, key: Key) -> Option<(crate::entity::flags::MapData, u16)> {
        if let Key::Passing(Passing::Falling(i)) = key {
            let f = self.world.falling_blocks().get(i)?;
            Some((f.identity.map_data, f.portal_cooldown))
        } else {
            self.entities.target_map_data(key)
        }
    }

    pub(super) fn target_uuid(&self, key: Key) -> Option<crate::entity::holder::Uuid> {
        match key {
            Key::Passing(Passing::Falling(i)) => Some(self.world.falling_blocks().get(i)?.identity.uuid),
            _ => self.entities.target_uuid(key),
        }
    }

    pub(super) fn target_uuid_mut(&mut self, key: Key) -> Option<&mut crate::entity::holder::Uuid> {
        match key {
            Key::Passing(Passing::Falling(i)) => Some(&mut self.world.falling_mut(i)?.identity.uuid),
            _ => self.entities.target_uuid_mut(key),
        }
    }
}

/// An entity a command acts on: a player, or an entity of a level.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Target {
    Player(usize),
    Entity(usize, Key),
}

/// Java's `CommandSourceStack`: who runs the command, and where it runs.
#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub entity: Option<Target>,
    pub pos: DVec3,
    /// Yaw and pitch, Java degrees.
    pub rotation: [f64; 2],
    /// `EntityAnchorArgument.Anchor.EYES`.
    pub eyes: bool,
    pub dimension: Dimension,
    /// The player who typed the command, or [`SERVER_CALLER`] when no
    /// player did (the console, a function, a command block).
    pub caller: usize,
    pub level: PermissionLevel,
}

/// v1.11 Track 0: [`Source::caller`] for a command no player typed: the
/// server's own (`MinecraftServer.createCommandSourceStack`), a function's
/// or a command block's. Its world commands report to the game's own
/// console, as the host's do.
pub const SERVER_CALLER: usize = usize::MAX;

/// A title change for one player's screen (the `ClientboundSetTitle…`
/// packets).
#[derive(Clone, Debug, PartialEq)]
pub enum TitleChange {
    Clear,
    Reset,
    Title(crate::text::Text),
    Subtitle(crate::text::Text),
    ActionBar(crate::text::Text),
    Times([i32; 3]),
}

/// What the running game does for a command.
#[derive(Clone, Debug, PartialEq)]
pub enum Output {
    /// A chat line for one player.
    Chat(PlayerId, String),
    /// A chat line for everyone.
    Broadcast(String),
    /// v1.8 Track 5: a chat line with styles for one player.
    ChatText(PlayerId, crate::text::Text),
    /// v1.8 Track 5: a chat line with styles for everyone.
    BroadcastText(crate::text::Text),
    Title(PlayerId, TitleChange),
    Sound(PlayerId, PlayedSound),
    /// The player moved or turned by command.
    Moved(PlayerId),
    /// The player goes to another dimension.
    Travel(PlayerId, Dimension, DVec3),
    Mode(PlayerId, GameMode),
    /// The player's level-up chime, at this volume.
    Chime(PlayerId, f32),
    /// The player was hurt, and whether it killed them.
    Hurt(PlayerId, bool),
    /// A command about the whole world (`time`, `weather`, …) and who ran it.
    World(PlayerId, WorldCommand),
    /// A world command to apply without sending any further feedback.
    SilentWorld(PlayerId, WorldCommand),
    /// A server-side custom click from an enabled sign.
    SignCustom(String, String, Option<serde_json::Value>),
    /// v1.7 Track 6: `ClientboundStopSoundPacket`: the sounds of a source
    /// ([`SOUND_SOURCES`]' place, all without one) or of one sound id
    /// (without `minecraft:`), all without either.
    StopSound(PlayerId, Option<usize>, Option<String>),
    /// v1.8 Track 6: `/swing`: the player swings the off hand (or the main
    /// hand) with this animation for this many ticks.
    Swing(PlayerId, bool, swing::Animation, i32),
    /// v1.8 Track 7: `ClientboundShowDialogPacket` (a dialog) and
    /// `ClientboundClearDialogPacket` (`None`).
    Dialog(PlayerId, Option<dialog::Shown>),
    /// v1.13 Track 13: a mod opened a menu for this player, or closed the
    /// one they had ([`PlayerSession::mod_menu`]): their screen follows.
    Menu(PlayerId),
    /// v1.13 Track 6: a blast a mod set off (`world.explode`).
    Explode(Blast),
}

/// v1.13 Track 6: `Level.explode`, as [`Output::Explode`] asks for it.
#[derive(Clone, Debug, PartialEq)]
pub struct Blast {
    pub level: Dimension,
    pub pos: DVec3,
    pub power: f32,
    pub fire: bool,
    pub breaks_blocks: bool,
    /// Who is behind it.
    pub by: Option<crate::entity::trident::Owner>,
    /// The mod that asked for it, and the fuel it paid for those who were
    /// near then ([`Server::blast_fuel`]).
    pub asked_by: String,
    pub paid: u64,
}

impl Output {
    /// v1.8 Track 5: a line for everyone's words, styled or not.
    /// Key binds show their keys ([`crate::text::Text::words`]).
    pub fn broadcast(&self) -> Option<std::borrow::Cow<'_, str>> {
        match self {
            Output::Broadcast(line) => Some(line.into()),
            Output::BroadcastText(text) => Some(text.words()),
            _ => None,
        }
    }

    /// v1.8 Track 5: a line for one player: who, and its words.
    pub fn chat(&self) -> Option<(PlayerId, std::borrow::Cow<'_, str>)> {
        match self {
            Output::Chat(id, line) => Some((*id, line.into())),
            Output::ChatText(id, text) => Some((*id, text.words())),
            _ => None,
        }
    }
}

/// A line for the older world commands, which read no target or position.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldCommand(pub String);

impl WorldCommand {
    /// Only the desktop host can run these, including inside `execute`
    /// and `return`. On a dedicated server the permission level decides.
    pub fn host_only(input: &str) -> bool {
        matches!(root(input).0, "difficulty" | "gamerule" | "seed" | "setworldspawn")
    }
}

/// `ClientboundSoundPacket`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayedSound {
    /// The sound event's id, without `minecraft:`.
    pub sound: String,
    /// `SoundSource`'s place in Java's order (master first).
    pub source: usize,
    pub pos: DVec3,
    pub volume: f32,
    pub pitch: f32,
}

/// `SoundSource`'s names, in the order the audio side keeps them.
pub const SOUND_SOURCES: [&str; 10] =
    ["master", "music", "record", "weather", "block", "hostile", "neutral", "player", "ambient", "ui"];

/// One `sendSuccess` call. A function can change the feedback rules
/// between announcing its start and returning a value, so keep the
/// destinations and the styled form together with the line they describe.
struct Feedback {
    line: String,
    styled: Option<crate::text::Text>,
    tell: bool,
    broadcast: bool,
    log: bool,
    block_output: bool,
}

/// What the player who ran a command reads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reply {
    /// Feedback, silent without `send_command_feedback`.
    pub feedback: Vec<String>,
    /// Errors, always shown.
    pub errors: Vec<String>,
    /// v1.8 Track 5: for a line that didn't parse, the line and where its
    /// error is, which the styled context line marks.
    pub syntax: Option<(String, usize)>,
    /// v1.12 Track 6: the feedback lines Java styles, by place in
    /// `feedback` ([`Reply::feedback_texts`]).
    pub styled: Vec<(usize, crate::text::Text)>,
}

impl Reply {
    /// v1.12 Track 6: the feedback as the caller's chat shows it: the
    /// lines Java styles with their styles (an item's name in its rarity's
    /// colour, `/data get`'s coloured NBT), the others as they read.
    pub fn feedback_texts(&self) -> Vec<crate::text::Text> {
        let styled = |i: usize| self.styled.iter().find(|(at, _)| *at == i).map(|(_, t)| t.clone());
        self.feedback
            .iter()
            .enumerate()
            .map(|(i, line)| styled(i).unwrap_or_else(|| crate::text::Text::from(line.as_str())))
            .collect()
    }

    /// v1.8 Track 5: the errors as Java's chat shows them
    /// (`CommandSourceStack.sendFailure`: red). A parse error's context
    /// line (`Commands.performCommand`) is grey up to the error, which
    /// clicking suggests as the command, then the rest red and underlined,
    /// then `<--[HERE]` red and italic.
    pub fn error_texts(&self) -> Vec<crate::text::Text> {
        use crate::text::{ClickEvent, RED, Style, Text};
        let failure = Style::color(RED);
        let mut out: Vec<Text> = self.errors.iter().map(|e| Text::plain(e.as_str()).under(&failure)).collect();
        if let (Some((line, at)), Some(context)) = (&self.syntax, out.get_mut(1)) {
            let at = (*at).min(line.len());
            let start = line[..at].char_indices().rev().nth(9).map_or(0, |(i, _)| i);
            let grey = Style::color(crate::text::GRAY).with_click(ClickEvent::SuggestCommand(format!("/{line}")));
            let mut c = Text::styled(if start > 0 { "..." } else { "" }, grey.clone());
            c.append(&Text::styled(&line[start..at], grey));
            c.append(&Text::styled(&line[at..], Style::color(RED).with_underlined(true)));
            c.append(&Text::styled("<--[HERE]", Style::color(RED).with_italic(true)));
            *context = c.under(&failure);
        }
        out
    }
}

/// The game as commands see it.
pub struct Server<'a> {
    /// The host first (unless [`Server::no_host`]).
    pub players: Vec<PlayerRef<'a>>,
    /// v1.11 Track 0: a dedicated server has no host: `players[0]` is a
    /// guest like the others.
    pub no_host: bool,
    /// Capacity for `/list`, including the host when open to LAN.
    /// Dedicated servers use `max-players`. Unpublished worlds default to 8.
    pub max_players: Option<usize>,
    /// v1.12 Track 1: where each of `players` is, by place: its level
    /// (`ServerPlayer.level()`) and whether it is among that level's
    /// players (`ServerLevel.players()`; false between levels, on a trip
    /// or watching the End credits, when it is only in the server's
    /// `PlayerList`). A player past the end is in [`Server::dimension`]
    /// (the host, `players[0]`, in [`Server::host_dimension`] when set).
    pub player_levels: Vec<(Dimension, bool)>,
    /// v1.11 Track 2: the level functions run at: a dedicated server's
    /// `function-permission-level` (`getFunctionCompilationPermissions`),
    /// `LEVEL_GAMEMASTERS` otherwise.
    pub function_level: PermissionLevel,
    /// The level swapped in: the game keeps the world's game time, maps
    /// and random sequences with it, and players without a place in
    /// [`Server::player_levels`] are in it.
    pub dimension: Dimension,
    /// v1.10 Track 1: the host's level, when the commands run in another
    /// (a LAN guest's): the host, `players[0]`, is there.
    pub host_dimension: Option<Dimension>,
    /// `MinecraftServer.createCommandSourceStack` uses the shared spawn
    /// level, including when a server function follows a spawn change.
    pub world_spawn_dimension: Dimension,
    /// The last `/setworldspawn` this batch ran, for the game to save.
    pub changed_spawn: Option<(IVec3, [f32; 2])>,
    pub levels: Vec<LevelRef<'a>>,
    pub open_level: Option<&'a mut OpenLevel<'a>>,
    /// Writes are applied to the game after this batch. A later command
    /// in the same function or chain sees the new value immediately.
    pub rules: std::borrow::Cow<'a, GameRules>,
    pub peaceful: bool,
    /// v1.6 Track 5: the world's difficulty and Hardcore flag, for judging
    /// `/difficulty` before the game runs it; `None` takes any change.
    pub difficulty: Option<Difficulty>,
    pub hardcore: bool,
    /// A dedicated server applies the change here so a failed write to
    /// `server.properties` also fails the command and its success count.
    pub set_difficulty: Option<&'a mut dyn FnMut(Difficulty) -> Result<(), String>>,
    pub outputs: Vec<Output>,
    /// v1.12 Track 6: the lines for the server's log
    /// (`log_admin_commands`' `[Name: message]`); a dedicated server's
    /// console shows them.
    pub logged: Vec<crate::text::Text>,
    /// v1.5 Track 3: the world's command storage and boss bars, where the
    /// caller has them.
    pub storage: Option<&'a mut data::CommandStorage>,
    pub bossbars: Option<&'a mut crate::bossbar::BossBars>,
    feedback: Vec<Feedback>,
    /// v1.8 Track 6: `sendFailure` lines of a command that still returns
    /// (so `execute store success` stores 1).
    failures: Vec<String>,
    /// Entities this command removed, taken out once it is done.
    removed: rustc_hash::FxHashSet<(usize, Key)>,
    rng: Rng,
    /// The work done so far, as [`run`] counts it.
    spent: u64,
    /// v1.5: the world's scoreboard; without one, commands use a board of
    /// their own that lasts as long as this view.
    pub scoreboard: Option<&'a mut crate::scoreboard::Scoreboard>,
    own_board: crate::scoreboard::Scoreboard,
    /// v1.5 Track 4: the name a command block runs as (`@` or its custom
    /// name), for a source with no entity.
    source_name: Option<crate::text::Text>,
    /// `/execute` branches that ended well, for a command block's success
    /// count.
    successes: i32,
    /// v1.6 Track 2: the world's functions and `/schedule`'s queue, where
    /// the caller has them.
    pub functions: Option<&'a mut function::Functions>,
    /// v1.6 Track 2: the command queue of the run in progress.
    exec: function::Exec,
    /// v1.6 Track 1: the world's data packs, for `/datapack` and `/reload`.
    pub packs: Option<&'a mut crate::datapack::PackManager>,
    /// v1.6 Track 3: data pack predicates, modifiers and loot tables.
    pub loot: loot_env::LootHooks<'a>,
    /// v1.7 Track 6: the world's stopwatches, where the caller has them;
    /// without them, commands use ones that last as long as this view.
    pub stopwatches: Option<&'a mut stopwatch::Stopwatches>,
    own_stopwatches: stopwatch::Stopwatches,
    /// The stopwatch clock's time in milliseconds; `None` reads the real
    /// clock (`Util.getMillis`). Tests set it.
    pub stopwatch_clock: Option<i64>,
    /// v1.7 Track 5: the game's tick rate, for `/tick`, where the caller
    /// has it.
    pub tick_rate: Option<&'a mut crate::simulation::tick_rate::TickRate>,
    /// v1.8 Track 7: the dialog registry, where the caller has it; without
    /// it, the installed data packs' ([`crate::dialog::Registry::current`]).
    pub dialogs: Option<&'a crate::dialog::Registry>,
    /// v1.13 Track 7: the world's mods, whose commands run here, and what
    /// they see of the game beside this. The caller applies
    /// [`crate::mods::View::changes`] when the commands are done.
    pub mods: crate::mods::Mods,
    pub mod_view: Option<crate::mods::View>,
    /// How many commands wait while a mod they called runs its own
    /// ([`Self::aside`]).
    nested: u32,
    /// The fuel left for a mod's `command.run`; `None` when no mod asked.
    allowance: Option<u64>,
    /// The work a mod pays for each player or entity the running command
    /// names ([`Self::toll`]).
    each: u64,
    /// v1.13: the work a mod's command or text counts for each entity it
    /// names by UUID; 0 when no mod asked.
    look: u64,
    /// Work a mod still has to pay, done where nothing could be charged
    /// ([`Self::owe`]).
    owed: std::cell::Cell<u64>,
}

/// The most feedback lines one command keeps: the chat's own history.
const MOST_LINES: usize = 100;

impl<'a> Server<'a> {
    pub fn new(
        mut players: Vec<PlayerRef<'a>>,
        dimension: Dimension,
        levels: Vec<LevelRef<'a>>,
        rules: &'a GameRules,
        seed: u64,
    ) -> Self {
        for p in &mut players {
            if !p.session.profile_uuid.is_some() {
                p.session.profile_uuid = crate::waypoints::player_uuid(&p.name);
            }
        }
        Self {
            players,
            no_host: false,
            max_players: None,
            player_levels: Vec::new(),
            function_level: PermissionLevel::Gamemasters,
            dimension,
            host_dimension: None,
            world_spawn_dimension: Dimension::Overworld,
            changed_spawn: None,
            levels,
            open_level: None,
            rules: std::borrow::Cow::Borrowed(rules),
            peaceful: false,
            difficulty: None,
            hardcore: false,
            set_difficulty: None,
            outputs: Vec::new(),
            logged: Vec::new(),
            storage: None,
            bossbars: None,
            feedback: Vec::new(),
            failures: Vec::new(),
            removed: Default::default(),
            rng: Rng::new(seed | 1),
            spent: 0,
            scoreboard: None,
            own_board: Default::default(),
            source_name: None,
            successes: 0,
            functions: None,
            exec: Default::default(),
            packs: None,
            loot: loot_env::LootHooks::new(seed),
            stopwatches: None,
            own_stopwatches: Default::default(),
            stopwatch_clock: None,
            tick_rate: None,
            dialogs: None,
            mods: crate::mods::Mods::none(),
            mod_view: None,
            nested: 0,
            allowance: None,
            each: 0,
            look: 0,
            owed: Default::default(),
        }
    }

    /// `createCommandSourceStack` for a player: in its own level.
    pub fn source(&self, player: usize, level: PermissionLevel) -> Source {
        let at = self.placement(Target::Player(player));
        Source {
            entity: Some(Target::Player(player)),
            pos: at.pos,
            rotation: at.rotation,
            eyes: false,
            dimension: self.dimension_of(Target::Player(player)),
            caller: player,
            level,
        }
    }

    /// Runs a command line for `player`, as typed.
    pub fn run(&mut self, player: usize, level: PermissionLevel, input: &str) -> Reply {
        let line = input.trim().trim_start_matches('/');
        if !level.allows(line) {
            return Reply { errors: crate::agent::unknown_command(line).into(), ..Reply::default() };
        }
        let names: Vec<String> = self.players.iter().map(|p| p.name.clone()).collect();
        let mut r = Reader::new(line, &names);
        let parsed = match parse::parse(&mut r) {
            Ok(c) => c,
            Err(e) => {
                let syntax = Some((line.to_string(), e.at));
                return Reply { errors: error_lines(line, &e), syntax, ..Reply::default() };
            }
        };
        if !parsed.allowed(level) {
            return Reply { errors: crate::agent::unknown_command(line).into(), ..Reply::default() };
        }
        self.spent = 0;
        let source = self.source(player, level);
        // v1.12 Track 6: who the operators read ran it.
        let shown = self.source_display(&source);
        let result = self.run_in_context(&source, &parsed);
        self.finish();
        let mut errors = std::mem::take(&mut self.failures);
        errors.extend(result.err());
        let (feedback, styled) = self.take_feedback(Some(player), &shown);
        Reply { feedback, errors, syntax: None, styled }
    }

    /// `MinecraftServer.createCommandSourceStack`. A new source sees
    /// even a spawn change made earlier in the same batch of commands.
    fn server_source(&mut self, spawn: IVec3, level: PermissionLevel) -> Source {
        self.prepare_level(self.world_spawn_dimension);
        Source {
            entity: None,
            pos: self.changed_spawn.map_or(spawn, |s| s.0).as_dvec3(),
            rotation: [0.0; 2],
            eyes: false,
            dimension: self.world_spawn_dimension,
            caller: SERVER_CALLER,
            level,
        }
    }

    /// v1.11 Track 0: runs a command line as the server itself
    /// (`DedicatedServer.handleConsoleInputs`): Java's console source,
    /// `createCommandSourceStack`, has no entity, stands at the lower corner
    /// of the world spawn in its level facing 0 0, is named `Server` and
    /// has `level` (the owner's, 4). A leading slash is optional, as
    /// `performPrefixedCommand` takes either.
    pub fn run_as_server(&mut self, level: PermissionLevel, spawn: IVec3, input: &str) -> Reply {
        let line = input.trim().trim_start_matches('/');
        let names: Vec<String> = self.players.iter().map(|p| p.name.clone()).collect();
        let mut r = Reader::new(line, &names);
        let parsed = match parse::parse(&mut r) {
            Ok(c) => c,
            Err(e) => {
                let syntax = Some((line.to_string(), e.at));
                return Reply { errors: error_lines(line, &e), syntax, ..Reply::default() };
            }
        };
        if !parsed.allowed(level) {
            return Reply { errors: crate::agent::unknown_command(line).into(), ..Reply::default() };
        }
        self.spent = 0;
        let source = self.server_source(spawn, level);
        let before = self.source_name.replace("Server".into());
        let result = self.run_in_context(&source, &parsed);
        self.source_name = before;
        self.finish();
        let mut errors = std::mem::take(&mut self.failures);
        errors.extend(result.err());
        let (feedback, styled) = self.take_feedback(None, &crate::text::Text::plain("Server"));
        Reply { feedback, errors, syntax: None, styled }
    }

    /// v1.12 Track 6: takes the command's feedback, telling the operators
    /// the lines Java broadcasts ([`Self::inform_admins`]) as `shown`, the
    /// caller's display name (`caller` is `None` for the server itself).
    fn take_feedback(
        &mut self,
        caller: Option<usize>,
        shown: &crate::text::Text,
    ) -> (Vec<String>, Vec<(usize, crate::text::Text)>) {
        let mut feedback = Vec::with_capacity(self.feedback.len());
        let mut styled = Vec::new();
        for entry in std::mem::take(&mut self.feedback) {
            self.inform_admins(caller, shown, &entry, false);
            // MinecraftServer.acceptsSuccess always accepts its own lines.
            if caller.is_some() && !entry.tell {
                continue;
            }
            if let Some(text) = entry.styled {
                styled.push((feedback.len(), text));
            }
            feedback.push(entry.line);
        }
        (feedback, styled)
    }

    /// v1.12 Track 6: `CommandSourceStack.broadcastToAdmins`:
    /// `chat.type.admin` (`[%s: %s]`, grey and italic) with the source's
    /// display name, to every operator but the caller while
    /// `send_command_feedback` is on, and to the server's log while
    /// `log_admin_commands` is (except for the server's own commands).
    fn inform_admins(&mut self, caller: Option<usize>, shown: &crate::text::Text, entry: &Feedback, block: bool) {
        use crate::text::{GRAY, Style, Text};
        let logged = entry.log && (caller.is_some() || block);
        if !entry.broadcast || (block && !entry.block_output) || (!entry.tell && !logged) {
            return;
        }
        let message = entry.styled.clone().unwrap_or_else(|| Text::from(entry.line.as_str()));
        let style = Style::color(GRAY).with_italic(true);
        let told = Text::translate("[%s: %s]", &[shown.clone(), message], &style);
        if entry.tell {
            for i in 0..self.players.len() {
                if Some(i) != caller && self.players[i].session.operator {
                    self.outputs.push(Output::ChatText(self.players[i].session.id, told.clone()));
                }
            }
        }
        if logged {
            self.logged.push(told);
        }
    }

    /// Whether the command's caller may run the host-only world commands:
    /// the server itself, or the host (`players[0]` when there is one).
    pub(crate) fn caller_is_host(&self, caller: usize) -> bool {
        caller == SERVER_CALLER || (caller == 0 && !self.no_host)
    }

    /// Takes the removed entities out of their levels.
    fn finish(&mut self) {
        // v1.13 Track 7: a command further out holds entities by place.
        if self.nested > 0 {
            return;
        }
        let removed = std::mem::take(&mut self.removed);
        for (i, level) in self.levels.iter_mut().enumerate() {
            let keys: Vec<Key> = removed.iter().filter(|(l, _)| *l == i).map(|(_, k)| *k).collect();
            if !keys.is_empty() {
                let mut falling: Vec<_> = keys
                    .iter()
                    .filter_map(|k| match k {
                        Key::Passing(Passing::Falling(n)) => Some(*n),
                        _ => None,
                    })
                    .collect();
                falling.sort_unstable();
                for n in falling.into_iter().rev() {
                    level.world.remove_falling(n);
                }
                level.entities.remove_targets(keys);
            }
        }
    }

    /// `CommandSourceStack.sendSuccess(…, true)`: v1.12 Track 6: the other
    /// operators read it too ([`Self::inform_admins`]).
    fn say(&mut self, line: impl Into<String>) {
        self.said_line(line.into(), true, None);
    }

    /// v1.12 Track 6: `sendSuccess(…, false)`: a query's or list's answer,
    /// which only the caller reads.
    fn answer(&mut self, line: impl Into<String>) {
        self.said_line(line.into(), false, None);
    }

    /// v1.12 Track 6: a feedback line with Java's styles; `broadcast` as
    /// [`Self::say`] or [`Self::answer`].
    fn say_text(&mut self, text: crate::text::Text, broadcast: bool) {
        self.said_line(text.words().into_owned(), broadcast, Some(text));
    }

    fn said_line(&mut self, line: String, broadcast: bool, styled: Option<crate::text::Text>) {
        // v1.6 Track 2: a function's commands are silent.
        if !self.exec.silent {
            self.record_feedback(line, broadcast, styled);
        }
    }

    /// Keep the caller's line and the matching operator routing together.
    /// A function return has already checked its caller's silence at queue time.
    fn record_feedback(&mut self, line: String, broadcast: bool, styled: Option<crate::text::Text>) {
        if self.feedback.len() < MOST_LINES {
            self.feedback.push(Feedback {
                line,
                styled,
                tell: self.tells(),
                broadcast,
                log: broadcast && self.rules.bool("log_admin_commands"),
                block_output: broadcast && self.rules.bool("command_block_output"),
            });
        }
    }

    /// v1.8 Track 6: `CommandSourceStack.sendFailure`, a red line from a
    /// command that doesn't throw; silent in a function like [`Self::say`].
    fn complain(&mut self, line: impl Into<String>) {
        if self.failures.len() < MOST_LINES && !self.exec.silent {
            self.failures.push(line.into());
        }
    }

    /// `rules.get(SEND_COMMAND_FEEDBACK)`.
    fn tells(&self) -> bool {
        self.rules.bool("send_command_feedback")
    }

    pub fn level_of(&self, dimension: Dimension) -> Option<usize> {
        self.levels.iter().position(|l| l.dimension == dimension)
    }

    /// The borrowed indices of previously resolved targets must not change
    /// when a function opens another level. Usually the app already lent
    /// them in order so a selector can take the direct path.
    fn levels_in_order(&self) -> impl Iterator<Item = (usize, &LevelRef<'a>)> {
        let mut indices = Vec::new();
        if !self.levels.is_sorted_by_key(|l| l.dimension.level_order()) {
            indices.extend(0..self.levels.len());
            indices.sort_unstable_by_key(|&i| self.levels[i].dimension.level_order());
        }
        (0..self.levels.len()).map(move |i| {
            let index = indices.get(i).copied().unwrap_or(i);
            (index, &self.levels[index])
        })
    }

    /// Make the level available without generating a chunk. In particular,
    /// a function can use `forceload` before anyone has visited this level.
    /// Keep existing indices stable for selectors already being evaluated.
    pub(crate) fn prepare_level(&mut self, dimension: Dimension) {
        if self.level_of(dimension).is_none()
            && let Some(open) = &mut self.open_level
            && let Some(level) = open(dimension)
        {
            self.levels.push(level);
        }
    }

    /// A command batch keeps vector indices stable until `finish`, but a
    /// removed object immediately releases its UUID. A later line can use
    /// it again, so skip the tombstone during the search, not afterwards.
    pub(crate) fn find_live_uuid(&self, l: usize, uuid: crate::entity::holder::Uuid) -> Option<Key> {
        if !uuid.is_some() {
            return None;
        }
        let level = self.levels.get(l)?;
        level
            .entities
            .command_targets(level.world.falling_blocks().len())
            .find(|&k| level.target_uuid(k) == Some(uuid) && self.exists(Target::Entity(l, k)))
    }

    pub fn exists(&self, t: Target) -> bool {
        match t {
            Target::Player(i) => i < self.players.len(),
            Target::Entity(l, k) => !self.removed.contains(&(l, k)),
        }
    }

    pub fn alive(&self, t: Target) -> bool {
        match t {
            Target::Player(i) => !self.players[i].session.vitals.is_dead(),
            Target::Entity(l, k) => self.levels[l].entities.target_alive(k),
        }
    }

    /// `Entity.level()`: a player's own level (v1.12 Track 1), the one a
    /// player between levels is bound for.
    pub fn dimension_of(&self, t: Target) -> Dimension {
        match t {
            Target::Player(i) if let Some(&(d, _)) = self.player_levels.get(i) => d,
            Target::Player(0)
                if !self.no_host
                    && let Some(d) = self.host_dimension =>
            {
                d
            }
            Target::Player(_) => self.dimension,
            Target::Entity(l, _) => self.levels[l].dimension,
        }
    }

    /// v1.12 Track 1: whether `t` is among the entities of level `d`
    /// (`ServerLevel.getEntities` and `getPlayers`): a player between
    /// levels is in none.
    pub fn in_level(&self, t: Target, d: Dimension) -> bool {
        match t {
            Target::Player(i) => match self.player_levels.get(i) {
                Some(&(level, inside)) => inside && level == d,
                None => self.dimension_of(t) == d,
            },
            Target::Entity(l, _) => self.levels[l].dimension == d,
        }
    }

    /// v1.12 Track 1: the loaded level player `i` is in (or bound for).
    pub(crate) fn player_level(&self, i: usize) -> Option<usize> {
        self.level_of(self.dimension_of(Target::Player(i)))
    }

    pub fn placement(&self, t: Target) -> Placement {
        match t {
            Target::Player(i) => {
                let p = &self.players[i].session.player;
                let (yaw, pitch) = crate::agent::command::java_rotation(p.yaw, p.pitch);
                let aabb = p.collision_shape().aabb(p.pos);
                Placement { pos: p.pos, rotation: [yaw, pitch], aabb, eye_height: p.eye().y - p.pos.y }
            }
            Target::Entity(l, k) => match k {
                Key::Passing(p) => {
                    self.levels[l].entities.sight(self.levels[l].world.falling_blocks(), p).map(|s| s.at)
                }
                _ => self.levels[l].entities.target_placement(k),
            }
            .unwrap_or(Placement {
                pos: DVec3::ZERO,
                rotation: [0.0; 2],
                aabb: (DVec3::ZERO, DVec3::ZERO),
                eye_height: 0.0,
            }),
        }
    }

    /// `Entity.getDisplayName`.
    pub fn name(&self, t: Target) -> String {
        match t {
            Target::Player(i) => self.players[i].name.clone(),
            Target::Entity(l, k @ Key::Passing(Passing::Falling(_))) => self.levels[l]
                .target_map_data(k)
                .and_then(|(map, _)| map.name.as_str())
                .map_or_else(|| self.levels[l].entities.target_name(k), str::to_owned),
            Target::Entity(l, k) => self.levels[l].entities.target_name(k),
        }
    }

    pub fn type_of(&self, t: Target) -> String {
        match t {
            Target::Player(_) => "player".into(),
            Target::Entity(l, k) => self.levels[l].entities.target_type(k),
        }
    }

    pub fn tags(&self, t: Target) -> Tags {
        match t {
            Target::Player(i) => self.players[i].session.tags,
            Target::Entity(l, Key::Passing(Passing::Falling(i))) => {
                self.levels[l].world.falling_blocks()[i].identity.tags
            }
            Target::Entity(l, k) => self.levels[l].entities.target_tags(k).unwrap_or_default(),
        }
    }

    /// Where `source` measures coordinates from.
    fn at(&self, source: &Source) -> At {
        let anchor = if source.eyes { source.entity.map_or(0.0, |t| self.placement(t).eye_height) } else { 0.0 };
        At { pos: source.pos, rotation: source.rotation, anchor }
    }
}
