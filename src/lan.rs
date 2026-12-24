//! VoxelCraft LAN protocol. Nonblocking, bounded TCP; all simulation stays on the authority.
mod dimensions;
pub mod headless;
pub mod latency;
pub mod maps;
pub mod mods;
pub mod server_list;
pub mod status;
pub mod travel;

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::inventory::components::{
    WRITABLE_MAX_PAGES, WRITABLE_PAGE_LENGTH, WRITTEN_PAGE_LENGTH, WRITTEN_TITLE_MAX_LENGTH,
};
use crate::world::wood::entities::MAX_LINE_CHARS;
use crate::world::{
    block::Block,
    chunk::{CHUNK_VOLUME, ChunkData},
    custom_dimension,
    terrain::{Dimension, Generator},
    world_type::{self, WorldOptions},
};
use glam::IVec3;

/// 2: chunk states may be 4096 and above (`STATE_CAPACITY` 16,384).
/// 3: chunk states may be 16,384 and above (`STATE_CAPACITY` 32,768).
/// 4: `Welcome` carries the world's generation (v0.13).
/// 5: v0.16's mobs, voices and sounds shift the dense `MobKind` and sound
/// numbers, so a build still versioned 0.15.0 refuses v0.15 peers.
/// It also adds the Book packet (issue #97), before any release used 5.
/// 6: desktop hosts send inventory changes separately from tick state.
/// 8: v1.0 second gap round R7 (GEN-06): the Map packet carries map images.
/// 9: v1.1 (still versioned 1.0.0): map markers carry banner names (Track 1),
/// arrows their effect colours (Track 3), and the egg-crack particle kind
/// (Track 4) is new, so a 1.0 peer is refused.
/// 10: v1.2: the state's overlay message and pot sides (Track 5), teleport,
/// ink and gust particles (Tracks 5 and 7), and the new block states
/// (Tracks 6 and 8), so a v1.1 peer is refused.
/// 11: v1.3: pot wobbles, off-hand swings and draws and illusion offsets.
/// 12: v1.4: the state's advancements, statistics and shown titles, and the
/// `statistics` command.
/// 13: v1.5: wolf coats and angry looks (Track 1), the scoreboard (Track 2),
/// boss bars (Track 3), command block states, carts, edits and the edit
/// screen (Track 4, with the `CommandBlock` packet), and the `Skin` packet
/// (Track 6), so a v1.4 peer is refused.
/// 14: v1.6: scoreboards sent in parts (Track 5, the `ScoreboardPart`
/// packet, tag 17), entity score holders and team-coloured outlines (Track
/// 5), and the snapshot's operator flag, palette codes counting the
/// Operator Utilities tab and the dimension of a command block edit (Track
/// 6), so a v1.5 peer is refused.
/// 15: v1.7: pack recipes and advancements (Track 1, tags 15 and 16), the
/// world border and tick state (Track 5, tags 18 and 19) and edited biomes
/// in the state (Track 5), so a v1.6 peer is refused.
/// 16: v1.8: the host's behaviour tags (Track 2, tag 22), styled chat
/// lines (Track 5, tag 25), waypoints, the dialog registry, shown dialogs
/// and custom clicks (Track 7, tags 29 to 32), and the guest's attributes
/// and `/swing` in its state (Track 6), so a v1.7 peer is refused.
/// 17: v1.9: Java 26.4's blocks, items, mobs and effects (Tracks 1 to 6),
/// pack block sound sets (Track 7, tag 42), the jukebox's playing-next slot
/// in the chest snapshot (Track 6) and the new palette codes after the End
/// crystal, so a v1.8 peer is refused.
/// 18: v1.10: each guest's own level (Track 1: travel, its own chunks,
/// entities and credits, and the pack resync notice), the golem's offered
/// flower (Track 3), the falling dust particle and entity splashes (Track
/// 5) and the reduced debug info rule in the guest's state (Track 6), so a
/// v1.9 peer is refused.
/// 19: v1.11: the status exchange (Track 3, tags 50 to 52), so a v1.10
/// peer is refused; its Multiplayer screen shows a v1.11 server as
/// incompatible through the old-host fallback.
/// 20: v1.12: the server-wide player list (Track 1, tag 53), command
/// completion (Track 2, tags 56 and 57), and styled mob names, sign lines,
/// block particles and operator broadcasts (Track 6), so a v1.11 peer is
/// refused.
/// 21: v1.12 command discovery. Tag 57 returns the replacement offset and
/// a list of choices instead of one completed line.
/// 22: State poses carry mob appearance, including mount gear, admired
/// items and shaking flags. Tag 60 updates a server-issued sign editor,
/// and tag 61 sends the current lectern page to its reader.
/// 23: v1.13: the exchange of mods between Hello and Welcome (Track 11,
/// tags 62 and 63), a mod's messages (tag 64), a mod's menu in the guest's
/// state (Track 4) and a custom mob's kind in its look (Track 3), so a
/// v1.12 peer is refused.
/// 24: v1.14: Welcome ends with the world's type and options (Track 0), tag
/// 37 measures latency (Track 7), and State's optional fields say what a
/// player is using, sees through and waits on (Tracks 6, 7 and 9), more of
/// how a mob looks (Tracks 10 to 12) and an evoker's fangs, so a v1.13 peer
/// is refused.
/// 25: v1.15: dimension definitions, map-making blocks, the operator
/// editors and new entity state.
pub const PROTOCOL: u16 = 25;
pub const GAME_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const MAX_FRAME: usize = 256 * 1024;
/// One inventory part per host tick leaves half the I/O budget for state and terrain.
pub const INVENTORY_PART_BYTES: usize = MAX_FRAME / 2;
/// v1.6 Track 5: the most bytes of one [`Packet::ScoreboardPart`], and of a
/// whole scoreboard sent that way.
pub const SCOREBOARD_PART_BYTES: usize = MAX_FRAME / 2;
pub const MAX_SCOREBOARD_BYTES: usize = 32 * 1024 * 1024;
const MAX_QUEUE: usize = 2 * 1024 * 1024;
pub const DISCOVERY_PORT: u16 = 4445;

#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub sequence: u32,
    pub yaw: f32,
    pub pitch: f32,
    pub forward: f32,
    pub right: f32,
    /// jump, descend, sprint, attack, use, flying.
    pub buttons: u8,
    pub selected: u8,
}
impl Input {
    pub fn movement(self) -> crate::player::MoveInput {
        crate::player::MoveInput {
            forward: self.forward as f64,
            right: self.right as f64,
            jump: self.buttons & 1 != 0,
            descend: self.buttons & 2 != 0,
            sprint: self.buttons & 4 != 0,
            ..Default::default()
        }
    }
}

#[derive(Clone)]
pub enum Packet {
    Hello {
        protocol: u16,
        version: String,
        profile: String,
    },
    Welcome {
        seed: u64,
        /// The world's [`Generation`](crate::world::terrain::Generation) number.
        generation: u8,
        dimension: String,
        id: u32,
        /// v1.14 Track 0: the world's type and structures. The host sends
        /// every chunk; the guest's own generator answers for the rest, such
        /// as biomes, their colours and the sea level.
        options: Arc<WorldOptions>,
    },
    Input(Input),
    /// Immediate action on the same validated authority as CLI players.
    Command(String),
    /// Slot click with the inventory revision shown to the client.
    Click {
        slot: u16,
        right: bool,
        shift: bool,
        revision: u32,
        /// The displayed crafting grid, or zero while its contents are pending.
        grid_size: u8,
        /// v1.0 gap track 6: the clicked bundle's selected stack, chosen
        /// with the wheel over it (Java's `ServerboundSelectBundleItemPacket`).
        selected: Option<u8>,
    },
    Chat(String),
    State(serde_json::Value),
    Chunk {
        pos: IVec3,
        data: Arc<ChunkData>,
    },
    /// Changed cells of a chunk the client already has: (linear index, new state).
    Edits {
        pos: IVec3,
        cells: Vec<(u16, Block)>,
    },
    Disconnect(String),
    /// A guest's book editor closed (`ServerboundEditBookPacket`): the pages
    /// of its book and quill, signed when `title` is set. Its own packet
    /// because a full book is far over a `Command`'s 1024 bytes (issue #97).
    Book {
        pages: Vec<String>,
        title: Option<String>,
        offhand: bool,
    },
    /// Tag 61. Only the active reader gets the current page. Count zero
    /// closes an invalidated reader. Empty books show one blank page.
    LecternPage {
        pos: IVec3,
        open: bool,
        page: u32,
        count: u32,
        text: String,
    },
    /// An ordered part of the host's inventory update for this client.
    InventoryPart {
        last: bool,
        bytes: Vec<u8>,
    },
    /// v1.0 second gap round R7 (GEN-06): a map's image and markers, as
    /// Java's `ClientboundMapItemDataPacket` (only the changed colours).
    Map(Box<MapPacket>),
    /// v1.5 Track 6 (DEF-04): a player's skin, as
    /// [`crate::entity::player_skin::PlayerSkin::encode`] gives it (at most
    /// [`MAX_SKIN_BYTES`]): a guest's own (`player` empty) to its host when
    /// it changes, and each player's from the host to every guest, by name.
    /// The receiver checks the bytes and draws the default skin for any it
    /// can't use.
    Skin {
        player: String,
        bytes: Vec<u8>,
    },
    /// Save a jigsaw's settings and, optionally, generate from them (tag 41).
    Jigsaw(String),
    /// v1.5: a guest's command block edit (`ServerboundSetCommandBlockPacket`
    /// and `…CommandMinecartPacket`) as JSON. Its own packet because a
    /// 32,500-character command is far over a `Command`'s 1024 bytes.
    CommandBlock(String),
    /// One edit of a host-opened structure block, including its serial.
    StructureBlock(String),
    /// v1.6 Track 5: an ordered part of the host's scoreboard (the JSON a
    /// state snapshot's `scoreboard` key carries) when it is too large for
    /// one snapshot. The guest applies it once the `last` part arrives.
    /// Tag 17.
    ScoreboardPart {
        last: bool,
        bytes: Vec<u8>,
    },
    /// v1.7 Track 5 (DEF-03): the border of the guest's level, sent as it
    /// changes and with the level (`ClientboundInitializeBorderPacket` and
    /// its kin). Tag 18.
    WorldBorder(crate::world::border::Sync),
    /// v1.7 Track 5: the host's tick rate, freeze and steps left
    /// (`ClientboundTickingStatePacket`, `…TickingStepPacket`). Tag 19.
    TickState {
        rate: f32,
        frozen: bool,
        steps: i32,
    },
    /// v1.7 Track 1: an ordered part of the host's data pack recipes (their
    /// files and item tags, as JSON), so a guest's recipe book lists and
    /// unlocks them. Sent after each data pack install; the guest installs
    /// them once the `last` part arrives. Tag 15.
    PackRecipes {
        last: bool,
        bytes: Vec<u8>,
    },
    /// v1.7 Track 1: the same for the host's data pack advancements, so a
    /// guest's Advancements screen shows the host's tree. Tag 16.
    PackAdvancements {
        last: bool,
        bytes: Vec<u8>,
    },
    /// v1.8 Track 2: the same for the host's tags the game's behaviour
    /// reads where its packs change them (`datapack::active::lan_tags_payload`),
    /// so a guest digs and harvests by the host's tool tags. Tag 22.
    PackTags {
        last: bool,
        bytes: Vec<u8>,
    },
    /// v1.9 Track 7: the same for the host's block sound sets that its
    /// packs change (`datapack::sound_sets::lan_payload`), so a guest's
    /// blocks sound as the host's do. Tag 42.
    PackSoundSets {
        last: bool,
        bytes: Vec<u8>,
    },
    /// v1.8 Track 7 (DEF-03): a change to what the guest's locator bar
    /// tracks (`ClientboundTrackedWaypointPacket`), host to guest. Tag 29.
    Waypoint(crate::waypoints::Packet),
    /// v1.8 Track 7: an ordered part of the host's dialog registry
    /// ([`crate::dialog::Registry::to_lan`]: its data packs' dialogs and
    /// the dialog tags), sent after each data pack install; the guest
    /// installs it once the `last` part arrives. Tag 30.
    DialogRegistryPart {
        last: bool,
        bytes: Vec<u8>,
    },
    /// v1.8 Track 7: `/dialog show` (the JSON of
    /// [`crate::commands::dialog::Shown::to_lan`]) or, empty, `/dialog
    /// clear` for this guest (`ClientboundShowDialogPacket`,
    /// `…ClearDialogPacket`). Tag 31.
    Dialog(Option<String>),
    /// v1.8 Track 7: a dialog button's custom action, guest to host
    /// (`ServerboundCustomClickActionPacket`): its id and its payload's
    /// JSON. Tag 32.
    CustomClick {
        id: String,
        payload: Option<String>,
    },
    /// v1.8 Track 5 (DEF-03): a chat line with styles, as Java's component
    /// JSON ([`crate::text::encode`]), at most [`MAX_STYLED_CHAT`] bytes
    /// (`ClientboundSystemChatPacket`). A line without styles still goes
    /// as [`Packet::Chat`]. Tag 25.
    StyledChat(String),
    /// v1.11 Track 3: a client asks for the host's status instead of
    /// joining (Java's `ServerboundStatusRequestPacket`, sent in place of
    /// [`Packet::Hello`]). Tag 50.
    StatusRequest,
    /// v1.11 Track 3: the host's status as Java's status JSON
    /// ([`status::Status::to_json`], at most [`MAX_STATUS_JSON`] bytes;
    /// `ClientboundStatusResponsePacket`). Tag 51.
    StatusResponse(String),
    /// v1.11 Track 3: a status client's ping and the host's echo of it
    /// (`ServerboundPingRequestPacket`, `ClientboundPongResponsePacket`).
    /// Tag 52.
    Ping(u64),
    /// v1.12 Track 1: every player on the host's list, whatever level each
    /// is in, with its game mode, host to guest, sent as it changes
    /// (`ClientboundPlayerInfoUpdatePacket`'s `ADD_PLAYER` and
    /// `UPDATE_GAME_MODE`; [`Packet::Latencies`] follow it). At most
    /// [`MAX_PLAYER_LIST`] names of at most 24 bytes. Tag 53.
    PlayerList(Vec<(String, crate::rules::GameMode)>),
    /// v1.14 Track 7: a number the host sends each guest every 15 seconds,
    /// which the guest sends straight back ([`latency`];
    /// `ClientboundKeepAlivePacket`, `ServerboundKeepAlivePacket`). Tag 37.
    KeepAlive(u64),
    /// v1.14 Track 7: the guests' measured latencies in milliseconds, by
    /// name, host to guest (`ClientboundPlayerInfoUpdatePacket`'s
    /// `UPDATE_LATENCY`). At most [`MAX_PLAYER_LIST`]. Tag 37 too.
    Latencies(Vec<(String, u32)>),
    /// A guest's chat edits or Tab request the matches for this line,
    /// with an id the answer carries (`ServerboundCommandSuggestionPacket`,
    /// at most [`MAX_SUGGESTION_TEXT`] bytes). Tag 56.
    CommandSuggestion {
        id: u32,
        command: String,
    },
    /// The host's answer to the [`Packet::CommandSuggestion`] with this id.
    /// Each choice replaces the input from byte `start` to the end. Tag 57.
    CommandSuggestions {
        id: u32,
        start: u16,
        words: Vec<String>,
    },
    /// v1.12 Track 6: a sign editor can exceed a command's byte limit.
    /// The server owns the position and side for this editor serial.
    /// Only four literal lines come back. Tag 60.
    SignUpdate {
        serial: u32,
        lines: [String; 4],
    },
    /// v1.13 Track 11: the host's mods, its answer to a [`Packet::Hello`] it
    /// has nothing against ([`mods`]). Tag 62.
    HostMods(mods::ModList),
    /// v1.13 Track 11: the guest's mods, its answer to
    /// [`Packet::HostMods`]. Tag 63.
    GuestMods(mods::ModList),
    /// v1.15: the host's resolved dimension definitions, once after the
    /// mods agree and before the first [`Packet::Welcome`]. Tag 43.
    /// Only a joining guest may register the contents.
    Dimensions(String),
    /// v1.13 Track 11: `net.send` from one half of a mod to the other, both
    /// ways: the channel, `mod_id:name`, and the JSON, at most
    /// [`NET_BYTES`](crate::mods::limits::NET_BYTES). The host names the
    /// player it came from itself. Tag 64.
    ModMessage {
        channel: String,
        data: String,
    },
}

