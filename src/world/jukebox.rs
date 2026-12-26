//! v0.16 Track B: the jukebox and music discs, echo shards, disc fragments,
//! the recovery compass's items and reinforced deepslate.
//!
//! Java 26.3 references: `JukeboxBlock`, `JukeboxBlockEntity`,
//! `JukeboxSongPlayer`, `JukeboxSong`, `JukeboxPlayable` (javap of the
//! server jar) and `data/minecraft/jukebox_song/*.json` for every disc's
//! length and comparator output. The tunes themselves are original: each
//! disc plays a procedural score ([`tune`]) through the note-block voices,
//! for exactly its Java length. No Minecraft recording or melody is used.
//!
//! Identifiers (track B reservation, `docs/architecture.md`):
//!
//! | Ids | Meaning |
//! |---|---|
//! | 11648, 11649 | jukebox, `has_record` false then true |
//! | 11650 | reinforced deepslate |
//! | 11651..=11775 | reserved for track B, unregistered |
//! | items 1430, 1431, 1432 | echo shard, recovery compass, disc fragment 5 |
//! | items 1433..=1454 | the 22 music discs in Java's registration order |
//! | texture layers 3664..=3668 | jukebox side/top, reinforced deepslate side/top/bottom |
//!
//! v1.9 Track 6 (Java 26.4): the jukebox's `playlist_mode` property and
//! its chest playlist, the jukebox screen's "Playing Next" slot, the
//! jukebox's bottom face and the Flurry disc. Java 26.4 references:
//! `JukeboxBlock`, `JukeboxBlockEntity`, `JukeboxSongPlayer`,
//! `JukeboxMenu`, `JukeboxScreen`, `ChestBlockEntity.createMenu`,
//! `Items.MUSIC_DISC_FLURRY` and `data/minecraft/jukebox_song/flurry.json`
//! (decompiled from the 26.4 jars). From Track 6's reservation:
//!
//! | Ids | Meaning |
//! |---|---|
//! | 32548, 32549 | jukebox, `playlist_mode=true`, `has_record` false then true |
//! | item 2285 | `music_disc_flurry` (song index 22) |
//! | texture layers 5649, 5650 | jukebox bottom, the Flurry disc's icon |

use glam::{DVec3, IVec3};
use rustc_hash::FxHashMap;

use super::World;
use super::block::{Block, RenderKind};
use crate::inventory::{Stack, stack_from_str, stack_to_string};
use crate::item::{Item, ItemInfo, ItemKind, Sprite};

pub const FIRST: u16 = 11648;
pub const JUKEBOX: Block = Block(FIRST);
pub const JUKEBOX_WITH_RECORD: Block = Block(FIRST + 1);
pub const REINFORCED_DEEPSLATE: Block = Block(FIRST + 2);
/// The last registered state.
pub const LAST: u16 = FIRST + 2;
/// The end of track B's state reservation.
pub const RESERVED_LAST: u16 = 11775;
const _: () = assert!(LAST <= RESERVED_LAST);

/// Texture layers, offsets from one base (track B owns 3664..=3759).
pub mod t {
    pub const BASE: u16 = 3664;
    pub const JUKEBOX_SIDE: u16 = BASE;
    pub const JUKEBOX_TOP: u16 = BASE + 1;
    pub const REINFORCED_SIDE: u16 = BASE + 2;
    pub const REINFORCED_TOP: u16 = BASE + 3;
    pub const REINFORCED_BOTTOM: u16 = BASE + 4;
    pub const END: u16 = BASE + 5;
    const _: () = assert!(END <= 3760);
}

/// v1.9 Track 6: Java 26.4's `playlist_mode=true` jukebox states
/// (`has_record` false, then true), from Track 6's 32548..=32563.
pub const PLAYLIST_FIRST: u16 = 32548;
pub const JUKEBOX_PLAYLIST: Block = Block(PLAYLIST_FIRST);
pub const JUKEBOX_PLAYLIST_WITH_RECORD: Block = Block(PLAYLIST_FIRST + 1);
pub const PLAYLIST_LAST: u16 = PLAYLIST_FIRST + 1;
const _: () = assert!(PLAYLIST_LAST <= 32563);

/// v1.9 Track 6's texture layers (5649..=5664).
pub mod t26 {
    pub const BASE: u16 = 5649;
    /// Java 26.4's `jukebox_bottom` (its model is now `cube_bottom_top`).
    pub const JUKEBOX_BOTTOM: u16 = BASE;
    /// The Flurry disc's inventory icon.
    pub const FLURRY_ICON: u16 = BASE + 1;
    pub const END: u16 = BASE + 2;
    const _: () = assert!(END <= 5665);
}

pub const fn owns(id: u16) -> bool {
    (id >= FIRST && id <= LAST) || (id >= PLAYLIST_FIRST && id <= PLAYLIST_LAST)
}

pub fn is_jukebox(b: Block) -> bool {
    b == JUKEBOX || b == JUKEBOX_WITH_RECORD || b == JUKEBOX_PLAYLIST || b == JUKEBOX_PLAYLIST_WITH_RECORD
}

/// A jukebox state's `has_record`.
pub fn has_record(b: Block) -> bool {
    b == JUKEBOX_WITH_RECORD || b == JUKEBOX_PLAYLIST_WITH_RECORD
}

/// A jukebox state's `playlist_mode` (v1.9 Track 6).
pub fn playlist_mode(b: Block) -> bool {
    b == JUKEBOX_PLAYLIST || b == JUKEBOX_PLAYLIST_WITH_RECORD
}

/// The jukebox state with these properties.
pub const fn state(has_record: bool, playlist_mode: bool) -> Block {
    match (has_record, playlist_mode) {
        (false, false) => JUKEBOX,
        (true, false) => JUKEBOX_WITH_RECORD,
        (false, true) => JUKEBOX_PLAYLIST,
        (true, true) => JUKEBOX_PLAYLIST_WITH_RECORD,
    }
}

/// Name, render kind and faces (`[side, side, top, bottom, side, side]`).
pub const fn registry(id: u16) -> (&'static str, RenderKind, [u16; 6]) {
    let side = t::JUKEBOX_SIDE;
    match id {
        // Java 26.4's `jukebox` model is `cube_bottom_top` (26.3's was
        // `cube_top`, its bottom the side), the same for every state.
        11648 | 11649 | 32548 | 32549 => {
            ("jukebox", RenderKind::Opaque, [side, side, t::JUKEBOX_TOP, t26::JUKEBOX_BOTTOM, side, side])
        }
        _ => (
            "reinforced deepslate",
            RenderKind::Opaque,
            [
                t::REINFORCED_SIDE,
                t::REINFORCED_SIDE,
                t::REINFORCED_TOP,
                t::REINFORCED_BOTTOM,
                t::REINFORCED_SIDE,
                t::REINFORCED_SIDE,
            ],
        ),
    }
}

