//! v1.5 Track 4 (DEF-03): command blocks (Java 26.3 `CommandBlock`,
//! `CommandBlockEntity` and `BaseCommandBlock`). Original sources and
//! differences are in
//! `docs/verification/2026-12-04-v1.5-track-4-command-blocks.md`.
//!
//! States 31936–31971 (of Track 4's 31936–31999): `FIRST + kind * 12 +
//! facing * 2 + conditional`, with `kind` impulse, chain, repeating and
//! `facing` in Java's `Direction` order (down, up, north, south, west,
//! east). Each kind's item is its default state, facing north and
//! unconditional. Texture layers 4992–5004 (of 4992–5055): four per kind
//! (front, back, side, conditional side) and the command block minecart's
//! icon.
//!
//! The block entity is [`Entity`]: Java's `CommandBlockEntity` fields
//! (`powered`, `auto`, `conditionMet`) and the [`Base`] it shares with the
//! minecart (`BaseCommandBlock`: `Command`, `SuccessCount`, `CustomName`,
//! `TrackOutput`, `LastOutput`, `UpdateLastExecution`, `LastExecution`),
//! named after Java's tags and saved in the `command_blocks` dimension
//! property.
//!
//! This module is the world's half: states, art, placement, redstone
//! (`neighborChanged`, `setPlacedBy`) and the scheduled tick. A scheduled
//! tick records the position and kind for the command pass. The
//! command itself runs in `crate::commands::command_block`, which has the
//! players and levels a command needs, right after the world's tick.

use std::collections::BTreeMap;
use std::sync::Arc;

use glam::IVec3;
use serde_json::{Map, Value, json};

use super::World;
use super::block::{Block, RenderKind};
use crate::item::{Item, ItemInfo, ItemKind, Sprite};
use crate::text::Text;

pub const FIRST: u16 = 31936;
/// Three kinds, six facings, `conditional`.
pub const STATES: u16 = 36;
pub const LAST: u16 = FIRST + STATES - 1;

pub const TEX: u16 = 4992;
/// The command block minecart's inventory icon.
pub const CART_ICON: u16 = TEX + 12;
pub const TEX_END: u16 = CART_ICON + 1;
/// v1.5 Track 4's reserved item id: the command block minecart.
pub const MINECART_ITEM: Item = Item(2270);
// Inside Track 4's reservations: states 31936–31999, items 2270–2279,
// layers 4992–5055.
const _: () = assert!(FIRST >= 31936 && LAST <= 31999 && TEX >= 4992 && TEX_END <= 5056);
const _: () = assert!(MINECART_ITEM.0 >= 2270 && MINECART_ITEM.0 <= 2279);

/// `CommandBlockEditScreen`'s `setMaxLength(32500)`, which the server
/// keeps too (`ServerboundSetCommandBlockPacket` reads a string of any
/// length the screen sends).
pub const MAX_COMMAND: usize = 32_500;

/// Which command block: its own block, and the `CommandBlockEntity.Mode`
/// it runs in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// `command_block`, `Mode.REDSTONE` (Impulse).
    Impulse,
    /// `chain_command_block`, `Mode.SEQUENCE` (Chain).
    Chain,
    /// `repeating_command_block`, `Mode.AUTO` (Repeat).
    Repeating,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::Impulse, Kind::Chain, Kind::Repeating];

    /// The `new CommandBlock(automatic, ...)` argument: a new chain block is
    /// Always Active, the others Need Redstone.
    pub const fn automatic(self) -> bool {
        matches!(self, Kind::Chain)
    }

    pub const fn java_id(self) -> &'static str {
        match self {
            Kind::Impulse => "command_block",
            Kind::Chain => "chain_command_block",
            Kind::Repeating => "repeating_command_block",
        }
    }

    /// `advMode.mode.redstone`, `.sequence` and `.auto`.
    pub const fn mode_name(self) -> &'static str {
        match self {
            Kind::Impulse => "Impulse",
            Kind::Chain => "Chain",
            Kind::Repeating => "Repeat",
        }
    }

    /// The edit screen's mode button cycles `Mode.values()`: Chain,
    /// Repeat, Impulse.
    pub const fn next_mode(self) -> Kind {
        match self {
            Kind::Chain => Kind::Repeating,
            Kind::Repeating => Kind::Impulse,
            Kind::Impulse => Kind::Chain,
        }
    }

    const fn index(self) -> u16 {
        self as u16
    }
}

/// Java's `Direction` order, as offsets.
pub const DIRECTIONS: [IVec3; 6] = [IVec3::NEG_Y, IVec3::Y, IVec3::NEG_Z, IVec3::Z, IVec3::NEG_X, IVec3::X];