/// v1.14 Track 7: [`Packet::KeepAlive`] and [`Packet::Latencies`].
const LATENCY_TAG: u8 = 37;

/// v1.12 Track 1: the most players a [`Packet::PlayerList`] names: a
/// dedicated server's largest `max-players` the host lets in, and the host.
pub const MAX_PLAYER_LIST: usize = 2048;

/// Maximum bytes in a chat line or a submitted command.
pub const MAX_COMMAND_BYTES: usize = 1024;
/// Maximum bytes of text per request or across all words in a reply.
pub const MAX_SUGGESTION_TEXT: usize = 32_500;
/// `ServerCommandSuggestionsProvider.MAX_COMMAND_SUGGESTIONS`.
pub const MAX_SUGGESTIONS: usize = 1000;

/// A completion replaces one token and must leave a submittable line.
pub fn valid_suggestion(start: usize, word: &str) -> bool {
    !word.is_empty()
        && word.len() <= MAX_COMMAND_BYTES.saturating_sub(start)
        && !word.contains(|c: char| c.is_control() || c.is_whitespace())
}

/// v1.11 Track 3: the most bytes of a [`Packet::StatusResponse`]'s JSON:
/// Java's 32,767 characters (`ClientboundStatusResponsePacket`'s
/// `lenientJson(32767)`) of up to three UTF-8 bytes each.
pub const MAX_STATUS_JSON: usize = 32_767 * 3;

/// v1.8 Track 5: the most bytes of a [`Packet::StyledChat`]'s JSON.
pub const MAX_STYLED_CHAT: usize = 32 * 1024;

/// v1.8 Track 5: the packet that carries a chat line to a guest:
/// [`Packet::StyledChat`] when it has styles or is too long for a
/// [`Packet::Chat`]'s 1024 bytes, and fits; else its plain text, cut to
/// those.
pub fn chat_packet(line: &crate::text::Text) -> Packet {
    if line.is_styled() || line.len() > 1024 {
        let json = crate::text::encode(line);
        if json.len() <= MAX_STYLED_CHAT {
            return Packet::StyledChat(json);
        }
    }
    let words = line.words();
    let mut end = words.len().min(1024);
    while !words.is_char_boundary(end) {
        end -= 1;
    }
    Packet::Chat(words[..end].to_string())
}

/// v1.8 Track 7: the most bytes of a shown dialog's JSON and of a custom
/// action's payload (Java's `MAX_PAYLOAD_SIZE` is 65536; an inline dialog
/// is a packet of its own).
pub const MAX_DIALOG_JSON: usize = MAX_FRAME / 2;
pub const MAX_CUSTOM_PAYLOAD: usize = 65_536;

/// v1.7 Track 1: the most bytes of one pack data part, and of the whole
/// data of one kind.
pub const PACK_PART_BYTES: usize = MAX_FRAME / 2;
pub const MAX_PACK_BYTES: usize = 32 * 1024 * 1024;

/// Three resource locations, the escaped replacement state and envelope.
const MAX_JIGSAW_EDIT: usize = 4096;

/// v1.5: the largest command block edit: 32,500 characters of up to four
/// UTF-8 bytes each, with room for the JSON around them.
pub const MAX_COMMAND_BLOCK_EDIT: usize = 4 * crate::world::command_block::MAX_COMMAND + 1024;
pub const MAX_STRUCTURE_EDIT: usize = 4096;

/// v1.5 Track 6 (DEF-04): the largest skin a `Skin` packet carries: the
/// model, the image flag and 64 × 64 RGBA.
pub const MAX_SKIN_BYTES: usize = 2 + crate::entity::player_skin::BYTES;

/// A map's header, markers and changed colours for a LAN client.
#[derive(Clone, Debug, PartialEq)]
pub struct MapPacket {
    pub id: u32,
    pub scale: u8,
    /// Dimension save key. Codes 0–2 retain their original encoding,
    /// while 3 is followed by a namespaced string.
    pub dimension: String,
    pub center: (i32, i32),
    pub tracking: bool,
    pub unlimited: bool,
    pub locked: bool,
    /// Kind, x, z, Java rotation and (v1.1 Track 1) name of each marker,
    /// empty for none.
    pub decorations: Vec<(String, f64, f64, f32, String)>,
    /// Java's `MapPatch`: the rectangle (x, z, width, height) of colours
    /// that changed, row by row, if any did.
    pub patch: Option<(u8, u8, u8, u8, Vec<u8>)>,
}

/// Most markers a map packet carries.
pub const MAX_MAP_DECORATIONS: usize = 1024;

/// Most cells an `Edits` packet carries; more changes send the whole chunk.
pub const MAX_EDITS: usize = 1024;
/// The saved component marker is outside Java's JSON length limit.
const PAGE_UNITS: usize = WRITTEN_PAGE_LENGTH + crate::text::STYLED_LINE.len_utf16();