/// Java's destroy time: the jukebox `strength(2.0, 6.0)` (`mineable/axe`);
/// reinforced deepslate `strength(55.0, 1200.0)`. Reinforced deepslate has
/// no tool tag and an empty loot table, so it is slow to break by any
/// means (82.5 seconds) and drops nothing; Java 26.3 does not make it
/// unbreakable.
pub fn hardness(b: Block) -> Option<f32> {
    if is_jukebox(b) {
        Some(2.0)
    } else if b == REINFORCED_DEEPSLATE {
        Some(55.0)
    } else {
        None
    }
}

/// Java's explosion resistance (`strength(_, resistance)`).
pub fn resistance(b: Block) -> Option<f32> {
    if is_jukebox(b) {
        Some(6.0)
    } else if b == REINFORCED_DEEPSLATE {
        Some(1200.0)
    } else {
        None
    }
}

/// What breaking the block drops: the jukebox itself; reinforced deepslate
/// has `noLootTable`, so nothing.
pub fn drop(b: Block) -> Option<Option<Item>> {
    if is_jukebox(b) {
        Some(Some(Item::from_block(JUKEBOX)))
    } else if b == REINFORCED_DEEPSLATE {
        Some(None)
    } else {
        None
    }
}

/// `PushReaction.BLOCK`: reinforced deepslate, and the jukebox (a block
/// entity, `PistonBaseBlock.isPushable`).
pub fn piston_immovable(b: Block) -> bool {
    owns(b.0)
}

pub fn palette_ids() -> impl Iterator<Item = u16> {
    [JUKEBOX.0, REINFORCED_DEEPSLATE.0].into_iter()
}

/// Original textures: a walnut cabinet with brass corners, a cloth speaker
/// grille on its sides (v1.9 Track 6's redraw for Java 26.4's new art), a
/// dark record slot on top and a plank base with brass feet underneath;
/// dark deepslate tiles framed with pale sculk-bone ribs; and the Flurry
/// disc's icon.
pub fn pixel(layer: u16, x: usize, y: usize) -> [u8; 4] {
    if layer == t26::FLURRY_ICON {
        return flurry_icon(x, y);
    }
    let h = |s: u64| {
        let mut z = (x as u64) << 32 ^ (y as u64) << 8 ^ layer as u64 ^ s.wrapping_mul(0x9E37_79B9);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) & 0xFFFF) as f32 / 65535.0
    };
    let shade = |c: [u8; 3], f: f32| {
        [
            (c[0] as f32 * f).min(255.0) as u8,
            (c[1] as f32 * f).min(255.0) as u8,
            (c[2] as f32 * f).min(255.0) as u8,
            255,
        ]
    };
    let edge = x == 0 || y == 0 || x == 15 || y == 15;
    let corner = !(2..=13).contains(&x) && !(2..=13).contains(&y);
    let brass = [176, 132, 68];
    let walnut = [112, 72, 46];
    let frame = [74, 46, 30];
    match layer {
        t::JUKEBOX_SIDE => {
            let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
            let r = dx.hypot(dy);
            if corner {
                shade(brass, 0.9 + h(1) * 0.2)
            } else if edge {
                shade(frame, 0.9 + h(2) * 0.15)
            } else if (4.2..5.2).contains(&r) {
                // The grille's brass ring.
                shade(brass, if dx + dy < 0.0 { 1.05 } else { 0.8 })
            } else if r < 4.2 {
                // Woven dark cloth, its weave every other texel.
                shade([46, 34, 30], if (x + y).is_multiple_of(2) { 0.8 } else { 1.0 + h(7) * 0.1 })
            } else {
                // Vertical planks with a darker seam every four texels.
                let seam = x.is_multiple_of(4);
                shade(walnut, if seam { 0.75 } else { 0.92 + h(3) * 0.14 })
            }
        }
        t::JUKEBOX_TOP => {
            let (dx, dy) = (x as f32 - 7.5, y as f32 - 7.5);
            if corner {
                shade(brass, 0.9 + h(1) * 0.2)
            } else if edge {
                shade(frame, 0.9 + h(2) * 0.15)
            } else if dx.abs() < 5.0 && dy.abs() < 1.2 {
                shade([24, 20, 22], 1.0)
            } else if dx.abs() < 6.0 && dy.abs() < 2.2 {
                // The slot's brass lip.
                shade(brass, 0.75 + h(8) * 0.15)
            } else {
                shade(walnut, 0.88 + h(4) * 0.16)
            }
        }
        t26::JUKEBOX_BOTTOM => {
            if corner {
                // Brass feet.
                shade(brass, 0.7 + h(1) * 0.15)
            } else if edge {
                shade(frame, 0.8 + h(2) * 0.15)
            } else {
                // Rough horizontal base planks, darker than the cabinet.
                let seam = y.is_multiple_of(5);
                shade([92, 58, 38], if seam { 0.7 } else { 0.85 + h(9) * 0.16 })
            }
        }
        _ => {
            // Reinforced deepslate: deepslate tiles with pale bony ribs.
            let rib = match layer {
                t::REINFORCED_SIDE => x == 3 || x == 12 || y == 0 || y == 15,
                t::REINFORCED_TOP => {
                    (x == 3 || x == 12) && (2..14).contains(&y) || (y == 3 || y == 12) && (2..14).contains(&x)
                }
                _ => edge,
            };
            if rib {
                shade([196, 190, 166], 0.85 + h(5) * 0.2)
            } else {
                let mortar = x.is_multiple_of(8) || y.is_multiple_of(8);
                shade([62, 64, 70], if mortar { 0.65 } else { 0.85 + h(6) * 0.25 })
            }
        }
    }
}

/// The Flurry disc's icon: a grooved platter like every disc's
/// (`Sprite::MusicDisc`), with a frosty label and a six-armed snowflake.
fn flurry_icon(x: usize, y: usize) -> [u8; 4] {
    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
    let (dx, dy) = (px - 8.0, py - 8.0);
    let r = dx.hypot(dy);
    let rgb = |c: [u8; 3], f: f32| [(c[0] as f32 * f) as u8, (c[1] as f32 * f) as u8, (c[2] as f32 * f) as u8, 255];
    if r > 7.0 {
        [0, 0, 0, 0]
    } else if r < 0.9 {
        rgb([20, 20, 22], 1.0)
    } else if r < 2.9 {
        // Pale ice with snowflake arms along the three diagonals of a hexagon.
        let arm = [0.0f32, 1.047, 2.094].iter().any(|a| (dx * a.sin() - dy * a.cos()).abs() < 0.45);
        if arm { rgb([248, 252, 255], 1.0) } else { rgb([132, 196, 232], 1.0) }
    } else {
        let groove = (r * 2.0) as i32 % 2 == 0;
        let shine = dx - dy > 3.0 && dx - dy < 5.0;
        rgb(if shine { [104, 118, 132] } else { [30, 34, 44] }, if groove { 0.85 } else { 1.0 })
    }
}

