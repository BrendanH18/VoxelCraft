//! Java's command trees for the commands this module runs, as one parser.
//! Each argument offers its suggestions as it is reached.

use glam::DVec3;

use super::blocks::{BlockArg, BlockTest, CloneMode, FillMode, Mask};
use super::reader::{Parse, Position, Reader, Rotation, rotation};
use super::selector::{ENTITIES, ENTITY, PLAYER, PLAYERS, Selector, itself};
use super::{SOUND_SOURCES, TitleChange, WorldCommand};
use crate::advancement::{self, AdvancementId};
use crate::agent::PermissionLevel;
use crate::agent::command::EffectChange;
use crate::agent::item_argument;
use crate::crafting::book::RecipeId;
use crate::enchant::Enchantment;
use crate::entity::custom::{Summoned, full_id};
use crate::inventory::Stack;
use crate::particles::Kind as ParticleKind;
use crate::rules::GameMode;
use crate::simulation::damage::DamageType;
use crate::simulation::effects::{self, Effect};
use crate::world::terrain::Dimension;

/// `TeleportCommand.LookAt` and `/rotate`'s turn.
#[derive(Clone, Debug)]
pub enum Facing {
    Rotation(Rotation),
    Position(Position),
    Entity(Selector, bool),
}

#[derive(Clone, Debug)]
pub enum Destination {
    Position(Position, Option<Facing>),
    Entity(Selector),
}

/// `/advancement`'s `only`, `from`, `until`, `through` and `everything`.
#[derive(Clone, Debug)]
pub enum Wanted {
    Only(AdvancementId, Option<String>),
    From(AdvancementId),
    Until(AdvancementId),
    Through(AdvancementId),
    Everything,
}

/// What `/clear` takes.
#[derive(Clone, Debug)]
pub enum ItemTest {
    Any,
    Item(String),
    Tag(String),
    /// v1.8 Track 6: an item, tag or `*` with `[…]` component tests.
    With(Box<ItemTest>, super::item_predicate::Conditions),
}