/// The `Direction` index of a unit offset.
pub fn direction_index(d: IVec3) -> Option<u8> {
    DIRECTIONS.iter().position(|&x| x == d).map(|i| i as u8)
}

/// `Direction.toYRot`: `(data2d & 3) * 90` (south 0, west 90, north 180,
/// east 270; up and down, whose `data2d` is -1, 270).
pub const fn y_rot(facing: u8) -> f64 {
    match facing {
        3 => 0.0,
        4 => 90.0,
        2 => 180.0,
        _ => 270.0,
    }
}

/// A command block's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct State {
    pub kind: Kind,
    /// Index into [`DIRECTIONS`]: where the front (and a chain's next
    /// block) points.
    pub facing: u8,
    pub conditional: bool,
}

impl State {
    pub fn front(self) -> IVec3 {
        DIRECTIONS[usize::from(self.facing.min(5))]
    }
}

pub const fn owns(id: u16) -> bool {
    id >= FIRST && id <= LAST
}

pub const fn decode(b: Block) -> Option<State> {
    if !owns(b.0) {
        return None;
    }
    let local = b.0 - FIRST;
    let kind = match local / 12 {
        0 => Kind::Impulse,
        1 => Kind::Chain,
        _ => Kind::Repeating,
    };
    Some(State { kind, facing: ((local % 12) / 2) as u8, conditional: local & 1 != 0 })
}

pub const fn encode(s: State) -> Block {
    let facing = if s.facing > 5 { 2 } else { s.facing as u16 };
    Block(FIRST + s.kind.index() * 12 + facing * 2 + s.conditional as u16)
}

/// The default state (`FACING` north, not conditional), which the item places.
pub const fn item_state(kind: Kind) -> Block {
    encode(State { kind, facing: 2, conditional: false })
}

pub const IMPULSE: Block = item_state(Kind::Impulse);
pub const CHAIN: Block = item_state(Kind::Chain);
pub const REPEATING: Block = item_state(Kind::Repeating);

/// Every state answers the property questions of its kind's item state.
pub const fn base(b: Block) -> Option<Block> {
    match decode(b) {
        Some(s) => Some(item_state(s.kind)),
        None => None,
    }
}

/// `CommandBlock.getStateForPlacement`: the front faces the placer (the
/// nearest looking direction's opposite, `crafter::nearest_looking`),
/// unconditional. `None` when `raw` isn't a command block.
pub fn placed(raw: Block, look: glam::Vec3) -> Option<Block> {
    let s = decode(raw)?;
    let front = -super::crafter::nearest_looking(look);
    let facing = direction_index(front).unwrap_or(2);
    Some(encode(State { facing, conditional: false, ..s }))
}

/// The four layers of `kind`: front, back, side, conditional side.
const fn layers(kind: Kind) -> [u16; 4] {
    let first = TEX + kind.index() * 4;
    [first, first + 1, first + 2, first + 3]
}

/// Name, kind and layers (+X, -X, +Y, -Y, +Z, -Z): Java's
/// `template_command_block` puts `#front` on the facing, `#back` opposite
/// and `#side` (the `_conditional` texture when conditional) on the other
/// four.
pub const fn registry(id: u16) -> (&'static str, RenderKind, [u16; 6]) {
    let Some(s) = decode(Block(id)) else { return ("unknown", RenderKind::Invisible, [0; 6]) };
    let [front, back, side, conditional] = layers(s.kind);
    let side = if s.conditional { conditional } else { side };
    // The faces in registry order, as `Direction` indices.
    const FACES: [u8; 6] = [5, 4, 1, 0, 3, 2];
    let opposite = s.facing ^ 1;
    let mut faces = [side; 6];
    let mut i = 0;
    while i < 6 {
        if FACES[i] == s.facing {
            faces[i] = front;
        } else if FACES[i] == opposite {
            faces[i] = back;
        }
        i += 1;
    }
    let name = match s.kind {
        Kind::Impulse => "command block",
        Kind::Chain => "chain command block",
        Kind::Repeating => "repeating command block",
    };
    (name, RenderKind::Opaque, faces)
}

/// The minecart's item.
pub fn item_info(item: Item) -> Option<ItemInfo> {
    (item == MINECART_ITEM).then_some(ItemInfo {
        name: "minecart with command block",
        kind: ItemKind::Material,
        max_stack: 1,
        sprite: Sprite::Minecart([196, 120, 64]),
    })
}