fn check_lectern(open: bool, page: u32, count: u32, text: &str) -> io::Result<()> {
    if count == 0 {
        if open || page != 0 || !text.is_empty() {
            return Err(bad("invalid lectern close"));
        }
    } else if page >= count || crate::inventory::components::java_json_len(text) > WRITTEN_PAGE_LENGTH {
        return Err(bad("invalid lectern page"));
    }
    Ok(())
}
/// Book and sign text use UTF-16, the unit Java's length limits count, so
/// the largest book (100 pages of 1024 units, about 205 KB) fits a frame.
fn utf16(out: &mut Vec<u8>, s: &str, max: usize) -> io::Result<()> {
    let units: Vec<u16> = s.encode_utf16().collect();
    if units.len() > max {
        return Err(bad("text too long"));
    }
    out.extend_from_slice(&(units.len() as u16).to_le_bytes());
    out.extend(units.iter().flat_map(|u| u.to_le_bytes()));
    Ok(())
}
fn bad(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
fn string(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u16).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

impl Packet {
    /// The [`Packet::Welcome`] of player `id` to `dimension` of
    /// `generator`'s world.
    pub fn welcome(generator: &Generator, dimension: Dimension, id: u32) -> Self {
        Self::Welcome {
            seed: generator.seed,
            generation: generator.generation.number(),
            dimension: dimension.name().into(),
            id,
            options: generator.options().clone(),
        }
    }

    pub fn encode(&self) -> io::Result<Vec<u8>> {
        let mut out = Vec::new();
        match self {
            Self::Hello { protocol, version, profile } => {
                if version.len() > 32 || profile.len() > 24 {
                    return Err(bad("invalid handshake text"));
                }
                out.push(0);
                out.extend_from_slice(&protocol.to_le_bytes());
                string(&mut out, version);
                string(&mut out, profile);
            }
            Self::Welcome { seed, generation, dimension, id, options } => {
                if dimension.is_empty() || dimension.len() > custom_dimension::MAX_ID {
                    return Err(bad("invalid dimension name"));
                }
                let options = options.to_text();
                if options.len() > world_type::MAX_TEXT {
                    return Err(bad("world options too long"));
                }
                out.push(1);
                out.extend_from_slice(&seed.to_le_bytes());
                out.push(*generation);
                string(&mut out, dimension);
                out.extend_from_slice(&id.to_le_bytes());
                string(&mut out, &options);
            }
            Self::Input(i) => {
                out.push(2);
                out.extend_from_slice(&i.sequence.to_le_bytes());
                for f in [i.yaw, i.pitch, i.forward, i.right] {
                    out.extend_from_slice(&f.to_le_bytes());
                }
                out.extend_from_slice(&[i.buttons, i.selected]);
            }
            Self::Command(s) | Self::Chat(s) | Self::Disconnect(s) => {
                if s.len() > MAX_COMMAND_BYTES {
                    return Err(bad("text exceeds 1024 bytes"));
                }
                out.push(match self {
                    Self::Command(_) => 3,
                    Self::Chat(_) => 4,
                    _ => 7,
                });
                string(&mut out, s);
            }
            Self::State(v) => {
                out.push(5);
                out.extend_from_slice(&serde_json::to_vec(v)?);
            }
            Self::Chunk { pos, data } => {
                out.push(6);
                for p in pos.to_array() {
                    out.extend_from_slice(&p.to_le_bytes());
                }
                let mut row = [Block::AIR; 32];
                let mut previous = Block::AIR;
                let mut run = 0u16;
                for start in (0..CHUNK_VOLUME).step_by(32) {
                    data.copy_row(start, &mut row);
                    for b in row {
                        if run > 0 && b != previous {
                            out.extend_from_slice(&run.to_le_bytes());
                            out.extend_from_slice(&previous.0.to_le_bytes());
                            run = 0;
                        }
                        previous = b;
                        run += 1;
                    }
                }
                out.extend_from_slice(&run.to_le_bytes());
                out.extend_from_slice(&previous.0.to_le_bytes());
            }
            Self::Edits { pos, cells } => {
                if cells.len() > MAX_EDITS {
                    return Err(bad("too many edits"));
                }
                out.push(9);
                for p in pos.to_array() {
                    out.extend_from_slice(&p.to_le_bytes());
                }
                for (i, b) in cells {
                    out.extend_from_slice(&i.to_le_bytes());
                    out.extend_from_slice(&b.0.to_le_bytes());
                }
            }
            Self::Click { slot, right, shift, revision, grid_size, selected } => {
                if !matches!(grid_size, 0 | 2 | 3) {
                    return Err(bad("invalid crafting grid size"));
                }
                if selected.is_some_and(|i| usize::from(i) >= crate::content::bundle::SHOWN_MAX) {
                    return Err(bad("invalid bundle selection"));
                }
                out.push(8);
                out.extend_from_slice(&slot.to_le_bytes());
                out.extend_from_slice(&[u8::from(*right), u8::from(*shift)]);
                out.extend_from_slice(&revision.to_le_bytes());
                out.push(*grid_size);
                out.push(selected.map_or(0, |i| i + 1));
            }
            Self::Book { pages, title, offhand } => {
                if pages.len() > WRITABLE_MAX_PAGES {
                    return Err(bad("too many book pages"));
                }
                out.push(10);
                out.push(u8::from(*offhand) | u8::from(title.is_some()) << 1);
                if let Some(title) = title {
                    utf16(&mut out, title, WRITTEN_TITLE_MAX_LENGTH)?;
                }
                out.push(pages.len() as u8);
                for page in pages {
                    utf16(&mut out, page, WRITABLE_PAGE_LENGTH)?;
                }
            }
            Self::LecternPage { pos, open, page, count, text } => {
                check_lectern(*open, *page, *count, text)?;
                out.push(61);
                for axis in pos.to_array() {
                    out.extend_from_slice(&axis.to_le_bytes());
                }
                out.push(u8::from(*open));
                out.extend_from_slice(&page.to_le_bytes());
                out.extend_from_slice(&count.to_le_bytes());
                utf16(&mut out, text, PAGE_UNITS)?;
            }
            Self::InventoryPart { last, bytes } => {
                if bytes.is_empty() || bytes.len() > INVENTORY_PART_BYTES {
                    return Err(bad("invalid inventory part size"));
                }
                out.extend_from_slice(&[11, u8::from(*last)]);
                out.extend_from_slice(bytes);
            }
            Self::ScoreboardPart { last, bytes } => {
                if bytes.is_empty() || bytes.len() > SCOREBOARD_PART_BYTES {
                    return Err(bad("invalid scoreboard part size"));
                }
                out.extend_from_slice(&[17, u8::from(*last)]);
                out.extend_from_slice(bytes);
            }
            Self::WorldBorder(border) => {
                out.push(18);
                border.encode(&mut out);
            }
            Self::TickState { rate, frozen, steps } => {
                if !rate.is_finite() || *rate < 1.0 || *steps < 0 {
                    return Err(bad("invalid tick state"));
                }
                out.push(19);
                out.extend_from_slice(&rate.to_le_bytes());
                out.push(u8::from(*frozen));
                out.extend_from_slice(&steps.to_le_bytes());
            }
            Self::PackRecipes { last, bytes }
            | Self::PackAdvancements { last, bytes }
            | Self::PackTags { last, bytes }
            | Self::PackSoundSets { last, bytes } => {
                if bytes.is_empty() || bytes.len() > PACK_PART_BYTES {
                    return Err(bad("invalid pack data part size"));
                }
                let tag = match self {
                    Self::PackRecipes { .. } => 15,
                    Self::PackAdvancements { .. } => 16,
                    Self::PackSoundSets { .. } => 42,
                    _ => 22,
                };
                out.extend_from_slice(&[tag, u8::from(*last)]);
                out.extend_from_slice(bytes);
            }
            Self::Waypoint(p) => {
                out.push(29);
                p.encode(&mut out);
            }
            Self::DialogRegistryPart { last, bytes } => {
                if bytes.is_empty() || bytes.len() > PACK_PART_BYTES {
                    return Err(bad("invalid dialog registry part size"));
                }
                out.extend_from_slice(&[30, u8::from(*last)]);
                out.extend_from_slice(bytes);
            }
            Self::Dialog(json) => {
                if json.as_ref().is_some_and(|j| j.is_empty() || j.len() > MAX_DIALOG_JSON) {
                    return Err(bad("invalid dialog"));
                }
                out.push(31);
                out.extend_from_slice(json.as_deref().unwrap_or("").as_bytes());
            }
            Self::CustomClick { id, payload } => {
                if id.len() > 256 || payload.as_ref().is_some_and(|p| p.len() > MAX_CUSTOM_PAYLOAD) {
                    return Err(bad("invalid custom click"));
                }
                out.push(32);
                string(&mut out, id);
                if let Some(p) = payload {
                    out.extend_from_slice(p.as_bytes());
                }
            }
            Self::Skin { player, bytes } => {
                if player.len() > 24 || bytes.len() > MAX_SKIN_BYTES {
                    return Err(bad("invalid skin"));
                }
                out.push(13);
                string(&mut out, player);
                out.extend_from_slice(bytes);
            }
            Self::Jigsaw(json) => {
                if json.is_empty() || json.len() > MAX_JIGSAW_EDIT {
                    return Err(bad("invalid jigsaw edit"));
                }
                out.push(41);
                out.extend_from_slice(json.as_bytes());
            }
            Self::CommandBlock(json) => {
                if json.len() > MAX_COMMAND_BLOCK_EDIT {
                    return Err(bad("command block edit too long"));
                }
                out.push(14);
                out.extend_from_slice(json.as_bytes());
            }
            Self::StructureBlock(json) => {
                if json.is_empty() || json.len() > MAX_STRUCTURE_EDIT {
                    return Err(bad("invalid structure block edit length"));
                }
                out.push(40);
                out.extend_from_slice(json.as_bytes());
            }
            Self::StyledChat(json) => {
                if json.len() > MAX_STYLED_CHAT {
                    return Err(bad("styled chat line too long"));
                }
                out.push(25);
                out.extend_from_slice(json.as_bytes());
            }
            Self::StatusRequest => out.push(50),
            Self::StatusResponse(json) => {
                if json.is_empty() || json.len() > MAX_STATUS_JSON {
                    return Err(bad("invalid status"));
                }
                out.push(51);
                out.extend_from_slice(json.as_bytes());
            }
            Self::Ping(time) => {
                out.push(52);
                out.extend_from_slice(&time.to_le_bytes());
            }
            Self::KeepAlive(id) => latency::write_keep_alive(&mut out, *id),
            Self::Latencies(list) => latency::write_latencies(&mut out, list)?,
            Self::PlayerList(players) => {
                if players.len() > MAX_PLAYER_LIST || players.iter().any(|(name, _)| name.len() > 24) {
                    return Err(bad("invalid player list"));
                }
                out.push(53);
                out.extend_from_slice(&(players.len() as u16).to_le_bytes());
                for (name, mode) in players {
                    string(&mut out, name);
                    out.push(crate::rules::GameMode::ALL.iter().position(|m| m == mode).unwrap() as u8);
                }
            }
            Self::CommandSuggestion { id, command } => {
                if command.len() > MAX_SUGGESTION_TEXT {
                    return Err(bad("suggestion request too long"));
                }
                out.push(56);
                out.extend_from_slice(&id.to_le_bytes());
                string(&mut out, command);
            }
            Self::CommandSuggestions { id, start, words } => {
                if words.len() > MAX_SUGGESTIONS
                    || usize::from(*start) > MAX_COMMAND_BYTES
                    || words.iter().any(|w| !valid_suggestion(usize::from(*start), w))
                    || words.iter().map(String::len).sum::<usize>() > MAX_SUGGESTION_TEXT
                {
                    return Err(bad("invalid suggestions"));
                }
                out.push(57);
                out.extend_from_slice(&id.to_le_bytes());
                out.extend_from_slice(&start.to_le_bytes());
                out.extend_from_slice(&(words.len() as u16).to_le_bytes());
                for word in words {
                    string(&mut out, word);
                }
            }
            Self::SignUpdate { serial, lines } => {
                out.push(60);
                out.extend_from_slice(&serial.to_le_bytes());
                for line in lines {
                    utf16(&mut out, line, MAX_LINE_CHARS)?;
                }
            }
            Self::Map(m) => {
                if m.scale > 4 || m.decorations.len() > MAX_MAP_DECORATIONS {
                    return Err(bad("invalid map"));
                }
                out.push(12);
                out.extend_from_slice(&m.id.to_le_bytes());
                out.push(m.scale);
                if let Some(i) = Dimension::BUILTINS.iter().position(|d| d.name() == m.dimension) {
                    out.push(i as u8);
                } else if crate::world::custom_dimension::valid_key(&m.dimension) {
                    out.push(3);
                    string(&mut out, &m.dimension);
                } else {
                    return Err(bad("invalid map dimension"));
                }
                out.extend_from_slice(&m.center.0.to_le_bytes());
                out.extend_from_slice(&m.center.1.to_le_bytes());
                out.push(u8::from(m.tracking) | u8::from(m.unlimited) << 1 | u8::from(m.locked) << 2);
                out.extend_from_slice(&(m.decorations.len() as u16).to_le_bytes());
                for (kind, x, z, rotation, name) in &m.decorations {
                    if kind.len() > 32 || name.len() > crate::inventory::STACK_NAME_MAX {
                        return Err(bad("invalid map marker"));
                    }
                    string(&mut out, kind);
                    out.extend_from_slice(&x.to_le_bytes());
                    out.extend_from_slice(&z.to_le_bytes());
                    out.extend_from_slice(&rotation.to_le_bytes());
                    string(&mut out, name);
                }
                match &m.patch {
                    Some((x, z, w, h, colors)) => {
                        let (w, h) = (usize::from(*w), usize::from(*h));
                        if usize::from(*x) + w > 128 || usize::from(*z) + h > 128 || colors.len() != w * h {
                            return Err(bad("invalid map patch"));
                        }
                        out.extend_from_slice(&[1, *x, *z, w as u8, h as u8]);
                        out.extend_from_slice(colors);
                    }
                    None => out.push(0),
                }
            }
            Self::HostMods(list) | Self::GuestMods(list) => {
                out.push(if matches!(self, Self::HostMods(_)) { 62 } else { 63 });
                list.write(&mut out)?;
            }
            Self::Dimensions(text) => {
                if text.len() > custom_dimension::MAX_TEXT {
                    return Err(bad("dimension definitions too long"));
                }
                out.extend_from_slice(&[43, dimensions::VERSION]);
                string(&mut out, text);
            }
            Self::ModMessage { channel, data } => {
                out.push(64);
                mods::write_message(&mut out, channel, data)?;
            }
        }
        if out.len() > MAX_FRAME {
            return Err(bad("frame too large"));
        }
        let mut frame = (out.len() as u32).to_le_bytes().to_vec();
        frame.extend(out);
        Ok(frame)
    }
    pub fn decode(bytes: &[u8]) -> io::Result<Self> {
        let mut r = Reader(bytes);
        let packet = match r.u8()? {
            0 => Self::Hello { protocol: r.u16()?, version: r.text(32)?, profile: r.text(24)? },
            1 => Self::Welcome {
                seed: r.u64()?,
                generation: r.u8()?,
                dimension: r.text(crate::world::custom_dimension::MAX_ID)?,
                id: r.u32()?,
                options: Arc::new(
                    WorldOptions::from_text(&r.text(world_type::MAX_TEXT)?)
                        .map_err(|e| bad(&format!("invalid world options: {e}")))?,
                ),
            },
            2 => {
                let i = Input {
                    sequence: r.u32()?,
                    yaw: r.f32()?,
                    pitch: r.f32()?,
                    forward: r.f32()?,
                    right: r.f32()?,
                    buttons: r.u8()?,
                    selected: r.u8()?,
                };
                if !i.yaw.is_finite()
                    || !i.pitch.is_finite()
                    || !i.forward.is_finite()
                    || !i.right.is_finite()
                    || i.forward.abs() > 1.0
                    || i.right.abs() > 1.0
                    || i.selected >= 9
                    || i.buttons & !63 != 0
                {
                    return Err(bad("invalid player input"));
                }
                Self::Input(i)
            }
            tag @ (3 | 4 | 7) => {
                let s = r.text(MAX_COMMAND_BYTES)?;
                match tag {
                    3 => Self::Command(s),
                    4 => Self::Chat(s),
                    _ => Self::Disconnect(s),
                }
            }
            5 => {
                let value = serde_json::from_slice(r.0)?;
                r.0 = &[];
                Self::State(value)
            }
            6 => {
                let pos = IVec3::new(r.i32()?, r.i32()?, r.i32()?);
                if pos.x.abs_diff(0) > 937_500 || pos.z.abs_diff(0) > 937_500 || !(-2..10).contains(&pos.y) {
                    return Err(bad("invalid chunk position"));
                }
                let mut blocks = ChunkData::new_dense(Block::AIR);
                let mut cursor = 0;
                while !r.0.is_empty() {
                    let run = r.u16()? as usize;
                    let b = Block(r.u16()?);
                    if run == 0 || cursor + run > CHUNK_VOLUME || b.0 as usize >= crate::world::block::STATE_CAPACITY {
                        return Err(bad("invalid chunk run"));
                    }
                    blocks[cursor..cursor + run].fill(b);
                    cursor += run;
                }
                if cursor != CHUNK_VOLUME {
                    return Err(bad("incomplete chunk"));
                }
                Self::Chunk { pos, data: Arc::new(ChunkData::from_dense(blocks)) }
            }
            9 => {
                let pos = IVec3::new(r.i32()?, r.i32()?, r.i32()?);
                if pos.x.abs_diff(0) > 937_500 || pos.z.abs_diff(0) > 937_500 || !(-2..10).contains(&pos.y) {
                    return Err(bad("invalid chunk position"));
                }
                if r.0.len() % 4 != 0 || r.0.len() / 4 > MAX_EDITS {
                    return Err(bad("invalid edits"));
                }
                let mut cells = Vec::with_capacity(r.0.len() / 4);
                while !r.0.is_empty() {
                    let i = r.u16()?;
                    let b = Block(r.u16()?);
                    if i as usize >= CHUNK_VOLUME || b.0 as usize >= crate::world::block::STATE_CAPACITY {
                        return Err(bad("invalid edit"));
                    }
                    cells.push((i, b));
                }
                Self::Edits { pos, cells }
            }
            8 => {
                let slot = r.u16()?;
                let right = r.u8()?;
                let shift = r.u8()?;
                if right > 1 || shift > 1 {
                    return Err(bad("invalid click"));
                }
                let revision = r.u32()?;
                let grid_size = r.u8()?;
                if !matches!(grid_size, 0 | 2 | 3) {
                    return Err(bad("invalid crafting grid size"));
                }
                let selected = match r.u8()? {
                    0 => None,
                    i if usize::from(i) <= crate::content::bundle::SHOWN_MAX => Some(i - 1),
                    _ => return Err(bad("invalid bundle selection")),
                };
                Self::Click { slot, right: right != 0, shift: shift != 0, revision, grid_size, selected }
            }
            10 => {
                let flags = r.u8()?;
                if flags > 3 {
                    return Err(bad("invalid book flags"));
                }
                let title = if flags & 2 != 0 { Some(r.utf16(WRITTEN_TITLE_MAX_LENGTH)?) } else { None };
                let count = r.u8()? as usize;
                if count > WRITABLE_MAX_PAGES {
                    return Err(bad("too many book pages"));
                }
                let pages = (0..count).map(|_| r.utf16(WRITABLE_PAGE_LENGTH)).collect::<io::Result<_>>()?;
                Self::Book { pages, title, offhand: flags & 1 != 0 }
            }
            11 => {
                let last = r.u8()?;
                if last > 1 || r.0.is_empty() || r.0.len() > INVENTORY_PART_BYTES {
                    return Err(bad("invalid inventory part"));
                }
                let bytes = std::mem::take(&mut r.0).to_vec();
                Self::InventoryPart { last: last == 1, bytes }
            }
            12 => {
                let id = r.u32()?;
                let scale = r.u8()?;
                let dimension = match r.u8()? {
                    i @ 0..=2 => Dimension::BUILTINS[usize::from(i)].name().to_owned(),
                    3 => {
                        let id = r.text(crate::world::custom_dimension::MAX_ID)?;
                        if !crate::world::custom_dimension::valid_key(&id) {
                            return Err(bad("invalid map dimension"));
                        }
                        id
                    }
                    _ => return Err(bad("invalid map dimension")),
                };
                let center = (r.i32()?, r.i32()?);
                let flags = r.u8()?;
                let count = r.u16()? as usize;
                if scale > 4 || flags > 7 || count > MAX_MAP_DECORATIONS {
                    return Err(bad("invalid map"));
                }
                let mut decorations = Vec::with_capacity(count);
                for _ in 0..count {
                    let kind = r.text(32)?;
                    let (x, z) = (f64::from_le_bytes(r.take()?), f64::from_le_bytes(r.take()?));
                    let rotation = r.f32()?;
                    let name = r.text(crate::inventory::STACK_NAME_MAX)?;
                    if !x.is_finite() || !z.is_finite() || !rotation.is_finite() {
                        return Err(bad("invalid map marker"));
                    }
                    decorations.push((kind, x, z, rotation, name));
                }
                let patch = match r.u8()? {
                    0 => None,
                    1 => {
                        let (x, z, w, h) = (r.u8()?, r.u8()?, r.u8()?, r.u8()?);
                        let n = usize::from(w) * usize::from(h);
                        if usize::from(x) + usize::from(w) > 128
                            || usize::from(z) + usize::from(h) > 128
                            || r.0.len() < n
                        {
                            return Err(bad("invalid map patch"));
                        }
                        let (colors, rest) = r.0.split_at(n);
                        r.0 = rest;
                        Some((x, z, w, h, colors.to_vec()))
                    }
                    _ => return Err(bad("invalid map patch")),
                };
                Self::Map(Box::new(MapPacket {
                    id,
                    scale,
                    dimension,
                    center,
                    tracking: flags & 1 != 0,
                    unlimited: flags & 2 != 0,
                    locked: flags & 4 != 0,
                    decorations,
                    patch,
                }))
            }
            13 => {
                let player = r.text(24)?;
                if r.0.len() > MAX_SKIN_BYTES {
                    return Err(bad("invalid skin"));
                }
                Self::Skin { player, bytes: std::mem::take(&mut r.0).to_vec() }
            }
            41 => {
                if r.0.is_empty() || r.0.len() > MAX_JIGSAW_EDIT {
                    return Err(bad("invalid jigsaw edit"));
                }
                let json = std::str::from_utf8(std::mem::take(&mut r.0)).map_err(io::Error::other)?.to_owned();
                Self::Jigsaw(json)
            }
            14 => {
                if r.0.len() > MAX_COMMAND_BLOCK_EDIT {
                    return Err(bad("command block edit too long"));
                }
                let json = std::str::from_utf8(std::mem::take(&mut r.0)).map_err(io::Error::other)?.to_owned();
                Self::CommandBlock(json)
            }
            40 => {
                if r.0.is_empty() || r.0.len() > MAX_STRUCTURE_EDIT {
                    return Err(bad("invalid structure block edit length"));
                }
                Self::StructureBlock(
                    std::str::from_utf8(std::mem::take(&mut r.0)).map_err(io::Error::other)?.to_owned(),
                )
            }
            17 => {
                let last = r.u8()?;
                if last > 1 || r.0.is_empty() || r.0.len() > SCOREBOARD_PART_BYTES {
                    return Err(bad("invalid scoreboard part"));
                }
                Self::ScoreboardPart { last: last == 1, bytes: std::mem::take(&mut r.0).to_vec() }
            }
            25 => {
                if r.0.len() > MAX_STYLED_CHAT {
                    return Err(bad("styled chat line too long"));
                }
                let json = std::str::from_utf8(r.0).map_err(io::Error::other)?.to_owned();
                r.0 = &[];
                Self::StyledChat(json)
            }
            18 => {
                let border = crate::world::border::Sync::decode(std::mem::take(&mut r.0))
                    .ok_or_else(|| bad("invalid world border"))?;
                Self::WorldBorder(border)
            }
            19 => {
                let (rate, frozen, steps) = (r.f32()?, r.u8()?, r.i32()?);
                if !rate.is_finite() || rate < 1.0 || frozen > 1 || steps < 0 {
                    return Err(bad("invalid tick state"));
                }
                Self::TickState { rate, frozen: frozen == 1, steps }
            }
            tag @ (15 | 16 | 22 | 42) => {
                let last = r.u8()?;
                if last > 1 || r.0.is_empty() || r.0.len() > PACK_PART_BYTES {
                    return Err(bad("invalid pack data part"));
                }
                let last = last == 1;
                let bytes = std::mem::take(&mut r.0).to_vec();
                match tag {
                    15 => Self::PackRecipes { last, bytes },
                    16 => Self::PackAdvancements { last, bytes },
                    42 => Self::PackSoundSets { last, bytes },
                    _ => Self::PackTags { last, bytes },
                }
            }
            29 => {
                let p = crate::waypoints::Packet::decode(std::mem::take(&mut r.0))
                    .ok_or_else(|| bad("invalid waypoint"))?;
                Self::Waypoint(p)
            }
            30 => {
                let last = r.u8()?;
                if last > 1 || r.0.is_empty() || r.0.len() > PACK_PART_BYTES {
                    return Err(bad("invalid dialog registry part"));
                }
                Self::DialogRegistryPart { last: last == 1, bytes: std::mem::take(&mut r.0).to_vec() }
            }
            31 => {
                if r.0.len() > MAX_DIALOG_JSON {
                    return Err(bad("invalid dialog"));
                }
                let json = std::str::from_utf8(std::mem::take(&mut r.0)).map_err(io::Error::other)?;
                Self::Dialog((!json.is_empty()).then(|| json.to_owned()))
            }
            32 => {
                let id = r.text(256)?;
                if r.0.len() > MAX_CUSTOM_PAYLOAD {
                    return Err(bad("invalid custom click"));
                }
                let payload = std::str::from_utf8(std::mem::take(&mut r.0)).map_err(io::Error::other)?;
                Self::CustomClick { id, payload: (!payload.is_empty()).then(|| payload.to_owned()) }
            }
            50 => Self::StatusRequest,
            51 => {
                if r.0.is_empty() || r.0.len() > MAX_STATUS_JSON {
                    return Err(bad("invalid status"));
                }
                let json = std::str::from_utf8(std::mem::take(&mut r.0)).map_err(io::Error::other)?;
                Self::StatusResponse(json.to_owned())
            }
            LATENCY_TAG => latency::read(&mut r)?,
            52 => Self::Ping(r.u64()?),
            53 => {
                let count = usize::from(r.u16()?);
                if count > MAX_PLAYER_LIST {
                    return Err(bad("invalid player list"));
                }
                let mut players = Vec::with_capacity(count);
                for _ in 0..count {
                    let name = r.text(24)?;
                    let mode = *crate::rules::GameMode::ALL
                        .get(usize::from(r.u8()?))
                        .ok_or_else(|| bad("invalid game mode"))?;
                    players.push((name, mode));
                }
                Self::PlayerList(players)
            }
            56 => Self::CommandSuggestion { id: r.u32()?, command: r.text(MAX_SUGGESTION_TEXT)? },
            57 => {
                let id = r.u32()?;
                let start = r.u16()?;
                let count = usize::from(r.u16()?);
                if count > MAX_SUGGESTIONS
                    || usize::from(start) > MAX_COMMAND_BYTES
                    || r.0.len() > MAX_SUGGESTION_TEXT + 2 * count
                {
                    return Err(bad("invalid suggestions"));
                }
                let mut words = Vec::with_capacity(count);
                for _ in 0..count {
                    let word = r.text(MAX_COMMAND_BYTES)?;
                    if !valid_suggestion(usize::from(start), &word) {
                        return Err(bad("invalid suggestion"));
                    }
                    words.push(word);
                }
                Self::CommandSuggestions { id, start, words }
            }
            60 => {
                let serial = r.u32()?;
                let mut lines: [String; 4] = Default::default();
                for line in &mut lines {
                    *line = r.utf16(MAX_LINE_CHARS)?;
                }
                Self::SignUpdate { serial, lines }
            }
            61 => {
                let pos = IVec3::new(r.i32()?, r.i32()?, r.i32()?);
                let open = match r.u8()? {
                    0 => false,
                    1 => true,
                    _ => return Err(bad("invalid lectern flag")),
                };
                let (page, count) = (r.u32()?, r.u32()?);
                let text = r.utf16(PAGE_UNITS)?;
                check_lectern(open, page, count, &text)?;
                Self::LecternPage { pos, open, page, count, text }
            }
            62 => Self::HostMods(mods::ModList::read(&mut r)?),
            63 => Self::GuestMods(mods::ModList::read(&mut r)?),
            43 => {
                if r.u8()? != dimensions::VERSION {
                    return Err(bad("unknown dimension definitions version"));
                }
                Self::Dimensions(r.text(custom_dimension::MAX_TEXT)?)
            }
            64 => mods::read_message(&mut r)?,
            _ => return Err(bad("unknown packet")),
        };
        if !r.0.is_empty() {
            return Err(bad("trailing packet bytes"));
        }
        Ok(packet)
    }
}
struct Reader<'a>(&'a [u8]);
impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        if self.0.len() < N {
            return Err(bad("truncated packet"));
        }
        let (a, b) = self.0.split_at(N);
        self.0 = b;
        Ok(a.try_into().unwrap())
    }
    fn u8(&mut self) -> io::Result<u8> {
        Ok(self.take::<1>()?[0])
    }
    fn u16(&mut self) -> io::Result<u16> {
        Ok(u16::from_le_bytes(self.take()?))
    }
    fn u32(&mut self) -> io::Result<u32> {
        Ok(u32::from_le_bytes(self.take()?))
    }
    fn i32(&mut self) -> io::Result<i32> {
        Ok(i32::from_le_bytes(self.take()?))
    }
    fn u64(&mut self) -> io::Result<u64> {
        Ok(u64::from_le_bytes(self.take()?))
    }
    fn f32(&mut self) -> io::Result<f32> {
        Ok(f32::from_le_bytes(self.take()?))
    }
    fn text(&mut self, max: usize) -> io::Result<String> {
        let n = self.u16()? as usize;
        if n > max || self.0.len() < n {
            return Err(bad("invalid text length"));
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(std::str::from_utf8(a).map_err(io::Error::other)?.to_owned())
    }
    fn utf16(&mut self, max: usize) -> io::Result<String> {
        let n = self.u16()? as usize;
        if n > max || self.0.len() < n * 2 {
            return Err(bad("invalid text length"));
        }
        let (a, b) = self.0.split_at(n * 2);
        self.0 = b;
        let units: Vec<u16> = a.as_chunks::<2>().0.iter().map(|&u| u16::from_le_bytes(u)).collect();
        String::from_utf16(&units).map_err(|_| bad("invalid UTF-16 text"))
    }
}