/// One `jukebox_song`: its id (the disc is `music_disc_<id>`), length and
/// comparator output (Java 26.3 `data/minecraft/jukebox_song`), and whether
/// the disc is `Rarity.RARE` (`Items`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Song {
    pub id: &'static str,
    pub seconds: f32,
    pub comparator: u8,
    pub rare: bool,
}

const fn song(id: &'static str, seconds: f32, comparator: u8, rare: bool) -> Song {
    Song { id, seconds, comparator, rare }
}

/// Every Java 26.4 music disc: 26.3's in `Items` registration order (the
/// order of their saved ids from [`DISC_FIRST`]), then v1.9 Track 6's
/// Flurry ([`FLURRY`], `jukebox_song/flurry.json`), whose id is 2285.
pub const SONGS: [Song; 23] = [
    song("13", 178.0, 1, false),
    song("cat", 185.0, 2, false),
    song("blocks", 345.0, 3, false),
    song("bounce", 234.0, 8, false),
    song("chirp", 185.0, 4, false),
    song("creator", 176.0, 12, true),
    song("creator_music_box", 73.0, 11, false),
    song("far", 174.0, 5, false),
    song("lava_chicken", 134.0, 9, true),
    song("mall", 197.0, 6, false),
    song("mellohi", 96.0, 7, false),
    song("stal", 150.0, 8, false),
    song("strad", 188.0, 9, false),
    song("ward", 251.0, 10, false),
    song("11", 71.0, 11, false),
    song("wait", 238.0, 12, false),
    song("otherside", 195.0, 14, true),
    song("relic", 218.0, 14, false),
    song("5", 178.0, 15, false),
    song("pigstep", 149.0, 13, true),
    song("precipice", 299.0, 13, false),
    song("tears", 175.0, 10, false),
    // `Rarity.UNCOMMON`, like every disc but the four rare ones.
    song("flurry", 154.0, 7, false),
];

/// The discs whose ids run from [`DISC_FIRST`] (v0.16 Track B's 22).
const TRACK_B_DISCS: usize = 22;
/// The Flurry disc's song index.
pub const FLURRY_SONG: usize = TRACK_B_DISCS;

/// Saved item ids (track B: 1430..=1469).
pub const ITEM_FIRST: u16 = 1430;
pub const ECHO_SHARD: Item = Item(1430);
pub const RECOVERY_COMPASS: Item = Item(1431);
pub const DISC_FRAGMENT_5: Item = Item(1432);
pub const DISC_FIRST: u16 = 1433;
/// One past the last registered item.
pub const ITEM_END: u16 = DISC_FIRST + TRACK_B_DISCS as u16;
const _: () = assert!(ITEM_END <= 1470);
/// v1.9 Track 6: `music_disc_flurry`, from Track 6's items 2285..=2289.
pub const FLURRY: Item = Item(2285);

/// The music disc of song `i` ([`SONGS`] order).
pub const fn disc(i: usize) -> Item {
    if i == FLURRY_SONG { FLURRY } else { Item(DISC_FIRST + i as u16) }
}

/// `music_disc_5`, crafted from nine fragments.
pub const DISC_5: Item = disc(18);
pub const DISC_OTHERSIDE: Item = disc(16);

/// The disc named by a Java id (`music_disc_pigstep`), for loot tables.
pub fn disc_named(java: &str) -> Option<Item> {
    let id = java.strip_prefix("minecraft:").unwrap_or(java).strip_prefix("music_disc_")?;
    SONGS.iter().position(|s| s.id == id).map(disc)
}

/// The song a disc plays (`DataComponents.JUKEBOX_PLAYABLE`).
pub fn song_of(item: Item) -> Option<(usize, &'static Song)> {
    let i = if item == FLURRY {
        FLURRY_SONG
    } else {
        Some(item.0.checked_sub(DISC_FIRST)? as usize).filter(|&i| i < TRACK_B_DISCS)?
    };
    SONGS.get(i).map(|s| (i, s))
}

impl Song {
    /// `JukeboxSong.lengthInTicks`: `Mth.ceil(lengthInSeconds * 20)`.
    pub fn length_ticks(&self) -> u64 {
        (self.seconds * 20.0).ceil() as u64
    }
    /// `JukeboxSong.hasFinished`: 20 ticks of silence after the song.
    pub fn finished(&self, ticks: u64) -> bool {
        ticks >= self.length_ticks() + 20
    }
}

/// The creeper's `#creeper_drop_music_discs` (Java 26.3 tag order).
pub const CREEPER_DISCS: [&str; 12] =
    ["13", "cat", "blocks", "chirp", "far", "mall", "mellohi", "stal", "strad", "ward", "11", "wait"];

/// Java's `#skeletons` entity tag, whose kills of a creeper drop a disc.
pub fn is_skeleton(kind: crate::entity::MobKind) -> bool {
    use crate::entity::MobKind::*;
    // v1.7 Track 2: a pack's `#skeletons`.
    if let Some(v) = crate::datapack::game_tags::entity(crate::datapack::game_tags::EntityTag::Skeletons, kind) {
        return v;
    }
    matches!(kind, Skeleton | Stray | WitherSkeleton | SkeletonHorse | Bogged)
}

/// Names, kinds and sprites of the track's non-block items.
pub fn item_info(item: Item) -> Option<ItemInfo> {
    let material = |name, sprite| ItemInfo { name, kind: ItemKind::Material, max_stack: 64, sprite };
    match item {
        ECHO_SHARD => Some(material("echo shard", Sprite::EchoShard)),
        RECOVERY_COMPASS => Some(material("recovery compass", Sprite::RecoveryCompass)),
        DISC_FRAGMENT_5 => Some(material("disc fragment 5", Sprite::DiscFragment)),
        _ => {
            const NAMES: [&str; 23] = [
                "music disc 13",
                "music disc cat",
                "music disc blocks",
                "music disc bounce",
                "music disc chirp",
                "music disc creator",
                "music disc creator music box",
                "music disc far",
                "music disc lava chicken",
                "music disc mall",
                "music disc mellohi",
                "music disc stal",
                "music disc strad",
                "music disc ward",
                "music disc 11",
                "music disc wait",
                "music disc otherside",
                "music disc relic",
                "music disc 5",
                "music disc pigstep",
                "music disc precipice",
                "music disc tears",
                "music disc flurry",
            ];
            let (i, _) = song_of(item)?;
            // `Item.Properties.stacksTo(1)`.
            Some(ItemInfo {
                name: NAMES[i],
                kind: ItemKind::Material,
                max_stack: 1,
                sprite: Sprite::MusicDisc(i as u8),
            })
        }
    }
}