/// Each kind's colours: the casing, its dark trim and its light accent
/// (Java's map colours are brown, green and purple).
const fn palette(kind: Kind) -> ([u8; 3], [u8; 3], [u8; 3]) {
    match kind {
        Kind::Impulse => ([184, 118, 72], [104, 62, 36], [244, 196, 140]),
        Kind::Chain => ([92, 156, 116], [44, 88, 62], [176, 236, 192]),
        Kind::Repeating => ([128, 98, 178], [68, 48, 104], [212, 188, 246]),
    }
}

/// Original art: a riveted casing in the kind's colour. The front is a
/// dark console with a prompt and cursor, the back a round port, the
/// sides a ring of conduits around a square pad; a conditional side's pad
/// holds a bright diamond. The sides are drawn symmetric, since faces
/// aren't rotated (Java's sides carry an arrow toward the front).
pub fn pixel(layer: u16, x: usize, y: usize) -> [u8; 4] {
    if layer == CART_ICON {
        return cart_icon(x, y);
    }
    let Some(i) = layer.checked_sub(TEX).filter(|&i| i < 12) else { return [255, 0, 255, 255] };
    let kind = Kind::ALL[usize::from(i / 4)];
    let (base, dark, light) = palette(kind);
    let (xi, yi) = (x as i32, y as i32);
    let grain = ((x * 5 + y * 11 + usize::from(layer) * 7) % 7) as i32 - 3;
    let tone = |c: [u8; 3], d: i32| c.map(|v| (i32::from(v) + d).clamp(0, 255) as u8);
    let casing = tone(base, grain * 3);
    let rim = x == 0 || y == 0 || x == 15 || y == 15;
    let rivet = matches!((x, y), (1, 1) | (14, 1) | (1, 14) | (14, 14));
    let c = if rivet {
        tone(light, 0)
    } else if rim {
        tone(dark, grain)
    } else {
        match i % 4 {
            // Front: a console with a `>` prompt and a cursor bar.
            0 => {
                let screen = (2..14).contains(&xi) && (3..13).contains(&yi);
                let bezel = (1..15).contains(&xi) && (2..14).contains(&yi);
                let prompt = (4..=6).contains(&xi) && (xi - 4 == yi - 5 || xi - 4 == 9 - yi);
                let cursor = (8..=11).contains(&xi) && yi == 10;
                if screen && (prompt || cursor) {
                    tone(light, 0)
                } else if screen {
                    [24 + (grain + 3) as u8, 22, 30]
                } else if bezel {
                    tone(dark, grain)
                } else {
                    casing
                }
            }
            // Back: a round port.
            1 => {
                let (dx, dy) = (xi * 2 - 15, yi * 2 - 15);
                let r2 = dx * dx + dy * dy;
                if r2 <= 36 {
                    [30, 26, 34]
                } else if r2 <= 80 {
                    tone(dark, grain)
                } else {
                    casing
                }
            }
            // Sides: conduits around a pad, a diamond on a conditional side.
            side => {
                let (dx, dy) = ((xi * 2 - 15).abs(), (yi * 2 - 15).abs());
                let pad = dx <= 7 && dy <= 7;
                let diamond = dx + dy <= 8;
                let conduit = (dx == 1 || dy == 1) && !pad && (dx <= 11 && dy <= 11);
                let ring = (dx == 11 || dy == 11) && dx <= 11 && dy <= 11;
                if side == 3 && diamond {
                    if dx + dy >= 6 { [250, 242, 210] } else { tone(light, 0) }
                } else if pad {
                    if dx == 7 || dy == 7 { tone(dark, grain) } else { tone(base, -24 + grain) }
                } else if conduit || ring {
                    tone(dark, grain)
                } else {
                    casing
                }
            }
        }
    };
    [c[0], c[1], c[2], 255]
}

/// The minecart's icon: the cart's body, wheels and, above its rim, an
/// impulse command block's console front.
fn cart_icon(x: usize, y: usize) -> [u8; 4] {
    let (xi, yi) = (x as i32, y as i32);
    let wheel = |cx: i32| (xi - cx).pow(2) + (yi - 13).pow(2) <= 3;
    let (base, dark, light) = palette(Kind::Impulse);
    let block = (4..=11).contains(&xi) && (1..=7).contains(&yi);
    let body = (2..=13).contains(&xi) && (7..=11).contains(&yi);
    let c: Option<[u8; 3]> = if wheel(5) || wheel(10) {
        Some([40, 40, 44])
    } else if body {
        let edge = xi == 2 || xi == 13 || yi == 11 || yi == 7;
        Some(if edge { [70, 72, 78] } else { [118, 120, 128] })
    } else if block {
        let screen = (5..=10).contains(&xi) && (2..=6).contains(&yi);
        let mark = (yi == 4 && (6..=7).contains(&xi)) || (yi == 5 && (8..=9).contains(&xi));
        Some(if screen && mark {
            light
        } else if screen {
            [30, 26, 34]
        } else if xi == 4 || xi == 11 || yi == 1 {
            dark
        } else {
            base
        })
    } else {
        None
    };
    c.map_or([0, 0, 0, 0], |c| [c[0], c[1], c[2], 255])
}