pub struct Connection {
    stream: TcpStream,
    read: Vec<u8>,
    write: VecDeque<Vec<u8>>,
    offset: usize,
    queued: usize,
    last_read: Instant,
    pub sent_bytes: u64,
    pub received_bytes: u64,
    /// Set by [`Connection::close`]: the socket now belongs to the
    /// lingering close, so this side does no more I/O on it.
    closed: bool,
    /// v1.13 Track 11: on a guest, its part of the exchange of mods.
    joining: Option<mods::Joining>,
}
impl Connection {
    pub fn new(stream: TcpStream) -> io::Result<Self> {
        stream.set_nonblocking(true)?;
        stream.set_nodelay(true)?;
        Ok(Self {
            stream,
            read: Vec::new(),
            write: VecDeque::new(),
            offset: 0,
            queued: 0,
            last_read: Instant::now(),
            sent_bytes: 0,
            received_bytes: 0,
            closed: false,
            joining: None,
        })
    }
    /// Joins a host as `profile`, with the mods this process registered.
    pub fn connect(address: SocketAddr, profile: &str) -> io::Result<Self> {
        Self::connect_with(address, profile, mods::ModList::registered())
    }
    /// v1.13 Track 11: joins a host as `profile`, with these mods.
    pub fn connect_with(address: SocketAddr, profile: &str, mods: mods::ModList) -> io::Result<Self> {
        if !crate::control::valid_name(profile) {
            return Err(bad("profile must contain 1..24 letters, digits or underscores"));
        }
        let stream = TcpStream::connect_timeout(&address, Duration::from_secs(3))?;
        let mut c = Self::new(stream)?;
        c.joining = Some(mods::Joining::new(mods));
        c.send(Packet::Hello { protocol: PROTOCOL, version: GAME_VERSION.into(), profile: profile.into() })?;
        c.flush()?;
        Ok(c)
    }
    pub fn queued_bytes(&self) -> usize {
        self.queued
    }
    /// v1.11 Track 1: the other end's address, for a dedicated server's
    /// login line.
    pub fn peer_address(&self) -> Option<SocketAddr> {
        self.stream.peer_addr().ok()
    }