/// Every item v0.16 Track B registers, in id order (v1.9 Track 6's
/// [`FLURRY`] is appended to `Item::all_items` on its own, so older items
/// keep their places).
pub fn items() -> impl Iterator<Item = Item> {
    (ITEM_FIRST..ITEM_END).map(Item)
}

/// The title shown when a song starts (Java's `Now Playing` overlay names
/// the disc's `description`; these tunes are original, so the disc's name).
pub fn song_title(i: usize) -> String {
    disc(i).name().split(' ').map(|w| w[..1].to_uppercase() + &w[1..]).collect::<Vec<_>>().join(" ")
}

/// `Rarity.RARE` items of this track (aqua names).
pub fn is_rare(item: Item) -> bool {
    song_of(item).is_some_and(|(_, s)| s.rare)
}

/// `Rarity.UNCOMMON` items of this track (yellow names): every other disc,
/// disc fragment 5, the echo shard and the recovery compass (`Items`, Java
/// 26.3 and 26.4; v1.9 Track 6 found the game drew them white).
pub fn is_uncommon(item: Item) -> bool {
    item == DISC_FRAGMENT_5
        || item == ECHO_SHARD
        || item == RECOVERY_COMPASS
        || song_of(item).is_some_and(|(_, s)| !s.rare)
}

/// A jukebox's block entity: its record and, while a song plays, the ticks
/// since it started (`JukeboxSongPlayer.ticksSinceSongStarted`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Jukebox {
    pub record: Option<Stack>,
    pub playing: Option<u64>,
    /// v1.9 Track 6: `playlistPosition`, the chest slot the record came
    /// from (saved as Java's `playlist_position`).
    pub playlist: Option<i32>,
    /// v1.9 Track 6: whether the block is in `playlist_mode`, so an empty
    /// playlist jukebox is saved and keeps ticking after a reload.
    pub listed: bool,
}

/// Jukebox game events for listeners (`GameEvent.JUKEBOX_PLAY` every 20
/// ticks of a song, `JUKEBOX_STOP_PLAY` when it stops or the jukebox goes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JukeboxEvent {
    Play,
    Stop,
}

/// Every jukebox game event passes here (from the entity pass that also
/// sets allays dancing) with the jukebox's position, and is posted to the
/// vibration system at the block's centre, as Java's
/// `level.gameEvent(GameEvent.JUKEBOX_PLAY, pos, Context.of(state))`.
pub fn vibration_hook(world: &mut World, pos: IVec3, event: JukeboxEvent) {
    use super::vibration::{EventSource, GameEvent};
    let event = match event {
        JukeboxEvent::Play => GameEvent::JukeboxPlay,
        JukeboxEvent::Stop => GameEvent::JukeboxStopPlay,
    };
    let block = world.get_block(pos);
    world.emit_game_event(pos.as_dvec3() + DVec3::splat(0.5), event, EventSource::default(), block);
}

/// One note of a playing record, for the audio adapters: where, the
/// note-block instrument index, the pitch (0..=24 like a note block) and
/// the gain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RecordNote {
    pub pos: IVec3,
    pub instrument: u8,
    pub pitch: u8,
    pub gain: f32,
}

/// Jukebox state kept by the world (saved per dimension).
#[derive(Default)]
pub struct State {
    pub(super) boxes: FxHashMap<IVec3, Jukebox>,
    /// Records popped out at an exact point (`popOutTheItem`), for the
    /// entity pass ([`World::take_item_pops`]).
    pops: Vec<(DVec3, Stack)>,
    /// The tick's jukeboxes, reused (no allocation per tick).
    scratch: Vec<IVec3>,
}

/// v1.9 Track 6: `JukeboxBlockEntity.findNextPlaylistPosition`: the first
/// slot after `start` (from -1, clamped to the container) holding a disc,
/// wrapping round; `None` if no slot holds one.
pub fn next_playlist_slot(slots: &[Option<Stack>], start: i32) -> Option<usize> {
    let size = slots.len() as i64;
    let start = i64::from(start).clamp(-1, size);
    (1..=size).map(|o| ((start + o) % size) as usize).find(|&i| slots[i].is_some_and(|s| song_of(s.item).is_some()))
}

impl World {
    pub fn jukebox(&self, p: IVec3) -> Option<&Jukebox> {
        self.jukeboxes.boxes.get(&p)
    }

    /// A clone replaces the entity, even on an identical block. Retire the
    /// old song without advancing its playlist. The copy's block state is
    /// already in place and Inventory::restore tells comparators.
    pub(super) fn copy_jukebox(&mut self, p: IVec3, mut jukebox: Jukebox) {
        jukebox.listed = self.get_block(p).is_some_and(playlist_mode);
        if let Some(old) = self.jukeboxes.boxes.insert(p, jukebox)
            && old.playing.is_some()
        {
            self.jukebox_events.push((p, JukeboxEvent::Stop));
        }
    }

    /// JukeboxBlockEntity.loadAdditional loads into a fresh entity for a
    /// template, but /data can replace a playing disc in a live entity.
    /// Only a real stop calls onSongChanged. setSongWithoutPlaying leaves
    /// an existing song alone when no usable elapsed time was supplied.
    pub(crate) fn load_jukebox(&mut self, p: IVec3, mut jukebox: Jukebox) -> bool {
        let old = self.jukeboxes.boxes.entry(p).or_default();
        // Like Inventory::capture, compare the saved data independently
        // of the playlist_mode cache, which can lag after a chunk load.
        old.listed = jukebox.listed;
        let same_disc = matches!((&old.record, &jukebox.record), (Some(a), Some(b)) if a.stacks_with(b));
        if same_disc {
            jukebox.playing = jukebox.playing.or(old.playing);
        }
        if *old == jukebox {
            return false;
        }
        let stopped = old.playing.is_some() && !same_disc;
        *old = jukebox;
        if stopped {
            // Don't let the outgoing playlist exchange items with the
            // chest during a data load.
            self.jukebox_events.push((p, JukeboxEvent::Stop));
            self.redstone_changed(p);
        } else {
            self.container_changed(p);
        }
        true
    }