/// Java 26.4.1 `BaseCommandBlock` saves `CustomName` through
/// `ComponentSerialization.CODEC`. Keep the component for NBT path edits
/// alongside the styled runs used when a command speaks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomName {
    component: Arc<Value>,
    display: Arc<Text>,
}

impl CustomName {
    fn load(value: &Value) -> Option<Self> {
        if let Value::String(s) = value {
            return Some(s.as_str().into());
        }
        // command_blocks_to_string wraps each name in the root, the
        // blocks list, its entry and the block's tag object.
        let component = crate::commands::text::item::component_at_depth(value.clone(), 4).ok()?;
        let display = crate::text::from_json(&component)?;
        Some(Self { component: Arc::new(component), display: Arc::new(display) })
    }

    pub(super) fn saved_bytes(&self) -> usize {
        self.component.as_str().map_or_else(|| self.component.to_string().len(), str::len)
    }
}

impl From<String> for CustomName {
    fn from(name: String) -> Self {
        Self { display: Arc::new(Text::from(&name)), component: Arc::new(Value::String(name)) }
    }
}

impl From<&str> for CustomName {
    fn from(name: &str) -> Self {
        name.to_owned().into()
    }
}

impl std::ops::Deref for CustomName {
    type Target = str;

    fn deref(&self) -> &str {
        &self.display
    }
}

/// Java's `BaseCommandBlock`, which command blocks and command block
/// minecarts share. Field names follow Java's tags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Base {
    /// `Command`.
    pub command: String,
    /// `SuccessCount`: what a comparator reads.
    pub success_count: i32,
    /// `CustomName`: the name commands see (`@` without one).
    pub custom_name: Option<CustomName>,
    /// `TrackOutput`.
    pub track_output: bool,
    /// `LastOutput`, as plain text with its `[HH:mm:ss] ` stamp.
    pub last_output: Option<String>,
    /// `UpdateLastExecution`.
    pub update_last_execution: bool,
    /// `LastExecution`: the game time of the last run, or -1.
    pub last_execution: i64,
}

impl Default for Base {
    fn default() -> Self {
        Base {
            command: String::new(),
            success_count: 0,
            custom_name: None,
            track_output: true,
            last_output: None,
            update_last_execution: true,
            last_execution: -1,
        }
    }
}

impl Base {
    /// `setCommand`: a new command clears the success count.
    pub fn set_command(&mut self, command: &str) {
        self.command = command.chars().take(MAX_COMMAND).collect();
        self.success_count = 0;
    }

    /// `getName`: the custom name, else `@`.
    pub fn name(&self) -> &str {
        self.custom_name.as_deref().unwrap_or("@")
    }

    pub(crate) fn display_name(&self) -> Text {
        self.custom_name.as_ref().map_or_else(|| Text::plain("@"), |name| (*name.display).clone())
    }

    /// `BaseCommandBlock.save`.
    pub fn save(&self, out: &mut Map<String, Value>) {
        out.insert("Command".into(), json!(self.command));
        out.insert("SuccessCount".into(), json!(self.success_count));
        if let Some(name) = &self.custom_name {
            out.insert("CustomName".into(), (*name.component).clone());
        }
        out.insert("TrackOutput".into(), json!(self.track_output));
        if self.track_output
            && let Some(last) = &self.last_output
        {
            out.insert("LastOutput".into(), json!(last));
        }
        out.insert("UpdateLastExecution".into(), json!(self.update_last_execution));
        if self.update_last_execution && self.last_execution != -1 {
            out.insert("LastExecution".into(), json!(self.last_execution));
        }
    }