impl ItemTest {
    pub fn matches(&self, s: &Stack) -> bool {
        match self {
            ItemTest::Any => true,
            ItemTest::With(item, tests) => item.matches(s) && super::item_predicate::matches(tests, s),
            ItemTest::Item(id) => crate::content::advanced_tooltip::java_id(s) == *id,
            ItemTest::Tag(tag) => {
                let id = crate::content::advanced_tooltip::java_id(s);
                super::tags::tagged("item", tag, id.trim_start_matches("minecraft:"))
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heightmap {
    WorldSurface,
    MotionBlocking,
    MotionBlockingNoLeaves,
    OceanFloor,
}

/// An `if`/`unless` condition.
#[derive(Clone, Debug)]
pub enum Condition {
    Block(Position, BlockTest),
    Blocks([Position; 3], bool),
    Entity(Selector),
    Dimension(Dimension),
    Biome(Position, String),
    Loaded(Position),
    Score(Box<super::scoreboard::ScoreTest>),
    /// v1.5 Track 3: `data <target> <path>`.
    Data(super::data::DataTarget, super::nbt_path::NbtPath),
    /// v1.6 Track 3: `predicate <id or inline>`.
    Predicate(super::items::ArgOf<crate::loot_data::Condition>),
    /// v1.7 Track 6: `items <holder> <slots> <item_predicate>`.
    Items(Box<(super::items::Holder, super::items::SlotArg, ItemTest)>),
    /// v1.7 Track 6: `slots <holder> <slots>`.
    Slots(Box<(super::items::Holder, super::items::SlotArg)>),
    /// v1.7 Track 6: `stopwatch <id> <range>`, in seconds.
    Stopwatch(String, super::reader::Range),
}

/// One step of `/execute`.
#[derive(Clone, Debug)]
pub enum Step {
    As(Selector),
    At(Selector),
    Positioned(Position),
    PositionedAs(Selector),
    PositionedOver(Heightmap),
    Rotated(Rotation),
    RotatedAs(Selector),
    Facing(Position),
    FacingEntity(Selector, bool),
    Align([bool; 3]),
    Anchored(bool),
    In(Dimension),
    If(bool, Condition),
    /// v1.5 Track 3: `store result|success …`.
    Store(super::data::Store),
    /// v1.6 Track 2: `on <relation>`.
    On(crate::entity::relations::Relation),
    /// v1.6 Track 2: `summon <entity>` (`None` a lightning bolt).
    Summon(Option<Summoned>),
    SummonDisplay(crate::entity::display::Kind),
    /// v1.6 Track 2: `if|unless function <name>`.
    IfFunction(bool, super::function::FunctionRef),
}

/// A particle type and its options.
#[derive(Clone, Debug, PartialEq)]
pub enum Particle {
    Plain(ParticleKind),
    Block(BlockArg),
    Item(crate::item::Item),
    Explosion(bool),
    /// v1.12 Track 6: `falling_dust` of a block state.
    FallingDust(crate::world::block::Block),
    /// v1.12 Track 6: `block_marker`, `dust_pillar` or `block_crumble` of
    /// a block state.
    BlockOption(crate::particles::BlockOption, crate::world::block::Block),
    /// v1.14 Track 8: a type with options of its own (`dust`, `trail`...),
    /// and the colour they give it, if any.
    Detailed(ParticleKind, crate::particles::Detail, Option<[f32; 4]>),
    /// v1.14 Track 8: `gust_emitter_large` or `gust_emitter_small`.
    GustEmitter(bool),
    /// v1.14 Track 8: a type each client makes of an event and its data (a
    /// geyser, a leaf).
    Event(crate::particles::Event, u32),
}

/// v1.9 Track 7: `/effect` as Java 26.4 has it (`EffectCommands` with a
/// `ResourceOrTagArgument`): one effect or every effect of a
/// `mob_effect` tag, in the tag's order.
#[derive(Clone, Debug, PartialEq)]
pub enum EffectCmd {
    /// The effects; the typed seconds (`None`: each effect's default), or
    /// `infinite`; the amplifier; whether particles show.
    Give { effects: Vec<Effect>, seconds: Option<u32>, infinite: bool, amplifier: u8, particles: bool },
    /// Removes those effects, or every effect.
    Clear(Option<Vec<Effect>>),
}

impl EffectCmd {
    /// One effect's change, as `EffectCommands.computeDurationInTicks` has it.
    pub fn change(&self, e: Effect) -> EffectChange {
        match self {
            EffectCmd::Give { seconds, infinite, amplifier, particles, .. } => {
                let ticks = if *infinite { effects::INFINITE } else { e.command_duration_ticks(*seconds) };
                EffectChange::Give(e, ticks, *amplifier, *particles)
            }
            EffectCmd::Clear(_) => EffectChange::Clear(Some(e)),
        }
    }
}

#[derive(Clone, Debug)]
pub enum Cmd {
    Execute(Vec<Step>, Option<Box<Cmd>>),
    Advancement {
        grant: bool,
        targets: Selector,
        wanted: Wanted,
    },
    /// v1.5 Track 3.
    BossBar(super::bossbar::BossBarCmd),
    /// v1.6 Track 1: `/datapack` and `/reload`.
    DataPack(super::datapack::DataPackCmd),
    Clear(Selector, ItemTest, Option<i32>),
    Clone {
        from: Option<Dimension>,
        to: Option<Dimension>,
        corners: [Position; 3],
        mask: Mask,
        mode: CloneMode,
        strict: bool,
    },
    /// v1.5 Track 3.
    Data(Box<super::data::DataCmd>),
    Damage {
        target: Selector,
        amount: f32,
        kind: DamageType,
        at: Option<Position>,
        by: Option<Selector>,
    },
    Effect(Selector, EffectCmd),
    Enchant(Selector, Enchantment, u8),
    Fill {
        corners: [Position; 2],
        block: BlockArg,
        mode: FillMode,
        filter: Option<BlockTest>,
        strict: bool,
    },
    Gamemode(GameMode, Selector),
    Give(Selector, Stack, i32),
    /// v1.6 Track 3.
    Item(Box<super::items::ItemCmd>),
    Kill(Selector),
    /// v1.6 Track 3.
    Loot(Box<super::loot::LootCmd>),
    Particle {
        id: String,
        particle: Particle,
        pos: Position,
        delta: DVec3,
        speed: f32,
        count: i32,
        force: bool,
        viewers: Option<Selector>,
    },
    PlaySound {
        sound: String,
        source: usize,
        targets: Selector,
        pos: Position,
        volume: f32,
        pitch: f32,
        min: f32,
    },
    /// v1.6 Track 3.
    Random(super::random::RandomCmd),
    Recipe {
        give: bool,
        targets: Selector,
        recipe: Option<RecipeId>,
    },
    Rotate(Selector, Facing),
    Say(String),
    SetBlock {
        pos: Position,
        block: BlockArg,
        data: Option<crate::nbt::Compound>,
        mode: FillMode,
        strict: bool,
    },
    Spawnpoint(Selector, Position, Option<Rotation>),
    SetWorldSpawn(Position, Option<Rotation>),
    /// The type (`None` for lightning), where, and v1.5 Track 3's NBT.
    Summon(Option<Summoned>, Position, Option<crate::nbt::Compound>),
    /// v1.14 Track 19: `/summon` of a minecart.
    SummonCart(crate::entity::minecart::CartKind, Position, Option<crate::nbt::Compound>),
    SummonDisplay(crate::entity::display::Kind, Position, Option<crate::nbt::Compound>),
    TagAdd(Selector, String),
    TagRemove(Selector, String),
    TagList(Selector),
    Teleport(Selector, Destination),
    /// The change, and (v1.8 Track 5) the component a title, subtitle or
    /// action bar resolves for each player.
    Title(Selector, TitleChange, Option<Box<super::text::Component>>),
    Xp {
        targets: Selector,
        amount: i32,
        set: bool,
        levels: bool,
    },
    XpQuery(Selector, bool),
    /// `/scoreboard`, `/team` and `/trigger` (v1.5).
    Score(super::scoreboard::ScoreCmd),
    /// A command about the world that reads no position or target.
    World(WorldCommand),
    /// v1.6 Track 2: `/function`, `/return` and `/schedule`.
    Function(Box<super::function::FunctionCmd>),
    /// v1.7 Track 6: `/attribute`.
    Attribute(Box<super::attribute::AttrCmd>),
    /// v1.7 Track 6: `/msg`, `/me`, `/teammsg`, `/list`, `/tellraw` and
    /// `/stopsound`.
    Chat(Box<super::chat::ChatCmd>),
    /// v1.7 Track 6: `/ride` and `/spectate`.
    Ride(Box<super::riding::RideCmd>),
    /// v1.7 Track 6: `/stopwatch`.
    Stopwatch(super::stopwatch::StopwatchCmd),
    /// v1.7 Track 5: `/worldborder`.
    WorldBorder(super::world_border::BorderCmd),
    /// v1.7 Track 5: `/tick`.
    Tick(super::tick::TickCmd),
    /// v1.7 Track 5: `/forceload`.
    Forceload(super::forceload::ForceloadCmd),
    /// v1.7 Track 5: `/fillbiome`.
    FillBiome(Box<super::fillbiome::FillBiomeCmd>),
    /// v1.7 Track 5: `/place`.
    Place(Box<super::place::PlaceCmd>),
    /// v1.7 Track 5: `/spreadplayers`.
    Spread(Box<super::spread::SpreadCmd>),
    /// v1.8 Track 6: `/compute`.
    Compute(Box<super::compute::ComputeCmd>),
    /// v1.8 Track 6: `/swing`.
    Swing(Box<super::swing::SwingCmd>),
    /// v1.8 Track 7: `/waypoint`.
    Waypoint(Box<super::waypoint::WaypointCmd>),
    /// v1.8 Track 7: `/dialog`.
    Dialog(Box<super::dialog::DialogCmd>),
    /// v1.12 Track 2: `/locate`.
    Locate(super::locate::Locate),
    /// v1.13 Track 7: a command a mod registered.
    Mod(Box<super::modded::ModCmd>),
}

pub(super) const ROOTS: [&str; 69] = [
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
    "clear",
    "clone",
    "damage",
    "data",
    "datapack",
    "defaultgamemode",
    "difficulty",
    "effect",
    "enchant",
    "execute",
    "experience",
    "fill",
    "fillbiome",
    "forceload",
    "function",
    "gamemode",
    "gamerule",
    "give",
    "item",
    "kill",
    "loot",
    "particle",
    "place",
    "playsound",
    "random",
    "recipe",
    "reload",
    "return",
    "rotate",
    "say",
    "schedule",
    "scoreboard",
    "seed",
    "setblock",
    "setworldspawn",
    "spawnpoint",
    "spreadplayers",
    "summon",
    "tag",
    "team",
    "teleport",
    "tick",
    "time",
    "title",
    "tp",
    "trigger",
    "weather",
    "worldborder",
    "xp",
    // v1.8 Track 6.
    "compute",
    "swing",
    // v1.8 Track 7.
    "waypoint",
    "dialog",
    // v1.12 Track 2.
    "locate",
];

/// A whole command line, without its slash.
pub fn parse(r: &mut Reader) -> Parse<Cmd> {
    let out = command(r)?;
    if !r.done() {
        if r.rest().trim().is_empty() {
            return r.incomplete();
        }
        return r.error("Incorrect argument for command");
    }
    Ok(out)
}

/// The deepest a command may nest commands (`execute … run`, `return run`):
/// beyond any real one (a chat line fits 21 `execute run`s), and well
/// within a 2 MiB thread stack on every platform (256 overflowed macOS's
/// test threads in CI). Java's Brigadier has no limit but its own stack.
const MOST_NESTED: u32 = 64;

pub(super) fn command(r: &mut Reader) -> Parse<Cmd> {
    if r.depth >= MOST_NESTED {
        return r.error("Command nested too deeply");
    }
    r.depth += 1;
    let cmd = command_at_depth(r);
    r.depth -= 1;
    cmd
}

fn command_at_depth(r: &mut Reader) -> Parse<Cmd> {
    r.command_start = r.at;
    if !r.rest().starts_with("minecraft:") {
        r.suggest(r.at, ROOTS);
        // v1.13 Track 7.
        if super::modded::any() && r.offers(r.at) {
            r.suggest(r.at, super::modded::words(r.rest()));
        }
    }
    let start = r.at;
    let word = r.token();
    if !ROOTS.contains(&word) {
        if let Some(command) = super::modded::find(word) {
            return super::modded::parse(command, r);
        }
        return r.error_at(start, "Unknown or incomplete command. See below for error");
    }
    match word {
        "advancement" => advancement(r),
        // v1.7 Track 6.
        "attribute" => Ok(Cmd::Attribute(Box::new(super::attribute::parse(r)?))),
        "list" | "me" | "msg" | "stopsound" | "teammsg" | "tell" | "tellraw" | "tm" | "w" => {
            Ok(Cmd::Chat(Box::new(super::chat::parse(word, r)?)))
        }
        "ride" | "spectate" => Ok(Cmd::Ride(Box::new(super::riding::parse(word, r)?))),
        "stopwatch" => Ok(Cmd::Stopwatch(super::stopwatch::parse(r)?)),
        // v1.8 Track 6.
        "compute" => Ok(Cmd::Compute(Box::new(super::compute::parse(r)?))),
        "swing" => Ok(Cmd::Swing(Box::new(super::swing::parse(r)?))),
        "bossbar" => Ok(Cmd::BossBar(super::bossbar::parse(r)?)),
        "datapack" => Ok(Cmd::DataPack(super::datapack::parse(r)?)),
        "reload" => Ok(Cmd::DataPack(super::datapack::DataPackCmd::Reload)),
        "data" => Ok(Cmd::Data(Box::new(super::data::parse(r)?))),
        // v1.12 Track 2.
        "locate" => Ok(Cmd::Locate(super::locate::parse(r)?)),
        "clear" => {
            if !r.more()? {
                return Ok(Cmd::Clear(itself(), ItemTest::Any, None));
            }
            let targets = Selector::parse(r, PLAYERS)?;
            if !r.more()? {
                return Ok(Cmd::Clear(targets, ItemTest::Any, None));
            }
            let item = item_test(r)?;
            let most = if r.more()? { Some(r.int(0, i32::MAX)?) } else { None };
            Ok(Cmd::Clear(targets, item, most))
        }
        "clone" => clone(r),
        "damage" => damage(r),
        "effect" => effect(r),
        "enchant" => {
            r.space()?;
            let targets = Selector::parse(r, ENTITIES)?;
            r.space()?;
            let at = r.at;
            r.suggest(at, Enchantment::ALL.iter().map(|e| e.display_name().to_lowercase().replace(' ', "_")));
            let id = r.id()?;
            let Some(e) = Enchantment::from_name(id) else {
                return r.error_at(at, format!("Can't find element 'minecraft:{id}' of type 'minecraft:enchantment'"));
            };
            let level = if r.more()? { r.int(0, i32::MAX)? } else { 1 };
            Ok(Cmd::Enchant(targets, e, level.min(255) as u8))
        }
        "execute" => execute(r),
        "fill" => fill(r),
        "function" | "return" | "schedule" => Ok(Cmd::Function(Box::new(super::function::parse(word, r)?))),
        "gamemode" => {
            r.space()?;
            let at = r.at;
            r.suggest(at, GameMode::ALL.map(GameMode::name));
            let name = r.unquoted();
            let Some(mode) = GameMode::ALL.into_iter().find(|m| m.name() == name) else {
                return r.error_at(at, format!("Unknown game mode: {name}"));
            };
            let targets = if r.more()? { Selector::parse(r, PLAYERS)? } else { itself() };
            Ok(Cmd::Gamemode(mode, targets))
        }
        "give" => {
            r.space()?;
            let targets = Selector::parse(r, PLAYERS)?;
            r.space()?;
            let stack = item(r)?;
            let count = if r.more()? { r.int(1, i32::MAX)? } else { 1 };
            Ok(Cmd::Give(targets, stack, count))
        }
        "item" => Ok(Cmd::Item(Box::new(super::items::parse(r)?))),
        "kill" => Ok(Cmd::Kill(if r.more()? { Selector::parse(r, ENTITIES)? } else { itself() })),
        "loot" => Ok(Cmd::Loot(Box::new(super::loot::parse(r)?))),
        "random" => Ok(Cmd::Random(super::random::parse(r)?)),
        // v1.7 Track 5.
        "worldborder" => Ok(Cmd::WorldBorder(super::world_border::parse(r)?)),
        "tick" => Ok(Cmd::Tick(super::tick::parse(r)?)),
        "forceload" => Ok(Cmd::Forceload(super::forceload::parse(r)?)),
        "fillbiome" => Ok(Cmd::FillBiome(Box::new(super::fillbiome::parse(r)?))),
        "place" => Ok(Cmd::Place(Box::new(super::place::parse(r)?))),
        "spreadplayers" => Ok(Cmd::Spread(Box::new(super::spread::parse(r)?))),
        // v1.8 Track 7.
        "waypoint" => Ok(Cmd::Waypoint(Box::new(super::waypoint::parse(r)?))),
        "dialog" => Ok(Cmd::Dialog(Box::new(super::dialog::parse(r)?))),
        "particle" => particle(r),
        "playsound" => playsound(r),
        "recipe" => {
            r.space()?;
            let give = r.literal(&["give", "take"])? == "give";
            r.space()?;
            let targets = Selector::parse(r, PLAYERS)?;
            r.space()?;
            let at = r.at;
            r.suggest(at, RecipeId::all().map(RecipeId::name).chain(["*".into()]));
            if r.eat('*') {
                return Ok(Cmd::Recipe { give, targets, recipe: None });
            }
            let id = r.id()?;
            match RecipeId::from_name(id) {
                Some(recipe) => Ok(Cmd::Recipe { give, targets, recipe: Some(recipe) }),
                None => r.error_at(
                    at,
                    format!("Can't find element '{}' of type 'minecraft:recipe'", crate::loot_data::full_id(id)),
                ),
            }
        }
        "rotate" => {
            r.space()?;
            let target = Selector::parse(r, ENTITY)?;
            r.space()?;
            match facing(r)? {
                Some(f) => Ok(Cmd::Rotate(target, f)),
                None => Ok(Cmd::Rotate(target, Facing::Rotation(rotation(r)?))),
            }
        }
        "say" => {
            r.space()?;
            let text = r.rest().to_string();
            r.at = r.text.len();
            if text.is_empty() { r.incomplete() } else { Ok(Cmd::Say(text)) }
        }
        "setblock" => {
            r.space()?;
            let pos = Position::parse(r, false, true)?;
            r.space()?;
            let (block, data) = BlockArg::setblock(r)?;
            let (mut mode, mut strict) = (FillMode::Replace, false);
            if r.more()? {
                match r.literal(&["destroy", "keep", "replace", "strict"])? {
                    "destroy" => mode = FillMode::Destroy,
                    "keep" => mode = FillMode::Keep,
                    "strict" => strict = true,
                    _ => {}
                }
            }
            Ok(Cmd::SetBlock { pos, block, data, mode, strict })
        }
        "setworldspawn" => {
            let pos = if r.more()? { Position::parse(r, false, true)? } else { super::reader::HERE };
            let turn = if r.more()? { Some(rotation(r)?) } else { None };
            Ok(Cmd::SetWorldSpawn(pos, turn))
        }
        "spawnpoint" => {
            let targets = if r.more()? { Selector::parse(r, PLAYERS)? } else { itself() };
            let pos = if r.more()? { Position::parse(r, false, true)? } else { super::reader::HERE };
            let turn = if r.more()? { Some(rotation(r)?) } else { None };
            Ok(Cmd::Spawnpoint(targets, pos, turn))
        }
        "summon" => {
            r.space()?;
            let at = r.at;
            let carts = super::carts::KINDS.iter().map(|(id, _)| (*id).into());
            r.suggest(at, Summoned::ids().chain(["lightning_bolt".into()]).chain(carts).chain(super::displays::ids()));
            let id = r.id()?;
            let kind = Summoned::from_id(id);
            let cart = super::carts::from_id(id).filter(|_| kind.is_none());
            let display = crate::entity::display::Kind::from_id(id);
            if kind.is_none() && cart.is_none() && display.is_none() && id != "lightning_bolt" {
                return r.error_at(at, format!("Can't find element '{}' of type 'minecraft:entity_type'", full_id(id)));
            }
            let pos = if r.more()? { Position::parse(r, true, false)? } else { super::reader::HERE };
            let nbt = if r.more()? { Some(super::nbt_path::compound(r)?) } else { None };
            if let Some(display) = display {
                return Ok(Cmd::SummonDisplay(display, pos, nbt));
            }
            Ok(match cart {
                Some(cart) => Cmd::SummonCart(cart, pos, nbt),
                None => Cmd::Summon(kind, pos, nbt),
            })
        }
        "tag" => {
            r.space()?;
            let targets = Selector::parse(r, ENTITIES)?;
            r.space()?;
            let what = r.literal(&["add", "list", "remove"])?;
            if what == "list" {
                return Ok(Cmd::TagList(targets));
            }
            r.space()?;
            let word = r.unquoted().to_string();
            if word.is_empty() {
                return r.incomplete();
            }
            Ok(if what == "add" { Cmd::TagAdd(targets, word) } else { Cmd::TagRemove(targets, word) })
        }
        "title" => title(r),
        "scoreboard" => Ok(Cmd::Score(super::scoreboard::scoreboard(r)?)),
        "team" => Ok(Cmd::Score(super::scoreboard::team(r)?)),
        "trigger" => Ok(Cmd::Score(super::scoreboard::trigger(r)?)),
        "tp" | "teleport" => teleport(r),
        "xp" | "experience" => xp(r),
        // World commands: their own parser reads the rest.
        _ => {
            let line = r.text[start..].to_string();
            r.at = r.text.len();
            if let Err(e) = crate::agent::Command::parse(&line) {
                return r.error_at(start, e);
            }
            Ok(Cmd::World(WorldCommand(line)))
        }
    }
}

fn dimension(r: &mut Reader) -> Parse<Dimension> {
    let at = r.at;
    if r.offers(at) {
        let levels = crate::world::custom_dimension::all();
        r.suggest(at, levels.iter().map(|d| crate::datapack::bare(d.id())));
    }
    let id = r.id()?;
    match Dimension::from_id(id) {
        Some(d) => Ok(d),
        None => r.error_at(at, format!("Unknown dimension '{}'", full_id(id))),
    }
}

/// `minecraft:overworld`.
pub fn dimension_id(d: Dimension) -> &'static str {
    d.id()
}

/// Java's items, then the mods' by their whole ids (v1.13 Track 8).
fn suggest_items(r: &mut Reader, at: usize) {
    r.suggest(at, crate::java_registry::registry_names()["items"].as_object().into_iter().flat_map(|m| m.keys()));
    r.suggest(at, crate::mods::content::item_ids().map(|(id, _)| id));
}

/// `ItemArgument`.
pub(super) fn item(r: &mut Reader) -> Parse<Stack> {
    let start = r.at;
    suggest_items(r, start);
    let text = &r.rest()[..item_argument::token_end(r.rest())];
    if text.is_empty() {
        return r.incomplete();
    }
    let id = text.split('[').next().unwrap_or(text);
    if crate::java_registry::item(id, "").is_none() && crate::item::Item::from_name(id).is_none() {
        return r.error_at(start, format!("Unknown item '{}'", crate::loot_data::full_id(id)));
    }
    match item_argument::parse(text) {
        Ok(stack) => {
            r.at += text.len();
            Ok(stack)
        }
        Err(e) => r.error_at(start, e),
    }
}

pub(super) fn item_test(r: &mut Reader) -> Parse<ItemTest> {
    let item = item_kind(r)?;
    // v1.8 Track 6: `ComponentPredicateParser`'s `[…]`.
    if r.peek() == Some('[') {
        return Ok(ItemTest::With(Box::new(item), super::item_predicate::parse(r)?));
    }
    Ok(item)
}

/// An item id, `#tag` or `*`.
fn item_kind(r: &mut Reader) -> Parse<ItemTest> {
    let start = r.at;
    if r.eat('*') {
        return Ok(ItemTest::Any);
    }
    if r.eat('#') {
        r.suggest(r.at, super::tags::names(crate::datapack::active::active().as_deref(), "item"));
        let tag = r.id()?.to_string();
        if !super::tags::known("item", &tag) {
            return r.error_at(start, format!("Unknown item tag '{}'", crate::loot_data::full_id(&tag)));
        }
        return Ok(ItemTest::Tag(tag));
    }
    suggest_items(r, start);
    let id = r.id()?;
    let Some(item) = crate::java_registry::item(id, "").or_else(|| crate::item::Item::from_name(id)) else {
        return r.error_at(start, format!("Unknown item '{}'", crate::loot_data::full_id(id)));
    };
    Ok(ItemTest::Item(crate::content::advanced_tooltip::java_id(&Stack::new(item, 1))))
}

fn advancement(r: &mut Reader) -> Parse<Cmd> {
    r.space()?;
    let grant = r.literal(&["grant", "revoke"])? == "grant";
    r.space()?;
    let targets = Selector::parse(r, PLAYERS)?;
    r.space()?;
    let what = r.literal(&["everything", "from", "only", "through", "until"])?;
    if what == "everything" {
        return Ok(Cmd::Advancement { grant, targets, wanted: Wanted::Everything });
    }
    r.space()?;
    let at = r.at;
    r.suggest(at, advancement::all().iter().map(|a| a.key.as_str()));
    let key = r.id()?;
    let Some(id) = advancement::by_key(key) else {
        return r.error_at(
            at,
            format!("Can't find element '{}' of type 'minecraft:advancement'", crate::loot_data::full_id(key)),
        );
    };
    let wanted = match what {
        "from" => Wanted::From(id),
        "until" => Wanted::Until(id),
        "through" => Wanted::Through(id),
        _ if r.more()? => {
            r.suggest(r.at, advancement::get(id).criteria.iter().map(|c| c.name.as_str()));
            // `StringArgumentType.greedyString`.
            let criterion = r.rest().to_string();
            r.at = r.text.len();
            Wanted::Only(id, Some(criterion))
        }
        _ => Wanted::Only(id, None),
    };
    Ok(Cmd::Advancement { grant, targets, wanted })
}

fn clone(r: &mut Reader) -> Parse<Cmd> {
    r.space()?;
    let from = named_dimension(r, "from")?;
    let begin = Position::parse(r, false, true)?;
    r.space()?;
    let end = Position::parse(r, false, true)?;
    r.space()?;
    let to = named_dimension(r, "to")?;
    let dest = Position::parse(r, false, true)?;
    let (mut mask, mut mode, mut strict) = (Mask::All, CloneMode::Normal, false);
    let mut words: Vec<&'static str> = vec!["filtered", "force", "masked", "move", "normal", "replace", "strict"];
    while r.more()? {
        match r.literal(&words)? {
            "strict" => {
                strict = true;
                words.retain(|w| *w != "strict");
                continue;
            }
            "masked" => mask = Mask::NotAir,
            "filtered" => {
                r.space()?;
                mask = Mask::Matching(BlockTest::parse(r)?);
            }
            "replace" => {}
            word => {
                mode = match word {
                    "force" => CloneMode::Force,
                    "move" => CloneMode::Move,
                    _ => CloneMode::Normal,
                };
                break;
            }
        }
        words = vec!["force", "move", "normal"];
    }
    Ok(Cmd::Clone { from, to, corners: [begin, end, dest], mask, mode, strict })
}

fn named_dimension(r: &mut Reader, word: &'static str) -> Parse<Option<Dimension>> {
    r.suggest(r.at, [word]);
    if !r.rest().starts_with(word) {
        return Ok(None);
    }
    r.literal(&[word])?;
    r.space()?;
    let d = dimension(r)?;
    r.space()?;
    Ok(Some(d))
}

fn damage(r: &mut Reader) -> Parse<Cmd> {
    r.space()?;
    let target = Selector::parse(r, ENTITY)?;
    r.space()?;
    let amount = r.float(0.0, f32::MAX)?;
    let (mut kind, mut at, mut by) = (DamageType::Generic, None, None);
    if r.more()? {
        let start = r.at;
        r.suggest(start, DamageType::ALL.iter().map(|d| d.id()));
        let id = r.id()?;
        let Some(found) = DamageType::from_id(id) else {
            return r.error_at(start, format!("Can't find element 'minecraft:{id}' of type 'minecraft:damage_type'"));
        };
        kind = found;
        if r.more()? {
            if r.literal(&["at", "by"])? == "at" {
                r.space()?;
                at = Some(Position::parse(r, true, false)?);
            } else {
                r.space()?;
                let direct = Selector::parse(r, ENTITY)?;
                // `from <cause>`: who is blamed for it.
                by = Some(direct);
                if r.more()? {
                    r.literal(&["from"])?;
                    r.space()?;
                    by = Some(Selector::parse(r, ENTITY)?);
                }
            }
        }
    }
    Ok(Cmd::Damage { target, amount, kind, at, by })
}

fn effect(r: &mut Reader) -> Parse<Cmd> {
    r.space()?;
    let give = r.literal(&["clear", "give"])? == "give";
    if !give && !r.more()? {
        return Ok(Cmd::Effect(itself(), EffectCmd::Clear(None)));
    }
    if give {
        r.space()?;
    }
    let targets = Selector::parse(r, ENTITIES)?;
    if !give && !r.more()? {
        return Ok(Cmd::Effect(targets, EffectCmd::Clear(None)));
    }
    if give {
        r.space()?;
    }
    // v1.9 Track 7: 26.4's `ResourceOrTagArgument`: an effect, or `#` and a
    // `mob_effect` tag (the packs' own; Java ships none).
    let at = r.at;
    let packs = crate::datapack::active::active();
    let tags = super::tags::names(packs.as_deref(), "mob_effect")
        .map(|t| if t.contains(':') { format!("#{t}") } else { format!("#minecraft:{t}") });
    r.suggest(at, Effect::ALL.iter().map(|e| e.id().to_string()).chain(tags));
    let effects = if r.rest().starts_with('#') {
        r.at += 1;
        let id = r.id()?;
        if !super::tags::known("mob_effect", id) {
            let name = if id.contains(':') { id.to_string() } else { format!("minecraft:{id}") };
            return r.error_at(at, format!("Can't find tag '{name}' of type 'minecraft:mob_effect'"));
        }
        super::tags::values("mob_effect", id).iter().filter_map(|v| Effect::from_id(v)).collect()
    } else {
        let id = r.id()?;
        let Some(e) = Effect::from_id(id) else {
            return r.error_at(at, format!("Can't find element 'minecraft:{id}' of type 'minecraft:mob_effect'"));
        };
        vec![e]
    };
    if !give {
        return Ok(Cmd::Effect(targets, EffectCmd::Clear(Some(effects))));
    }
    let (mut seconds, mut infinite, mut amplifier, mut particles) = (None, false, 0, true);
    if r.more()? {
        r.suggest(r.at, ["infinite"]);
        if r.rest().split(' ').next() == Some("infinite") {
            r.token();
            infinite = true;
        } else {
            seconds = Some(r.int(1, 1_000_000)? as u32);
        }
        if r.more()? {
            amplifier = r.int(0, 255)? as u8;
            if r.more()? {
                particles = !r.bool()?;
            }
        }
    }
    Ok(Cmd::Effect(targets, EffectCmd::Give { effects, seconds, infinite, amplifier, particles }))
}

fn execute(r: &mut Reader) -> Parse<Cmd> {
    const STEPS: [&str; 14] = [
        "align",
        "anchored",
        "as",
        "at",
        "facing",
        "if",
        "in",
        "on",
        "positioned",
        "rotated",
        "run",
        "store",
        "summon",
        "unless",
    ];
    let mut steps = Vec::new();
    loop {
        r.space()?;
        r.suggest(r.at, ["store"]);
        if r.rest().split(' ').next() == Some("store") {
            r.token();
            r.space()?;
            steps.push(Step::Store(super::data::store(r)?));
            continue;
        }
        let word = r.literal(&STEPS)?;
        if word == "run" {
            r.space()?;
            return Ok(Cmd::Execute(steps, Some(Box::new(command(r)?))));
        }
        r.space()?;
        steps.push(match word {
            "align" => Step::Align(swizzle(r)?),
            "anchored" => Step::Anchored(anchor(r)?),
            "as" => Step::As(Selector::parse(r, ENTITIES)?),
            "at" => Step::At(Selector::parse(r, ENTITIES)?),
            "in" => Step::In(dimension(r)?),
            // v1.6 Track 2.
            "on" => Step::On(super::function::relation(r)?),
            "summon" => super::function::summonable(r)?,
            "facing" => match facing_target(r)? {
                Some((target, eyes)) => Step::FacingEntity(target, eyes),
                None => Step::Facing(Position::parse(r, true, false)?),
            },
            "positioned" => {
                r.suggest(r.at, ["as", "over"]);
                match r.rest().split(' ').next() {
                    Some("as") => {
                        r.token();
                        r.space()?;
                        Step::PositionedAs(Selector::parse(r, ENTITIES)?)
                    }
                    Some("over") => {
                        r.token();
                        r.space()?;
                        let map = ["motion_blocking", "motion_blocking_no_leaves", "ocean_floor", "world_surface"];
                        Step::PositionedOver(match r.literal(&map)? {
                            "motion_blocking" => Heightmap::MotionBlocking,
                            "motion_blocking_no_leaves" => Heightmap::MotionBlockingNoLeaves,
                            "ocean_floor" => Heightmap::OceanFloor,
                            _ => Heightmap::WorldSurface,
                        })
                    }
                    _ => Step::Positioned(Position::parse(r, true, false)?),
                }
            }
            "rotated" => {
                r.suggest(r.at, ["as"]);
                if r.rest().split(' ').next() == Some("as") {
                    r.token();
                    r.space()?;
                    Step::RotatedAs(Selector::parse(r, ENTITIES)?)
                } else {
                    Step::Rotated(rotation(r)?)
                }
            }
            // v1.6 Track 2: a fork, never the chain's last word.
            word if r.rest().split(' ').next() == Some("function") => {
                r.token();
                r.space()?;
                let f = super::function::function_ref(r)?;
                if r.done() {
                    return r.incomplete();
                }
                Step::IfFunction(word == "if", f)
            }
            word => {
                let condition = condition(r)?;
                steps.push(Step::If(word == "if", condition));
                if r.done() {
                    return Ok(Cmd::Execute(steps, None));
                }
                continue;
            }
        });
    }
}

fn condition(r: &mut Reader) -> Parse<Condition> {
    // v1.7 Track 6: Java 26.3 has no `value` condition.
    match r.rest().split(' ').next() {
        Some("items") => {
            r.token();
            r.space()?;
            let holder = super::items::holder(r)?;
            r.space()?;
            let slots = super::items::slot_arg(r)?;
            r.space()?;
            return Ok(Condition::Items(Box::new((holder, slots, item_test(r)?))));
        }
        Some("slots") => {
            r.token();
            r.space()?;
            let holder = super::items::holder(r)?;
            r.space()?;
            return Ok(Condition::Slots(Box::new((holder, super::items::slot_arg(r)?))));
        }
        Some("stopwatch") => {
            r.token();
            r.space()?;
            let id = super::stopwatch::read_known_id(r)?;
            r.space()?;
            return Ok(Condition::Stopwatch(id, super::reader::Range::parse(r, false)?));
        }
        _ => {}
    }
    if r.rest().split(' ').next() == Some("predicate") {
        r.token();
        r.space()?;
        return Ok(Condition::Predicate(super::items::resource_or_id(r, crate::loot_data::Condition::parse)?));
    }
    if r.rest().split(' ').next() == Some("data") {
        r.token();
        r.space()?;
        let target = super::data::target(r)?;
        r.space()?;
        return Ok(Condition::Data(target, super::nbt_path::NbtPath::parse(r)?));
    }
    let word = r.literal(&[
        "biome",
        "block",
        "blocks",
        "data",
        "dimension",
        "entity",
        "items",
        "loaded",
        "predicate",
        "score",
        "slots",
        "stopwatch",
    ])?;
    r.space()?;
    Ok(match word {
        "block" => {
            let pos = Position::parse(r, false, true)?;
            r.space()?;
            Condition::Block(pos, BlockTest::parse(r)?)
        }
        "blocks" => {
            let start = Position::parse(r, false, true)?;
            r.space()?;
            let end = Position::parse(r, false, true)?;
            r.space()?;
            let dest = Position::parse(r, false, true)?;
            r.space()?;
            Condition::Blocks([start, end, dest], r.literal(&["all", "masked"])? == "masked")
        }
        "biome" => {
            let pos = Position::parse(r, false, true)?;
            r.space()?;
            let at = r.at;
            r.suggest(at, super::run::biomes());
            // v1.8 Track 2: `ResourceOrTagArgument`'s tag half.
            if r.offers(at) {
                r.suggest(at, super::fillbiome::tag_suggestions());
            }
            if r.eat('#') {
                return Ok(Condition::Biome(pos, format!("#{}", super::fillbiome::tag_argument(r, at)?)));
            }
            let id = r.id()?;
            if !super::run::biomes().any(|b| b == id) {
                return r
                    .error_at(at, format!("Can't find element 'minecraft:{id}' of type 'minecraft:worldgen/biome'"));
            }
            Condition::Biome(pos, id.to_string())
        }
        "dimension" => Condition::Dimension(dimension(r)?),
        "loaded" => Condition::Loaded(Position::parse(r, false, true)?),
        "score" => Condition::Score(Box::new(super::scoreboard::score_test(r)?)),
        _ => Condition::Entity(Selector::parse(r, ENTITIES)?),
    })
}

fn swizzle(r: &mut Reader) -> Parse<[bool; 3]> {
    let at = r.at;
    let word = r.token();
    let mut axes = [false; 3];
    for c in word.chars() {
        let i = match c {
            'x' => 0,
            'y' => 1,
            'z' => 2,
            _ => 3,
        };
        if i == 3 || axes[i] {
            return r.error_at(at, "Invalid swizzle: expected combination of 'x', 'y' and 'z'");
        }
        axes[i] = true;
    }
    if word.is_empty() { r.incomplete() } else { Ok(axes) }
}

/// Whether the anchor is the eyes.
fn anchor(r: &mut Reader) -> Parse<bool> {
    let at = r.at;
    r.suggest(at, ["eyes", "feet"]);
    match r.unquoted() {
        "eyes" => Ok(true),
        "feet" => Ok(false),
        other => r.error_at(at, format!("Invalid entity anchor position {other}")),
    }
}

/// `entity <target> [anchor]` after `facing`.
fn facing_target(r: &mut Reader) -> Parse<Option<(Selector, bool)>> {
    r.suggest(r.at, ["entity"]);
    if r.rest().split(' ').next() != Some("entity") {
        return Ok(None);
    }
    r.token();
    r.space()?;
    // `/execute facing entity` takes many; `/tp` and `/rotate` check for one.
    let target = Selector::parse(r, ENTITIES)?;
    let eyes = if r.more()? { anchor(r)? } else { false };
    Ok(Some((target, eyes)))
}

/// `facing …` after `/tp`'s position or `/rotate`'s target.
fn facing(r: &mut Reader) -> Parse<Option<Facing>> {
    r.suggest(r.at, ["facing"]);
    if r.rest().split(' ').next() != Some("facing") {
        return Ok(None);
    }
    r.token();
    r.space()?;
    Ok(Some(match facing_target(r)? {
        Some((target, _)) if target.limit > 1 => {
            return r.error_at(0, "Only one entity is allowed, but the provided selector allows more than one");
        }
        Some((target, eyes)) => Facing::Entity(target, eyes),
        None => Facing::Position(Position::parse(r, true, false)?),
    }))
}

fn fill(r: &mut Reader) -> Parse<Cmd> {
    r.space()?;
    let from = Position::parse(r, false, true)?;
    r.space()?;
    let to = Position::parse(r, false, true)?;
    r.space()?;
    let block = BlockArg::parse(r)?;
    let (mut mode, mut filter, mut strict) = (FillMode::Replace, None, false);
    let how = |word: &str| match word {
        "outline" => FillMode::Outline,
        "hollow" => FillMode::Hollow,
        "destroy" => FillMode::Destroy,
        "keep" => FillMode::Keep,
        _ => FillMode::Replace,
    };
    if r.more()? {
        let word = r.literal(&["destroy", "hollow", "keep", "outline", "replace", "strict"])?;
        (mode, strict) = (how(word), word == "strict");
        if word == "replace" && r.more()? {
            filter = Some(BlockTest::parse(r)?);
            if r.more()? {
                let word = r.literal(&["destroy", "hollow", "outline", "strict"])?;
                (mode, strict) = (how(word), word == "strict");
            }
        }
    }
    Ok(Cmd::Fill { corners: [from, to], block, mode, filter, strict })
}

fn particle(r: &mut Reader) -> Parse<Cmd> {
    r.space()?;
    let start = r.at;
    r.suggest(start, super::display::PARTICLES.into_iter().chain(super::display::OPTIONS));
    let id = r.id()?.to_string();
    let particle = super::display::particle(r, start, &id)?;
    let mut out = (super::reader::HERE, DVec3::ZERO, 0.0, 0, false, None);
    if r.more()? {
        out.0 = Position::parse(r, true, false)?;
        if r.more()? {
            let mut delta = DVec3::ZERO;
            for i in 0..3 {
                delta[i] = r.double()?;
                r.space()?;
            }
            out.1 = delta;
            out.2 = r.float(0.0, f32::MAX)?;
            r.space()?;
            out.3 = r.int(0, i32::MAX)?;
            if r.more()? {
                out.4 = r.literal(&["force", "normal"])? == "force";
                if r.more()? {
                    out.5 = Some(Selector::parse(r, PLAYERS)?);
                }
            }
        }
    }
    let (pos, delta, speed, count, force, viewers) = out;
    Ok(Cmd::Particle { id, particle, pos, delta, speed, count, force, viewers })
}

fn playsound(r: &mut Reader) -> Parse<Cmd> {
    r.space()?;
    r.suggest(r.at, super::display::sounds());
    let sound = r.id()?.to_string();
    let mut out = (0, itself(), super::reader::HERE, 1.0, 1.0, 0.0);
    if r.more()? {
        let word = r.literal(&SOUND_SOURCES)?;
        out.0 = SOUND_SOURCES.iter().position(|s| *s == word).unwrap_or(0);
        if r.more()? {
            out.1 = Selector::parse(r, PLAYERS)?;
            if r.more()? {
                out.2 = Position::parse(r, true, false)?;
                if r.more()? {
                    out.3 = r.float(0.0, f32::MAX)?;
                    if r.more()? {
                        out.4 = r.float(0.0, 2.0)?;
                        if r.more()? {
                            out.5 = r.float(0.0, 1.0)?;
                        }
                    }
                }
            }
        }
    }
    let (source, targets, pos, volume, pitch, min) = out;
    Ok(Cmd::PlaySound { sound, source, targets, pos, volume, pitch, min })
}

fn title(r: &mut Reader) -> Parse<Cmd> {
    r.space()?;
    let targets = Selector::parse(r, PLAYERS)?;
    r.space()?;
    let what = r.literal(&["actionbar", "clear", "reset", "subtitle", "times", "title"])?;
    let mut component = None;
    let change = match what {
        "clear" => TitleChange::Clear,
        "reset" => TitleChange::Reset,
        "times" => {
            let mut times = [0; 3];
            for t in &mut times {
                r.space()?;
                *t = r.time(0)?;
            }
            TitleChange::Times(times)
        }
        word => {
            r.space()?;
            let parsed = super::text::parse_argument(r)?;
            let text = super::text::unresolved(&parsed);
            component = Some(Box::new(parsed));
            match word {
                "title" => TitleChange::Title(text),
                "subtitle" => TitleChange::Subtitle(text),
                _ => TitleChange::ActionBar(text),
            }
        }
    };
    Ok(Cmd::Title(targets, change, component))
}

fn teleport(r: &mut Reader) -> Parse<Cmd> {
    r.space()?;
    // `<location>`, then `<destination>`, then `<targets> …`.
    let whole = |r: &mut Reader| if r.done() { Ok(()) } else { r.error("Incorrect argument for command") };
    let here = r.attempt(|r| {
        let pos = Position::parse(r, true, false)?;
        whole(r)?;
        Ok(pos)
    });
    if let Ok(pos) = here {
        return Ok(Cmd::Teleport(itself(), Destination::Position(pos, None)));
    }
    let typed_position = r.peek().is_some_and(|c| matches!(c, '~' | '^'));
    if let Err(e) = here
        && typed_position
    {
        return Err(e);
    }
    let start = r.at;
    let target = Selector::parse(r, ENTITIES)?;
    if r.done() {
        if target.limit > 1 {
            return r.error_at(0, "Only one entity is allowed, but the provided selector allows more than one");
        }
        return Ok(Cmd::Teleport(itself(), Destination::Entity(target)));
    }
    debug_assert!(r.at > start);
    r.space()?;
    let there = r.attempt(|r| Position::parse(r, true, false));
    match there {
        Ok(pos) => {
            let turn = if !r.more()? {
                None
            } else {
                match facing(r)? {
                    Some(f) => Some(f),
                    None => Some(Facing::Rotation(rotation(r)?)),
                }
            };
            Ok(Cmd::Teleport(target, Destination::Position(pos, turn)))
        }
        Err(e)
            if r.peek().is_some_and(|c| c.is_ascii_digit() || matches!(c, '~' | '^' | '-'))
                && r.rest().contains(' ') =>
        {
            Err(e)
        }
        Err(_) => Ok(Cmd::Teleport(target, Destination::Entity(Selector::parse(r, ENTITY)?))),
    }
}

fn xp(r: &mut Reader) -> Parse<Cmd> {
    r.space()?;
    let what = r.literal(&["add", "query", "set"])?;
    r.space()?;
    if what == "query" {
        let target = Selector::parse(r, PLAYER)?;
        r.space()?;
        return Ok(Cmd::XpQuery(target, r.literal(&["levels", "points"])? == "levels"));
    }
    let targets = Selector::parse(r, PLAYERS)?;
    r.space()?;
    let set = what == "set";
    let amount = r.int(if set { 0 } else { i32::MIN }, i32::MAX)?;
    let levels = if r.more()? { r.literal(&["levels", "points"])? == "levels" } else { false };
    Ok(Cmd::Xp { targets, amount, set, levels })
}

impl Cmd {
    /// `Commands.hasPermission` for the command a chain ends in: an
    /// `/execute … run` line runs only what its player may.
    pub fn allowed(&self, level: PermissionLevel) -> bool {
        match self {
            Cmd::Execute(_, run) => {
                level >= PermissionLevel::Gamemasters && run.as_ref().is_none_or(|c| c.allowed(level))
            }
            Cmd::World(WorldCommand(line)) => level.allows(line),
            Cmd::Spawnpoint(..) | Cmd::SetWorldSpawn(..) => level >= PermissionLevel::Gamemasters,
            Cmd::SetBlock { .. } | Cmd::Data(_) | Cmd::Clone { .. } => level >= PermissionLevel::Gamemasters,
            Cmd::Function(f) => f.allowed(level),
            // `/datapack create` needs `LEVEL_OWNERS`.
            Cmd::DataPack(super::datapack::DataPackCmd::Create(..)) => level >= PermissionLevel::Owners,
            Cmd::Random(cmd) => !cmd.needs_gamemaster() || level >= PermissionLevel::Gamemasters,
            // v1.7 Track 6.
            Cmd::Attribute(_) | Cmd::Ride(_) | Cmd::Stopwatch(_) => level >= PermissionLevel::Gamemasters,
            Cmd::Chat(c) => !c.needs_gamemaster() || level >= PermissionLevel::Gamemasters,
            // v1.7 Track 5: `/tick` is `LEVEL_ADMINS`, the rest `LEVEL_GAMEMASTERS`.
            Cmd::Tick(_) => level >= PermissionLevel::Admins,
            Cmd::WorldBorder(_) | Cmd::Forceload(_) | Cmd::FillBiome(_) | Cmd::Place(_) | Cmd::Spread(_) => {
                level >= PermissionLevel::Gamemasters
            }
            // v1.8 Track 6.
            Cmd::Compute(_) | Cmd::Swing(_) => level >= PermissionLevel::Gamemasters,
            // v1.8 Track 7: `LEVEL_GAMEMASTERS`.
            Cmd::Waypoint(_) | Cmd::Dialog(_) => level >= PermissionLevel::Gamemasters,
            // v1.12 Track 2: `LEVEL_GAMEMASTERS`.
            Cmd::Locate(_) => level >= PermissionLevel::Gamemasters,
            // v1.13 Track 7.
            Cmd::Mod(cmd) => cmd.allowed(level),
            _ => true,
        }
    }
}