    /// Whether the jukebox at `p` is playing a song (`isSignalSource`).
    pub fn jukebox_playing(&self, p: IVec3) -> bool {
        self.jukebox(p).is_some_and(|j| j.playing.is_some())
    }

    /// `JukeboxBlock.ownSignal`: 15 while a song plays.
    pub fn jukebox_signal(&self, p: IVec3) -> u8 {
        if self.jukebox_playing(p) { 15 } else { 0 }
    }

    /// `JukeboxBlockEntity.getComparatorOutput`: the record's song output,
    /// whether or not it still plays.
    pub fn jukebox_comparator(&self, p: IVec3) -> u8 {
        self.jukebox(p).and_then(|j| j.record).and_then(|s| song_of(s.item)).map_or(0, |(_, s)| s.comparator)
    }

    /// `JukeboxPlayable.tryInsertIntoJukebox`: puts one disc into an empty
    /// jukebox and starts its song. `false` (nothing taken) for a non-disc,
    /// a jukebox that already holds one, or no jukebox.
    pub fn insert_disc(&mut self, p: IVec3, disc: Stack) -> bool {
        if !self.get_block(p).is_some_and(|b| is_jukebox(b) && !has_record(b)) || song_of(disc.item).is_none() {
            return false;
        }
        self.set_the_item(p, Some(Stack { count: 1, ..disc }));
        true
    }

    /// `JukeboxBlockEntity.popOutTheItem`: the record pops out above the
    /// jukebox and the song stops. Returns what popped out. In playlist
    /// mode (v1.9 Track 6, Java 26.4) it pops out 2.2 above the jukebox's
    /// bottom centre, over the chest, and the next tick plays the next disc
    /// (ejecting skips a song); otherwise 1.01 above its corner plus half a
    /// block and up to 0.35 either way (`offsetRandomXZ(random, 0.7)`).
    pub fn eject_disc(&mut self, p: IVec3) -> Option<Stack> {
        let record = self.jukeboxes.boxes.get(&p)?.record?;
        let at = if self.jukebox_playlist_container(p) {
            p.as_dvec3() + DVec3::new(0.5, f64::from(2.2_f32), 0.5)
        } else {
            let mut spread =
                || (f64::from((self.roll() >> 40) as u32) / f64::from(1u32 << 24) - 0.5) * f64::from(0.7_f32);
            let (dx, dz) = (spread(), spread());
            p.as_dvec3() + DVec3::new(0.5 + dx, 1.01, 0.5 + dz)
        };
        self.set_the_item(p, None);
        if self.jukeboxes.pops.len() < 64 {
            self.jukeboxes.pops.push((at, record));
        }
        Some(record)
    }

    /// Records popped out of jukeboxes since the last call, with where
    /// each item entity starts.
    pub fn take_item_pops(&mut self) -> Vec<(DVec3, Stack)> {
        std::mem::take(&mut self.jukeboxes.pops)
    }

    /// The jukebox as a one-slot container (`ContainerSingleItem`): hoppers
    /// read its record, take it out (`splitTheItem`: the song stops, no
    /// item pops out) and put a disc in (`setTheItem`: it plays).
    /// `false` if there's no jukebox at `p`.
    pub(super) fn set_jukebox_record(&mut self, p: IVec3, stack: Option<Stack>) -> bool {
        let Some(block) = self.get_block(p).filter(|&b| is_jukebox(b)) else { return false };
        match stack {
            Some(disc) => {
                if !has_record(block) {
                    self.insert_disc(p, disc);
                }
            }
            None => self.set_the_item(p, None),
        }
        true
    }

    /// v1.9 Track 6: `JukeboxBlockEntity.isInPlaylistMode`: a block of
    /// `#jukebox_containers` directly above (built in: a chest, trapped
    /// chest or copper chest, waxed or not, exactly the blocks
    /// [`super::double_chest::state`] knows), with its container, and not
    /// half of a double chest. A data pack's change to the tag is read
    /// (v1.9 integration). v1.10 Track 7: as Java's `entityAbove instanceof
    /// Container`, any container a pack adds plays from its slots: a
    /// barrel, shulker box, hopper, dispenser, dropper or crafter.
    pub fn jukebox_playlist_container(&self, p: IVec3) -> bool {
        let above = p + IVec3::Y;
        let Some(block) = self.get_block(above) else { return false };
        let chest = super::double_chest::state(block);
        let in_tag = crate::datapack::game_tags::block_or(
            crate::datapack::game_tags::BlockTag::JukeboxContainers,
            block,
            || chest.is_some(),
        );
        in_tag
            && super::chest::is_chest(block)
            && chest.is_none_or(|s| s.ty == super::double_chest::ChestType::Single)
            && self.chests.contains_key(&above)
    }

    /// v1.10 Track 7: the slots of the playlist container above the
    /// jukebox at `p` (`getContainerSize`: 27, or a hopper's 5, a
    /// dispenser's or crafter's 9).
    fn playlist_slots(&self, p: IVec3) -> Option<&[Option<Stack>]> {
        let above = p + IVec3::Y;
        let size = super::chest::block_slots(self.get_block(above)?);
        Some(&self.chests.get(&above)?.slots[..size])
    }

    /// `JukeboxBlockEntity.shouldLoop`: the record is a disc and the
    /// jukebox is in playlist mode (a live check, not the block state).
    fn jukebox_should_loop(&self, p: IVec3) -> bool {
        self.jukebox(p).and_then(|j| j.record).is_some_and(|s| song_of(s.item).is_some())
            && self.jukebox_playlist_container(p)
    }

    /// The slot of the chest above the jukebox at `p` the jukebox screen
    /// marks "Playing Next" (`JukeboxMenu.getPlayingNextPos`: the next disc
    /// after the playlist position, in the chest's own 27 slots).
    /// `None` when the container above isn't the jukebox's playlist (v1.9
    /// integration: a pack took it out of `#jukebox_containers`).
    pub fn jukebox_playing_next(&self, p: IVec3) -> Option<usize> {
        if !self.get_block(p).is_some_and(is_jukebox) || !self.jukebox_playlist_container(p) {
            return None;
        }
        let start = self.jukebox(p).and_then(|j| j.playlist).unwrap_or(-1);
        next_playlist_slot(self.playlist_slots(p)?, start)
    }

    /// The jukebox's playlist position (`ContainerData` slot 0, -1 for
    /// none), as the jukebox screen syncs it to a LAN guest.
    pub fn set_jukebox_playlist(&mut self, p: IVec3, position: Option<i32>) {
        self.jukeboxes.boxes.entry(p).or_default().playlist = position;
    }