    /// `BaseCommandBlock.load`, with Java's defaults for missing tags.
    pub fn load(v: &Value) -> Self {
        let text = |key: &str| v[key].as_str().map(str::to_string);
        let flag = |key: &str| v[key].as_bool().unwrap_or(true);
        let track_output = flag("TrackOutput");
        let update_last_execution = flag("UpdateLastExecution");
        Base {
            command: text("Command").unwrap_or_default().chars().take(MAX_COMMAND).collect(),
            success_count: v["SuccessCount"].as_i64().and_then(|n| i32::try_from(n).ok()).unwrap_or(0),
            custom_name: v.get("CustomName").and_then(CustomName::load),
            track_output,
            last_output: if track_output { text("LastOutput") } else { None },
            update_last_execution,
            last_execution: if update_last_execution { v["LastExecution"].as_i64().unwrap_or(-1) } else { -1 },
        }
    }
}

/// v1.6 Track 5: which block entity object this is, as Java's object
/// identity tells a `CommandBlockEntity` from the one that replaced it at
/// the same place. Every new entity takes the next one (not saved); a copy
/// made with `clone` is the same object. Never part of equality, so data
/// compares as data (`execute if blocks`).
#[derive(Clone, Copy, Debug)]
pub struct Serial(u64);

impl Default for Serial {
    fn default() -> Self {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Serial(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
    }
}

impl PartialEq for Serial {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Eq for Serial {}

impl Serial {
    /// The same block entity object.
    pub fn is(self, other: Serial) -> bool {
        self.0 == other.0
    }
}

/// Java's `CommandBlockEntity`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entity {
    pub base: Base,
    /// `powered`: the last `hasNeighborSignal` it saw.
    pub powered: bool,
    /// `auto`: Always Active.
    pub auto: bool,
    /// `conditionMet`.
    pub condition_met: bool,
    /// v1.6 Track 5: this object's identity.
    pub serial: Serial,
}

impl Entity {
    /// `newBlockEntity`: Java's defaults, with the kind's `automatic`.
    pub fn new(kind: Kind) -> Self {
        Entity { auto: kind.automatic(), ..Default::default() }
    }

    /// `saveAdditional`.
    pub fn save(&self) -> Value {
        let mut out = Map::new();
        self.base.save(&mut out);
        out.insert("powered".into(), json!(self.powered));
        out.insert("conditionMet".into(), json!(self.condition_met));
        out.insert("auto".into(), json!(self.auto));
        Value::Object(out)
    }

    /// `loadAdditional`.
    pub fn load(v: &Value) -> Self {
        let flag = |key: &str| v[key].as_bool().unwrap_or(false);
        Entity {
            base: Base::load(v),
            powered: flag("powered"),
            auto: flag("auto"),
            condition_met: flag("conditionMet"),
            serial: Serial::default(),
        }
    }
}

/// What the edit screen sends (`ServerboundSetCommandBlockPacket`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub command: String,
    pub mode: Kind,
    pub track_output: bool,
    pub conditional: bool,
    pub auto: bool,
}

/// Command blocks by position, kept while their chunk is unloaded, and the
/// ones whose scheduled tick fired this tick.
#[derive(Default, Debug)]
pub struct CommandBlocks {
    pub(in crate::world) map: BTreeMap<[i32; 3], Entity>,
    /// v1.6 Track 6 (DEF-03): when each block was placed, as the
    /// generation of the level file save its placement goes with
    /// ([`World::save_generation`] + 1). After a crash, a chunk record
    /// written after the level file can hold a block placed since, where
    /// the level file still has a removed block's settings: the later
    /// placement's state wins ([`World::load_command_blocks`]).
    pub(in crate::world) placed: BTreeMap<[i32; 3], u64>,
    fired: Vec<(IVec3, Kind)>,
}

impl World {
    pub(super) fn track_command_block(&mut self, p: IVec3, old: Block, new: Block) {
        // LevelChunk.setBlockState keeps the entity for property changes.
        // Each command block kind is a distinct block in Java 26.4.1.
        let kind = decode(new).map(|s| s.kind);
        if decode(old).map(|s| s.kind) == kind {
            return;
        }
        if let Some(kind) = kind {
            // A later placement also takes precedence over stale settings
            // in a level file older than the chunk record after a crash.
            self.command_blocks.map.insert(p.to_array(), Entity::new(kind));
            self.command_blocks.placed.insert(p.to_array(), self.save_generation().saturating_add(1));
        } else {
            self.command_blocks.map.remove(&p.to_array());
            self.command_blocks.placed.remove(&p.to_array());
        }
    }

    /// The block entity at `p`, if a command block stands there.
    pub fn command_block(&self, p: IVec3) -> Option<&Entity> {
        self.get_block(p).filter(|b| owns(b.0))?;
        self.command_blocks.map.get(&p.to_array())
    }

    pub fn command_block_mut(&mut self, p: IVec3) -> Option<&mut Entity> {
        self.get_block(p).filter(|b| owns(b.0))?;
        self.command_blocks.map.get_mut(&p.to_array())
    }