    /// v1.11 Track 2: the other end's IP address, for a dedicated server's
    /// IP bans (`Connection.getRemoteAddress`).
    pub fn peer_ip(&self) -> Option<std::net::IpAddr> {
        self.stream.peer_addr().ok().map(|a| a.ip())
    }
    pub fn send(&mut self, packet: Packet) -> io::Result<()> {
        if self.closed {
            return Err(closed());
        }
        let frame = packet.encode()?;
        if self.queued + frame.len() > MAX_QUEUE {
            return Err(bad("client is too slow"));
        }
        self.queued += frame.len();
        // v1.13 Track 11: a host reads nothing else before a guest's mods.
        match &mut self.joining {
            Some(joining) if joining.holds(&packet) => joining.held.push(frame),
            _ => self.write.push_back(frame),
        }
        Ok(())
    }
    pub fn flush(&mut self) -> io::Result<()> {
        if self.closed {
            return Err(closed());
        }
        let mut budget = MAX_FRAME;
        while budget > 0 {
            let Some(frame) = self.write.front() else {
                break;
            };
            match self.stream.write(&frame[self.offset..frame.len().min(self.offset + budget)]) {
                Ok(0) => return Err(io::Error::new(io::ErrorKind::BrokenPipe, "Connection lost")),
                Ok(n) => {
                    self.offset += n;
                    self.queued -= n;
                    budget -= n;
                    self.sent_bytes += n as u64;
                    if self.offset == frame.len() {
                        self.write.pop_front();
                        self.offset = 0;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
    /// Reads raw packets on accepted connections. For guests, checks and
    /// consumes the login lists. Install [the host's registry](Self::host_dimensions)
    /// on the game thread when handling the first Welcome.
    pub fn poll(&mut self) -> io::Result<Vec<Packet>> {
        // v1.11 Track 2: a server that kicks a guest closes the socket right
        // after the reason, so a write can fail while the reason still
        // waits to be read: it is delivered first.
        if self.closed {
            return Err(closed());
        }
        let packets = match self.flush() {
            Ok(()) => self.read_packets()?,
            Err(e) => match self.read_packets() {
                Ok(packets) if !packets.is_empty() => packets,
                _ => return Err(e),
            },
        };
        // A login violation consumes the offending frame. Reject it for
        // good, even if another poll follows before the game has left.
        self.join(packets).inspect_err(|_| self.close("Invalid server packet"))
    }

    fn read_packets(&mut self) -> io::Result<Vec<Packet>> {
        let mut packets = Vec::new();
        let mut buf = [0; 8192];
        let mut budget = MAX_FRAME;
        // Parse incrementally, retaining incomplete frames across WouldBlock.
        loop {
            while self.read.len() >= 4 {
                let n = u32::from_le_bytes(self.read[..4].try_into().unwrap()) as usize;
                if n == 0 || n > MAX_FRAME {
                    return Err(bad("frame length outside bounds"));
                }
                if self.read.len() < n + 4 {
                    break;
                }
                packets.push(Packet::decode(&self.read[4..n + 4])?);
                self.read.drain(..n + 4);
                if packets.len() >= 64 {
                    return Ok(packets);
                }
            }
            if budget == 0 {
                break;
            }
            let take = buf.len().min(budget);
            match self.stream.read(&mut buf[..take]) {
                // Deliver a final disconnect before observing EOF next poll.
                Ok(0) if !packets.is_empty() => return Ok(packets),
                Ok(0) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "Connection lost")),
                Ok(n) => {
                    self.read.extend_from_slice(&buf[..n]);
                    budget -= n;
                    self.received_bytes += n as u64;
                    self.last_read = Instant::now();
                }
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                // A reset after a final disconnect: the disconnect first.
                Err(_) if !packets.is_empty() => return Ok(packets),
                Err(e) => return Err(e),
            }
        }
        if self.last_read.elapsed() > Duration::from_secs(15) {
            return Err(io::Error::new(io::ErrorKind::TimedOut, "Connection timed out"));
        }
        Ok(packets)
    }
    pub fn close(&mut self, reason: &str) {
        if self.closed {
            return;
        }
        let _ = self.send(Packet::Disconnect(reason.into()));
        self.closed = true;
        // Shutdown is the only blocking write. Cap the entire drain at 100 ms,
        // including a final reason after any partially transmitted frame.
        let deadline = Instant::now() + Duration::from_millis(100);
        let _ = self.stream.set_nonblocking(false);
        while let Some(frame) = self.write.front() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let _ = self.stream.set_write_timeout(Some(remaining));
            match self.stream.write(&frame[self.offset..]) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    self.offset += n;
                    self.queued -= n;
                    self.sent_bytes += n as u64;
                    if self.offset == frame.len() {
                        self.write.pop_front();
                        self.offset = 0;
                    }
                }
            }
        }
        // A lingering close. Closing a socket whose receive buffer still
        // holds the other end's frames (a guest's inputs keep coming until
        // it reads the reason) sends a reset, not a FIN, and the reset
        // discards the reason before the other end reads it: Windows
        // reports "connection aborted", Linux "broken pipe". So only the
        // sending half shuts here, and a short-lived thread reads and
        // discards the rest until the other end closes, or for two
        // seconds, before the socket goes. At most `MAX_LINGERING` close
        // at once (a flood of refused connections can't pile up threads);
        // past that the socket shuts at once, as before.
        let _ = self.stream.shutdown(std::net::Shutdown::Write);
        let room =
            LINGERING.try_update(Ordering::AcqRel, Ordering::Acquire, |n| (n < MAX_LINGERING).then_some(n + 1)).is_ok();
        let spawned = room
            && self.stream.try_clone().ok().is_some_and(|stream| {
                std::thread::Builder::new()
                    .name("lan-close".into())
                    .stack_size(64 * 1024)
                    .spawn(move || {
                        linger(stream);
                        LINGERING.fetch_sub(1, Ordering::AcqRel);
                    })
                    .is_ok()
            });
        if room && !spawned {
            LINGERING.fetch_sub(1, Ordering::AcqRel);
        }
        if !spawned {
            let _ = self.stream.shutdown(std::net::Shutdown::Both);
        }
    }
}