    /// `JukeboxBlockEntity.setTheItem`: the record changes, the block's
    /// `has_record` follows (`notifyItemChangedInJukebox`, flag 2), and a
    /// disc plays from its start while anything else stops the song.
    fn set_the_item(&mut self, p: IVec3, item: Option<Stack>) {
        let Some(block) = self.get_block(p).filter(|&b| is_jukebox(b)) else { return };
        let j = self.jukeboxes.boxes.entry(p).or_default();
        j.record = item;
        j.listed = playlist_mode(block);
        let next = state(item.is_some(), playlist_mode(block));
        if next != block {
            self.edit_flags(p, next, super::redstone_order::flags::UPDATE_CLIENTS);
        }
        match item.and_then(|s| song_of(s.item)) {
            Some((index, _)) => {
                // `JukeboxSongPlayer.play`: level event 1010.
                if let Some(j) = self.jukeboxes.boxes.get_mut(&p) {
                    j.playing = Some(0);
                }
                if self.records_started.len() < 64 {
                    self.records_started.push((p, index));
                }
                self.jukebox_song_changed(p);
            }
            None if self.jukebox_playing(p) => self.stop_jukebox(p),
            // Nothing was playing: comparators still read the record go.
            None => self.redstone_changed(p),
        }
    }

    /// `JukeboxSongPlayer.stop`: the stop game event and level event 1011,
    /// then `onSongChanged`.
    fn stop_jukebox(&mut self, p: IVec3) {
        if let Some(j) = self.jukeboxes.boxes.get_mut(&p)
            && j.playing.take().is_some()
        {
            self.jukebox_events.push((p, JukeboxEvent::Stop));
            self.jukebox_song_changed(p);
        }
    }

    /// `JukeboxBlockEntity.onSongChanged`: a playlist jukebox whose song
    /// stopped moves on to the next disc, or plays its own again
    /// (`tryToAdvancePlaylist(true)`); then neighbours and comparators
    /// update.
    fn jukebox_song_changed(&mut self, p: IVec3) {
        if !self.jukebox_playing(p) && self.jukebox_should_loop(p) {
            self.advance_playlist(p, true);
        }
        self.redstone_changed(p);
    }

    /// `JukeboxBlockEntity.tryToAdvancePlaylist`: swaps the record with the
    /// next disc in the container above (`advancePlaylist`) and plays it;
    /// with none, plays the record again if `replay` (`replayCurrentSong`).
    /// Nothing when the container above isn't its playlist (v1.9
    /// integration: the `playlist_mode` state can lag a pack's change to
    /// `#jukebox_containers` until the block above changes).
    fn advance_playlist(&mut self, p: IVec3, replay: bool) {
        let above = p + IVec3::Y;
        if self.remote || !self.jukebox_playlist_container(p) {
            return;
        }
        let Some(j) = self.jukebox(p) else { return };
        let record = j.record;
        let start = j.playlist.unwrap_or(-1);
        // Only a live playlist advance reads the inventory. Mode changes
        // and the HUD's Playing Next preview must leave the table alone.
        self.read_chest(above);
        let Some(slots) = self.playlist_slots(p) else { return };
        let next = next_playlist_slot(slots, start);
        let disc = next.and_then(|i| slots[i]);
        self.set_jukebox_playlist(p, next.map(|i| i as i32));
        match next {
            Some(i) => {
                self.set_block_chest_slot(above, i, record);
                self.set_the_item(p, disc);
            }
            None if replay => self.set_the_item(p, record),
            None => {}
        }
    }

    /// v1.9 Track 6: `JukeboxBlock.getStateForPlacement`, `updateShape` and
    /// `neighborChanged`: a jukebox's `playlist_mode` follows the block
    /// above it (`isInPlaylistMode`), set with flag 2.
    pub(super) fn track_jukebox_playlist(&mut self, p: IVec3, old: Block, new: Block) {
        if old == new {
            return;
        }
        if is_jukebox(new) {
            self.sync_playlist_mode(p);
        }
        let below = p - IVec3::Y;
        if self.get_block(below).is_some_and(is_jukebox) {
            self.sync_playlist_mode(below);
        }
    }

    fn sync_playlist_mode(&mut self, p: IVec3) {
        let Some(block) = self.get_block(p).filter(|&b| is_jukebox(b)) else { return };
        let listed = self.jukebox_playlist_container(p);
        self.jukeboxes.boxes.entry(p).or_default().listed = listed;
        let want = state(has_record(block), listed);
        if want != block {
            self.edit_flags(p, want, super::redstone_order::flags::UPDATE_CLIENTS);
        }
    }

    /// Block changes: a jukebox that goes (`preRemoveSideEffects`) pops its
    /// record and stops; a new jukebox gets an empty entity.
    pub(super) fn track_jukebox(&mut self, p: IVec3, old: Block, new: Block, side_effects: bool) {
        if is_jukebox(old) && !is_jukebox(new) {
            if let Some(j) = self.jukeboxes.boxes.remove(&p) {
                if j.playing.is_some() {
                    self.jukebox_events.push((p, JukeboxEvent::Stop));
                }
                // `popOutTheItem`: no rule gates it (v1.0 R2).
                if side_effects && let Some(record) = j.record {
                    self.drops.push((p, record));
                }
            }
        } else if is_jukebox(new) {
            // getTicker follows the placed state even when known-shape
            // placement skips sampling the chest and supplies no NBT.
            self.jukeboxes.boxes.entry(p).or_default().listed = playlist_mode(new);
        }
    }