    /// v1.6 Track 5: `loadAdditional` (`loadCustomOnly` or
    /// `loadWithComponents`) of `data` into the command block at `p`, then
    /// `setChanged`. `fresh`: into a new block entity, as `/clone` makes
    /// one (it puts a barrier first, so the old one is always removed);
    /// otherwise into the one there, as `/data` does. Its `auto` goes
    /// through `setAutomatic`, so a block turned Always Active (an Always
    /// Active block cloned, among them) schedules its run, and comparators
    /// read the new success count. `false` when no command block is there.
    pub fn load_command_block(&mut self, p: IVec3, data: &Entity, fresh: bool) -> bool {
        let Some(e) = self.command_block_mut(p) else { return false };
        let (auto, serial) = if fresh { (false, Serial::default()) } else { (e.auto, e.serial) };
        *e = Entity { auto, serial, ..data.clone() };
        self.set_command_block_auto(p, data.auto);
        self.command_block_output_changed(p);
        true
    }

    /// The world's game time, as `LastExecution` counts it: the scheduled
    /// tick clock.
    pub fn command_game_time(&self) -> i64 {
        self.redstone.tick as i64
    }

    /// `scheduleTick(pos, block, 1)`.
    fn schedule_command_block(&mut self, p: IVec3) {
        self.schedule_redstone(p, 1, 0);
    }

    /// `CommandBlockEntity.markConditionMet`: true unless the block is
    /// conditional and the block behind it isn't a command block whose
    /// success count is above zero.
    pub fn command_block_mark_condition_met(&mut self, p: IVec3) -> bool {
        let Some(s) = self.get_block(p).and_then(decode) else { return false };
        let met = if s.conditional {
            let behind = p - s.front();
            self.get_block(behind).is_some_and(|b| owns(b.0))
                && self.command_blocks.map.get(&behind.to_array()).is_some_and(|e| e.base.success_count > 0)
        } else {
            true
        };
        if let Some(e) = self.command_blocks.map.get_mut(&p.to_array()) {
            e.condition_met = met;
        }
        met
    }

    /// `CommandBlock.setPoweredAndUpdate`: a rising edge on an impulse
    /// block that Needs Redstone (or a repeating one) checks its condition
    /// and runs a tick later; chains and Always Active blocks only note it.
    fn command_block_set_powered(&mut self, p: IVec3, powered: bool) {
        let Some(s) = self.get_block(p).and_then(decode) else { return };
        let Some(e) = self.command_blocks.map.get_mut(&p.to_array()) else { return };
        if e.powered == powered {
            return;
        }
        e.powered = powered;
        if !powered || e.auto || s.kind == Kind::Chain {
            return;
        }
        self.command_block_mark_condition_met(p);
        self.schedule_command_block(p);
    }

    /// `CommandBlock.neighborChanged` (the host only).
    pub(super) fn command_block_neighbor_changed(&mut self, p: IVec3) {
        if self.remote {
            return;
        }
        let powered = self.redstone_power(p) > 0;
        self.command_block_set_powered(p, powered);
    }

    /// `CommandBlock.setPlacedBy` for a player's placement: Track Output
    /// takes `send_command_feedback`, then the block sees its power. (A
    /// placed block entity already has its kind's `auto`.)
    pub(super) fn command_block_placed_by(&mut self, p: IVec3) {
        if self.remote {
            return;
        }
        let track = self.rules.send_command_feedback;
        if let Some(e) = self.command_block_mut(p) {
            e.base.track_output = track;
        }
        let powered = self.redstone_power(p) > 0;
        self.command_block_set_powered(p, powered);
    }

    /// `CommandBlockEntity.setAutomatic`: turning Always Active on for a
    /// block that isn't powered and isn't a chain schedules a run.
    pub fn set_command_block_auto(&mut self, p: IVec3, auto: bool) {
        let Some(s) = self.get_block(p).and_then(decode) else { return };
        let Some(e) = self.command_blocks.map.get_mut(&p.to_array()) else { return };
        let (before, powered) = (e.auto, e.powered);
        e.auto = auto;
        if !before && auto && !powered && s.kind != Kind::Chain && !self.remote {
            self.command_block_mark_condition_met(p);
            self.schedule_command_block(p);
        }
    }