/// How many [`Connection::close`]s may linger at once, and how many do.
const MAX_LINGERING: usize = 64;
static LINGERING: AtomicUsize = AtomicUsize::new(0);

fn closed() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "Connection closed")
}

/// How long a closed connection waits for the other end to close too.
const LINGER: Duration = Duration::from_secs(2);

/// Reads and discards what the other end still sends, until it closes the
/// connection or [`LINGER`] passes, then drops the socket.
fn linger(mut stream: TcpStream) {
    let deadline = Instant::now() + LINGER;
    let _ = stream.set_nonblocking(false);
    let mut buf = [0; 8192];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() || stream.set_read_timeout(Some(remaining)).is_err() {
            break;
        }
        match stream.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
    }
    let _ = stream.shutdown(std::net::Shutdown::Both);
}
pub struct Listener {
    listener: TcpListener,
    pub address: SocketAddr,
    announce: UdpSocket,
    last_announce: Instant,
}
impl Listener {
    pub fn bind(address: SocketAddr) -> io::Result<Self> {
        let listener = TcpListener::bind(address)?;
        listener.set_nonblocking(true)?;
        let address = listener.local_addr()?;
        let announce = UdpSocket::bind("0.0.0.0:0")?;
        announce.set_nonblocking(true)?;
        Ok(Self { listener, address, announce, last_announce: Instant::now() - Duration::from_secs(2) })
    }
    pub fn accept(&self) -> io::Result<Option<Connection>> {
        match self.listener.accept() {
            Ok((s, _)) => Connection::new(s).map(Some),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => Ok(None),
            Err(e) => Err(e),
        }
    }
    /// Multicasts the world's name, port, player count (host included) and
    /// game version, and with mods their number and what they need of a
    /// guest ([`mods::Listed`]).
    pub fn announce(&mut self, name: &str, players: usize, mods: &mods::ModList) {
        if self.last_announce.elapsed() < Duration::from_millis(1500) {
            return;
        }
        self.last_announce = Instant::now();
        let mods = mods::Listed::of(mods, false).map(|m| m.to_tag()).unwrap_or_default();
        let text = format!(
            "[VX1][MOTD]{}[/MOTD][AD]{}[/AD][P]{}/{}[/P][V]{}[/V]{mods}",
            name.chars().filter(|c| !c.is_control() && *c != '[' && *c != ']').take(64).collect::<String>(),
            self.address.port(),
            players.min(MAX_PLAYERS),
            MAX_PLAYERS,
            GAME_VERSION,
        );
        let _ = self.announce.send_to(text.as_bytes(), (std::net::Ipv4Addr::new(224, 0, 2, 60), DISCOVERY_PORT));
    }
}
/// The host plus eight joined clients.
pub const MAX_PLAYERS: usize = 9;

#[derive(Clone)]
pub struct Advertisement {
    pub address: SocketAddr,
    pub name: String,
    /// Players in the world (host included), when the host reports it.
    pub players: Option<(usize, usize)>,
    /// The host's game version; joining needs an exact match.
    pub version: Option<String>,
    /// v1.13 Track 11: how many mods it has and who can join, when it has any.
    pub mods: Option<mods::Listed>,
    pub seen: Instant,
}

/// Parses `[VX1][MOTD]name[/MOTD][AD]port[/AD]` plus optional
/// `[P]n/max[/P][V]version[/V][M]mods[/M]`.
/// A parsed announcement: world name, port, players/max, game version and mods.
pub type Announcement = (String, u16, Option<(usize, usize)>, Option<String>, Option<mods::Listed>);

pub fn parse_advertisement(text: &str) -> Option<Announcement> {
    let (name, rest) = text.strip_prefix("[VX1][MOTD]")?.split_once("[/MOTD][AD]")?;
    let (port, rest) = rest.split_once("[/AD]")?;
    let port = port.parse::<u16>().ok().filter(|p| *p != 0)?;
    let tag = |open: &str, close: &str| rest.split_once(open).and_then(|(_, r)| r.split_once(close)).map(|(v, _)| v);
    let players = tag("[P]", "[/P]").and_then(|p| {
        let (n, max) = p.split_once('/')?;
        Some((n.parse().ok()?, max.parse().ok()?))
    });
    let version = tag("[V]", "[/V]").map(|v| v.chars().filter(|c| !c.is_control()).take(32).collect());
    let mods = tag("[M]", "[/M]").and_then(mods::Listed::from_tag);
    Some((name.chars().filter(|c| !c.is_control()).take(64).collect(), port, players, version, mods))
}
pub struct Discovery {
    socket: UdpSocket,
    pub servers: Vec<Advertisement>,
}
impl Discovery {
    pub fn new() -> io::Result<Self> {
        let socket = UdpSocket::bind((std::net::Ipv4Addr::UNSPECIFIED, DISCOVERY_PORT))?;
        socket.join_multicast_v4(&std::net::Ipv4Addr::new(224, 0, 2, 60), &std::net::Ipv4Addr::UNSPECIFIED)?;
        socket.set_nonblocking(true)?;
        Ok(Self { socket, servers: Vec::new() })
    }
    pub fn poll(&mut self) {
        let mut buf = [0; 512];
        for _ in 0..32 {
            let Ok((n, from)) = self.socket.recv_from(&mut buf) else {
                break;
            };
            let Ok(text) = std::str::from_utf8(&buf[..n]) else {
                continue;
            };
            let Some((name, port, players, version, mods)) = parse_advertisement(text) else {
                continue;
            };
            let address = SocketAddr::new(from.ip(), port);
            let ad = Advertisement { address, name, players, version, mods, seen: Instant::now() };
            // Keep each server's place in the list, so a focused row stays on it.
            if let Some(known) = self.servers.iter_mut().find(|s| s.address == address) {
                *known = ad;
            } else if self.servers.len() < 32 {
                self.servers.push(ad);
            }
        }
        self.servers.retain(|s| s.seen.elapsed() < Duration::from_secs(5));
    }
}