    /// The jukeboxes' block entity tickers in loaded chunks
    /// (`JukeboxBlock.getTicker`, Java 26.4). One with a record
    /// (`tickWithRecord`) plays its song: it ends 20 ticks after its
    /// length, and while it plays there's `jukebox_play` and a note
    /// particle every 20 ticks (1.0 higher in playlist mode, above the
    /// chest) and the tune's notes; one whose song has stopped but should
    /// loop moves its playlist on. An empty one in `playlist_mode`
    /// (`tickWithoutRecord`) takes the next disc from the chest.
    pub fn tick_jukeboxes(&mut self) {
        if self.records.len() > 4096 {
            self.records.clear();
        }
        let mut work = std::mem::take(&mut self.jukeboxes.scratch);
        work.clear();
        work.extend(
            self.jukeboxes
                .boxes
                .iter()
                .filter(|(_, j)| j.playing.is_some() || j.record.is_some() || j.listed)
                .map(|(p, _)| *p),
        );
        for &p in &work {
            if !self.is_loaded(p) {
                continue;
            }
            let Some(block) = self.get_block(p).filter(|&b| is_jukebox(b)) else { continue };
            let Some(j) = self.jukeboxes.boxes.get(&p).copied() else { continue };
            if !has_record(block) {
                if playlist_mode(block) {
                    self.advance_playlist(p, false);
                }
                continue;
            }
            let Some(ticks) = j.playing else {
                if self.jukebox_should_loop(p) {
                    self.advance_playlist(p, true);
                }
                continue;
            };
            let Some((index, song)) = j.record.and_then(|r| song_of(r.item)) else { continue };
            if song.finished(ticks) {
                self.stop_jukebox(p);
                continue;
            }
            if ticks.is_multiple_of(20) {
                self.jukebox_events.push((p, JukeboxEvent::Play));
                // `spawnMusicParticles`: `nextInt(4) / 24` tints the note.
                let tint = (self.roll() % 4) as u8;
                let y: f32 = 1.2 + if self.jukebox_should_loop(p) { 1.0 } else { 0.0 };
                let mut burst = crate::particles::Burst::new(
                    crate::particles::Kind::Note,
                    p.as_dvec3() + DVec3::new(0.5, f64::from(y), 0.5),
                    1,
                );
                burst.color = Some(super::gadgets::note_color(tint));
                self.particles.push(crate::particles::Request::Burst(burst));
            }
            if ticks < song.length_ticks() {
                for note in tune(index, ticks) {
                    self.records.push(RecordNote { pos: p, ..note });
                }
            }
            if let Some(j) = self.jukeboxes.boxes.get_mut(&p) {
                j.playing = Some(ticks + 1);
            }
        }
        self.jukeboxes.scratch = work;
    }

    /// `[[x,y,z],"stack",ticks|null]` entries for the level file. v1.9
    /// Track 6: an entry has a fourth element, the playlist position, when
    /// there is one, and a jukebox in playlist mode is saved even without
    /// a record (`"-"`), so it still plays the chest's discs after a reload.
    pub fn jukeboxes_to_string(&self) -> String {
        let mut entries: Vec<_> = self
            .jukeboxes
            .boxes
            .iter()
            .filter(|(_, j)| j.record.is_some() || j.playlist.is_some() || j.listed)
            .map(|(p, j)| {
                let mut entry = serde_json::json!([p.to_array(), stack_to_string(j.record), j.playing]);
                if let Some(position) = j.playlist {
                    entry.as_array_mut().expect("an array").push(position.into());
                }
                (p.to_array(), entry)
            })
            .collect();
        entries.sort_by_key(|e| e.0);
        let entries: Vec<_> = entries.into_iter().map(|(_, e)| e).collect();
        serde_json::to_string(&entries).expect("jukebox serialization")
    }

    /// Restores saved jukeboxes. A song that had finished doesn't resume
    /// (`setSongWithoutPlaying` ignores finished songs). Entries without a
    /// playlist position (every save before v1.9) read as before.
    pub fn load_jukeboxes(&mut self, text: &str) {
        let Ok(entries) = serde_json::from_str::<Vec<serde_json::Value>>(text) else { return };
        for entry in entries {
            let Some(p) = entry.get(0).and_then(|v| serde_json::from_value::<[i32; 3]>(v.clone()).ok()) else {
                continue;
            };
            let Some(Some(record)) = entry.get(1).and_then(|v| v.as_str()).map(stack_from_str) else { continue };
            let playing = entry
                .get(2)
                .and_then(serde_json::Value::as_u64)
                .filter(|&t| record.and_then(|r| song_of(r.item)).is_some_and(|(_, s)| !s.finished(t)));
            let playlist = entry.get(3).and_then(serde_json::Value::as_i64).and_then(|v| i32::try_from(v).ok());
            let p = IVec3::from_array(p);
            // `listed` follows the block state, set again by the first tick
            // or edit; an entry saved without a record was in playlist mode.
            let listed = record.is_none();
            self.jukeboxes.boxes.insert(p, Jukebox { record, playing, playlist, listed });
        }
    }
}

/// A note of a song's score at `tick`: instrument, pitch and gain (the
/// position is filled in by the caller).
fn note(instrument: crate::world::gadgets::Instrument, pitch: i32, gain: f32) -> RecordNote {
    RecordNote { pos: IVec3::ZERO, instrument: instrument as u8, pitch: pitch.clamp(0, 24) as u8, gain }
}