    /// `CommandBlockEntity.onModeSwitch`: a block switched to Repeat that is
    /// powered or Always Active starts.
    fn command_block_mode_switched(&mut self, p: IVec3) {
        let Some(s) = self.get_block(p).and_then(decode) else { return };
        let Some(e) = self.command_blocks.map.get(&p.to_array()) else { return };
        if s.kind == Kind::Repeating && (e.powered || e.auto) && !self.remote {
            self.command_block_mark_condition_met(p);
            self.schedule_command_block(p);
        }
    }

    /// `ServerGamePacketListenerImpl.handleSetCommandBlock` after its
    /// permission check: the state takes the mode and conditional (with
    /// `UPDATE_CLIENTS` only), the entity the command, Track Output and
    /// Always Active. `false` when there is no command block at `p`.
    pub fn apply_command_block_edit(&mut self, p: IVec3, edit: &Edit) -> bool {
        let Some(s) = self.get_block(p).and_then(decode) else { return false };
        let key = p.to_array();
        let state = encode(State { kind: edit.mode, facing: s.facing, conditional: edit.conditional });
        if state != encode(s) {
            // handleSetCommandBlock puts the original block entity back
            // after changing modes, before applying the packet's fields.
            let original = if s.kind != edit.mode { self.command_blocks.map.remove(&key) } else { None };
            self.set_block_flags(p, state, super::redstone_order::flags::UPDATE_CLIENTS);
            if let Some(e) = original {
                self.command_blocks.map.insert(key, e);
            }
        }
        let e = self.command_blocks.map.entry(key).or_insert_with(|| Entity::new(edit.mode));
        e.base.set_command(&edit.command);
        e.base.track_output = edit.track_output;
        if !edit.track_output {
            e.base.last_output = None;
        }
        self.set_command_block_auto(p, edit.auto);
        if s.kind != edit.mode {
            self.command_block_mode_switched(p);
        }
        true
    }

    /// `CommandBlock.tick`, scheduled: noted for the command pass.
    pub(super) fn command_block_scheduled_tick(&mut self, p: IVec3, kind: Kind) {
        if self.remote || self.command_blocks.fired.len() >= 65_536 {
            return;
        }
        self.command_blocks.fired.push((p, kind));
    }

    /// The command blocks whose scheduled tick fired since the last call,
    /// in tick order.
    pub fn take_command_block_ticks(&mut self) -> Vec<IVec3> {
        self.take_command_block_ticks_with_kind().into_iter().map(|(p, _)| p).collect()
    }

    /// The command pass needs the scheduled kind as well as the position.
    /// A command earlier in that pass can replace another due block.
    pub(crate) fn take_command_block_ticks_with_kind(&mut self) -> Vec<(IVec3, Kind)> {
        std::mem::take(&mut self.command_blocks.fired)
    }

    pub fn has_command_block_ticks(&self) -> bool {
        !self.command_blocks.fired.is_empty()
    }

    /// `CommandBlock.tick` reschedules the repeating block after its command.
    /// A different kind now standing here must not receive that tick.
    pub fn command_block_reschedule(&mut self, p: IVec3) {
        if self.get_block(p).and_then(base) == Some(REPEATING)
            && self.command_blocks.map.get(&p.to_array()).is_some_and(|e| e.powered || e.auto)
        {
            self.schedule_command_block(p);
        }
    }

    /// `Level.updateNeighbourForOutputSignal` after a run: comparators
    /// read the new success count, at once.
    pub fn command_block_output_changed(&mut self, p: IVec3) {
        self.container_changed(p);
        self.flush_redstone_changes();
    }

    /// `CommandBlock.getAnalogOutputSignal`: the success count (clamped to
    /// a signal).
    pub fn command_block_signal(&self, p: IVec3) -> Option<u8> {
        self.get_block(p).filter(|b| owns(b.0))?;
        let count = self.command_blocks.map.get(&p.to_array()).map_or(0, |e| e.base.success_count);
        Some(count.clamp(0, 15) as u8)
    }

    pub fn has_command_blocks(&self) -> bool {
        !self.command_blocks.map.is_empty()
    }

    /// `command_blocks` dimension property: each block entity's Java tags.
    /// v1.6 Track 6: an entry is `[position, tags]`, or `[position, tags,
    /// placed]` with its placement's generation (older builds read the
    /// first two).
    pub fn command_blocks_to_string(&self) -> String {
        let list: Vec<Value> = self
            .command_blocks
            .map
            .iter()
            .map(|(p, e)| match self.command_blocks.placed.get(p) {
                Some(placed) => json!([p, e.save(), placed]),
                None => json!([p, e.save()]),
            })
            .collect();
        json!({"version": 1, "blocks": list}).to_string()
    }