pub fn handshake(packet: &Packet) -> Result<&str, String> {
    let Packet::Hello { protocol, version, profile } = packet else {
        return Err("Expected LAN handshake".into());
    };
    if *protocol != PROTOCOL || version != GAME_VERSION {
        return Err(format!(
            "Version mismatch: host {GAME_VERSION} / protocol {PROTOCOL}, client {version} / protocol {protocol}"
        ));
    }
    if !crate::control::valid_name(profile) {
        return Err("Invalid player profile".into());
    }
    Ok(profile)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn binary_codec_preserves_extended_states_and_input() {
        let mut data = ChunkData::Uniform(Block::AIR);
        data.set(1, 2, 3, Block(1000));
        let packet = Packet::Chunk { pos: IVec3::new(-1, 4, 2), data: Arc::new(data) };
        let encoded = packet.encode().unwrap();
        assert!(encoded.len() < 100, "uniform regions should compress well");
        let Packet::Chunk { pos, data } = Packet::decode(&encoded[4..]).unwrap() else { panic!("wrong packet") };
        assert_eq!(pos, IVec3::new(-1, 4, 2));
        assert_eq!(data.get(1, 2, 3), Block(1000));
        let input = Input { sequence: 42, yaw: 1.5, pitch: -0.5, forward: 1.0, right: -1.0, buttons: 63, selected: 8 };
        let encoded = Packet::Input(input).encode().unwrap();
        let Packet::Input(decoded) = Packet::decode(&encoded[4..]).unwrap() else { panic!("wrong packet") };
        assert_eq!(
            (
                decoded.sequence,
                decoded.yaw,
                decoded.pitch,
                decoded.forward,
                decoded.right,
                decoded.buttons,
                decoded.selected
            ),
            (42, 1.5, -0.5, 1.0, -1.0, 63, 8)
        );
    }
    #[test]
    fn malformed_packets_and_oversized_text_are_rejected() {
        for input in [
            Input { yaw: f32::NAN, ..Default::default() },
            Input { forward: 1.1, ..Default::default() },
            Input { selected: 9, ..Default::default() },
            Input { buttons: 128, ..Default::default() },
        ] {
            assert!(Packet::decode(&Packet::Input(input).encode().unwrap()[4..]).is_err());
        }
        assert!(Packet::Chat("x".repeat(1025)).encode().is_err());
        assert!(
            Packet::Click { slot: 100, right: false, shift: false, revision: 0, grid_size: 1, selected: None }
                .encode()
                .is_err()
        );
        let click = Packet::Click { slot: 3, right: true, shift: false, revision: 9, grid_size: 2, selected: Some(11) };
        let encoded = click.encode().unwrap();
        assert!(matches!(Packet::decode(&encoded[4..]), Ok(Packet::Click { selected: Some(11), .. })));
        let mut too_far = encoded[4..].to_vec();
        *too_far.last_mut().unwrap() = 13;
        assert!(Packet::decode(&too_far).is_err(), "a bundle shows at most twelve stacks");
        assert!(Packet::decode(&[8, 0, 0, 2, 0]).is_err());
        assert!(Packet::decode(&[9]).is_err());
        let mut chunk = vec![6];
        chunk.extend_from_slice(&[0; 12]);
        chunk.extend_from_slice(&[0, 0, 0, 0]);
        assert!(Packet::decode(&chunk).is_err(), "zero runs cannot allocate or loop forever");
        chunk.truncate(13);
        chunk.extend_from_slice(&32768u16.to_le_bytes());
        chunk.extend_from_slice(&(crate::world::block::STATE_CAPACITY as u16).to_le_bytes());
        assert!(Packet::decode(&chunk).is_err(), "out-of-registry states must be rejected");
        chunk.truncate(13);
        chunk.extend_from_slice(&1u16.to_le_bytes());
        chunk.extend_from_slice(&0u16.to_le_bytes());
        assert!(Packet::decode(&chunk).is_err(), "partial chunks must not render");
    }
    /// Issue #97: the largest book the editor makes fits one frame, and
    /// anything over Java's limits is refused both ways.
    #[test]
    fn books_round_trip_within_their_limits() {
        let full = vec!["語".repeat(WRITABLE_PAGE_LENGTH); WRITABLE_MAX_PAGES];
        let title = Some("𝄞".repeat(WRITTEN_TITLE_MAX_LENGTH / 2));
        for (title, offhand) in [(None, false), (title, true)] {
            let book = Packet::Book { pages: full.clone(), title: title.clone(), offhand };
            let encoded = book.encode().unwrap();
            assert!(encoded.len() - 4 <= MAX_FRAME);
            let Packet::Book { pages, title: t, offhand: o } = Packet::decode(&encoded[4..]).unwrap() else {
                panic!("wrong packet")
            };
            assert_eq!((pages, t, o), (full.clone(), title, offhand));
        }
        let page = |n| "a".repeat(n);
        for (pages, title) in [
            (vec![page(1); WRITABLE_MAX_PAGES + 1], None),
            (vec![page(WRITABLE_PAGE_LENGTH + 1)], None),
            (vec![page(1)], Some(page(WRITTEN_TITLE_MAX_LENGTH + 1))),
        ] {
            assert!(Packet::Book { pages, title, offhand: false }.encode().is_err());
        }
        // Bad flags, a page over the limit, an unpaired surrogate, too many pages.
        assert!(Packet::decode(&[10, 4, 0]).is_err());
        let mut long = vec![10, 0, 1];
        long.extend_from_slice(&(WRITABLE_PAGE_LENGTH as u16 + 1).to_le_bytes());
        long.resize(long.len() + 2 * (WRITABLE_PAGE_LENGTH + 1), b'a');
        assert!(Packet::decode(&long).is_err());
        assert!(Packet::decode(&[10, 0, 1, 1, 0, 0x00, 0xd8]).is_err());
        assert!(Packet::decode(&[10, 0, WRITABLE_MAX_PAGES as u8 + 1]).is_err());
    }
    /// v1.5 Track 6 (DEF-04): a skin travels as the player's name and the
    /// encoded skin, at most `MAX_SKIN_BYTES`; longer bytes or a longer
    /// name are refused both ways. Bytes that aren't a skin still decode
    /// (the receiver draws the default skin for them).
    #[test]
    fn skins_round_trip_within_their_limits() {
        use crate::entity::player_skin::{ArmModel, PlayerSkin, SkinImage, test_pattern};
        let image = SkinImage::from_rgba(64, 64, &test_pattern(false)).unwrap();
        let skin = PlayerSkin { image: Some(image), model: ArmModel::Slim };
        let packet = Packet::Skin { player: "Player_2".into(), bytes: skin.encode() };
        let encoded = packet.encode().unwrap();
        assert!(encoded.len() - 4 <= MAX_FRAME);
        let Packet::Skin { player, bytes } = Packet::decode(&encoded[4..]).unwrap() else { panic!("wrong packet") };
        assert_eq!(player, "Player_2");
        assert_eq!(PlayerSkin::decode(&bytes).unwrap(), skin);
        let own = Packet::Skin { player: String::new(), bytes: PlayerSkin::default().encode() }.encode().unwrap();
        assert!(
            matches!(Packet::decode(&own[4..]), Ok(Packet::Skin { player, bytes }) if player.is_empty() && bytes == [0, 0])
        );
        assert!(Packet::Skin { player: String::new(), bytes: vec![0; MAX_SKIN_BYTES + 1] }.encode().is_err());
        assert!(Packet::Skin { player: "x".repeat(25), bytes: vec![] }.encode().is_err());
        // v1.5: a full-length command block edit fits its own packet.
        let json = format!("{{\"command\":\"{}\"}}", "é".repeat(crate::world::command_block::MAX_COMMAND));
        let encoded = Packet::CommandBlock(json.clone()).encode().unwrap();
        assert!(matches!(Packet::decode(&encoded[4..]), Ok(Packet::CommandBlock(j)) if j == json));
        assert!(Packet::CommandBlock("x".repeat(MAX_COMMAND_BLOCK_EDIT + 1)).encode().is_err());
        let mut long = vec![13, 0, 0];
        long.resize(3 + MAX_SKIN_BYTES + 1, 0);
        assert!(Packet::decode(&long).is_err());
        long.truncate(3 + MAX_SKIN_BYTES);
        let Packet::Skin { bytes, .. } = Packet::decode(&long).unwrap() else { panic!("wrong packet") };
        assert!(PlayerSkin::decode(&bytes).is_err(), "not a skin: the default is drawn");
    }
    #[test]
    fn jigsaw_packet_round_trips_only_bounded_utf8() {
        let json = r#"{"serial":123,"generate":[3,true]}"#;
        let encoded = Packet::Jigsaw(json.to_owned()).encode().unwrap();
        assert_eq!(encoded[4], 41);
        assert!(matches!(Packet::decode(&encoded[4..]), Ok(Packet::Jigsaw(j)) if j == json));
        assert!(Packet::Jigsaw("a".repeat(MAX_JIGSAW_EDIT + 1)).encode().is_err());
        assert!(Packet::decode(&[41]).is_err());
        assert!(Packet::decode(&[41, 255]).is_err());
        let mut over = vec![41];
        over.resize(MAX_JIGSAW_EDIT + 2, b'x');
        assert!(Packet::decode(&over).is_err());
    }
    #[test]
    fn fragmented_frames_and_invalid_length() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (accepted, _) = listener.accept().unwrap();
        let mut connection = Connection::new(accepted).unwrap();
        let frame = Packet::Chat("fragmented".into()).encode().unwrap();
        for byte in &frame[..frame.len() - 1] {
            stream.write_all(&[*byte]).unwrap();
            assert!(connection.poll().unwrap().is_empty());
        }
        stream.write_all(&frame[frame.len() - 1..]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if !connection.poll().unwrap().is_empty() {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
        stream.write_all(&((MAX_FRAME + 1) as u32).to_le_bytes()).unwrap();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if connection.poll().is_err() {
                break;
            }
            assert!(Instant::now() < deadline);
            std::thread::yield_now();
        }
    }
    /// v1.11: a close with the other end's frames unread still delivers its
    /// reason (no reset discards it), and the closed side does no more I/O
    /// on the lingering socket.
    #[test]
    fn a_close_delivers_its_reason_past_unread_input_and_does_no_more_io() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut guest = Connection::new(TcpStream::connect(listener.local_addr().unwrap()).unwrap()).unwrap();
        let (accepted, _) = listener.accept().unwrap();
        let mut host = Connection::new(accepted).unwrap();
        for _ in 0..8 {
            guest.send(Packet::Chat("still here".into())).unwrap();
        }
        guest.flush().unwrap();
        std::thread::sleep(Duration::from_millis(50));
        host.close("Kicked");
        let started = Instant::now();
        // `NotConnected` is the connection's own answer: it never asked the
        // socket, of which only the sending half is shut.
        let refused = |r: io::Result<()>| r.unwrap_err().kind() == io::ErrorKind::NotConnected;
        assert!(refused(host.poll().map(drop)), "a closed connection is closed");
        assert!(refused(host.send(Packet::Chat("late".into()))));
        assert!(refused(host.flush()));
        host.close("twice");
        assert!(started.elapsed() < LINGER / 2, "no wait on the lingering socket");
        // The host's own handle goes, as a closed peer's does: without the
        // lingering close the unread frames would make that a reset.
        // Windows then discards the reason the guest hasn't read (CI's
        // "connection aborted"); Linux still lets the guest read it, so
        // only the Windows job catches a regression here.
        drop(host);
        std::thread::sleep(Duration::from_millis(50));
        // The guest sends on, as a client does until it reads the reason.
        let deadline = Instant::now() + Duration::from_secs(20);
        let reason = loop {
            let _ = guest.send(Packet::Chat("again".into()));
            let packets = guest.poll().unwrap_or_else(|e| panic!("the reason was lost: {e}"));
            if let Some(reason) = packets.into_iter().find_map(|p| match p {
                Packet::Disconnect(reason) => Some(reason),
                _ => None,
            }) {
                break reason;
            }
            assert!(Instant::now() < deadline, "no reason arrived");
            std::thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(reason, "Kicked");
    }
    #[test]
    fn output_backpressure_is_bounded() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let stream = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let _ = listener.accept().unwrap();
        let mut connection = Connection::new(stream).unwrap();
        let mut count = 0;
        while connection.send(Packet::State(serde_json::json!({"data":"x".repeat(200_000)}))).is_ok() {
            count += 1;
        }
        assert!(count > 0 && count <= 11);
        assert!(connection.queued_bytes() <= MAX_QUEUE);
    }
    #[test]
    fn edits_round_trip_and_reject_bad_cells() {
        let packet = Packet::Edits { pos: IVec3::new(3, 4, -5), cells: vec![(0, Block::STONE), (32767, Block::DIRT)] };
        let frame = packet.encode().unwrap();
        let Packet::Edits { pos, cells } = Packet::decode(&frame[4..]).unwrap() else { panic!() };
        assert_eq!((pos, cells), (IVec3::new(3, 4, -5), vec![(0, Block::STONE), (32767, Block::DIRT)]));
        let mut bad = frame[4..].to_vec();
        bad.extend_from_slice(&[0xff, 0xff, 1, 0]); // index 65535
        assert!(Packet::decode(&bad).is_err());
        let many = Packet::Edits { pos: IVec3::ZERO, cells: vec![(0, Block::AIR); MAX_EDITS + 1] };
        assert!(many.encode().is_err());
    }
    #[test]
    fn advertisements_carry_player_count_and_version_and_accept_the_old_form() {
        let (name, port, players, version, mods) =
            parse_advertisement("[VX1][MOTD]My World[/MOTD][AD]25565[/AD][P]3/9[/P][V]0.7.0[/V]").unwrap();
        assert_eq!(
            (name.as_str(), port, players, version.as_deref()),
            ("My World", 25565, Some((3, 9)), Some("0.7.0"))
        );
        assert_eq!(mods, None);
        let (_, port, players, version, _) = parse_advertisement("[VX1][MOTD]Old[/MOTD][AD]4000[/AD]").unwrap();
        assert_eq!((port, players, version), (4000, None, None));
        assert!(parse_advertisement("[VX1][MOTD]Bad[/MOTD][AD]0[/AD]").is_none());
        assert!(parse_advertisement("hello").is_none());
    }
    #[test]
    fn handshake_checks_game_and_protocol_versions_and_identity() {
        let hello = |protocol, version: &str, profile: &str| Packet::Hello {
            protocol,
            version: version.into(),
            profile: profile.into(),
        };
        assert!(handshake(&hello(PROTOCOL, GAME_VERSION, "Player_1")).is_ok());
        assert!(handshake(&hello(PROTOCOL, "old", "Player_1")).unwrap_err().contains("Version mismatch"));
        assert!(handshake(&hello(PROTOCOL - 1, GAME_VERSION, "Player_1")).is_err());
        assert!(handshake(&hello(PROTOCOL + 1, GAME_VERSION, "Player_1")).is_err());
        assert!(handshake(&hello(PROTOCOL, GAME_VERSION, "../../save")).is_err());
    }

    /// v1.8 Track 5: a styled chat line (tag 25) reaches a guest with its
    /// styles; a plain one stays a `Chat`, and past the limit it won't encode.
    #[test]
    fn styled_chat_round_trips_within_its_limit() {
        use crate::text::{GOLD, Style, Text};
        let line = Text::styled("gold", Style::color(GOLD).with_bold(true));
        let packet = chat_packet(&line);
        let Packet::StyledChat(json) = &packet else { panic!("not styled") };
        let frame = packet.encode().unwrap();
        assert_eq!(frame[4], 25);
        assert!(matches!(Packet::decode(&frame[4..]).unwrap(), Packet::StyledChat(back) if back == *json));
        assert_eq!(crate::text::decode(json), line);
        assert!(matches!(chat_packet(&Text::from("plain")), Packet::Chat(s) if s == "plain"));
        assert!(Packet::StyledChat("x".repeat(MAX_STYLED_CHAT + 1)).encode().is_err());
    }

    /// v1.7 Track 5: the world border (tag 18) and the tick rate (tag 19)
    /// reach guests as they were sent, and bad values are refused.
    #[test]
    fn border_and_tick_state_round_trip() {
        let mut border = crate::world::border::WorldBorder::default();
        border.set_center(12.5, -3.5);
        border.lerp_size(300.0, 100.0, 40);
        let sync = border.sync();
        let encoded = Packet::WorldBorder(sync).encode().unwrap();
        assert_eq!(encoded[4], 18);
        assert!(matches!(Packet::decode(&encoded[4..]), Ok(Packet::WorldBorder(s)) if s == sync));
        assert!(Packet::decode(&encoded[4..encoded.len() - 1]).is_err());
        let tick = Packet::TickState { rate: 50.0, frozen: true, steps: 7 };
        let encoded = tick.encode().unwrap();
        assert_eq!(encoded[4], 19);
        assert!(matches!(Packet::decode(&encoded[4..]), Ok(Packet::TickState { rate: 50.0, frozen: true, steps: 7 })));
        assert!(Packet::TickState { rate: 0.5, frozen: false, steps: 0 }.encode().is_err());
        assert!(Packet::TickState { rate: 20.0, frozen: false, steps: -1 }.encode().is_err());
        let mut odd = encoded[4..].to_vec();
        odd[5] = 2;
        assert!(Packet::decode(&odd).is_err(), "frozen is a boolean");
        let mut slow = encoded[4..].to_vec();
        slow[1..5].copy_from_slice(&0.5f32.to_le_bytes());
        assert!(Packet::decode(&slow).is_err(), "at least one tick a second");
    }

    /// v1.8 Track 2: the host's behaviour tags travel in tag-22 parts.
    #[test]
    fn pack_tag_parts_round_trip() {
        let part = Packet::PackTags { last: true, bytes: br#"{"block":{"mineable/pickaxe":["dirt"]}}"#.to_vec() };
        let encoded = part.encode().unwrap();
        assert_eq!(encoded[4], 22);
        assert!(matches!(
            Packet::decode(&encoded[4..]),
            Ok(Packet::PackTags { last: true, bytes }) if bytes == br#"{"block":{"mineable/pickaxe":["dirt"]}}"#
        ));
        assert!(Packet::PackTags { last: false, bytes: Vec::new() }.encode().is_err(), "a part holds something");
        let mut odd = encoded[4..].to_vec();
        odd[1] = 2;
        assert!(Packet::decode(&odd).is_err(), "last is a boolean");
    }

    #[test]
    fn sign_update_only_carries_a_serial_and_four_bounded_literal_lines() {
        let lines = ["é".repeat(384), "a".repeat(384), "🪧".repeat(192), r#"{"text":"Hi"}"#.into()];
        let packet = Packet::SignUpdate { serial: 734, lines: lines.clone() };
        let encoded = packet.encode().unwrap();
        let bytes = &encoded[4..];
        assert_eq!(bytes[0], 60);
        assert!(bytes.len() > MAX_COMMAND_BYTES);
        assert!(matches!(Packet::decode(bytes), Ok(Packet::SignUpdate { serial: 734, lines: l }) if l == lines));
        let mut long = lines;
        long[2].push('a');
        assert!(Packet::SignUpdate { serial: 734, lines: long }.encode().is_err());
        let mut bad = bytes.to_vec();
        bad[5..7].copy_from_slice(&385u16.to_le_bytes());
        assert!(Packet::decode(&bad).is_err());
        let mut bad = bytes.to_vec();
        bad[7..9].copy_from_slice(&0xd800u16.to_le_bytes());
        assert!(Packet::decode(&bad).is_err());
        assert!(Packet::decode(&bytes[..bytes.len() - 1]).is_err());
        assert!(Packet::decode(&[bytes, &[0]].concat()).is_err());
    }

    /// v1.9 Track 7: the host's changed block sound sets travel in tag-42
    /// parts.
    #[test]
    fn pack_sound_set_parts_round_trip() {
        let json = br#"{"wood":{"volume":1.0,"pitch":1.5}}"#;
        let part = Packet::PackSoundSets { last: true, bytes: json.to_vec() };
        let encoded = part.encode().unwrap();
        assert_eq!(encoded[4], 42);
        assert!(matches!(
            Packet::decode(&encoded[4..]),
            Ok(Packet::PackSoundSets { last: true, bytes }) if bytes == json
        ));
        assert!(Packet::PackSoundSets { last: false, bytes: Vec::new() }.encode().is_err());
    }

    /// v1.8 Track 7: the waypoint (29), dialog registry part (30), dialog
    /// (31) and custom click (32) packets reach the other side as sent,
    /// and malformed ones are refused.
    #[test]
    fn waypoint_and_dialog_packets_round_trip() {
        use crate::waypoints::{Icon, Kind, Op};
        let wp = crate::waypoints::Packet {
            op: Op::Track,
            id: crate::entity::holder::Uuid(0x1234_5678_9abc_def0_1122_3344_5566_7788),
            icon: Icon { style: "minecraft:bowtie".into(), color: Some(0xFF5500) },
            kind: Kind::Position(glam::IVec3::new(-5, 70, 1200)),
        };
        let encoded = Packet::Waypoint(wp.clone()).encode().unwrap();
        assert_eq!(encoded[4], 29);
        assert!(matches!(Packet::decode(&encoded[4..]), Ok(Packet::Waypoint(p)) if p == wp));
        assert!(Packet::decode(&encoded[4..encoded.len() - 1]).is_err());
        let part = Packet::DialogRegistryPart { last: true, bytes: b"{\"files\":{}}".to_vec() };
        let encoded = part.encode().unwrap();
        assert_eq!(encoded[4], 30);
        assert!(
            matches!(Packet::decode(&encoded[4..]), Ok(Packet::DialogRegistryPart { last: true, ref bytes }) if bytes == b"{\"files\":{}}")
        );
        assert!(Packet::DialogRegistryPart { last: false, bytes: Vec::new() }.encode().is_err());
        for shown in [Some("{\"id\":\"minecraft:quick_actions\"}".to_string()), None] {
            let encoded = Packet::Dialog(shown.clone()).encode().unwrap();
            assert_eq!(encoded[4], 31);
            assert!(matches!(Packet::decode(&encoded[4..]), Ok(Packet::Dialog(s)) if s == shown));
        }
        let click = Packet::CustomClick { id: "demo:ok".into(), payload: Some("{\"name\":\"Ada\"}".into()) };
        let encoded = click.encode().unwrap();
        assert_eq!(encoded[4], 32);
        assert!(matches!(Packet::decode(&encoded[4..]), Ok(Packet::CustomClick { ref id, ref payload })
            if id == "demo:ok" && payload.as_deref() == Some("{\"name\":\"Ada\"}")));
        let bare = Packet::CustomClick { id: "demo:ok".into(), payload: None }.encode().unwrap();
        assert!(matches!(Packet::decode(&bare[4..]), Ok(Packet::CustomClick { payload: None, .. })));
        let big = "x".repeat(MAX_CUSTOM_PAYLOAD + 1);
        assert!(Packet::CustomClick { id: "a:b".into(), payload: Some(big) }.encode().is_err());
    }

    /// v1.12 Track 2: a guest's completion request (56) and the host's
    /// answer (57) reach the other side as sent; malformed ones are refused.
    #[test]
    fn command_suggestion_packets_round_trip() {
        let ask = Packet::CommandSuggestion { id: 7, command: "/whitelist remove St".into() };
        let encoded = ask.encode().unwrap();
        assert_eq!(encoded[4], 56);
        assert!(matches!(Packet::decode(&encoded[4..]), Ok(Packet::CommandSuggestion { id: 7, ref command })
            if command == "/whitelist remove St"));
        assert!(Packet::decode(&encoded[4..encoded.len() - 1]).is_err());
        for words in [vec!["Steve".into(), "Stella".into()], vec![], vec!["x".repeat(32); MAX_SUGGESTIONS]] {
            let encoded =
                Packet::CommandSuggestions { id: u32::MAX, start: 18, words: words.clone() }.encode().unwrap();
            assert_eq!(encoded[4], 57);
            let decoded = Packet::decode(&encoded[4..]);
            assert!(
                matches!(decoded, Ok(Packet::CommandSuggestions { id: u32::MAX, start: 18, words: ref v }) if v == &words)
            );
            assert!(Packet::decode(&encoded[4..encoded.len() - 1]).is_err());
        }
        // Oversized counts, control characters and out-of-range offsets.
        assert!(Packet::decode(&[57, 1, 0, 0, 0, 1, 0, 255, 255]).is_err());
        assert!(Packet::decode(&[57, 1, 0, 0, 0, 1, 0, 1, 0, 1, 0, b'\n']).is_err());
        assert!(Packet::decode(&[57, 1, 0, 0, 0, 1, 4, 0, 0]).is_err());
        let long = "x".repeat(MAX_SUGGESTION_TEXT + 1);
        assert!(Packet::CommandSuggestion { id: 1, command: long }.encode().is_err());
        for words in [
            vec!["x".into(); MAX_SUGGESTIONS + 1],
            vec!["x".repeat(33); MAX_SUGGESTIONS],
            vec!["x".repeat(MAX_COMMAND_BYTES)],
        ] {
            assert!(Packet::CommandSuggestions { id: 1, start: 2, words }.encode().is_err());
        }
    }

    /// v1.12 Track 1: the Tab list's names and modes round-trip, the
    /// largest list fits one frame, and a longer list, a longer name or
    /// an unknown mode is refused.
    #[test]
    fn player_lists_round_trip_within_their_limits() {
        use crate::rules::GameMode;
        let list = vec![("Alex".to_owned(), GameMode::Survival), ("Bo".to_owned(), GameMode::Spectator)];
        let encoded = Packet::PlayerList(list.clone()).encode().unwrap();
        let Packet::PlayerList(decoded) = Packet::decode(&encoded[4..]).unwrap() else { panic!("wrong packet") };
        assert_eq!(decoded, list);
        let full = vec![("x".repeat(24), GameMode::Creative); MAX_PLAYER_LIST];
        let encoded = Packet::PlayerList(full.clone()).encode().unwrap();
        assert!(encoded.len() - 4 <= MAX_FRAME);
        assert!(matches!(Packet::decode(&encoded[4..]), Ok(Packet::PlayerList(p)) if p == full));
        assert!(Packet::PlayerList(vec![("x".into(), GameMode::Survival); MAX_PLAYER_LIST + 1]).encode().is_err());
        assert!(Packet::PlayerList(vec![("x".repeat(25), GameMode::Survival)]).encode().is_err());
        assert!(Packet::decode(&[53, 1, 0, 1, 0, b'a', 4]).is_err(), "there are four game modes");
        assert!(Packet::decode(&[53, 1, 8, 0, 0]).is_err(), "at most MAX_PLAYER_LIST names");
    }
}