fn mix(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// The notes song `index` sounds at `tick` (0-based from the song's start).
///
/// Each disc has an original seeded arrangement: a key, a mode, a tempo in
/// whole ticks per step, a lead and a bass instrument, a chord progression
/// and two eight-step motifs laid out as A A B A phrases, with an intro and
/// a closing bar. The score is a pure function of the disc and tick, so a
/// reloaded jukebox resumes in place and every listener hears the same.
pub fn tune(index: usize, tick: u64) -> impl Iterator<Item = RecordNote> {
    use crate::world::gadgets::Instrument as I;
    let mut out: [Option<RecordNote>; 4] = [None; 4];
    if index == FLURRY_SONG {
        flurry(tick, &mut out);
        return out.into_iter().flatten();
    }
    let seed = mix(0x5EC0_4D00 ^ index as u64);
    let song = SONGS[index.min(SONGS.len() - 1)];
    let step = [2u64, 3, 3, 4, 4, 5][(seed % 6) as usize];
    if !tick.is_multiple_of(step) {
        return out.into_iter().flatten();
    }
    let s = tick / step;
    let total_steps = song.length_ticks() / step;
    let (bar, pos) = (s / 8, (s % 8) as i32);
    const MODES: [[i32; 7]; 4] =
        [[0, 2, 4, 5, 7, 9, 11], [0, 2, 3, 5, 7, 8, 10], [0, 2, 3, 5, 7, 9, 10], [0, 2, 4, 7, 9, 12, 14]];
    let mode = MODES[(seed >> 8) as usize % 4];
    let key = ((seed >> 12) % 7) as i32;
    let degree = |d: i32| -> i32 {
        let octave = d.div_euclid(7);
        mode[d.rem_euclid(7) as usize] + 12 * octave
    };
    const PROGRESSIONS: [[i32; 4]; 6] =
        [[0, 4, 5, 3], [0, 3, 4, 0], [5, 3, 0, 4], [0, 5, 3, 4], [1, 4, 0, 0], [0, 2, 3, 4]];
    let section = bar / 16;
    let progression = PROGRESSIONS[(mix(seed ^ section) % 6) as usize];
    let root = progression[(bar % 4) as usize];
    let leads = [I::Harp, I::Bell, I::Flute, I::Chime, I::Xylophone, I::Pling, I::Guitar, I::IronXylophone, I::Banjo];
    let lead = leads[((seed >> 20) % leads.len() as u64) as usize];
    let bass = if (seed >> 24) & 1 == 0 { I::Bass } else { I::Didgeridoo };
    let closing = s + 8 >= total_steps;
    let intro = bar < 2;
    // Bass: the chord root on the bar's first and fifth steps.
    if pos == 0 || pos == 4 && !closing {
        out[0] = Some(note(bass, key + degree(root) + if pos == 4 { 7 } else { 0 }, 0.8));
    }
    // Lead: phrase motifs A A B A, each an eight-step rhythm and contour.
    let phrase = (bar / 4) % 4;
    let motif = mix(seed ^ (section << 8) ^ if phrase == 2 { 0xB } else { 0xA });
    let rhythm = (motif & 0xFF) as u8 | 1;
    if !intro && !closing && rhythm & (1u8 << pos) != 0 {
        let contour = ((motif >> (8 + pos as u64 * 3)) & 7) as i32 - 2;
        let pitch = key + degree(root + contour + if bar % 2 == 1 { 1 } else { 0 }) + 7;
        let pitch = if pitch > 24 { pitch - 12 } else { pitch };
        out[1] = Some(note(lead, pitch, 0.7));
    }
    // A broken chord on the off-steps, softer.
    if (seed >> 28) & 1 == 1 && pos % 2 == 1 && !closing {
        let tone = [0, 2, 4][(pos as usize / 2) % 3];
        out[2] = Some(note(I::Chime, key + degree(root + tone), 0.35));
    }
    // Percussion for the livelier discs.
    if !(seed >> 30).is_multiple_of(3) && !intro && !closing {
        out[3] = match pos {
            0 | 4 => Some(note(I::BassDrum, 6, 0.55)),
            2 | 6 => Some(note(I::Snare, 12, 0.4)),
            _ => Some(note(I::Hat, 18, 0.25)),
        };
    }
    if closing && pos == 0 && s + 8 >= total_steps && s + 8 < total_steps + 8 {
        out[1] = Some(note(lead, key + degree(0) + 12, 0.7));
    }
    out.into_iter().flatten()
}

/// v1.9 Track 6: Flurry's score, an original wintry piece written for
/// the game (it imitates nothing of the real recording). Chimes swirl up
/// and down the chord at three ticks a step, like wind-blown snow, over a
/// slow bass in a minor key; bells carry a tune through the middle; a
/// hushed snowfall of falling chimes and flute breaks it up; and the swirl
/// thins out to one last bell chord, 154 seconds in all (`flurry.json`).
/// Like every disc's score it is a pure function of the tick.
fn flurry(tick: u64, out: &mut [Option<RecordNote>; 4]) {
    use crate::world::gadgets::Instrument as I;
    const STEP: u64 = 3;
    const KEY: i32 = 4;
    const MINOR: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];
    // i, VI, III, VII; then i, iv, VI, V for the bells' bridge.
    const VERSE: [i32; 4] = [0, 5, 2, 6];
    const BRIDGE: [i32; 4] = [0, 3, 5, 4];
    // The swirl's shape over each bar, in scale steps above the chord root.
    const SWIRL: [i32; 8] = [0, 2, 4, 7, 9, 7, 4, 2];
    // The bells' four-bar tune, in scale steps above the key (-1 rests).
    const TUNE: [[i32; 8]; 4] = [
        [7, -1, -1, 9, 8, -1, 7, -1],
        [6, -1, 4, -1, 5, -1, -1, -1],
        [4, -1, 5, 6, 7, -1, 9, -1],
        [8, -1, 7, -1, 6, -1, -1, -1],
    ];
    if !tick.is_multiple_of(STEP) {
        return;
    }
    let degree = |d: i32| MINOR[d.rem_euclid(7) as usize] + 12 * d.div_euclid(7);
    let fold = |p: i32| if p > 24 { p - 12 } else { p };
    let s = tick / STEP;
    let total = SONGS[FLURRY_SONG].length_ticks() / STEP;
    if s >= total {
        return;
    }
    let (bar, pos) = (s / 8, (s % 8) as usize);
    let last_bar = (total - 1) / 8;
    let bells = (40..72).contains(&bar);
    let snowfall = (72..88).contains(&bar);
    let outro = bar >= 120;
    let progression = if bells { BRIDGE } else { VERSE };
    let root = progression[(bar % 4) as usize];
    if bar == last_bar {
        // The closing chord, once, on the last bar's first step.
        if pos == 0 {
            out[0] = Some(note(I::Bass, KEY + degree(0), 0.7));
            out[1] = Some(note(I::Bell, KEY + degree(7), 0.6));
            out[2] = Some(note(I::Chime, KEY + degree(9), 0.45));
        }
        return;
    }
    // Bass: the root on each bar's first step (every other bar while the snow falls).
    if pos == 0 && bar >= 8 && (!snowfall || bar.is_multiple_of(2)) {
        out[0] = Some(note(I::Bass, KEY + degree(root), if snowfall { 0.4 } else { 0.7 }));
    }
    if snowfall {
        // Falling chimes, one scale step lower each step, and a flute's long notes.
        let fall = 14 - (s % 15) as i32;
        out[1] = Some(note(I::Chime, fold(KEY + degree(fall)), 0.3));
        if pos == 0 || pos == 4 {
            out[2] = Some(note(I::Flute, fold(KEY + degree(root + 4)), 0.45));
        }
        return;
    }
    // The swirl: fading in over the intro and out over the outro.
    let gain = if bar < 8 {
        0.25 + 0.3 * bar as f32 / 8.0
    } else if outro {
        (0.55 * (1.0 - (bar - 120) as f32 / (last_bar - 120) as f32)).max(0.12)
    } else {
        0.55
    };
    out[1] = Some(note(I::Chime, fold(KEY + degree(root + SWIRL[pos])), gain));
    // The bells' tune through the bridge and the return.
    let tune = TUNE[(bar % 4) as usize][pos];
    if (bells || (88..120).contains(&bar)) && tune >= 0 {
        out[2] = Some(note(I::Bell, fold(KEY + degree(tune)), 0.6));
    }
    // Ice-crystal percussion: hats off the beat, a brushed snare, and a
    // soft kick under the bells.
    if (8..120).contains(&bar) {
        out[3] = match pos {
            0 if bells => Some(note(I::BassDrum, 6, 0.35)),
            4 => Some(note(I::Snare, 12, 0.2)),
            p if p % 2 == 1 => Some(note(I::Hat, 20, 0.18)),
            _ => None,
        };
    }
}

#[cfg(test)]
mod tests;