    /// v1.6 Track 6 (DEF-03): an entry doesn't replace one placed later.
    pub fn load_command_blocks(&mut self, text: &str) {
        self.load_command_blocks_placed_after(text, None);
    }

    /// [`World::load_command_blocks`], keeping only the entries placed after
    /// level file save `after` when it is given (a crashed session's chunk
    /// records, [`World::attach_regions`]).
    pub(in crate::world) fn load_command_blocks_placed_after(&mut self, text: &str, after: Option<u64>) {
        let Ok(v) = serde_json::from_str::<Value>(text) else { return };
        for e in v["blocks"].as_array().into_iter().flatten() {
            let Some(p) = e[0].as_array().filter(|a| a.len() == 3).and_then(|a| {
                let c = |i: usize| a[i].as_i64().and_then(|n| i32::try_from(n).ok());
                Some([c(0)?, c(1)?, c(2)?])
            }) else {
                continue;
            };
            let placed = e[2].as_u64();
            if after.is_some_and(|g| placed.is_none_or(|s| s <= g))
                || self.command_blocks.placed.get(&p).is_some_and(|&later| later > placed.unwrap_or(0))
            {
                continue;
            }
            self.command_blocks.map.insert(p, Entity::load(&e[1]));
            match placed {
                Some(placed) => self.command_blocks.placed.insert(p, placed),
                None => self.command_blocks.placed.remove(&p),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_round_trip_and_items_face_north() {
        for id in FIRST..=LAST {
            assert_eq!(encode(decode(Block(id)).unwrap()), Block(id));
        }
        for kind in Kind::ALL {
            let s = decode(item_state(kind)).unwrap();
            assert_eq!((s.kind, s.front(), s.conditional), (kind, IVec3::NEG_Z, false));
        }
        assert_eq!(registry(IMPULSE.0).0, "command block");
        assert_eq!(registry(CHAIN.0).0, "chain command block");
        assert_eq!(registry(REPEATING.0).0, "repeating command block");
    }

    #[test]
    fn faces_follow_the_facing() {
        // North-facing impulse: front on -Z, back on +Z, sides elsewhere.
        let (_, _, f) = registry(IMPULSE.0);
        assert_eq!((f[5], f[4], f[0]), (TEX, TEX + 1, TEX + 2));
        // Up-facing conditional chain: front on +Y, back on -Y, conditional sides.
        let up = encode(State { kind: Kind::Chain, facing: 1, conditional: true });
        let (_, _, f) = registry(up.0);
        assert_eq!((f[2], f[3], f[0]), (TEX + 4, TEX + 5, TEX + 7));
    }

    #[test]
    fn placement_faces_the_player() {
        // Looking north: the front faces south.
        let b = placed(REPEATING, glam::Vec3::new(0.1, -0.2, -1.0)).unwrap();
        assert_eq!(decode(b).unwrap().front(), IVec3::Z);
        // Looking down: the front faces up.
        let b = placed(IMPULSE, glam::Vec3::new(0.1, -0.9, 0.2)).unwrap();
        assert_eq!(decode(b).unwrap().front(), IVec3::Y);
        assert_eq!(placed(Block::STONE, glam::Vec3::X), None);
    }

    #[test]
    fn the_entity_keeps_java_tags() {
        let mut e = Entity::new(Kind::Chain);
        assert!(e.auto && e.base.track_output && e.base.last_execution == -1);
        e.base.set_command("say hi");
        e.base.success_count = 3;
        e.base.last_output = Some("[12:00:00] hi".into());
        e.base.custom_name = Some("Bob".into());
        e.powered = true;
        e.condition_met = true;
        e.base.last_execution = 40;
        let v = e.save();
        for key in ["Command", "SuccessCount", "CustomName", "TrackOutput", "LastOutput", "powered", "auto"] {
            assert!(v.get(key).is_some(), "{key}");
        }
        assert_eq!(Entity::load(&v), e);
        // Without Track Output the last output isn't kept.
        e.base.track_output = false;
        let back = Entity::load(&e.save());
        assert_eq!(back.base.last_output, None);
        assert_eq!(Entity::load(&json!({})), Entity { base: Base::default(), ..Default::default() });
    }

    #[test]
    fn every_layer_is_painted() {
        for layer in TEX..CART_ICON {
            for (x, y) in [(0, 0), (8, 8), (3, 3), (15, 7)] {
                assert_eq!(pixel(layer, x, y)[3], 255);
            }
        }
        assert_eq!(pixel(CART_ICON, 0, 0)[3], 0);
        assert_eq!(pixel(CART_ICON, 8, 9)[3], 255);
    }
}
